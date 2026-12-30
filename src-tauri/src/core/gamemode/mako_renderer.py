"""LinDeck bridge to the installer bundled in the verified MAKO Decky release.

Runs as the desktop user with python3 -I -B. The only privileged operation is
the separate LinDeck Decky helper's normal plugin directory replacement.
"""
import asyncio
import hashlib
import json
import logging
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import sys
import types
import zipfile


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(stream):
    h = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        h.update(chunk)
    return h.hexdigest()


def extract(archive, target, expected, version):
    with archive.open("rb") as stream:
        require(digest(stream) == expected, "MAKO ZIP 校验值已改变")
        with zipfile.ZipFile(stream) as z:
            entries = z.infolist()
            require(len(entries) <= 20000 and sum(i.file_size for i in entries) <= 512 * 1024**2,
                    "MAKO 压缩包超出解压限制")
            for info in entries:
                name = info.filename
                path = PurePosixPath(name)
                mode = info.external_attr >> 16
                require(path.parts and path.parts[0] == "Mako" and ".." not in path.parts
                        and "\\" not in name and ":" not in name
                        and stat.S_IFMT(mode) in (0, stat.S_IFREG, stat.S_IFDIR),
                        "MAKO 压缩包路径或文件类型异常")
                out = target.joinpath(*path.parts)
                if info.is_dir():
                    out.mkdir(parents=True, exist_ok=True)
                    continue
                out.parent.mkdir(parents=True, exist_ok=True)
                with z.open(info) as src, out.open("xb") as dst:
                    shutil.copyfileobj(src, dst, 128 * 1024)
                out.chmod(0o755 if mode & 0o111 else 0o644)
    root = target / "Mako"
    manifest = json.loads((root / "plugin.json").read_text(encoding="utf-8"))
    package = json.loads((root / "package.json").read_text(encoding="utf-8"))
    require(manifest.get("name") == "MAKO - Frame Generation" and not manifest.get("flags")
            and package.get("name") == "mako-plugin" and package.get("version") == version,
            "MAKO 插件名称、权限或版本不匹配")
    for name in ("main.py", "dist/index.js", "py_modules/mako_plugin/installation.py"):
        require((root / name).is_file(), f"MAKO 官方包缺少 {name}")
    # Published ZIPs use remote_binary even though the archive is present in bin/.
    included = package.get("bundled_renderer")
    remotes = package.get("remote_binary")
    if included is not None:
        require(remotes is None, "MAKO 渲染器元数据有冲突")
        engine = included
    else:
        require(isinstance(remotes, list) and len(remotes) == 1, "缺少唯一的配套渲染器")
        engine = remotes[0]
    name = engine["name"]
    require(name and Path(name).name == name and name.endswith(".tar.xz")
            and "x86_64" in engine.get("host_architectures", ["x86_64"]),
            "此 MAKO 渲染器不适用于 x86_64")
    with (root / "bin" / name).open("rb") as payload:
        require(digest(payload) == engine["sha256hash"].lower(), "随包渲染器 SHA-256 校验失败")
    return root


def renderer(root, action):
    # Only the isolated, freshly checked archive may provide executable modules.
    # No imports from ~/homebrew/plugins, the current directory or user site.
    decky = types.ModuleType("decky")
    decky.DECKY_USER_HOME = str(Path.home())
    decky.DECKY_PLUGIN_DIR = str(root)
    decky.logger = logging.getLogger("MAKO")
    sys.modules["decky"] = decky
    sys.path.insert(0, str(root / "py_modules"))
    from mako_plugin.installation import InstallationService
    from mako_plugin.flatpak_service import FlatpakService
    if action == "remove":
        from mako_plugin.plugin import Plugin
        result = asyncio.run(Plugin().uninstall_mako())
        require(result.get("success"), result.get("error") or "渲染器卸载失败")
        return
    service = InstallationService()
    if action == "prepare":
        # Reject incompatible API changes before replacing the panel.
        require(callable(service.install) and callable(service.check_installation)
                and callable(FlatpakService.refresh_installed_extensions), "请在 MAKO 面板安装渲染器")
        return
    result = service.install()
    require(result.get("success"), result.get("error") or "渲染器安装失败")
    check = service.check_installation()
    require(check.get("installed") and check.get("engine_update_required") is False,
            "渲染器文件未通过官方检查，请打开 MAKO 面板修复")
    try:
        flatpak = FlatpakService()
        if flatpak.check_flatpak_available() and not flatpak.refresh_installed_extensions().get("success"):
            print("请在 MAKO 的 Flatpak 设置中刷新已有扩展。")
    except Exception:
        print("已有 Flatpak 扩展需要在 MAKO 设置中单独检查。")


def verify_payload(archive, home, expected):
    """Read data only. Never import Python from an already installed plugin."""
    import tarfile

    def regular(path):
        meta = path.lstat()
        require(stat.S_ISREG(meta.st_mode) and 0 < meta.st_size <= 512 * 1024**2,
                "渲染器文件为空或类型错误")
        stamps[str(path)] = [meta.st_dev, meta.st_ino, meta.st_size, meta.st_ctime_ns]

    stamps = {}
    regular(archive)
    with tarfile.open(archive, "r|xz") as tar:
        for member in tar:
            if member.name.removeprefix("./") == "MAKO-Renderer-install-manifest.txt":
                require(member.isfile() and 0 < member.size <= 1024**2, "渲染器清单异常")
                manifest = tar.extractfile(member).read()
                break
        else:
            raise ValueError("缺少渲染器清单")
    require(hashlib.sha256(manifest).hexdigest() == expected, "渲染器清单与插件不一致")

    base = home / ".local/share/mako-render"
    launcher = home / ".local/bin/mako-run"
    regular(launcher)
    require(os.access(launcher, os.X_OK), "启动脚本无法执行")
    layers = {}
    for line in manifest.decode("utf-8").splitlines():
        checksum, _, name = line.partition("  ")
        name = name.removeprefix("./")
        require(len(checksum) == 64 and name and ".." not in PurePosixPath(name).parts
                and not name.startswith("/"), "渲染器清单路径异常")
        if name.startswith(("lib/", "lib32/", "share/mako-render/vkbasalt-shaders/")) or name == "bin/mako-vrr-lease":
            path = base / name.removeprefix("share/mako-render/")
            regular(path)
            with path.open("rb") as stream:
                require(digest(stream) == checksum.lower(), "渲染器文件已改变")
            if name in ("lib/libmako-render.so", "lib32/libmako-render.so"):
                layers[".x86" if name.startswith("lib32/") else ""] = path
            if name == "lib/mako-fg/mako-fg-host":
                require(os.access(path, os.X_OK), "补帧程序无法执行")
        elif name.startswith("share/mako-render/vulkan/"):
            # The installer rewrites layer paths, so archive hashes no longer apply.
            regular(base / name.removeprefix("share/mako-render/"))
    require("" in layers, "缺少 64 位渲染器")
    for suffix, library in layers.items():
        name = f"VkLayer_MAKO_render{suffix}.json"
        for folder in (base / "vulkan", home / ".local/share/vulkan"):
            path = folder / "implicit_layer.d" / name
            regular(path)
            layer = json.loads(path.read_text(encoding="utf-8"))["layer"]
            require((path.parent / layer["library_path"]).resolve() == library.resolve(),
                    "Vulkan 图层与渲染库不匹配")
    print(json.dumps(stamps))


def main(action, source, folder, expected, *args):
    require(os.geteuid() != 0, "请使用桌面普通用户管理 MAKO")
    if action == "verify":
        verify_payload(Path(source), Path(folder), expected)
        return
    require(action in ("prepare", "install", "remove") and len(args) == 1, "MAKO 操作无效")
    verified_root = extract(Path(source), Path(folder), expected, args[0])
    renderer(verified_root, action)


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except Exception as exc:
        sys.exit(str(exc)[:600])
