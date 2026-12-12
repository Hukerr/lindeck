"""LinDeck Companion (LinDeck 助手) — Decky Loader v3 Plugin Backend.

Thin async RPC router exposing:
- Quick Wi-Fi tab (`wifi_*`): async `nmcli` wrapper (runs under Decky `flags: ["root"]`).
- Mod Toggle tab (`mods_*`): strictly privilege-dropped subprocess (`py_modules/mod_worker.py`)
  running as `DECKY_USER` (`deck:deck`) — NEVER performs mod file I/O as `root`.
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
from pathlib import Path
import shutil
import subprocess
import sys
from typing import Any

try:
    import pwd
except ImportError:  # Windows unit tests
    pwd = None  # type: ignore[assignment]

PLUGIN_DIR = Path(__file__).resolve().parent
if str(PLUGIN_DIR) not in sys.path:
    sys.path.insert(0, str(PLUGIN_DIR))

try:
    import decky  # type: ignore[import-not-found]
except ImportError:
    decky = None  # type: ignore[assignment]

from py_modules.wifi_nmcli import WifiNmcliClient, build_clean_nmcli_env  # noqa: E402

LOGGER = (
    decky.logger
    if decky is not None and hasattr(decky, "logger")
    else logging.getLogger("LinDeckCompanion")
)

MOD_WORKER_TIMEOUT = 120.0
SYSTEM_USER_PATH = "/usr/local/bin:/usr/bin:/bin"


def resolve_python_executable() -> str:
    """Resolve a real system Python 3 interpreter even inside Decky's PyInstaller bundle."""
    exe_name = Path(sys.executable).name.lower() if sys.executable else ""
    if not getattr(sys, "frozen", False) and exe_name.startswith("python"):
        return sys.executable
    system_py = shutil.which("python3", path=SYSTEM_USER_PATH)
    if system_py:
        return system_py
    return sys.executable


def resolve_decky_user_context() -> dict[str, Any]:
    """Resolve non-root DECKY_USER uid, gid, home, and clean env for mod_worker."""
    user = (
        os.environ.get("DECKY_USER")
        or (getattr(decky, "DECKY_USER", "") if decky is not None else "")
        or "deck"
    ).strip()
    env_home = (
        os.environ.get("DECKY_USER_HOME")
        or (getattr(decky, "DECKY_USER_HOME", "") if decky is not None else "")
        or ""
    ).strip()

    uid: int | None = None
    gid: int | None = None
    pw_home = ""

    if pwd is not None:
        try:
            pw = pwd.getpwnam(user)
            uid = pw.pw_uid
            gid = pw.pw_gid
            pw_home = pw.pw_dir
        except KeyError as exc:
            raise RuntimeError(
                f"无法定位非 root 用户 {user}，已拒绝执行模组操作。"
            ) from exc

        if uid == 0 or gid == 0 or user == "root":
            raise RuntimeError("安全保护：禁止以 root 身份或 root 组运行模组工作进程。")

    extra_groups: list[int] = []
    if pwd is not None and gid is not None:
        getgrouplist = getattr(os, "getgrouplist", None)
        if callable(getgrouplist):
            try:
                raw_groups = getgrouplist(user, gid)
                extra_groups = sorted({int(g) for g in raw_groups if int(g) != 0})
            except OSError:
                extra_groups = [gid]
        else:
            extra_groups = [gid]
        if not extra_groups:
            extra_groups = [gid]

    home_dir = env_home if (env_home and env_home != "/root") else pw_home
    if not home_dir:
        home_dir = str(Path.home())
    if home_dir == "/root":
        raise RuntimeError("安全保护：检测到无效的用户主目录 /root。")

    env = build_clean_nmcli_env()
    env["HOME"] = home_dir
    env["DECKY_USER"] = user
    env["DECKY_USER_HOME"] = home_dir
    env["USER"] = user
    env["LOGNAME"] = user
    env["PATH"] = SYSTEM_USER_PATH

    xdg_data = os.environ.get("XDG_DATA_HOME", "").strip()
    if xdg_data and xdg_data.startswith(home_dir.rstrip("/") + "/"):
        env["XDG_DATA_HOME"] = xdg_data
    else:
        env["XDG_DATA_HOME"] = str(Path(home_dir) / ".local" / "share")

    return {
        "user": user,
        "uid": uid,
        "gid": gid,
        "extra_groups": extra_groups,
        "home": home_dir,
        "env": env,
    }


def invoke_mod_worker_sync(
    args: list[str],
    worker_path: Path | None = None,
    timeout: float = MOD_WORKER_TIMEOUT,
) -> dict[str, Any]:
    """Spawn `py_modules/mod_worker.py` strictly dropped to `DECKY_USER` (never root)."""
    target_worker = worker_path or (PLUGIN_DIR / "py_modules" / "mod_worker.py")
    if not target_worker.is_file() or target_worker.is_symlink():
        return {
            "ok": False,
            "error_code": "worker_missing",
            "message": "模组工作脚本缺失或无效。",
        }

    try:
        ctx = resolve_decky_user_context()
    except RuntimeError as exc:
        return {
            "ok": False,
            "error_code": "privilege_drop_failed",
            "message": str(exc),
        }

    py_exe = resolve_python_executable()
    cmd = [py_exe, str(target_worker), *args]

    run_kwargs: dict[str, Any] = {
        "env": ctx["env"],
        "capture_output": True,
        "text": True,
        "timeout": timeout,
        "check": False,
    }

    # Drop privileges when Decky Loader executes main.py as root
    geteuid = getattr(os, "geteuid", None)
    if callable(geteuid) and geteuid() == 0:
        if (
            ctx["uid"] is None
            or ctx["gid"] is None
            or ctx["uid"] == 0
            or ctx["gid"] == 0
        ):
            return {
                "ok": False,
                "error_code": "privilege_drop_failed",
                "message": "安全保护：无法降权至非 root 用户，已中止模组操作。",
            }
        raw_extra = ctx.get("extra_groups")
        if isinstance(raw_extra, list):
            extra_groups = [int(g) for g in raw_extra if int(g) != 0]
        else:
            extra_groups = [int(ctx["gid"])]
        run_kwargs["user"] = ctx["uid"]
        run_kwargs["group"] = ctx["gid"]
        run_kwargs["extra_groups"] = extra_groups

    try:
        completed = subprocess.run(cmd, **run_kwargs)
    except subprocess.TimeoutExpired:
        return {
            "ok": False,
            "error_code": "worker_timeout",
            "message": f"模组操作超时（超过 {int(timeout)} 秒），请稍后重试。",
        }
    except OSError as exc:
        return {
            "ok": False,
            "error_code": "worker_exec_failed",
            "message": f"启动模组工作进程失败：{exc}",
        }

    stdout_text = (completed.stdout or "").strip()
    if not stdout_text:
        err_hint = (completed.stderr or "").strip().splitlines()
        detail = err_hint[0][:160] if err_hint else f"退出码 {completed.returncode}"
        return {
            "ok": False,
            "error_code": "worker_empty_output",
            "message": f"模组工作进程返回异常：{detail}",
        }

    try:
        parsed = json.loads(stdout_text.splitlines()[-1])
    except json.JSONDecodeError:
        return {
            "ok": False,
            "error_code": "worker_bad_json",
            "message": "模组工作进程返回了无法解析的结果。",
        }

    if not isinstance(parsed, dict):
        return {
            "ok": False,
            "error_code": "worker_bad_json",
            "message": "模组工作进程返回格式无效。",
        }
    return parsed


class Plugin:
    """Decky Loader v3 Plugin RPC entrypoint."""

    def __init__(self) -> None:
        self._wifi = WifiNmcliClient()
        self._mod_lock = asyncio.Lock()

    async def _main(self) -> None:
        LOGGER.info("LinDeck Companion backend loaded")

    async def _unload(self) -> None:
        LOGGER.info("LinDeck Companion backend unloaded")

    async def _uninstall(self) -> None:
        LOGGER.info("LinDeck Companion uninstalled")

    # ------------------------------------------------------------------
    # Quick Wi-Fi RPCs
    # ------------------------------------------------------------------
    async def wifi_get_state(self, rescan: bool = False) -> dict[str, Any]:
        return await self._wifi.get_wifi_state(rescan=bool(rescan))

    async def wifi_toggle_radio(self, enabled: bool) -> dict[str, Any]:
        return await self._wifi.toggle_wifi_radio(enabled=bool(enabled))

    async def wifi_connect(
        self,
        ssid: str,
        password: str | None = None,
        hidden: bool = False,
        security: str | None = None,
    ) -> dict[str, Any]:
        # Never log password!
        return await self._wifi.connect_wifi(
            ssid=ssid,
            password=password,
            hidden=bool(hidden),
            security=security,
        )

    async def wifi_connect_saved(self, uuid: str) -> dict[str, Any]:
        return await self._wifi.connect_saved_uuid(uuid=uuid)

    async def wifi_disconnect(self) -> dict[str, Any]:
        return await self._wifi.disconnect_wifi()

    async def wifi_forget(self, uuid: str) -> dict[str, Any]:
        return await self._wifi.forget_connection(uuid=uuid)

    # ------------------------------------------------------------------
    # Mod Manager Toggle RPCs (strictly privilege-dropped to DECKY_USER)
    # ------------------------------------------------------------------
    async def mods_list(self) -> dict[str, Any]:
        async with self._mod_lock:
            return await asyncio.to_thread(invoke_mod_worker_sync, ["list"])

    async def mods_toggle(
        self,
        appid: str,
        mod_id: str,
        enabled: bool,
    ) -> dict[str, Any]:
        flag = "1" if enabled else "0"
        async with self._mod_lock:
            return await asyncio.to_thread(
                invoke_mod_worker_sync,
                ["toggle", str(appid), str(mod_id), flag],
            )
