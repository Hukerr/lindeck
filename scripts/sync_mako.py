#!/usr/bin/env python3
"""Mirror the unmodified MAKO Decky stable release. Never execute upstream code."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tarfile
import zipfile

if __package__:
    from . import sync_decky_plugins as decky, sync_native_ports as ports
else:
    import sync_decky_plugins as decky
    import sync_native_ports as ports

UPSTREAM = "eugeniosegala/MAKO"
REPO_URL = f"https://github.com/{UPSTREAM}"
TAG = "mako-decky"
TITLE = "LinDeck · MAKO Decky"
INDEX = "mako.json"
VERSION = re.compile(r"plugin-v((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))")
# Reviewed MAKO FG licence, excluding the model version heading. Stop before
# publication if the upstream terms change, even if the package is still GPL.
FG_TERMS = "993cdb6067b6424d0bb1a4e5df58e75a56cdd377a666a9bda38e658cead9ada6"


def select_release(releases: list[dict]) -> tuple[dict, dict]:
    stable = {}
    for release in releases:
        tag = VERSION.fullmatch(release.get("tag_name", ""))
        if tag and release.get("draft") is False and release.get("prerelease") is False:
            stable[tuple(map(int, tag[1].split(".")))] = release
    if not stable:
        raise ValueError("No stable MAKO Decky release")
    release = stable[max(stable)]
    tag = release["tag_name"]
    version = tag.removeprefix("plugin-v")
    name = f"MAKO-Decky-v{version}.zip"
    matches = [a for a in release["assets"] if a["name"] == name]
    if len(matches) != 1:
        raise ValueError(f"Expected one {name} in {tag}")
    asset = matches[0]
    if (asset.get("browser_download_url") != f"{REPO_URL}/releases/download/{tag}/{name}"
            or not re.fullmatch(r"sha256:[0-9a-f]{64}", asset.get("digest") or "")
            or type(asset.get("size")) is not int or not 0 < asset["size"] <= decky.MAX_ZIP_BYTES):
        raise ValueError("Invalid official MAKO Decky asset URL, digest or size")
    return {
        "schema": 1, "tag": tag, "version": version, "file": name,
        "size": asset["size"], "sha256": asset["digest"][7:],
    }, asset


def check_renderer(archive: zipfile.ZipFile, engine: dict) -> str:
    name = engine["name"]
    if (not re.fullmatch(r"MAKO-Renderer-v[0-9]+\.[0-9]+\.[0-9]+-linux\.tar\.xz", name)
            or "x86_64" not in engine["host_architectures"]
            or not re.fullmatch(r"[0-9a-f]{40}", engine["source_commit"])):
        raise ValueError("Unexpected MAKO Renderer")
    member = f"Mako/bin/{name}"
    with archive.open(member) as stream:
        if hashlib.sha256(stream.read()).hexdigest() != engine["sha256hash"]:
            raise ValueError("Renderer SHA-256 mismatch")

    # Inspect only regular files. No extraction or installer imports on CI.
    license_text = ""
    has_notices = False
    with archive.open(member) as stream, tarfile.open(fileobj=stream, mode="r|xz") as tar:
        for entry in tar:
            if entry.offset_data + entry.size > 512 * 1024**2:
                raise ValueError("Oversize renderer archive")
            if not entry.isfile() or not 0 < entry.size <= 1024**2:
                continue
            path = entry.name.removeprefix("./")
            if path == "share/doc/mako-render/mako-fg/LICENSE":
                license_text = tar.extractfile(entry).read().decode("utf-8")
            if path == "share/doc/mako-render/mako-fg/THIRD_PARTY_NOTICES":
                has_notices = True
    heading, _, terms = license_text.partition("\n")
    if (not has_notices or not heading.startswith("MAKO FG ")
            or hashlib.sha256(terms.strip().encode()).hexdigest() != FG_TERMS):
        raise ValueError("Missing MAKO FG notices or changed licence. Review before publishing.")
    return license_text


def inspect_package(path: Path, manifest: dict) -> str:
    if ports.sha256_file(path) != (manifest["sha256"], manifest["size"]):
        raise ValueError("Original ZIP digest or length mismatch")
    with zipfile.ZipFile(path) as archive:
        files = archive.infolist()
        if len(files) > 20000 or sum(item.file_size for item in files) > 512 * 1024**2:
            raise ValueError("Oversize MAKO ZIP")
        seen = set()
        for item in files:
            parts = decky.validate_zip_member_path(item.filename)
            key = "/".join(parts)
            if (parts[0] != "Mako" or key in seen or "\\" in item.filename or ":" in item.filename
                    or stat.S_IFMT(item.external_attr >> 16) not in (0, stat.S_IFREG, stat.S_IFDIR)
                    or parts[-1].lower() in ("lossless.dll", "lsfg-vk.dll")):
                raise ValueError("Unexpected MAKO member")
            seen.add(key)
        for name in ("main.py", "dist/index.js", "py_modules/mako_plugin/installation.py",
                     "THIRD_PARTY_NOTICES.md", "LICENSE.md"):
            if not archive.getinfo(f"Mako/{name}").file_size:
                raise ValueError(f"Missing {name}")
        plugin = json.loads(archive.read("Mako/plugin.json"))
        package = json.loads(archive.read("Mako/package.json"))
        if (plugin["name"] != "MAKO - Frame Generation" or plugin.get("flags")
                or package["name"] != "mako-plugin" or package["version"] != manifest["version"]
                or package["license"] != "GPL-3.0-or-later"):
            raise ValueError("MAKO identity, version, permission or licence changed")
        engines = package.get("remote_binary", [])
        if len(engines) != 1 or package.get("bundled_renderer") is not None:
            raise ValueError("Unexpected MAKO renderer metadata")
        terms = check_renderer(archive, engines[0])
        credit = re.search(r'Credit "(MAKO FG by [^"]+)"', terms)[1]
        commit = engines[0]["source_commit"]

    tag = manifest["tag"]
    return f"""# MAKO Decky v{manifest['version']}

LinDeck 免费提供[上游正式版原包]({REPO_URL}/releases/tag/{tag})，供非商业研究与教育使用。
插件、渲染器、MAKO FG 模型及运行时均未修改。使用 LSFG 或 LS1 需自行购买 Lossless Scaling。

- 安装包为 `{path.name}`，SHA-256 为 `{manifest['sha256']}`。
- MAKO Decky 和 Renderer 按 GPL-3.0-or-later 发布。可免费下载对应的[插件源代码]({REPO_URL}/archive/refs/tags/{tag}.zip)和[渲染器源代码]({REPO_URL}/archive/{commit}.zip)。
- {credit} · [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/)。模型与运行时另有用途限制，详见下方条款。
- 原包保留 LICENSE.md、THIRD_PARTY_NOTICES.md 及渲染器 share/doc/mako-render/mako-fg/ 下的许可和第三方声明。

## MAKO FG

{terms.strip()}
"""

def stage(root: Path) -> list[Path]:
    releases = decky.http_get_json(
        f"https://api.github.com/repos/{UPSTREAM}/releases?per_page=100",
        headers=decky.github_headers(os.getenv("GITHUB_TOKEN", "")),
    )
    manifest, asset = select_release(releases)
    package = root / manifest["file"]
    if not package.is_file() or ports.sha256_file(package) != (manifest["sha256"], manifest["size"]):
        ports.download_release_asset(asset, package, decky.MAX_ZIP_BYTES)
    notes = inspect_package(package, manifest)
    attribution = root / ports.ATTRIBUTION_FILENAME
    sums = root / "MAKO_SHA256SUMS.txt"
    index = root / INDEX
    attribution.write_text(notes, encoding="utf-8", newline="\n")
    sums.write_text(f"{manifest['sha256']}  {package.name}\n", encoding="ascii", newline="\n")
    index.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"Verified {package.name} ({manifest['size']} bytes, SHA-256 {manifest['sha256']})")
    return [package, attribution, sums, index]


def current(release: dict, files: list[Path]) -> bool:
    """Do not touch either mirror on days with no release or metadata changes."""
    # GitCode may report prerelease=false even after accepting prerelease=true.
    if release.get("tag_name") != TAG:
        return False
    if str(release.get("body") or "").replace("\r\n", "\n").strip() != files[1].read_text(encoding="utf-8").strip():
        return False
    remote = {a.get("name") or a.get("file_name"): a
              for key in ("assets", "attach_files") for a in release.get(key) or []}
    for path in files:
        asset = remote.get(path.name, {})
        if (str(asset.get("digest", "")).removeprefix("sha256:"), asset.get("size")) != ports.sha256_file(path):
            return False
    return True


def publish_github(files: list[Path]) -> None:
    repo = ports.DEFAULT_GITHUB_REPO
    notes = files[1].read_text(encoding="utf-8")
    view = decky._run_gh(["api", f"repos/{repo}/releases/tags/{TAG}"], check=False)
    if view.returncode == 0:
        release = json.loads(view.stdout)
        if release.get("prerelease") and current(release, files):
            print("GitHub mirror already current")
            return
    # Keep older versions for cache recovery. Publish the index strictly last.
    decky._sync_single_github_release(
        repo, TAG, TITLE, notes, files[:-1], os.getenv("GITHUB_SHA", ""), prune_extra_zips=False,
    )
    assets = decky._fetch_github_release_assets(repo, TAG) or {}
    if not decky._is_github_asset_unchanged(files[-1], assets.get(INDEX)):
        decky._run_gh(["release", "upload", TAG, "--repo", repo, "--clobber", str(files[-1])])
    ports.verify_published_release(lambda: ports.fetch_github_release(repo, TAG), files)


def publish_gitcode(files: list[Path]) -> None:
    repo = ports.DEFAULT_GITCODE_REPO
    token = os.environ["GITCODE_TOKEN"].strip()
    if not token:
        raise ValueError("GITCODE_TOKEN is required to publish the domestic mirror")

    def fetch_release(*, initial: bool = False) -> dict:
        url = f"{decky.GITCODE_API_BASE}/repos/{repo}/releases/tags/{TAG}"
        status, body = decky.gitcode_api_request("GET", url, token)
        if initial and status == 404:
            return {}
        if status != 200:
            raise RuntimeError(f"GitCode release verification returned HTTP {status}")
        return json.loads(body)

    try:
        if current(fetch_release(initial=True), files):
            print("GitCode mirror already current")
            return
        release = decky.ensure_gitcode_prerelease(
            repo, TAG, token, files[1].read_text(encoding="utf-8"), TITLE,
        )
        for batch in (files[:-1], files[-1:]):
            pending = decky.reconcile_gitcode_attachments(
                repo, TAG, release, batch, token, prune_extra_zips=False,
            )
            for path in pending:
                url, headers = decky.request_gitcode_upload_url(repo, TAG, path.name, token)
                decky.upload_file_via_curl(url, headers, path)
        ports.verify_published_release(fetch_release, files)
    finally:
        decky.restore_gitcode_latest_semver_release(repo, token)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path, default=Path("dist-mako"))
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)
    files = stage(args.output_dir)
    if args.publish:
        # Both destinations get the same snapshot, even across an upstream release.
        # A GitCode outage must not prevent the backup from receiving the new ZIP.
        try:
            publish_gitcode(files)
        finally:
            publish_github(files)


if __name__ == "__main__":
    main()
