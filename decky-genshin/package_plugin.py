#!/usr/bin/env python3
"""Build a reproducible Decky ZIP from the Rollup bundle and verify it before publication."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
import zipfile

from prepare_quest_ocr import STAGED, check
from quest_data import validate_guides

PLUGIN_ROOT = Path(__file__).absolute().parent
TOP_DIR_NAME = "LinDeckGenshinRoutes"
RUNTIME_FILES = (
    "plugin.json", "package.json", "LICENSE", "main.py", "overlay.py", "capture.py", "dist/index.js",
    "quest_data.py", "quest_notes.py", "quest_match.py", "quest_capture.py", "quest_marker.py",
    "quest_ocr.py", "quests.json", "quest_guides.json", "OCR-NOTICE.txt", *STAGED,
)


def _reject_link(path: Path) -> None:
    if path.is_symlink() or (hasattr(path, "is_junction") and path.is_junction()):
        raise ValueError(f"Refusing linked path: {path}")


def _metadata(files: dict[str, bytes]) -> tuple[str, str]:
    plugin = json.loads(files["plugin.json"])
    package = json.loads(files["package.json"])
    if not isinstance(plugin, dict) or not isinstance(package, dict):
        raise ValueError("Invalid plugin manifests")
    version = plugin.get("version")
    if not isinstance(version, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Invalid plugin version")
    if version != package.get("version"):
        raise ValueError("plugin.json and package.json versions differ")
    if package.get("name") != "lindeck-genshin-routes" or package.get("type") != "module":
        raise ValueError("Expected the Genshin routes ESM bundle")
    name = plugin.get("name")
    if not isinstance(name, str) or not name.strip() or plugin.get("api_version") != 1:
        raise ValueError("Invalid Decky plugin name or API version")
    if plugin.get("flags", []) != []:
        raise ValueError("The routes plugin must run without privileged flags")
    return name, version


def verify_plugin_zip(path: Path) -> dict[str, object]:
    _reject_link(path)
    expected = {f"{TOP_DIR_NAME}/{name}" for name in RUNTIME_FILES}
    with zipfile.ZipFile(path) as archive:
        members = archive.infolist()
        if len(members) != len(expected) or {m.orig_filename for m in members} != expected:
            raise ValueError(f"Expected exactly {len(expected)} unique runtime files under {TOP_DIR_NAME}/")
        files = {}
        for member in members:
            if not stat.S_ISREG(member.external_attr >> 16):
                raise ValueError(f"Non-regular ZIP member: {member.filename}")
            rel = member.filename.split("/", 1)[1]
            data = archive.read(member)  # Also checks the member's CRC.
            if not data.strip():
                raise ValueError(f"Empty runtime file: {rel}")
            if rel.endswith(".py"):
                if b"\r" in data:
                    raise ValueError(f"Python source must use LF: {rel}")
                compile(data, rel, "exec")
            if rel in STAGED:
                check(rel, data, STAGED[rel])
            if rel == "quests.json":
                catalog = json.loads(data)
                if not (catalog.get("schema") == 1 and catalog.get("rows") and catalog.get("sources")):
                    raise ValueError("Missing quest catalog")
            files[rel] = data
    validate_guides(catalog["rows"], json.loads(files["quest_guides.json"]))
    name, version = _metadata(files)
    if "export" not in files["dist/index.js"].decode("utf-8"):
        raise ValueError("dist/index.js is not a compiled Decky ESM bundle")
    return {
        "name": name, "version": version, "file_count": len(files), "files": sorted(files),
        "sha256": hashlib.sha256(path.read_bytes()).hexdigest(), "size_bytes": path.stat().st_size,
    }


def _package(plugin_root: Path) -> tuple[Path, dict[str, object]]:
    out = plugin_root / "out"
    for directory in (plugin_root, plugin_root / "dist", out, out / "quest-ocr"):
        _reject_link(directory)
    files = {}
    for name in RUNTIME_FILES:
        src = (out / "quest-ocr" if name in STAGED else plugin_root) / name
        _reject_link(src)
        if not src.is_file():
            command = "python3 prepare_quest_ocr.py" if name in STAGED else "pnpm run build"
            raise ValueError(f"Missing runtime file: {name}. Run {command} before packaging.")
        data = src.read_bytes()
        if name.endswith(".py"):
            data = data.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
        files[name] = data
    _, version = _metadata(files)
    destination = out / f"{TOP_DIR_NAME}-{version}.zip"
    _reject_link(destination)
    out.mkdir(exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=out, suffix=".tmp", delete=False) as tmp:
        staged = Path(tmp.name)
    try:
        with zipfile.ZipFile(staged, "w") as archive:
            for name, data in files.items():
                # ZipInfo defaults to a fixed 1980 timestamp. Pin Unix metadata on Windows too.
                info = zipfile.ZipInfo(f"{TOP_DIR_NAME}/{name}")
                info.create_system = 3
                info.external_attr = (stat.S_IFREG | 0o644) << 16
                archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
        summary = verify_plugin_zip(staged)
        staged.replace(destination)
    finally:
        staged.unlink(missing_ok=True)
    return destination, summary


def build_plugin_zip(plugin_root: Path = PLUGIN_ROOT) -> Path:
    return _package(plugin_root)[0]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true", help="Verify the archive (always enabled).")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--verify-only", type=Path, help="Check an existing ZIP without building.")
    group.add_argument("--build", action="store_true", help="Run pnpm run build before packaging.")
    args = parser.parse_args()
    try:
        if args.build:
            _reject_link(PLUGIN_ROOT / "dist")
            _reject_link(PLUGIN_ROOT / "dist/index.js")
            subprocess.run([shutil.which("pnpm") or "pnpm", "run", "build"], cwd=PLUGIN_ROOT, check=True)
        if args.verify_only:
            path = args.verify_only
            summary = verify_plugin_zip(path)
        else:
            path, summary = _package(PLUGIN_ROOT)
        print(json.dumps({"verified": True, "zip_path": str(path), **summary}, indent=2))
    except (OSError, ValueError, SyntaxError, zipfile.BadZipFile, subprocess.CalledProcessError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
