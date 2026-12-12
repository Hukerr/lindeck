#!/usr/bin/env python3
"""Build and publish LinDeck's chunked, strictly verified open-source Proton runtime mirror.

Mirrors strictly open-source community Proton builds (currently Dawn Winery's `dwproton`,
built on Proton-CachyOS / Wine with the upstream `crypt32.dll` certificate attribute
sorting fix that resolves Genshin Impact CN `mhypbase.dll` ~1-minute crashes).

Zero anti-cheat bypasses, zero closed-source DLLs, zero game file modifications.

Outputs into --output-dir:
  - <archive>.part00 .. .partNN   (<= 70 MiB chunks for reliable GitCode CN direct download & resume)
  - proton-runtimes.json          (schema_version 1 manifest consumed by LinDeck)
  - PROTON_SHA256SUMS.txt         (standard sha256sum manifest for chunks + full archive + metadata)
  - ATTRIBUTION.md                (upstream repo, release tag, SHA-512, and open-source license info)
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
import subprocess
import sys
import tarfile
import time
import urllib.error
import urllib.parse
import urllib.request

MANIFEST_SCHEMA_VERSION = 1
DEFAULT_TAG = "proton-runtimes"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"
DEFAULT_UPSTREAM_REPO = "dawn-winery/dwproton-mirror"
DEFAULT_CHUNK_BYTES = 70 * 1024 * 1024  # 70 MiB per chunk (safely under GitCode 100 MiB cap)
MAX_ARCHIVE_BYTES = 900 * 1024 * 1024  # 900 MiB safety ceiling
MAX_RELEASE_BODY_BYTES = 28_000
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
GITHUB_API_BASE = "https://api.github.com"
USER_AGENT = "LinDeck-Proton-Mirror/1.0"
GITCODE_UPLOAD_PACING_SECS = 0.5


def write_file_atomic(target: Path, data: bytes) -> None:
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.parent / f".{target.name}.{os.getpid()}.tmp"
    try:
        tmp.write_bytes(data)
        tmp.replace(target)
    finally:
        if tmp.exists():
            tmp.unlink(missing_ok=True)


def hash_file(path: Path) -> tuple[str, str, int]:
    """Return `(sha256_hex, sha512_hex, byte_size)` for a file."""
    h256 = hashlib.sha256()
    h512 = hashlib.sha512()
    total = 0
    with path.open("rb") as f:
        while True:
            chunk = f.read(1024 * 1024)
            if not chunk:
                break
            total += len(chunk)
            h256.update(chunk)
            h512.update(chunk)
    return h256.hexdigest(), h512.hexdigest(), total


def parse_sha512sum_text(content: str, expected_filename: str) -> str:
    """Extract the 128-hex-char SHA-512 digest matching `expected_filename`."""
    target_lower = expected_filename.strip().lower()
    fallback: str | None = None
    for raw_line in content.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if not parts:
            continue
        digest = parts[0].strip().lower()
        if len(digest) != 128 or not all(c in "0123456789abcdef" for c in digest):
            continue
        if len(parts) >= 2:
            fname = parts[-1].lstrip("*").split("/")[-1].strip().lower()
            if fname == target_lower:
                return digest
        if fallback is None:
            fallback = digest
    if fallback is not None:
        return fallback
    raise ValueError(f"Could not parse valid SHA-512 digest for {expected_filename}")


def _tokenize_vdf(text: str) -> list[str]:
    """Tokenize Valve text VDF (handles quoted strings, barewords, `{`, `}`, and `//` comments)."""
    tokens: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch.isspace():
            i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            i += 2
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch in ("{", "}"):
            tokens.append(ch)
            i += 1
            continue
        if ch == '"':
            i += 1
            buf: list[str] = []
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    buf.append(text[i + 1])
                    i += 2
                elif c == '"':
                    i += 1
                    break
                else:
                    buf.append(c)
                    i += 1
            tokens.append("".join(buf))
            continue
        start = i
        while i < n and not text[i].isspace() and text[i] not in ("{", "}", '"'):
            i += 1
        tokens.append(text[start:i])
    return tokens


def parse_compatibilitytool_vdf_meta(vdf_text: str) -> tuple[str, str]:
    """Extract `(tool_id, display_name)` from a Proton `compatibilitytool.vdf` file."""
    tokens = _tokenize_vdf(vdf_text)

    # Locate `"compat_tools" { ... }`
    ct_open = -1
    for i in range(len(tokens) - 1):
        if tokens[i].lower() == "compat_tools" and tokens[i + 1] == "{":
            ct_open = i + 1
            break
    if ct_open < 0:
        raise ValueError(f"compatibilitytool.vdf missing 'compat_tools' block: {vdf_text[:240]!r}")

    # Walk direct child blocks inside `compat_tools`
    i = ct_open + 1
    while i < len(tokens):
        if tokens[i] == "}":
            break
        if i + 1 < len(tokens) and tokens[i + 1] == "{":
            tool_id = tokens[i].strip()
            # Scan direct key-value pairs inside this tool block
            j = i + 2
            depth = 1
            display_name = tool_id
            while j < len(tokens) and depth > 0:
                if tokens[j] == "{":
                    depth += 1
                    j += 1
                elif tokens[j] == "}":
                    depth -= 1
                    j += 1
                elif depth == 1 and j + 1 < len(tokens) and tokens[j + 1] not in ("{", "}"):
                    if tokens[j].lower() == "display_name" and tokens[j + 1].strip():
                        display_name = tokens[j + 1].strip()
                    j += 2
                else:
                    j += 1
            if tool_id:
                return tool_id, display_name
            i = j
        else:
            i += 1

    raise ValueError(f"compatibilitytool.vdf missing child tool entry: {vdf_text[:240]!r}")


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


def _resolve_proton_tar_path_with_symlinks(
    start_segs: list[str],
    rel_segments: list[str],
    symlinks: dict[tuple[str, ...], str],
    top_dir: str,
    context_label: str,
    max_hops: int = 64,
) -> list[str]:
    """Resolve `rel_segments` from `start_segs` segment-by-segment, expanding symlinks before `..`."""
    cur = list(start_segs)
    if not cur or cur[0] != top_dir:
        raise ValueError(f"Tarball {context_label} escapes top-level dir '{top_dir}'")

    pending: list[str] = [s for s in rel_segments if s]
    idx = 0
    hops = 0
    while idx < len(pending):
        seg = pending[idx]
        idx += 1
        if not seg or seg == ".":
            continue
        if seg == "..":
            if len(cur) <= 1:
                raise ValueError(
                    f"Tarball {context_label} escapes top-level dir '{top_dir}'"
                )
            cur.pop()
            continue

        cur.append(seg)
        sym_target = symlinks.get(tuple(cur))
        if sym_target is not None:
            hops += 1
            if hops > max_hops:
                raise ValueError(
                    f"Tarball {context_label} exceeds symlink hop limit / contains cycle"
                )
            # Pop the symlink segment and expand its raw target segments BEFORE consuming any subsequent '..'
            cur.pop()
            expanded = [s for s in sym_target.split("/") if s]
            pending = expanded + pending[idx:]
            idx = 0

    if not cur or cur[0] != top_dir:
        raise ValueError(f"Tarball {context_label} escapes top-level dir '{top_dir}'")
    return cur


def inspect_and_validate_proton_tarball(tar_path: Path) -> tuple[str, str, str]:
    """Validate `.tar.xz` security (no path traversal, devices, or escaping links) & structure."""
    top_dirs: set[str] = set()
    vdf_text: str | None = None
    has_proton_bin = False
    symlinks: dict[tuple[str, ...], str] = {}
    hardlinks: list[tuple[list[str], str, str]] = []
    all_entries: list[list[str]] = []

    with tarfile.open(tar_path, mode="r:xz") as tf:
        for member in tf.getmembers():
            raw_name = member.name.strip()
            if not raw_name or raw_name in (".", "./"):
                continue
            if member.isfifo() or member.ischr() or member.isblk() or member.isdev():
                raise ValueError(f"Tarball contains forbidden device/FIFO member: {raw_name}")
            if raw_name.startswith("/") or "\\" in raw_name:
                raise ValueError(f"Tarball contains unsafe absolute/backslash path: {raw_name}")
            raw_parts = [p for p in raw_name.split("/") if p]
            if any(p == ".." for p in raw_parts):
                raise ValueError(f"Tarball contains unsafe traversal path: {raw_name}")
            norm = raw_name
            while norm.startswith("./"):
                norm = norm[2:]
            parts = [p for p in norm.split("/") if p]
            if not parts or any(p == ".." for p in parts):
                raise ValueError(f"Tarball contains unsafe traversal path: {raw_name}")

            top_dirs.add(parts[0])
            all_entries.append(parts)

            if member.issym() or member.islnk():
                link_target = member.linkname.strip()
                if not link_target or link_target.startswith("/") or "\\" in link_target:
                    raise ValueError(
                        f"Tarball contains unsafe symlink/hardlink target: {raw_name} -> {member.linkname}"
                    )
                if len(link_target) >= 2 and link_target[0].isalpha() and link_target[1] == ":":
                    raise ValueError(
                        f"Tarball contains drive-letter link target: {raw_name} -> {member.linkname}"
                    )
                if member.islnk():
                    hardlinks.append((parts, link_target, raw_name))
                else:
                    if len(parts) < 2:
                        raise ValueError(f"Tarball top-level directory cannot be a symlink: {raw_name}")
                    stripped_target = link_target.rstrip("/")
                    if (
                        not stripped_target
                        or stripped_target in (".", "..")
                        or stripped_target.endswith("/.")
                        or stripped_target.endswith("/..")
                    ):
                        raise ValueError(
                            f"Tarball symlink points to '.' or '..' directory: {raw_name} -> {member.linkname}"
                        )
                    symlinks[tuple(parts)] = link_target
            elif len(parts) == 2 and parts[1] == "compatibilitytool.vdf" and member.isfile():
                extracted = tf.extractfile(member)
                if extracted is not None:
                    vdf_text = extracted.read(256 * 1024).decode("utf-8", errors="replace")
            elif len(parts) == 2 and parts[1] == "proton" and member.isfile():
                has_proton_bin = True

    if len(top_dirs) != 1:
        raise ValueError(
            f"Expected exactly 1 top-level directory in Proton tarball, found {sorted(top_dirs)}"
        )
    dir_name = next(iter(top_dirs))

    # Pass 2: Verify no entry traverses through a declared symlink directory, and validate all
    # hardlinks (root-relative) and symlinks segment-by-segment without pre-collapsing '..'.
    for entry_parts in all_entries:
        for k in range(1, len(entry_parts)):
            if tuple(entry_parts[:k]) in symlinks:
                raise ValueError(
                    f"Tarball entry traverses through symlink directory '{'/'.join(entry_parts[:k])}': "
                    f"{'/'.join(entry_parts)}"
                )

    for hl_parts, link_target, raw_name in hardlinks:
        link_norm = link_target
        while link_norm.startswith("./"):
            link_norm = link_norm[2:]
        hl_segs = [s for s in link_norm.split("/") if s]
        if not hl_segs or any(s in (".", "..") for s in hl_segs):
            raise ValueError(
                f"Tarball hardlink contains unsafe/traversal target: {raw_name} -> {link_target}"
            )
        if hl_segs[0] != dir_name:
            raise ValueError(
                f"Tarball hardlink escapes top-level dir '{dir_name}': {raw_name} -> {link_target}"
            )
        for k in range(1, len(hl_segs)):
            if tuple(hl_segs[:k]) in symlinks:
                raise ValueError(
                    f"Tarball hardlink target traverses symlink directory: {raw_name} -> {link_target}"
                )

    for sym_tuple, link_target in symlinks.items():
        sym_parts = list(sym_tuple)
        resolved = _resolve_proton_tar_path_with_symlinks(
            start_segs=sym_parts[:-1],
            rel_segments=link_target.split("/"),
            symlinks=symlinks,
            top_dir=dir_name,
            context_label=f"symlink '{'/'.join(sym_parts)} -> {link_target}'",
        )
        if resolved == sym_parts:
            raise ValueError(
                f"Tarball contains self-referential symlink: {'/'.join(sym_parts)} -> {link_target}"
            )

    if not has_proton_bin:
        raise ValueError(f"Proton tarball '{dir_name}' is missing top-level 'proton' script")
    if not vdf_text:
        raise ValueError(
            f"Proton tarball '{dir_name}' is missing top-level 'compatibilitytool.vdf'"
        )
    tool_id, display_name = parse_compatibilitytool_vdf_meta(vdf_text)
    return dir_name, tool_id, display_name


def split_file_into_chunks(
    archive_path: Path,
    out_dir: Path,
    chunk_bytes: int = DEFAULT_CHUNK_BYTES,
) -> list[dict]:
    """Deterministically split `archive_path` into `.part00`, `.part01`, ... with per-part SHA-256."""
    if chunk_bytes < 1024:
        raise ValueError("chunk_bytes must be >= 1024")
    out_dir.mkdir(parents=True, exist_ok=True)
    parts_meta: list[dict] = []
    idx = 0
    with archive_path.open("rb") as src:
        while True:
            remaining = chunk_bytes
            part_name = f"{archive_path.name}.part{idx:02d}"
            part_path = out_dir / part_name
            h256 = hashlib.sha256()
            written = 0
            with part_path.open("wb") as dst:
                while remaining > 0:
                    buf = src.read(min(1024 * 1024, remaining))
                    if not buf:
                        break
                    dst.write(buf)
                    h256.update(buf)
                    written += len(buf)
                    remaining -= len(buf)
            if written == 0:
                part_path.unlink(missing_ok=True)
                break
            parts_meta.append(
                {
                    "index": idx,
                    "name": part_name,
                    "size_bytes": written,
                    "sha256": h256.hexdigest(),
                }
            )
            idx += 1
    if not parts_meta:
        raise ValueError(f"Archive {archive_path} is empty")
    return parts_meta


def github_headers(token: str) -> dict[str, str]:
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": USER_AGENT,
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    return headers


def fetch_latest_upstream_dwproton(
    upstream_repo: str,
    github_token: str,
) -> tuple[str, str, dict, dict]:
    """Return `(tag_name, html_url, tar_asset, sha512_asset)` for the latest upstream DW-Proton release."""
    url = f"{GITHUB_API_BASE}/repos/{upstream_repo}/releases/latest"
    req = urllib.request.Request(url, headers=github_headers(github_token))
    with urllib.request.urlopen(req, timeout=30) as resp:
        rel = json.loads(resp.read().decode("utf-8"))

    tag_name = str(rel.get("tag_name") or "").strip()
    html_url = str(rel.get("html_url") or f"https://github.com/{upstream_repo}/releases/tag/{tag_name}")
    assets = rel.get("assets") or []
    tar_asset = None
    sha_asset = None
    for a in assets:
        if not isinstance(a, dict):
            continue
        name = str(a.get("name") or "")
        if name.endswith("-x86_64.tar.xz"):
            tar_asset = a
        elif name.endswith("-x86_64.sha512sum"):
            sha_asset = a
    if not tag_name or not tar_asset or not sha_asset:
        raise RuntimeError(
            f"Upstream {upstream_repo} latest release missing expected x86_64.tar.xz or .sha512sum asset"
        )
    return tag_name, html_url, tar_asset, sha_asset


def download_url_to_file(url: str, dest: Path, max_bytes: int, github_token: str = "") -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        "curl",
        "--fail",
        "--location",
        "--silent",
        "--show-error",
        "--proto",
        "=https",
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
    if github_token and "api.github.com" in url:
        cmd.insert(-1, "-H")
        cmd.insert(-1, f"Authorization: Bearer {github_token}")
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(f"Failed downloading {url}: exit={proc.returncode} {proc.stderr.strip()[:300]}")
    sz = dest.stat().st_size
    if sz <= 0 or sz > max_bytes:
        raise RuntimeError(f"Downloaded file {dest.name} size out of bounds: {sz} bytes")


def build_proton_mirror(
    output_dir: Path,
    github_repo: str,
    gitcode_repo: str,
    tag: str,
    upstream_repo: str,
    chunk_bytes: int,
    github_token: str,
    local_tarball: Path | None = None,
    local_sha512: Path | None = None,
) -> dict:
    output_dir.mkdir(parents=True, exist_ok=True)
    work_dir = output_dir / "_work_download"
    work_dir.mkdir(parents=True, exist_ok=True)

    try:
        if local_tarball is not None:
            tar_path = local_tarball.resolve()
            archive_name = tar_path.name
            version = archive_name.removesuffix("-x86_64.tar.xz").removeprefix("dwproton-")
            upstream_tag = f"dwproton-{version}"
            upstream_url = f"https://github.com/{upstream_repo}/releases/tag/{upstream_tag}"
            sha512_expected: str | None = None
            if local_sha512 is not None and local_sha512.is_file():
                sha512_expected = parse_sha512sum_text(
                    local_sha512.read_text(encoding="utf-8"), archive_name
                )
        else:
            upstream_tag, upstream_url, tar_asset, sha_asset = fetch_latest_upstream_dwproton(
                upstream_repo, github_token
            )
            archive_name = str(tar_asset["name"]).strip()
            version = upstream_tag.removeprefix("dwproton-")
            tar_path = work_dir / archive_name
            sha_path = work_dir / str(sha_asset["name"]).strip()
            print(f"Downloading upstream {upstream_repo}@{upstream_tag} ({archive_name})...")
            download_url_to_file(str(sha_asset["browser_download_url"]), sha_path, 64 * 1024)
            sha512_expected = parse_sha512sum_text(
                sha_path.read_text(encoding="utf-8"), archive_name
            )
            download_url_to_file(
                str(tar_asset["browser_download_url"]), tar_path, MAX_ARCHIVE_BYTES
            )

        sha256_full, sha512_full, total_bytes = hash_file(tar_path)
        if sha512_expected is not None and sha512_full.lower() != sha512_expected.lower():
            raise RuntimeError(
                f"Upstream SHA-512 mismatch for {archive_name}: got {sha512_full}, expected {sha512_expected}"
            )
        print(f"Verified {archive_name}: {total_bytes} bytes, sha256={sha256_full}")

        dir_name, tool_id, display_name = inspect_and_validate_proton_tarball(tar_path)
        print(
            f"Validated tarball structure: dir='{dir_name}', tool_id='{tool_id}', display_name='{display_name}'"
        )

        # Clean any stale part files in output_dir before emitting new parts
        for old in output_dir.glob("*.part*"):
            old.unlink(missing_ok=True)

        raw_parts = split_file_into_chunks(tar_path, output_dir, chunk_bytes=chunk_bytes)
        parts_out: list[dict] = []
        for p in raw_parts:
            pname = p["name"]
            parts_out.append(
                {
                    "index": p["index"],
                    "name": pname,
                    "size_bytes": p["size_bytes"],
                    "sha256": p["sha256"],
                    "url_gitcode": f"https://gitcode.com/{gitcode_repo}/releases/download/{tag}/{pname}",
                    "url_github": f"https://github.com/{github_repo}/releases/download/{tag}/{pname}",
                }
            )

        now_iso = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        runtime_entry = {
            "id": "dwproton",
            "tool_id": tool_id,
            "display_name": display_name,
            "dir_name": dir_name,
            "version": version,
            "upstream_tag": upstream_tag,
            "archive_name": archive_name,
            "total_bytes": total_bytes,
            "sha256": sha256_full,
            "sha512": sha512_full,
            "upstream_repo": upstream_repo,
            "upstream_url": upstream_url,
            "license": "BSD-3-Clause / LGPL-2.1 (Open-Source Proton/Wine Fork)",
            "fixes_genshin_cn_mhypbase": True,
            "summary": (
                "基于开源 Proton-CachyOS / Wine 构建并合入上游 crypt32.dll 证书签名属性排序修复，"
                "彻底解决《原神》国服（YuanShen.exe）启动约 1 分钟后 mhypbase 闪退问题（零反作弊绕过、纯开源兼容层）。"
            ),
            "parts": parts_out,
        }

        manifest = {
            "schema_version": MANIFEST_SCHEMA_VERSION,
            "tag": tag,
            "generated_at": now_iso,
            "github_repo": github_repo,
            "gitcode_repo": gitcode_repo,
            "runtimes": [runtime_entry],
        }

        manifest_path = output_dir / "proton-runtimes.json"
        write_file_atomic(
            manifest_path,
            (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8"),
        )

        attr_lines = [
            "# LinDeck Open-Source Proton Runtime Mirror Attribution",
            "",
            f"- Mirror Tag: `{tag}`",
            f"- Generated At (UTC): `{now_iso}`",
            f"- Upstream Release: `{upstream_repo}` @ `{upstream_tag}` ({upstream_url})",
            f"- Steam Tool ID: `{tool_id}` (`{display_name}`)",
            f"- Archive: `{archive_name}` ({total_bytes} bytes, {len(parts_out)} chunks)",
            f"- Archive SHA-256: `{sha256_full}`",
            f"- Archive SHA-512: `{sha512_full}`",
            "- License: Open-Source Proton / Wine components (BSD-3-Clause / LGPL-2.1 / MIT).",
            "- Compliance Note: Strictly stock open-source Wine/Proton compatibility layer with upstream `crypt32.dll` certificate attribute sorting fix; contains ZERO anti-cheat bypasses or closed-source DLLs.",
            "",
        ]
        attr_path = output_dir / "ATTRIBUTION.md"
        write_file_atomic(attr_path, "\n".join(attr_lines).encode("utf-8"))

        sum_lines: list[str] = [
            f"{sha256_full}  {archive_name}",
            f"{hash_file(manifest_path)[0]}  {manifest_path.name}",
            f"{hash_file(attr_path)[0]}  {attr_path.name}",
        ]
        for p in parts_out:
            sum_lines.append(f"{p['sha256']}  {p['name']}")
        sums_path = output_dir / "PROTON_SHA256SUMS.txt"
        write_file_atomic(sums_path, ("\n".join(sum_lines) + "\n").encode("utf-8"))

        return manifest
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)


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
    release_name = "LinDeck Open-Source Proton Runtime Mirror"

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
    if not upload_url:
        raise RuntimeError(f"Could not obtain GitCode upload_url for {file_path.name}: {last_err}")

    cmd = ["curl", "--silent", "--show-error", "--fail", "--max-time", "600", "-X", "PUT"]
    has_ct = False
    for k, v in headers.items():
        if str(k).lower() == "content-type":
            has_ct = True
        cmd.extend(["-H", f"{k}: {v}"])
    if not has_ct:
        cmd.extend(["-H", "Content-Type: application/octet-stream"])
    cmd.extend(["--upload-file", str(file_path), upload_url])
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

    semver_re = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
    best_ver: tuple[int, int, int] | None = None
    best_rel: dict | None = None
    for rel in releases:
        if not isinstance(rel, dict) or rel.get("prerelease"):
            continue
        t = str(rel.get("tag_name") or "").strip()
        m = semver_re.fullmatch(t)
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
        print("GITCODE_TOKEN not set; skipping GitCode proton runtime sync.")
        return

    sync_failed = False
    try:
        attr_path = output_dir / "ATTRIBUTION.md"
        body_md = attr_path.read_text(encoding="utf-8") if attr_path.is_file() else f"LinDeck {tag}"
        rel_obj = ensure_gitcode_prerelease(owner_repo, tag, token, body_md)

        all_files = [
            p
            for p in output_dir.iterdir()
            if p.is_file()
            and (
                p.name in ("proton-runtimes.json", "PROTON_SHA256SUMS.txt", "ATTRIBUTION.md")
                or ".part" in p.name
            )
        ]
        # Upload versioned chunks & auxiliary files FIRST, and upload proton-runtimes.json LAST
        # so clients never observe a manifest pointing to missing chunks.
        chunk_and_aux = sorted(
            [p for p in all_files if p.name != "proton-runtimes.json"],
            key=lambda p: (0 if ".part" in p.name else 1, p.name),
        )
        manifest_files = [p for p in all_files if p.name == "proton-runtimes.json"]
        upload_files = [*chunk_and_aux, *manifest_files]
        target_names = {p.name for p in upload_files}

        existing_atts = list_gitcode_attachments(owner_repo, tag, rel_obj, token)
        existing_by_name: dict[str, list[tuple[str, str]]] = {}
        for att in existing_atts:
            att_id = att.get("id") or att.get("attach_file_id")
            att_name = str(att.get("file_name") or att.get("name") or "").strip()
            if att_id is None or not att_name:
                continue
            existing_by_name.setdefault(att_name, []).append((str(att_id), att_name))

        # Upload new assets in order (chunks -> aux -> proton-runtimes.json LAST), replacing
        # same-named existing attachments immediately before re-uploading that specific file.
        for f in upload_files:
            for att_id, att_name in existing_by_name.get(f.name, []):
                delete_gitcode_attachment(owner_repo, tag, att_id, att_name, token)
                time.sleep(0.25)
            upload_gitcode_asset(owner_repo, tag, f, token)
            time.sleep(GITCODE_UPLOAD_PACING_SECS)

        # Prune obsolete .part* files from previous versions ONLY AFTER proton-runtimes.json is live.
        for att_name, entries in existing_by_name.items():
            if ".part" in att_name and att_name not in target_names:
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
    attr_path = output_dir / "ATTRIBUTION.md"
    all_files = [
        p
        for p in output_dir.iterdir()
        if p.is_file()
        and (
            p.name in ("proton-runtimes.json", "PROTON_SHA256SUMS.txt", "ATTRIBUTION.md")
            or ".part" in p.name
        )
    ]
    chunk_and_aux = sorted(
        [p for p in all_files if p.name != "proton-runtimes.json"],
        key=lambda p: (0 if ".part" in p.name else 1, p.name),
    )
    manifest_files = [p for p in all_files if p.name == "proton-runtimes.json"]
    upload_files = [*chunk_and_aux, *manifest_files]
    target_names = {p.name for p in upload_files}

    view_proc = subprocess.run(
        ["gh", "release", "view", tag, "--repo", owner_repo, "--json", "assets"],
        capture_output=True,
        text=True,
        check=False,
    )
    if view_proc.returncode != 0:
        cmd = [
            "gh",
            "release",
            "create",
            tag,
            "--repo",
            owner_repo,
            "--title",
            "LinDeck Open-Source Proton Runtime Mirror",
            "--prerelease",
            "--notes-file",
            str(attr_path),
        ]
        if target_sha:
            cmd.extend(["--target", target_sha])
        cmd.extend(str(f) for f in upload_files)
        subprocess.run(cmd, check=True)
        return

    try:
        existing_assets = (json.loads(view_proc.stdout) or {}).get("assets") or []
    except json.JSONDecodeError:
        existing_assets = []

    subprocess.run(
        [
            "gh",
            "release",
            "edit",
            tag,
            "--repo",
            owner_repo,
            "--prerelease",
            "--notes-file",
            str(attr_path),
        ],
        check=True,
    )
    # Upload chunks & aux first, then proton-runtimes.json last
    if chunk_and_aux:
        subprocess.run(
            [
                "gh",
                "release",
                "upload",
                tag,
                *(str(f) for f in chunk_and_aux),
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

    # Prune stale .part files from older versions ONLY AFTER new manifest is live
    for asset in existing_assets:
        aname = str(asset.get("name") or "")
        if ".part" in aname and aname not in target_names:
            subprocess.run(
                ["gh", "release", "delete-asset", tag, aname, "--repo", owner_repo, "--yes"],
                check=False,
            )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Mirror open-source DW-Proton runtime into chunked GitCode & GitHub prereleases."
    )
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--tag", default=DEFAULT_TAG)
    parser.add_argument("--github-repo", default=DEFAULT_GITHUB_REPO)
    parser.add_argument("--gitcode-repo", default=DEFAULT_GITCODE_REPO)
    parser.add_argument("--upstream-repo", default=DEFAULT_UPSTREAM_REPO)
    parser.add_argument("--chunk-mb", type=int, default=70)
    parser.add_argument("--local-tarball", type=Path, default=None)
    parser.add_argument("--local-sha512", type=Path, default=None)
    parser.add_argument("--sync-gitcode", default="")
    parser.add_argument("--sync-github", default="")
    parser.add_argument("--target-sha", default="")
    parser.add_argument("--upload-only", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    gh_token = os.environ.get("GITHUB_TOKEN", "").strip()

    if not args.upload_only:
        build_proton_mirror(
            output_dir=args.output_dir,
            github_repo=args.github_repo,
            gitcode_repo=args.gitcode_repo,
            tag=args.tag,
            upstream_repo=args.upstream_repo,
            chunk_bytes=max(1, args.chunk_mb) * 1024 * 1024,
            github_token=gh_token,
            local_tarball=args.local_tarball,
            local_sha512=args.local_sha512,
        )

    if args.sync_gitcode:
        sync_to_gitcode(args.output_dir, args.sync_gitcode, args.tag)
    if args.sync_github:
        sync_to_github(args.output_dir, args.sync_github, args.tag, args.target_sha)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
