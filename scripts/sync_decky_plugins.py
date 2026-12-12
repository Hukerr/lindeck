#!/usr/bin/env python3
"""Build and publish LinDeck's curated, strictly OSI-licensed Decky plugin catalog mirror.

Outputs into --output-dir:
  - <plugin-id>-<version>.zip (validated compiled Decky plugin archives)
  - plugins-catalog.json      (schema_version 1 catalog consumed by LinDeck)
  - PLUGINS_SHA256SUMS.txt    (standard sha256sum manifest)
  - ATTRIBUTION.md            (upstream repo, tag/version & OSI license attribution)

Optionally syncs the generated (or existing --upload-only-dir) release assets to
GitCode Releases under tag `plugins-catalog` (`prerelease: true`).
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

CATALOG_SCHEMA_VERSION = 1
DEFAULT_TAG = "plugins-catalog"
DEFAULT_MIN_PLUGINS = 5
MAX_ZIP_BYTES = 200 * 1024 * 1024  # 200 MiB safety ceiling

DECKY_STORE_CATALOG_URL = "https://plugins.deckbrew.xyz/plugins"
DECKY_STORE_CDN_TEMPLATE = (
    "https://cdn.tzatzikiweeb.moe/file/steam-deck-homebrew/versions/{hash}.zip"
)
GITHUB_API_BASE = "https://api.github.com"
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
USER_AGENT = "LinDeck-Plugin-Mirror/1.0"

ALLOWED_OSI_LICENSES = frozenset(
    {
        "MIT",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "Apache-2.0",
        "GPL-2.0",
        "GPL-2.0-or-later",
        "GPL-3.0",
        "GPL-3.0-or-later",
        "LGPL-3.0",
        "ISC",
        "MPL-2.0",
    }
)

SHA256_HEX_RE = re.compile(r"^[0-9a-fA-F]{64}$")
SAFE_DIR_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 _.-]{0,119}$")
OWNER_REPO_RE = re.compile(r"^[A-Za-z0-9_.-]{1,80}/[A-Za-z0-9_.-]{1,80}$")


@dataclass(frozen=True)
class CuratedPluginSpec:
    id: str
    name: str
    zh_name: str
    category: str  # "framegen" | "appearance" | "performance" | "utility"
    source_type: str  # "github" | "decky_store"
    repo: str  # GitHub owner/repo
    license: str
    summary: str
    store_name: str | None = None

    @property
    def upstream_url(self) -> str:
        return f"https://github.com/{self.repo}"


CURATED_PLUGINS: tuple[CuratedPluginSpec, ...] = (
    # Category: framegen (插帧与超分)
    CuratedPluginSpec(
        id="decky-framegen",
        name="Decky-Framegen",
        zh_name="Decky-Framegen 插帧 (OptiScaler)",
        category="framegen",
        source_type="github",
        repo="xXJSONDeruloXx/Decky-Framegen",
        license="BSD-3-Clause",
        summary="无需购买小黄鸭，通过 OptiScaler 将游戏 DLSS 转为 FSR 3/4 与 XeSS 插帧及超分",
    ),
    CuratedPluginSpec(
        id="decky-lsfg-vk",
        name="Decky LSFG-VK",
        zh_name="小黄鸭补帧面板 (LSFG-VK)",
        category="framegen",
        source_type="github",
        repo="xXJSONDeruloXx/decky-lsfg-vk",
        license="BSD-3-Clause",
        summary="Lossless Scaling (lsfg-vk) 游戏模式 2X/3X 插帧控制面板（需配合 Steam 正版 Lossless Scaling）",
    ),
    # Category: appearance (美化与信息)
    CuratedPluginSpec(
        id="steamgriddb",
        name="SteamGridDB",
        zh_name="SteamGridDB 封面美化",
        category="appearance",
        source_type="decky_store",
        repo="SteamGridDB/decky-steamgriddb",
        store_name="SteamGridDB",
        license="GPL-3.0-or-later",
        summary="一键更换游戏库封面、背景横幅、Logo 与图标",
    ),
    CuratedPluginSpec(
        id="css-loader",
        name="CSS Loader",
        zh_name="CSS Loader 界面主题",
        category="appearance",
        source_type="decky_store",
        repo="DeckThemes/SDH-CssLoader",
        store_name="CSS Loader",
        license="GPL-3.0",
        summary="海量游戏模式 UI 主题、圆角布局与状态栏样式美化",
    ),
    CuratedPluginSpec(
        id="protondb-badges",
        name="ProtonDB Badges",
        zh_name="ProtonDB 兼容性徽章",
        category="appearance",
        source_type="decky_store",
        repo="OMGDuke/protondb-decky",
        store_name="ProtonDB Badges",
        license="GPL-3.0",
        summary="在游戏详情页直接显示白金/黄金兼容评级与社区调优建议",
    ),
    CuratedPluginSpec(
        id="hltb-for-deck",
        name="HLTB for Deck",
        zh_name="HLTB 通关时长",
        category="appearance",
        source_type="decky_store",
        repo="hulkrelax/hltb-for-deck",
        store_name="HLTB for Deck",
        license="MIT",
        summary="直接在游戏详情页显示主线/全收集平均通关时长",
    ),
    CuratedPluginSpec(
        id="animation-changer",
        name="Animation Changer",
        zh_name="开机动画切换",
        category="appearance",
        source_type="decky_store",
        repo="TheLogicMaster/SDH-AnimationChanger",
        store_name="Animation Changer",
        license="GPL-3.0",
        summary="自由更换 Steam Deck 开机动画与休眠唤醒动画",
    ),
    # Category: performance (性能与存储)
    CuratedPluginSpec(
        id="powertools",
        name="PowerTools",
        zh_name="PowerTools 性能调校",
        category="performance",
        source_type="decky_store",
        repo="NGnius/PowerTools",
        store_name="PowerTools",
        license="GPL-3.0",
        summary="深度调节 CPU 核心开关、SMT 超线程、频率上限与电池充电限制",
    ),
    CuratedPluginSpec(
        id="wine-cellar",
        name="Wine Cellar",
        zh_name="Wine Cellar 兼容层",
        category="performance",
        source_type="decky_store",
        repo="FlashyReese/decky-wine-cellar",
        store_name="Wine Cellar",
        license="MIT",
        summary="在游戏模式快捷管理与切换 Proton-GE 等兼容层版本",
    ),
    CuratedPluginSpec(
        id="storage-cleaner",
        name="Storage Cleaner",
        zh_name="Storage Cleaner 清理",
        category="performance",
        source_type="decky_store",
        repo="mcarlucci/decky-storage-cleaner",
        store_name="Storage Cleaner",
        license="GPL-3.0",
        summary="在游戏模式快速查看并清理各游戏的着色器缓存与兼容前缀",
    ),
    # Category: utility (实用工具)
    CuratedPluginSpec(
        id="bluetooth",
        name="Bluetooth",
        zh_name="蓝牙快切面板",
        category="utility",
        source_type="decky_store",
        repo="Outpox/Bluetooth",
        store_name="Bluetooth",
        license="MIT",
        summary="按 ... 键极速连接、断开和切换蓝牙耳机与无线手柄",
    ),
    CuratedPluginSpec(
        id="pause-games",
        name="Pause Games",
        zh_name="Pause Games 游戏暂停",
        category="utility",
        source_type="decky_store",
        repo="popsUlfr/SDH-PauseGames",
        store_name="Pause Games",
        license="GPL-3.0",
        summary="一键冻结/恢复运行中的游戏进程，切后台省电防掉帧",
    ),
    CuratedPluginSpec(
        id="magicblack",
        name="MagicBlack",
        zh_name="MagicBlack OLED 息屏",
        category="utility",
        source_type="decky_store",
        repo="V10lator/MagicBlack",
        store_name="MagicBlack",
        license="MIT",
        summary="一键纯黑屏幕挂机下载游戏，保护 OLED 面板并省电",
    ),
)


@dataclass
class ValidatedZipMetadata:
    plugin_dir: str
    name: str
    author: str
    version: str
    description: str
    flags: list[str]
    requires_root: bool


def verify_curated_licenses() -> None:
    seen_ids: set[str] = set()
    for spec in CURATED_PLUGINS:
        if spec.id in seen_ids:
            raise ValueError(f"Duplicate curated plugin id: {spec.id}")
        seen_ids.add(spec.id)
        if spec.license not in ALLOWED_OSI_LICENSES:
            raise ValueError(
                f"Plugin '{spec.id}' has non-allowlisted license '{spec.license}'"
            )
        if not OWNER_REPO_RE.fullmatch(spec.repo):
            raise ValueError(f"Invalid upstream repo slug for '{spec.id}': {spec.repo}")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def sanitize_version_for_filename(raw_version: str) -> str:
    cleaned = raw_version.strip().lstrip("vV").strip()
    slug = re.sub(r"[^A-Za-z0-9._-]+", "-", cleaned)
    slug = re.sub(r"-{2,}", "-", slug).strip(".-_")
    if not slug:
        return "0.0.0"
    return slug[:64]


def normalize_display_version(raw_version: str) -> str:
    cleaned = raw_version.strip()
    if len(cleaned) >= 2 and cleaned[0] in ("v", "V") and cleaned[1].isdigit():
        cleaned = cleaned[1:]
    return cleaned or "0.0.0"


def ensure_https_url(url: str) -> str:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or not parsed.netloc:
        raise ValueError(f"Refusing non-HTTPS URL: {url}")
    if parsed.port not in (None, 443):
        raise ValueError(f"Refusing non-443 port in URL: {url}")
    return url


def http_get_bytes(
    url: str,
    headers: dict[str, str] | None = None,
    timeout: int = 60,
    retries: int = 2,
    max_bytes: int = MAX_ZIP_BYTES,
) -> bytes:
    ensure_https_url(url)
    req_headers = {"User-Agent": USER_AGENT}
    if headers:
        req_headers.update(headers)

    last_exc: Exception | None = None
    for attempt in range(retries + 1):
        try:
            req = urllib.request.Request(url, headers=req_headers, method="GET")
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                buf = bytearray()
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    buf.extend(chunk)
                    if len(buf) > max_bytes:
                        raise ValueError(
                            f"Download from {url} exceeded {max_bytes} byte limit"
                        )
                return bytes(buf)
        except urllib.error.HTTPError as e:
            body_preview = e.read(300).decode("utf-8", errors="replace")
            last_exc = RuntimeError(f"HTTP {e.code} for {url}: {body_preview}")
            if e.code < 500 and e.code != 429:
                raise last_exc from e
        except (urllib.error.URLError, TimeoutError, OSError) as e:
            last_exc = e

        if attempt < retries:
            time.sleep(1.5 * (attempt + 1))

    raise RuntimeError(f"GET failed after retries for {url}: {last_exc}")


def http_get_json(
    url: str,
    headers: dict[str, str] | None = None,
    timeout: int = 30,
) -> object:
    raw = http_get_bytes(url, headers=headers, timeout=timeout, max_bytes=20 * 1024 * 1024)
    return json.loads(raw.decode("utf-8"))


def github_headers(github_token: str) -> dict[str, str]:
    headers = {
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if github_token:
        headers["Authorization"] = f"Bearer {github_token}"
    return headers


def validate_zip_member_path(raw_name: str) -> list[str]:
    if not raw_name or "\x00" in raw_name:
        raise ValueError(f"Invalid empty or NUL zip member name: {raw_name!r}")
    if raw_name.startswith("/") or raw_name.startswith("\\"):
        raise ValueError(f"Zip-Slip absolute path rejected: {raw_name!r}")
    normalized = raw_name.replace("\\", "/")
    parts = [p for p in normalized.split("/") if p and p != "."]
    if not parts:
        raise ValueError(f"Empty normalized zip path: {raw_name!r}")
    for seg in parts:
        if seg == "..":
            raise ValueError(f"Zip-Slip traversal rejected: {raw_name!r}")
    if ":" in parts[0] and (len(parts[0]) >= 2 and parts[0][1] == ":"):
        raise ValueError(f"Zip-Slip drive prefix rejected: {raw_name!r}")
    if re.match(r"^[A-Za-z]:", normalized):
        raise ValueError(f"Zip-Slip drive prefix rejected: {raw_name!r}")
    return parts


def inspect_and_validate_plugin_zip(
    zip_bytes: bytes,
    fallback_version: str = "",
    fallback_name: str = "",
    fallback_author: str = "",
    fallback_description: str = "",
) -> ValidatedZipMetadata:
    """Validate Zip-Slip/symlink safety and extract Decky plugin.json metadata."""
    if not zip_bytes:
        raise ValueError("ZIP payload is empty")

    with zipfile.ZipFile(io.BytesIO(zip_bytes), "r") as zf:
        infos = zf.infolist()
        if not infos:
            raise ValueError("ZIP archive contains no entries")

        top_dirs: set[str] = set()
        member_map: dict[str, zipfile.ZipInfo] = {}

        for info in infos:
            if info.is_dir() and info.filename.replace("\\", "/").strip("/") in ("", "."):
                continue
            parts = validate_zip_member_path(info.filename)

            # Reject symlinks embedded inside ZIP archives
            unix_mode = info.external_attr >> 16
            if stat.S_ISLNK(unix_mode):
                raise ValueError(f"Symlink entry rejected in plugin ZIP: {info.filename!r}")

            if parts[0] == "__MACOSX":
                continue
            if len(parts) == 1 and not info.is_dir():
                if parts[0] == ".DS_Store":
                    continue
                raise ValueError(
                    f"Plugin ZIP must contain a single top-level directory, found root file: {info.filename!r}"
                )

            top_dirs.add(parts[0])
            canonical = "/".join(parts)
            if not info.is_dir():
                member_map[canonical] = info

        if len(top_dirs) != 1:
            raise ValueError(
                f"Plugin ZIP must have exactly 1 top-level directory, found {sorted(top_dirs)}"
            )

        plugin_dir = next(iter(top_dirs))
        if not SAFE_DIR_RE.fullmatch(plugin_dir) or ".." in plugin_dir:
            raise ValueError(f"Unsafe plugin top-level directory name: {plugin_dir!r}")

        plugin_json_key = f"{plugin_dir}/plugin.json"
        if plugin_json_key not in member_map:
            raise ValueError(f"Missing required {plugin_json_key} inside plugin ZIP")

        dist_index_key = f"{plugin_dir}/dist/index.js"
        if dist_index_key not in member_map:
            raise ValueError(
                f"Missing compiled frontend {dist_index_key} (refusing unbuilt source archive)"
            )

        plugin_json_raw = zf.read(member_map[plugin_json_key]).decode("utf-8")
        plugin_json = json.loads(plugin_json_raw)
        if not isinstance(plugin_json, dict):
            raise ValueError(f"{plugin_json_key} is not a JSON object")

        raw_flags = plugin_json.get("flags") or []
        if not isinstance(raw_flags, list):
            raw_flags = []
        flags = [str(f).strip() for f in raw_flags if isinstance(f, str) and f.strip()]
        requires_root = any(f.lower() == "root" for f in flags)

        version_candidate = ""
        if isinstance(plugin_json.get("version"), str) and plugin_json["version"].strip():
            version_candidate = plugin_json["version"].strip()

        if not version_candidate:
            pkg_key = f"{plugin_dir}/package.json"
            if pkg_key in member_map:
                try:
                    pkg_json = json.loads(zf.read(member_map[pkg_key]).decode("utf-8"))
                    if isinstance(pkg_json, dict) and isinstance(pkg_json.get("version"), str):
                        version_candidate = pkg_json["version"].strip()
                except Exception:
                    pass

        if not version_candidate:
            version_candidate = fallback_version

        version = normalize_display_version(version_candidate)

        name = str(plugin_json.get("name") or "").strip() or fallback_name or plugin_dir
        author = str(plugin_json.get("author") or "").strip() or fallback_author or "Unknown"

        publish_obj = plugin_json.get("publish")
        publish_desc = ""
        if isinstance(publish_obj, dict) and isinstance(publish_obj.get("description"), str):
            publish_desc = publish_obj["description"].strip()
        description = publish_desc or fallback_description

        return ValidatedZipMetadata(
            plugin_dir=plugin_dir,
            name=name,
            author=author,
            version=version,
            description=description,
            flags=flags,
            requires_root=requires_root,
        )


def fetch_decky_store_index() -> dict[str, dict]:
    """Fetch Decky Store plugin catalog once and index by lowercased name."""
    raw = http_get_json(DECKY_STORE_CATALOG_URL, timeout=30)
    if not isinstance(raw, list):
        raise RuntimeError("Unexpected Decky Store catalog payload (expected JSON array)")

    by_name: dict[str, dict] = {}
    for entry in raw:
        if not isinstance(entry, dict):
            continue
        name = str(entry.get("name") or "").strip()
        if not name:
            continue
        key = name.lower()
        existing = by_name.get(key)
        # Prefer visible entries if duplicate names exist
        if existing is None or (entry.get("visible") and not existing.get("visible")):
            by_name[key] = entry
    return by_name


def resolve_store_plugin(
    spec: CuratedPluginSpec,
    store_index: dict[str, dict],
) -> tuple[bytes, ValidatedZipMetadata, str]:
    lookup_name = (spec.store_name or spec.name).strip().lower()
    entry = store_index.get(lookup_name)
    if not entry:
        raise RuntimeError(
            f"Plugin '{spec.store_name or spec.name}' not found in Decky Store catalog"
        )

    versions = entry.get("versions")
    if not isinstance(versions, list) or not versions:
        raise RuntimeError(f"Plugin '{spec.id}' has no published versions in Decky Store")

    chosen_ver: dict | None = None
    for ver in versions:
        if not isinstance(ver, dict):
            continue
        h = str(ver.get("hash") or "").strip()
        if SHA256_HEX_RE.fullmatch(h):
            chosen_ver = ver
            break

    if chosen_ver is None:
        raise RuntimeError(f"Plugin '{spec.id}' has no valid SHA-256 version hash in Decky Store")

    expected_hash = str(chosen_ver["hash"]).strip().lower()
    store_version = str(chosen_ver.get("name") or "").strip()
    cdn_url = DECKY_STORE_CDN_TEMPLATE.format(hash=expected_hash)
    zip_bytes = http_get_bytes(cdn_url, timeout=120)

    actual_hash = sha256_bytes(zip_bytes)
    if actual_hash != expected_hash:
        raise RuntimeError(
            f"SHA-256 mismatch for '{spec.id}' from Decky CDN: "
            f"expected={expected_hash}, actual={actual_hash}"
        )

    store_author = str(entry.get("author") or "").strip() or spec.repo.split("/")[0]
    store_desc = str(entry.get("description") or "").strip()
    meta = inspect_and_validate_plugin_zip(
        zip_bytes,
        fallback_version=store_version,
        fallback_name=spec.name,
        fallback_author=store_author,
        fallback_description=store_desc or spec.summary,
    )
    # Decky Store version string is authoritative when plugin.json lacks version
    if store_version and meta.version == "0.0.0":
        meta.version = normalize_display_version(store_version)

    upstream_ref = f"decky-store:{store_version or meta.version} ({expected_hash[:12]})"
    return zip_bytes, meta, upstream_ref


def score_github_zip_asset(spec: CuratedPluginSpec, asset_name: str) -> tuple[int, str]:
    lower = asset_name.lower()
    score = 0
    if "decky" in lower:
        score += 10
    if spec.id.replace("-", "") in lower.replace("-", "").replace("_", ""):
        score += 15
    repo_name = spec.repo.split("/")[-1].lower()
    if repo_name in lower:
        score += 12
    for bad in ("source", "src", "debug", "symbol", "windows", "win64", "macos", "darwin"):
        if bad in lower:
            score -= 50
    return (-score, lower)


def resolve_github_release_plugin(
    spec: CuratedPluginSpec,
    github_token: str,
) -> tuple[bytes, ValidatedZipMetadata, str]:
    headers = github_headers(github_token)
    releases_to_try: list[dict] = []

    latest_url = f"{GITHUB_API_BASE}/repos/{spec.repo}/releases/latest"
    try:
        latest = http_get_json(latest_url, headers=headers, timeout=30)
        if isinstance(latest, dict) and latest.get("tag_name"):
            releases_to_try.append(latest)
    except Exception as e:
        print(
            f"[warn] {spec.id}: /releases/latest unavailable ({e}); falling back to /releases",
            file=sys.stderr,
        )

    if not releases_to_try:
        list_url = f"{GITHUB_API_BASE}/repos/{spec.repo}/releases?per_page=5"
        rel_list = http_get_json(list_url, headers=headers, timeout=30)
        if isinstance(rel_list, list):
            # Prefer non-draft, non-prerelease first; fall back to non-draft prerelease only if none exist
            stable = [
                r
                for r in rel_list
                if isinstance(r, dict) and not r.get("draft") and not r.get("prerelease")
            ]
            pre = [
                r
                for r in rel_list
                if isinstance(r, dict) and not r.get("draft") and r.get("prerelease")
            ]
            releases_to_try.extend(stable or pre)

    if not releases_to_try:
        raise RuntimeError(f"No GitHub releases found for {spec.repo}")

    last_err: Exception | None = None
    for rel in releases_to_try:
        tag_name = str(rel.get("tag_name") or "").strip()
        assets = rel.get("assets") or []
        if not isinstance(assets, list):
            continue

        zip_assets = [
            a
            for a in assets
            if isinstance(a, dict)
            and str(a.get("name") or "").lower().endswith(".zip")
            and str(a.get("browser_download_url") or "").startswith("https://")
        ]
        zip_assets.sort(key=lambda a: score_github_zip_asset(spec, str(a.get("name") or "")))

        for asset in zip_assets:
            dl_url = str(asset["browser_download_url"]).strip()
            asset_name = str(asset["name"]).strip()
            try:
                # Never forward GITHUB_TOKEN to external CDN hosts; download public release asset cleanly
                zip_bytes = http_get_bytes(dl_url, timeout=120)
                meta = inspect_and_validate_plugin_zip(
                    zip_bytes,
                    fallback_version=tag_name,
                    fallback_name=spec.name,
                    fallback_author=spec.repo.split("/")[0],
                    fallback_description=spec.summary,
                )
                return zip_bytes, meta, f"github-release:{tag_name} ({asset_name})"
            except Exception as e:
                last_err = e
                print(
                    f"[warn] {spec.id}: skipping GitHub asset '{asset_name}': {e}",
                    file=sys.stderr,
                )

    raise RuntimeError(
        f"No valid compiled Decky plugin .zip asset found in GitHub releases for {spec.repo}: {last_err}"
    )


def render_attribution_md(
    generated_at: str,
    tag: str,
    plugin_entries: list[dict],
    upstream_refs: dict[str, str],
) -> str:
    lines = [
        "# LinDeck Curated Decky Plugin Catalog — Attribution & Licenses",
        "",
        f"- **Catalog Tag**: `{tag}`",
        f"- **Generated At (UTC)**: `{generated_at}`",
        f"- **Mirrored Plugins**: `{len(plugin_entries)}` (strictly OSI-licensed open-source plugins only)",
        "",
        "LinDeck mirrors unmodified compiled plugin archives strictly to improve download",
        "reliability for Steam Deck users on direct connections. All copyright, trademarks,",
        "and source code remain the property of their respective upstream authors.",
        "Complete corresponding source code for every GPL/BSD/MIT plugin is available at the",
        "upstream repository links listed below.",
        "",
        "| Plugin | Version | License | Author | Upstream Repository | Upstream Ref | Mirror Archive | SHA-256 |",
        "| --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for item in plugin_entries:
        ref = upstream_refs.get(item["id"], item["version"])
        repo_short = item["upstream_url"].removeprefix("https://github.com/")
        lines.append(
            f"| {item['name']} (`{item['id']}`) "
            f"| `{item['version']}` "
            f"| `{item['license']}` "
            f"| {item['author']} "
            f"| [{repo_short}]({item['upstream_url']}) "
            f"| `{ref}` "
            f"| `{item['zip_name']}` "
            f"| `{item['sha256'][:16]}…` |"
        )
    lines.append("")
    lines.append(
        "> Full 64-character SHA-256 digests are published in `PLUGINS_SHA256SUMS.txt` "
        "and `plugins-catalog.json`."
    )
    lines.append("")
    return "\n".join(lines)


def write_file_atomic(dest: Path, data: bytes) -> None:
    tmp = dest.with_name(f".{dest.name}.tmp")
    tmp.write_bytes(data)
    os.replace(tmp, dest)


def build_catalog(
    output_dir: Path,
    tag: str,
    min_plugins: int,
    github_token: str,
) -> Path:
    verify_curated_licenses()
    output_dir.mkdir(parents=True, exist_ok=True)

    # Remove stale zip files from a prior local build in the same output dir
    for old_zip in output_dir.glob("*.zip"):
        old_zip.unlink()

    store_index: dict[str, dict] = {}
    try:
        print(f"Fetching Decky Store catalog from {DECKY_STORE_CATALOG_URL} ...")
        store_index = fetch_decky_store_index()
        print(f"Loaded {len(store_index)} entries from Decky Store.")
    except Exception as e:
        print(
            f"[warn] Failed to fetch Decky Store catalog ({e}); store plugins will be skipped.",
            file=sys.stderr,
        )

    plugin_entries: list[dict] = []
    upstream_refs: dict[str, str] = {}
    checksum_targets: list[Path] = []
    failures: list[str] = []

    for spec in CURATED_PLUGINS:
        try:
            if spec.source_type == "decky_store":
                if not store_index:
                    raise RuntimeError("Decky Store catalog unavailable")
                zip_bytes, meta, upstream_ref = resolve_store_plugin(spec, store_index)
            elif spec.source_type == "github":
                zip_bytes, meta, upstream_ref = resolve_github_release_plugin(spec, github_token)
            else:
                raise ValueError(f"Unsupported source_type: {spec.source_type}")

            safe_ver = sanitize_version_for_filename(meta.version)
            zip_name = f"{spec.id}-{safe_ver}.zip"
            zip_path = output_dir / zip_name
            write_file_atomic(zip_path, zip_bytes)

            digest = sha256_bytes(zip_bytes)
            size_bytes = len(zip_bytes)
            entry = {
                "id": spec.id,
                "plugin_dir": meta.plugin_dir,
                "name": spec.name,
                "zh_name": spec.zh_name,
                "category": spec.category,
                "summary": spec.summary,
                "description": meta.description or spec.summary,
                "author": meta.author,
                "license": spec.license,
                "upstream_url": spec.upstream_url,
                "version": meta.version,
                "zip_name": zip_name,
                "sha256": digest,
                "size_bytes": size_bytes,
                "requires_root": meta.requires_root,
            }
            plugin_entries.append(entry)
            upstream_refs[spec.id] = upstream_ref
            checksum_targets.append(zip_path)
            print(
                f"[ok] {spec.id} -> {zip_name} ({size_bytes} bytes, "
                f"dir={meta.plugin_dir}, root={meta.requires_root}, sha256={digest[:12]}...)"
            )
        except Exception as e:
            failures.append(f"{spec.id}: {e}")
            print(f"[warn] Failed to sync plugin '{spec.id}': {e}", file=sys.stderr)

    if len(plugin_entries) < min_plugins:
        raise RuntimeError(
            f"Only {len(plugin_entries)}/{len(CURATED_PLUGINS)} plugins succeeded "
            f"(minimum required: {min_plugins}). Failures: {'; '.join(failures)}"
        )

    generated_at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    catalog_doc = {
        "schema_version": CATALOG_SCHEMA_VERSION,
        "generated_at": generated_at,
        "tag": tag,
        "plugins": plugin_entries,
    }
    catalog_path = output_dir / "plugins-catalog.json"
    catalog_bytes = (json.dumps(catalog_doc, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    write_file_atomic(catalog_path, catalog_bytes)

    attribution_path = output_dir / "ATTRIBUTION.md"
    attribution_text = render_attribution_md(generated_at, tag, plugin_entries, upstream_refs)
    write_file_atomic(attribution_path, attribution_text.encode("utf-8"))

    # Standard `<sha256>  <filename>` manifest including plugins-catalog.json and every .zip
    manifest_lines = [f"{sha256_file(catalog_path)}  {catalog_path.name}"]
    for zp in sorted(checksum_targets, key=lambda p: p.name):
        manifest_lines.append(f"{sha256_file(zp)}  {zp.name}")
    sums_path = output_dir / "PLUGINS_SHA256SUMS.txt"
    write_file_atomic(sums_path, ("\n".join(manifest_lines) + "\n").encode("utf-8"))

    print(
        f"Built catalog in {output_dir}: {len(plugin_entries)}/{len(CURATED_PLUGINS)} plugins "
        f"({len(failures)} warning(s))."
    )
    return output_dir


# ---------------------------------------------------------------------------
# GitCode Release v5 Sync (matches scripts/sync_gitcode_release.py)
# ---------------------------------------------------------------------------


def gitcode_api_request(
    method: str,
    url: str,
    token: str,
    payload: dict | None = None,
) -> tuple[int, str]:
    ensure_https_url(url)
    headers = {
        "Accept": "application/json",
        "Authorization": f"Bearer {token}",
        "User-Agent": USER_AGENT,
    }
    data = None
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"

    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            return resp.status, resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", errors="replace")
        return e.code, body


def ensure_gitcode_prerelease(
    owner_repo: str,
    tag: str,
    token: str,
    release_body: str,
) -> dict:
    encoded_tag = urllib.parse.quote(tag, safe="")
    check_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, body = gitcode_api_request("GET", check_url, token)
    if status == 200:
        print(f"GitCode release '{tag}' already exists.")
        try:
            existing = json.loads(body)
        except json.JSONDecodeError:
            existing = {}

        # Best-effort PATCH to keep prerelease=true and refresh notes
        release_id = existing.get("id") if isinstance(existing, dict) else None
        if release_id is not None:
            patch_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}"
            patch_payload = {
                "tag_name": tag,
                "name": "LinDeck Decky Plugin Catalog Mirror",
                "body": release_body[:30000],
                "prerelease": True,
            }
            p_status, _ = gitcode_api_request("PATCH", patch_url, token, patch_payload)
            if p_status in (200, 201):
                print(f"Updated GitCode release '{tag}' metadata (prerelease=true).")
        return existing if isinstance(existing, dict) else {}

    create_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases"
    payload = {
        "tag_name": tag,
        "target_commitish": "main",
        "name": "LinDeck Decky Plugin Catalog Mirror",
        "body": release_body[:30000],
        "prerelease": True,
    }
    status, body = gitcode_api_request("POST", create_url, token, payload)
    if status in (200, 201):
        print(f"Created GitCode prerelease '{tag}'.")
        try:
            parsed = json.loads(body)
            return parsed if isinstance(parsed, dict) else {}
        except json.JSONDecodeError:
            return {}
    if status == 409 or "already exist" in body.lower():
        print(f"GitCode release '{tag}' already exists (409).")
        return {}
    raise RuntimeError(
        f"Failed to create GitCode release '{tag}': HTTP {status} - {body[:400]}"
    )


def cleanup_gitcode_existing_attachments(
    owner_repo: str,
    release_obj: dict,
    target_filenames: set[str],
    token: str,
) -> None:
    """Best-effort deletion of duplicate or stale attachments before re-uploading."""
    release_id = release_obj.get("id")
    if release_id is None:
        return

    candidates: list[dict] = []
    for key in ("attach_files", "assets"):
        items = release_obj.get(key)
        if isinstance(items, list):
            candidates.extend(i for i in items if isinstance(i, dict))

    if not candidates:
        list_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}/attach_files"
        l_status, l_body = gitcode_api_request("GET", list_url, token)
        if l_status == 200:
            try:
                parsed = json.loads(l_body)
                if isinstance(parsed, list):
                    candidates.extend(i for i in parsed if isinstance(i, dict))
            except json.JSONDecodeError:
                pass

    seen_ids: set[str] = set()
    for item in candidates:
        att_id = item.get("id") or item.get("attach_file_id")
        att_name = str(item.get("file_name") or item.get("name") or "").strip()
        if att_id is None or not att_name:
            continue
        att_id_str = str(att_id)
        if att_id_str in seen_ids:
            continue

        # Delete matching filenames (to avoid duplicates) and obsolete .zip archives
        should_delete = att_name in target_filenames or (
            att_name.endswith(".zip") and att_name not in target_filenames
        )
        if not should_delete:
            continue
        seen_ids.add(att_id_str)

        deleted = False
        for del_url in (
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}/attach_files/{att_id_str}",
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/assets/{att_id_str}",
        ):
            status, _ = gitcode_api_request("DELETE", del_url, token)
            if status in (200, 204):
                print(f"Deleted existing GitCode attachment '{att_name}' (id={att_id_str}).")
                deleted = True
                break
        if not deleted:
            print(
                f"[info] Could not delete existing GitCode attachment '{att_name}' "
                f"(id={att_id_str}); proceeding with fresh upload."
            )


def request_gitcode_upload_url(
    owner_repo: str,
    tag: str,
    filename: str,
    token: str,
) -> tuple[str, dict]:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(filename, safe="")

    last_err = ""
    for param_key in ("file_name", "name"):
        url = (
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/upload_url"
            f"?{param_key}={encoded_name}"
        )
        status, body = gitcode_api_request("GET", url, token)
        if status == 200:
            parsed = json.loads(body)
            upload_url = parsed.get("url") or parsed.get("upload_url")
            headers = parsed.get("headers") or {}
            if upload_url:
                return upload_url, headers
        last_err = f"HTTP {status} ({param_key}): {body[:300]}"

    raise RuntimeError(f"Could not obtain GitCode upload_url for {filename}: {last_err}")


def upload_file_via_curl(upload_url: str, headers: dict, file_path: Path) -> None:
    ensure_https_url(upload_url)
    size = file_path.stat().st_size
    cmd = [
        "curl",
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        "300",
        "-X",
        "PUT",
    ]
    has_ct = False
    for k, v in headers.items():
        if str(k).lower() == "content-type":
            has_ct = True
        cmd.extend(["-H", f"{k}: {v}"])
    if not has_ct:
        cmd.extend(["-H", "Content-Type: application/octet-stream"])
    cmd.extend(["--upload-file", str(file_path), upload_url])

    last_err = ""
    for attempt in range(2):
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode == 0:
            print(f"Uploaded {file_path.name} ({size} bytes) to GitCode.")
            return
        last_err = f"exit={proc.returncode} stderr={proc.stderr.strip()[:300]}"
        if attempt == 0:
            time.sleep(2.0)

    raise RuntimeError(f"Failed to PUT {file_path.name}: {last_err}")


def collect_upload_files(asset_dir: Path) -> list[Path]:
    catalog_file = asset_dir / "plugins-catalog.json"
    sums_file = asset_dir / "PLUGINS_SHA256SUMS.txt"
    attr_file = asset_dir / "ATTRIBUTION.md"
    zips = sorted(asset_dir.glob("*.zip"), key=lambda p: p.name)

    if not catalog_file.is_file():
        raise FileNotFoundError(f"Missing {catalog_file}")
    if not sums_file.is_file():
        raise FileNotFoundError(f"Missing {sums_file}")
    if not zips:
        raise FileNotFoundError(f"No .zip plugin archives found in {asset_dir}")

    # Upload ZIP archives first, metadata next, and plugins-catalog.json LAST for atomic visibility
    ordered: list[Path] = list(zips)
    if attr_file.is_file():
        ordered.append(attr_file)
    ordered.append(sums_file)
    ordered.append(catalog_file)
    return ordered


def sync_directory_to_gitcode(asset_dir: Path, owner_repo: str, tag: str) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        print("GITCODE_TOKEN is not set; skipping GitCode plugins-catalog sync.")
        return

    cleaned_repo = owner_repo.strip().strip("/")
    if not OWNER_REPO_RE.fullmatch(cleaned_repo):
        raise ValueError(f"Invalid GitCode owner/repo slug: {owner_repo!r}")

    files = collect_upload_files(asset_dir)
    attr_path = asset_dir / "ATTRIBUTION.md"
    release_body = (
        attr_path.read_text(encoding="utf-8")
        if attr_path.is_file()
        else "LinDeck curated OSI-licensed Decky plugin catalog mirror (prerelease)."
    )

    release_obj = ensure_gitcode_prerelease(cleaned_repo, tag, token, release_body)
    cleanup_gitcode_existing_attachments(
        cleaned_repo,
        release_obj,
        {f.name for f in files},
        token,
    )

    for f in files:
        upload_url, headers = request_gitcode_upload_url(cleaned_repo, tag, f.name, token)
        upload_file_via_curl(upload_url, headers, f)

    print(
        f"Successfully synced {len(files)} file(s) to GitCode {cleaned_repo}@{tag} (prerelease)."
    )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Build and sync LinDeck curated OSI-licensed Decky plugin catalog."
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=None,
        help="Directory to download, validate, and generate catalog files into.",
    )
    parser.add_argument(
        "--upload-only-dir",
        type=Path,
        default=None,
        help="Skip fetching upstream plugins; upload an already-built directory.",
    )
    parser.add_argument(
        "--sync-gitcode",
        type=str,
        default="",
        help="Optional GitCode owner/repo (e.g. alltogether/lindeck) to publish prerelease assets.",
    )
    parser.add_argument(
        "--tag",
        type=str,
        default=DEFAULT_TAG,
        help=f"Release tag name (default: {DEFAULT_TAG}).",
    )
    parser.add_argument(
        "--min-plugins",
        type=int,
        default=DEFAULT_MIN_PLUGINS,
        help=f"Minimum number of plugins that must succeed (default: {DEFAULT_MIN_PLUGINS}).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    if args.output_dir is None and args.upload_only_dir is None:
        print(
            "Error: specify either --output-dir <dir> or --upload-only-dir <dir>.",
            file=sys.stderr,
        )
        return 2
    if args.output_dir is not None and args.upload_only_dir is not None:
        print(
            "Error: --output-dir and --upload-only-dir are mutually exclusive.",
            file=sys.stderr,
        )
        return 2

    if args.upload_only_dir is not None:
        asset_dir = args.upload_only_dir
        if not asset_dir.is_dir():
            print(f"Error: upload directory does not exist: {asset_dir}", file=sys.stderr)
            return 1
    else:
        github_token = os.environ.get("GITHUB_TOKEN", "").strip()
        asset_dir = build_catalog(
            output_dir=args.output_dir,
            tag=args.tag,
            min_plugins=args.min_plugins,
            github_token=github_token,
        )

    if args.sync_gitcode.strip():
        sync_directory_to_gitcode(asset_dir, args.sync_gitcode.strip(), args.tag)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
