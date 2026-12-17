"""Decky RPC for a read-only map, local collection progress and a click-through HUD."""
from __future__ import annotations

import asyncio
import base64
from functools import lru_cache
import json
import math
import os
from pathlib import Path
import re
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


def _read(url: str, limit: int) -> bytes:
    req = Request(url, headers={"Referer": "https://act.mihoyo.com/", "User-Agent": "LinDeckGenshinRoutes/0.1"})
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


def _region(meta, x, y, span):
    if not all(type(n) in (int, float) and math.isfinite(n) for n in (x, y, span)):
        raise ValueError("地图坐标无效")
    if not 40 <= span <= 1024 or abs(x) > 30000 or abs(y) > 30000:
        raise ValueError("地图范围无效")
    version, ox, oy, width, height = meta
    # Maximum four public 256 px tiles, regardless of zoom or user input.
    level = max(0, math.ceil(math.log2(span / 256)))
    side = 256 * (2 ** level)
    left, top = x + ox - span / 2, y + oy - span / 2
    if left < 0 or top < 0 or left + span > width or top + span > height:
        raise ValueError("目标超出提瓦特地图")
    for tx in range(math.floor(left / side), math.ceil((left + span) / side)):
        for ty in range(math.floor(top / side), math.ceil((top + span) / side)):
            suffix = f"N{level}" if level else "P0"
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


def _save(path: Path, data):
    encoded = json.dumps(data, allow_nan=False, separators=(",", ":")).encode()
    if not isinstance(data, dict) or len(encoded) > 32768:
        raise ValueError("进度数据无效")
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    f = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    tmp = Path(f.name)
    try:
        with f:
            f.write(encoded)
            f.flush()
            os.fsync(f.fileno())
        tmp.replace(path)
    finally:
        tmp.unlink(missing_ok=True)


class Plugin:
    async def _main(self):
        self._path = Path(decky.DECKY_PLUGIN_SETTINGS_DIR) / "progress.json"
        self._lock = asyncio.Lock()
        self._maps = asyncio.Semaphore(2)
        self._child = None
        self._last_seen = 0
        self._guard = asyncio.create_task(self._watch())

    async def get_progress(self):
        try:
            if self._path.is_symlink() or self._path.stat().st_size > 32768:
                raise ValueError("请检查本地进度文件")
            data = json.loads(self._path.read_text(encoding="utf-8"))
            if not isinstance(data, dict):
                raise ValueError("请检查本地进度格式")
            return data
        except FileNotFoundError:
            return {}

    async def save_progress(self, state):
        await asyncio.to_thread(_save, self._path, state)

    async def map_tiles(self, x, y, span):
        async with self._maps:
            try:
                meta = await asyncio.to_thread(_geometry)
                parts = list(_region(meta, x, y, span))
                blobs = await asyncio.gather(*(asyncio.to_thread(_tile, p[0]) for p in parts))
                return [dict(x=p[1], y=p[2], side=p[3], webp=b) for p, b in zip(parts, blobs)]
            except (OSError, ValueError, KeyError, TypeError):
                return []  # the offline route remains usable

    async def _stop(self):
        child, self._child = self._child, None
        if child is not None and child.returncode is None:
            child.stdin.close()
            try:
                await asyncio.wait_for(child.wait(), 1.0)
            except asyncio.TimeoutError:
                if child.returncode is None:
                    child.kill()
                await child.wait()

    async def _watch(self):
        # Clean up even if Steam's UI reloads without dispatching onDismount.
        while True:
            await asyncio.sleep(4)
            async with self._lock:
                if self._child and asyncio.get_running_loop().time() - self._last_seen > 18:
                    await self._stop()

    async def heartbeat(self):
        self._last_seen = asyncio.get_running_loop().time()
        return bool(self._child and self._child.returncode is None)

    async def hide_overlay(self):
        async with self._lock:
            await self._stop()

    async def show_overlay(self, png, position, size, opacity):
        async with self._lock:
            try:
                if os.geteuid() == 0:
                    raise ValueError("请使用无 root 权限的插件安装方式")
                frame = _frame(png, position, size, opacity)
                if not self._child or self._child.returncode is not None:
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
                if not result.get("ok"):
                    await self._stop()
                self._last_seen = asyncio.get_running_loop().time()
                return result
            except (OSError, ValueError, RuntimeError, asyncio.TimeoutError) as exc:
                await self._stop()
                return {"ok": False, "error": str(exc) or "浮窗响应超时，请重试"}

    async def _unload(self):
        self._guard.cancel()
        await asyncio.gather(self._guard, return_exceptions=True)
        await self.hide_overlay()
