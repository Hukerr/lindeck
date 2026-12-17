#!/usr/bin/env python3
"""Build and publish LinDeck's verified open-source Native Ports mirror.

Mirrors strictly open-source Linux x86_64 runtimes and free companion assets to
GitCode (CN primary) and GitHub under release tag `native-ports`:
  - DevilutionX (Diablo 1 open-source engine):
      * devilutionx-linux-x86_64.appimage   (from diasurgical/DevilutionX)
      * devilutionx-fonts.mpq               (CJK font pack from diasurgical/devilutionx-assets)
      * devilutionx-spawn.mpq               (Official free Diablo Shareware demo from devilutionx-assets)
  - Ship of Harkinian - Simplified Chinese Fork (Ocarina of Time):
      * soh-cn-linux-x86_64.appimage        (extracted from wonderfulnx/Shipwright-CN Linux zip)
      * soh-cn-chinese_font_hd.o2r          (optional HD CJK font mod from wonderfulnx/Shipwright-CN)
      * soh-cn-chinese_menu_hd.o2r          (optional HD Chinese UI mod from wonderfulnx/Shipwright-CN)
  - Ship of Harkinian - Upstream Official (Ocarina of Time):
      * soh-upstream-linux-x86_64.appimage  (from HarbourMasters/Shipwright)

No game ROM or retail DIABDAT.MPQ is included.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import shutil
import stat
import struct
import subprocess
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

if __package__:
    from . import sync_decky_plugins as gitcode
else:
    import sync_decky_plugins as gitcode

MANIFEST_SCHEMA_VERSION = 1
DEFAULT_TAG = "native-ports"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"

DEFAULT_DEVILUTIONX_REPO = "diasurgical/DevilutionX"
DEFAULT_DEVILUTIONX_ASSETS_REPO = "diasurgical/devilutionx-assets"
DEFAULT_SOH_CN_REPO = "wonderfulnx/Shipwright-CN"
DEFAULT_SOH_UPSTREAM_REPO = "HarbourMasters/Shipwright"

MANIFEST_FILENAME = "native-ports.json"
SUMS_FILENAME = "NATIVE_PORTS_SHA256SUMS.txt"
ATTRIBUTION_FILENAME = "ATTRIBUTION.md"
RELEASE_TITLE = "LinDeck Native Ports Mirror (Ship of Harkinian & DevilutionX)"
ASSET_NAMES = {
    ("devilutionx", "runtime"): "devilutionx-linux-x86_64.appimage",
    ("devilutionx", "fonts_mpq"): "devilutionx-fonts.mpq",
    ("devilutionx", "spawn_mpq"): "devilutionx-spawn.mpq",
    ("soh-cn", "runtime"): "soh-cn-linux-x86_64.appimage",
    ("soh-cn", "hd_font_o2r"): "soh-cn-chinese_font_hd.o2r",
    ("soh-cn", "hd_menu_o2r"): "soh-cn-chinese_menu_hd.o2r",
    ("soh-upstream", "runtime"): "soh-upstream-linux-x86_64.appimage",
}

GITHUB_API_BASE = "https://api.github.com"
USER_AGENT = "LinDeck-NativePorts-Mirror/1.0"

ELF_MAGIC = b"\x7fELF"
ELF_CLASS_64 = 2
ELF_DATA_LSB = 1
ELF_MACHINE_X86_64 = 62
MPQ_MAGIC = b"MPQ\x1a"
ZIP_MAGIC = b"PK\x03\x04"

HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")

MIN_APPIMAGE_BYTES = 5 * 1024 * 1024
MAX_APPIMAGE_BYTES = 180 * 1024 * 1024
MIN_MPQ_BYTES = 1 * 1024 * 1024
MAX_MPQ_BYTES = 95 * 1024 * 1024
MIN_O2R_BYTES = 64 * 1024
MAX_O2R_BYTES = 95 * 1024 * 1024
MAX_ZIP_ENTRIES = 10_000
MAX_ZIP_UNCOMPRESSED_BYTES = 200 * 1024 * 1024

ALLOWED_DOWNLOAD_HOSTS = {
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
}


def sha256_file(path: Path) -> tuple[str, int]:
    h = hashlib.sha256()
    total = 0
    with path.open("rb") as f:
        while True:
            chunk = f.read(256 * 1024)
            if not chunk:
                break
            total += len(chunk)
            h.update(chunk)
    return h.hexdigest().lower(), total


def verify_sha256(actual: str, expected: str, label: str) -> None:
    a = actual.strip().lower()
    e = expected.strip().lower()
    if e.startswith("sha256:"):
        e = e[len("sha256:") :].strip()
    if not HEX64_RE.fullmatch(a) or not HEX64_RE.fullmatch(e):
        raise ValueError(f"Malformed SHA-256 digest for {label}")
    if not hmac.compare_digest(a, e):
        raise ValueError(f"SHA-256 mismatch for {label}: got {a}, expected {e}")


def validate_elf64_x86_64(
    path: Path,
    *,
    min_bytes: int = MIN_APPIMAGE_BYTES,
    max_bytes: int = MAX_APPIMAGE_BYTES,
) -> int:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Refusing symlink or non-regular ELF file: {path}")
    size = path.stat().st_size
    if size < min_bytes or size > max_bytes:
        raise ValueError(f"ELF file {path.name} size {size} out of bounds [{min_bytes}, {max_bytes}]")
    with path.open("rb") as f:
        hdr = f.read(64)
    if len(hdr) < 64 or hdr[0:4] != ELF_MAGIC:
        raise ValueError(f"{path.name} missing ELF magic")
    if hdr[4] != ELF_CLASS_64 or hdr[5] != ELF_DATA_LSB:
        raise ValueError(f"{path.name} is not little-endian ELF64")
    e_machine = struct.unpack_from("<H", hdr, 18)[0]
    if e_machine != ELF_MACHINE_X86_64:
        raise ValueError(f"{path.name} unexpected e_machine={e_machine} (expected x86_64=62)")
    return size


def validate_mpq_file(
    path: Path,
    *,
    min_bytes: int = MIN_MPQ_BYTES,
    max_bytes: int = MAX_MPQ_BYTES,
) -> int:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Refusing symlink or non-regular MPQ file: {path}")
    size = path.stat().st_size
    if size < min_bytes or size > max_bytes:
        raise ValueError(f"MPQ file {path.name} size {size} out of bounds [{min_bytes}, {max_bytes}]")
    with path.open("rb") as f:
        magic = f.read(4)
    if magic != MPQ_MAGIC:
        raise ValueError(f"{path.name} missing MPQ\\x1a magic header (got {magic!r})")
    return size


def validate_o2r_file(
    path: Path,
    *,
    min_bytes: int = MIN_O2R_BYTES,
    max_bytes: int = MAX_O2R_BYTES,
) -> int:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Refusing symlink or non-regular O2R file: {path}")
    size = path.stat().st_size
    if size < min_bytes or size > max_bytes:
        raise ValueError(f"O2R file {path.name} size {size} out of bounds [{min_bytes}, {max_bytes}]")
    with path.open("rb") as f:
        magic = f.read(4)
    if magic != ZIP_MAGIC:
        raise ValueError(f"{path.name} is not a valid ZIP-based O2R archive (got {magic!r})")
    with zipfile.ZipFile(path, "r") as zf:
        infos = zf.infolist()
        if not infos or len(infos) > MAX_ZIP_ENTRIES:
            raise ValueError(f"{path.name} has invalid entry count: {len(infos)}")
        total_uncompressed = 0
        for info in infos:
            unix_mode = (info.external_attr >> 16) & 0o170000
            if unix_mode == stat.S_IFLNK:
                raise ValueError(f"{path.name} contains disallowed symlink entry: {info.filename}")
            norm = info.filename.replace("\\", "/")
            if norm.startswith("/") or ".." in norm.split("/") or re.match(r"^[a-zA-Z]:", norm):
                raise ValueError(f"{path.name} contains unsafe entry path: {info.filename}")
            total_uncompressed += info.file_size
            if total_uncompressed > MAX_ZIP_UNCOMPRESSED_BYTES:
                raise ValueError(f"{path.name} uncompressed payload exceeds safety cap")
    return size


def extract_single_matching_from_zip(
    zip_path: Path,
    dest_path: Path,
    suffix_lower: str,
    *,
    max_uncompressed_bytes: int = MAX_ZIP_UNCOMPRESSED_BYTES,
) -> Path:
    if zip_path.is_symlink() or not zip_path.is_file():
        raise ValueError(f"Refusing symlink or non-regular zip: {zip_path}")
    with zipfile.ZipFile(zip_path, "r") as zf:
        infos = zf.infolist()
        if len(infos) > MAX_ZIP_ENTRIES:
            raise ValueError(f"Zip {zip_path.name} exceeds entry cap")
        matches: list[zipfile.ZipInfo] = []
        total_uncompressed = 0
        for info in infos:
            unix_mode = (info.external_attr >> 16) & 0o170000
            if unix_mode == stat.S_IFLNK:
                raise ValueError(f"Refusing symlink entry in {zip_path.name}: {info.filename}")
            norm = info.filename.replace("\\", "/")
            if norm.startswith("/") or ".." in norm.split("/") or re.match(r"^[a-zA-Z]:", norm):
                raise ValueError(f"Unsafe entry path in {zip_path.name}: {info.filename}")
            total_uncompressed += info.file_size
            if total_uncompressed > max_uncompressed_bytes:
                raise ValueError(f"Zip {zip_path.name} exceeds uncompressed safety cap")
            if not info.is_dir() and norm.lower().endswith(suffix_lower.lower()):
                matches.append(info)
        if not matches:
            raise ValueError(f"No entry ending with {suffix_lower!r} found in {zip_path.name}")
        target_info = max(matches, key=lambda i: i.file_size)
        dest_path.parent.mkdir(parents=True, exist_ok=True)
        tmp = dest_path.with_name(f".{dest_path.name}.{os.getpid()}.tmp")
        written = 0
        try:
            with zf.open(target_info, "r") as src, tmp.open("wb") as dst:
                while True:
                    chunk = src.read(256 * 1024)
                    if not chunk:
                        break
                    written += len(chunk)
                    if written > max_uncompressed_bytes:
                        raise ValueError("Extracted stream exceeded safety cap")
                    dst.write(chunk)
            tmp.replace(dest_path)
        except Exception:
            tmp.unlink(missing_ok=True)
            raise
    return dest_path


def make_asset_record(
    asset_name: str,
    size_bytes: int,
    sha256_hex: str,
    *,
    gitcode_repo: str,
    github_repo: str,
    tag: str,
) -> dict:
    if not HEX64_RE.fullmatch(sha256_hex):
        raise ValueError(f"Invalid SHA-256 hex for {asset_name}: {sha256_hex!r}")
    return {
        "asset_name": asset_name,
        "size_bytes": size_bytes,
        "sha256": sha256_hex.lower(),
        "download_url_gitcode": f"https://gitcode.com/{gitcode_repo}/releases/download/{tag}/{asset_name}",
        "download_url_github": f"https://github.com/{github_repo}/releases/download/{tag}/{asset_name}",
    }


def _github_headers() -> dict[str, str]:
    headers = {"User-Agent": USER_AGENT, "Accept": "application/vnd.github+json"}
    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if token:
        headers["Authorization"] = f"Bearer {token}"
    return headers


def fetch_github_release(repo: str, tag_override: str = "") -> dict:
    if tag_override.strip():
        endpoint = f"{GITHUB_API_BASE}/repos/{repo}/releases/tags/{urllib.parse.quote(tag_override.strip())}"
    else:
        endpoint = f"{GITHUB_API_BASE}/repos/{repo}/releases/latest"
    req = urllib.request.Request(endpoint, headers=_github_headers())
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        if exc.code == 404 and not tag_override.strip():
            # Fallback to newest published release (e.g. repos that only tag rc/prereleases)
            list_req = urllib.request.Request(
                f"{GITHUB_API_BASE}/repos/{repo}/releases?per_page=5",
                headers=_github_headers(),
            )
            with urllib.request.urlopen(list_req, timeout=30) as resp:
                items = json.loads(resp.read().decode("utf-8"))
            for item in items:
                if isinstance(item, dict) and not item.get("draft"):
                    return item
        raise


def select_asset_by_predicate(release: dict, pred, label: str) -> dict:
    for asset in release.get("assets") or []:
        name = str(asset.get("name") or "")
        if pred(name):
            return asset
    raise ValueError(f"Could not locate {label} asset in release {release.get('tag_name')!r}")


def validate_download_url(url: str) -> None:
    parsed = urllib.parse.urlparse(url)
    if (parsed.scheme != "https" or parsed.hostname not in ALLOWED_DOWNLOAD_HOSTS
            or parsed.port not in (None, 443) or parsed.username is not None):
        raise ValueError(f"Refusing download from non-allowlisted host: {parsed.hostname}")


class DownloadRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        validate_download_url(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def download_release_asset(asset: dict, dest: Path, max_bytes: int) -> None:
    """Verify the original GitHub asset, including the *outer* ZIP, before extraction."""
    url = asset["browser_download_url"]
    validate_download_url(url)
    expected_size = asset.get("size")
    expected_digest = str(asset.get("digest") or "")
    if not isinstance(expected_size, int) or not 0 < expected_size <= max_bytes:
        raise ValueError(f"Invalid GitHub asset size for {dest.name}: {expected_size}")
    if not re.fullmatch(r"sha256:[a-fA-F0-9]{64}", expected_digest):
        raise ValueError(f"Missing or invalid GitHub SHA-256 digest for {dest.name}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(f".{dest.name}.{os.getpid()}.part")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    opener = urllib.request.build_opener(DownloadRedirectHandler())
    digest = hashlib.sha256()
    written = 0
    try:
        with opener.open(req, timeout=240) as resp, tmp.open("wb") as out:
            while True:
                chunk = resp.read(256 * 1024)
                if not chunk:
                    break
                written += len(chunk)
                if written > expected_size:
                    raise ValueError(f"Download exceeded expected size for {dest.name}")
                digest.update(chunk)
                out.write(chunk)
        if written != expected_size:
            raise ValueError(f"Truncated GitHub asset {dest.name}: {written} of {expected_size} bytes")
        verify_sha256(digest.hexdigest(), expected_digest, dest.name)
        tmp.replace(dest)
    except Exception:
        tmp.unlink(missing_ok=True)
        raise


def stage_native_ports_from_local(
    *,
    output_dir: Path,
    devilutionx_version: str,
    devilutionx_appimage: Path,
    devilutionx_assets_version: str,
    devilutionx_fonts_mpq: Path,
    devilutionx_spawn_mpq: Path,
    soh_cn_version: str,
    soh_cn_appimage: Path,
    soh_cn_hd_font_o2r: Path | None,
    soh_cn_hd_menu_o2r: Path | None,
    soh_upstream_version: str,
    soh_upstream_appimage: Path,
    gitcode_repo: str = DEFAULT_GITCODE_REPO,
    github_repo: str = DEFAULT_GITHUB_REPO,
    tag: str = DEFAULT_TAG,
    min_appimage_bytes: int = MIN_APPIMAGE_BYTES,
    min_mpq_bytes: int = MIN_MPQ_BYTES,
    min_o2r_bytes: int = MIN_O2R_BYTES,
) -> tuple[dict, list[Path]]:
    output_dir.mkdir(parents=True, exist_ok=True)
    staged_files: list[Path] = []
    sum_lines: list[str] = []

    def stage_one(src: Path, dest_name: str, validator) -> dict:
        validator(src)
        dest = output_dir / dest_name
        if src.resolve() != dest.resolve():
            shutil.copy2(src, dest)
        digest, size = sha256_file(dest)
        staged_files.append(dest)
        sum_lines.append(f"{digest}  {dest_name}")
        return make_asset_record(
            dest_name,
            size,
            digest,
            gitcode_repo=gitcode_repo,
            github_repo=github_repo,
            tag=tag,
        )

    dev_runtime = stage_one(
        devilutionx_appimage,
        ASSET_NAMES["devilutionx", "runtime"],
        lambda p: validate_elf64_x86_64(p, min_bytes=min_appimage_bytes),
    )
    dev_fonts = stage_one(
        devilutionx_fonts_mpq,
        ASSET_NAMES["devilutionx", "fonts_mpq"],
        lambda p: validate_mpq_file(p, min_bytes=min_mpq_bytes),
    )
    dev_spawn = stage_one(
        devilutionx_spawn_mpq,
        ASSET_NAMES["devilutionx", "spawn_mpq"],
        lambda p: validate_mpq_file(p, min_bytes=min_mpq_bytes),
    )
    soh_cn_runtime = stage_one(
        soh_cn_appimage,
        ASSET_NAMES["soh-cn", "runtime"],
        lambda p: validate_elf64_x86_64(p, min_bytes=min_appimage_bytes),
    )
    soh_cn_font = (
        stage_one(
            soh_cn_hd_font_o2r,
            ASSET_NAMES["soh-cn", "hd_font_o2r"],
            lambda p: validate_o2r_file(p, min_bytes=min_o2r_bytes),
        )
        if soh_cn_hd_font_o2r is not None
        else None
    )
    soh_cn_menu = (
        stage_one(
            soh_cn_hd_menu_o2r,
            ASSET_NAMES["soh-cn", "hd_menu_o2r"],
            lambda p: validate_o2r_file(p, min_bytes=min_o2r_bytes),
        )
        if soh_cn_hd_menu_o2r is not None
        else None
    )
    soh_up_runtime = stage_one(
        soh_upstream_appimage,
        ASSET_NAMES["soh-upstream", "runtime"],
        lambda p: validate_elf64_x86_64(p, min_bytes=min_appimage_bytes),
    )

    manifest = {
        "schema_version": MANIFEST_SCHEMA_VERSION,
        "tag": tag,
        "published_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "ports": {
            "devilutionx": {
                "version": devilutionx_version.strip(),
                "upstream_repo": DEFAULT_DEVILUTIONX_REPO,
                "assets_version": devilutionx_assets_version.strip(),
                "assets_upstream_repo": DEFAULT_DEVILUTIONX_ASSETS_REPO,
                "license": "Unlicense / Open-Source",
                "runtime": dev_runtime,
                "fonts_mpq": dev_fonts,
                "spawn_mpq": dev_spawn,
            },
            "soh-cn": {
                "version": soh_cn_version.strip(),
                "upstream_repo": DEFAULT_SOH_CN_REPO,
                "license": "MIT / Open-Source",
                "runtime": soh_cn_runtime,
                "hd_font_o2r": soh_cn_font,
                "hd_menu_o2r": soh_cn_menu,
            },
            "soh-upstream": {
                "version": soh_upstream_version.strip(),
                "upstream_repo": DEFAULT_SOH_UPSTREAM_REPO,
                "license": "MIT / Open-Source",
                "runtime": soh_up_runtime,
            },
        },
    }

    manifest_path = output_dir / MANIFEST_FILENAME
    sums_path = output_dir / SUMS_FILENAME
    attr_path = output_dir / ATTRIBUTION_FILENAME

    manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    sums_path.write_text("\n".join(sum_lines) + "\n", encoding="utf-8")
    attr_path.write_text(render_attribution(manifest), encoding="utf-8")

    staged_files.extend([manifest_path, sums_path, attr_path])
    return manifest, staged_files


def render_attribution(manifest: dict) -> str:
    ports = manifest["ports"]
    dev = ports["devilutionx"]
    soh_cn = ports["soh-cn"]
    soh_up = ports["soh-upstream"]
    mods = "".join(
        f"  - HD Chinese mod: `{item['asset_name']}` (SHA-256 `{item['sha256']}`)\n"
        for key in ("hd_font_o2r", "hd_menu_o2r")
        if (item := soh_cn.get(key))
    )
    return (
        "# LinDeck Open-Source Native Ports Mirror\n\n"
        "Includes Linux x86_64 engines and companion assets. No game ROMs or retail `DIABDAT.MPQ` files are included.\n\n"
        "## Mirrored Components\n\n"
        f"- **DevilutionX** (`{dev['upstream_repo']}` @ `{dev['version']}`, `{dev['license']}`)\n"
        f"  - Runtime: `{dev['runtime']['asset_name']}` (SHA-256 `{dev['runtime']['sha256']}`)\n"
        f"  - CJK Fonts: `{dev['fonts_mpq']['asset_name']}` (from `{dev['assets_upstream_repo']}` @ `{dev['assets_version']}`, SHA-256 `{dev['fonts_mpq']['sha256']}`)\n"
        f"  - Free Shareware Demo: `{dev['spawn_mpq']['asset_name']}` (SHA-256 `{dev['spawn_mpq']['sha256']}`)\n"
        f"- **Ship of Harkinian · Simplified Chinese** (`{soh_cn['upstream_repo']}` @ `{soh_cn['version']}`, `{soh_cn['license']}`)\n"
        f"  - Runtime: `{soh_cn['runtime']['asset_name']}` (SHA-256 `{soh_cn['runtime']['sha256']}`)\n"
        f"{mods}"
        f"- **Ship of Harkinian · Upstream** (`{soh_up['upstream_repo']}` @ `{soh_up['version']}`, `{soh_up['license']}`)\n"
        f"  - Runtime: `{soh_up['runtime']['asset_name']}` (SHA-256 `{soh_up['runtime']['sha256']}`)\n"
    )


def download_soh_runtime(release: dict, dest: Path) -> None:
    asset = select_asset_by_predicate(
        release,
        lambda n: n.lower().endswith(".appimage") or ("linux" in n.lower() and n.lower().endswith(".zip")),
        "Shipwright Linux build",
    )
    if asset["name"].lower().endswith(".zip"):
        archive = dest.with_suffix(".zip")
        download_release_asset(asset, archive, MAX_APPIMAGE_BYTES)
        extract_single_matching_from_zip(archive, dest, ".appimage")
    else:
        download_release_asset(asset, dest, MAX_APPIMAGE_BYTES)


def fetch_and_stage_all(args: argparse.Namespace) -> list[Path]:
    args.output_dir.mkdir(parents=True, exist_ok=True)
    work_dir = Path(tempfile.mkdtemp(prefix=".staging-", dir=args.output_dir))
    try:
        # 1. DevilutionX runtime
        dev_rel = fetch_github_release(DEFAULT_DEVILUTIONX_REPO, args.devilutionx_tag)
        dev_ver = str(dev_rel["tag_name"])
        dev_asset = select_asset_by_predicate(
            dev_rel,
            lambda n: n.lower() == "devilutionx-linux-x86_64.appimage",
            "DevilutionX Linux x86_64 AppImage",
        )
        dev_app = work_dir / "devilutionx.appimage"
        download_release_asset(dev_asset, dev_app, MAX_APPIMAGE_BYTES)

        # 2. DevilutionX assets (fonts.mpq + spawn.mpq)
        dev_assets_rel = fetch_github_release(DEFAULT_DEVILUTIONX_ASSETS_REPO, args.devilutionx_assets_tag)
        dev_assets_ver = str(dev_assets_rel["tag_name"])
        fonts_asset = select_asset_by_predicate(dev_assets_rel, lambda n: n.lower() == "fonts.mpq", "fonts.mpq")
        spawn_asset = select_asset_by_predicate(dev_assets_rel, lambda n: n.lower() == "spawn.mpq", "spawn.mpq")
        fonts_path = work_dir / "fonts.mpq"
        spawn_path = work_dir / "spawn.mpq"
        download_release_asset(fonts_asset, fonts_path, MAX_MPQ_BYTES)
        download_release_asset(spawn_asset, spawn_path, MAX_MPQ_BYTES)

        # 3. Shipwright-CN (Linux zip -> soh.appimage + optional HD Chinese o2r zips)
        soh_cn_rel = fetch_github_release(DEFAULT_SOH_CN_REPO, args.soh_cn_tag)
        soh_cn_ver = str(soh_cn_rel["tag_name"])
        soh_cn_app = work_dir / "soh-cn.appimage"
        download_soh_runtime(soh_cn_rel, soh_cn_app)

        hd_font_o2r: Path | None = None
        hd_menu_o2r: Path | None = None
        for asset in soh_cn_rel.get("assets") or []:
            aname = str(asset.get("name") or "").lower()
            if "chinese_font_hd" in aname and aname.endswith(".zip"):
                z = work_dir / "chinese_font_hd.o2r.zip"
                download_release_asset(asset, z, MAX_O2R_BYTES)
                hd_font_o2r = extract_single_matching_from_zip(z, work_dir / "chinese_font_hd.o2r", ".o2r")
            elif "chinese_menu_hd" in aname and aname.endswith(".zip"):
                z = work_dir / "chinese_menu_hd.o2r.zip"
                download_release_asset(asset, z, MAX_O2R_BYTES)
                hd_menu_o2r = extract_single_matching_from_zip(z, work_dir / "chinese_menu_hd.o2r", ".o2r")

        # 4. HarbourMasters/Shipwright upstream Linux AppImage
        soh_up_rel = fetch_github_release(DEFAULT_SOH_UPSTREAM_REPO, args.soh_upstream_tag)
        soh_up_ver = str(soh_up_rel["tag_name"])
        soh_up_app = work_dir / "soh-upstream.appimage"
        download_soh_runtime(soh_up_rel, soh_up_app)

        manifest, staged = stage_native_ports_from_local(
            output_dir=args.output_dir,
            devilutionx_version=dev_ver,
            devilutionx_appimage=dev_app,
            devilutionx_assets_version=dev_assets_ver,
            devilutionx_fonts_mpq=fonts_path,
            devilutionx_spawn_mpq=spawn_path,
            soh_cn_version=soh_cn_ver,
            soh_cn_appimage=soh_cn_app,
            soh_cn_hd_font_o2r=hd_font_o2r,
            soh_cn_hd_menu_o2r=hd_menu_o2r,
            soh_upstream_version=soh_up_ver,
            soh_upstream_appimage=soh_up_app,
            gitcode_repo=args.sync_gitcode or args.gitcode_repo,
            github_repo=args.sync_github or args.github_repo,
            tag=args.tag,
        )
        print(
            f"Staged native-ports: DevilutionX {dev_ver} (assets {dev_assets_ver}), "
            f"SoH-CN {soh_cn_ver}, SoH-Upstream {soh_up_ver} ({len(staged)} files)"
        )
        return staged
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)


def list_staged_assets(output_dir: Path, tag: str = DEFAULT_TAG) -> list[Path]:
    """Recheck the staged bundle before --upload-only can replace any remote files."""
    def staged(name: str) -> Path:
        path = output_dir / name
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Missing or unsafe staged file: {name}")
        return path

    manifest_path = staged(MANIFEST_FILENAME)
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("schema_version") != MANIFEST_SCHEMA_VERSION or manifest.get("tag") != tag:
        raise ValueError("Wrong native ports manifest schema or tag")
    assets = []
    sums = []
    for (port, key), name in ASSET_NAMES.items():
        item = manifest["ports"][port].get(key)
        if item is None and key in ("hd_font_o2r", "hd_menu_o2r"):
            continue
        if not isinstance(item, dict) or item.get("asset_name") != name:
            raise ValueError(f"Missing or unexpected asset for {port}.{key}")
        path = staged(name)
        digest, size = sha256_file(path)
        if size != item.get("size_bytes") or digest != item.get("sha256"):
            raise ValueError(f"Staged asset size or SHA-256 mismatch: {name}")
        assets.append(path)
        sums.append(f"{digest}  {name}")
    checksum_path = staged(SUMS_FILENAME)
    notes_path = staged(ATTRIBUTION_FILENAME)
    if checksum_path.read_text(encoding="utf-8").splitlines() != sums:
        raise ValueError(f"Stale {SUMS_FILENAME}")
    if notes_path.read_text(encoding="utf-8") != render_attribution(manifest):
        raise ValueError(f"Stale {ATTRIBUTION_FILENAME}")
    return [*assets, checksum_path, notes_path, manifest_path]


def verify_published_release(fetch_release, assets: list[Path]) -> None:
    """Allow for the release APIs to briefly serve the previous attachment metadata."""
    expected = {p.name: sha256_file(p) for p in assets}
    notes = assets[0].with_name(ATTRIBUTION_FILENAME).read_text(encoding="utf-8").strip()
    for attempt in range(4):
        if attempt:
            time.sleep(2 ** attempt)
        release = fetch_release()
        remote = {}
        for key in ("assets", "attach_files"):
            for item in release.get(key) or []:
                name = item.get("name") or item.get("file_name")
                digest = str(item.get("digest") or "").lower().removeprefix("sha256:")
                remote[name] = (digest, item.get("size"))
        stale = [name for name, info in expected.items() if remote.get(name) != info]
        if str(release.get("body") or "").replace("\r\n", "\n").strip() != notes:
            stale.append("release notes")
        if not stale:
            return
    raise RuntimeError(f"Release verification failed for: {', '.join(stale)}")


def sync_to_github(output_dir: Path, github_repo: str, tag: str, target_sha: str | None) -> None:
    assets = list_staged_assets(output_dir, tag)
    view = subprocess.run(
        ["gh", "release", "view", tag, "--repo", github_repo],
        capture_output=True,
        text=True,
    )
    metadata = [
        tag, "--repo", github_repo, "--prerelease", "--title", RELEASE_TITLE,
        "--notes-file", str(output_dir / ATTRIBUTION_FILENAME),
    ]
    if view.returncode != 0:
        cmd = ["gh", "release", "create", *metadata]
        if target_sha:
            cmd.extend(["--target", target_sha])
        subprocess.run(cmd, check=True)
    # gh uploads each batch concurrently. Expose the new manifest only after its files.
    for batch in (assets[:-1], assets[-1:]):
        subprocess.run(
            ["gh", "release", "upload", tag, "--repo", github_repo, "--clobber", *map(str, batch)],
            check=True,
        )
    if view.returncode == 0:
        subprocess.run(["gh", "release", "edit", *metadata], check=True)
    verify_published_release(lambda: fetch_github_release(github_repo, tag), assets)


def sync_to_gitcode(output_dir: Path, gitcode_repo: str, tag: str) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        raise RuntimeError("GITCODE_TOKEN is required for --sync-gitcode")
    assets = list_staged_assets(output_dir, tag)
    notes = (output_dir / ATTRIBUTION_FILENAME).read_text(encoding="utf-8")

    def fetch_release() -> dict:
        url = f"{gitcode.GITCODE_API_BASE}/repos/{gitcode_repo}/releases/tags/{urllib.parse.quote(tag, safe='')}"
        status, body = gitcode.gitcode_api_request("GET", url, token)
        if status != 200:
            raise RuntimeError(f"GitCode release verification returned HTTP {status}")
        return json.loads(body)

    # The normal AppImage release uploader creates a stable release. Use the shared
    # mirror helpers for prereleases, replacing only files named in our manifest.
    try:
        release = gitcode.ensure_gitcode_prerelease(gitcode_repo, tag, token, notes, RELEASE_TITLE)
        for batch in (assets[:-1], assets[-1:]):
            pending = gitcode.reconcile_gitcode_attachments(
                gitcode_repo, tag, release, batch, token, prune_extra_zips=False
            )
            for path in pending:
                url, headers = gitcode.request_gitcode_upload_url(gitcode_repo, tag, path.name, token)
                gitcode.upload_file_via_curl(url, headers, path)
                time.sleep(gitcode.GITCODE_UPLOAD_PACING_SECS)
        verify_published_release(fetch_release, assets)
    finally:
        gitcode.restore_gitcode_latest_semver_release(gitcode_repo, token)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Mirror open-source native game ports for LinDeck")
    parser.add_argument("--output-dir", required=True, type=Path)
    parser.add_argument("--tag", default=DEFAULT_TAG)
    parser.add_argument("--gitcode-repo", default=DEFAULT_GITCODE_REPO)
    parser.add_argument("--github-repo", default=DEFAULT_GITHUB_REPO)
    parser.add_argument("--devilutionx-tag", default="")
    parser.add_argument("--devilutionx-assets-tag", default="")
    parser.add_argument("--soh-cn-tag", default="")
    parser.add_argument("--soh-upstream-tag", default="")
    parser.add_argument("--upload-only", action="store_true")
    parser.add_argument("--sync-github", default="")
    parser.add_argument("--sync-gitcode", default="")
    parser.add_argument("--target-sha", default="")
    args = parser.parse_args(argv)

    if not args.upload_only:
        fetch_and_stage_all(args)
    if args.sync_gitcode:
        sync_to_gitcode(args.output_dir, args.sync_gitcode, args.tag)
    if args.sync_github:
        sync_to_github(args.output_dir, args.sync_github, args.tag, args.target_sha.strip() or None)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
