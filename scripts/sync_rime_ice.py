#!/usr/bin/env python3
"""Build and publish LinDeck's verified open-source 雾凇拼音 (`iDvel/rime-ice`) mirror.

Mirrors official upstream `iDvel/rime-ice` (GPL-3.0) modern Chinese Rime vocabulary &
schema bundle (`rime-ice.zip`) to GitCode (CN primary) and GitHub under release tag
`ime-assets`.

Outputs into --output-dir:
  - rime-ice.zip
  - ime-assets.json       (schema_version 1 manifest consumed by core/ime.rs)
  - IME_SHA256SUMS.txt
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
import stat
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile

MANIFEST_SCHEMA_VERSION = 1
DEFAULT_TAG = "ime-assets"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"
DEFAULT_UPSTREAM_REPO = "iDvel/rime-ice"
ASSET_NAME = "rime-ice.zip"
MANIFEST_FILENAME = "ime-assets.json"
SUMS_FILENAME = "IME_SHA256SUMS.txt"
ATTRIBUTION_FILENAME = "ATTRIBUTION.md"

MIN_ARCHIVE_BYTES = 1 * 1024 * 1024
MAX_ARCHIVE_BYTES = 120 * 1024 * 1024
MAX_ARCHIVE_ENTRIES = 12_000
MAX_UNCOMPRESSED_BYTES = 250 * 1024 * 1024
GITHUB_API_BASE = "https://api.github.com"
USER_AGENT = "LinDeck-IME-Mirror/1.0"
HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")


def validate_rime_ice_zip(
    path: Path,
    min_bytes: int = MIN_ARCHIVE_BYTES,
    max_bytes: int = MAX_ARCHIVE_BYTES,
    max_uncompressed_bytes: int = MAX_UNCOMPRESSED_BYTES,
) -> int:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Refusing non-regular file or symlink: {path}")
    size = path.stat().st_size
    if size < min_bytes or size > max_bytes:
        raise ValueError(f"Archive size {size} out of bounds [{min_bytes}, {max_bytes}]")

    has_schema = False
    has_default = False
    has_cn_dict = False
    total_uncompressed = 0

    with zipfile.ZipFile(path, "r") as zf:
        infos = zf.infolist()
        if not infos:
            raise ValueError("Archive is empty")
        if len(infos) > MAX_ARCHIVE_ENTRIES:
            raise ValueError(f"Archive has too many entries: {len(infos)}")
        for info in infos:
            unix_mode = (info.external_attr >> 16) & 0o170000
            if unix_mode == stat.S_IFLNK:
                raise ValueError(f"Refusing symlink entry in archive: {info.filename}")
            name = info.filename.replace("\\", "/")
            if name.startswith("/") or name.startswith("../") or "/../" in name or name == "..":
                raise ValueError(f"Unsafe zip entry path: {name}")
            total_uncompressed += info.file_size
            if total_uncompressed > max_uncompressed_bytes:
                raise ValueError(
                    f"Archive uncompressed size {total_uncompressed} exceeds cap {max_uncompressed_bytes}"
                )
            parts = [p for p in name.split("/") if p]
            if not parts:
                continue
            tail = "/".join(parts[1:]) if len(parts) > 1 else parts[0]
            if parts[-1] == "rime_ice.schema.yaml":
                has_schema = True
            if parts[-1] == "default.yaml":
                has_default = True
            if "cn_dicts/" in name or tail.startswith("cn_dicts/"):
                has_cn_dict = True

    if not has_schema or not has_default or not has_cn_dict:
        raise ValueError(
            "Invalid rime-ice archive: missing rime_ice.schema.yaml, default.yaml, or cn_dicts/"
        )
    return size


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(256 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def build_manifest(
    version: str,
    commit_sha: str,
    size_bytes: int,
    sha256_hex: str,
    gitcode_repo: str = DEFAULT_GITCODE_REPO,
    github_repo: str = DEFAULT_GITHUB_REPO,
    tag: str = DEFAULT_TAG,
    upstream_repo: str = DEFAULT_UPSTREAM_REPO,
) -> dict:
    if not HEX64_RE.match(sha256_hex):
        raise ValueError(f"Invalid SHA-256 hex: {sha256_hex!r}")
    return {
        "schema_version": MANIFEST_SCHEMA_VERSION,
        "asset_id": "rime-ice",
        "rime_ice_version": version.strip(),
        "rime_ice_commit": commit_sha.strip(),
        "upstream_repo": upstream_repo,
        "license": "GPL-3.0",
        "asset_name": ASSET_NAME,
        "size_bytes": size_bytes,
        "sha256": sha256_hex.lower(),
        "download_url_gitcode": f"https://gitcode.com/{gitcode_repo}/releases/download/{tag}/{ASSET_NAME}",
        "download_url_github": f"https://github.com/{github_repo}/releases/download/{tag}/{ASSET_NAME}",
        "published_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }


def write_attribution(output_dir: Path, manifest: dict) -> None:
    content = (
        "# LinDeck IME Vocabulary Mirror (`iDvel/rime-ice` 雾凇拼音)\n\n"
        f"- **Project**: 雾凇拼音 (`{manifest['upstream_repo']}`)\n"
        f"- **Version**: `{manifest['rime_ice_version']}` (commit `{manifest['rime_ice_commit'][:12]}`)\n"
        f"- **License**: `{manifest['license']}`\n"
        f"- **Asset**: `{manifest['asset_name']}` ({manifest['size_bytes']} bytes)\n"
        f"- **SHA-256**: `{manifest['sha256']}`\n"
        f"- **Upstream URL**: https://github.com/{manifest['upstream_repo']}\n\n"
        "This mirror redistributes the unmodified open-source GPL-3.0 `iDvel/rime-ice` "
        "Rime Chinese vocabulary & schema archive for fast direct download on SteamOS.\n"
    )
    (output_dir / ATTRIBUTION_FILENAME).write_text(content, encoding="utf-8")


def stage_from_local_zip(
    local_zip: Path,
    version: str,
    commit_sha: str,
    output_dir: Path,
    min_bytes: int = MIN_ARCHIVE_BYTES,
    max_bytes: int = MAX_ARCHIVE_BYTES,
    gitcode_repo: str = DEFAULT_GITCODE_REPO,
    github_repo: str = DEFAULT_GITHUB_REPO,
    tag: str = DEFAULT_TAG,
    upstream_repo: str = DEFAULT_UPSTREAM_REPO,
) -> dict:
    size = validate_rime_ice_zip(local_zip, min_bytes=min_bytes, max_bytes=max_bytes)
    digest = sha256_file(local_zip)
    output_dir.mkdir(parents=True, exist_ok=True)
    dest = output_dir / ASSET_NAME
    if local_zip.resolve() != dest.resolve():
        shutil.copy2(local_zip, dest)
    manifest = build_manifest(
        version=version,
        commit_sha=commit_sha,
        size_bytes=size,
        sha256_hex=digest,
        gitcode_repo=gitcode_repo,
        github_repo=github_repo,
        tag=tag,
        upstream_repo=upstream_repo,
    )
    (output_dir / MANIFEST_FILENAME).write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    (output_dir / SUMS_FILENAME).write_text(f"{digest}  {ASSET_NAME}\n", encoding="utf-8")
    write_attribution(output_dir, manifest)
    return manifest


def fetch_upstream_head(upstream_repo: str, ref: str = "main") -> tuple[str, str, str]:
    endpoint = f"{GITHUB_API_BASE}/repos/{upstream_repo}/commits/{urllib.parse.quote(ref)}"
    headers = {"User-Agent": USER_AGENT, "Accept": "application/vnd.github+json"}
    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(endpoint, headers=headers)
    with urllib.request.urlopen(req, timeout=30) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    sha = str(data.get("sha") or "").strip()
    date_str = str(((data.get("commit") or {}).get("committer") or {}).get("date") or "")
    version = date_str[:10].replace("-", ".") if len(date_str) >= 10 else datetime.now(timezone.utc).strftime("%Y.%m.%d")
    if sha:
        version = f"{version}-{sha[:7]}"
    dl_url = f"https://codeload.github.com/{upstream_repo}/zip/{sha or ref}"
    return version, sha, dl_url


def download_upstream_zip(url: str, dest: Path, max_bytes: int = MAX_ARCHIVE_BYTES) -> None:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or not parsed.hostname:
        raise ValueError(f"Refusing non-HTTPS download URL: {url}")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(".part")
    written = 0
    try:
        with urllib.request.urlopen(req, timeout=180) as resp, tmp.open("wb") as out:
            while True:
                chunk = resp.read(256 * 1024)
                if not chunk:
                    break
                written += len(chunk)
                if written > max_bytes:
                    raise ValueError(f"Downloaded archive exceeded maximum cap ({max_bytes} bytes)")
                out.write(chunk)
        tmp.replace(dest)
    except Exception:
        tmp.unlink(missing_ok=True)
        raise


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
            "LinDeck IME Vocabulary Mirror (雾凇拼音 rime-ice)",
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
    parser = argparse.ArgumentParser(description="Mirror iDvel/rime-ice for LinDeck IME Hub")
    parser.add_argument("--output-dir", required=True, type=Path)
    parser.add_argument("--upstream-repo", default=DEFAULT_UPSTREAM_REPO)
    parser.add_argument("--ref", default="main")
    parser.add_argument("--tag", default=DEFAULT_TAG)
    parser.add_argument("--gitcode-repo", default=DEFAULT_GITCODE_REPO)
    parser.add_argument("--github-repo", default=DEFAULT_GITHUB_REPO)
    parser.add_argument("--upload-only", action="store_true")
    parser.add_argument("--sync-github", default="")
    parser.add_argument("--sync-gitcode", default="")
    parser.add_argument("--target-sha", default="")
    args = parser.parse_args(argv)

    if not args.upload_only:
        version, commit_sha, dl_url = fetch_upstream_head(args.upstream_repo, args.ref.strip() or "main")
        tmp_zip = args.output_dir / f".{ASSET_NAME}.dl"
        download_upstream_zip(dl_url, tmp_zip)
        try:
            manifest = stage_from_local_zip(
                tmp_zip,
                version=version,
                commit_sha=commit_sha,
                output_dir=args.output_dir,
                gitcode_repo=args.sync_gitcode or args.gitcode_repo,
                github_repo=args.sync_github or args.github_repo,
                tag=args.tag,
                upstream_repo=args.upstream_repo,
            )
            print(
                f"Staged rime-ice {manifest['rime_ice_version']} "
                f"({manifest['size_bytes']} bytes, sha256={manifest['sha256']})"
            )
        finally:
            tmp_zip.unlink(missing_ok=True)

    if args.sync_gitcode:
        sync_to_gitcode(args.output_dir, args.sync_gitcode, args.tag)
    if args.sync_github:
        sync_to_github(args.output_dir, args.sync_github, args.tag, args.target_sha.strip() or None)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
