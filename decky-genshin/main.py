"""Decky RPC for a read-only map, local collection progress and a click-through HUD."""
from __future__ import annotations

import asyncio
import base64
from contextlib import contextmanager
from functools import lru_cache
import json
import math
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from urllib.request import Request, urlopen

try:
    import decky
except ImportError:  # unit tests outside SteamOS
    decky = None

ROOT = Path(decky.DECKY_PLUGIN_DIR) if decky else Path(__file__).resolve().parent
INFO = "https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v3/map/info?map_id=2&app_sn=ys_obc&lang=zh-cn"
TILES = "https://act-webstatic.mihoyo.com/ys-map-op/map/2"
POSITIONS = ("right", "center", "left")
SIZES = ("small", "large")
PROGRESS_LIMIT = 512 * 1024
MAX_OVERVIEW_LEVEL = 4  # Teyvat detail_v2.min_zoom=-4. N5/N6 are not served.


def _read(url: str, limit: int) -> bytes:
    req = Request(url, headers={"Referer": "https://act.mihoyo.com/", "User-Agent": "LinDeckGenshinRoutes/0.3"})
    with urlopen(req, timeout=4) as response:
        data = response.read(limit + 1)
    if len(data) > limit:
        raise ValueError("地图响应过大")
    return data


@lru_cache(maxsize=1)
def _geometry():
    info = json.loads(_read(INFO, 512 * 1024))["data"]["info"]["detail_v2"]
    version = info["map_version"]
    ox, oy = info["origin"]
    width, height = info["total_size"]
    if not re.fullmatch("[0-9a-fA-F]{32}", version) or not all(
        type(i) is int and 0 < i < 100000 for i in (ox, oy, width, height)
    ):
        raise ValueError("地图版本或坐标格式不受支持")
    return version, ox, oy, width, height


def _axis(start, span, extent, side):
    lo = max(0, math.floor(start / side))
    hi = min(math.ceil(extent / side), math.ceil((start + span) / side))
    # At the coarsest available level a very wide view may need more than
    # three tiles. Keep the central strip in its original projection.
    if hi - lo > 3:
        lo = min(max(lo, math.floor((start + span / 2) / side) - 1), hi - 3)
        hi = lo + 3
    return range(lo, hi)


def _region(meta, x, y, span, detail=False, *, overview=False):
    if not all(type(n) is int or (type(n) is float and math.isfinite(n)) for n in (x, y, span)):
        raise ValueError("地图坐标无效")
    if not 40 <= span <= (32768 if overview else 1024) or abs(x) > 30000 or abs(y) > 30000:
        raise ValueError("地图范围无效")
    version, ox, oy, width, height = meta
    # At most 2×2 tiles for the HUD or 3×3 for local registration and overviews.
    resolution = 512 if overview or detail is True else 256
    level = min(MAX_OVERVIEW_LEVEL, max(0, math.ceil(math.log2(span / resolution))))
    side = 256 * (2 ** level)
    left, top = x + ox - span / 2, y + oy - span / 2
    if not overview and (left < 0 or top < 0 or left + span > width or top + span > height):
        raise ValueError("目标超出提瓦特地图")
    suffix = f"N{level}" if level else "P0"
    for tx in _axis(left, span, width, side):
        for ty in _axis(top, span, height, side):
            yield (f"{TILES}/{version}/{tx}_{ty}_{suffix}.webp",
                   (tx * side - left) / span, (ty * side - top) / span, side / span)


@lru_cache(maxsize=36)
def _tile(url):
    buf = _read(url, 320 * 1024)
    if buf[:4] != b"RIFF" or buf[8:12] != b"WEBP":
        raise ValueError("地图图片不可用")
    return base64.b64encode(buf).decode("ascii")


def _frame(png, position, size, opacity):
    if position not in POSITIONS or size not in SIZES or type(opacity) not in (float, int) or not 0.5 <= opacity <= 1:
        raise ValueError("无效的浮窗选项")
    if not isinstance(png, str) or not 32 <= len(png) <= 650000:
        raise ValueError("浮窗图片大小异常")
    raw = base64.b64decode(png, validate=True)
    if raw[:8] != b"\x89PNG\r\n\x1a\n" or raw[12:24] != b"IHDR\x00\x00\x02\x58\x00\x00\x00\xf8":
        raise ValueError("浮窗图片必须为 600×248 PNG")
    return json.dumps(dict(png=png, position=position, size=size, opacity=opacity)).encode() + b"\n"


def _crop_command(crop):
    if not isinstance(crop, dict) or set(crop) != {"x", "y", "width", "height", "size"}:
        raise ValueError("请指定左上角小地图取景框")
    x, y, w, h = (crop[name] for name in ("x", "y", "width", "height"))
    if not (type(crop["size"]) is int and crop["size"] == 160
            and all(type(n) in (int, float) and 0 <= n <= 1 for n in (x, y, w, h))
            and 0.03 <= w <= 0.35 and 0.03 <= h <= 0.40
            and x + w <= 0.45 and y + h <= 0.48):
        raise ValueError("小地图取景框超出允许范围")
    return json.dumps(crop, allow_nan=False).encode() + b"\n"


def _capture_reply(line):
    if not line:
        raise RuntimeError("小地图取帧服务已退出，请重试")
    data = json.loads(line)
    if not isinstance(data, dict) or data.get("ok") is not True:
        error = data.get("error") if isinstance(data, dict) else None
        raise RuntimeError(error[:180] if isinstance(error, str) else "小地图取帧失败")
    w, h, rgb = data.get("screen_width"), data.get("screen_height"), data.get("rgb")
    if not (data.get("width") == data.get("height") == 160
            and type(w) is int and type(h) is int and 320 <= w <= 8192 and 240 <= h <= 8192
            and isinstance(rgb, str) and re.fullmatch(r"[A-Za-z0-9+/]{102400}", rgb)):
        raise ValueError("小地图帧格式异常")
    return dict(ok=True, width=160, height=160, screen_width=w, screen_height=h, rgb=rgb)


async def _close_worker(child, timeout):
    if child is None or child.returncode is not None:
        return
    child.stdin.close()
    try:
        await asyncio.wait_for(child.wait(), timeout)
    except (asyncio.TimeoutError, asyncio.CancelledError) as exc:
        if child.returncode is None:
            try:
                child.kill()
            except ProcessLookupError:
                pass
        await child.wait()
        if isinstance(exc, asyncio.CancelledError):
            raise


@contextmanager
def _progress_path(path: Path, create=False):
    """Pin the Decky settings directory while reading or replacing progress.json."""
    if not path.is_absolute() or ".." in path.parts:
        raise ValueError("本地进度目录无效")
    fd = None
    try:
        if sys.platform.startswith("linux"):
            flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY
            fd = os.open(path.anchor, flags)
            for part in path.parent.parts[1:]:
                try:
                    child = os.open(part, flags, dir_fd=fd)
                except FileNotFoundError:
                    if not create:
                        raise
                    os.mkdir(part, 0o700, dir_fd=fd)
                    child = os.open(part, flags, dir_fd=fd)
                os.close(fd)
                fd = child
            path = Path(f"/proc/self/fd/{fd}") / path.name
        else:
            for directory in reversed(path.parents):
                if directory.is_symlink() or (hasattr(directory, "is_junction") and directory.is_junction()):
                    raise ValueError("进度目录不能使用链接")
            if create:
                path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        try:
            info = path.lstat()
        except FileNotFoundError:
            if not create:
                raise
        else:
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size > PROGRESS_LIMIT:
                raise ValueError("请检查本地进度文件的类型、链接数或大小")
        yield path
    finally:
        if fd is not None:
            os.close(fd)


def _load(path: Path):
    with _progress_path(path) as target:
        fd = os.open(target, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0))
        with os.fdopen(fd, "rb") as stream:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                raise ValueError("进度文件不能使用链接")
            raw = stream.read(PROGRESS_LIMIT + 1)
    if len(raw) > PROGRESS_LIMIT:
        raise ValueError("本地进度文件过大")
    data = json.loads(raw)
    if not isinstance(data, dict):
        raise ValueError("请检查本地进度格式")
    return data


def _save(path: Path, data):
    encoded = json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()
    if not isinstance(data, dict) or len(encoded) > PROGRESS_LIMIT:
        raise ValueError("进度数据无效或超过 512 KiB")
    with _progress_path(path, create=True) as target:
        f = tempfile.NamedTemporaryFile(dir=target.parent, delete=False)
        tmp = Path(f.name)
        try:
            with f:
                f.write(encoded)
                f.flush()
                os.fsync(f.fileno())
            tmp.replace(target)
        finally:
            tmp.unlink(missing_ok=True)


class Plugin:
    async def _main(self):
        self._path = Path(decky.DECKY_PLUGIN_SETTINGS_DIR) / "progress.json"
        self._lock = asyncio.Lock()
        self._capture_lock = asyncio.Lock()
        self._capture = None
        self._capture_epoch = 0
        self._visible = False
        self._hiding = False
        self._unloading = False
        self._maps = asyncio.Semaphore(2)
        self._child = None
        self._last_seen = 0
        self._guard = asyncio.create_task(self._watch())

    async def get_progress(self):
        try:
            return await asyncio.to_thread(_load, self._path)
        except FileNotFoundError:
            return {}

    async def save_progress(self, state):
        await asyncio.to_thread(_save, self._path, state)

    async def map_tiles(self, x, y, span, detail=False):
        async with self._maps:
            try:
                meta = await asyncio.to_thread(_geometry)
                parts = list(_region(meta, x, y, span, detail))
                blobs = await asyncio.gather(*(asyncio.to_thread(_tile, p[0]) for p in parts))
                return [dict(x=p[1], y=p[2], side=p[3], webp=b) for p, b in zip(parts, blobs)]
            except (OSError, ValueError, KeyError, TypeError):
                return []  # the offline route remains usable

    async def overview_tiles(self, x, y, span):
        """Best-effort basemap: retain good tiles even at a map edge or CDN gap."""
        async with self._maps:
            try:
                meta = await asyncio.to_thread(_geometry)
                parts = list(_region(meta, x, y, span, overview=True))
                blobs = await asyncio.gather(
                    *(asyncio.to_thread(_tile, p[0]) for p in parts), return_exceptions=True
                )
                return [dict(x=p[1], y=p[2], side=p[3], webp=b)
                        for p, b in zip(parts, blobs) if isinstance(b, str)]
            except (OSError, ValueError, KeyError, TypeError):
                return []

    def _overlay_active(self):
        return (self._visible and not self._hiding and not self._unloading
                and self._child is not None and self._child.returncode is None)

    async def stop_capture(self):
        # Never wait for the reader lock. Closing the pipe interrupts a pending pull.
        self._capture_epoch += 1
        child, self._capture = self._capture, None
        await _close_worker(child, 0.35)

    async def capture_minimap(self, crop):
        # Do not queue old camera positions behind a delayed frame.
        if self._capture_lock.locked():
            return {"ok": False, "error": "正在读取上一帧小地图"}
        async with self._capture_lock:
            epoch = self._capture_epoch
            try:
                if not self._overlay_active():
                    raise RuntimeError("请先在游戏中打开悬浮路线")
                if os.geteuid() == 0:
                    raise RuntimeError("小地图定位不能以 root 身份运行")
                request = _crop_command(crop)
                child = self._capture
                if child is None or child.returncode is not None:
                    env = {k: os.environ[k] for k in ("HOME", "LANG") if k in os.environ}
                    env.update(PATH="/usr/bin:/bin", XDG_RUNTIME_DIR=f"/run/user/{os.geteuid()}")
                    child = await asyncio.wait_for(asyncio.create_subprocess_exec(
                        "/usr/bin/python3", "-I", str(ROOT / "capture.py"),
                        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                        stderr=asyncio.subprocess.DEVNULL, env=env, limit=512 * 1024,
                    ), 2.0)
                    # Hide/stop may have arrived during spawn. The worker only opens
                    # PipeWire on its first request, so close it without sending one.
                    if epoch != self._capture_epoch or not self._overlay_active():
                        await _close_worker(child, 0.35)
                        raise RuntimeError("小地图定位已关闭")
                    self._capture = child
                child.stdin.write(request)
                await asyncio.wait_for(child.stdin.drain(), 1.0)
                reply = await asyncio.wait_for(child.stdout.readline(), 5.0)
                if epoch != self._capture_epoch or not self._overlay_active():
                    raise RuntimeError("小地图定位已关闭")
                return _capture_reply(reply)
            except asyncio.CancelledError:
                await self.stop_capture()
                raise
            except (OSError, ValueError, RuntimeError, asyncio.TimeoutError) as exc:
                if epoch == self._capture_epoch:
                    await self.stop_capture()
                return {"ok": False, "error": str(exc) or "小地图取帧超时，请重试"}

    async def _stop(self):
        self._visible = False
        child, self._child = self._child, None
        await asyncio.gather(self.stop_capture(), _close_worker(child, 1.0))

    async def _watch(self):
        # Clean up even if Steam's UI reloads without dispatching onDismount.
        while True:
            await asyncio.sleep(4)
            async with self._lock:
                if self._child and (self._child.returncode is not None
                                    or asyncio.get_running_loop().time() - self._last_seen > 18):
                    await self._stop()

    async def heartbeat(self):
        self._last_seen = asyncio.get_running_loop().time()
        return bool(self._child and self._child.returncode is None)

    async def hide_overlay(self):
        self._hiding = True
        try:
            if self._lock.locked():
                await self.stop_capture()
            async with self._lock:
                await self._stop()
        finally:
            self._hiding = False

    async def show_overlay(self, png, position, size, opacity):
        async with self._lock:
            try:
                if self._hiding or self._unloading:
                    return {"ok": False, "error": "浮窗正在关闭"}
                if os.geteuid() == 0:
                    raise ValueError("请使用无 root 权限的插件安装方式")
                frame = _frame(png, position, size, opacity)
                if not self._child or self._child.returncode is not None:
                    self._visible = False
                    if self._capture:
                        await self.stop_capture()
                    env = {k: os.environ[k] for k in (
                        "HOME", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "LANG"
                    ) if k in os.environ}
                    env.update(PATH="/usr/bin:/bin", PYTHONUTF8="1")
                    self._child = await asyncio.create_subprocess_exec(
                        "/usr/bin/python3", "-I", str(ROOT / "overlay.py"),
                        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                        stderr=asyncio.subprocess.DEVNULL, env=env,
                    )
                self._child.stdin.write(frame)
                await asyncio.wait_for(self._child.stdin.drain(), 3)
                reply = await asyncio.wait_for(self._child.stdout.readline(), 4)
                if not reply:
                    raise RuntimeError("浮窗已退出，请确认处于游戏模式并关闭冲突的叠加层")
                result = json.loads(reply)
                self._visible = result.get("ok") is True
                if not self._visible:
                    await self._stop()
                self._last_seen = asyncio.get_running_loop().time()
                return result
            except (OSError, ValueError, RuntimeError, asyncio.TimeoutError) as exc:
                await self._stop()
                return {"ok": False, "error": str(exc) or "浮窗响应超时，请重试"}

    async def _unload(self):
        self._unloading = True
        self._guard.cancel()
        await asyncio.gather(self._guard, return_exceptions=True)
        await self.hide_overlay()
