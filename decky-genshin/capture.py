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
import json
import os
import select
import signal
import subprocess
import time
from typing import NamedTuple


IDLE_SECONDS = 6
MAX_LINE = 1024
MIN_INTERVAL = 1 / 3
NODE = "PipeWire:Interface:Node"
LINK = "PipeWire:Interface:Link"
CLIENT = f"LinDeckMinimap-{os.getpid()}"


class Crop(NamedTuple):
    x: float
    y: float
    width: float
    height: float
    size: int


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
    if data.keys() - {"x", "y", "width", "height", "size"}:
        raise ValueError("取帧参数无效")
    x, y, w, h = (data.get(k) for k in ("x", "y", "width", "height"))
    size = data.get("size", 192)
    if not (all(type(n) in (int, float) and 0 <= n <= 1 for n in (x, y, w, h))
            and 0.03 <= w <= 0.35 and 0.03 <= h <= 0.40
            and x + w <= 0.45 and y + h <= 0.48):
        raise ValueError("请将小地图取景框限制在屏幕左上角")
    if type(size) is not int or not 96 <= size <= 256:
        raise ValueError("小地图输出边长应在 96 到 256 像素之间")
    return Crop(x, y, w, h, size)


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


def crop_rgb(crop: Crop, width: int, height: int, read_row) -> bytes:
    """Sample pixel centers directly in the source. Copy only the selected rows/columns."""
    left, top = round(crop.x * width), round(crop.y * height)
    w, h = round(crop.width * width), round(crop.height * height)
    size = crop.size
    # Each row is BGRx. Skip padding and select RGB in a single indexing pass.
    columns = [4 * ((2 * x + 1) * w // (2 * size)) + channel
               for x in range(size) for channel in (2, 1, 0)]
    rgb = bytearray()
    previous = -1
    for y in range(size):
        row = top + (2 * y + 1) * h // (2 * size)
        if row != previous:
            pixels = read_row((row * width + left) * 4, w * 4)
            if len(pixels) != w * 4:
                raise RuntimeError("小地图视频帧不完整")
            selected = bytes(map(pixels.__getitem__, columns))
            previous = row
        rgb.extend(selected)
    return bytes(rgb)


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

    def read(self, crop: Crop) -> dict:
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

            def read_row(offset, length):
                row = C.create_string_buffer(length)
                if gst.gst_buffer_extract(buf, offset, row, length) != length:
                    raise RuntimeError("小地图取帧失败")
                return row.raw

            rgb = crop_rgb(crop, w.value, h.value, read_row)
            return {"ok": True, "width": crop.size, "height": crop.size,
                    "screen_width": w.value, "screen_height": h.value,
                    "rgb": base64.b64encode(rgb).decode("ascii")}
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
    session = None
    next_read = 0.0
    try:
        for line in requests():
            # A native driver stuck in state negotiation or a blocked IPC writer
            # cannot leave the capture stream running indefinitely.
            signal.alarm(6)
            try:
                if uid == 0:
                    raise RuntimeError("小地图定位不能以 root 身份运行")
                crop = parse_request(line)
                delay = next_read - time.monotonic()
                if delay > 0:
                    time.sleep(delay)
                next_read = time.monotonic() + MIN_INTERVAL
                if crop is None:
                    # A probe must never start or keep a capture stream alive.
                    if session:
                        session.close()
                        session = None
                    Capture().close()
                    result = {"ok": True, "source": "gamescope"}
                else:
                    if not session:
                        session = Capture()
                    result = session.read(crop)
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
