#!/usr/bin/env python3
"""Upload built LinDeck release assets to GitCode Releases (API v5)."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

API_BASE = "https://api.gitcode.com/api/v5"
MAX_BODY_CHARS = 30000


def default_release_body(tag: str) -> str:
    return (
        f"LinDeck {tag} (SteamOS / Desktop Linux x86_64 AppImage)\n\n"
        "• 便携单文件 AppImage（ubuntu-22.04 / glibc 2.35 构建，兼容 SteamOS 3.5+）\n"
        "• 附带 SHA256SUMS.txt，支持 LinDeck 内置智能双源校验自更新"
    )


def api_request(
    method: str,
    url: str,
    token: str,
    payload: dict | None = None,
) -> tuple[int, str]:
    headers = {
        "Accept": "application/json",
        "Authorization": f"Bearer {token}",
        "User-Agent": "LinDeck-CI-Sync/1.0",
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


def patch_existing_release_body(
    owner_repo: str,
    tag: str,
    token: str,
    notes_body: str,
    existing_raw_json: str = "",
) -> None:
    """Best-effort PATCH to refresh an existing GitCode release body."""
    encoded_tag = urllib.parse.quote(tag, safe="")
    release_id: object | None = None
    if existing_raw_json:
        try:
            parsed = json.loads(existing_raw_json)
            if isinstance(parsed, dict):
                release_id = parsed.get("id")
        except json.JSONDecodeError:
            release_id = None

    candidate_urls: list[str] = [
        f"{API_BASE}/repos/{owner_repo}/releases/{encoded_tag}",
    ]
    if release_id is not None:
        candidate_urls.append(f"{API_BASE}/repos/{owner_repo}/releases/{release_id}")
    candidate_urls.append(f"{API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}")

    patch_payload = {
        "tag_name": tag,
        "name": f"LinDeck {tag}",
        "body": notes_body[:MAX_BODY_CHARS],
        "prerelease": False,
    }

    last_err = ""
    for url in candidate_urls:
        p_status, p_body = api_request("PATCH", url, token, patch_payload)
        if p_status in (200, 201):
            print(f"Updated GitCode release {tag} body via PATCH ({url}).")
            return
        last_err = f"HTTP {p_status} ({url}): {p_body[:240]}"

    print(
        f"[warn] Could not PATCH existing GitCode release {tag} body ({last_err}); continuing asset upload.",
        file=sys.stderr,
    )


def ensure_release(
    owner_repo: str,
    tag: str,
    token: str,
    notes_body: str | None = None,
) -> None:
    encoded_tag = urllib.parse.quote(tag, safe="")
    check_url = f"{API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, existing_body = api_request("GET", check_url, token)
    if status == 200:
        print(f"GitCode release {tag} already exists.")
        if notes_body:
            patch_existing_release_body(owner_repo, tag, token, notes_body, existing_body)
        return

    body_text = (notes_body or default_release_body(tag))[:MAX_BODY_CHARS]
    create_url = f"{API_BASE}/repos/{owner_repo}/releases"
    payload = {
        "tag_name": tag,
        "target_commitish": "main",
        "name": f"LinDeck {tag}",
        "body": body_text,
        "prerelease": False,
    }
    status, body = api_request("POST", create_url, token, payload)
    if status in (200, 201):
        print(f"Created GitCode release {tag}.")
    elif status == 409 or "already exist" in body.lower():
        print(f"GitCode release {tag} already exists (409).")
        if notes_body:
            g_status, g_body = api_request("GET", check_url, token)
            patch_existing_release_body(
                owner_repo,
                tag,
                token,
                notes_body,
                g_body if g_status == 200 else "",
            )
    else:
        raise RuntimeError(f"Failed to create GitCode release {tag}: HTTP {status} - {body[:400]}")


def request_upload_url(owner_repo: str, tag: str, filename: str, token: str) -> tuple[str, dict]:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(filename, safe="")

    last_err = ""
    for param_key in ("file_name", "name"):
        url = (
            f"{API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/upload_url"
            f"?{param_key}={encoded_name}"
        )
        status, body = api_request("GET", url, token)
        if status == 200:
            parsed = json.loads(body)
            upload_url = parsed.get("url") or parsed.get("upload_url")
            headers = parsed.get("headers") or {}
            if upload_url:
                return upload_url, headers
        last_err = f"HTTP {status} ({param_key}): {body[:300]}"

    raise RuntimeError(f"Could not obtain GitCode upload_url for {filename}: {last_err}")


def upload_file(upload_url: str, headers: dict, file_path: Path) -> None:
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

    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Failed to PUT {file_path.name}: exit={proc.returncode} stderr={proc.stderr.strip()[:300]}"
        )
    print(f"Uploaded {file_path.name} ({size} bytes) to GitCode object storage.")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Upload built LinDeck release assets to GitCode Releases (API v5)."
    )
    parser.add_argument(
        "--notes-file",
        type=Path,
        default=None,
        help="Optional markdown file containing release notes for create/PATCH.",
    )
    parser.add_argument("owner_repo", help="GitCode repository slug (e.g. alltogether/lindeck).")
    parser.add_argument("tag", help="Release tag name (e.g. v0.7.0).")
    parser.add_argument("files", nargs="+", type=Path, help="Asset file paths to upload.")
    return parser.parse_intermixed_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        print("GITCODE_TOKEN is not set; skipping GitCode release sync.")
        return 0

    owner_repo = args.owner_repo.strip().strip("/")
    tag = args.tag.strip()
    files: list[Path] = list(args.files)

    notes_body: str | None = None
    if args.notes_file is not None:
        if not args.notes_file.is_file():
            raise FileNotFoundError(f"Release notes file not found: {args.notes_file}")
        raw_notes = args.notes_file.read_text(encoding="utf-8").strip()
        if raw_notes:
            notes_body = raw_notes

    for f in files:
        if not f.is_file():
            raise FileNotFoundError(f"Asset file not found: {f}")

    ensure_release(owner_repo, tag, token, notes_body=notes_body)

    for f in files:
        upload_url, headers = request_upload_url(owner_repo, tag, f.name, token)
        upload_file(upload_url, headers, f)

    print(f"Successfully synced {len(files)} asset(s) to GitCode {owner_repo}@{tag}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
