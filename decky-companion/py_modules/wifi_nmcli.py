"""Pure async nmcli wrapper for LinDeck Companion Quick Wi-Fi tab.

Design invariants:
- Never uses shell=True; invokes nmcli directly via asyncio.create_subprocess_exec.
- Sanitizes PyInstaller LD_LIBRARY_PATH and enforces LC_ALL=C.UTF-8 / LANG=C.UTF-8.
- Never logs passwords or Wi-Fi PSKs.
- Uses stateful nmcli -t unescaping (\\: and \\\\).
- Maps saved connections by UUID (resolving real 802-11-wireless.ssid) to avoid
  duplicate profiles and flag injection.
"""

from __future__ import annotations

import asyncio
from dataclasses import dataclass
import os
import re
from typing import Any, Awaitable, Callable, Iterable, Mapping

DEFAULT_NMCLI_TIMEOUT = 25.0
CONNECTIVITY_CHECK_TIMEOUT = 6.0
CLEAN_PATH = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

UUID_RE = re.compile(
    r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"
)
ADDED_UUID_RE = re.compile(
    r"\(([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\)"
)
FREQ_NUM_RE = re.compile(r"(\d+)")

SENSITIVE_ARG_KEYS = frozenset(
    {
        "password",
        "wifi-sec.psk",
        "802-11-wireless-security.psk",
    }
)

AUTH_FAILURE_PATTERNS = (
    "no secrets",
    "secrets were required",
    "secret",
    "password",
    "psk",
    "authentication",
    "supplicant",
    "802-11-wireless-security",
    "invalid key",
)

IWD_SCAN_BUSY_PATTERNS = (
    "scanning not allowed while already scanning",
    "already scanning",
    "scan already in progress",
)


@dataclass(frozen=True)
class NmcliResult:
    returncode: int
    stdout: str
    stderr: str

    @property
    def ok(self) -> bool:
        return self.returncode == 0


CommandRunner = Callable[[list[str], float], Awaitable[NmcliResult]]


def build_clean_nmcli_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    """Strip Decky PyInstaller LD_LIBRARY_PATH and enforce UTF-8 English locale."""
    env = dict(os.environ if base_env is None else base_env)
    env.pop("LD_LIBRARY_PATH", None)
    orig_ld = env.get("LD_LIBRARY_PATH_ORIG", "")
    if orig_ld and "_MEI" not in orig_ld:
        env["LD_LIBRARY_PATH"] = orig_ld
    env["LC_ALL"] = "C.UTF-8"
    env["LANG"] = "C.UTF-8"
    env["PATH"] = CLEAN_PATH
    return env


def redact_nmcli_args(args: Iterable[str]) -> list[str]:
    """Return a copy of nmcli arguments safe for logging (passwords masked)."""
    redacted: list[str] = []
    mask_next = False
    for arg in args:
        if mask_next:
            redacted.append("<REDACTED>")
            mask_next = False
            continue
        redacted.append(arg)
        if arg.lower() in SENSITIVE_ARG_KEYS:
            mask_next = True
    return redacted


def split_nmcli_terse_fields(line: str) -> list[str]:
    """Split a single `nmcli -t` output line, handling `\\:` and `\\\\` escapes."""
    fields: list[str] = []
    current: list[str] = []
    escaped = False

    for ch in line:
        if escaped:
            current.append(ch)
            escaped = False
            continue
        if ch == "\\":
            escaped = True
            continue
        if ch == ":":
            fields.append("".join(current))
            current = []
        else:
            current.append(ch)

    if escaped:
        current.append("\\")
    fields.append("".join(current))
    return fields


def parse_frequency_band(freq_text: str) -> str:
    """Map nmcli frequency string (e.g. '5180 MHz', '6115 MHz') to '2.4G' / '5G' / '6G'."""
    match = FREQ_NUM_RE.search(freq_text or "")
    if not match:
        return ""
    freq_mhz = int(match.group(1))
    if freq_mhz <= 0:
        return ""
    if freq_mhz < 3000:
        return "2.4G"
    if freq_mhz < 5925:
        return "5G"
    if freq_mhz <= 7125:
        return "6G"
    return ""


def _resolve_wifi_key_mgmt(
    security: str | None,
    *,
    existing: Mapping[str, Any] | None = None,
    matched_ap: Mapping[str, Any] | None = None,
) -> str:
    """Determine NetworkManager `wifi-sec.key-mgmt` ('sae' for WPA3/6 GHz, else 'wpa-psk')."""
    if security and security.strip():
        sec_info = classify_security(security)
        if sec_info["type"] == "wpa3":
            return "sae"
    elif existing is not None:
        if str(existing.get("key_mgmt") or "").strip().lower() == "sae":
            return "sae"
    if matched_ap is not None:
        if matched_ap.get("security_type") == "wpa3":
            return "sae"
        if matched_ap.get("band") == "6G" or "6G" in (matched_ap.get("bands") or ()):
            return "sae"
    return "wpa-psk"


def classify_security(security_raw: str) -> dict[str, Any]:
    """Classify nmcli SECURITY string into structured flags and Chinese label."""
    sec = (security_raw or "").strip()
    upper = sec.upper()
    if not sec or sec == "--":
        return {
            "raw": "",
            "type": "open",
            "label": "开放网络",
            "is_open": True,
            "is_enterprise": False,
        }
    if "802.1X" in upper or "EAP" in upper:
        return {
            "raw": sec,
            "type": "enterprise",
            "label": "企业 802.1X",
            "is_open": False,
            "is_enterprise": True,
        }
    if "OWE" in upper and "WPA" not in upper and "SAE" not in upper:
        return {
            "raw": sec,
            "type": "owe",
            "label": "开放 (OWE)",
            "is_open": True,
            "is_enterprise": False,
        }
    if "WPA3" in upper or "SAE" in upper:
        return {
            "raw": sec,
            "type": "wpa3",
            "label": "WPA3",
            "is_open": False,
            "is_enterprise": False,
        }
    if "WPA2" in upper:
        return {
            "raw": sec,
            "type": "wpa2",
            "label": "WPA2",
            "is_open": False,
            "is_enterprise": False,
        }
    if "WPA" in upper:
        return {
            "raw": sec,
            "type": "wpa",
            "label": "WPA",
            "is_open": False,
            "is_enterprise": False,
        }
    if "WEP" in upper:
        return {
            "raw": sec,
            "type": "wep",
            "label": "WEP",
            "is_open": False,
            "is_enterprise": False,
        }
    return {
        "raw": sec,
        "type": "secured",
        "label": sec,
        "is_open": False,
        "is_enterprise": False,
    }


def is_iwd_scan_busy(stderr: str, stdout: str = "") -> bool:
    combined = f"{stderr}\n{stdout}".lower()
    return any(pat in combined for pat in IWD_SCAN_BUSY_PATTERNS)


def is_auth_failure(stderr: str, stdout: str = "") -> bool:
    combined = f"{stderr}\n{stdout}".lower()
    return any(pat in combined for pat in AUTH_FAILURE_PATTERNS)


def validate_ssid(ssid: str) -> str:
    if not isinstance(ssid, str):
        raise ValueError("网络名称无效。")
    if not ssid or not ssid.strip():
        raise ValueError("请输入有效的 Wi-Fi 名称（SSID）。")
    if len(ssid.encode("utf-8")) > 32:
        raise ValueError("Wi-Fi 名称长度超过 32 字节标准上限。")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in ssid):
        raise ValueError("Wi-Fi 名称包含非法控制字符。")
    return ssid


def validate_uuid(uuid: str) -> str:
    if not isinstance(uuid, str):
        raise ValueError("网络配置 UUID 无效。")
    cleaned = uuid.strip()
    if not UUID_RE.fullmatch(cleaned):
        raise ValueError("网络配置 UUID 格式无效。")
    return cleaned


def validate_password(password: str | None) -> str | None:
    if password is None:
        return None
    if not isinstance(password, str):
        raise ValueError("Wi-Fi 密码格式无效。")
    if "\x00" in password or "\n" in password or "\r" in password:
        raise ValueError("Wi-Fi 密码不能包含换行或控制字符。")
    return password


def parse_wifi_interface(device_status_stdout: str) -> tuple[str | None, str]:
    """Parse `nmcli -t -f DEVICE,TYPE,STATE device status` -> (iface, state)."""
    fallback: tuple[str, str] | None = None
    for raw_line in device_status_stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        fields = split_nmcli_terse_fields(line)
        if len(fields) < 3:
            continue
        device, dev_type, state = fields[0].strip(), fields[1].strip(), fields[2].strip()
        if dev_type != "wifi" or not device:
            continue
        if state.lower() != "unmanaged":
            return device, state
        if fallback is None:
            fallback = (device, state)
    if fallback is not None:
        return fallback
    return None, ""


def parse_device_details(device_show_stdout: str) -> dict[str, Any]:
    """Parse `nmcli -t -f ... device show <iface>` output."""
    state = ""
    connection = ""
    con_uuid = ""
    ipv4 = ""
    gateway = ""
    dns_list: list[str] = []

    for raw_line in device_show_stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        fields = split_nmcli_terse_fields(line)
        if len(fields) < 2:
            continue
        key = fields[0].strip()
        value = ":".join(fields[1:]).strip()
        if not value or value == "--":
            continue
        if key == "GENERAL.STATE":
            state = value
        elif key == "GENERAL.CONNECTION":
            connection = value
        elif key == "GENERAL.CON-UUID":
            con_uuid = value
        elif key.startswith("IP4.ADDRESS") and not ipv4:
            ipv4 = value.split("/", 1)[0].strip()
        elif key == "IP4.GATEWAY" and not gateway:
            gateway = value
        elif key.startswith("IP4.DNS"):
            if value not in dns_list:
                dns_list.append(value)

    return {
        "device_state": state,
        "connection_name": connection,
        "connection_uuid": con_uuid,
        "ipv4": ipv4,
        "gateway": gateway,
        "dns": dns_list,
    }


def parse_saved_wifi_connections(conn_show_stdout: str) -> list[dict[str, Any]]:
    """Parse `nmcli -t -f NAME,UUID,TYPE,TIMESTAMP connection show` for Wi-Fi profiles."""
    results: list[dict[str, Any]] = []
    for raw_line in conn_show_stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        fields = split_nmcli_terse_fields(line)
        if len(fields) < 4:
            continue
        name, uuid, conn_type, ts_raw = (
            fields[0],
            fields[1].strip(),
            fields[2].strip(),
            fields[3].strip(),
        )
        if conn_type != "802-11-wireless" or not uuid:
            continue
        try:
            timestamp = int(ts_raw) if ts_raw else 0
        except ValueError:
            timestamp = 0
        results.append(
            {
                "name": name,
                "uuid": uuid,
                "ssid": name,  # overwritten once 802-11-wireless.ssid is resolved
                "timestamp": timestamp,
                "hidden": False,
                "key_mgmt": "",
            }
        )
    return results


def parse_profile_wifi_props(profile_stdout: str) -> dict[str, Any]:
    """Parse `nmcli -t -f 802-11-wireless.ssid,... connection show uuid <UUID>`."""
    props: dict[str, Any] = {
        "ssid": "",
        "hidden": False,
        "key_mgmt": "",
    }
    for raw_line in profile_stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        fields = split_nmcli_terse_fields(line)
        if len(fields) < 2:
            continue
        key = fields[0].strip()
        val = ":".join(fields[1:])
        if key == "802-11-wireless.ssid":
            props["ssid"] = val
        elif key == "802-11-wireless.hidden":
            props["hidden"] = val.strip().lower() in ("yes", "true", "1")
        elif key == "802-11-wireless-security.key-mgmt":
            props["key_mgmt"] = val.strip()
    return props


def parse_active_wifi_uuids(active_stdout: str) -> dict[str, str]:
    """Parse `nmcli -t -f NAME,UUID,TYPE,DEVICE connection show --active` -> {uuid: device}."""
    active: dict[str, str] = {}
    for raw_line in active_stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        fields = split_nmcli_terse_fields(line)
        if len(fields) < 4:
            continue
        uuid, conn_type, device = fields[1].strip(), fields[2].strip(), fields[3].strip()
        if conn_type == "802-11-wireless" and uuid:
            active[uuid] = device
    return active


def parse_wifi_scan_list(scan_stdout: str) -> list[dict[str, Any]]:
    """Parse and deduplicate `nmcli -t -f IN-USE,BSSID,SSID,CHAN,FREQ,RATE,SIGNAL,BARS,SECURITY device wifi list`."""
    grouped: dict[str, dict[str, Any]] = {}

    for raw_line in scan_stdout.splitlines():
        if not raw_line.strip():
            continue
        fields = split_nmcli_terse_fields(raw_line)
        if len(fields) < 9:
            continue
        in_use_raw, bssid, ssid, chan, freq, rate, signal_raw, bars, security_raw = fields[:9]
        if not ssid:
            # Hidden AP beacon without broadcast SSID; handled via dedicated Hidden SSID modal.
            continue

        in_use = in_use_raw.strip() == "*"
        try:
            signal = max(0, min(100, int(signal_raw.strip())))
        except ValueError:
            signal = 0
        band = parse_frequency_band(freq)
        sec_info = classify_security(security_raw)

        ap_record = {
            "in_use": in_use,
            "bssid": bssid.strip(),
            "ssid": ssid,
            "channel": chan.strip(),
            "frequency": freq.strip(),
            "band": band,
            "rate": rate.strip(),
            "signal": signal,
            "bars": bars.strip(),
            "security": sec_info["raw"],
            "security_type": sec_info["type"],
            "security_label": sec_info["label"],
            "is_open": sec_info["is_open"],
            "is_enterprise": sec_info["is_enterprise"],
        }

        existing = grouped.get(ssid)
        if existing is None:
            bands = [band] if band else []
            grouped[ssid] = {**ap_record, "bands": bands}
        else:
            if band and band not in existing["bands"]:
                existing["bands"].append(band)
            # Prefer active AP, otherwise strongest signal
            replace_rep = False
            if in_use and not existing["in_use"]:
                replace_rep = True
            elif in_use == existing["in_use"] and signal > existing["signal"]:
                replace_rep = True
            if replace_rep:
                bands = existing["bands"]
                grouped[ssid] = {**ap_record, "bands": bands}

    band_order = {"2.4G": 0, "5G": 1, "6G": 2}
    deduped = list(grouped.values())
    for item in deduped:
        item["bands"] = sorted(item["bands"], key=lambda b: band_order.get(b, 99))
    return deduped


def _band_sort_key(band: str) -> int:
    return {"2.4G": 0, "5G": 1, "6G": 2}.get(band, 99)


def _friendly_nmcli_error(stderr: str, stdout: str = "", default_msg: str = "操作失败") -> str:
    combined = f"{stderr}\n{stdout}".strip()
    lower = combined.lower()
    if "no network with ssid" in lower or "could not find" in lower:
        return "未找到目标 Wi-Fi 网络，请点击扫描刷新后重试。"
    if "timeout" in lower or "timed out" in lower:
        return "连接超时，请确认路由信号良好或密码正确。"
    if "not authorized" in lower or "permission denied" in lower or "polkit" in lower:
        return "NetworkManager 权限不足，请确认插件以 root 权限运行。"
    if "radio" in lower and ("disabled" in lower or "off" in lower):
        return "Wi-Fi 开关当前已关闭，请先开启 Wi-Fi。"
    if is_auth_failure(stderr, stdout):
        return "认证失败：Wi-Fi 密码可能不正确或已更改。"
    first_line = (stderr or stdout).strip().splitlines()
    if first_line:
        return f"{default_msg}：{first_line[0][:160]}"
    return default_msg


async def default_subprocess_runner(
    args: list[str],
    timeout: float = DEFAULT_NMCLI_TIMEOUT,
) -> NmcliResult:
    """Execute `nmcli` via asyncio.create_subprocess_exec with clean env & timeout."""
    env = build_clean_nmcli_env()
    try:
        proc = await asyncio.create_subprocess_exec(
            "nmcli",
            *args,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
            env=env,
        )
    except FileNotFoundError:
        return NmcliResult(returncode=127, stdout="", stderr="nmcli not found in PATH")
    except OSError as exc:
        return NmcliResult(returncode=1, stdout="", stderr=str(exc))

    try:
        stdout_b, stderr_b = await asyncio.wait_for(proc.communicate(), timeout=timeout)
    except asyncio.TimeoutError:
        try:
            proc.kill()
        except ProcessLookupError:
            pass
        try:
            await proc.wait()
        except Exception:
            pass
        return NmcliResult(returncode=124, stdout="", stderr="nmcli command timed out")

    return NmcliResult(
        returncode=proc.returncode if proc.returncode is not None else 1,
        stdout=stdout_b.decode("utf-8", errors="replace"),
        stderr=stderr_b.decode("utf-8", errors="replace"),
    )


class WifiNmcliClient:
    """Stateful, lock-serialized async client for NetworkManager Wi-Fi operations."""

    def __init__(
        self,
        runner: CommandRunner | None = None,
        timeout: float = DEFAULT_NMCLI_TIMEOUT,
    ) -> None:
        self._runner: CommandRunner = runner or default_subprocess_runner
        self._timeout = timeout
        self._lock = asyncio.Lock()

    async def _run(self, args: list[str], timeout: float | None = None) -> NmcliResult:
        return await self._runner(args, timeout if timeout is not None else self._timeout)

    async def _detect_wifi_interface(self) -> tuple[str | None, str]:
        res = await self._run(["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"])
        if not res.ok:
            return None, ""
        return parse_wifi_interface(res.stdout)

    async def _get_saved_profiles(self) -> list[dict[str, Any]]:
        res = await self._run(["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"])
        if not res.ok:
            return []
        profiles = parse_saved_wifi_connections(res.stdout)

        # Resolve real 802-11-wireless.ssid for every saved Wi-Fi UUID
        for prof in profiles:
            prop_res = await self._run(
                [
                    "-t",
                    "-f",
                    "802-11-wireless.ssid,802-11-wireless.hidden,802-11-wireless-security.key-mgmt",
                    "connection",
                    "show",
                    "uuid",
                    prof["uuid"],
                ]
            )
            if prop_res.ok:
                props = parse_profile_wifi_props(prop_res.stdout)
                if props["ssid"]:
                    prof["ssid"] = props["ssid"]
                prof["hidden"] = props["hidden"]
                prof["key_mgmt"] = props["key_mgmt"]

        # Most recently used first for deterministic SSID -> UUID lookup
        profiles.sort(key=lambda p: (-int(p["timestamp"]), p["name"].lower()))
        return profiles

    async def _scan_networks(self, iface: str, rescan: bool) -> tuple[list[dict[str, Any]], str]:
        rescan_arg = "yes" if rescan else "no"
        args = [
            "-t",
            "-f",
            "IN-USE,BSSID,SSID,CHAN,FREQ,RATE,SIGNAL,BARS,SECURITY",
            "device",
            "wifi",
            "list",
            "--rescan",
            rescan_arg,
            "ifname",
            iface,
        ]
        res = await self._run(args)
        warning = ""
        if not res.ok:
            if rescan and is_iwd_scan_busy(res.stderr, res.stdout):
                # SteamOS iwd returns transient error when a scan is already running;
                # fall back cleanly to cached scan results without failing the UI.
                warning = "无线网卡正在扫描，已返回最新缓存列表。"
                cached = await self._run(
                    [
                        "-t",
                        "-f",
                        "IN-USE,BSSID,SSID,CHAN,FREQ,RATE,SIGNAL,BARS,SECURITY",
                        "device",
                        "wifi",
                        "list",
                        "--rescan",
                        "no",
                        "ifname",
                        iface,
                    ]
                )
                if cached.ok:
                    return parse_wifi_scan_list(cached.stdout), warning
                return [], warning
            return [], _friendly_nmcli_error(res.stderr, res.stdout, "扫描 Wi-Fi 列表失败")
        return parse_wifi_scan_list(res.stdout), warning

    async def get_wifi_state(self, rescan: bool = False) -> dict[str, Any]:
        """Return radio state, active connection card, nearby networks, and saved profiles."""
        async with self._lock:
            return await self._get_wifi_state_unlocked(rescan=rescan)

    async def _get_wifi_state_unlocked(self, rescan: bool = False) -> dict[str, Any]:
        radio_res = await self._run(["radio", "wifi"])
        if not radio_res.ok and radio_res.returncode == 127:
            return {
                "ok": False,
                "message": "系统未找到 nmcli 工具，无法管理 Wi-Fi。",
                "radio_enabled": False,
                "interface": None,
                "active": None,
                "networks": [],
                "saved_networks": [],
            }
        radio_enabled = radio_res.ok and radio_res.stdout.strip().lower() == "enabled"

        iface, iface_state = await self._detect_wifi_interface()
        if not iface:
            return {
                "ok": False,
                "message": "未检测到可用 Wi-Fi 网卡。",
                "radio_enabled": radio_enabled,
                "interface": None,
                "active": None,
                "networks": [],
                "saved_networks": [],
            }

        saved_profiles = await self._get_saved_profiles()
        active_res = await self._run(
            ["-t", "-f", "NAME,UUID,TYPE,DEVICE", "connection", "show", "--active"]
        )
        active_uuids = parse_active_wifi_uuids(active_res.stdout) if active_res.ok else {}

        dev_res = await self._run(
            [
                "-t",
                "-f",
                "GENERAL.STATE,GENERAL.CONNECTION,GENERAL.CON-UUID,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS",
                "device",
                "show",
                iface,
            ]
        )
        dev_details = parse_device_details(dev_res.stdout) if dev_res.ok else {}

        # Avoid active probe overhead on cached QAM open; probe on manual rescan
        conn_cmd = (
            ["networking", "connectivity", "check"]
            if rescan
            else ["networking", "connectivity"]
        )
        conn_res = await self._run(conn_cmd, timeout=CONNECTIVITY_CHECK_TIMEOUT)
        connectivity = conn_res.stdout.strip().lower() if conn_res.ok else "unknown"
        if connectivity not in ("full", "portal", "limited", "none", "unknown"):
            connectivity = "unknown"

        nearby: list[dict[str, Any]] = []
        scan_warning = ""
        if radio_enabled:
            nearby, scan_warning = await self._scan_networks(iface, rescan=rescan)

        # Index saved profiles by real SSID (ordered most-recently-used first)
        saved_by_ssid: dict[str, list[dict[str, Any]]] = {}
        saved_by_uuid: dict[str, dict[str, Any]] = {}
        for prof in saved_profiles:
            saved_by_uuid[prof["uuid"]] = prof
            saved_by_ssid.setdefault(prof["ssid"], []).append(prof)

        nearby_by_ssid: dict[str, dict[str, Any]] = {}
        enriched_nearby: list[dict[str, Any]] = []
        for net in nearby:
            matching_profiles = saved_by_ssid.get(net["ssid"], [])
            # Prefer active profile UUID if one of the matching profiles is currently active
            chosen_prof = None
            for mp in matching_profiles:
                if mp["uuid"] in active_uuids:
                    chosen_prof = mp
                    break
            if chosen_prof is None and matching_profiles:
                chosen_prof = matching_profiles[0]

            enriched = {
                **net,
                "saved": chosen_prof is not None,
                "saved_uuid": chosen_prof["uuid"] if chosen_prof else None,
                "saved_name": chosen_prof["name"] if chosen_prof else None,
            }
            enriched_nearby.append(enriched)
            nearby_by_ssid[net["ssid"]] = enriched

        enriched_nearby.sort(
            key=lambda n: (
                0 if n["in_use"] else 1,
                0 if n["saved"] else 1,
                -int(n["signal"]),
                n["ssid"].lower(),
            )
        )

        # Build saved_networks view
        saved_view: list[dict[str, Any]] = []
        for prof in saved_profiles:
            ssid = prof["ssid"]
            ap = nearby_by_ssid.get(ssid)
            is_active = prof["uuid"] in active_uuids or (
                bool(dev_details.get("connection_uuid"))
                and dev_details.get("connection_uuid") == prof["uuid"]
            )
            saved_view.append(
                {
                    "uuid": prof["uuid"],
                    "name": prof["name"],
                    "ssid": ssid,
                    "hidden": prof["hidden"],
                    "key_mgmt": prof["key_mgmt"],
                    "timestamp": prof["timestamp"],
                    "is_active": is_active,
                    "in_range": ap is not None,
                    "signal": ap["signal"] if ap else 0,
                    "bands": ap["bands"] if ap else [],
                    "security_label": ap["security_label"] if ap else "",
                    "is_enterprise": (
                        ap["is_enterprise"]
                        if ap
                        else ("802-1x" in prof["key_mgmt"].lower())
                    ),
                }
            )

        saved_view.sort(
            key=lambda s: (
                0 if s["is_active"] else 1,
                0 if s["in_range"] else 1,
                -int(s["signal"]),
                -int(s["timestamp"]),
                s["ssid"].lower(),
            )
        )

        # Build active connection summary card
        active_info: dict[str, Any] | None = None
        active_ap = next((n for n in enriched_nearby if n["in_use"]), None)
        active_uuid = dev_details.get("connection_uuid") or ""
        if not active_uuid:
            for u, dev in active_uuids.items():
                if dev == iface:
                    active_uuid = u
                    break
        active_prof = saved_by_uuid.get(active_uuid) if active_uuid else None

        is_connected = (
            bool(active_ap)
            or bool(active_uuid)
            or ("(connected" in dev_details.get("device_state", "").lower())
        )
        if radio_enabled and is_connected:
            active_ssid = (
                (active_ap["ssid"] if active_ap else "")
                or (active_prof["ssid"] if active_prof else "")
                or dev_details.get("connection_name", "")
            )
            if active_ssid:
                active_info = {
                    "ssid": active_ssid,
                    "uuid": active_uuid or (active_ap["saved_uuid"] if active_ap else None),
                    "signal": active_ap["signal"] if active_ap else 0,
                    "band": active_ap["band"] if active_ap else "",
                    "bands": active_ap["bands"] if active_ap else [],
                    "rate": active_ap["rate"] if active_ap else "",
                    "security_label": active_ap["security_label"] if active_ap else "",
                    "ipv4": dev_details.get("ipv4", ""),
                    "gateway": dev_details.get("gateway", ""),
                    "dns": dev_details.get("dns", []),
                    "connectivity": connectivity,
                    "is_portal": connectivity == "portal",
                }

        return {
            "ok": True,
            "message": scan_warning,
            "radio_enabled": radio_enabled,
            "interface": iface,
            "interface_state": iface_state,
            "connectivity": connectivity,
            "active": active_info,
            "networks": enriched_nearby,
            "saved_networks": saved_view,
        }

    async def toggle_wifi_radio(self, enabled: bool) -> dict[str, Any]:
        async with self._lock:
            target = "on" if enabled else "off"
            res = await self._run(["radio", "wifi", target])
            if not res.ok:
                return {
                    "ok": False,
                    "message": _friendly_nmcli_error(res.stderr, res.stdout, "切换 Wi-Fi 开关失败"),
                }
            return {
                "ok": True,
                "radio_enabled": bool(enabled),
                "message": "已开启 Wi-Fi" if enabled else "已关闭 Wi-Fi",
            }

    async def connect_saved_uuid(self, uuid: str) -> dict[str, Any]:
        try:
            clean_uuid = validate_uuid(uuid)
        except ValueError as exc:
            return {"ok": False, "error_code": "invalid_input", "message": str(exc)}

        async with self._lock:
            res = await self._run(["--wait", "20", "connection", "up", "uuid", clean_uuid])
            if res.ok:
                return {
                    "ok": True,
                    "uuid": clean_uuid,
                    "message": "已切换到已保存的 Wi-Fi 网络。",
                }
            if is_auth_failure(res.stderr, res.stdout):
                return {
                    "ok": False,
                    "needs_password": True,
                    "error_code": "auth_failed",
                    "uuid": clean_uuid,
                    "message": "该已保存网络的密码认证失败，请输入新密码重试。",
                }
            return {
                "ok": False,
                "error_code": "connect_failed",
                "uuid": clean_uuid,
                "message": _friendly_nmcli_error(res.stderr, res.stdout, "连接已保存网络失败"),
            }

    async def connect_wifi(
        self,
        ssid: str,
        password: str | None = None,
        hidden: bool = False,
        security: str | None = None,
    ) -> dict[str, Any]:
        """Connect to a Wi-Fi SSID cleanly without creating duplicate saved profiles."""
        try:
            clean_ssid = validate_ssid(ssid)
            clean_pw = validate_password(password)
        except ValueError as exc:
            return {"ok": False, "error_code": "invalid_input", "message": str(exc)}

        if security and classify_security(security)["is_enterprise"]:
            return {
                "ok": False,
                "error_code": "enterprise_unsupported",
                "message": "企业 802.1X 网络请在 SteamOS 设置 -> 互联网 中配置。",
            }

        async with self._lock:
            iface, _ = await self._detect_wifi_interface()
            if not iface:
                return {
                    "ok": False,
                    "error_code": "no_interface",
                    "message": "未检测到可用 Wi-Fi 网卡。",
                }

            saved_profiles = await self._get_saved_profiles()
            existing = next((p for p in saved_profiles if p["ssid"] == clean_ssid), None)

            # Double-check cached scan for Enterprise 802.1X / WPA3 / 6 GHz if security was not supplied
            matched_ap: dict[str, Any] | None = None
            if not security and existing is None and not hidden:
                cached_nets, _ = await self._scan_networks(iface, rescan=False)
                matched_ap = next((n for n in cached_nets if n["ssid"] == clean_ssid), None)
                if matched_ap and matched_ap["is_enterprise"]:
                    return {
                        "ok": False,
                        "error_code": "enterprise_unsupported",
                        "message": "企业 802.1X 网络请在 SteamOS 设置 -> 互联网 中配置。",
                    }

            if existing is not None:
                existing_uuid = existing["uuid"]
                if "802-1x" in (existing.get("key_mgmt") or "").lower():
                    return {
                        "ok": False,
                        "error_code": "enterprise_unsupported",
                        "message": "企业 802.1X 网络请在 SteamOS 设置 -> 互联网 中配置。",
                    }
                if clean_pw is not None and clean_pw != "":
                    key_mgmt = _resolve_wifi_key_mgmt(
                        security, existing=existing, matched_ap=matched_ap
                    )
                    mod_args = [
                        "connection",
                        "modify",
                        "uuid",
                        existing_uuid,
                        "wifi-sec.key-mgmt",
                        key_mgmt,
                        "802-11-wireless-security.psk",
                        clean_pw,
                    ]
                    if hidden:
                        mod_args.extend(["802-11-wireless.hidden", "yes"])
                    mod_res = await self._run(mod_args)
                    if not mod_res.ok:
                        return {
                            "ok": False,
                            "error_code": "modify_failed",
                            "uuid": existing_uuid,
                            "message": _friendly_nmcli_error(
                                mod_res.stderr, mod_res.stdout, "更新 Wi-Fi 密码失败"
                            ),
                        }
                elif hidden and not existing.get("hidden"):
                    await self._run(
                        [
                            "connection",
                            "modify",
                            "uuid",
                            existing_uuid,
                            "802-11-wireless.hidden",
                            "yes",
                        ]
                    )

                up_res = await self._run(
                    ["--wait", "20", "connection", "up", "uuid", existing_uuid]
                )
                if up_res.ok:
                    return {
                        "ok": True,
                        "uuid": existing_uuid,
                        "ssid": clean_ssid,
                        "message": f"已连接到 {clean_ssid}",
                    }
                if is_auth_failure(up_res.stderr, up_res.stdout):
                    return {
                        "ok": False,
                        "needs_password": True,
                        "error_code": "auth_failed",
                        "uuid": existing_uuid,
                        "ssid": clean_ssid,
                        "message": "密码认证失败或路由器密码已更改，请重新输入密码。",
                    }
                return {
                    "ok": False,
                    "error_code": "connect_failed",
                    "uuid": existing_uuid,
                    "ssid": clean_ssid,
                    "message": _friendly_nmcli_error(
                        up_res.stderr, up_res.stdout, f"连接 {clean_ssid} 失败"
                    ),
                }

            key_mgmt = _resolve_wifi_key_mgmt(security, matched_ap=matched_ap)

            # Brand-new profile path: hidden SSID, leading-dash SSID, or WPA3-SAE / 6 GHz uses `connection add`
            if hidden or clean_ssid.startswith("-") or (key_mgmt == "sae" and bool(clean_pw)):
                con_name = clean_ssid if not clean_ssid.startswith("-") else f"wifi-{clean_ssid.lstrip('-')}"
                add_args = [
                    "connection",
                    "add",
                    "type",
                    "wifi",
                    "con-name",
                    con_name,
                    "ifname",
                    iface,
                    "ssid",
                    clean_ssid,
                ]
                if hidden:
                    add_args.extend(["802-11-wireless.hidden", "yes"])
                if clean_pw:
                    add_args.extend(
                        ["wifi-sec.key-mgmt", key_mgmt, "wifi-sec.psk", clean_pw]
                    )

                before_uuids = {p["uuid"] for p in saved_profiles}
                add_res = await self._run(add_args)
                if not add_res.ok:
                    return {
                        "ok": False,
                        "error_code": "add_failed",
                        "ssid": clean_ssid,
                        "message": _friendly_nmcli_error(
                            add_res.stderr, add_res.stdout, f"创建网络配置 {clean_ssid} 失败"
                        ),
                    }

                new_uuid: str | None = None
                uuid_match = ADDED_UUID_RE.search(add_res.stdout)
                if uuid_match:
                    new_uuid = uuid_match.group(1)
                else:
                    after_profiles = await self._get_saved_profiles()
                    for p in after_profiles:
                        if p["uuid"] not in before_uuids and p["ssid"] == clean_ssid:
                            new_uuid = p["uuid"]
                            break

                if not new_uuid:
                    return {
                        "ok": False,
                        "error_code": "add_failed",
                        "ssid": clean_ssid,
                        "message": "创建网络配置后未能读取 UUID，请重试。",
                    }

                up_res = await self._run(["--wait", "20", "connection", "up", "uuid", new_uuid])
                if up_res.ok:
                    return {
                        "ok": True,
                        "uuid": new_uuid,
                        "ssid": clean_ssid,
                        "message": f"已连接到 {clean_ssid}",
                    }

                # Clean up half-baked profile so it never pollutes saved networks
                await self._run(["connection", "delete", "uuid", new_uuid])
                if is_auth_failure(up_res.stderr, up_res.stdout):
                    return {
                        "ok": False,
                        "needs_password": True,
                        "error_code": "auth_failed",
                        "ssid": clean_ssid,
                        "message": "密码认证失败，请确认隐藏网络密码后重试。",
                    }
                return {
                    "ok": False,
                    "error_code": "connect_failed",
                    "ssid": clean_ssid,
                    "message": _friendly_nmcli_error(
                        up_res.stderr, up_res.stdout, f"连接隐藏网络 {clean_ssid} 失败"
                    ),
                }

            # Standard brand-new visible SSID: `nmcli --wait 20 device wifi connect`
            before_uuids = {p["uuid"] for p in saved_profiles}
            connect_args = ["--wait", "20", "device", "wifi", "connect", clean_ssid]
            if clean_pw:
                connect_args.extend(["password", clean_pw])
            connect_args.extend(["ifname", iface])

            conn_res = await self._run(connect_args)
            if conn_res.ok:
                return {
                    "ok": True,
                    "ssid": clean_ssid,
                    "message": f"已连接到 {clean_ssid}",
                }

            # Delete any half-baked profile created by NetworkManager on failed connect
            after_profiles = await self._get_saved_profiles()
            for p in after_profiles:
                if p["uuid"] not in before_uuids and p["ssid"] == clean_ssid:
                    await self._run(["connection", "delete", "uuid", p["uuid"]])

            if is_auth_failure(conn_res.stderr, conn_res.stdout):
                return {
                    "ok": False,
                    "needs_password": True,
                    "error_code": "auth_failed",
                    "ssid": clean_ssid,
                    "message": "Wi-Fi 密码认证失败，请检查密码后重试。",
                }
            return {
                "ok": False,
                "error_code": "connect_failed",
                "ssid": clean_ssid,
                "message": _friendly_nmcli_error(
                    conn_res.stderr, conn_res.stdout, f"连接 {clean_ssid} 失败"
                ),
            }

    async def disconnect_wifi(self) -> dict[str, Any]:
        async with self._lock:
            iface, _ = await self._detect_wifi_interface()
            if not iface:
                return {
                    "ok": False,
                    "message": "未检测到可用 Wi-Fi 网卡。",
                }
            res = await self._run(["device", "disconnect", iface])
            if not res.ok:
                return {
                    "ok": False,
                    "message": _friendly_nmcli_error(res.stderr, res.stdout, "断开 Wi-Fi 失败"),
                }
            return {
                "ok": True,
                "interface": iface,
                "message": "已断开当前 Wi-Fi 连接。",
            }

    async def forget_connection(self, uuid: str) -> dict[str, Any]:
        try:
            clean_uuid = validate_uuid(uuid)
        except ValueError as exc:
            return {"ok": False, "error_code": "invalid_input", "message": str(exc)}

        async with self._lock:
            res = await self._run(["connection", "delete", "uuid", clean_uuid])
            if not res.ok:
                return {
                    "ok": False,
                    "message": _friendly_nmcli_error(res.stderr, res.stdout, "忘记网络失败"),
                }
            return {
                "ok": True,
                "uuid": clean_uuid,
                "message": "已忘记该 Wi-Fi 网络配置。",
            }
