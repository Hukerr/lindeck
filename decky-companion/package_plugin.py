#!/usr/bin/env python3
"""Package and verify the LinDeck Companion Decky Loader v3 plugin archive.

Produces `LinDeckCompanion-<version>.zip` with a single top-level directory
`LinDeckCompanion/` containing ONLY runtime files:
  - plugin.json
  - package.json
  - LICENSE
  - main.py
  - py_modules/*.py
  - dist/index.js
  - assets/* (optional, if present)

Strictly excludes `node_modules`, `src`, `tests`, `__pycache__`, symlinks,
and all build/dev configuration files.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
import sys
import zipfile

PLUGIN_ROOT = Path(__file__).resolve().parent
TOP_DIR_NAME = "LinDeckCompanion"
SAFE_DIR_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 _.-]{0,119}$")
CJK_RE = re.compile(r"[\u4e00-\u9fff]")

REQUIRED_RUNTIME_FILES = (
    "plugin.json",
    "package.json",
    "LICENSE",
    "main.py",
    "dist/index.js",
    "py_modules/__init__.py",
    "py_modules/wifi_nmcli.py",
    "py_modules/mod_worker.py",
)

FORBIDDEN_SEGMENTS = frozenset(
    {
        "node_modules",
        "src",
        "tests",
        "__pycache__",
        ".git",
        ".pytest_cache",
        "out",
        "__MACOSX",
        ".DS_Store",
    }
)

FORBIDDEN_TOP_FILES = frozenset(
    {
        "package_plugin.py",
        "rollup.config.js",
        "tsconfig.json",
        "pnpm-lock.yaml",
        ".gitignore",
        "README.md",
    }
)


def _read_json(path: Path) -> dict:
    if not path.is_file() or path.is_symlink():
        raise ValueError(f"Required JSON file missing or symlink: {path}")
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected JSON object in {path}")
    return data


def collect_runtime_files(plugin_root: Path) -> list[tuple[Path, str]]:
    """Collect (abs_path, rel_posix_path) for strictly allowed runtime files."""
    collected: list[tuple[Path, str]] = []

    for rel in ("plugin.json", "package.json", "LICENSE", "main.py"):
        src = plugin_root / rel
        if not src.is_file() or src.is_symlink():
            raise ValueError(f"Missing required runtime file (or symlink): {rel}")
        collected.append((src, rel))

    dist_index = plugin_root / "dist" / "index.js"
    if not dist_index.is_file() or dist_index.is_symlink():
        raise ValueError(
            "Missing compiled frontend dist/index.js — run `pnpm run build` first."
        )
    collected.append((dist_index, "dist/index.js"))

    py_modules_dir = plugin_root / "py_modules"
    if not py_modules_dir.is_dir() or py_modules_dir.is_symlink():
        raise ValueError("Missing py_modules/ directory")
    for item in sorted(py_modules_dir.rglob("*")):
        if item.is_symlink():
            raise ValueError(f"Refusing symlink inside py_modules: {item}")
        rel_parts = item.relative_to(plugin_root).parts
        if any(part in FORBIDDEN_SEGMENTS for part in rel_parts):
            continue
        if item.is_file() and item.suffix == ".py":
            collected.append((item, "/".join(rel_parts)))

    assets_dir = plugin_root / "assets"
    if assets_dir.exists():
        if assets_dir.is_symlink() or not assets_dir.is_dir():
            raise ValueError("assets must be a regular directory, not a symlink")
        for item in sorted(assets_dir.rglob("*")):
            if item.is_symlink():
                raise ValueError(f"Refusing symlink inside assets: {item}")
            rel_parts = item.relative_to(plugin_root).parts
            if any(part in FORBIDDEN_SEGMENTS for part in rel_parts):
                continue
            if item.is_file():
                collected.append((item, "/".join(rel_parts)))

    collected.sort(key=lambda pair: pair[1])
    return collected


def build_plugin_zip(
    plugin_root: Path = PLUGIN_ROOT,
    output_path: Path | None = None,
    output_dir: Path | None = None,
) -> Path:
    plugin_json = _read_json(plugin_root / "plugin.json")
    package_json = _read_json(plugin_root / "package.json")

    version = str(plugin_json.get("version") or "").strip()
    pkg_version = str(package_json.get("version") or "").strip()
    if not version:
        raise ValueError("plugin.json missing non-empty version")
    if version != pkg_version:
        raise ValueError(
            f"Version mismatch: plugin.json={version!r} vs package.json={pkg_version!r}"
        )

    runtime_files = collect_runtime_files(plugin_root)

    if output_path is not None:
        zip_path = output_path
    else:
        dest_dir = output_dir if output_dir is not None else (plugin_root / "out")
        zip_path = dest_dir / f"{TOP_DIR_NAME}-{version}.zip"

    zip_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_zip = zip_path.with_suffix(".zip.tmp")

    try:
        with zipfile.ZipFile(tmp_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            for src_path, rel_posix in runtime_files:
                data = src_path.read_bytes()
                if rel_posix.endswith(".py") and b"\r\n" in data:
                    raise ValueError(
                        f"CRLF line endings detected in Python file: {rel_posix}"
                    )
                arcname = f"{TOP_DIR_NAME}/{rel_posix}"
                info = zipfile.ZipInfo(filename=arcname, date_time=(2026, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                mode = 0o755 if rel_posix == "py_modules/mod_worker.py" else 0o644
                info.external_attr = (stat.S_IFREG | mode) << 16
                zf.writestr(info, data)
        tmp_zip.replace(zip_path)
    finally:
        if tmp_zip.exists():
            tmp_zip.unlink()

    return zip_path


def verify_plugin_zip(zip_path: Path) -> dict[str, object]:
    """Strictly validate packaged Decky v3 plugin zip structure and content invariants."""
    if not zip_path.is_file():
        raise ValueError(f"ZIP file not found: {zip_path}")

    zip_bytes = zip_path.read_bytes()
    if not zip_bytes:
        raise ValueError("ZIP file is empty")
    sha256_hex = hashlib.sha256(zip_bytes).hexdigest()

    with zipfile.ZipFile(zip_path, "r") as zf:
        bad_member = zf.testzip()
        if bad_member is not None:
            raise ValueError(f"Corrupt ZIP entry: {bad_member}")

        infos = zf.infolist()
        if not infos:
            raise ValueError("ZIP contains no entries")

        top_dirs: set[str] = set()
        members: dict[str, zipfile.ZipInfo] = {}

        for info in infos:
            raw_name = info.filename
            if "\\" in raw_name or raw_name.startswith("/") or ".." in raw_name.split("/"):
                raise ValueError(f"Unsafe ZIP member path: {raw_name!r}")

            unix_mode = info.external_attr >> 16
            if stat.S_ISLNK(unix_mode):
                raise ValueError(f"Symlink entry rejected in ZIP: {raw_name!r}")

            parts = [p for p in raw_name.split("/") if p]
            if not parts:
                continue
            if len(parts) == 1 and not info.is_dir():
                raise ValueError(f"Root-level file rejected (must be inside {TOP_DIR_NAME}/): {raw_name!r}")

            top_dirs.add(parts[0])
            if any(part in FORBIDDEN_SEGMENTS for part in parts):
                raise ValueError(f"Forbidden dev/cache path found in ZIP: {raw_name!r}")
            if len(parts) == 2 and parts[1] in FORBIDDEN_TOP_FILES:
                raise ValueError(f"Forbidden dev file found in ZIP: {raw_name!r}")
            if raw_name.endswith(".pyc") or raw_name.endswith(".pyo"):
                raise ValueError(f"Compiled bytecode rejected in ZIP: {raw_name!r}")

            if not info.is_dir():
                rel_under_top = "/".join(parts[1:])
                members[rel_under_top] = info

        if top_dirs != {TOP_DIR_NAME}:
            raise ValueError(
                f"Expected single top-level directory {TOP_DIR_NAME!r}, found {sorted(top_dirs)}"
            )
        if not SAFE_DIR_RE.fullmatch(TOP_DIR_NAME):
            raise ValueError(f"Unsafe top-level dir name: {TOP_DIR_NAME!r}")

        for req in REQUIRED_RUNTIME_FILES:
            if req not in members:
                raise ValueError(f"Missing required runtime entry inside ZIP: {req}")

        plugin_json = json.loads(zf.read(members["plugin.json"]).decode("utf-8"))
        package_json = json.loads(zf.read(members["package.json"]).decode("utf-8"))

        if plugin_json.get("api_version") != 1:
            raise ValueError("plugin.json must specify api_version: 1 for Decky v3")
        if "root" not in (plugin_json.get("flags") or []):
            raise ValueError("plugin.json must include 'root' in flags")
        if not str(plugin_json.get("version") or "").strip():
            raise ValueError("plugin.json missing version")
        if plugin_json.get("version") != package_json.get("version"):
            raise ValueError("plugin.json and package.json versions differ")
        if package_json.get("type") != "module":
            raise ValueError("package.json must declare type: 'module'")
        if package_json.get("license") != "MIT":
            raise ValueError("package.json must declare MIT license")

        # Validate Python files compile cleanly and strictly use LF line endings
        for rel, info in members.items():
            if rel.endswith(".py"):
                raw_py = zf.read(info)
                if b"\r\n" in raw_py:
                    raise ValueError(f"CRLF found in packaged Python file: {rel}")
                compile(raw_py.decode("utf-8"), rel, "exec")

        # Validate dist/index.js is non-empty ESM with native Simplified Chinese UI strings
        dist_js = zf.read(members["dist/index.js"]).decode("utf-8")
        if len(dist_js) < 200 or "export" not in dist_js:
            raise ValueError("dist/index.js does not look like a compiled Decky ESM bundle")
        cjk_chars = set(CJK_RE.findall(dist_js))
        if len(cjk_chars) < 20:
            raise ValueError("dist/index.js missing expected Simplified Chinese UI text")

        return {
            "zip_path": str(zip_path),
            "size_bytes": len(zip_bytes),
            "sha256": sha256_hex,
            "version": plugin_json["version"],
            "name": plugin_json["name"],
            "file_count": len(members),
            "files": sorted(members.keys()),
        }


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Package and verify LinDeck Companion Decky Loader v3 plugin ZIP."
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Explicit output .zip file path (overrides --output-dir).",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=None,
        help="Directory to write LinDeckCompanion-<version>.zip (default: decky-companion/out).",
    )
    parser.add_argument(
        "--verify",
        action="store_true",
        help="Run strict archive integrity and Decky v3 structure verification after packaging.",
    )
    parser.add_argument(
        "--verify-only",
        type=Path,
        default=None,
        help="Verify an existing .zip archive without rebuilding.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        if args.verify_only is not None:
            summary = verify_plugin_zip(args.verify_only)
            print(json.dumps({"ok": True, "verified": True, **summary}, ensure_ascii=False, indent=2))
            return 0

        zip_path = build_plugin_zip(
            plugin_root=PLUGIN_ROOT,
            output_path=args.output,
            output_dir=args.output_dir,
        )
        if args.verify:
            summary = verify_plugin_zip(zip_path)
            print(json.dumps({"ok": True, "verified": True, **summary}, ensure_ascii=False, indent=2))
        else:
            sha256_hex = hashlib.sha256(zip_path.read_bytes()).hexdigest()
            print(
                json.dumps(
                    {
                        "ok": True,
                        "verified": False,
                        "zip_path": str(zip_path),
                        "size_bytes": zip_path.stat().st_size,
                        "sha256": sha256_hex,
                    },
                    ensure_ascii=False,
                    indent=2,
                )
            )
        return 0
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
