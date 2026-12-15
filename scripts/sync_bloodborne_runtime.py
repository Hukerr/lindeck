#!/usr/bin/env python3
"""Build-prep, audit, Ed25519 sign, and dual-host publish pipeline for LinDeck's
Bloodborne (ayozetr/bloodborne_linux) Handheld No-DLSS runtime mirror.

Six privilege-isolated subcommands:
  1. check-plan   : Ed25519-verifies the live manifest and decides whether to build,
                    renew the live manifest signature only, skip, or fail closed on
                    accidental downgrade.
  2. patch-source : Compliance strip (no DLSS / no Dommo non-commercial assets),
                    inject RECOMPLAUNCHER=1, harden appimage-sharun.sh, emit GPLv3
                    notices/docs/patch and optional corresponding source archive.
  3. audit        : Fail-closed verification of built ELF64 x86_64 AppImage and
                    unpacked AppDir (forbids DLSS/Dommo/FSR4-DLL, requires
                    RECOMPLAUNCHER=1 and license/notice files).
  4. sign         : Isolated Ed25519 signing job holding LINDECK_RUNTIME_SIGNING_KEY;
                    chunks AppImage <= 70 MiB, enforces verified anti-downgrade &
                    monotonic release_sequence, emits deterministic UTF-8 (no BOM)
                    bloodborne-runtime.json + raw 64-byte bloodborne-runtime.json.sig
                    + BLOODBORNE_SHA256SUMS.txt, and self-verifies immediately.
  5. renew-manifest: Isolated Ed25519 renewal subcommand that re-signs the verified
                    live manifest with refreshed expiry & monotonic release_sequence
                    without changing or downgrading the live binary/chunks.
  6. publish      : Re-verifies Ed25519 signature & manifest/chunk digests before
                    uploading to GitCode & GitHub prerelease `bloodborne-runtime`,
                    supports manifest-only renewals, retains >= 2 historical build
                    versions of chunks on full builds, and guards GitCode
                    `/releases/latest`.
"""

from __future__ import annotations

import argparse
import base64
from datetime import datetime, timedelta, timezone
import difflib
import fnmatch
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
import tarfile
import time
import urllib.error
import urllib.parse
import urllib.request

# ==================== Architecture Contract Constants ====================

MANIFEST_SCHEMA_VERSION = 1
RUNTIME_ID = "bloodborne"
PROVIDER = "lindeck-nodlss"
DEFAULT_TAG = "bloodborne-runtime"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"
DEFAULT_UPSTREAM_REPO = "ayozetr/bloodborne_linux"
DEFAULT_PINNED_TAG = "0.70-linux.12"
DEFAULT_PINNED_COMMIT = "d9778b8def4820bf735ca7e815470514d3c7a90f"
DEFAULT_BUILD_SUFFIX = "lindeck.1"
DEFAULT_KEY_ID = "lindeck-runtime-2026-01"
EMBEDDED_PUBLIC_KEY_HEX = "1dce92e64d3ae22f35e30ea2213a7fbddd4de31c7bf0be63829a269005fbd3ef"
DEFAULT_CHUNK_BYTES = 70 * 1024 * 1024  # 70 MiB per chunk (safely under GitCode 100 MiB cap)
DEFAULT_EXPIRY_DAYS = 180
DEFAULT_RENEW_WINDOW_DAYS = 30
RETAIN_HISTORICAL_BUILDS = 2

MANIFEST_FILENAME = "bloodborne-runtime.json"
MANIFEST_SIG_FILENAME = "bloodborne-runtime.json.sig"
SUMS_FILENAME = "BLOODBORNE_SHA256SUMS.txt"

DISPLAY_NAME_ZH = "《血源诅咒》LinDeck 掌机优化版 (无 DLSS)"
LICENSE_ID = "GPL-3.0-or-later"
RELEASE_TITLE = "LinDeck Bloodborne Handheld No-DLSS Runtime"

LICENSE_FILENAME = "LICENSE"
NOTICE_FILENAME = "NOTICE"
ATTRIBUTION_FILENAME = "ATTRIBUTION.md"
BUILD_DOC_FILENAME = "BUILD.md"
PATCH_FILENAME = "lindeck-nodlss.patch"
RETAINED_ASSETS_META_FILENAME = ".retained-assets.json"
RENEW_ONLY_MARKER_FILENAME = ".renew-only.json"

REQUIRED_META_DOCS = (
    LICENSE_FILENAME,
    NOTICE_FILENAME,
    ATTRIBUTION_FILENAME,
    BUILD_DOC_FILENAME,
    PATCH_FILENAME,
)

MIN_APPIMAGE_BYTES = 40 * 1024 * 1024   # 40 MiB lower sanity bound
MAX_APPIMAGE_BYTES = 300 * 1024 * 1024  # 300 MiB upper safety bound
MAX_RELEASE_BODY_BYTES = 28_000
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
GITHUB_API_BASE = "https://api.github.com"
USER_AGENT = "LinDeck-Bloodborne-Runtime/1.0"
GITCODE_UPLOAD_PACING_SECS = 0.5

ELF_MAGIC = b"\x7fELF"
ELF_CLASS_64 = 2
ELF_DATA_LSB = 1
ELF_MACHINE_X86_64 = 62
ELF64_HEADER_MIN_BYTES = 64

HEX40_RE = re.compile(r"^[0-9a-fA-F]{40}$")
HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")
SEMVER_TAG_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
VERSION_TOKEN_RE = re.compile(r"(\d+|[a-zA-Z]+)")

APPIMAGE_CHUNK_RE = re.compile(
    r"^Bloodborne-bbport-(?P<ver>.+)-x86_64\.AppImage\.part\d+$"
)
SOURCE_ARCHIVE_RE = re.compile(
    r"^bbport-lindeck-(?P<ver>.+)-source\.tar\.xz(?:\.part\d+)?$"
)

# Forbidden basename glob patterns (matched case-insensitively during audit)
FORBIDDEN_BASENAME_GLOBS = (
    "libnvidia-ngx-dlss*",
    "libnvidia-ngx-dlssg*",
    "libnvidia-ngx*",
    "libbbport_dlss.so*",
    "libnvsdk_ngx.a",
    "nvngx_dlss*",
    "nvngx_*",
    "_nvngx*",
    "nvidia-dlss-license.txt",
    "*dlss*license*",
    "gesturetop.json",
    "amdxcffx64.dll",
)

# Forbidden relative POSIX path regexes (matched case-insensitively during audit)
FORBIDDEN_RELPATH_RES = (
    re.compile(r"(?:^|/)menu_prompts/xbox(?:/|$)", re.IGNORECASE),
    re.compile(r"(?:^|/)menu_prompts/switch(?:/|$)", re.IGNORECASE),
)

LINDECK_NODLSS_GUARD_MARKER = "# LinDeck Handheld No-DLSS guard:"
LINDECK_RECOMPLAUNCHER_LINE = "export RECOMPLAUNCHER=1"
LINDECK_NOTICE_MARKER = "=== LinDeck Handheld No-DLSS Modification Notice (GPLv3"


class SigningKeyError(RuntimeError):
    """Raised when Ed25519 signing key is missing, invalid, or mismatches expected pubkey."""


class AuditFailureError(RuntimeError):
    """Raised when built AppImage or extracted AppDir fails compliance/integrity audit."""


# ==================== Atomic File, Hashing & Validation Helpers ====================


def write_file_atomic(target: Path, data: bytes) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.parent / f".{target.name}.{os.getpid()}.tmp"
    try:
        tmp.write_bytes(data)
        tmp.replace(target)
    finally:
        if tmp.exists():
            tmp.unlink(missing_ok=True)


def write_text_lf_atomic(target: Path, text: str) -> None:
    normalized = text.replace("\r\n", "\n").replace("\r", "\n")
    write_file_atomic(target, normalized.encode("utf-8"))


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


def validate_safe_token(value: str, label: str) -> str:
    cleaned = value.strip()
    if (
        not cleaned
        or ".." in cleaned
        or "/" in cleaned
        or "\\" in cleaned
        or "\x00" in cleaned
        or any(ch.isspace() or ord(ch) < 32 for ch in cleaned)
    ):
        raise ValueError(f"Unsafe {label}: {value!r}")
    return cleaned


def validate_commit_sha(sha: str) -> str:
    cleaned = sha.strip().lower()
    if not HEX40_RE.fullmatch(cleaned):
        raise ValueError(f"Invalid 40-char Git commit SHA: {sha!r}")
    return cleaned


def validate_hex64(value: str, label: str = "hex64") -> str:
    cleaned = value.strip().lower()
    if not HEX64_RE.fullmatch(cleaned):
        raise ValueError(f"Invalid 64-char hex {label}")
    return cleaned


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
            f"AppImage {path.name} has unexpected ELF e_machine={e_machine} "
            f"(expected {ELF_MACHINE_X86_64} x86_64)"
        )
    return size


def split_file_into_chunks(
    src_path: Path,
    asset_name: str,
    out_dir: Path,
    chunk_bytes: int = DEFAULT_CHUNK_BYTES,
) -> list[dict]:
    """Deterministically split `src_path` into `<asset_name>.part00`, `.part01`, ..."""
    if chunk_bytes < 1024:
        raise ValueError("chunk_bytes must be >= 1024")
    safe_name = validate_safe_filename(asset_name, label="asset name")
    out_dir.mkdir(parents=True, exist_ok=True)

    size_bytes = src_path.stat().st_size
    if size_bytes <= 0:
        raise ValueError(f"Input file {src_path} is empty")

    chunks_meta: list[dict] = []
    idx = 0
    with src_path.open("rb") as src:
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

            chunks_meta.append(
                {
                    "name": part_name,
                    "size": written,
                    "sha256": h256.hexdigest(),
                }
            )
            idx += 1

    if not chunks_meta:
        raise ValueError(f"Input file {src_path} produced zero chunks")
    return chunks_meta


def parse_rfc3339_utc(value: str) -> datetime:
    cleaned = value.strip()
    if not cleaned.endswith("Z"):
        raise ValueError(f"Timestamp must be UTC RFC3339 ending with 'Z': {value!r}")
    return datetime.strptime(cleaned, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)


def format_rfc3339_utc(dt: datetime) -> str:
    return dt.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def make_appimage_asset_name(build_version: str) -> str:
    safe_ver = validate_safe_token(build_version, "build_version")
    return f"Bloodborne-bbport-{safe_ver}-x86_64.AppImage"


def make_source_archive_name(build_version: str) -> str:
    safe_ver = validate_safe_token(build_version, "build_version")
    return f"bbport-lindeck-{safe_ver}-source.tar.xz"


def parse_managed_build_version(filename: str) -> str | None:
    """Extract `<build_version>` from Bloodborne runtime chunks or source archives."""
    for rx in (APPIMAGE_CHUNK_RE, SOURCE_ARCHIVE_RE):
        m = rx.fullmatch(filename)
        if m:
            return m.group("ver")
    return None


def _natural_version_sort_key(version: str) -> list[tuple[int, int | str]]:
    """Natural sort key so e.g. `0.70-linux.12-lindeck.2` > `0.70-linux.9-lindeck.1`."""
    key: list[tuple[int, int | str]] = []
    for tok in VERSION_TOKEN_RE.findall(version):
        if tok.isdigit():
            key.append((1, int(tok)))
        else:
            key.append((0, tok.lower()))
    return key


def compare_build_versions(a: str, b: str) -> int:
    """Compare two build_version strings naturally (-1 if a < b, 0 if a == b, 1 if a > b)."""
    ka = _natural_version_sort_key(a.strip())
    kb = _natural_version_sort_key(b.strip())
    if ka < kb:
        return -1
    if ka > kb:
        return 1
    return 0


# ==================== Ed25519 Cryptography Helpers ====================


def _import_ed25519():
    try:
        from cryptography.exceptions import InvalidSignature
        from cryptography.hazmat.primitives import serialization
        from cryptography.hazmat.primitives.asymmetric.ed25519 import (
            Ed25519PrivateKey,
            Ed25519PublicKey,
        )
    except ImportError as exc:
        raise RuntimeError(
            "The 'cryptography' Python package is required for Ed25519 signing/verification. "
            "Install it with: python3 -m pip install cryptography"
        ) from exc
    return Ed25519PrivateKey, Ed25519PublicKey, serialization, InvalidSignature


def load_ed25519_private_key(raw_key: str):
    """Parse an Ed25519 private key from base64 32-byte raw seed or PEM (fail closed).

    Never includes secret key material in error messages.
    """
    Ed25519PrivateKey, _Ed25519PublicKey, serialization, _InvalidSignature = _import_ed25519()

    cleaned = (raw_key or "").strip()
    if not cleaned:
        raise SigningKeyError(
            "LINDECK_RUNTIME_SIGNING_KEY is missing or empty; refusing unsigned release (fail closed)"
        )

    if cleaned.startswith("-----BEGIN"):
        try:
            key = serialization.load_pem_private_key(cleaned.encode("utf-8"), password=None)
        except Exception as exc:
            raise SigningKeyError(
                "LINDECK_RUNTIME_SIGNING_KEY PEM could not be parsed as an unencrypted Ed25519 private key"
            ) from exc
        if not isinstance(key, Ed25519PrivateKey):
            raise SigningKeyError("LINDECK_RUNTIME_SIGNING_KEY PEM is not an Ed25519 private key")
        return key

    # Base64-encoded 32-byte raw Ed25519 seed (standard or URL-safe)
    compact = "".join(cleaned.split())
    decoded: bytes | None = None
    for decoder in (base64.b64decode, base64.urlsafe_b64decode):
        try:
            padded = compact + ("=" * ((4 - len(compact) % 4) % 4))
            candidate = decoder(padded.encode("ascii"))
            if len(candidate) == 32:
                decoded = candidate
                break
        except Exception:
            continue

    if decoded is None or len(decoded) != 32:
        raise SigningKeyError(
            "LINDECK_RUNTIME_SIGNING_KEY must be a base64-encoded 32-byte raw Ed25519 seed or Ed25519 PEM"
        )

    try:
        return Ed25519PrivateKey.from_private_bytes(decoded)
    except Exception as exc:
        raise SigningKeyError("Failed to initialize Ed25519 private key from 32-byte seed") from exc


def public_key_hex_from_private(private_key) -> str:
    _Ed25519PrivateKey, _Ed25519PublicKey, serialization, _InvalidSignature = _import_ed25519()
    raw_pub = private_key.public_key().public_bytes(
        encoding=serialization.Encoding.Raw,
        format=serialization.PublicFormat.Raw,
    )
    return raw_pub.hex()


def verify_ed25519_signature(
    payload_bytes: bytes,
    sig_bytes: bytes,
    pubkey_hex: str,
) -> None:
    """Verify a raw 64-byte Ed25519 signature over `payload_bytes` using hex public key."""
    _Ed25519PrivateKey, Ed25519PublicKey, _serialization, InvalidSignature = _import_ed25519()
    norm_hex = validate_hex64(pubkey_hex, label="Ed25519 public key")
    if len(sig_bytes) != 64:
        raise ValueError(
            f"Ed25519 signature must be exactly 64 raw bytes (got {len(sig_bytes)} bytes)"
        )
    pub = Ed25519PublicKey.from_public_bytes(bytes.fromhex(norm_hex))
    try:
        pub.verify(sig_bytes, payload_bytes)
    except InvalidSignature as exc:
        raise ValueError("Ed25519 signature verification failed") from exc


# ==================== Subcommand 1: patch-source ====================


def _patch_appimage_sharun_text(original: str) -> str:
    """Apply LinDeck Handheld No-DLSS patches to `packaging/appimage-sharun.sh`."""
    text = original.replace("\r\n", "\n").replace("\r", "\n")
    lines = text.splitlines(keepends=True)

    # 1. Inject `export RECOMPLAUNCHER=1` right after `export BB_PREBUILT=1`
    bb_prebuilt_idx: int | None = None
    has_recomp_export = False
    for idx, line in enumerate(lines):
        stripped = line.strip()
        if stripped == "export BB_PREBUILT=1":
            bb_prebuilt_idx = idx
            if idx + 1 < len(lines) and lines[idx + 1].strip() == LINDECK_RECOMPLAUNCHER_LINE:
                has_recomp_export = True
            elif (
                idx + 2 < len(lines)
                and lines[idx + 2].strip() == LINDECK_RECOMPLAUNCHER_LINE
            ):
                has_recomp_export = True
            break

    if bb_prebuilt_idx is None:
        raise ValueError(
            "packaging/appimage-sharun.sh missing expected 'export BB_PREBUILT=1' line (fail closed)"
        )

    if not has_recomp_export:
        lines.insert(
            bb_prebuilt_idx + 1,
            "# LinDeck: disable upstream GitHub self-updater without overriding BB_DATA_DIR.\n"
            f"{LINDECK_RECOMPLAUNCHER_LINE}\n",
        )

    # 2. Replace/neutralize the DLSS copy block with an explicit hard-fail guard
    dlss_start_re = re.compile(
        r"""^\s*if\s+\[\[\s+-f\s+["']?\$root/out/libbbport_dlss\.so["']?\s+\]\];\s+then\s*$"""
    )
    if_start_re = re.compile(r"^\s*if\s+")
    fi_end_re = re.compile(r"^\s*fi\b")

    guard_block = [
        f"{LINDECK_NODLSS_GUARD_MARKER} fail hard if any proprietary NVIDIA DLSS artifacts exist.\n",
        "for _lindeck_dlss in \\\n",
        '    "$root"/out/libbbport_dlss.so* \\\n',
        '    "$root"/out/libnvidia-ngx-dlss* \\\n',
        '    "$root"/out/libnvsdk_ngx.a \\\n',
        '    "$root"/out/NVIDIA-DLSS-LICENSE.txt; do\n',
        '    if [[ -e "$_lindeck_dlss" || -L "$_lindeck_dlss" ]]; then\n',
        '        echo "ERROR: Forbidden DLSS artifact detected in LinDeck No-DLSS build: $_lindeck_dlss" >&2\n',
        "        exit 1\n",
        "    fi\n",
        "done\n",
    ]

    block_start: int | None = None
    block_end: int | None = None
    for idx, line in enumerate(lines):
        if dlss_start_re.match(line):
            block_start = idx
            depth = 1
            j = idx + 1
            while j < len(lines) and depth > 0:
                if if_start_re.match(lines[j]):
                    depth += 1
                elif fi_end_re.match(lines[j]):
                    depth -= 1
                    if depth == 0:
                        block_end = j
                        break
                j += 1
            break

    if block_start is not None:
        if block_end is None:
            raise ValueError(
                "Unterminated 'if [[ -f $root/out/libbbport_dlss.so ]]; then' block in packaging/appimage-sharun.sh"
            )
        lines[block_start : block_end + 1] = guard_block
    elif any(LINDECK_NODLSS_GUARD_MARKER in ln for ln in lines):
        pass  # Already patched idempotently
    else:
        raise ValueError(
            "packaging/appimage-sharun.sh missing expected DLSS packaging block (fail closed)"
        )

    result = "".join(lines)
    if not result.endswith("\n"):
        result += "\n"
    return result


def _clean_menu_prompts_readme(upstream_repo: str, upstream_tag: str, build_version: str) -> str:
    return (
        "# Button prompts (LinDeck Handheld No-DLSS Build)\n\n"
        f"This build (`{build_version}`, based on `{upstream_repo}` `{upstream_tag}`) removed\n"
        "Dommo's non-commercial button prompt and gesture assets (`xbox/`, `switch/`,\n"
        "`gesturetop.json`) for strict open-source redistribution compliance.\n\n"
        "The port falls back cleanly to upstream's built-in letter prompts (`gpu/shim/bbport_button_prompts.cpp`).\n"
    )


def _build_modified_notice(
    upstream_notice: str,
    *,
    upstream_repo: str,
    upstream_tag: str,
    upstream_commit: str,
    build_version: str,
    mod_date: str,
) -> str:
    base = upstream_notice.replace("\r\n", "\n").replace("\r", "\n").rstrip("\n")
    # Strip any prior LinDeck block if re-run idempotently
    marker_pos = base.find(LINDECK_NOTICE_MARKER)
    if marker_pos >= 0:
        base = base[:marker_pos].rstrip("\n")

    appendix = (
        "\n\n"
        f"{LINDECK_NOTICE_MARKER} §5(a)) ===\n\n"
        f"Modified by LinDeck on {mod_date} for build `{build_version}`.\n"
        f"Upstream source: https://github.com/{upstream_repo}\n"
        f"Pinned upstream tag: {upstream_tag}\n"
        f"Pinned upstream commit: {upstream_commit}\n\n"
        "Summary of modifications made by LinDeck:\n"
        "1. Excluded NVIDIA DLSS bridge & proprietary NGX DLSS binaries (`tools/build_dlss.sh` is not\n"
        "   invoked; `packaging/appimage-sharun.sh` is hardened to exit with error if any DLSS files\n"
        "   exist under `out/`).\n"
        "2. Removed Dommo's non-commercial button prompt & gesture assets (`assets/menu_prompts/xbox`,\n"
        "   `assets/menu_prompts/switch`, `assets/menu_prompts/gesturetop.json`, and original\n"
        "   `assets/menu_prompts/README.md`); upstream's built-in letter prompts fallback is used.\n"
        "3. Added `export RECOMPLAUNCHER=1` inside the AppImage `bin/bloodborne` entrypoint right after\n"
        "   `export BB_PREBUILT=1` so upstream's GitHub self-updater is disabled while leaving\n"
        "   `BB_DATA_DIR` untouched, allowing LinDeck to manage verified updates and offline rollback.\n\n"
        "This distribution contains ZERO PlayStation 4 / Bloodborne game files, firmware, decryption\n"
        "keys, or copyrighted Sony/FromSoftware assets. Users must provide their own legally dumped\n"
        "game files.\n\n"
        "Corresponding source code, the unified patch (`lindeck-nodlss.patch`), and reproducible build\n"
        "instructions (`BUILD.md`) are published alongside this binary under GPL-3.0-or-later.\n"
    )
    return base + appendix


def _get_git_submodules_status(source_dir: Path) -> list[str]:
    git_marker = source_dir / ".git"
    if not git_marker.exists():
        return []
    try:
        proc = subprocess.run(
            ["git", "-C", str(source_dir), "submodule", "status", "--recursive"],
            capture_output=True,
            text=True,
            check=False,
            timeout=20,
        )
        if proc.returncode == 0:
            return [line.strip() for line in proc.stdout.splitlines() if line.strip()]
    except Exception:
        pass
    return []


def _generate_attribution_md(
    *,
    upstream_repo: str,
    upstream_tag: str,
    upstream_commit: str,
    build_version: str,
    mod_date: str,
) -> str:
    return (
        "# LinDeck Bloodborne Handheld No-DLSS Runtime Attribution\n\n"
        f"- Build Version: `{build_version}`\n"
        f"- Build Date (UTC): `{mod_date}`\n"
        f"- Provider: `{PROVIDER}` (`{RUNTIME_ID}`)\n"
        f"- Upstream Fork: https://github.com/{upstream_repo}\n"
        f"- Base Project: https://github.com/deadinside28/bloodborne_pc\n"
        f"- Pinned Upstream Tag: `{upstream_tag}`\n"
        f"- Pinned Upstream Commit: `{upstream_commit}`\n"
        f"- Overall Distribution License: `{LICENSE_ID}` (GNU General Public License v3.0 or later)\n"
        f"- Ed25519 Signing Key ID: `{DEFAULT_KEY_ID}`\n\n"
        "## Compliance & Content Guarantee\n\n"
        "- **100% Open-Source Self-Build**: Compiled in a clean Arch Linux container directly from\n"
        "  the pinned upstream commit with `lindeck-nodlss.patch` applied.\n"
        "- **No Proprietary NVIDIA DLSS**: `tools/build_dlss.sh` is never run, `DLSS_SDK_ROOT` is\n"
        "  unset, and both `packaging/appimage-sharun.sh` and the post-build `audit` gate fail closed\n"
        "  if any `libnvidia-ngx-dlss*`, `libbbport_dlss.so*`, `libnvsdk_ngx.a`, or `nvngx_dlss*` file\n"
        "  appears.\n"
        "- **No Non-Commercial Prompt Assets**: Dommo's Nexus Mods assets (`xbox/`, `switch/`,\n"
        "  `gesturetop.json`) are removed prior to compilation; upstream's built-in letter prompts\n"
        "  fallback is used.\n"
        "- **No Proprietary FSR 4.1.1 Windows DLL**: `amdxcffx64.dll` is forbidden and never bundled.\n"
        "  Open-source AMD FidelityFX FSR 3.1 / Q2RTX FSR 4 v07 MIT shader assets are included with\n"
        "  `LICENSE-FSR4-v07.txt`.\n"
        "- **No Game Data / Keys / Firmware**: Contains zero PlayStation 4 / Bloodborne game files,\n"
        "  PKG archives, firmware, or decryption keys. Users supply their own legally dumped game files.\n\n"
        "## Third-Party Open-Source Notices\n\n"
        "Full copyright and license notices are preserved in `LICENSE`, `NOTICE`, and inside the\n"
        "AppImage under `share/bbport/` (including shadPS4 GPL-2.0-or-later, bbnet20 GPL-3.0-or-later,\n"
        "AMD FidelityFX MIT, Q2RTX FSR4 v07 MIT, librecompachievements MIT/Apache-2.0, and Arch Linux\n"
        "runtime libraries bundled via quick-sharun).\n"
    )


def _generate_build_md(
    *,
    upstream_repo: str,
    upstream_tag: str,
    upstream_commit: str,
    build_version: str,
    mod_date: str,
    submodules: list[str],
) -> str:
    sub_section = (
        "\n".join(f"- `{line}`" for line in submodules)
        if submodules
        else "- (Submodule SHAs recorded from git checkout during CI build; see source tarball.)"
    )
    return (
        "# Reproducible Build Guide — LinDeck Bloodborne Handheld No-DLSS Runtime\n\n"
        f"- Build Version: `{build_version}`\n"
        f"- Date (UTC): `{mod_date}`\n"
        f"- Upstream Repository: `https://github.com/{upstream_repo}`\n"
        f"- Pinned Upstream Tag: `{upstream_tag}`\n"
        f"- Pinned Upstream Commit: `{upstream_commit}`\n\n"
        "## Pinned Submodule SHAs\n\n"
        f"{sub_section}\n\n"
        "## Clean Reproducible Build Steps (Arch Linux Container, No DLSS)\n\n"
        "```bash\n"
        "# 1. Clone pinned upstream commit and submodules\n"
        f"git clone https://github.com/{upstream_repo}.git bloodborne_linux\n"
        f"git -C bloodborne_linux checkout --detach {upstream_commit}\n"
        "git -C bloodborne_linux submodule update --init --recursive\n\n"
        "# 2. Apply LinDeck No-DLSS compliance stripping & patches\n"
        "python3 scripts/sync_bloodborne_runtime.py patch-source \\\n"
        "  --source-dir bloodborne_linux \\\n"
        f"  --upstream-tag {upstream_tag} \\\n"
        f"  --upstream-commit {upstream_commit} \\\n"
        f"  --build-version {build_version} \\\n"
        "  --out-meta-dir meta \\\n"
        "  --pack-source\n\n"
        "# 3. Build upstream Arch Linux build container\n"
        "docker build --network host -t bbport-lindeck-arch \\\n"
        "  -f bloodborne_linux/packaging/appimage-arch.Dockerfile \\\n"
        "  bloodborne_linux/packaging\n\n"
        "# 4. Compile & package WITHOUT tools/build_dlss.sh, WITHOUT DLSS_SDK_ROOT\n"
        "docker run --rm --network host --user \"$(id -u):$(id -g)\" -e HOME=/home/builder \\\n"
        "  -v \"$PWD/bloodborne_linux:/src\" -w /src bbport-lindeck-arch bash -c '\n"
        "    set -euo pipefail\n"
        "    unset DLSS_SDK_ROOT BB_RCA_GAME_KEY_FILE\n"
        "    git config --global --add safe.directory /src\n"
        "    bash build.sh\n"
        "    bash packaging/appimage-sharun.sh\n"
        "  '\n\n"
        "# 5. Unpack and run LinDeck compliance audit\n"
        "chmod +x bloodborne_linux/dist/Bloodborne-bbport-x86_64.AppImage\n"
        "mkdir -p extract && (cd extract && APPIMAGE_EXTRACT_AND_RUN=1 \\\n"
        "  ../bloodborne_linux/dist/Bloodborne-bbport-x86_64.AppImage --appimage-extract)\n"
        "python3 scripts/sync_bloodborne_runtime.py audit \\\n"
        "  --appimage bloodborne_linux/dist/Bloodborne-bbport-x86_64.AppImage \\\n"
        "  --extracted-dir extract/squashfs-root\n"
        "```\n"
    )


def _is_forbidden_relpath_or_name(rel_posix: str, name: str) -> str | None:
    """Return matched forbidden rule if `rel_posix` or `name` is disallowed, else None."""
    lower_name = name.lower()
    for pattern in FORBIDDEN_BASENAME_GLOBS:
        if fnmatch.fnmatch(lower_name, pattern):
            return f"basename:{pattern}"
    for rx in FORBIDDEN_RELPATH_RES:
        if rx.search(rel_posix):
            return f"path:{rx.pattern}"
    return None


def _pack_corresponding_source_tarball(
    source_dir: Path,
    meta_dir: Path,
    build_version: str,
    build_script_path: Path | None,
) -> Path:
    """Create reproducible corresponding source `.tar.xz` (GPLv3 §6) inside `meta_dir`."""
    archive_name = make_source_archive_name(build_version)
    top_dir = archive_name.removesuffix(".tar.xz")
    dest_path = meta_dir / archive_name
    tmp_path = meta_dir / f".{archive_name}.{os.getpid()}.tmp"

    def _reset_tarinfo(ti: tarfile.TarInfo) -> tarfile.TarInfo:
        ti.uid = 0
        ti.gid = 0
        ti.uname = "root"
        ti.gname = "root"
        ti.mtime = 0
        return ti

    try:
        with tarfile.open(tmp_path, mode="w:xz") as tf:
            for dirpath, dirnames, filenames in os.walk(source_dir, followlinks=False):
                rel_dir = Path(dirpath).relative_to(source_dir)
                rel_dir_parts = rel_dir.parts

                # Prune excluded directories in-place (sorted for deterministic archive order)
                kept_dirs: list[str] = []
                for dname in sorted(dirnames):
                    if dname in (".git", "__pycache__"):
                        continue
                    if not rel_dir_parts and dname in ("out", "dist"):
                        continue
                    if rel_dir_parts == ("fsr4_shaders",) and dname == "opt":
                        continue
                    rel_child = (rel_dir / dname).as_posix()
                    if _is_forbidden_relpath_or_name(rel_child, dname) is not None:
                        continue
                    kept_dirs.append(dname)
                dirnames[:] = kept_dirs

                for fname in sorted(filenames):
                    if fname == ".git" or fname.endswith(".pyc"):
                        continue
                    rel_file = (rel_dir / fname).as_posix()
                    # Exclude large downloaded FSR4 shader binaries while preserving LICENSE-FSR4-v07.txt
                    if rel_dir_parts and rel_dir_parts[0] == "fsr4_shaders":
                        if fname.lower() != "license-fsr4-v07.txt" and fname.lower().endswith(
                            (".spv", ".bin")
                        ):
                            continue
                    if _is_forbidden_relpath_or_name(rel_file, fname) is not None:
                        continue
                    full_path = Path(dirpath) / fname
                    arcname = f"{top_dir}/{rel_file}"
                    tf.add(full_path, arcname=arcname, recursive=False, filter=_reset_tarinfo)

            # Include LinDeck patch, attribution, build guide, and build pipeline script
            extra_files: list[tuple[Path, str]] = [
                (meta_dir / PATCH_FILENAME, f"{top_dir}/lindeck-meta/{PATCH_FILENAME}"),
                (meta_dir / ATTRIBUTION_FILENAME, f"{top_dir}/lindeck-meta/{ATTRIBUTION_FILENAME}"),
                (meta_dir / BUILD_DOC_FILENAME, f"{top_dir}/lindeck-meta/{BUILD_DOC_FILENAME}"),
            ]
            if build_script_path is not None and build_script_path.is_file():
                extra_files.append(
                    (build_script_path, f"{top_dir}/lindeck-meta/{build_script_path.name}")
                )
            for src_file, arcname in extra_files:
                if src_file.is_file():
                    tf.add(src_file, arcname=arcname, recursive=False, filter=_reset_tarinfo)

        tmp_path.replace(dest_path)
    finally:
        if tmp_path.exists():
            tmp_path.unlink(missing_ok=True)

    return dest_path


def patch_source(
    source_dir: Path,
    *,
    upstream_repo: str = DEFAULT_UPSTREAM_REPO,
    upstream_tag: str = DEFAULT_PINNED_TAG,
    upstream_commit: str = DEFAULT_PINNED_COMMIT,
    build_version: str = "",
    out_meta_dir: Path,
    pack_source: bool = False,
    build_script_path: Path | None = None,
    mod_date: str = "",
) -> dict:
    """Strip non-commercial / DLSS assets, patch upstream packaging, and emit GPLv3 meta."""
    if not source_dir.is_dir():
        raise FileNotFoundError(f"Source directory does not exist: {source_dir}")

    safe_tag = validate_safe_token(upstream_tag, "upstream_tag")
    safe_commit = validate_commit_sha(upstream_commit)
    safe_ver = validate_safe_token(
        build_version.strip() or f"{safe_tag}-{DEFAULT_BUILD_SUFFIX}",
        "build_version",
    )
    effective_date = mod_date.strip() or datetime.now(timezone.utc).strftime("%Y-%m-%d")

    required_checkout_files = (
        source_dir / "build.sh",
        source_dir / "packaging" / "appimage-sharun.sh",
        source_dir / LICENSE_FILENAME,
        source_dir / NOTICE_FILENAME,
    )
    missing_req = [
        str(p.relative_to(source_dir).as_posix())
        for p in required_checkout_files
        if not p.is_file()
    ]
    if missing_req:
        raise FileNotFoundError(
            f"Source checkout at {source_dir} is missing required upstream files: {missing_req}"
        )

    out_meta_dir.mkdir(parents=True, exist_ok=True)

    # 1. Strip Dommo non-commercial prompt assets
    prompts_dir = source_dir / "assets" / "menu_prompts"
    removed_paths: list[str] = []
    for rel_item in ("xbox", "switch", "gesturetop.json"):
        target = prompts_dir / rel_item
        if target.is_symlink() or target.is_file():
            target.unlink()
            removed_paths.append(f"assets/menu_prompts/{rel_item}")
        elif target.is_dir():
            shutil.rmtree(target)
            removed_paths.append(f"assets/menu_prompts/{rel_item}/")

    prompts_readme = prompts_dir / "README.md"
    orig_prompts_readme = (
        prompts_readme.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
        if prompts_readme.is_file()
        else ""
    )
    new_prompts_readme = _clean_menu_prompts_readme(upstream_repo, safe_tag, safe_ver)
    write_text_lf_atomic(prompts_readme, new_prompts_readme)

    # 2. Remove any pre-existing DLSS artifacts under out/
    out_dir_src = source_dir / "out"
    if out_dir_src.is_dir():
        for pattern in (
            "libbbport_dlss.so*",
            "libnvidia-ngx-dlss*",
            "libnvsdk_ngx.a",
            "NVIDIA-DLSS-LICENSE.txt",
        ):
            for match in sorted(out_dir_src.glob(pattern)):
                if not match.exists() and not match.is_symlink():
                    continue
                if match.is_symlink() or match.is_file():
                    match.unlink()
                    removed_paths.append(f"out/{match.name}")
                elif match.is_dir():
                    shutil.rmtree(match)
                    removed_paths.append(f"out/{match.name}/")

    # 3. Patch packaging/appimage-sharun.sh
    sharun_path = source_dir / "packaging" / "appimage-sharun.sh"
    sharun_mode = sharun_path.stat().st_mode
    orig_sharun = sharun_path.read_text(encoding="utf-8").replace("\r\n", "\n")
    patched_sharun = _patch_appimage_sharun_text(orig_sharun)
    write_text_lf_atomic(sharun_path, patched_sharun)
    try:
        os.chmod(sharun_path, sharun_mode)
    except OSError:
        pass

    # 4. Copy LICENSE and emit GPLv3 §5(a) modified NOTICE into both source_dir and out_meta_dir
    license_text = (source_dir / LICENSE_FILENAME).read_text(encoding="utf-8", errors="replace")
    write_text_lf_atomic(out_meta_dir / LICENSE_FILENAME, license_text)

    notice_path = source_dir / NOTICE_FILENAME
    orig_notice = notice_path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
    modified_notice = _build_modified_notice(
        orig_notice,
        upstream_repo=upstream_repo,
        upstream_tag=safe_tag,
        upstream_commit=safe_commit,
        build_version=safe_ver,
        mod_date=effective_date,
    )
    write_text_lf_atomic(notice_path, modified_notice)
    write_text_lf_atomic(out_meta_dir / NOTICE_FILENAME, modified_notice)

    # 5. Record unified diff into lindeck-nodlss.patch
    diff_chunks: list[str] = [
        f"# LinDeck Handheld No-DLSS patchset for {upstream_repo}@{safe_tag} ({safe_commit})\n",
        f"# Build version: {safe_ver} | Date (UTC): {effective_date}\n",
    ]
    if removed_paths:
        diff_chunks.append("# Removed non-commercial / forbidden paths:\n")
        for rp in removed_paths:
            diff_chunks.append(f"#   - {rp}\n")
    diff_chunks.append("\n")

    for rel_path, before_text, after_text in (
        ("packaging/appimage-sharun.sh", orig_sharun, patched_sharun),
        ("assets/menu_prompts/README.md", orig_prompts_readme, new_prompts_readme),
        ("NOTICE", orig_notice, modified_notice),
    ):
        udiff = list(
            difflib.unified_diff(
                before_text.splitlines(keepends=True),
                after_text.splitlines(keepends=True),
                fromfile=f"a/{rel_path}",
                tofile=f"b/{rel_path}",
            )
        )
        if udiff:
            diff_chunks.extend(udiff)
            if not udiff[-1].endswith("\n"):
                diff_chunks.append("\n")

    patch_path = out_meta_dir / PATCH_FILENAME
    write_text_lf_atomic(patch_path, "".join(diff_chunks))

    # 6. Emit ATTRIBUTION.md and BUILD.md
    submodules = _get_git_submodules_status(source_dir)
    write_text_lf_atomic(
        out_meta_dir / ATTRIBUTION_FILENAME,
        _generate_attribution_md(
            upstream_repo=upstream_repo,
            upstream_tag=safe_tag,
            upstream_commit=safe_commit,
            build_version=safe_ver,
            mod_date=effective_date,
        ),
    )
    write_text_lf_atomic(
        out_meta_dir / BUILD_DOC_FILENAME,
        _generate_build_md(
            upstream_repo=upstream_repo,
            upstream_tag=safe_tag,
            upstream_commit=safe_commit,
            build_version=safe_ver,
            mod_date=effective_date,
            submodules=submodules,
        ),
    )

    # 7. Optionally pack corresponding source archive (GPLv3 §6)
    source_archive_path: str | None = None
    source_archive_size: int | None = None
    if pack_source:
        script_path = build_script_path if build_script_path is not None else Path(__file__).resolve()
        packed = _pack_corresponding_source_tarball(
            source_dir=source_dir,
            meta_dir=out_meta_dir,
            build_version=safe_ver,
            build_script_path=script_path,
        )
        source_archive_path = str(packed.name)
        source_archive_size = packed.stat().st_size

    summary = {
        "upstream_repo": upstream_repo,
        "upstream_tag": safe_tag,
        "upstream_commit": safe_commit,
        "build_version": safe_ver,
        "removed_paths": removed_paths,
        "submodules_count": len(submodules),
        "source_archive": source_archive_path,
        "source_archive_size": source_archive_size,
    }
    return summary


# ==================== Subcommand 2: audit ====================


def _is_license_doc_filename(name: str) -> bool:
    lower = name.lower()
    if lower in ("license", "copying", "notice", "vendor.txt", "shadnet-port.md"):
        return True
    return lower.startswith(("license", "copying", "notice"))


def audit_appimage(
    appimage_path: Path,
    extracted_dir: Path,
    *,
    min_bytes: int = MIN_APPIMAGE_BYTES,
    max_bytes: int = MAX_APPIMAGE_BYTES,
    require_fsr4_license: bool = True,
    out_licenses_summary: Path | None = None,
) -> dict:
    """Audit built AppImage and unpacked AppDir against strict No-DLSS / compliance rules."""
    appimage_size = validate_appimage_elf64_x86_64(
        appimage_path,
        min_bytes=min_bytes,
        max_bytes=max_bytes,
    )
    appimage_sha256, hashed_size = hash_file_sha256(appimage_path)
    if hashed_size != appimage_size:
        raise AuditFailureError(
            f"AppImage size changed during hashing: {appimage_size} != {hashed_size}"
        )

    if not extracted_dir.is_dir():
        raise AuditFailureError(f"Extracted AppDir does not exist: {extracted_dir}")

    forbidden_hits: list[dict[str, str]] = []
    license_files: list[dict[str, object]] = []
    scanned_entries = 0

    for dirpath, dirnames, filenames in os.walk(extracted_dir, followlinks=False):
        rel_dir = Path(dirpath).relative_to(extracted_dir)
        for dname in sorted(dirnames):
            scanned_entries += 1
            rel_posix = (rel_dir / dname).as_posix()
            full_d = Path(dirpath) / dname
            rule = _is_forbidden_relpath_or_name(rel_posix, dname)
            if rule is not None:
                forbidden_hits.append({"path": rel_posix, "rule": rule, "kind": "dir"})
            if full_d.is_symlink():
                try:
                    link_target = os.readlink(full_d)
                except OSError:
                    link_target = ""
                link_norm = link_target.replace("\\", "/")
                link_base = link_norm.rsplit("/", 1)[-1]
                link_rule = _is_forbidden_relpath_or_name(link_norm, link_base)
                if link_rule is not None:
                    forbidden_hits.append(
                        {
                            "path": f"{rel_posix} -> {link_target}",
                            "rule": link_rule,
                            "kind": "symlink",
                        }
                    )

        for fname in sorted(filenames):
            scanned_entries += 1
            rel_posix = (rel_dir / fname).as_posix()
            full_f = Path(dirpath) / fname
            rule = _is_forbidden_relpath_or_name(rel_posix, fname)
            if rule is not None:
                forbidden_hits.append(
                    {
                        "path": rel_posix,
                        "rule": rule,
                        "kind": "symlink" if full_f.is_symlink() else "file",
                    }
                )
            if full_f.is_symlink():
                try:
                    link_target = os.readlink(full_f)
                except OSError:
                    link_target = ""
                link_norm = link_target.replace("\\", "/")
                link_base = link_norm.rsplit("/", 1)[-1]
                link_rule = _is_forbidden_relpath_or_name(link_norm, link_base)
                if link_rule is not None:
                    forbidden_hits.append(
                        {
                            "path": f"{rel_posix} -> {link_target}",
                            "rule": link_rule,
                            "kind": "symlink_target",
                        }
                    )
            elif full_f.is_file() and _is_license_doc_filename(fname):
                license_files.append(
                    {
                        "path": rel_posix,
                        "size": full_f.stat().st_size,
                    }
                )

    # Required files and entrypoint checks
    required_checks: dict[str, dict[str, object]] = {}

    entrypoint = extracted_dir / "bin" / "bloodborne"
    recomp_ok = False
    recomp_reason = ""
    if not entrypoint.is_file():
        recomp_reason = "missing bin/bloodborne"
    else:
        ep_text = entrypoint.read_text(encoding="utf-8", errors="replace")
        if re.search(r"(?m)^\s*export\s+RECOMPLAUNCHER=1\b", ep_text):
            recomp_ok = True
            recomp_reason = "found active export RECOMPLAUNCHER=1"
        else:
            recomp_reason = "bin/bloodborne missing active 'export RECOMPLAUNCHER=1'"
    required_checks["bin/bloodborne:RECOMPLAUNCHER=1"] = {
        "ok": recomp_ok,
        "detail": recomp_reason,
    }

    req_files = [
        ("share/bbport/LICENSE", True),
        ("share/bbport/NOTICE", True),
        ("share/bbport/fsr4_shaders/LICENSE-FSR4-v07.txt", require_fsr4_license),
    ]
    for rel_req, enabled in req_files:
        if not enabled:
            continue
        p = extracted_dir / Path(rel_req)
        exists_nonempty = p.is_file() and p.stat().st_size > 0
        required_checks[rel_req] = {
            "ok": exists_nonempty,
            "detail": f"{p.stat().st_size} bytes" if exists_nonempty else f"missing or empty {rel_req}",
        }

    notice_path = extracted_dir / "share" / "bbport" / "NOTICE"
    notice_marker_ok = False
    if not notice_path.is_file():
        notice_marker_detail = "missing share/bbport/NOTICE"
    else:
        notice_text = notice_path.read_text(encoding="utf-8", errors="replace")
        if LINDECK_NOTICE_MARKER in notice_text:
            notice_marker_ok = True
            notice_marker_detail = "found LinDeck GPLv3 §5(a) modification notice"
        else:
            notice_marker_detail = (
                f"share/bbport/NOTICE missing required marker {LINDECK_NOTICE_MARKER!r}"
            )
    required_checks["share/bbport/NOTICE:LINDECK_NOTICE_MARKER"] = {
        "ok": notice_marker_ok,
        "detail": notice_marker_detail,
    }

    license_files.sort(key=lambda item: str(item["path"]))
    if out_licenses_summary is not None:
        if out_licenses_summary.suffix.lower() == ".json":
            write_text_lf_atomic(
                out_licenses_summary,
                json.dumps(license_files, ensure_ascii=False, indent=2) + "\n",
            )
        else:
            md_lines = [
                "# Bloodborne AppDir Third-Party License Inventory",
                "",
                f"- Scanned entries: `{scanned_entries}`",
                f"- License/Notice files found: `{len(license_files)}`",
                "",
            ]
            for item in license_files:
                md_lines.append(f"- `{item['path']}` ({item['size']} bytes)")
            md_lines.append("")
            write_text_lf_atomic(out_licenses_summary, "\n".join(md_lines))

    all_required_ok = all(bool(v["ok"]) for v in required_checks.values())
    passed = (len(forbidden_hits) == 0) and all_required_ok

    report = {
        "passed": passed,
        "appimage": appimage_path.name,
        "appimage_size": appimage_size,
        "appimage_sha256": appimage_sha256,
        "scanned_entries": scanned_entries,
        "required_checks": required_checks,
        "forbidden_hits": forbidden_hits,
        "license_files_count": len(license_files),
        "license_files": license_files,
    }
    return report


# ==================== Manifest Verification, Planning & Signing ====================


def _derive_sig_url(manifest_url: str) -> str:
    """Derive the sibling `.sig` URL for a manifest URL."""
    parsed = urllib.parse.urlsplit(manifest_url)
    if parsed.query or parsed.fragment:
        return urllib.parse.urlunsplit(
            (parsed.scheme, parsed.netloc, f"{parsed.path}.sig", parsed.query, parsed.fragment)
        )
    return f"{manifest_url}.sig"


def verify_manifest_bytes_and_sig(
    manifest_bytes: bytes,
    sig_bytes: bytes,
    *,
    expected_pubkey_hex: str = EMBEDDED_PUBLIC_KEY_HEX,
) -> dict:
    """Reject UTF-8 BOM, verify 64-byte Ed25519 signature over raw bytes, and validate core schema."""
    if manifest_bytes.startswith(b"\xef\xbb\xbf"):
        raise ValueError(f"{MANIFEST_FILENAME} must not contain a UTF-8 BOM")

    verify_ed25519_signature(manifest_bytes, sig_bytes, expected_pubkey_hex)

    try:
        manifest = json.loads(manifest_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ValueError(f"Invalid UTF-8 JSON in {MANIFEST_FILENAME}: {exc}") from exc

    if not isinstance(manifest, dict):
        raise ValueError("Manifest root must be a JSON object")
    if manifest.get("schema_version") != MANIFEST_SCHEMA_VERSION:
        raise ValueError(f"Unsupported schema_version: {manifest.get('schema_version')!r}")
    if manifest.get("runtime_id") != RUNTIME_ID:
        raise ValueError(f"Unexpected runtime_id: {manifest.get('runtime_id')!r}")
    if manifest.get("provider") != PROVIDER:
        raise ValueError(f"Unexpected provider: {manifest.get('provider')!r}")

    raw_build_ver = manifest.get("build_version")
    if not isinstance(raw_build_ver, str):
        raise ValueError(f"Invalid build_version: {raw_build_ver!r}")
    validate_safe_token(raw_build_ver, "build_version")

    seq = manifest.get("release_sequence")
    if not isinstance(seq, int) or isinstance(seq, bool) or seq < 1:
        raise ValueError(f"Invalid release_sequence: {seq!r}")

    raw_pub = manifest.get("published_at")
    raw_exp = manifest.get("expires_at")
    if not isinstance(raw_pub, str) or not isinstance(raw_exp, str):
        raise ValueError("Manifest published_at and expires_at must be RFC3339 UTC strings")
    pub_dt = parse_rfc3339_utc(raw_pub)
    exp_dt = parse_rfc3339_utc(raw_exp)
    if exp_dt <= pub_dt:
        raise ValueError("Manifest expires_at must be strictly after published_at")

    return manifest


def _validate_manifest_payload_structure(manifest: dict) -> tuple[int, str, list[dict]]:
    """Validate manifest asset/chunk metadata structure without touching disk files."""
    validate_safe_filename(str(manifest.get("asset_name") or ""), label="asset_name")
    expected_total_size = manifest.get("size")
    if not isinstance(expected_total_size, int) or isinstance(expected_total_size, bool) or expected_total_size <= 0:
        raise ValueError(f"Invalid manifest size: {expected_total_size!r}")
    expected_full_sha = validate_hex64(str(manifest.get("sha256") or ""), label="manifest sha256")

    chunks = manifest.get("chunks")
    if not isinstance(chunks, list) or not chunks:
        raise ValueError("Manifest must declare at least one chunk")

    declared_chunk_sum = 0
    for ch in chunks:
        if not isinstance(ch, dict):
            raise ValueError("Manifest chunk entry must be an object")
        cname = validate_safe_filename(str(ch.get("name") or ""), label="chunk name")
        csize = ch.get("size")
        if not isinstance(csize, int) or isinstance(csize, bool) or csize <= 0:
            raise ValueError(f"Invalid chunk {cname} size: {csize!r}")
        validate_hex64(str(ch.get("sha256") or ""), label=f"chunk {cname} sha256")
        declared_chunk_sum += csize

    if declared_chunk_sum != expected_total_size:
        raise ValueError(
            f"Manifest declared chunk size sum ({declared_chunk_sum}) != size ({expected_total_size})"
        )

    return expected_total_size, expected_full_sha, chunks


def fetch_previous_manifest(
    *,
    previous_manifest_urls: list[str] | None = None,
    previous_manifest_file: Path | None = None,
    previous_sig_file: Path | None = None,
    expected_pubkey_hex: str = EMBEDDED_PUBLIC_KEY_HEX,
    require_signature: bool = True,
) -> dict | None:
    """Fetch and Ed25519-verify existing live manifest (returns None cleanly on 404 / initial release)."""
    if previous_manifest_file is not None:
        if not previous_manifest_file.is_file():
            return None
        manifest_bytes = previous_manifest_file.read_bytes()
        if require_signature:
            sig_path = (
                previous_sig_file
                if previous_sig_file is not None
                else Path(f"{previous_manifest_file}.sig")
            )
            if not sig_path.is_file():
                raise FileNotFoundError(
                    f"Missing Ed25519 signature for previous manifest {previous_manifest_file}: {sig_path}"
                )
            sig_bytes = sig_path.read_bytes()
            return verify_manifest_bytes_and_sig(
                manifest_bytes,
                sig_bytes,
                expected_pubkey_hex=expected_pubkey_hex,
            )
        if manifest_bytes.startswith(b"\xef\xbb\xbf"):
            raise ValueError(f"{MANIFEST_FILENAME} must not contain a UTF-8 BOM")
        obj = json.loads(manifest_bytes.decode("utf-8"))
        if not isinstance(obj, dict):
            raise ValueError(f"Previous manifest file is not a JSON object: {previous_manifest_file}")
        return obj

    urls = [u.strip() for u in (previous_manifest_urls or []) if u and u.strip()]
    if not urls:
        return None

    non_404_errors: list[str] = []
    for url in urls:
        if not url.startswith("https://"):
            raise ValueError(f"Refusing non-HTTPS previous manifest URL: {url!r}")
        req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=25) as resp:
                manifest_bytes = resp.read()
        except urllib.error.HTTPError as exc:
            if exc.code == 404:
                continue
            non_404_errors.append(f"{url}: HTTP {exc.code}")
            continue
        except Exception as exc:
            non_404_errors.append(f"{url}: {exc}")
            continue

        if require_signature:
            sig_url = _derive_sig_url(url)
            sig_req = urllib.request.Request(
                sig_url,
                headers={"User-Agent": USER_AGENT, "Accept": "application/octet-stream"},
            )
            try:
                with urllib.request.urlopen(sig_req, timeout=25) as sig_resp:
                    sig_bytes = sig_resp.read()
            except urllib.error.HTTPError as sig_exc:
                if sig_exc.code == 404:
                    raise ValueError(
                        f"Missing Ed25519 signature at {sig_url} (HTTP 404) for live manifest {url}"
                    ) from sig_exc
                non_404_errors.append(f"{sig_url}: HTTP {sig_exc.code}")
                continue
            except Exception as sig_exc:
                non_404_errors.append(f"{sig_url}: {sig_exc}")
                continue

            return verify_manifest_bytes_and_sig(
                manifest_bytes,
                sig_bytes,
                expected_pubkey_hex=expected_pubkey_hex,
            )

        if manifest_bytes.startswith(b"\xef\xbb\xbf"):
            raise ValueError(f"Previous manifest at {url} must not contain a UTF-8 BOM")
        obj = json.loads(manifest_bytes.decode("utf-8"))
        if not isinstance(obj, dict):
            raise ValueError(f"Previous manifest at {url} is not a JSON object")
        return obj

    if non_404_errors:
        raise RuntimeError(
            "Failed to query previous manifest (fail closed to protect monotonic release_sequence): "
            + "; ".join(non_404_errors)
        )
    return None


def _write_github_outputs(path: Path, pairs: dict[str, str]) -> None:
    lines: list[str] = []
    for key, val in pairs.items():
        if "\n" in key or "\r" in key or "=" in key:
            raise ValueError(f"Unsafe GitHub output key: {key!r}")
        if "\n" in val or "\r" in val:
            raise ValueError(f"Unsafe multiline GitHub output value for {key!r}")
        lines.append(f"{key}={val}\n")
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8", newline="\n") as fh:
        fh.writelines(lines)


def compute_sync_plan(
    *,
    event_name: str,
    mode: str = "auto",
    target_build_version: str = "",
    live_manifest_urls: list[str] | None = None,
    live_manifest_file: Path | None = None,
    live_sig_file: Path | None = None,
    expected_pubkey_hex: str = EMBEDDED_PUBLIC_KEY_HEX,
    allow_downgrade: bool = False,
    renew_window_days: int = DEFAULT_RENEW_WINDOW_DAYS,
    now_utc: datetime | None = None,
) -> dict:
    """Decide build vs renew_manifest vs skip after Ed25519-verifying the live manifest."""
    if event_name not in ("schedule", "workflow_dispatch"):
        raise ValueError(f"Unsupported event_name: {event_name!r} (expected 'schedule' or 'workflow_dispatch')")
    if mode not in ("auto", "build", "renew_manifest"):
        raise ValueError(f"Unsupported mode: {mode!r} (expected 'auto', 'build', or 'renew_manifest')")
    if allow_downgrade and event_name != "workflow_dispatch":
        raise ValueError(
            "allow_downgrade is only permitted for manual workflow_dispatch runs, never on schedule"
        )
    if renew_window_days < 0:
        raise ValueError("renew_window_days must be >= 0")

    safe_target_ver = (
        validate_safe_token(target_build_version, "target_build_version")
        if target_build_version.strip() or mode != "renew_manifest"
        else ""
    )
    now = now_utc or datetime.now(timezone.utc)

    live_manifest = fetch_previous_manifest(
        previous_manifest_urls=live_manifest_urls,
        previous_manifest_file=live_manifest_file,
        previous_sig_file=live_sig_file,
        expected_pubkey_hex=expected_pubkey_hex,
        require_signature=True,
    )

    if mode == "renew_manifest":
        if live_manifest is None:
            raise ValueError(
                "Cannot execute mode='renew_manifest' because no live signed manifest exists (404)"
            )
        live_ver = str(live_manifest["build_version"]).strip()
        live_seq = int(live_manifest["release_sequence"])
        exp_dt = parse_rfc3339_utc(str(live_manifest["expires_at"]))
        remaining_days = (exp_dt - now).days
        return {
            "action": "renew",
            "built": False,
            "renew_only": True,
            "live_build_version": live_ver,
            "live_release_sequence": live_seq,
            "target_build_version": safe_target_ver,
            "remaining_days": remaining_days,
            "reason": f"Explicit renew_manifest requested for live verified build {live_ver}.",
        }

    if live_manifest is None:
        return {
            "action": "build",
            "built": True,
            "renew_only": False,
            "live_build_version": "",
            "live_release_sequence": 0,
            "target_build_version": safe_target_ver,
            "remaining_days": None,
            "reason": f"No live manifest exists (404); initial build of {safe_target_ver} required.",
        }

    live_ver = str(live_manifest["build_version"]).strip()
    live_seq = int(live_manifest["release_sequence"])
    exp_dt = parse_rfc3339_utc(str(live_manifest["expires_at"]))
    remaining_days = (exp_dt - now).days
    cmp = compare_build_versions(safe_target_ver, live_ver)

    if event_name == "schedule":
        if cmp < 0:
            if remaining_days > renew_window_days:
                return {
                    "action": "skip_live_newer",
                    "built": False,
                    "renew_only": False,
                    "live_build_version": live_ver,
                    "live_release_sequence": live_seq,
                    "target_build_version": safe_target_ver,
                    "remaining_days": remaining_days,
                    "reason": (
                        f"Live verified build {live_ver} is newer than pinned {safe_target_ver} "
                        f"with {remaining_days} days left; skipping scheduled run without downgrade."
                    ),
                }
            return {
                "action": "renew",
                "built": False,
                "renew_only": True,
                "live_build_version": live_ver,
                "live_release_sequence": live_seq,
                "target_build_version": safe_target_ver,
                "remaining_days": remaining_days,
                "reason": (
                    f"Live verified build {live_ver} is newer than pinned {safe_target_ver} and "
                    f"expires in {remaining_days} days (<= {renew_window_days}); renewing live "
                    "manifest signature only without downgrading binary."
                ),
            }

        if cmp == 0:
            if remaining_days > renew_window_days:
                return {
                    "action": "skip_fresh",
                    "built": False,
                    "renew_only": False,
                    "live_build_version": live_ver,
                    "live_release_sequence": live_seq,
                    "target_build_version": safe_target_ver,
                    "remaining_days": remaining_days,
                    "reason": (
                        f"Pinned build {safe_target_ver} already live with {remaining_days} days left; "
                        "skipping scheduled run."
                    ),
                }
            return {
                "action": "renew",
                "built": False,
                "renew_only": True,
                "live_build_version": live_ver,
                "live_release_sequence": live_seq,
                "target_build_version": safe_target_ver,
                "remaining_days": remaining_days,
                "reason": (
                    f"Pinned build {safe_target_ver} matches live and expires in {remaining_days} days "
                    f"(<= {renew_window_days}); renewing manifest signature only."
                ),
            }

        return {
            "action": "build",
            "built": True,
            "renew_only": False,
            "live_build_version": live_ver,
            "live_release_sequence": live_seq,
            "target_build_version": safe_target_ver,
            "remaining_days": remaining_days,
            "reason": (
                f"Pinned target {safe_target_ver} is newer than live verified build {live_ver}; "
                "building upgrade."
            ),
        }

    # Manual workflow_dispatch (mode in ('auto', 'build'))
    if cmp < 0 and not allow_downgrade:
        raise ValueError(
            f"Refusing workflow_dispatch downgrade from live verified build_version '{live_ver}' "
            f"to older target '{safe_target_ver}'. Explicitly enable allow_downgrade=true for a "
            "controlled manual downgrade, bump the target version inputs, or select "
            "mode=renew_manifest to renew the live signature only."
        )

    action = "build_downgrade" if cmp < 0 else "build"
    reason = (
        f"Controlled manual downgrade from live {live_ver} to {safe_target_ver} approved via allow_downgrade=true."
        if cmp < 0
        else f"Manual workflow_dispatch build of {safe_target_ver} (live={live_ver})."
    )
    return {
        "action": action,
        "built": True,
        "renew_only": False,
        "live_build_version": live_ver,
        "live_release_sequence": live_seq,
        "target_build_version": safe_target_ver,
        "remaining_days": remaining_days,
        "reason": reason,
    }


def _build_notes_zh(upstream_repo: str, upstream_tag: str) -> str:
    return (
        f"基于 {upstream_repo} {upstream_tag} 纯开源自构建：支持 AMD FSR 3.1 / FSR 4、"
        "16:10 自适应、中文菜单与 Steam Deck 优化；已精简 NVIDIA DLSS 闭源组件与非商用手柄素材，"
        "内置 RECOMPLAUNCHER=1 由 LinDeck 托管更新与离线回滚。"
    )


def sign_release(
    *,
    appimage_path: Path,
    meta_dir: Path,
    output_dir: Path,
    upstream_repo: str = DEFAULT_UPSTREAM_REPO,
    upstream_tag: str = DEFAULT_PINNED_TAG,
    upstream_commit: str = DEFAULT_PINNED_COMMIT,
    build_version: str = "",
    key_id: str = DEFAULT_KEY_ID,
    release_sequence: int = 0,
    expiry_days: int = DEFAULT_EXPIRY_DAYS,
    chunk_bytes: int = DEFAULT_CHUNK_BYTES,
    min_bytes: int = MIN_APPIMAGE_BYTES,
    max_bytes: int = MAX_APPIMAGE_BYTES,
    previous_manifest_urls: list[str] | None = None,
    previous_manifest_file: Path | None = None,
    previous_sig_file: Path | None = None,
    expected_pubkey_hex: str = "",
    allow_downgrade: bool = False,
    now_utc: datetime | None = None,
) -> dict:
    """Chunk verified AppImage, emit deterministic manifest, and sign with Ed25519."""
    if expiry_days < 1:
        raise ValueError("expiry_days must be >= 1")
    if release_sequence < 0:
        raise ValueError("release_sequence must be >= 0 (0 = auto)")

    # 1. Load signing key FIRST (strict no unsigned downgrade!)
    raw_priv = os.environ.get("LINDECK_RUNTIME_SIGNING_KEY", "")
    private_key = load_ed25519_private_key(raw_priv)
    derived_pub_hex = public_key_hex_from_private(private_key)
    if expected_pubkey_hex.strip():
        expected_norm = validate_hex64(expected_pubkey_hex, label="expected_pubkey_hex")
        if not hmac.compare_digest(derived_pub_hex, expected_norm):
            raise SigningKeyError(
                f"Signing key public key mismatch: derived {derived_pub_hex}, expected {expected_norm}"
            )

    safe_tag = validate_safe_token(upstream_tag, "upstream_tag")
    safe_commit = validate_commit_sha(upstream_commit)
    safe_ver = validate_safe_token(
        build_version.strip() or f"{safe_tag}-{DEFAULT_BUILD_SUFFIX}",
        "build_version",
    )
    safe_key_id = validate_safe_token(key_id, "key_id")

    # 2. Independently verify AppImage ELF64 x86_64 header + size + SHA-256
    validated_size = validate_appimage_elf64_x86_64(
        appimage_path,
        min_bytes=min_bytes,
        max_bytes=max_bytes,
    )
    full_sha256, hashed_size = hash_file_sha256(appimage_path)
    if hashed_size != validated_size:
        raise RuntimeError(
            f"AppImage size changed during hashing: {validated_size} != {hashed_size}"
        )

    # 3. Validate required GPLv3 docs in meta_dir
    if not meta_dir.is_dir():
        raise FileNotFoundError(f"Metadata directory does not exist: {meta_dir}")
    missing_docs = [doc for doc in REQUIRED_META_DOCS if not (meta_dir / doc).is_file()]
    if missing_docs:
        raise FileNotFoundError(
            f"Metadata directory {meta_dir} missing required GPLv3 files: {missing_docs}"
        )

    # 4. Ed25519-verify previous manifest, enforce anti-downgrade gate & monotonic release_sequence
    prev_manifest = fetch_previous_manifest(
        previous_manifest_urls=previous_manifest_urls,
        previous_manifest_file=previous_manifest_file,
        previous_sig_file=previous_sig_file,
        expected_pubkey_hex=derived_pub_hex,
        require_signature=True,
    )
    prev_seq = 0
    retained_prev_versions: list[str] = []
    retained_prev_assets: list[str] = []
    if prev_manifest is not None:
        raw_prev_seq = prev_manifest.get("release_sequence")
        if isinstance(raw_prev_seq, int) and not isinstance(raw_prev_seq, bool) and raw_prev_seq >= 0:
            prev_seq = raw_prev_seq
        prev_ver = str(prev_manifest.get("build_version") or "").strip()
        if prev_ver and compare_build_versions(safe_ver, prev_ver) < 0 and not allow_downgrade:
            raise ValueError(
                f"Refusing to sign downgrade from verified live build_version '{prev_ver}' "
                f"to older '{safe_ver}' unless explicit controlled manual allow_downgrade=True is set"
            )
        if prev_ver and prev_ver != safe_ver:
            retained_prev_versions.append(prev_ver)
            prev_chunks = prev_manifest.get("chunks")
            if isinstance(prev_chunks, list):
                for ch in prev_chunks:
                    if isinstance(ch, dict) and ch.get("name"):
                        retained_prev_assets.append(str(ch["name"]).strip())

    if release_sequence == 0:
        final_seq = max(1, prev_seq + 1)
    else:
        if prev_seq > 0 and release_sequence <= prev_seq:
            raise ValueError(
                f"Non-monotonic release_sequence={release_sequence} <= live previous sequence {prev_seq}"
            )
        final_seq = release_sequence

    # 5. Stage chunks & docs into output_dir (cleaning stale managed binaries & renew marker first)
    output_dir.mkdir(parents=True, exist_ok=True)
    (output_dir / RENEW_ONLY_MARKER_FILENAME).unlink(missing_ok=True)
    resolved_appimage = appimage_path.resolve()
    for existing in output_dir.iterdir():
        if not existing.is_file():
            continue
        if existing.resolve() == resolved_appimage:
            continue
        if parse_managed_build_version(existing.name) is not None:
            existing.unlink(missing_ok=True)

    asset_name = make_appimage_asset_name(safe_ver)
    chunks_meta = split_file_into_chunks(
        appimage_path,
        asset_name,
        output_dir,
        chunk_bytes=chunk_bytes,
    )

    # Copy required GPLv3 docs
    staged_aux_names: list[str] = []
    for doc_name in REQUIRED_META_DOCS:
        copy_file_atomic(meta_dir / doc_name, output_dir / doc_name)
        staged_aux_names.append(doc_name)

    # Stage optional corresponding source archive (chunked if > chunk_bytes)
    expected_src_name = make_source_archive_name(safe_ver)
    src_archive_meta_path = meta_dir / expected_src_name
    manifest_source_archive = ""
    staged_source_files: list[str] = []
    if src_archive_meta_path.is_file():
        manifest_source_archive = expected_src_name
        if src_archive_meta_path.stat().st_size <= chunk_bytes:
            copy_file_atomic(src_archive_meta_path, output_dir / expected_src_name)
            staged_source_files.append(expected_src_name)
        else:
            src_chunks = split_file_into_chunks(
                src_archive_meta_path,
                expected_src_name,
                output_dir,
                chunk_bytes=chunk_bytes,
            )
            staged_source_files.extend(c["name"] for c in src_chunks)

    # 6. Build deterministic UTF-8 (no BOM) manifest JSON
    now = now_utc or datetime.now(timezone.utc)
    published_at = format_rfc3339_utc(now)
    expires_at = format_rfc3339_utc(now + timedelta(days=expiry_days))

    manifest = {
        "schema_version": MANIFEST_SCHEMA_VERSION,
        "runtime_id": RUNTIME_ID,
        "provider": PROVIDER,
        "display_name": DISPLAY_NAME_ZH,
        "platform": "linux",
        "arch": "x86_64",
        "license": LICENSE_ID,
        "key_id": safe_key_id,
        "release_sequence": final_seq,
        "published_at": published_at,
        "expires_at": expires_at,
        "upstream": {
            "repo": upstream_repo,
            "tag": safe_tag,
            "commit": safe_commit,
        },
        "build_version": safe_ver,
        "asset_name": asset_name,
        "size": hashed_size,
        "sha256": full_sha256,
        "chunks": chunks_meta,
        "source_archive": manifest_source_archive,
        "notes_zh": _build_notes_zh(upstream_repo, safe_tag),
    }

    manifest_text = json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"
    manifest_bytes = manifest_text.encode("utf-8")
    assert not manifest_bytes.startswith(b"\xef\xbb\xbf")

    # 7. Sign exact raw bytes of bloodborne-runtime.json -> 64-byte raw binary .sig
    sig_bytes = private_key.sign(manifest_bytes)
    if len(sig_bytes) != 64:
        raise RuntimeError(f"Unexpected Ed25519 signature length: {len(sig_bytes)}")

    # Immediate self-verification
    verify_ed25519_signature(manifest_bytes, sig_bytes, derived_pub_hex)

    manifest_path = output_dir / MANIFEST_FILENAME
    sig_path = output_dir / MANIFEST_SIG_FILENAME
    write_file_atomic(manifest_path, manifest_bytes)
    write_file_atomic(sig_path, sig_bytes)

    # Write local-only retention hint for publish job (NEVER uploaded to releases)
    retained_meta = {
        "retained_previous_versions": retained_prev_versions[: max(0, RETAIN_HISTORICAL_BUILDS - 1)],
        "retained_previous_assets": retained_prev_assets,
    }
    write_text_lf_atomic(
        output_dir / RETAINED_ASSETS_META_FILENAME,
        json.dumps(retained_meta, ensure_ascii=False, indent=2) + "\n",
    )

    # 8. Generate BLOODBORNE_SHA256SUMS.txt (sha256sum -c compatible on uploaded assets)
    sum_lines: list[str] = [
        f"# full-appimage: {full_sha256}  {asset_name}",
    ]
    seen_names: set[str] = set()

    def _add_sum_file(fname: str) -> None:
        if fname in seen_names:
            return
        seen_names.add(fname)
        digest, _sz = hash_file_sha256(output_dir / fname)
        sum_lines.append(f"{digest}  {fname}")

    for ch in chunks_meta:
        _add_sum_file(ch["name"])
    _add_sum_file(MANIFEST_FILENAME)
    _add_sum_file(MANIFEST_SIG_FILENAME)
    for fname in staged_aux_names:
        _add_sum_file(fname)
    for fname in staged_source_files:
        _add_sum_file(fname)

    write_text_lf_atomic(output_dir / SUMS_FILENAME, "\n".join(sum_lines) + "\n")
    return manifest


def renew_manifest(
    *,
    output_dir: Path,
    live_manifest_urls: list[str] | None = None,
    live_manifest_file: Path | None = None,
    live_sig_file: Path | None = None,
    key_id: str = DEFAULT_KEY_ID,
    release_sequence: int = 0,
    expiry_days: int = DEFAULT_EXPIRY_DAYS,
    expected_pubkey_hex: str = "",
    now_utc: datetime | None = None,
) -> dict:
    """Re-sign the verified live manifest with refreshed expiry & monotonic release_sequence."""
    if expiry_days < 1:
        raise ValueError("expiry_days must be >= 1")
    if release_sequence < 0:
        raise ValueError("release_sequence must be >= 0 (0 = auto)")

    raw_priv = os.environ.get("LINDECK_RUNTIME_SIGNING_KEY", "")
    private_key = load_ed25519_private_key(raw_priv)
    derived_pub_hex = public_key_hex_from_private(private_key)
    if expected_pubkey_hex.strip():
        expected_norm = validate_hex64(expected_pubkey_hex, label="expected_pubkey_hex")
        if not hmac.compare_digest(derived_pub_hex, expected_norm):
            raise SigningKeyError(
                f"Signing key public key mismatch: derived {derived_pub_hex}, expected {expected_norm}"
            )

    live_manifest = fetch_previous_manifest(
        previous_manifest_urls=live_manifest_urls,
        previous_manifest_file=live_manifest_file,
        previous_sig_file=live_sig_file,
        expected_pubkey_hex=derived_pub_hex,
        require_signature=True,
    )
    if live_manifest is None:
        raise FileNotFoundError(
            "No live signed manifest found (404); cannot run renew-manifest"
        )

    _validate_manifest_payload_structure(live_manifest)

    prev_seq = int(live_manifest["release_sequence"])
    if release_sequence == 0:
        final_seq = prev_seq + 1
    else:
        if release_sequence <= prev_seq:
            raise ValueError(
                f"Non-monotonic release_sequence={release_sequence} <= live previous sequence {prev_seq}"
            )
        final_seq = release_sequence

    effective_key_id = validate_safe_token(
        key_id.strip() or str(live_manifest.get("key_id") or DEFAULT_KEY_ID),
        "key_id",
    )
    now = now_utc or datetime.now(timezone.utc)
    published_at = format_rfc3339_utc(now)
    expires_at = format_rfc3339_utc(now + timedelta(days=expiry_days))

    # Deep-copy verified live manifest so build_version, upstream, asset_name, size,
    # sha256, chunks, source_archive, notes_zh stay bit-for-bit untouched.
    renewed = json.loads(json.dumps(live_manifest))
    renewed["key_id"] = effective_key_id
    renewed["release_sequence"] = final_seq
    renewed["published_at"] = published_at
    renewed["expires_at"] = expires_at

    manifest_text = json.dumps(renewed, ensure_ascii=False, indent=2) + "\n"
    manifest_bytes = manifest_text.encode("utf-8")
    assert not manifest_bytes.startswith(b"\xef\xbb\xbf")

    sig_bytes = private_key.sign(manifest_bytes)
    if len(sig_bytes) != 64:
        raise RuntimeError(f"Unexpected Ed25519 signature length: {len(sig_bytes)}")

    verify_manifest_bytes_and_sig(
        manifest_bytes,
        sig_bytes,
        expected_pubkey_hex=derived_pub_hex,
    )

    output_dir.mkdir(parents=True, exist_ok=True)
    (output_dir / RETAINED_ASSETS_META_FILENAME).unlink(missing_ok=True)
    write_file_atomic(output_dir / MANIFEST_FILENAME, manifest_bytes)
    write_file_atomic(output_dir / MANIFEST_SIG_FILENAME, sig_bytes)
    marker = {
        "renew_only": True,
        "build_version": str(renewed["build_version"]),
        "previous_release_sequence": prev_seq,
        "release_sequence": final_seq,
        "published_at": published_at,
        "expires_at": expires_at,
    }
    write_text_lf_atomic(
        output_dir / RENEW_ONLY_MARKER_FILENAME,
        json.dumps(marker, ensure_ascii=False, indent=2) + "\n",
    )

    verify_signed_bundle(
        output_dir,
        expected_pubkey_hex=derived_pub_hex,
        manifest_only=True,
    )
    return renewed


# ==================== Pre-Publish Verification & Retention Logic ====================


def is_renew_only_bundle(output_dir: Path) -> bool:
    """Return True if `output_dir` carries a valid `.renew-only.json` marker."""
    marker_path = output_dir / RENEW_ONLY_MARKER_FILENAME
    if not marker_path.is_file():
        return False
    try:
        obj = json.loads(marker_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ValueError(f"Invalid {RENEW_ONLY_MARKER_FILENAME} marker: {exc}") from exc
    if not isinstance(obj, dict) or obj.get("renew_only") is not True:
        raise ValueError(f"Invalid {RENEW_ONLY_MARKER_FILENAME} marker: expected renew_only=true")
    return True


def verify_signed_bundle(
    output_dir: Path,
    *,
    expected_pubkey_hex: str = EMBEDDED_PUBLIC_KEY_HEX,
    manifest_only: bool = False,
) -> dict:
    """Re-verify Ed25519 signature, manifest schema, and (unless manifest_only) chunks & GPLv3 docs."""
    manifest_path = output_dir / MANIFEST_FILENAME
    sig_path = output_dir / MANIFEST_SIG_FILENAME
    if not manifest_path.is_file():
        raise FileNotFoundError(f"Missing signed manifest: {manifest_path}")
    if not sig_path.is_file():
        raise FileNotFoundError(f"Missing Ed25519 signature: {sig_path}")

    manifest_bytes = manifest_path.read_bytes()
    sig_bytes = sig_path.read_bytes()

    manifest = verify_manifest_bytes_and_sig(
        manifest_bytes,
        sig_bytes,
        expected_pubkey_hex=expected_pubkey_hex,
    )
    expected_total_size, expected_full_sha, chunks = _validate_manifest_payload_structure(manifest)

    if manifest_only:
        return manifest

    reconstructed_h256 = hashlib.sha256()
    reconstructed_size = 0
    for ch in chunks:
        cname = validate_safe_filename(str(ch.get("name") or ""), label="chunk name")
        cpath = output_dir / cname
        if not cpath.is_file():
            raise FileNotFoundError(f"Manifest references missing chunk file: {cpath}")
        expected_csize = ch.get("size")
        expected_csha = validate_hex64(str(ch.get("sha256") or ""), label=f"chunk {cname} sha256")
        h_chunk = hashlib.sha256()
        actual_csize = 0
        with cpath.open("rb") as fh:
            while True:
                buf = fh.read(1024 * 1024)
                if not buf:
                    break
                actual_csize += len(buf)
                h_chunk.update(buf)
                reconstructed_h256.update(buf)
        if actual_csize != expected_csize:
            raise ValueError(
                f"Chunk {cname} size mismatch: disk={actual_csize}, manifest={expected_csize}"
            )
        if not hmac.compare_digest(h_chunk.hexdigest(), expected_csha):
            raise ValueError(f"Chunk {cname} SHA-256 mismatch")
        reconstructed_size += actual_csize

    if reconstructed_size != expected_total_size:
        raise ValueError(
            f"Reconstructed AppImage size mismatch: chunks_sum={reconstructed_size}, manifest={expected_total_size}"
        )
    if not hmac.compare_digest(reconstructed_h256.hexdigest(), expected_full_sha):
        raise ValueError("Reconstructed AppImage SHA-256 mismatch across chunks")

    for req_file in (*REQUIRED_META_DOCS, SUMS_FILENAME):
        if not (output_dir / req_file).is_file():
            raise FileNotFoundError(f"Release staging dir missing required file: {req_file}")

    return manifest


def collect_publish_files(
    output_dir: Path,
    manifest: dict,
    *,
    manifest_only: bool = False,
) -> tuple[list[Path], list[Path]]:
    """Return `(primary_assets, [sig_path, manifest_path])` ensuring sig+manifest upload LAST.

    Strictly excludes hidden dotfiles such as `.retained-assets.json` and `.renew-only.json`.
    When `manifest_only=True`, returns ONLY `([], [sig_path, manifest_path])`.
    """
    final_manifest_pair = [output_dir / MANIFEST_SIG_FILENAME, output_dir / MANIFEST_FILENAME]
    if manifest_only:
        return [], final_manifest_pair

    build_version = validate_safe_token(str(manifest.get("build_version") or ""), "build_version")
    chunk_names = [
        validate_safe_filename(str(ch["name"]), label="chunk name")
        for ch in manifest["chunks"]
    ]

    chunk_files = [output_dir / name for name in chunk_names]
    source_files: list[Path] = []
    aux_files: list[Path] = []

    allowed_aux = set(REQUIRED_META_DOCS) | {SUMS_FILENAME}
    for p in sorted(output_dir.iterdir(), key=lambda x: x.name):
        if not p.is_file() or p.name.startswith("."):
            continue
        if p.name in (MANIFEST_FILENAME, MANIFEST_SIG_FILENAME):
            continue
        if p.name in chunk_names:
            continue
        if p.name in allowed_aux:
            aux_files.append(p)
            continue
        m_src = SOURCE_ARCHIVE_RE.fullmatch(p.name)
        if m_src and m_src.group("ver") == build_version:
            source_files.append(p)

    primary_assets = [*chunk_files, *source_files, *aux_files]
    return primary_assets, final_manifest_pair


def load_retained_assets_hint(output_dir: Path) -> tuple[list[str], set[str]]:
    meta_path = output_dir / RETAINED_ASSETS_META_FILENAME
    if not meta_path.is_file():
        return [], set()
    try:
        obj = json.loads(meta_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return [], set()
    if not isinstance(obj, dict):
        return [], set()
    versions = [
        str(v).strip()
        for v in (obj.get("retained_previous_versions") or [])
        if isinstance(v, str) and v.strip()
    ]
    assets = {
        str(a).strip()
        for a in (obj.get("retained_previous_assets") or [])
        if isinstance(a, str) and a.strip()
    }
    return versions, assets


def select_stale_assets_to_prune(
    existing_names: list[str],
    *,
    current_build_version: str,
    target_names: set[str],
    retained_previous_versions: list[str] | None = None,
    retained_previous_assets: set[str] | None = None,
    retain_builds: int = RETAIN_HISTORICAL_BUILDS,
) -> list[str]:
    """Choose stale versioned chunks/sources to delete while retaining >= `retain_builds` versions.

    - Always keeps current build's `target_names`.
    - Keeps at least `retain_builds - 1` most recent previous build versions (combining explicit
      `retained_previous_versions` hint + descending natural version ordering) so in-flight
      resumes never 404.
    - Prunes orphan parts of `current_build_version` not in `target_names` and all assets from
      older (`>= retain_builds + 1`) builds.
    - Never touches non-managed attachments.
    """
    effective_retain = max(1, retain_builds)
    managed_by_version: dict[str, list[str]] = {}
    for name in existing_names:
        ver = parse_managed_build_version(name)
        if ver is not None:
            managed_by_version.setdefault(ver, []).append(name)

    keep_versions: set[str] = {current_build_version}

    hint_versions: list[str] = list(retained_previous_versions or [])
    for hint_asset in sorted(retained_previous_assets or set()):
        parsed = parse_managed_build_version(hint_asset)
        if parsed and parsed not in hint_versions:
            hint_versions.append(parsed)

    for hint_ver in hint_versions:
        if len(keep_versions) >= effective_retain:
            break
        if hint_ver and hint_ver != current_build_version and hint_ver in managed_by_version:
            keep_versions.add(hint_ver)

    if len(keep_versions) < effective_retain:
        remaining_versions = [v for v in managed_by_version if v not in keep_versions]
        remaining_versions.sort(key=_natural_version_sort_key, reverse=True)
        for ver in remaining_versions:
            if len(keep_versions) >= effective_retain:
                break
            keep_versions.add(ver)

    to_prune: list[str] = []
    for name in existing_names:
        if name in target_names:
            continue
        ver = parse_managed_build_version(name)
        if ver is None:
            continue
        if ver == current_build_version:
            # Stale leftover chunk/source from an earlier attempt of the same build version
            to_prune.append(name)
        elif ver in keep_versions:
            continue
        else:
            to_prune.append(name)

    return to_prune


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


def ensure_gitcode_prerelease(
    owner_repo: str,
    tag: str,
    token: str,
    body_md: str | None = None,
) -> dict:
    encoded_tag = urllib.parse.quote(tag, safe="")
    check_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, body = gitcode_api_request("GET", check_url, token)

    if status == 200:
        try:
            existing = json.loads(body)
        except json.JSONDecodeError:
            existing = {}
        if body_md is not None:
            safe_body = truncate_utf8_bytes(body_md, MAX_RELEASE_BODY_BYTES)
            patch_payload = {
                "tag_name": tag,
                "name": RELEASE_TITLE,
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

    if body_md is None:
        raise RuntimeError(
            f"Cannot publish manifest-only renewal: GitCode prerelease '{tag}' does not exist (HTTP {status})"
        )

    safe_body = truncate_utf8_bytes(body_md, MAX_RELEASE_BODY_BYTES)
    create_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases"
    payload = {
        "tag_name": tag,
        "target_commitish": "main",
        "name": RELEASE_TITLE,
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
        raise RuntimeError(
            f"Could not obtain HTTPS GitCode upload_url for {file_path.name}: {last_err}"
        )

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
        "PATCH",
        f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_best}",
        token,
        patch_payload,
    )
    if p_st in (200, 201):
        print(f"Restored GitCode /releases/latest to '{best_tag}' (was '{current_latest}').")


def sync_to_gitcode(
    output_dir: Path,
    owner_repo: str,
    tag: str,
    *,
    manifest: dict,
    retain_builds: int = RETAIN_HISTORICAL_BUILDS,
    manifest_only: bool = False,
) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        print("GITCODE_TOKEN not set; skipping GitCode bloodborne runtime sync.")
        return

    primary_assets, final_manifest_pair = collect_publish_files(
        output_dir,
        manifest,
        manifest_only=manifest_only,
    )
    upload_files = [*primary_assets, *final_manifest_pair]
    target_names = {p.name for p in upload_files}
    retained_prev_versions, retained_prev_assets = (
        ([], set()) if manifest_only else load_retained_assets_hint(output_dir)
    )

    sync_failed = False
    try:
        if manifest_only:
            rel_obj = ensure_gitcode_prerelease(owner_repo, tag, token, None)
        else:
            attr_path = output_dir / ATTRIBUTION_FILENAME
            body_md = (
                attr_path.read_text(encoding="utf-8") if attr_path.is_file() else f"LinDeck {tag}"
            )
            rel_obj = ensure_gitcode_prerelease(owner_repo, tag, token, body_md)

        existing_atts = list_gitcode_attachments(owner_repo, tag, rel_obj, token)
        existing_by_name: dict[str, list[tuple[str, str]]] = {}
        for att in existing_atts:
            att_id = att.get("id") or att.get("attach_file_id")
            att_name = str(att.get("file_name") or att.get("name") or "").strip()
            if att_id is None or not att_name:
                continue
            existing_by_name.setdefault(att_name, []).append((str(att_id), att_name))

        # Upload chunks + docs FIRST (empty when manifest_only), then .sig & .json LAST
        for f in upload_files:
            for att_id, att_name in existing_by_name.get(f.name, []):
                delete_gitcode_attachment(owner_repo, tag, att_id, att_name, token)
                time.sleep(0.25)
            upload_gitcode_asset(owner_repo, tag, f, token)
            time.sleep(GITCODE_UPLOAD_PACING_SECS)

        # Prune stale (>= 3rd oldest) builds ONLY on full publishes AFTER manifest + .sig are live
        if not manifest_only:
            stale_names = select_stale_assets_to_prune(
                list(existing_by_name.keys()),
                current_build_version=str(manifest["build_version"]),
                target_names=target_names,
                retained_previous_versions=retained_prev_versions,
                retained_previous_assets=retained_prev_assets,
                retain_builds=retain_builds,
            )
            for att_name in stale_names:
                for att_id, name in existing_by_name.get(att_name, []):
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


def sync_to_github(
    output_dir: Path,
    owner_repo: str,
    tag: str,
    target_sha: str,
    *,
    manifest: dict,
    retain_builds: int = RETAIN_HISTORICAL_BUILDS,
    manifest_only: bool = False,
) -> None:
    primary_assets, final_manifest_pair = collect_publish_files(
        output_dir,
        manifest,
        manifest_only=manifest_only,
    )
    target_names = {p.name for p in [*primary_assets, *final_manifest_pair]}
    retained_prev_versions, retained_prev_assets = (
        ([], set()) if manifest_only else load_retained_assets_hint(output_dir)
    )
    attr_path = output_dir / ATTRIBUTION_FILENAME

    view_proc = subprocess.run(
        ["gh", "release", "view", tag, "--repo", owner_repo, "--json", "assets"],
        capture_output=True,
        text=True,
        check=False,
    )

    existing_assets: list[dict] = []
    if view_proc.returncode != 0:
        if manifest_only:
            raise RuntimeError(
                f"Cannot publish manifest-only renewal: GitHub release '{tag}' does not exist in {owner_repo}"
            )
        cmd = [
            "gh",
            "release",
            "create",
            tag,
            "--repo",
            owner_repo,
            "--title",
            RELEASE_TITLE,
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
        if not manifest_only:
            edit_cmd = [
                "gh",
                "release",
                "edit",
                tag,
                "--repo",
                owner_repo,
                "--title",
                RELEASE_TITLE,
                "--prerelease",
            ]
            if attr_path.is_file():
                edit_cmd.extend(["--notes-file", str(attr_path)])
            subprocess.run(edit_cmd, check=True)

    # Upload chunks + docs FIRST (skipped when manifest_only), then .sig & .json STRICTLY LAST
    if primary_assets:
        subprocess.run(
            [
                "gh",
                "release",
                "upload",
                tag,
                *(str(f) for f in primary_assets),
                "--repo",
                owner_repo,
                "--clobber",
            ],
            check=True,
        )
    if final_manifest_pair:
        subprocess.run(
            [
                "gh",
                "release",
                "upload",
                tag,
                *(str(f) for f in final_manifest_pair),
                "--repo",
                owner_repo,
                "--clobber",
            ],
            check=True,
        )

    # Prune stale (>= 3rd oldest) builds ONLY on full publishes AFTER manifest + .sig are live
    if not manifest_only:
        existing_names = [str(a.get("name") or "").strip() for a in existing_assets if a.get("name")]
        stale_names = select_stale_assets_to_prune(
            existing_names,
            current_build_version=str(manifest["build_version"]),
            target_names=target_names,
            retained_previous_versions=retained_prev_versions,
            retained_previous_assets=retained_prev_assets,
            retain_builds=retain_builds,
        )
        for aname in stale_names:
            subprocess.run(
                ["gh", "release", "delete-asset", tag, aname, "--repo", owner_repo, "--yes"],
                check=False,
            )


def publish_release(
    *,
    output_dir: Path,
    tag: str = DEFAULT_TAG,
    github_repo: str = DEFAULT_GITHUB_REPO,
    gitcode_repo: str = DEFAULT_GITCODE_REPO,
    publish_github: bool = False,
    publish_gitcode: bool = False,
    target_sha: str = "",
    expected_pubkey_hex: str = EMBEDDED_PUBLIC_KEY_HEX,
    retain_builds: int = RETAIN_HISTORICAL_BUILDS,
    manifest_only: bool = False,
) -> dict:
    """Verify signed release bundle and publish to selected release hosts."""
    safe_tag = validate_safe_token(tag, "tag")
    effective_manifest_only = manifest_only or is_renew_only_bundle(output_dir)
    manifest = verify_signed_bundle(
        output_dir,
        expected_pubkey_hex=expected_pubkey_hex,
        manifest_only=effective_manifest_only,
    )

    if publish_gitcode:
        sync_to_gitcode(
            output_dir,
            gitcode_repo,
            safe_tag,
            manifest=manifest,
            retain_builds=retain_builds,
            manifest_only=effective_manifest_only,
        )
    if publish_github:
        sync_to_github(
            output_dir,
            github_repo,
            safe_tag,
            target_sha,
            manifest=manifest,
            retain_builds=retain_builds,
            manifest_only=effective_manifest_only,
        )
    return manifest


# ==================== CLI Entry Point ====================


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Bloodborne LinDeck Handheld No-DLSS self-build prep, audit, Ed25519 sign, "
            "manifest renewal, and dual-host publish pipeline."
        )
    )
    sub = parser.add_subparsers(dest="command", required=True)

    # 1. check-plan
    p_plan = sub.add_parser(
        "check-plan",
        help="Verify live signed manifest and decide build vs renew vs skip without downgrade.",
    )
    p_plan.add_argument(
        "--event-name",
        choices=("schedule", "workflow_dispatch"),
        required=True,
    )
    p_plan.add_argument(
        "--mode",
        choices=("auto", "build", "renew_manifest"),
        default="auto",
    )
    p_plan.add_argument("--target-build-version", default="")
    p_plan.add_argument(
        "--live-manifest-url",
        action="append",
        default=[],
        help="Live bloodborne-runtime.json HTTPS URL (may be specified multiple times).",
    )
    p_plan.add_argument("--live-manifest-file", type=Path, default=None)
    p_plan.add_argument("--live-sig-file", type=Path, default=None)
    p_plan.add_argument("--expected-pubkey-hex", default=EMBEDDED_PUBLIC_KEY_HEX)
    p_plan.add_argument(
        "--allow-downgrade",
        action="store_true",
        help="Allow controlled manual downgrade on workflow_dispatch (rejected on schedule).",
    )
    p_plan.add_argument("--renew-window-days", type=int, default=DEFAULT_RENEW_WINDOW_DAYS)
    p_plan.add_argument("--now-utc", default="", help="Optional RFC3339 UTC timestamp override.")
    p_plan.add_argument("--github-output", type=Path, default=None)

    # 2. patch-source
    p_patch = sub.add_parser(
        "patch-source",
        help="Strip non-commercial/DLSS assets, patch appimage-sharun.sh, and emit GPLv3 docs.",
    )
    p_patch.add_argument("--source-dir", type=Path, required=True)
    p_patch.add_argument("--upstream-repo", default=DEFAULT_UPSTREAM_REPO)
    p_patch.add_argument("--upstream-tag", default=DEFAULT_PINNED_TAG)
    p_patch.add_argument("--upstream-commit", default=DEFAULT_PINNED_COMMIT)
    p_patch.add_argument("--build-version", default="")
    p_patch.add_argument("--out-meta-dir", type=Path, required=True)
    p_patch.add_argument(
        "--pack-source",
        action="store_true",
        help="Pack GPLv3 corresponding source archive bbport-lindeck-<build_version>-source.tar.xz.",
    )
    p_patch.add_argument("--build-script", type=Path, default=None)
    p_patch.add_argument("--date", default="", help="Optional UTC YYYY-MM-DD override.")

    # 3. audit
    p_audit = sub.add_parser(
        "audit",
        help="Fail-closed compliance & ELF64 audit of built AppImage and extracted AppDir.",
    )
    p_audit.add_argument("--appimage", type=Path, required=True)
    p_audit.add_argument("--extracted-dir", type=Path, required=True)
    p_audit.add_argument("--min-bytes", type=int, default=MIN_APPIMAGE_BYTES)
    p_audit.add_argument("--max-bytes", type=int, default=MAX_APPIMAGE_BYTES)
    p_audit.add_argument(
        "--require-fsr4-license",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="Require share/bbport/fsr4_shaders/LICENSE-FSR4-v07.txt (default: true).",
    )
    p_audit.add_argument("--out-licenses-summary", type=Path, default=None)

    # 4. sign
    p_sign = sub.add_parser(
        "sign",
        help="Chunk AppImage, emit bloodborne-runtime.json, and Ed25519 sign (isolated sign job).",
    )
    p_sign.add_argument("--appimage", type=Path, required=True)
    p_sign.add_argument("--meta-dir", type=Path, required=True)
    p_sign.add_argument("--output-dir", type=Path, required=True)
    p_sign.add_argument("--upstream-repo", default=DEFAULT_UPSTREAM_REPO)
    p_sign.add_argument("--upstream-tag", default=DEFAULT_PINNED_TAG)
    p_sign.add_argument("--upstream-commit", default=DEFAULT_PINNED_COMMIT)
    p_sign.add_argument("--build-version", default="")
    p_sign.add_argument("--key-id", default=DEFAULT_KEY_ID)
    p_sign.add_argument(
        "--release-sequence",
        type=int,
        default=0,
        help="Monotonic release sequence (0 = auto increment from previous manifest, min 1).",
    )
    p_sign.add_argument("--expiry-days", type=int, default=DEFAULT_EXPIRY_DAYS)
    p_sign.add_argument("--chunk-mb", type=int, default=70)
    p_sign.add_argument("--chunk-bytes", type=int, default=0)
    p_sign.add_argument("--min-bytes", type=int, default=MIN_APPIMAGE_BYTES)
    p_sign.add_argument("--max-bytes", type=int, default=MAX_APPIMAGE_BYTES)
    p_sign.add_argument(
        "--previous-manifest-url",
        action="append",
        default=[],
        help="Optional existing live bloodborne-runtime.json URL (may be specified multiple times).",
    )
    p_sign.add_argument("--previous-manifest-file", type=Path, default=None)
    p_sign.add_argument("--previous-sig-file", type=Path, default=None)
    p_sign.add_argument(
        "--expected-pubkey-hex",
        default="",
        help="Optional 64-hex Ed25519 public key to assert derived signing pubkey matches.",
    )
    p_sign.add_argument(
        "--allow-downgrade",
        action="store_true",
        help="Explicitly allow signing an older build_version than the verified live manifest.",
    )

    # 5. renew-manifest
    p_renew = sub.add_parser(
        "renew-manifest",
        help="Re-sign verified live manifest with refreshed expiry & sequence without changing binaries.",
    )
    p_renew.add_argument("--output-dir", type=Path, required=True)
    p_renew.add_argument(
        "--live-manifest-url",
        action="append",
        default=[],
        help="Live bloodborne-runtime.json HTTPS URL (may be specified multiple times).",
    )
    p_renew.add_argument("--live-manifest-file", type=Path, default=None)
    p_renew.add_argument("--live-sig-file", type=Path, default=None)
    p_renew.add_argument("--key-id", default=DEFAULT_KEY_ID)
    p_renew.add_argument(
        "--release-sequence",
        type=int,
        default=0,
        help="Monotonic release sequence (0 = auto increment from live manifest).",
    )
    p_renew.add_argument("--expiry-days", type=int, default=DEFAULT_EXPIRY_DAYS)
    p_renew.add_argument("--expected-pubkey-hex", default="")
    p_renew.add_argument("--now-utc", default="", help="Optional RFC3339 UTC timestamp override.")

    # 6. publish
    p_pub = sub.add_parser(
        "publish",
        help="Re-verify Ed25519 signature & chunk digests, publish to GitHub/GitCode, retain >=2 builds.",
    )
    p_pub.add_argument("--output-dir", type=Path, required=True)
    p_pub.add_argument("--tag", default=DEFAULT_TAG)
    p_pub.add_argument("--github-repo", default=DEFAULT_GITHUB_REPO)
    p_pub.add_argument("--gitcode-repo", default=DEFAULT_GITCODE_REPO)
    p_pub.add_argument("--publish-github", action="store_true")
    p_pub.add_argument("--publish-gitcode", action="store_true")
    p_pub.add_argument("--target-sha", default="")
    p_pub.add_argument("--expected-pubkey-hex", default=EMBEDDED_PUBLIC_KEY_HEX)
    p_pub.add_argument("--retain-builds", type=int, default=RETAIN_HISTORICAL_BUILDS)
    p_pub.add_argument(
        "--manifest-only",
        action="store_true",
        help="Upload only bloodborne-runtime.json.sig and bloodborne-runtime.json without pruning chunks.",
    )

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    if args.command == "check-plan":
        now_dt = parse_rfc3339_utc(args.now_utc) if args.now_utc.strip() else None
        plan = compute_sync_plan(
            event_name=args.event_name,
            mode=args.mode,
            target_build_version=args.target_build_version,
            live_manifest_urls=args.live_manifest_url,
            live_manifest_file=args.live_manifest_file,
            live_sig_file=args.live_sig_file,
            expected_pubkey_hex=args.expected_pubkey_hex,
            allow_downgrade=args.allow_downgrade,
            renew_window_days=args.renew_window_days,
            now_utc=now_dt,
        )
        if args.github_output is not None:
            _write_github_outputs(
                args.github_output,
                {
                    "action": str(plan["action"]),
                    "built": "true" if plan["built"] else "false",
                    "renew_only": "true" if plan["renew_only"] else "false",
                    "live_build_version": str(plan["live_build_version"]),
                    "live_release_sequence": str(plan["live_release_sequence"]),
                },
            )
        print(json.dumps(plan, ensure_ascii=False, indent=2))
        return 0

    if args.command == "patch-source":
        summary = patch_source(
            source_dir=args.source_dir,
            upstream_repo=args.upstream_repo,
            upstream_tag=args.upstream_tag,
            upstream_commit=args.upstream_commit,
            build_version=args.build_version,
            out_meta_dir=args.out_meta_dir,
            pack_source=args.pack_source,
            build_script_path=args.build_script,
            mod_date=args.date,
        )
        print(json.dumps(summary, ensure_ascii=False, indent=2))
        return 0

    if args.command == "audit":
        report = audit_appimage(
            appimage_path=args.appimage,
            extracted_dir=args.extracted_dir,
            min_bytes=args.min_bytes,
            max_bytes=args.max_bytes,
            require_fsr4_license=args.require_fsr4_license,
            out_licenses_summary=args.out_licenses_summary,
        )
        print(json.dumps(report, ensure_ascii=False, indent=2))
        if not report["passed"]:
            print(
                f"ERROR: Bloodborne runtime audit FAILED "
                f"(forbidden_hits={len(report['forbidden_hits'])}).",
                file=sys.stderr,
            )
            return 1
        return 0

    if args.command == "sign":
        chunk_bytes = (
            args.chunk_bytes
            if args.chunk_bytes > 0
            else max(1, args.chunk_mb) * 1024 * 1024
        )
        manifest = sign_release(
            appimage_path=args.appimage,
            meta_dir=args.meta_dir,
            output_dir=args.output_dir,
            upstream_repo=args.upstream_repo,
            upstream_tag=args.upstream_tag,
            upstream_commit=args.upstream_commit,
            build_version=args.build_version,
            key_id=args.key_id,
            release_sequence=args.release_sequence,
            expiry_days=args.expiry_days,
            chunk_bytes=chunk_bytes,
            min_bytes=args.min_bytes,
            max_bytes=args.max_bytes,
            previous_manifest_urls=args.previous_manifest_url,
            previous_manifest_file=args.previous_manifest_file,
            previous_sig_file=args.previous_sig_file,
            expected_pubkey_hex=args.expected_pubkey_hex,
            allow_downgrade=args.allow_downgrade,
        )
        print(json.dumps(manifest, ensure_ascii=False, indent=2))
        return 0

    if args.command == "renew-manifest":
        now_dt = parse_rfc3339_utc(args.now_utc) if args.now_utc.strip() else None
        manifest = renew_manifest(
            output_dir=args.output_dir,
            live_manifest_urls=args.live_manifest_url,
            live_manifest_file=args.live_manifest_file,
            live_sig_file=args.live_sig_file,
            key_id=args.key_id,
            release_sequence=args.release_sequence,
            expiry_days=args.expiry_days,
            expected_pubkey_hex=args.expected_pubkey_hex,
            now_utc=now_dt,
        )
        print(json.dumps(manifest, ensure_ascii=False, indent=2))
        return 0

    if args.command == "publish":
        manifest = publish_release(
            output_dir=args.output_dir,
            tag=args.tag,
            github_repo=args.github_repo,
            gitcode_repo=args.gitcode_repo,
            publish_github=args.publish_github,
            publish_gitcode=args.publish_gitcode,
            target_sha=args.target_sha,
            expected_pubkey_hex=args.expected_pubkey_hex,
            retain_builds=args.retain_builds,
            manifest_only=args.manifest_only,
        )
        print(
            f"Verified and published {manifest['runtime_id']} {manifest['build_version']} "
            f"(seq={manifest['release_sequence']})."
        )
        return 0

    parser.error(f"Unknown subcommand: {args.command!r}")
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
