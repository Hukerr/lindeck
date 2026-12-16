#!/usr/bin/env python3
"""Build and publish LinDeck's verified open-source Epic (Legendary) runtime mirror.

Mirrors official upstream `Heroic-Games-Launcher/legendary` standalone Linux x86_64
ELF binary (`legendary_linux_x86_64`, GPL-3.0) to GitCode (CN primary) and GitHub
under release tag `epic-runtimes`.

Outputs into --output-dir:
  - legendary_linux_x86_64
  - epic-runtimes.json        (schema_version 1 manifest consumed by core/epic.rs)
  - EPIC_SHA256SUMS.txt
  - ATTRIBUTION.md
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile

MANIFEST_SCHEMA_VERSION = 1
DEFAULT_TAG = "epic-runtimes"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"
DEFAULT_UPSTREAM_REPO = "Heroic-Games-Launcher/legendary"
ASSET_NAME = "legendary_linux_x86_64"
MANIFEST_FILENAME = "epic-runtimes.json"
SUMS_FILENAME = "EPIC_SHA256SUMS.txt"
ATTRIBUTION_FILENAME = "ATTRIBUTION.md"

MIN_BINARY_BYTES = 1 * 1024 * 1024
MAX_BINARY_BYTES = 120 * 1024 * 1024
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
GITHUB_API_BASE = "https://api.github.com"
USER_AGENT = "LinDeck-Epic-Mirror/1.0"

ELF_MAGIC = b"\x7fELF"
ELF_CLASS_64 = 2
ELF_DATA_LSB = 1
ELF_MACHINE_X86_64 = 62
HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")


def validate_legendary_binary(path: Path, min_bytes: int = MIN_BINARY_BYTES, max_bytes: int = MAX_BINARY_BYTES) -> int:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Refusing non-regular file or symlink: {path}")
    size = path.stat().st_size
    if size < min_bytes or size > max_bytes:
        raise ValueError(f"Binary size {size} out of bounds [{min_bytes}, {max_bytes}]")
    with path.open("rb") as f:
        hdr = f.read(64)
    if len(hdr) < 24:
        raise ValueError("Truncated executable header")

    # Format A: ELF64 x86_64 binary
    if hdr[0:4] == ELF_MAGIC:
        if hdr[4] != ELF_CLASS_64 or hdr[5] != ELF_DATA_LSB:
            raise ValueError("Not a valid little-endian ELF64 binary")
        e_machine = struct.unpack_from("<H", hdr, 18)[0]
        if e_machine != ELF_MACHINE_X86_64:
            raise ValueError(f"Expected x86_64 (62), got e_machine={e_machine}")
        return size

    # Format B: Official Heroic/Legendary Python 3 ZipApp (`#!/usr/bin/env python3\nPK\x03\x04...`)
    if hdr.startswith(b"#!"):
        nl = hdr.find(b"\n")
        if nl > 0 and b"python3" in hdr[:nl] and hdr[nl + 1 : nl + 5] == b"PK\x03\x04":
            with zipfile.ZipFile(path, "r") as zf:
                names = set(zf.namelist())
                if "__main__.py" not in names and "legendary/cli.py" not in names:
                    raise ValueError("Python3 ZipApp missing Legendary entrypoint (__main__.py / legendary/cli.py)")
            return size

    raise ValueError("Not a valid ELF64 x86_64 binary or Legendary Python3 ZipApp")


# Backward-compatible alias for unit tests
validate_elf64_x86_64 = validate_legendary_binary


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(256 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def build_manifest(version: str, size: int, sha256_hex: str, upstream_repo: str = DEFAULT_UPSTREAM_REPO) -> dict:
    if not HEX64_RE.match(sha256_hex):
        raise ValueError(f"Invalid SHA-256 hex: {sha256_hex!r}")
    return {
        "schema_version": MANIFEST_SCHEMA_VERSION,
        "runtime_id": "epic-legendary",
        "version": version.strip(),
        "upstream_repo": upstream_repo,
        "license": "GPL-3.0",
        "platform": "linux",
        "arch": "x86_64",
        "asset_name": ASSET_NAME,
        "size": size,
        "sha256": sha256_hex.lower(),
        "published_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }


def write_attribution(output_dir: Path, manifest: dict) -> None:
    content = (
        "# LinDeck Epic Runtime (Legendary) Attribution\n\n"
        f"- **Project**: Legendary (`{manifest['upstream_repo']}`)\n"
        f"- **Version**: `{manifest['version']}`\n"
        f"- **License**: `{manifest['license']}`\n"
        f"- **Asset**: `{manifest['asset_name']}` ({manifest['size']} bytes)\n"
        f"- **SHA-256**: `{manifest['sha256']}`\n"
        f"- **Upstream URL**: https://github.com/{manifest['upstream_repo']}/releases/tag/{manifest['version']}\n\n"
        "This mirror redistributes the unmodified open-source GPL-3.0 Legendary CLI binary.\n"
        "Zero proprietary Epic Games Launcher files, credentials, or game assets are included.\n"
    )
    (output_dir / ATTRIBUTION_FILENAME).write_text(content, encoding="utf-8")


def stage_from_local_binary(
    local_bin: Path,
    version: str,
    output_dir: Path,
    min_bytes: int = MIN_BINARY_BYTES,
    max_bytes: int = MAX_BINARY_BYTES,
    upstream_repo: str = DEFAULT_UPSTREAM_REPO,
) -> dict:
    size = validate_elf64_x86_64(local_bin, min_bytes=min_bytes, max_bytes=max_bytes)
    digest = sha256_file(local_bin)
    output_dir.mkdir(parents=True, exist_ok=True)
    dest = output_dir / ASSET_NAME
    if local_bin.resolve() != dest.resolve():
        shutil.copy2(local_bin, dest)
    manifest = build_manifest(version=version, size=size, sha256_hex=digest, upstream_repo=upstream_repo)
    (output_dir / MANIFEST_FILENAME).write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    (output_dir / SUMS_FILENAME).write_text(f"{digest}  {ASSET_NAME}\n", encoding="utf-8")
    write_attribution(output_dir, manifest)
    return manifest


def fetch_upstream_release(upstream_repo: str, tag: str | None = None) -> tuple[str, str]:
    endpoint = (
        f"{GITHUB_API_BASE}/repos/{upstream_repo}/releases/tags/{urllib.parse.quote(tag)}"
        if tag
        else f"{GITHUB_API_BASE}/repos/{upstream_repo}/releases/latest"
    )
    headers = {"User-Agent": USER_AGENT, "Accept": "application/vnd.github+json"}
    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(endpoint, headers=headers)
    with urllib.request.urlopen(req, timeout=30) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    rel_tag = str(data.get("tag_name") or "").strip()
    for asset in data.get("assets") or []:
        if asset.get("name") == ASSET_NAME and asset.get("browser_download_url"):
            return rel_tag, str(asset["browser_download_url"])
    raise RuntimeError(f"Asset {ASSET_NAME} not found in {upstream_repo} release {rel_tag!r}")


def download_upstream_binary(url: str, dest: Path) -> None:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or not parsed.hostname:
        raise ValueError(f"Refusing non-HTTPS download URL: {url}")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(".part")
    with urllib.request.urlopen(req, timeout=180) as resp, tmp.open("wb") as out:
        shutil.copyfileobj(resp, out, length=1024 * 1024)
    tmp.replace(dest)


def sync_to_github(output_dir: Path, github_repo: str, tag: str, target_sha: str | None) -> None:
    assets = [
        str(output_dir / ASSET_NAME),
        str(output_dir / MANIFEST_FILENAME),
        str(output_dir / SUMS_FILENAME),
        str(output_dir / ATTRIBUTION_FILENAME),
    ]
    view = subprocess.run(
        ["gh", "release", "view", tag, "--repo", github_repo],
        capture_output=True,
        text=True,
    )
    if view.returncode != 0:
        cmd = [
            "gh",
            "release",
            "create",
            tag,
            "--repo",
            github_repo,
            "--prerelease",
            "--title",
            "LinDeck Epic (Legendary) Runtime Mirror",
            "--notes-file",
            str(output_dir / ATTRIBUTION_FILENAME),
        ]
        if target_sha:
            cmd.extend(["--target", target_sha])
        subprocess.run(cmd, check=True)
    subprocess.run(
        ["gh", "release", "upload", tag, "--repo", github_repo, "--clobber", *assets],
        check=True,
    )


def sync_to_gitcode(output_dir: Path, gitcode_repo: str, tag: str) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        raise RuntimeError("GITCODE_TOKEN is required for --sync-gitcode")
    script = Path(__file__).resolve().parent / "sync_gitcode_release.py"
    if script.is_file():
        assets = [
            str(output_dir / ASSET_NAME),
            str(output_dir / MANIFEST_FILENAME),
            str(output_dir / SUMS_FILENAME),
            str(output_dir / ATTRIBUTION_FILENAME),
        ]
        subprocess.run(
            [
                sys.executable,
                str(script),
                "--notes-file",
                str(output_dir / ATTRIBUTION_FILENAME),
                gitcode_repo,
                tag,
                *assets,
            ],
            check=True,
        )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Mirror Heroic-Games-Launcher/legendary for LinDeck")
    parser.add_argument("--output-dir", required=True, type=Path)
    parser.add_argument("--upstream-repo", default=DEFAULT_UPSTREAM_REPO)
    parser.add_argument("--legendary-tag", default="")
    parser.add_argument("--tag", default=DEFAULT_TAG)
    parser.add_argument("--upload-only", action="store_true")
    parser.add_argument("--sync-github", default="")
    parser.add_argument("--sync-gitcode", default="")
    parser.add_argument("--target-sha", default="")
    args = parser.parse_args(argv)

    if not args.upload_only:
        rel_tag, dl_url = fetch_upstream_release(args.upstream_repo, args.legendary_tag.strip() or None)
        tmp_bin = args.output_dir / f".{ASSET_NAME}.dl"
        download_upstream_binary(dl_url, tmp_bin)
        try:
            manifest = stage_from_local_binary(
                tmp_bin, rel_tag, args.output_dir, upstream_repo=args.upstream_repo
            )
            print(f"Staged Legendary {manifest['version']} ({manifest['size']} bytes, sha256={manifest['sha256']})")
        finally:
            tmp_bin.unlink(missing_ok=True)

    if args.sync_gitcode:
        sync_to_gitcode(args.output_dir, args.sync_gitcode, args.tag)
    if args.sync_github:
        sync_to_github(args.output_dir, args.sync_github, args.tag, args.target_sha.strip() or None)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
