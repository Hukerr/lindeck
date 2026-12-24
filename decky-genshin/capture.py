"""Read only the upper-left minimap of the local Gamescope PipeWire output.

Run as the player with python3 -I. Each stdin JSON line is either {"probe":true}
or normalized x, y, width, height and an optional output size. Replies contain
only tightly packed RGB24 for that crop. No image files or recording processes.

Source selection: ValveSoftware/gamescope src/pipewire.cpp (Video/Source, BGRx)
and https://pipewire.pages.freedesktop.org/wireplumber/policies/linking.html
"""

from __future__ import annotations

import base64
import ctypes as C
from functools import lru_cache
from hashlib import blake2s
from operator import itemgetter
import json
import os
import select
import signal
import subprocess
import time
from typing import NamedTuple


IDLE_SECONDS = 6
MAX_LINE = 1024
MIN_INTERVAL = 1 / 30
BURST_INTERVAL = 1 / 60  # Only during sharp turns after a confirmed lock.
WATCH_SAMPLES = 4
NODE = "PipeWire:Interface:Node"
LINK = "PipeWire:Interface:Link"
CLIENT = f"LinDeckMinimap-{os.getpid()}"


class Crop(NamedTuple):
    x: float
    y: float
    width: float
    height: float
    size: int
    sparse: bool = False
    previous: str = ""
    pace: str = ""


class Source(NamedTuple):
    node: int
    serial: int


def parse_request(line: bytes) -> Crop | None:
    if len(line) > MAX_LINE:
        raise ValueError("取帧请求过长")
    data = json.loads(line)
    if not isinstance(data, dict):
        raise ValueError("取帧参数无效")
    if data.get("probe") is True and len(data) == 1:
        return None
    if data.keys() - {"x", "y", "width", "height", "size", "samples", "pace"}:
        raise ValueError("取帧参数无效")
    x, y, w, h = (data.get(k) for k in ("x", "y", "width", "height"))
    size = data.get("size", 192)
    if not (all(type(n) in (int, float) and 0 <= n <= 1 for n in (x, y, w, h))
            and 0.03 <= w <= 0.35 and 0.03 <= h <= 0.40
            and x + w <= 0.45 and y + h <= 0.48):
        raise ValueError("请将小地图取景框限制在屏幕左上角")
    if type(size) is not int or not 96 <= size <= 256:
        raise ValueError("小地图输出边长应在 96 到 256 像素之间")
    previous = data.get("samples", "")
    if not isinstance(previous, str) or len(previous) not in (0, 32) or ("samples" in data and size != 160):
        raise ValueError("小地图采样参数无效")
    pace = data.get("pace", "")
    if pace not in ("", "turn", "watch") or (pace and not previous):
        raise ValueError("小地图采样节奏无效")
    return Crop(x, y, w, h, size, "samples" in data, previous, pace)


def graph() -> list[dict]:
    # pw-dump reads graph metadata only. Never log its output (or process titles).
    try:
        proc = subprocess.run(
            ["/usr/bin/pw-dump"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, timeout=1.2, check=True,
        )
        objects = json.loads(proc.stdout)
        if not isinstance(objects, list):
            raise ValueError
        return [obj for obj in objects if isinstance(obj, dict) and isinstance(obj.get("info"), dict)]
    except FileNotFoundError as exc:
        raise RuntimeError("系统缺少 PipeWire 的 pw-dump 工具") from exc
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError("读取 PipeWire 视频源超时") from exc
    except (subprocess.CalledProcessError, OSError, ValueError) as exc:
        raise RuntimeError("无法读取当前用户的 PipeWire 会话，请回到游戏模式") from exc


def gamescope_source(objects: list[dict]) -> Source:
    clients = {str(obj.get("id")): obj["info"].get("props") or {}
               for obj in objects if obj.get("type") == "PipeWire:Interface:Client"}
    matches = []
    for obj in objects:
        if obj.get("type") != NODE:
            continue
        props = obj["info"].get("props") or {}
        if props.get("node.name") != "gamescope" or props.get("media.class") != "Video/Source":
            continue
        owner = clients.get(str(props.get("client.id")), {})
        if any(p.get("application.process.binary") and
               os.path.basename(str(p["application.process.binary"])) != "gamescope"
               for p in (props, owner)):
            continue
        if any(k in props for k in ("api.v4l2.path", "api.libcamera.path", "device.id")):
            continue
        node, serial = obj.get("id"), str(props.get("object.serial", ""))
        if (type(node) is int and 0 < node < 2**32 - 1 and len(serial) <= 20
                and serial.isascii() and serial.isdigit() and 0 < int(serial) < 2**64 - 1):
            matches.append(Source(node, int(serial)))
    if not matches:
        raise RuntimeError("未找到 Gamescope 视频输出，请确认正在 Steam 游戏模式下运行")
    if len(matches) != 1:
        raise RuntimeError("检测到多个 Gamescope 视频输出，无法安全确定游戏画面")
    return matches[0]


def verify_link(objects: list[dict], source: Source):
    """Check the actual upstream link before copying any pixels."""
    inputs = [obj["id"] for obj in objects if obj.get("type") == NODE and type(obj.get("id")) is int
              and (obj["info"].get("props") or {}).get("node.name") == CLIENT]
    outputs = {obj["info"].get("output-node-id") for obj in objects if obj.get("type") == LINK
               and obj["info"].get("input-node-id") in inputs}
    if len(inputs) != 1 or outputs != {source.node} or gamescope_source(objects) != source:
        raise RuntimeError("无法确认视频流来自 Gamescope，已停止取帧")


def pipeline_description(source: Source) -> bytes:
    # PipeWire target-object takes the persistent object serial, NOT the reusable node ID.
    # Explicitly opt out of WirePlumber's default device selection and relinking.
    return (
        f"pipewiresrc target-object={source.serial} client-name={CLIENT} do-timestamp=true "
        'stream-properties="props,node.dont-fallback=(string)true,node.dont-reconnect=(string)true,'
        'node.dont-move=(string)true,node.follow-default-target=(string)false" '
        "! video/x-raw,format=BGRx "
        "! appsink name=minimap max-buffers=1 drop=true sync=false enable-last-sample=false wait-on-eos=false"
    ).encode("ascii")


@lru_cache(maxsize=1)
def sample_rows():
    # Same row-major mask as vision.ts. Include the heading detector's entire
    # centre, both terrain grids and the exact 3x3 box-filter neighbourhoods.
    rows = [set() for _ in range(160)]
    for y in range(57, 103):
        rows[y].update(range(57, 103))
    for step in (5, 12):
        for j in range(-60, 61, step):
            for i in range(-60, 61, step):
                if 18**2 <= i*i + j*j <= 56**2:
                    for y in range(79+j, 82+j):
                        rows[y].update(range(79+i, 82+i))
    return tuple(tuple(sorted(xs)) for xs in rows)


@lru_cache(maxsize=2)
def _sampling_plan(w, h, size, sparse):
    # Cache column gathers, never a screen sample. Project repeated source
    # rows only once even when a 119px minimap is sampled at 160px.
    cols = tuple(4 * ((2*x+1) * w // (2*size)) for x in range(size))
    gathers = {}
    rows = []
    seen = set()
    for y, xs in enumerate(sample_rows() if sparse else [tuple(range(size))] * size):
        source_y = (2*y+1) * h // (2*size)
        if sparse and (w < size or h < size):
            # The 119px Deck crop maps multiple detector pixels to one source
            # pixel. Send it once, in first-use order. See tracking.unpack.
            if not rows or rows[-1][0] != source_y:
                seen.clear()
            unique = []
            for x in xs:
                if cols[x] not in seen:
                    seen.add(cols[x])
                    unique.append(x)
            xs = tuple(unique)
        if not xs:
            continue
        if xs not in gathers:
            gathers[xs] = itemgetter(*(cols[x] + c for x in xs for c in (2, 1, 0)))
        rows.append((source_y, gathers[xs]))
    return rows


def crop_rgb(crop: Crop, width: int, height: int, read_row) -> bytes:
    """Sample pixel centers directly in the source. Copy only the selected rows/columns."""
    left, top = round(crop.x * width), round(crop.y * height)
    w, h = round(crop.width * width), round(crop.height * height)
    rgb = bytearray()
    previous = -1
    for row, gather in _sampling_plan(w, h, crop.size, crop.sparse):
        if row != previous:
            pixels = read_row(((top + row) * width + left) * 4, w * 4)
            if len(pixels) != w * 4:
                raise RuntimeError("小地图视频帧不完整")
            previous = row
        rgb.extend(bytes(gather(pixels)))
    return bytes(rgb)


class GstMapInfo(C.Structure):
    # GStreamer 1.x gst/gstmemory.h. Includes user_data and GST_PADDING.
    _fields_ = [("memory", C.c_void_p), ("flags", C.c_int), ("data", C.c_void_p),
                ("size", C.c_size_t), ("maxsize", C.c_size_t),
                ("user_data", C.c_void_p * 4), ("reserved", C.c_void_p * 4)]


def buffer_rgb(gst, buf, crop, width, height):
    # Map a contiguous buffer once, read-only. Only the selected minimap
    # rows are copied. Never merge disjoint video planes to map a frame.
    if gst.gst_buffer_n_memory(buf) == 1:
        info = GstMapInfo()
        if gst.gst_buffer_map(buf, C.byref(info), 1):  # GST_MAP_READ
            try:
                if not info.data or info.size != width * height * 4:
                    raise RuntimeError("小地图视频帧不完整")
                with memoryview((C.c_ubyte * info.size).from_address(info.data)).cast("B") as view:
                    return crop_rgb(crop, width, height, lambda start, n: view[start:start+n].tobytes())
            finally:
                gst.gst_buffer_unmap(buf, C.byref(info))

    row = C.create_string_buffer(4 * round(crop.width * width))

    def read_row(offset, length):
        if gst.gst_buffer_extract(buf, offset, row, length) != length:
            raise RuntimeError("小地图取帧失败")
        return row.raw

    return crop_rgb(crop, width, height, read_row)


def bind(lib, name, result, *arguments):
    function = getattr(lib, name)
    function.restype = result
    function.argtypes = arguments


def libraries():
    ptr, text, integer, size = C.c_void_p, C.c_char_p, C.c_int, C.c_size_t
    try:
        gst = C.CDLL("libgstreamer-1.0.so.0")
        app = C.CDLL("libgstapp-1.0.so.0")
        glib = C.CDLL("libglib-2.0.so.0")
        bind(glib, "g_error_free", None, ptr)
        bind(gst, "gst_init_check", integer, ptr, ptr, ptr)
        bind(gst, "gst_parse_launch", ptr, text, C.POINTER(ptr))
        bind(gst, "gst_bin_get_by_name", ptr, ptr, text)
        bind(gst, "gst_element_set_state", integer, ptr, integer)
        bind(gst, "gst_object_unref", None, ptr)
        bind(gst, "gst_mini_object_unref", None, ptr)
        bind(gst, "gst_sample_get_caps", ptr, ptr)
        bind(gst, "gst_caps_get_structure", ptr, ptr, C.c_uint)
        bind(gst, "gst_structure_get_int", integer, ptr, text, C.POINTER(integer))
        bind(gst, "gst_structure_get_string", text, ptr, text)
        bind(gst, "gst_sample_get_buffer", ptr, ptr)
        bind(gst, "gst_buffer_get_size", size, ptr)
        bind(gst, "gst_buffer_n_memory", C.c_uint, ptr)
        bind(gst, "gst_buffer_map", integer, ptr, C.POINTER(GstMapInfo), integer)
        bind(gst, "gst_buffer_unmap", None, ptr, C.POINTER(GstMapInfo))
        bind(gst, "gst_buffer_extract", size, ptr, size, ptr, size)
        bind(app, "gst_app_sink_try_pull_sample", ptr, ptr, C.c_uint64)
    except (OSError, AttributeError) as exc:
        raise RuntimeError("缺少 GStreamer 或 gst-plugins-base，请检查系统组件") from exc
    if not gst.gst_init_check(None, None, None):
        raise RuntimeError("系统 GStreamer 初始化失败")
    return gst, app, glib


class Capture:
    """Keep a single in-process pipeline. Probing builds it in NULL state only."""

    def __init__(self):
        self.source = gamescope_source(graph())
        self.gst, self.app, glib = libraries()
        self.sink = None
        self.playing = False
        self.checked = None
        error = C.c_void_p()
        self.pipeline = self.gst.gst_parse_launch(pipeline_description(self.source), C.byref(error))
        # gst_parse_launch can return a *partial* pipeline on error. Never start one.
        if error or not self.pipeline:
            if error:
                glib.g_error_free(error)
            self.close()
            raise RuntimeError("无法建立指定的 Gamescope 视频流，请检查 gst-plugin-pipewire 与 gst-plugins-base")
        self.sink = self.gst.gst_bin_get_by_name(self.pipeline, b"minimap")
        if not self.sink:
            self.close()
            raise RuntimeError("GStreamer 无法建立小地图接收端")

    def read(self, crop: Crop | None, *, scanner=None) -> dict:
        if not self.playing:
            self.playing = True  # Even a failed transition must be unwound back to NULL.
            if self.gst.gst_element_set_state(self.pipeline, 4) == 0:  # GST_STATE_PLAYING
                raise RuntimeError("无法开启 Gamescope 视频流，请检查游戏模式与 PipeWire")
        sample = self.app.gst_app_sink_try_pull_sample(self.sink, 1_100_000_000)
        if not sample:
            raise RuntimeError("Gamescope 画面超时或视频源已断开，请返回游戏重试")
        try:
            if self.checked is None or time.monotonic() - self.checked > 5:
                verify_link(graph(), self.source)
                self.checked = time.monotonic()
                # pw-dump can span several turns. The one-frame sink may now
                # have a newer sample. Never wait for a second frame or copy
                # any pixels before verifying the actual upstream link.
                latest = self.app.gst_app_sink_try_pull_sample(self.sink, 0)
                if latest:
                    self.gst.gst_mini_object_unref(sample)
                    sample = latest
            gst = self.gst
            caps = gst.gst_sample_get_caps(sample)
            spec = gst.gst_caps_get_structure(caps, 0) if caps else None
            buf = gst.gst_sample_get_buffer(sample)
            w, h = C.c_int(), C.c_int()
            if not (spec and buf and gst.gst_structure_get_string(spec, b"format") == b"BGRx"
                    and gst.gst_structure_get_int(spec, b"width", C.byref(w))
                    and gst.gst_structure_get_int(spec, b"height", C.byref(h))
                    and 320 <= w.value <= 8192 and 240 <= h.value <= 8192
                    and gst.gst_buffer_get_size(buf) == 4 * w.value * h.value):
                raise RuntimeError("Gamescope 视频像素格式或尺寸暂不支持")

            if scanner is not None:
                return scanner.read_buffer(gst, buf, w.value, h.value, GstMapInfo())
            rgb = buffer_rgb(gst, buf, crop, w.value, h.value)
            result = {"ok": True, "width": crop.size, "height": crop.size,
                      "screen_width": w.value, "screen_height": h.value}
            if crop.sparse:
                grid = (min(crop.size, round(crop.width * w.value)),
                        min(crop.size, round(crop.height * h.value)))
                if grid != (crop.size, crop.size):
                    result["grid"] = grid
                result["token"] = blake2s(bytes(grid) + rgb, digest_size=16).hexdigest()
                if result["token"] == crop.previous:
                    return result
            result["rgb"] = base64.b64encode(rgb).decode("ascii")
            return result
        finally:
            self.gst.gst_mini_object_unref(sample)

    def close(self):
        if self.pipeline:
            if self.playing:
                self.gst.gst_element_set_state(self.pipeline, 1)  # GST_STATE_NULL, no EOS wait
            if self.sink:
                self.gst.gst_object_unref(self.sink)
            self.gst.gst_object_unref(self.pipeline)
            self.pipeline = self.sink = None


def read_motion(session, crop, started):
    """Watch for a change locally. End the RPC on the first changed sample.

    Every reply describes a real sample. Close the wait immediately on pipe
    EOF, and bound even a completely static scene to four samples per RPC.
    """
    result = session.read(crop)
    if crop.pace == "watch":
        for _ in range(WATCH_SAMPLES - 1):
            if result.get("token") != crop.previous or "rgb" in result:
                break
            delay = max(0, started + MIN_INTERVAL - time.monotonic())
            if select.select([0], [], [], delay)[0]:
                break
            started = time.monotonic()
            result = session.read(crop)
    return result, started


def requests():
    pending = bytearray()
    deadline = time.monotonic() + IDLE_SECONDS
    while True:
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([0], [], [], left)[0]:
            return
        data = os.read(0, 4096)
        if not data:
            return
        parts = data.split(b"\n")
        for i, part in enumerate(parts):
            pending.extend(part[:MAX_LINE + 1 - len(pending)])
            if i < len(parts) - 1:
                yield bytes(pending)
                pending.clear()
                deadline = time.monotonic() + IDLE_SECONDS


def main():
    uid = os.geteuid()
    os.environ["XDG_RUNTIME_DIR"] = f"/run/user/{uid}"
    for key in tuple(os.environ):
        if key.startswith(("PIPEWIRE_", "GST_")):
            del os.environ[key]
    session = scanner = None
    last_read = 0.0
    try:
        for line in requests():
            # A native driver stuck in state negotiation or a blocked IPC writer
            # cannot leave the capture stream running indefinitely.
            signal.alarm(6)
            try:
                if uid == 0:
                    raise RuntimeError("小地图定位不能以 root 身份运行")
                quest = line == b"quest"
                crop = None if quest else parse_request(line)
                interval = .35 if quest else BURST_INTERVAL if crop and crop.pace == "turn" else MIN_INTERVAL
                delay = last_read + interval - time.monotonic()
                if delay > 0:
                    time.sleep(delay)
                last_read = time.monotonic()
                if quest:
                    if scanner is None:
                        import sys
                        from pathlib import Path
                        sys.path.insert(0, str(Path(__file__).resolve().parent))
                        from quest_capture import Scanner
                        scanner = Scanner()
                    if not session:
                        session = Capture()
                    result = session.read(None, scanner=scanner)
                elif crop is None:
                    # A probe must never start or keep a capture stream alive.
                    if session:
                        session.close()
                        session = None
                    Capture().close()
                    result = {"ok": True, "source": "gamescope"}
                else:
                    if not session:
                        session = Capture()
                    result, last_read = read_motion(session, crop, last_read)
            except (ValueError, RuntimeError, OSError) as exc:
                if session:
                    session.close()
                    session = None
                result = {"ok": False, "error": str(exc)[:180]}
            print(json.dumps(result, separators=(",", ":")), flush=True)
            del result
            signal.alarm(0)
    except BrokenPipeError:
        pass
    finally:
        if session:
            signal.alarm(2)
            session.close()
            signal.alarm(0)


if __name__ == "__main__":
    main()
