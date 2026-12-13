#!/usr/bin/env python3
"""Build and publish LinDeck's verified open-source emulator runtime mirror.

Extensible catalog mirror pipeline starting with PlayStation Portable (PSP) via
official upstream `hrydgard/ppsspp` Linux x86_64 AppImage releases.

Zero BIOS files, zero proprietary firmware, and zero game ROMs/ISOs are included.

Outputs into --output-dir:
  - <asset>.AppImage (if <= chunk_mb) OR <asset>.AppImage.part00 .. .partNN
  - emulator-runtimes.json        (schema_version 1 manifest consumed by LinDeck)
  - EMULATOR_SHA256SUMS.txt       (standard sha256sum manifest)
  - ATTRIBUTION.md                (upstream repo, tag, SHA-256, GPL-2.0-or-later & zero-BIOS/ROM notice)
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

MANIFEST_SCHEMA_VERSION = 1
DEFAULT_TAG = "emulator-runtimes"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"
DEFAULT_PPSSPP_REPO = "hrydgard/ppsspp"
DEFAULT_CHUNK_BYTES = 70 * 1024 * 1024  # 70 MiB cap (safely under GitCode 100 MiB limit)
MIN_APPIMAGE_BYTES = 10 * 1024 * 1024   # 10 MiB lower sanity bound
MAX_APPIMAGE_BYTES = 300 * 1024 * 1024  # 300 MiB upper safety bound
MAX_RELEASE_BODY_BYTES = 28_000
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
GITHUB_API_BASE = "https://api.github.com"
USER_AGENT = "LinDeck-Emulator-Mirror/1.0"
GITCODE_UPLOAD_PACING_SECS = 0.5

MANIFEST_FILENAME = "emulator-runtimes.json"
SUMS_FILENAME = "EMULATOR_SHA256SUMS.txt"
ATTRIBUTION_FILENAME = "ATTRIBUTION.md"

ELF_MAGIC = b"\x7fELF"
ELF_CLASS_64 = 2
ELF_DATA_LSB = 1
ELF_MACHINE_X86_64 = 62
ELF64_HEADER_MIN_BYTES = 64

HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")
PPSSPP_ASSET_RE = re.compile(r"^PPSSPP-(?P<tag>.+)-anylinux-x86_64\.AppImage$")
MANAGED_PART_RE = re.compile(r"\.part\d+$")
SEMVER_TAG_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")


@dataclass(frozen=True)
class EmulatorCatalogSpec:
    emulator_id: str
    runtime_id: str
    display_name: str
    upstream_repo: str
    license_id: str
    asset_format: str
    exact_asset_template: str
    asset_regex: re.Pattern[str]
    min_bytes: int = MIN_APPIMAGE_BYTES
    max_bytes: int = MAX_APPIMAGE_BYTES


def default_ppsspp_spec(upstream_repo: str = DEFAULT_PPSSPP_REPO) -> EmulatorCatalogSpec:
    return EmulatorCatalogSpec(
        emulator_id="psp",
        runtime_id="ppsspp",
        display_name="PPSSPP (PSP 开源模拟器)",
        upstream_repo=upstream_repo,
        license_id="GPL-2.0-or-later",
        asset_format="appimage",
        exact_asset_template="PPSSPP-{tag}-anylinux-x86_64.AppImage",
        asset_regex=PPSSPP_ASSET_RE,
        min_bytes=MIN_APPIMAGE_BYTES,
        max_bytes=MAX_APPIMAGE_BYTES,
    )


def write_file_atomic(target: Path, data: bytes) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.parent / f".{target.name}.{os.getpid()}.tmp"
    try:
        tmp.write_bytes(data)
        tmp.replace(target)
    finally:
        if tmp.exists():
            tmp.unlink(missing_ok=True)


def copy_file_atomic(src: Path, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    if src.resolve() == dest.resolve():
        return
    tmp = dest.parent / f".{dest.name}.{os.getpid()}.tmp"
    try:
        with src.open("rb") as fsrc, tmp.open("wb") as fdst:
            shutil.copyfileobj(fsrc, fdst, length=1024 * 1024)
        tmp.replace(dest)
    finally:
        if tmp.exists():
            tmp.unlink(missing_ok=True)


def hash_file_sha256(path: Path) -> tuple[str, int]:
    """Return `(sha256_hex_lower, byte_size)` for a file."""
    h256 = hashlib.sha256()
    total = 0
    with path.open("rb") as f:
        while True:
            chunk = f.read(1024 * 1024)
            if not chunk:
                break
            total += len(chunk)
            h256.update(chunk)
    return h256.hexdigest(), total


def truncate_utf8_bytes(text: str, max_bytes: int = MAX_RELEASE_BODY_BYTES) -> str:
    """Truncate `text` cleanly on a UTF-8 character boundary to at most `max_bytes` bytes."""
    encoded = text.encode("utf-8")
    if len(encoded) <= max_bytes:
        return text
    if max_bytes <= 0:
        return ""
    cut = max_bytes
    while cut > 0 and (encoded[cut] & 0xC0) == 0x80:
        cut -= 1
    return encoded[:cut].decode("utf-8")


def validate_safe_filename(name: str, label: str = "filename") -> str:
    cleaned = name.strip()
    if (
        not cleaned
        or cleaned in (".", "..")
        or cleaned.startswith(".")
        or "/" in cleaned
        or "\\" in cleaned
        or "\x00" in cleaned
        or any(ord(ch) < 32 for ch in cleaned)
    ):
        raise ValueError(f"Unsafe {label}: {name!r}")
    return cleaned


def validate_release_tag(tag: str) -> str:
    cleaned = tag.strip()
    if (
        not cleaned
        or ".." in cleaned
        or "/" in cleaned
        or "\\" in cleaned
        or any(ch.isspace() or ord(ch) < 32 for ch in cleaned)
    ):
        raise ValueError(f"Unsafe release tag: {tag!r}")
    return cleaned


def is_managed_runtime_binary(filename: str) -> bool:
    """Return True for staged emulator binaries (.AppImage) and split chunks (.partNN)."""
    return filename.endswith(".AppImage") or bool(MANAGED_PART_RE.search(filename))


def parse_sha256_digest_string(raw: str | None, *, require_prefix: bool = True) -> str:
    """Parse a GitHub API digest (`sha256:<64hex>`) or raw 64-hex SHA-256 string."""
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError("Missing SHA-256 digest (fail closed)")
    text = raw.strip()
    lower = text.lower()
    if lower.startswith("sha256:"):
        hex_part = lower[len("sha256:") :].strip()
    elif not require_prefix:
        hex_part = lower
    else:
        raise ValueError(f"Unsupported or missing 'sha256:' prefix in digest: {raw!r}")

    if not HEX64_RE.fullmatch(hex_part):
        raise ValueError(f"Malformed SHA-256 hex digest: {raw!r}")
    return hex_part.lower()


def parse_github_asset_sha256_digest(asset: dict) -> str:
    """Extract and validate `asset['digest']` (`sha256:<64hex>`), failing closed if missing."""
    return parse_sha256_digest_string(asset.get("digest"), require_prefix=True)


def verify_sha256_digest(actual_hex: str, expected_hex: str, label: str) -> None:
    actual_norm = parse_sha256_digest_string(actual_hex, require_prefix=False)
    expected_norm = parse_sha256_digest_string(expected_hex, require_prefix=False)
    if not hmac.compare_digest(actual_norm, expected_norm):
        raise ValueError(
            f"SHA-256 digest mismatch for {label}: got {actual_norm}, expected {expected_norm}"
        )


def validate_appimage_elf64_x86_64(
    path: Path,
    *,
    min_bytes: int = MIN_APPIMAGE_BYTES,
    max_bytes: int = MAX_APPIMAGE_BYTES,
) -> int:
    """Validate file size bounds and ELF64 little-endian x86_64 header (fail closed)."""
    if not path.is_file():
        raise ValueError(f"AppImage file does not exist or is not a regular file: {path}")
    size = path.stat().st_size
    if size < min_bytes or size > max_bytes:
        raise ValueError(
            f"AppImage {path.name} size out of bounds: {size} bytes "
            f"(expected {min_bytes}..{max_bytes} bytes)"
        )

    with path.open("rb") as f:
        header = f.read(ELF64_HEADER_MIN_BYTES)

    if len(header) < ELF64_HEADER_MIN_BYTES:
        raise ValueError(
            f"AppImage {path.name} has truncated ELF header ({len(header)} bytes)"
        )
    if header[0:4] != ELF_MAGIC:
        raise ValueError(f"AppImage {path.name} missing ELF magic bytes (got {header[0:4]!r})")
    ei_class = header[4]
    if ei_class != ELF_CLASS_64:
        raise ValueError(f"AppImage {path.name} is not ELF64 (ei_class={ei_class})")
    ei_data = header[5]
    if ei_data != ELF_DATA_LSB:
        raise ValueError(f"AppImage {path.name} is not little-endian ELF (ei_data={ei_data})")
    e_machine = struct.unpack_from("<H", header, 18)[0]
    if e_machine != ELF_MACHINE_X86_64:
        raise ValueError(
            f"AppImage {path.name} has unexpected ELF e_machine={e_machine} (expected {ELF_MACHINE_X86_64} x86_64)"
        )
    return size


def select_release_asset(
    release_obj: dict,
    spec: EmulatorCatalogSpec,
) -> tuple[str, str, dict]:
    """Select the official release asset for `spec` from a GitHub Releases API payload."""
    if not isinstance(release_obj, dict):
        raise ValueError("GitHub release payload must be a JSON object")

    tag_name = validate_release_tag(str(release_obj.get("tag_name") or ""))
    html_url = str(
        release_obj.get("html_url")
        or f"https://github.com/{spec.upstream_repo}/releases/tag/{tag_name}"
    ).strip()

    raw_assets = release_obj.get("assets")
    if not isinstance(raw_assets, list):
        raise ValueError(f"Release {spec.upstream_repo}@{tag_name} has no assets list")

    exact_name = spec.exact_asset_template.format(tag=tag_name)
    exact_match: dict | None = None
    regex_matches: list[dict] = []

    for asset in raw_assets:
        if not isinstance(asset, dict):
            continue
        raw_name = str(asset.get("name") or "").strip()
        if not raw_name:
            continue
        if raw_name == exact_name:
            exact_match = asset
            break
        if spec.asset_regex.fullmatch(raw_name):
            regex_matches.append(asset)

    chosen: dict | None = exact_match
    if chosen is None:
        if len(regex_matches) == 1:
            chosen = regex_matches[0]
        elif len(regex_matches) > 1:
            names = [str(a.get("name") or "") for a in regex_matches]
            raise ValueError(
                f"Ambiguous {spec.runtime_id} assets matching pattern in {spec.upstream_repo}@{tag_name}: {names}"
            )
        else:
            raise ValueError(
                f"Release {spec.upstream_repo}@{tag_name} missing official asset matching "
                f"'{exact_name}' or /{spec.asset_regex.pattern}/"
            )

    validate_safe_filename(str(chosen.get("name") or ""), label="release asset name")
    dl_url = str(chosen.get("browser_download_url") or "").strip()
    if not dl_url.startswith("https://"):
        raise ValueError(
            f"Release asset '{chosen.get('name')}' has non-HTTPS download URL: {dl_url!r}"
        )
    return tag_name, html_url, chosen


def stage_binary_or_chunks(
    binary_path: Path,
    asset_name: str,
    out_dir: Path,
    chunk_bytes: int = DEFAULT_CHUNK_BYTES,
) -> list[dict]:
    """Keep 1 direct file if `size <= chunk_bytes`, else split into `.part00`, `.part01`, ..."""
    if chunk_bytes < 1024:
        raise ValueError("chunk_bytes must be >= 1024")
    safe_name = validate_safe_filename(asset_name, label="asset name")
    out_dir.mkdir(parents=True, exist_ok=True)

    size_bytes = binary_path.stat().st_size
    if size_bytes <= 0:
        raise ValueError(f"Binary {binary_path} is empty")

    if size_bytes <= chunk_bytes:
        dest_path = out_dir / safe_name
        copy_file_atomic(binary_path, dest_path)
        sha256_hex, copied_size = hash_file_sha256(dest_path)
        return [
            {
                "name": safe_name,
                "sha256": sha256_hex,
                "size_bytes": copied_size,
            }
        ]

    parts_meta: list[dict] = []
    idx = 0
    with binary_path.open("rb") as src:
        while True:
            remaining = chunk_bytes
            part_name = f"{safe_name}.part{idx:02d}"
            part_path = out_dir / part_name
            tmp_path = out_dir / f".{part_name}.{os.getpid()}.tmp"
            h256 = hashlib.sha256()
            written = 0
            try:
                with tmp_path.open("wb") as dst:
                    while remaining > 0:
                        buf = src.read(min(1024 * 1024, remaining))
                        if not buf:
                            break
                        dst.write(buf)
                        h256.update(buf)
                        written += len(buf)
                        remaining -= len(buf)
                if written == 0:
                    tmp_path.unlink(missing_ok=True)
                    break
                tmp_path.replace(part_path)
            finally:
                if tmp_path.exists():
                    tmp_path.unlink(missing_ok=True)

            parts_meta.append(
                {
                    "name": part_name,
                    "sha256": h256.hexdigest(),
                    "size_bytes": written,
                }
            )
            idx += 1

    if not parts_meta:
        raise ValueError(f"Binary {binary_path} produced zero chunks")
    return parts_meta


def github_headers(token: str) -> dict[str, str]:
    headers = {
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": USER_AGENT,
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    return headers


def fetch_upstream_release(
    upstream_repo: str,
    github_token: str,
    release_tag: str = "",
) -> dict:
    """Fetch latest stable release (or specific tag) JSON from GitHub Releases API."""
    if release_tag.strip():
        clean_tag = validate_release_tag(release_tag)
        encoded_tag = urllib.parse.quote(clean_tag, safe="")
        url = f"{GITHUB_API_BASE}/repos/{upstream_repo}/releases/tags/{encoded_tag}"
    else:
        url = f"{GITHUB_API_BASE}/repos/{upstream_repo}/releases/latest"

    req = urllib.request.Request(url, headers=github_headers(github_token))
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def download_url_to_file(
    url: str,
    dest: Path,
    *,
    min_bytes: int,
    max_bytes: int,
    github_token: str = "",
) -> None:
    if not url.startswith("https://"):
        raise ValueError(f"Refusing non-HTTPS download URL: {url!r}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        "curl",
        "--fail",
        "--location",
        "--silent",
        "--show-error",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "5",
        "--connect-timeout",
        "25",
        "--max-time",
        "900",
        "-A",
        USER_AGENT,
        "-o",
        str(dest),
        url,
    ]
    parsed = urllib.parse.urlparse(url)
    if github_token and parsed.hostname == "api.github.com":
        cmd.insert(-1, "-H")
        cmd.insert(-1, f"Authorization: Bearer {github_token}")

    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Failed downloading {url}: exit={proc.returncode} {proc.stderr.strip()[:300]}"
        )
    sz = dest.stat().st_size
    if sz < min_bytes or sz > max_bytes:
        raise RuntimeError(
            f"Downloaded file {dest.name} size out of bounds: {sz} bytes "
            f"(expected {min_bytes}..{max_bytes} bytes)"
        )


def _build_part_urls(
    part_name: str,
    gitcode_repo: str,
    github_repo: str,
    tag: str,
) -> tuple[str, str]:
    safe_part = urllib.parse.quote(part_name, safe=".-_~")
    safe_tag = urllib.parse.quote(tag, safe=".-_~")
    gitcode_url = f"https://gitcode.com/{gitcode_repo}/releases/download/{safe_tag}/{safe_part}"
    github_url = f"https://github.com/{github_repo}/releases/download/{safe_tag}/{safe_part}"
    return gitcode_url, github_url


def _infer_tag_from_local_filename(asset_name: str, spec: EmulatorCatalogSpec) -> str:
    m = spec.asset_regex.fullmatch(asset_name)
    if m and "tag" in m.groupdict() and m.group("tag"):
        return validate_release_tag(m.group("tag"))
    raise ValueError(
        f"Cannot infer release tag from local filename {asset_name!r}; pass --ppsspp-tag explicitly"
    )


def build_emulator_mirror(
    output_dir: Path,
    github_repo: str,
    gitcode_repo: str,
    tag: str,
    *,
    ppsspp_repo: str = DEFAULT_PPSSPP_REPO,
    ppsspp_tag: str = "",
    chunk_bytes: int = DEFAULT_CHUNK_BYTES,
    github_token: str = "",
    allow_missing_digest: bool = False,
    local_appimage: Path | None = None,
    local_sha256: str = "",
    min_bytes: int = MIN_APPIMAGE_BYTES,
    max_bytes: int = MAX_APPIMAGE_BYTES,
) -> dict:
    """Download/stage, verify cryptographically + structurally, chunk if needed, and emit metadata."""
    output_dir.mkdir(parents=True, exist_ok=True)
    work_dir = output_dir / "_work_download"
    work_dir.mkdir(parents=True, exist_ok=True)

    spec = EmulatorCatalogSpec(
        **{
            **default_ppsspp_spec(ppsspp_repo).__dict__,
            "min_bytes": min_bytes,
            "max_bytes": max_bytes,
        }
    )

    try:
        resolved_local: Path | None = local_appimage.resolve() if local_appimage is not None else None

        if resolved_local is not None:
            asset_name = validate_safe_filename(resolved_local.name, label="local AppImage name")
            upstream_tag = (
                validate_release_tag(ppsspp_tag)
                if ppsspp_tag.strip()
                else _infer_tag_from_local_filename(asset_name, spec)
            )
            upstream_url = f"https://github.com/{spec.upstream_repo}/releases/tag/{upstream_tag}"
            binary_path = resolved_local
            expected_sha256: str | None
            if local_sha256.strip():
                expected_sha256 = parse_sha256_digest_string(local_sha256, require_prefix=False)
            elif allow_missing_digest:
                expected_sha256 = None
                print(
                    "[warn] --allow-missing-digest set; skipping expected SHA-256 verification for local file.",
                    file=sys.stderr,
                )
            else:
                raise ValueError(
                    "Missing expected SHA-256 for --local-appimage "
                    "(pass --local-sha256 or explicit dev flag --allow-missing-digest)"
                )
        else:
            release_obj = fetch_upstream_release(spec.upstream_repo, github_token, ppsspp_tag)
            upstream_tag, upstream_url, asset = select_release_asset(release_obj, spec)
            asset_name = validate_safe_filename(str(asset["name"]), label="release asset name")

            raw_digest = asset.get("digest")
            if raw_digest is None or (isinstance(raw_digest, str) and not raw_digest.strip()):
                if allow_missing_digest:
                    expected_sha256 = None
                    print(
                        f"[warn] Upstream asset {asset_name} lacks GitHub API digest; "
                        "continuing only because --allow-missing-digest was explicitly set.",
                        file=sys.stderr,
                    )
                else:
                    raise ValueError(
                        f"Upstream asset '{asset_name}' is missing required GitHub API 'digest' field (fail closed)"
                    )
            else:
                # Always validate digest format and value whenever present, even if --allow-missing-digest is set.
                expected_sha256 = parse_github_asset_sha256_digest(asset)

            binary_path = work_dir / asset_name
            print(f"Downloading upstream {spec.upstream_repo}@{upstream_tag} ({asset_name})...")
            download_url_to_file(
                str(asset["browser_download_url"]),
                binary_path,
                min_bytes=spec.min_bytes,
                max_bytes=spec.max_bytes,
                github_token=github_token,
            )

        # 1. Verify ELF64 x86_64 header + size bounds (fail closed)
        validated_size = validate_appimage_elf64_x86_64(
            binary_path,
            min_bytes=spec.min_bytes,
            max_bytes=spec.max_bytes,
        )

        # 2. Verify SHA-256 digest (fail closed)
        sha256_full, hashed_size = hash_file_sha256(binary_path)
        if hashed_size != validated_size:
            raise RuntimeError(
                f"File size changed while hashing {asset_name}: {validated_size} != {hashed_size}"
            )
        if expected_sha256 is not None:
            verify_sha256_digest(sha256_full, expected_sha256, asset_name)

        print(f"Verified {asset_name}: {hashed_size} bytes, ELF64 x86_64, sha256={sha256_full}")

        # Clean stale staged runtime binaries in output_dir before emitting fresh output
        for existing in output_dir.iterdir():
            if not existing.is_file():
                continue
            if resolved_local is not None and existing.resolve() == resolved_local:
                continue
            if is_managed_runtime_binary(existing.name):
                existing.unlink(missing_ok=True)

        raw_parts = stage_binary_or_chunks(
            binary_path,
            asset_name,
            output_dir,
            chunk_bytes=chunk_bytes,
        )
        parts_out: list[dict] = []
        for p in raw_parts:
            pname = p["name"]
            gitcode_url, github_url = _build_part_urls(pname, gitcode_repo, github_repo, tag)
            parts_out.append(
                {
                    "name": pname,
                    "sha256": p["sha256"],
                    "size_bytes": p["size_bytes"],
                    "gitcode_url": gitcode_url,
                    "github_url": github_url,
                }
            )

        now_iso = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        runtime_entry = {
            "emulator_id": spec.emulator_id,
            "runtime_id": spec.runtime_id,
            "display_name": spec.display_name,
            "version": upstream_tag,
            "upstream_repo": spec.upstream_repo,
            "upstream_tag": upstream_tag,
            "license": spec.license_id,
            "format": spec.asset_format,
            "asset_name": asset_name,
            "sha256": sha256_full,
            "size_bytes": hashed_size,
            "parts": parts_out,
        }

        manifest = {
            "schema_version": MANIFEST_SCHEMA_VERSION,
            "generated_at": now_iso,
            "runtimes": [runtime_entry],
        }

        manifest_path = output_dir / MANIFEST_FILENAME
        write_file_atomic(
            manifest_path,
            (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8"),
        )

        delivery_desc = (
            "1 direct AppImage file"
            if len(parts_out) == 1 and parts_out[0]["name"] == asset_name
            else f"{len(parts_out)} chunks"
        )
        attr_lines = [
            "# LinDeck Open-Source Emulator Runtime Mirror Attribution",
            "",
            f"- Mirror Tag: `{tag}`",
            f"- Generated At (UTC): `{now_iso}`",
            "",
            f"## {spec.display_name} (`{spec.emulator_id}` / `{spec.runtime_id}`)",
            "",
            f"- Upstream Repository: https://github.com/{spec.upstream_repo}",
            f"- Upstream Release: `{spec.upstream_repo}` @ `{upstream_tag}` ({upstream_url})",
            f"- License: `{spec.license_id}` (GNU General Public License v2.0 or later)",
            f"- Asset: `{asset_name}` ({hashed_size} bytes, {delivery_desc})",
            f"- SHA-256: `{sha256_full}`",
            "- Compliance & Content Notice: Strictly unmodified official open-source upstream binary. "
            "Contains **ZERO BIOS files**, **ZERO proprietary firmware**, and **ZERO game ROMs/ISOs**. "
            "PPSSPP uses clean-room HLE and bundled open-source replacement fonts; users provide their own legally obtained game backups.",
            "",
        ]
        attr_path = output_dir / ATTRIBUTION_FILENAME
        write_file_atomic(attr_path, "\n".join(attr_lines).encode("utf-8"))

        seen_sum_names: set[str] = set()
        sum_lines: list[str] = []

        def add_sum(digest: str, fname: str) -> None:
            if fname not in seen_sum_names:
                seen_sum_names.add(fname)
                sum_lines.append(f"{digest}  {fname}")

        add_sum(sha256_full, asset_name)
        for p in parts_out:
            add_sum(p["sha256"], p["name"])
        add_sum(hash_file_sha256(manifest_path)[0], manifest_path.name)
        add_sum(hash_file_sha256(attr_path)[0], attr_path.name)

        sums_path = output_dir / SUMS_FILENAME
        write_file_atomic(sums_path, ("\n".join(sum_lines) + "\n").encode("utf-8"))

        return manifest
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)


# ==================== Staged Asset Discovery & Upload Ordering ====================


def collect_staged_upload_files(output_dir: Path) -> tuple[list[Path], list[Path]]:
    """Return `(binary_and_aux_files, manifest_files)` ensuring manifest is strictly LAST.

    Fails closed if `emulator-runtimes.json` is missing or references a part file absent on disk.
    """
    manifest_path = output_dir / MANIFEST_FILENAME
    if not manifest_path.is_file():
        raise FileNotFoundError(f"Missing required manifest in staging dir: {manifest_path}")

    try:
        manifest_obj = json.loads(manifest_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as e:
        raise ValueError(f"Invalid JSON in {manifest_path}: {e}") from e

    referenced_parts: set[str] = set()
    if isinstance(manifest_obj, dict) and isinstance(manifest_obj.get("runtimes"), list):
        for rt in manifest_obj["runtimes"]:
            if not isinstance(rt, dict):
                continue
            parts = rt.get("parts")
            if isinstance(parts, list):
                for part in parts:
                    if not isinstance(part, dict):
                        continue
                    pname = validate_safe_filename(str(part.get("name") or ""), label="manifest part name")
                    pfile = output_dir / pname
                    if not pfile.is_file():
                        raise FileNotFoundError(
                            f"Manifest {MANIFEST_FILENAME} references missing staged file: {pfile}"
                        )
                    referenced_parts.add(pname)

    binary_files_by_name: dict[str, Path] = {}
    aux_files_by_name: dict[str, Path] = {}

    for p in output_dir.iterdir():
        if not p.is_file():
            continue
        if p.name == MANIFEST_FILENAME:
            continue
        if p.name in (SUMS_FILENAME, ATTRIBUTION_FILENAME):
            aux_files_by_name[p.name] = p
        elif is_managed_runtime_binary(p.name) or p.name in referenced_parts:
            binary_files_by_name[p.name] = p

    for pname in referenced_parts:
        binary_files_by_name.setdefault(pname, output_dir / pname)

    ordered_binaries = [binary_files_by_name[k] for k in sorted(binary_files_by_name)]
    ordered_aux = [aux_files_by_name[k] for k in sorted(aux_files_by_name)]
    return [*ordered_binaries, *ordered_aux], [manifest_path]


# ==================== GitCode & GitHub Prerelease Publishing ====================


def gitcode_api_request(
    method: str,
    url: str,
    token: str,
    payload: dict | None = None,
) -> tuple[int, str]:
    headers = {
        "Accept": "application/json",
        "Authorization": f"Bearer {token}",
        "User-Agent": USER_AGENT,
    }
    data = None
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"

    last_status = 0
    last_body = ""
    for attempt in range(4):
        req = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=35) as resp:
                return resp.status, resp.read().decode("utf-8", errors="replace")
        except urllib.error.HTTPError as e:
            last_status = e.code
            last_body = e.read().decode("utf-8", errors="replace")
            if e.code in (429, 500, 502, 503, 504) and attempt < 3:
                time.sleep(1.5 * (attempt + 1))
                continue
            return last_status, last_body
        except Exception as e:
            last_status = 0
            last_body = str(e)
            if attempt < 3:
                time.sleep(1.5 * (attempt + 1))
                continue
    return last_status, last_body


def ensure_gitcode_prerelease(owner_repo: str, tag: str, token: str, body_md: str) -> dict:
    encoded_tag = urllib.parse.quote(tag, safe="")
    check_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, body = gitcode_api_request("GET", check_url, token)
    safe_body = truncate_utf8_bytes(body_md, MAX_RELEASE_BODY_BYTES)
    release_name = "LinDeck Open-Source Emulator Runtime Mirror"

    if status == 200:
        try:
            existing = json.loads(body)
        except json.JSONDecodeError:
            existing = {}
        patch_payload = {
            "tag_name": tag,
            "name": release_name,
            "body": safe_body,
            "prerelease": True,
        }
        gitcode_api_request(
            "PATCH",
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}",
            token,
            patch_payload,
        )
        return existing if isinstance(existing, dict) else {}

    create_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases"
    payload = {
        "tag_name": tag,
        "target_commitish": "main",
        "name": release_name,
        "body": safe_body,
        "prerelease": True,
    }
    status, body = gitcode_api_request("POST", create_url, token, payload)
    if status in (200, 201):
        print(f"Created GitCode prerelease '{tag}'.")
        try:
            return json.loads(body)
        except json.JSONDecodeError:
            return {}
    if status == 409 or "already exist" in body.lower():
        return {}
    raise RuntimeError(f"Failed creating GitCode prerelease '{tag}': HTTP {status} - {body[:300]}")


def list_gitcode_attachments(owner_repo: str, tag: str, rel_obj: dict, token: str) -> list[dict]:
    items: list[dict] = []
    for key in ("attach_files", "assets"):
        raw = rel_obj.get(key)
        if isinstance(raw, list):
            for it in raw:
                if isinstance(it, dict) and str(it.get("type") or "").lower() != "source":
                    items.append(it)
    if not items:
        encoded_tag = urllib.parse.quote(tag, safe="")
        st, body = gitcode_api_request(
            "GET",
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/attach_files",
            token,
        )
        if st == 200:
            try:
                parsed = json.loads(body)
                if isinstance(parsed, list):
                    items = [
                        it
                        for it in parsed
                        if isinstance(it, dict) and str(it.get("type") or "").lower() != "source"
                    ]
            except json.JSONDecodeError:
                pass
    return items


def delete_gitcode_attachment(owner_repo: str, tag: str, att_id: str, att_name: str, token: str) -> None:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(att_name, safe="")
    for url in (
        f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/attach_files/{att_id}",
        f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/attach_files/{encoded_name}",
    ):
        st, _ = gitcode_api_request("DELETE", url, token)
        if st in (200, 204):
            print(f"Deleted existing GitCode attachment '{att_name}'.")
            return


def upload_gitcode_asset(owner_repo: str, tag: str, file_path: Path, token: str) -> None:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(file_path.name, safe="")
    upload_url = None
    headers: dict = {}
    last_err = ""
    for key in ("file_name", "name"):
        st, body = gitcode_api_request(
            "GET",
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/upload_url?{key}={encoded_name}",
            token,
        )
        if st == 200:
            parsed = json.loads(body)
            upload_url = parsed.get("url") or parsed.get("upload_url")
            headers = parsed.get("headers") or {}
            if upload_url:
                break
        last_err = f"HTTP {st}: {body[:240]}"
    if not upload_url or not str(upload_url).startswith("https://"):
        raise RuntimeError(f"Could not obtain HTTPS GitCode upload_url for {file_path.name}: {last_err}")

    cmd = [
        "curl",
        "--silent",
        "--show-error",
        "--fail",
        "--proto",
        "=https",
        "--max-time",
        "600",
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
    cmd.extend(["--upload-file", str(file_path), str(upload_url)])
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"PUT failed for {file_path.name}: exit={proc.returncode} {proc.stderr.strip()[:300]}"
        )
    print(f"Uploaded {file_path.name} ({file_path.stat().st_size} bytes) to GitCode {owner_repo}@{tag}.")


def restore_gitcode_latest_semver_release(owner_repo: str, token: str) -> None:
    """Keep GitCode /releases/latest pinned to the highest stable vX.Y.Z release."""
    st, latest_body = gitcode_api_request(
        "GET", f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/latest", token
    )
    current_latest = ""
    if st == 200:
        try:
            current_latest = str((json.loads(latest_body) or {}).get("tag_name") or "").strip()
        except json.JSONDecodeError:
            pass

    st, list_body = gitcode_api_request(
        "GET", f"{GITCODE_API_BASE}/repos/{owner_repo}/releases?per_page=100", token
    )
    if st != 200:
        return
    try:
        releases = json.loads(list_body)
    except json.JSONDecodeError:
        return
    if not isinstance(releases, list):
        return

    best_ver: tuple[int, int, int] | None = None
    best_rel: dict | None = None
    for rel in releases:
        if not isinstance(rel, dict) or rel.get("prerelease"):
            continue
        t = str(rel.get("tag_name") or "").strip()
        m = SEMVER_TAG_RE.fullmatch(t)
        if not m:
            continue
        ver = (int(m.group(1)), int(m.group(2)), int(m.group(3)))
        if best_ver is None or ver > best_ver:
            best_ver = ver
            best_rel = rel

    if best_rel is None:
        return
    best_tag = str(best_rel.get("tag_name") or "").strip()
    if current_latest == best_tag:
        print(f"GitCode /releases/latest already points to stable '{best_tag}'.")
        return

    encoded_best = urllib.parse.quote(best_tag, safe="")
    patch_payload = {
        "tag_name": best_tag,
        "name": str(best_rel.get("name") or f"LinDeck {best_tag}"),
        "body": str(best_rel.get("body") or ""),
        "prerelease": False,
    }
    p_st, _ = gitcode_api_request(
        "PATCH", f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_best}", token, patch_payload
    )
    if p_st in (200, 201):
        print(f"Restored GitCode /releases/latest to '{best_tag}' (was '{current_latest}').")


def sync_to_gitcode(output_dir: Path, owner_repo: str, tag: str) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        print("GITCODE_TOKEN not set; skipping GitCode emulator runtime sync.")
        return

    binary_and_aux, manifest_files = collect_staged_upload_files(output_dir)
    upload_files = [*binary_and_aux, *manifest_files]
    target_names = {p.name for p in upload_files}

    sync_failed = False
    try:
        attr_path = output_dir / ATTRIBUTION_FILENAME
        body_md = attr_path.read_text(encoding="utf-8") if attr_path.is_file() else f"LinDeck {tag}"
        rel_obj = ensure_gitcode_prerelease(owner_repo, tag, token, body_md)

        existing_atts = list_gitcode_attachments(owner_repo, tag, rel_obj, token)
        existing_by_name: dict[str, list[tuple[str, str]]] = {}
        for att in existing_atts:
            att_id = att.get("id") or att.get("attach_file_id")
            att_name = str(att.get("file_name") or att.get("name") or "").strip()
            if att_id is None or not att_name:
                continue
            existing_by_name.setdefault(att_name, []).append((str(att_id), att_name))

        # Upload binaries/chunks + aux files FIRST, and emulator-runtimes.json STRICTLY LAST
        # so live clients never observe a manifest referencing missing files.
        for f in upload_files:
            for att_id, att_name in existing_by_name.get(f.name, []):
                delete_gitcode_attachment(owner_repo, tag, att_id, att_name, token)
                time.sleep(0.25)
            upload_gitcode_asset(owner_repo, tag, f, token)
            time.sleep(GITCODE_UPLOAD_PACING_SECS)

        # Prune stale versioned binaries/chunks ONLY AFTER emulator-runtimes.json is live.
        for att_name, entries in existing_by_name.items():
            if is_managed_runtime_binary(att_name) and att_name not in target_names:
                for att_id, name in entries:
                    delete_gitcode_attachment(owner_repo, tag, att_id, name, token)
                    time.sleep(0.25)
    except BaseException:
        sync_failed = True
        raise
    finally:
        try:
            restore_gitcode_latest_semver_release(owner_repo, token)
        except Exception as restore_err:
            if sync_failed:
                print(
                    f"[warn] Failed to restore GitCode /releases/latest during cleanup: {restore_err}",
                    file=sys.stderr,
                )
            else:
                raise


def sync_to_github(output_dir: Path, owner_repo: str, tag: str, target_sha: str) -> None:
    binary_and_aux, manifest_files = collect_staged_upload_files(output_dir)
    target_names = {p.name for p in [*binary_and_aux, *manifest_files]}
    attr_path = output_dir / ATTRIBUTION_FILENAME

    view_proc = subprocess.run(
        ["gh", "release", "view", tag, "--repo", owner_repo, "--json", "assets"],
        capture_output=True,
        text=True,
        check=False,
    )

    existing_assets: list[dict] = []
    if view_proc.returncode != 0:
        cmd = [
            "gh",
            "release",
            "create",
            tag,
            "--repo",
            owner_repo,
            "--title",
            "LinDeck Open-Source Emulator Runtime Mirror",
            "--prerelease",
        ]
        if attr_path.is_file():
            cmd.extend(["--notes-file", str(attr_path)])
        else:
            cmd.extend(["--notes", f"LinDeck {tag}"])
        if target_sha:
            cmd.extend(["--target", target_sha])
        subprocess.run(cmd, check=True)
    else:
        try:
            existing_assets = (json.loads(view_proc.stdout) or {}).get("assets") or []
        except json.JSONDecodeError:
            existing_assets = []
        edit_cmd = [
            "gh",
            "release",
            "edit",
            tag,
            "--repo",
            owner_repo,
            "--prerelease",
        ]
        if attr_path.is_file():
            edit_cmd.extend(["--notes-file", str(attr_path)])
        subprocess.run(edit_cmd, check=True)

    # Upload binaries/chunks + aux files FIRST, then emulator-runtimes.json STRICTLY LAST.
    if binary_and_aux:
        subprocess.run(
            [
                "gh",
                "release",
                "upload",
                tag,
                *(str(f) for f in binary_and_aux),
                "--repo",
                owner_repo,
                "--clobber",
            ],
            check=True,
        )
    if manifest_files:
        subprocess.run(
            [
                "gh",
                "release",
                "upload",
                tag,
                *(str(f) for f in manifest_files),
                "--repo",
                owner_repo,
                "--clobber",
            ],
            check=True,
        )

    # Prune stale versioned binaries/chunks ONLY AFTER new manifest is live.
    for asset in existing_assets:
        aname = str(asset.get("name") or "")
        if is_managed_runtime_binary(aname) and aname not in target_names:
            subprocess.run(
                ["gh", "release", "delete-asset", tag, aname, "--repo", owner_repo, "--yes"],
                check=False,
            )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Mirror verified open-source emulator runtimes into GitCode & GitHub prereleases."
    )
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--tag", default=DEFAULT_TAG)
    parser.add_argument("--github-repo", default=DEFAULT_GITHUB_REPO)
    parser.add_argument("--gitcode-repo", default=DEFAULT_GITCODE_REPO)
    parser.add_argument("--ppsspp-repo", default=DEFAULT_PPSSPP_REPO)
    parser.add_argument(
        "--ppsspp-tag",
        default="",
        help="Optional upstream PPSSPP release tag override (default: latest stable release).",
    )
    parser.add_argument("--chunk-mb", type=int, default=70)
    parser.add_argument(
        "--allow-missing-digest",
        action="store_true",
        help="Dev-only override: allow proceeding if upstream asset lacks SHA-256 digest (default: strict fail-closed).",
    )
    parser.add_argument("--local-appimage", type=Path, default=None)
    parser.add_argument("--local-sha256", default="")
    parser.add_argument("--sync-gitcode", default="")
    parser.add_argument("--sync-github", default="")
    parser.add_argument("--target-sha", default="")
    parser.add_argument("--upload-only", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    gh_token = os.environ.get("GITHUB_TOKEN", "").strip()

    if not args.upload_only:
        build_emulator_mirror(
            output_dir=args.output_dir,
            github_repo=args.github_repo,
            gitcode_repo=args.gitcode_repo,
            tag=args.tag,
            ppsspp_repo=args.ppsspp_repo,
            ppsspp_tag=args.ppsspp_tag,
            chunk_bytes=max(1, args.chunk_mb) * 1024 * 1024,
            github_token=gh_token,
            allow_missing_digest=args.allow_missing_digest,
            local_appimage=args.local_appimage,
            local_sha256=args.local_sha256,
        )

    if args.sync_gitcode:
        sync_to_gitcode(args.output_dir, args.sync_gitcode, args.tag)
    if args.sync_github:
        sync_to_github(args.output_dir, args.sync_github, args.tag, args.target_sha)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
