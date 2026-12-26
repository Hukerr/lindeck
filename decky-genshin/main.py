"""Decky RPC for a read-only map, local collection progress and a click-through HUD."""
from __future__ import annotations

import asyncio
import base64
from collections import OrderedDict
from contextlib import contextmanager
from functools import lru_cache
from hashlib import sha256
from http.client import HTTPException
import json
import math
import os
from pathlib import Path
import re
import ssl
import stat
import sys
import tempfile
import threading
import time
from urllib.request import Request, urlopen

try:
    import decky
except ImportError:  # unit tests outside SteamOS
    decky = None

ROOT = Path(decky.DECKY_PLUGIN_DIR) if decky else Path(__file__).resolve().parent
INFO = "https://waf-api-takumi.mihoyo.com/common/map_user/ys_obc/v3/map/info?map_id=2&app_sn=ys_obc&lang=zh-cn"
TILES = "https://act-webstatic.mihoyo.com/ys-map-op/map/2"
TILES_BY_MAP = {
    2: TILES,
    7: "https://act-webstatic.mihoyo.com/ys-map-op/map/7",
    9: "https://act-webstatic.mihoyo.com/ys-map-op/map/9",
    34: "https://act-webstatic.mihoyo.com/ys-map-op/map/34",
    36: "https://act-webstatic.mihoyo.com/ys-map-op/map/36",
    37: "https://act-webstatic.mihoyo.com/ys-map-op/map/37",
    40: "https://act-webstatic.mihoyo.com/ys-map-op/map/40",
}
POSITIONS = ("right", "center", "left")
SIZES = ("small", "large")
# 6,060 reminders plus independent cursors, review notes and checkpoints
# can exceed the former 512 KiB ceiling. Only route saves use this limit.
PROGRESS_LIMIT = 1024 * 1024
MAX_OVERVIEW_LEVEL = 4  # Teyvat detail_v2.min_zoom=-4. N5/N6 are not served.
TILE_LIMIT = 320 * 1024
CACHE_LIMIT = 32 * 1024 * 1024
CACHE_ITEMS = 512
META_TTL = 6 * 60 * 60
# Same public map snapshot as src/atlas.json. A cold start can fetch its
# versioned tiles even if only the metadata endpoint is unavailable.
ATLAS_META = ("bd70cde160dbd523926208d9fa8961a1", 24207, 16411, 36864, 32768)
# Map 7 metadata was checked against the public v3 map/info response and the
# downloaded official-tile snapshot. It has its own origin, projection and cache.
ENKANOMIYA_META = ("2d0a83cf40ca8f5a2ef0b1a5199fc407", 1849, 1779, 4096, 4096)
CHASM_META = ("96733f1194aed673f3cdafee4f56b2d2", 2016, 1956, 4096, 4096)
SEA_META = ("9af6a4747bab91f96c598f8e8a9b7ce5", 2144, 2140, 4096, 4096)
MOUNTAIN_META = ("bb19ccbed47e8d9dca730050219d0b90", 2200, 1823, 4096, 4096)
TEMPLE_META = ("03b79379a7f32cee23e5fed9e6a41e38", 1515, 1416, 3072, 3072)
MOON_META = ("ddd32df1233f47e4f6dd5bbf7294112f", 2617, 4155, 10240, 8192)
MAP_META = {2: ATLAS_META, 7: ENKANOMIYA_META, 9: CHASM_META, 34: SEA_META,
            36: MOUNTAIN_META, 37: TEMPLE_META, 40: MOON_META}
MAP_ERRORS = (OSError, HTTPException, ValueError, KeyError, TypeError, RecursionError)


@lru_cache(maxsize=1)
def _map_ssl_context():
    # Decky's bundled OpenSSL can default to /usr/lib/ssl while SteamOS
    # installs its roots under /etc/ssl. Keep platform trust and add the
    # same CA bundle Decky uses for its own downloads.
    context = ssl.create_default_context()
    try:
        import certifi
        context.load_verify_locations(cafile=certifi.where())
    except (ImportError, OSError):
        if sys.platform.startswith("linux"):
            for path in ("/etc/ssl/certs/ca-certificates.crt", "/etc/ssl/cert.pem"):
                try:
                    context.load_verify_locations(cafile=path)
                    break
                except OSError:
                    continue
    return context


def _read(url: str, limit: int) -> bytes:
    req = Request(url, headers={"Referer": "https://act.mihoyo.com/", "User-Agent": "LinDeckGenshinRoutes/0.18.1"})
    with urlopen(req, timeout=4, context=_map_ssl_context()) as response:
        data = response.read(limit + 1)
    if len(data) > limit:
        raise ValueError("地图响应过大")
    return data


def _checked_meta(version, ox, oy, width, height):
    if not isinstance(version, str) or not re.fullmatch("[0-9a-fA-F]{32}", version) or not all(
        type(i) is int and 0 < i < 100000 for i in (ox, oy, width, height)
    ):
        raise ValueError("地图版本或坐标格式不受支持")
    return version, ox, oy, width, height


def _geometry(map_id=2):
    if map_id != 2 and map_id in MAP_META:
        return MAP_META[map_id]
    if map_id != 2:
        raise ValueError("地图 ID 不受支持")
    info = json.loads(_read(INFO, 512 * 1024))["data"]["info"]["detail_v2"]
    ox, oy = info["origin"]
    width, height = info["total_size"]
    return _checked_meta(info["map_version"], ox, oy, width, height)


def _axis(start, span, extent, side):
    lo = max(0, math.floor(start / side))
    hi = min(math.ceil(extent / side), math.ceil((start + span) / side))
    # At the coarsest available level a very wide view may need more than
    # three tiles. Keep the central strip in its original projection.
    if hi - lo > 3:
        lo = min(max(lo, math.floor((start + span / 2) / side) - 1), hi - 3)
        hi = lo + 3
    return range(lo, hi)


def _region(meta, x, y, span, detail=False, *, overview=False, map_id=2):
    if map_id not in TILES_BY_MAP:
        raise ValueError("地图 ID 不受支持")
    if not all(type(n) is int or (type(n) is float and math.isfinite(n)) for n in (x, y, span)):
        raise ValueError("地图坐标无效")
    if not 40 <= span <= (32768 if overview else 1024) or abs(x) > 30000 or abs(y) > 30000:
        raise ValueError("地图范围无效")
    version, ox, oy, width, height = meta
    # At most 2×2 tiles for the HUD or 3×3 for local registration and overviews.
    resolution = 512 if overview or detail is True else 256
    level = min({37: 2, 40: 3}.get(map_id, MAX_OVERVIEW_LEVEL), max(0, math.ceil(math.log2(span / resolution))))
    side = 256 * (2 ** level)
    left, top = x + ox - span / 2, y + oy - span / 2
    if not overview and (left < 0 or top < 0 or left + span > width or top + span > height):
        raise ValueError("目标超出提瓦特地图")
    suffix = f"N{level}" if level else "P0"
    for tx in _axis(left, span, width, side):
        for ty in _axis(top, span, height, side):
            yield (f"{TILES_BY_MAP[map_id]}/{version}/{tx}_{ty}_{suffix}.webp",
                   (tx * side - left) / span, (ty * side - top) / span, side / span)


def _valid_webp(buf):
    return (20 <= len(buf) <= TILE_LIMIT and buf[:4] == b"RIFF" and
            int.from_bytes(buf[4:8], "little") == len(buf) - 8 and
            buf[8:12] == b"WEBP" and buf[12:16] in (b"VP8 ", b"VP8L", b"VP8X"))


def _tile(url):
    buf = _read(url, TILE_LIMIT)
    if not _valid_webp(buf):
        raise ValueError("地图图片不可用")
    return buf


def _frame(png, position, size, opacity):
    if position not in POSITIONS or size not in SIZES or type(opacity) not in (float, int) or not 0.5 <= opacity <= 1:
        raise ValueError("无效的浮窗选项")
    if isinstance(png, dict):
        # The unprivileged renderer checks every slot, PNG header and transform
        # before touching Cairo. Limit the wire format before writing to stdin.
        if (png.keys() - {"draw", "put"} or not isinstance(png.get("draw"), str)
                or not 8 <= len(png["draw"]) <= 376 or not isinstance(png.get("put", []), list)
                or len(png.get("put", [])) > 40):
            raise ValueError("浮窗图层格式异常")
        frame = json.dumps(dict(png=png, position=position, size=size, opacity=opacity),
                           separators=(",", ":"), allow_nan=False).encode()
        if len(frame) > 960000:
            raise ValueError("浮窗图层过大")
        return frame + b"\n"
    if not isinstance(png, str) or not 32 <= len(png) <= 650000:
        raise ValueError("浮窗图片大小异常")
    raw = base64.b64decode(png, validate=True)
    if raw[:8] != b"\x89PNG\r\n\x1a\n" or raw[12:24] != b"IHDR\x00\x00\x01\x68\x00\x00\x01\xfe":
        raise ValueError("浮窗图片必须为 360×510 PNG")
    return json.dumps(dict(png=png, position=position, size=size, opacity=opacity)).encode() + b"\n"


def _crop_command(crop):
    if not isinstance(crop, dict) or set(crop) - {"samples", "pace"} != {"x", "y", "width", "height", "size"}:
        raise ValueError("请指定左上角小地图取景框")
    x, y, w, h = (crop[name] for name in ("x", "y", "width", "height"))
    if not (type(crop["size"]) is int and crop["size"] == 160
            and all(type(n) in (int, float) and 0 <= n <= 1 for n in (x, y, w, h))
            and 0.03 <= w <= 0.35 and 0.03 <= h <= 0.40
            and x + w <= 0.45 and y + h <= 0.48):
        raise ValueError("小地图取景框超出允许范围")
    token = crop.get("samples", "")
    if not isinstance(token, str) or (token and not re.fullmatch("[0-9a-f]{32}", token)):
        raise ValueError("小地图采样参数无效")
    pace = crop.get("pace", "")
    if pace not in ("", "turn", "watch") or (pace and not token):
        raise ValueError("小地图采样节奏无效")
    return json.dumps(crop, allow_nan=False).encode() + b"\n"


def _capture_reply(line, samples=None):
    if not line:
        raise RuntimeError("小地图取帧服务已退出，请重试")
    data = json.loads(line)
    if not isinstance(data, dict) or data.get("ok") is not True:
        error = data.get("error") if isinstance(data, dict) else None
        raise RuntimeError(error[:180] if isinstance(error, str) else "小地图取帧失败")
    w, h, rgb = data.get("screen_width"), data.get("screen_height"), data.get("rgb")
    if not (data.get("width") == data.get("height") == 160
            and type(w) is int and type(h) is int and 320 <= w <= 8192 and 240 <= h <= 8192):
        raise ValueError("小地图帧格式异常")
    result = dict(ok=True, width=160, height=160, screen_width=w, screen_height=h)
    compact = False
    if samples is not None:
        if "grid" in data:
            grid = data["grid"]
            if (not isinstance(grid, list) or len(grid) != 2 or
                    not all(type(n) is int and 1 <= n <= 160 for n in grid) or min(grid) == 160):
                raise ValueError("小地图采样尺寸异常")
            compact = True
            result["grid"] = grid
        token = data.get("token")
        if not isinstance(token, str) or not re.fullmatch("[0-9a-f]{32}", token):
            raise ValueError("小地图采样标记异常")
        result["token"] = token
        if token == samples and rgb is None:
            return result
    # Only the frontend has the detector mask. It checks the exact count
    # for a deduplicated grid before reading any channels.
    limit = 21348 if samples is not None else 102400
    if (not isinstance(rgb, str) or len(rgb) > limit or len(rgb) % 4
            or (not compact and len(rgb) != limit) or not re.fullmatch(r"[A-Za-z0-9+/]+", rgb)):
        raise ValueError("小地图帧格式异常")
    result["rgb"] = rgb
    return result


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
def _local_path(path: Path, create=False, *, cache=False, limit=512 * 1024):
    """Pin the parent directory while reading or replacing a single local file."""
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
            info = os.fstat(fd)
            if cache and (info.st_uid != os.geteuid() or info.st_mode & 0o077):
                raise ValueError("地图缓存目录权限异常")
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
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size > limit:
                raise ValueError("请检查本地进度文件的类型、链接数或大小")
        yield path
    finally:
        if fd is not None:
            os.close(fd)


def _read_local(path: Path, limit: int, *, cache=False):
    with _local_path(path, cache=cache, limit=limit) as target:
        fd = os.open(target, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0))
        with os.fdopen(fd, "rb") as stream:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                raise ValueError("进度文件不能使用链接")
            raw = stream.read(limit + 1)
    if len(raw) > limit:
        raise ValueError("本地文件过大")
    return raw


def _load(path: Path):
    data = json.loads(_read_local(path, PROGRESS_LIMIT))
    if not isinstance(data, dict):
        raise ValueError("请检查本地进度格式")
    return data


def _replace(target, encoded, *, sync=True):
    f = tempfile.NamedTemporaryFile(dir=target.parent, delete=False)
    tmp = Path(f.name)
    try:
        with f:
            f.write(encoded)
            if sync:
                f.flush()
                os.fsync(f.fileno())
        tmp.replace(target)
    finally:
        tmp.unlink(missing_ok=True)


def _save(path: Path, data):
    encoded = json.dumps(data, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()
    if not isinstance(data, dict) or len(encoded) > PROGRESS_LIMIT:
        raise ValueError("进度数据无效或超过 1 MiB")
    with _local_path(path, create=True, limit=PROGRESS_LIMIT) as target:
        _replace(target, encoded)


def _check_smart(data):
    if (not isinstance(data, dict) or type(data.get("version")) is not int or data["version"] != 1
            or data.get("source", "guide:璃月") not in ("guide:璃月", "guide:稻妻", "guide:渊下宫", "guide:须弥", "guide:枫丹", "guide:纳塔", "guide:蒙德",
                                                    "guide:挪德卡莱", "guide:至冬")
            or type(data.get("active")) is not bool or "anchor" not in data
            or not (data["anchor"] is None or type(data["anchor"]) is int)
            or not isinstance(data.get("state"), dict)):
        raise ValueError("智能换线副本格式异常")
    ledger = data["state"].get("ledger")
    if (not isinstance(ledger, dict) or not isinstance(ledger.get("cursor"), dict)
            or not isinstance(ledger.get("confirmed"), list) or not isinstance(ledger.get("visited"), list)):
        raise ValueError("智能换线记录不完整")
    return data


def _read_smart(path):
    try:
        return _check_smart(_load(path))
    except FileNotFoundError:
        return None


def _save_original(path, smart_path, state):
    # Also reject delayed calls from a previous plugin instance after reload.
    copy = _read_smart(smart_path)
    if copy and copy["active"]:
        raise ValueError("使用智能换线时原存档只读")
    _save(path, state)


def _write_smart(path, data, expected):
    # None creates a separate slot. A repeated click or stale client must
    # never reinitialize an existing run from the old route.
    _check_smart(data)
    current = _read_smart(path)
    if (current is None and expected is not None) or (
            current is not None and (current["active"] is not expected or
                                     current.get("source", "guide:璃月") != data.get("source", "guide:璃月"))):
        raise ValueError("智能换线存档已变化，请重新加载")
    _save(path, data)


def _cache_directory(map_id=2):
    if map_id not in MAP_META:
        return None
    try:
        root = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
        if root.is_absolute() and ".." not in root.parts:
            return root / "lindeck-genshin" / f"map-{map_id}"
    except (OSError, RuntimeError):
        pass
    return None


class _MapCache:
    """Only sanitized map metadata and official, versioned WebP tiles enter this cache."""

    def __init__(self, directory=None, map_id=2):
        self.map_id = map_id
        self.directory = directory
        self._disk_lock = threading.Lock()
        self._load_lock = asyncio.Lock()
        self._loaded = False
        self._meta_lock = asyncio.Lock()
        self._downloads = asyncio.Semaphore(4)
        self._memory = OrderedDict()
        self._pending = {}
        self._meta = None
        self._previous = None
        self._check_after = 0
        self._log_after = 0
        self.online = True
        self.epoch = 0

    def set_online(self, allowed):
        if self.online != (allowed is True):
            self.epoch += 1
            self.online = allowed is True
            if self._meta is None:
                self._check_after = 0
        return self.online

    def _allowed(self, epoch):
        return self.online and epoch == self.epoch

    def _fetch(self, epoch, fn, *args):
        # Repeat the check on the worker, after any semaphore / executor wait.
        if not self._allowed(epoch):
            raise ValueError("已关闭地图联网")
        try:
            return fn(*args)
        except MAP_ERRORS as exc:
            # Report the failing layer, never URLs, coordinates or user data.
            logger = getattr(decky, "logger", None)
            now = time.monotonic()
            if logger and now >= self._log_after:
                self._log_after = now + 30
                reason = getattr(exc, "reason", exc)
                logger.warning("Map %s failed (%s)", "info" if fn is _geometry else "tile",
                               type(reason).__name__ if isinstance(reason, Exception) else type(exc).__name__)
            raise

    def cached_regions(self, cells, maps, memory):
        """Return tile presence hints only. Normal tile reads still verify every digest."""
        present = {}

        def available(url):
            if url in memory:
                return True
            if not self.directory:
                return False
            if url not in present:
                name = sha256(url.encode()).hexdigest() + ".tile"
                try:
                    with _local_path(self.directory / name, cache=True):
                        present[url] = True
                except (ValueError, OSError):
                    present[url] = False
            return present[url]

        hits = []
        for i, point in enumerate(cells):
            if (not isinstance(point, list) or len(point) != 2 or
                    not all(type(n) is int and abs(n) <= 30000 and n % 640 == 0 for n in point)):
                continue
            try:
                if any(all(available(url) for url, *_ in _region(meta, *point, 1024, True, map_id=self.map_id))
                       for meta in maps):
                    hits.append(i)
            except ValueError:
                continue
        return hits

    def _lookup(self, name, limit):
        if self.directory:
            try:
                blob = _read_local(self.directory / name, limit + 32, cache=True)
                digest, raw = blob[:32], blob[32:]
                if sha256(name.encode() + raw).digest() == digest:
                    return raw
            except (ValueError, OSError):
                pass
        return b""

    @staticmethod
    def _reserve(target, size):
        entries = []
        with os.scandir(target.parent) as names:
            for entry in names:
                if entry.name == target.name or not re.fullmatch(r"[0-9a-f]{64}\.tile", entry.name):
                    continue
                # Windows DirEntry.stat() may omit the hard-link count.
                st = os.stat(entry.path, follow_symlinks=False)
                if stat.S_ISREG(st.st_mode) and st.st_nlink == 1:
                    entries.append((st.st_mtime_ns, entry.path, st.st_size))
        used = size + sum(n for _, _, n in entries)
        for index, (_, path, n) in enumerate(sorted(entries)):
            if used <= CACHE_LIMIT and len(entries) - index < CACHE_ITEMS:
                break
            os.unlink(path)
            used -= n
        return used <= CACHE_LIMIT

    def _store(self, name, raw):
        if not self.directory:
            return
        try:
            with self._disk_lock, _local_path(self.directory / name, create=True, cache=True) as target:
                # Bind the content to its expected key. Swapping two complete
                # files from different zoom levels must not corrupt a reference.
                blob = sha256(name.encode() + raw).digest() + raw
                if name == "geometry" or self._reserve(target, len(blob)):
                    _replace(target, blob, sync=False)
        except (ValueError, OSError):
            pass  # Unwritable disk must not prevent a valid online result.

    def _load_geometry(self, raw):
        # 0.3.1 initially wrote just [time, current]. The optional third item
        # keeps an already downloaded map usable during a partial CDN rollout.
        try:
            data = json.loads(raw)
            if not isinstance(data, list) or len(data) not in (2, 3):
                return
            saved, current = data[:2]
            if type(saved) is not int or not 0 < saved < 2**40:
                return
            self._meta = _checked_meta(*current)
            age = time.time() - saved
            if 0 <= age < META_TTL:
                self._check_after = time.monotonic() + META_TTL - age
            if len(data) == 3:
                previous = _checked_meta(*data[2])
                if previous[1:] == self._meta[1:] and previous != self._meta:
                    self._previous = previous
        except MAP_ERRORS:
            pass

    async def geometry(self, epoch):
        # A cache-only request must never queue behind a slow HTTP refresh.
        if not self._loaded:
            async with self._load_lock:
                if not self._loaded:
                    if self.directory:
                        raw = await asyncio.to_thread(self._lookup, "geometry", 256)
                        if raw:
                            self._load_geometry(raw)
                    self._loaded = True
        if self._allowed(epoch) and time.monotonic() >= self._check_after:
            async with self._meta_lock:
                if not self._allowed(epoch) or time.monotonic() < self._check_after:
                    return self._meta or MAP_META[self.map_id]
                try:
                    meta = await asyncio.to_thread(self._fetch, epoch, _geometry, self.map_id)
                except MAP_ERRORS:
                    if self._allowed(epoch):
                        self._check_after = time.monotonic() + (30 if self._meta else 2)
                else:
                    if self._allowed(epoch):
                        if self._meta != meta:
                            self._previous = self._meta if self._meta and self._meta[1:] == meta[1:] else None
                        self._meta = meta
                        self._check_after = time.monotonic() + META_TTL
                        data = [int(time.time()), meta]
                        if self._previous:
                            data.append(self._previous)
                        raw = json.dumps(data).encode()
                        await asyncio.to_thread(self._store, "geometry", raw)
        # No fabricated refresh timestamp. Offline tile lookups still use
        # only the exact version and the normal cache integrity checks.
        return self._meta or MAP_META[self.map_id]

    async def _load_tile(self, url, epoch):
        memory = self._memory
        # The URL is constructed only by _region, never supplied by the client.
        # It contains map id, version, integer tile indices and zoom, no live fix.
        name = sha256(url.encode()).hexdigest() + ".tile"
        raw = await asyncio.to_thread(self._lookup, name, TILE_LIMIT)
        if not _valid_webp(raw):
            if not self._allowed(epoch):
                return None
            try:
                async with self._downloads:
                    raw = await asyncio.to_thread(self._fetch, epoch, _tile, url)
            except MAP_ERRORS:
                return None
            if not self._allowed(epoch):
                return None
            await asyncio.to_thread(self._store, name, raw)
        value = base64.b64encode(raw).decode("ascii")
        memory[url] = value
        if len(memory) > 36:
            memory.popitem(last=False)
        return value

    async def tile(self, url, epoch):
        if url in self._memory:
            self._memory.move_to_end(url)
            return self._memory[url]
        # Shared overview and HUD requests should not race to download a tile.
        # A cache-only request never waits on an online tile request.
        key = url, epoch
        if key not in self._pending:
            task = asyncio.create_task(self._load_tile(url, epoch))
            self._pending[key] = task
            task.add_done_callback(lambda _: self._pending.pop(key, None))
        return await asyncio.shield(self._pending[key])


def _deck_grip_mask(report: bytes):
    # Linux hid-steam.c, steam_deck_button_mappings. The low four bits sent to
    # Decky are L4, R4, L5, R5. Never forward the rest of a controller report.
    if len(report) != 64 or report[:3] != b"\x01\x00\x09":
        return None
    if report[9] & 0x20 or report[14] & 0x04:  # Steam / Quick Access chord
        return -1
    return ((report[13] >> 1) & 3) | ((report[9] >> 7) << 2) | ((report[10] & 1) << 3)


def _open_deck_grips():
    # Only the Deck's vendor interface, never the keyboard, mouse or another
    # gamepad. A read-only hidraw fd shares reports with Steam Input.
    for node in Path("/sys/class/hidraw").glob("hidraw[0-9]*"):
        try:
            device = (node / "device").resolve(strict=True)
            info = (device / "uevent").read_bytes().upper().splitlines()
            if b"HID_ID=0003:000028DE:00001205" not in info:
                continue
            if (device.parent / "bInterfaceNumber").read_bytes().strip() != b"02":
                continue
        except OSError:
            continue
        return os.open(Path("/dev") / node.name, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
    raise FileNotFoundError("Steam Deck controller")


async def _read_deck_grips(fd, session):
    loop = asyncio.get_running_loop()
    changes = asyncio.Queue(maxsize=32)
    previous = None
    last_report = loop.time()

    def ready():
        nonlocal previous, last_report
        try:
            data = os.read(fd, 65)
        except BlockingIOError:
            return
        except OSError:
            data = b""
        if not data or changes.full():
            # Discard an interrupted or backed-up sequence, including any
            # pending release. A fresh connection must establish a baseline.
            loop.remove_reader(fd)
            while not changes.empty():
                changes.get_nowait()
            changes.put_nowait(None)
            return
        mask = _deck_grip_mask(data)
        if mask is not None:
            last_report = loop.time()
            if mask != previous:
                previous = mask
                changes.put_nowait((mask, int(time.time() * 1000)))

    loop.add_reader(fd, ready)
    try:
        while True:
            try:
                change = await asyncio.wait_for(changes.get(), 2)
            except asyncio.TimeoutError:
                if loop.time() - last_report < 2:
                    continue
                return
            if change is None:
                return
            await decky.emit("back_keys", session, *change)
    finally:
        loop.remove_reader(fd)


async def _watch_deck_grips(session):
    while True:
        try:
            fd = _open_deck_grips()
            try:
                await _read_deck_grips(fd, session)
            finally:
                os.close(fd)
            status = "disconnected"
        except PermissionError:
            status = "denied"
        except FileNotFoundError:
            status = "missing"
        except OSError:
            status = "disconnected"
        await decky.emit("back_keys", session, status, int(time.time() * 1000))
        # Suspend, disconnect and a delayed udev permission grant can all
        # leave a valid session without a device. Retry without a busy loop.
        await asyncio.sleep(6)


@lru_cache(maxsize=3)
def _quest_module(name):
    # Decky's plugin imports do not necessarily put plugin roots on sys.path.
    # Keep quest-only code and its index out of normal map sessions.
    import importlib.util
    spec = importlib.util.spec_from_file_location(name, ROOT / (name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _quest_read(url, limit):
    request = Request(url, headers={"x-rpc-wiki_app": "genshin", "User-Agent": "LinDeck-QuestIndex/1"})
    with urlopen(request, timeout=6, context=_map_ssl_context()) as reply:
        data = reply.read(limit + 1)
    if len(data) > limit:
        raise ValueError("任务目录响应过大")
    return data


def _quest_catalog(path, update=False):
    catalog = _quest_module("quest_data")
    match = _quest_module("quest_match")
    notes = _quest_module("quest_notes")
    extra = None
    issue = False
    try:
        extra = catalog.validate(json.loads(_read_local(path, catalog.SAVE_LIMIT)))
    except FileNotFoundError:
        pass
    except (ValueError, OSError, RecursionError):
        issue = True
    pending = failures = 0
    if update:
        extra, pending, failures = catalog.refresh(ROOT, extra, _quest_read)
    snapshot = catalog.snapshot(ROOT, extra)
    try:
        guides = json.loads((ROOT / "quest_guides.json").read_bytes())
        catalog.validate_guides(snapshot["rows"] if not extra else catalog.snapshot(ROOT)["rows"], guides)
    except (OSError, ValueError, AttributeError, KeyError, TypeError, RecursionError):
        # A damaged optional guide must not block the original tracking data.
        guides = {}
    rows = list(catalog.with_guides(snapshot["rows"], guides))
    index = match.Index(rows, catalog.normalize)
    stamp = extra.get("time", 0) if extra and extra.get("base") == snapshot["date"] else 0
    info = dict(date=snapshot["date"], records=len(rows), titles=len(index.titles),
                kinds=sorted({r["kind"] for r in rows}),
                indexed=sum(bool(r["steps"]) for r in rows), steps=sum(len(r["steps"]) for r in rows),
                guided=sum(bool(r.get("paths")) for r in rows), guidesMissing=not guides,
                endings=sum(len(r.get("paths", [])) for r in rows if r["kind"] == "邀约"),
                checked=stamp, pending=pending, failures=failures, fallback=issue and not update)
    if update:
        encoded = json.dumps(extra, separators=(",", ":"), ensure_ascii=False).encode()
        if len(encoded) > catalog.SAVE_LIMIT:
            raise ValueError("增量目录过大")
        with _local_path(path, create=True, limit=catalog.SAVE_LIMIT) as target:
            _replace(target, encoded)
    return info, match.Tracker(index, notes.instruction)


def _quest_reply(reply, tracker):
    if not reply or len(reply) > 16384:
        raise RuntimeError("任务画面读取中断，请重启任务指引")
    value = json.loads(reply)
    if not isinstance(value, dict) or value.get("ok") is not True:
        error = value.get("error") if isinstance(value, dict) else None
        raise RuntimeError(error[:180] if isinstance(error, str) else "任务识别未启动")
    lines = value.get("lines")
    if not (isinstance(lines, list) and len(lines) <= 6 and all(
            isinstance(pair, list) and len(pair) == 2 and isinstance(pair[0], str) and len(pair[0]) <= 256
            and type(pair[1]) in (float, int) and 0 <= pair[1] <= 1 for pair in lines)
            and isinstance(value.get("direction", ""), str) and value.get("page", False) in (True, False, "hint")):
        raise ValueError("任务识别结果格式异常")
    result = tracker.observe(value)
    return {"ok": True, **_quest_tips(result)}


def _quest_tips(row):
    if not row.get("steps"):
        lead = _quest_module("quest_notes").reference(row) if row.get("name") else ""
        return {**row, "lead": lead} if lead else row
    notes = _quest_module("quest_notes")
    tips = {i: v for i, s in enumerate(row["steps"]) if (v := notes.hint(row, s))}
    result = dict(row)
    if tips:
        result["tips"] = tips
    return result


class Plugin:
    def __init__(self):
        self._catalog = self._quest_session = None
        self._quest_lock = asyncio.Lock()
        self._grip_task = None
        self._grip_session = None
        self._map_cache = _MapCache()
        self._map_caches = {i: _MapCache(map_id=i) for i in MAP_META if i != 2}
        self._offline_maps = asyncio.Semaphore(2)
        self._unloading = False

    async def _main(self):
        self._map_cache.directory = _cache_directory()
        for map_id, cache in self._map_caches.items():
            cache.directory = _cache_directory(map_id)
        self._path = Path(decky.DECKY_PLUGIN_SETTINGS_DIR) / "progress.json"
        self._smart_path = self._path.with_name("progress-smart.json")
        self._progress_lock = asyncio.Lock()
        self._lock = asyncio.Lock()
        self._capture_lock = asyncio.Lock()
        self._capture = None
        self._capture_epoch = 0
        self._capture_wait = None
        self._visible = False
        self._hiding = 0
        self._overlay_epoch = 0
        self._overlay_generation = 0
        self._unloading = False
        self._maps = asyncio.Semaphore(2)
        self._child = None
        self._last_seen = 0
        self._watching = asyncio.Event()
        self._guard = asyncio.create_task(self._watch())

    async def get_progress(self):
        try:
            return await asyncio.to_thread(_load, self._path)
        except FileNotFoundError:
            return {}

    async def save_progress(self, state):
        async with self._progress_lock:
            await asyncio.to_thread(_save_original, self._path, self._smart_path, state)

    async def get_smart_progress(self):
        async with self._progress_lock:
            return await asyncio.to_thread(_read_smart, self._smart_path)

    async def save_smart_progress(self, data, expected):
        async with self._progress_lock:
            await asyncio.to_thread(_write_smart, self._smart_path, data, expected)

    async def set_map_online(self, online, release=False):
        caches = [self._map_cache, *self._map_caches.values()]
        if release is True and online is False:
            # Break references to decoded responses, including in-flight
            # offline reads. The on-disk WebP cache remains usable on resume.
            for cache in caches:
                cache.epoch += 1
                cache._memory = OrderedDict()
        for cache in caches:
            cache.set_online(online is True and not self._unloading)
        return self._map_cache.online

    def _cache_for_map(self, map_id):
        if type(map_id) is not int or map_id not in MAP_META:
            raise ValueError("地图 ID 不受支持")
        return self._map_cache if map_id == 2 else self._map_caches[map_id]

    async def cached_regions(self, cells, map_id=2):
        # Rank only public 640-grid windows. No image reads, network or game coordinates.
        if self._unloading or not isinstance(cells, list) or len(cells) > 128:
            return []
        try:
            cache = self._cache_for_map(map_id)
        except ValueError:
            return []
        epoch = cache.epoch
        maps = [await cache.geometry(None)]
        if cache._previous:
            maps.append(cache._previous)
        hits = await asyncio.to_thread(cache.cached_regions, cells, maps, set(cache._memory))
        return hits if not self._unloading and cache.epoch == epoch else []

    async def map_tiles(self, x, y, span, detail=False, online=True, map_id=2):
        return await self._tiles(x, y, span, detail, False, online, map_id)

    async def overview_tiles(self, x, y, span, online=True, map_id=2):
        return await self._tiles(x, y, span, True, True, online, map_id)

    async def _tiles(self, x, y, span, detail, overview, online, map_id=2):
        try:
            cache = self._cache_for_map(map_id)
        except ValueError:
            return []
        generation = cache.epoch
        epoch = generation if online is True and cache.online else None

        async def batch(meta, permission):
            parts = list(_region(meta, x, y, span, detail, overview=overview, map_id=cache.map_id))
            blobs = await asyncio.gather(
                *(cache.tile(p[0], permission) for p in parts), return_exceptions=True
            )
            found = [dict(x=p[1], y=p[2], side=p[3], webp=b)
                     for p, b in zip(parts, blobs) if isinstance(b, str)]
            return found, len(found) == len(parts)

        async with (self._offline_maps if epoch is None else self._maps):
            try:
                if self._unloading or generation != cache.epoch:
                    return []
                meta = await cache.geometry(epoch)
                previous = cache._previous
                found, complete = await batch(meta, epoch)
                if not complete and previous and not self._unloading and generation == cache.epoch:
                    # The old projection must match exactly. Never fetch an old
                    # URL or mix fragments from two versions in one reference.
                    older, intact = await batch(previous, None)
                    if intact:
                        found, complete = older, True
                if self._unloading or generation != cache.epoch:
                    return []
                return found if complete or overview else []
            except MAP_ERRORS:
                return []

    def _overlay_active(self):
        return (self._visible and not self._hiding and not self._unloading
                and self._child is not None and self._child.returncode is None)

    async def stop_capture(self):
        # Never wait for the reader lock. Closing the pipe interrupts a pending pull.
        self._capture_epoch += 1
        if self._catalog:
            self._catalog[1].pause()
        if self._capture_wait:
            self._capture_wait.set()
        child, self._capture = self._capture, None
        await _close_worker(child, 0.35)

    async def _quests(self, update=False):
        async with self._quest_lock:
            if update or self._catalog is None:
                path = self._path.with_name("quest-index.json")
                self._catalog = await asyncio.to_thread(_quest_catalog, path, update)
            return self._catalog

    async def quest_library(self, update=False):
        if type(update) is not bool or self._unloading:
            return {"ok": False, "error": "任务库请求无效"}
        if update and self._quest_lock.locked():
            return {"ok": False, "error": "任务库正在加载"}
        try:
            previous = self._catalog
            info, _ = await self._quests(update)
            change = info["records"] - previous[0]["records"] if previous and update else 0
            return dict(ok=True, change=change, **info)
        except (ImportError, *MAP_ERRORS, AttributeError, IndexError):
            return {"ok": False, "error": "未能更新，原任务库仍可用" if update else "本地任务库加载失败"}

    async def quest_search(self, text, offset=0, kind="", topics=None):
        # Read-only reference lookup. It cannot set a tracking candidate.
        if (not isinstance(text, str) or len(text) > 60 or type(offset) is not int
                or not 0 <= offset <= 24000 or not isinstance(kind, str) or len(kind) > 80):
            return []
        if topics is not None and (text or kind or not isinstance(topics, list) or not 1 <= len(topics) <= 8 or
                                   not all(isinstance(v, str) and 0 < len(v) <= 60 for v in topics)):
            return []
        _, tracker = await self._quests()
        if topics is not None:
            rows = await asyncio.to_thread(tracker.db.related, topics, offset)
        else:
            rows = await asyncio.to_thread(tracker.db.search, text, offset, 9, kind)
        # A fixed card can provide the same action hints without taking a
        # screenshot. Keep this extra payload out of the repeated camera RPC.
        action = _quest_module("quest_notes").action_tip
        choices = [_quest_tips(r) for r in rows]
        for item in choices:
            tips = item.get("tips", {})
            actions = {i: a for i, s in enumerate(item["steps"]) if i not in tips and (a := action(s))}
            if actions:
                item["actions"] = actions
        return choices

    async def capture_quest(self, session, wait_ms=500):
        if type(session) is not int or session < 1 or not self._overlay_active():
            return {"ok": False, "error": "请先在原神中启动任务指引"}
        epoch = self._capture_epoch
        try:
            _, tracker = self._catalog or await self._quests()
        except (ImportError, *MAP_ERRORS, AttributeError, IndexError):
            return {"ok": False, "error": "无法加载任务识别库"}
        if epoch != self._capture_epoch or self._unloading:
            return {"ok": False, "error": "任务识别已停止"}
        if session != self._quest_session:
            tracker.reset()
            self._quest_session = session
        return await self._capture_frame(None, wait_ms, tracker=tracker)

    async def capture_minimap(self, crop, wait_ms=0):
        return await self._capture_frame(crop, wait_ms)

    async def _capture_frame(self, crop, wait_ms, tracker=None):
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
                request = b"quest\n" if tracker else _crop_command(crop)
                if type(wait_ms) is not int or not 0 <= wait_ms <= 1000:
                    raise ValueError("小地图等待时间无效")
                if wait_ms:
                    # CEF may throttle hidden-page timers. Sleep before pulling
                    # a fresh sample, and let close interrupt even a long wait.
                    self._capture_wait = asyncio.Event()
                    try:
                        await asyncio.wait_for(self._capture_wait.wait(), wait_ms / 1000)
                    except asyncio.TimeoutError:
                        pass
                    finally:
                        self._capture_wait = None
                    if epoch != self._capture_epoch or not self._overlay_active():
                        raise RuntimeError("小地图定位已关闭")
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
                if epoch != self._capture_epoch or not self._overlay_active():
                    raise RuntimeError("小地图定位已关闭")
                reply = await asyncio.wait_for(child.stdout.readline(), 5.0)
                if epoch != self._capture_epoch or not self._overlay_active():
                    raise RuntimeError("小地图定位已关闭")
                if tracker:
                    return _quest_reply(reply, tracker)
                return _capture_reply(reply, crop.get("samples"))
            except asyncio.CancelledError:
                await self.stop_capture()
                raise
            except (OSError, ValueError, RuntimeError, asyncio.TimeoutError) as exc:
                if epoch == self._capture_epoch:
                    await self.stop_capture()
                error = str(exc) or "取帧超时，请重试"
                return {"ok": False, "error": error.replace("小地图", "任务") if tracker else error}

    def _stop_grips(self):
        if self._grip_task:
            self._grip_task.cancel()
            self._grip_task = self._grip_session = None

    async def set_back_keys(self, session, enabled):
        if type(session) is not int or session <= 0 or type(enabled) is not bool:
            return False
        if not enabled:
            if self._grip_session == session:
                self._stop_grips()
            return True
        if (not self._overlay_active() or not sys.platform.startswith("linux") or
                os.geteuid() == 0 or not callable(getattr(decky, "emit", None))):
            return False
        self._stop_grips()
        self._grip_session = session
        self._grip_task = asyncio.create_task(_watch_deck_grips(session))
        return True

    async def _stop(self):
        self._visible = False
        self._quest_session = None
        if self._catalog:
            self._catalog[1].reset()
        self._stop_grips()
        self._watching.clear()
        child, self._child = self._child, None
        await asyncio.gather(self.stop_capture(), _close_worker(child, 1.0))

    async def _watch(self):
        # Clean up even if Steam's UI reloads without dispatching onDismount.
        while True:
            await self._watching.wait()
            await asyncio.sleep(4)
            async with self._lock:
                if self._child and (self._child.returncode is not None
                                    or asyncio.get_running_loop().time() - self._last_seen > 18):
                    await self._stop()

    async def heartbeat(self):
        if not self._overlay_active():
            return False
        self._last_seen = asyncio.get_running_loop().time()
        return True

    async def hide_overlay(self):
        # Invalidate queued frames before waiting for an in-flight writer.
        self._overlay_epoch += 1
        self._hiding += 1
        try:
            if self._lock.locked():
                await self.stop_capture()
            async with self._lock:
                await self._stop()
        finally:
            self._hiding -= 1

    def _check_overlay_epoch(self, epoch):
        if self._hiding or self._unloading or epoch != self._overlay_epoch:
            raise RuntimeError("浮窗正在关闭")

    async def show_overlay(self, png, position, size, opacity):
        if self._hiding or self._unloading:
            return {"ok": False, "error": "浮窗正在关闭"}
        epoch = self._overlay_epoch
        async with self._lock:
            if epoch != self._overlay_epoch:
                return {"ok": False, "error": "浮窗已关闭"}
            try:
                self._check_overlay_epoch(epoch)
                if os.geteuid() == 0:
                    raise ValueError("请使用无 root 权限的插件安装方式")
                frame = _frame(png, position, size, opacity)
                if not self._child or self._child.returncode is not None:
                    self._visible = False
                    if self._capture:
                        await self.stop_capture()
                        self._check_overlay_epoch(epoch)
                    env = {k: os.environ[k] for k in (
                        "HOME", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "LANG"
                    ) if k in os.environ}
                    env.update(PATH="/usr/bin:/bin", PYTHONUTF8="1")
                    self._child = await asyncio.wait_for(asyncio.create_subprocess_exec(
                        "/usr/bin/python3", "-I", str(ROOT / "overlay.py"),
                        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                        stderr=asyncio.subprocess.DEVNULL, env=env,
                    ), 2.0)
                    self._overlay_generation += 1
                    self._check_overlay_epoch(epoch)
                self._child.stdin.write(frame)
                await asyncio.wait_for(self._child.stdin.drain(), 3)
                self._check_overlay_epoch(epoch)
                reply = await asyncio.wait_for(self._child.stdout.readline(), 4)
                self._check_overlay_epoch(epoch)
                if not reply:
                    raise RuntimeError("浮窗已退出，请确认处于游戏模式并关闭冲突的叠加层")
                result = json.loads(reply)
                if not isinstance(result, dict) or type(result.get("ok")) is not bool:
                    raise ValueError("浮窗响应格式异常")
                if not result["ok"]:
                    error = result.get("error")
                    raise RuntimeError(error[:240] if isinstance(error, str) and error else "浮窗绘制失败")
                self._visible = True
                self._watching.set()
                self._last_seen = asyncio.get_running_loop().time()
                return {"ok": True, "generation": self._overlay_generation}
            except asyncio.CancelledError:
                # A pipe may contain a stale reply after cancellation. Never
                # reuse it as an acknowledgement for the next frame.
                await self._stop()
                raise
            except (OSError, ValueError, RuntimeError, asyncio.TimeoutError) as exc:
                await self._stop()
                return {"ok": False, "error": str(exc) or "浮窗响应超时，请重试"}

    async def _unload(self):
        self._unloading = True
        for cache in [self._map_cache, *self._map_caches.values()]:
            cache.set_online(False)
        self._guard.cancel()
        await asyncio.gather(self._guard, return_exceptions=True)
        await self.hide_overlay()
