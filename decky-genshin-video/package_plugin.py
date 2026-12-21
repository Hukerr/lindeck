"""Package and verify the independent LinDeck Genshin video plugin."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import stat
from tempfile import NamedTemporaryFile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent
DIRECTORY = "LinDeckGenshinVideo"
FILES = ("plugin.json", "package.json", "LICENSE", "main.py", "dist/index.js")


def verify_plugin_zip(path):
    with ZipFile(path) as archive:
        expected = [f"{DIRECTORY}/{name}" for name in FILES]
        if sorted(archive.namelist()) != sorted(expected):
            raise ValueError("Unexpected entries in the plugin ZIP")
        for info in archive.infolist():
            if not stat.S_ISREG(info.external_attr >> 16) or not 0 < info.file_size < 8 * 1024 * 1024:
                raise ValueError(f"Invalid ZIP entry {info.filename}")
        files = {name: archive.read(f"{DIRECTORY}/{name}") for name in FILES}
    plugin = json.loads(files["plugin.json"])
    package = json.loads(files["package.json"])
    version = plugin["version"]
    if (not re.fullmatch(r"\d+\.\d+\.\d+", version) or version != package["version"]
            or plugin["name"] != "原神视频跟跑助手" or plugin["flags"] != [] or plugin["api_version"] != 1
            or package["name"] != "lindeck-genshin-video" or package["type"] != "module"):
        raise ValueError("Unexpected plugin metadata")
    compile(files["main.py"], "main.py", "exec")
    bundle = files["dist/index.js"]
    if not all(marker in bundle for marker in (
            b"export", b"LinDeckGenshinVideoOverlay", b"player.bilibili.com/player.html",
            b"passport.bilibili.com/login", b"videoHeight")):
        raise ValueError("Run pnpm run build before packaging")
    return {"name": plugin["name"], "version": version, "files": list(FILES),
            "sha256": sha256(path.read_bytes()).hexdigest(), "size_bytes": path.stat().st_size}


def build_plugin_zip():
    out = ROOT / "out"
    for path in (ROOT / "dist", out, *(ROOT / name for name in FILES)):
        if path.is_symlink() or (hasattr(path, "is_junction") and path.is_junction()):
            raise ValueError(f"Linked file or directory {path}")
    out.mkdir(exist_ok=True)
    with NamedTemporaryFile(dir=out, delete=False) as tmp:
        staged = Path(tmp.name)
    try:
        with ZipFile(staged, "w") as archive:
            for name in FILES:
                info = ZipInfo(f"{DIRECTORY}/{name}")
                info.create_system = 3
                info.external_attr = (stat.S_IFREG | 0o644) << 16
                data = (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
                archive.writestr(info, data, compress_type=ZIP_DEFLATED, compresslevel=9)
        version = verify_plugin_zip(staged)["version"]
        dest = out / f"{DIRECTORY}-{version}.zip"
        staged.replace(dest)
        return dest
    finally:
        staged.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true", help="Verification is always enabled")
    parser.add_argument("--verify-only", type=Path, help="Verify a previously built ZIP")
    path = parser.parse_args().verify_only or build_plugin_zip()
    print(json.dumps({"zip_path": str(path), **verify_plugin_zip(path)}, indent=2))
