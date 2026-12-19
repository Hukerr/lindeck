"""Unprivileged Gamescope HUD. One image or layer update and one reply per JSON line.

Only our own X11 window is painted. The compositor reads GAMESCOPE_EXTERNAL_OVERLAY
on its primary Xwayland server and composites this plane in output pixels.
See https://github.com/ValveSoftware/gamescope/blob/master/src/steamcompmgr.cpp
"""

from __future__ import annotations

import base64
import ctypes as C
import json
import math
import os
import re
import select
import struct
from typing import NamedTuple


IMAGE_SIZE = (360, 510)
MAX_LINE = 1 << 20  # Even an uncompressible RGBA frame fits after base64 encoding.


class Scene(NamedTuple):
    draw: list
    put: dict


def parse_scene(value) -> Scene:
    # Positions are projected on the client. Only bounded PNGs and local
    # canvas transforms enter Cairo. There is no path, font or URL input.
    poses, put = value.get("draw"), value.get("put", [])
    if (value.keys() - {"draw", "put"} or not isinstance(poses, str)
            or not 8 <= len(poses) <= 376 or not isinstance(put, list) or len(put) > 40):
        raise ValueError("浮窗图层数量无效")
    data = base64.b64decode(poses, validate=True)
    slots, draw = set(), []
    offset = 0
    # Mirrored by Layers.place. Seven-bit slot, signed x/y, optional
    # rotation indicated by the high bit, plus displayed width for slot 0.
    try:
        while offset < len(data):
            flags, x, y = struct.unpack_from(">Bhh", data, offset)
            offset += 5
            slot = flags & 127
            item = [slot, x, y]
            if flags & 128:
                item.append(struct.unpack_from(">h", data, offset)[0])
                offset += 2
            if slot == 0:
                width = struct.unpack_from(">H", data, offset)[0]
                offset += 2
                if draw or len(item) != 4 or not 1 <= width <= 4096:
                    raise ValueError("浮窗地形范围无效")
                item.append(width)
            if len(draw) >= 40 or any(abs(n) > 8192 for n in item):
                raise ValueError("浮窗图层坐标无效")
            draw.append(item)
            slots.add(slot)
    except struct.error as exc:
        raise ValueError("浮窗图层位置不完整") from exc
    images = {}
    for pair in put:
        if (not isinstance(pair, list) or len(pair) != 2 or type(pair[0]) is not int
                or pair[0] not in slots or pair[0] in images or not isinstance(pair[1], str)):
            raise ValueError("浮窗图层编号无效")
        slot = pair[0]
        raw = base64.b64decode(pair[1], validate=True)
        if len(raw) < 33 or raw[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR":
            raise ValueError("浮窗图层需要 PNG")
        width, height = struct.unpack_from(">II", raw, 16)
        limit = ((400, 400), (360, 360), (360, 162))[slot] if slot < 3 else (340, 128)
        if (not 0 < width <= limit[0] or not 0 < height <= limit[1]
                or (slot == 0 and (width, height) != limit)
                or (slot >= 3 and width*height > 12000)):
            raise ValueError("浮窗图层尺寸无效")
        images[slot] = (raw, width, height)
    return Scene(draw, images)


class Frame(NamedTuple):
    png: bytes | Scene
    position: str
    size: str
    opacity: float


def parse_frame(line: bytes) -> Frame:
    if len(line) > MAX_LINE:
        raise ValueError("浮窗图片过大")
    data = json.loads(line)
    if not isinstance(data, dict) or not isinstance(data.get("png"), (str, dict)):
        raise ValueError("缺少浮窗 PNG")
    position = data.get("position", "right")
    size = data.get("size", "small")
    opacity = data.get("opacity", 1.0)
    if position not in ("left", "center", "right") or size not in ("small", "large"):
        raise ValueError("浮窗位置或大小无效")
    if type(opacity) not in (int, float) or not 0.5 <= opacity <= 1.0:
        raise ValueError("浮窗透明度必须在 0.5 到 1 之间")
    if isinstance(data["png"], dict):
        return Frame(parse_scene(data["png"]), position, size, float(opacity))
    png = base64.b64decode(data["png"], validate=True)
    # Bound decoded dimensions before passing the stream to libpng via Cairo.
    if (len(png) < 33 or png[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"
            or struct.unpack_from(">II", png, 16) != IMAGE_SIZE):
        raise ValueError("浮窗需要 360×510 PNG 图片")
    return Frame(png, position, size, float(opacity))


def placement(width: int, height: int, position: str, size: str) -> tuple[int, int, float]:
    """Scale uniformly, capping height on ultrawide displays."""
    if width <= 0 or height <= 0:
        raise ValueError("屏幕尺寸无效")
    scale = min(width * 0.1875 / IMAGE_SIZE[0], height * 0.425 / IMAGE_SIZE[1])
    if size == "large":
        scale *= 1.30
    # Leave room for the party portraits on the right and the top icons.
    padding = round(min(width * 0.10, height * 0.16))
    space = width - round(IMAGE_SIZE[0] * scale)
    x = {"left": padding, "center": space // 2, "right": space - padding}[position]
    return x, round(height * (0.115 if position == "right" else 0.085)), scale


def display_candidates(display: str | None) -> tuple[str, ...]:
    # Never connect to a remote X server. :0 is SteamOS's usual primary Xwayland.
    if display and re.fullmatch(r"(?:unix)?:\d+(?:\.\d+)?", display) and display != ":0":
        return display, ":0"
    return (":0",)


# Xlib uses unsigned long for XIDs and 32-bit property elements, including on LP64.
Ptr, Int, UInt, XID, Double = C.c_void_p, C.c_int, C.c_uint, C.c_ulong, C.c_double
PInt, PUInt, PXID = C.POINTER(Int), C.POINTER(UInt), C.POINTER(XID)
PngRead = C.CFUNCTYPE(Int, Ptr, Ptr, UInt)
XErrorHandler = C.CFUNCTYPE(Int, Ptr, Ptr)
XA_CARDINAL = 6
EXPOSE, CONFIGURE_NOTIFY = 12, 22
EXPOSURE_MASK, STRUCTURE_NOTIFY_MASK = 1 << 15, 1 << 17


class VisualInfo(C.Structure):
    _fields_ = [
        ("visual", Ptr), ("visualid", XID), ("screen", Int), ("depth", Int), ("class_", Int),
        ("red_mask", XID), ("green_mask", XID), ("blue_mask", XID),
        ("colormap_size", Int), ("bits_per_rgb", Int),
    ]


class WindowAttributes(C.Structure):
    _fields_ = [
        ("background_pixmap", XID), ("background_pixel", XID),
        ("border_pixmap", XID), ("border_pixel", XID),
        ("bit_gravity", Int), ("win_gravity", Int), ("backing_store", Int),
        ("backing_planes", XID), ("backing_pixel", XID), ("save_under", Int),
        ("event_mask", C.c_long), ("do_not_propagate_mask", C.c_long),
        ("override_redirect", Int), ("colormap", XID), ("cursor", XID),
    ]


class XEvent(C.Union):
    _fields_ = [("type", Int), ("pad", C.c_long * 24)]


def bind(library, name, result, *args):
    function = getattr(library, name)
    function.argtypes = args
    function.restype = result


def libraries():
    x = C.CDLL("libX11.so.6")
    shape = C.CDLL("libXext.so.6")
    cairo = C.CDLL("libcairo.so.2")
    bind(x, "XOpenDisplay", Ptr, C.c_char_p)
    bind(x, "XCloseDisplay", Int, Ptr)
    bind(x, "XDefaultScreen", Int, Ptr)
    bind(x, "XRootWindow", XID, Ptr, Int)
    bind(x, "XConnectionNumber", Int, Ptr)
    bind(x, "XInternAtom", XID, Ptr, C.c_char_p, Int)
    bind(x, "XGetWindowProperty", Int, Ptr, XID, XID, C.c_long, C.c_long, Int, XID,
         PXID, PInt, PXID, PXID, C.POINTER(Ptr))
    bind(x, "XFree", Int, Ptr)
    bind(x, "XGetGeometry", Int, Ptr, XID, PXID, PInt, PInt, PUInt, PUInt, PUInt, PUInt)
    bind(x, "XMatchVisualInfo", Int, Ptr, Int, Int, Int, C.POINTER(VisualInfo))
    bind(x, "XCreateColormap", XID, Ptr, XID, Ptr, Int)
    bind(x, "XFreeColormap", Int, Ptr, XID)
    bind(x, "XCreateWindow", XID, Ptr, XID, Int, Int, UInt, UInt, UInt, Int, UInt, Ptr,
         XID, C.POINTER(WindowAttributes))
    bind(x, "XChangeProperty", Int, Ptr, XID, XID, XID, Int, Int, Ptr, Int)
    bind(x, "XSelectInput", Int, Ptr, XID, C.c_long)
    bind(x, "XSetErrorHandler", Ptr, Ptr)
    bind(x, "XSync", Int, Ptr, Int)
    bind(x, "XMapRaised", Int, Ptr, XID)
    bind(x, "XResizeWindow", Int, Ptr, XID, UInt, UInt)
    bind(x, "XPending", Int, Ptr)
    bind(x, "XNextEvent", Int, Ptr, C.POINTER(XEvent))
    bind(x, "XDestroyWindow", Int, Ptr, XID)
    bind(shape, "XShapeQueryVersion", Int, Ptr, PInt, PInt)
    bind(shape, "XShapeCombineRectangles", None, Ptr, XID, Int, Int, Int, Ptr, Int, Int, Int)
    bind(cairo, "cairo_image_surface_create_from_png_stream", Ptr, PngRead, Ptr)
    bind(cairo, "cairo_xlib_surface_create", Ptr, Ptr, XID, Ptr, Int, Int)
    bind(cairo, "cairo_xlib_surface_set_size", None, Ptr, Int, Int)
    bind(cairo, "cairo_image_surface_create", Ptr, Int, Int, Int)
    bind(cairo, "cairo_identity_matrix", None, Ptr)
    bind(cairo, "cairo_mask_surface", None, Ptr, Ptr, Double, Double)
    bind(cairo, "cairo_arc", None, Ptr, Double, Double, Double, Double, Double)
    bind(cairo, "cairo_rectangle", None, Ptr, Double, Double, Double, Double)
    bind(cairo, "cairo_clip", None, Ptr)
    bind(cairo, "cairo_save", None, Ptr)
    bind(cairo, "cairo_restore", None, Ptr)
    bind(cairo, "cairo_rotate", None, Ptr, Double)
    bind(cairo, "cairo_set_source_rgb", None, Ptr, Double, Double, Double)
    bind(cairo, "cairo_surface_get_content", Int, Ptr)
    bind(cairo, "cairo_surface_status", Int, Ptr)
    bind(cairo, "cairo_surface_flush", None, Ptr)
    bind(cairo, "cairo_surface_destroy", None, Ptr)
    bind(cairo, "cairo_create", Ptr, Ptr)
    bind(cairo, "cairo_status", Int, Ptr)
    bind(cairo, "cairo_destroy", None, Ptr)
    bind(cairo, "cairo_set_operator", None, Ptr, Int)
    bind(cairo, "cairo_translate", None, Ptr, Double, Double)
    bind(cairo, "cairo_scale", None, Ptr, Double, Double)
    bind(cairo, "cairo_set_source_surface", None, Ptr, Ptr, Double, Double)
    bind(cairo, "cairo_get_source", Ptr, Ptr)
    bind(cairo, "cairo_pattern_set_filter", None, Ptr, Int)
    bind(cairo, "cairo_paint", None, Ptr)
    bind(cairo, "cairo_paint_with_alpha", None, Ptr, Double)
    return x, shape, cairo


def root_cardinal(x, display, root, name: bytes) -> int | None:
    atom = x.XInternAtom(display, name, True)
    if not atom:
        return None
    kind, fmt, count, remaining, data = XID(), Int(), XID(), XID(), Ptr()
    try:
        result = x.XGetWindowProperty(
            display, root, atom, 0, 1, False, XA_CARDINAL, C.byref(kind), C.byref(fmt),
            C.byref(count), C.byref(remaining), C.byref(data),
        )
        if result == 0 and kind.value == XA_CARDINAL and fmt.value == 32 and count.value == 1 and data:
            return C.cast(data, PXID)[0]
        return None
    finally:
        if data:
            x.XFree(data)


class Overlay:
    def __init__(self):
        if os.geteuid() == 0:
            raise RuntimeError("浮窗不能以 root 身份运行")
        self.x, self.shape, self.cairo = libraries()
        self.display = self.window = self.colormap = self.image = self.surface = None
        self.frame = None
        self.layers = {}
        self.mask = None
        self.bounds = None
        self.backing = IMAGE_SIZE
        self.failed = False
        self.error_handler = XErrorHandler(self._xerror)
        self.previous_handler = self.x.XSetErrorHandler(self.error_handler)
        try:
            self._connect()
            self._create_window()
        except Exception:
            self.close()
            raise

    def _xerror(self, _display, _event):
        self.failed = True
        return 0

    def _sync(self):
        self.x.XSync(self.display, False)
        if self.failed:
            raise RuntimeError("Gamescope 浮窗显示失败，请检查游戏模式会话")

    def _connect(self):
        x = self.x
        for candidate in display_candidates(os.environ.get("DISPLAY")):
            display = x.XOpenDisplay(candidate.encode("ascii"))
            if not display:
                continue
            screen = x.XDefaultScreen(display)
            root = x.XRootWindow(display, screen)
            server = root_cardinal(x, display, root, b"GAMESCOPE_XWAYLAND_SERVER_ID")
            overlay_atom = x.XInternAtom(display, b"GAMESCOPE_EXTERNAL_OVERLAY", True)
            if overlay_atom and (server == 0 or (
                    server is None and root_cardinal(x, display, root, b"GAMESCOPE_PID"))):
                self.display, self.screen, self.root = display, screen, root
                self.overlay_atom = overlay_atom
                self.fd = x.XConnectionNumber(display)
                return
            x.XCloseDisplay(display)
        raise RuntimeError("无法连接 Gamescope 主显示，请切换到 Steam 游戏模式")

    def _geometry(self):
        root, x, y, width, height, border, depth = XID(), Int(), Int(), UInt(), UInt(), UInt(), UInt()
        if not self.x.XGetGeometry(self.display, self.root, C.byref(root), C.byref(x), C.byref(y),
                                   C.byref(width), C.byref(height), C.byref(border), C.byref(depth)):
            raise RuntimeError("无法读取游戏模式屏幕尺寸")
        return width.value, height.value

    def _create_window(self):
        x, d = self.x, self.display
        major, minor = Int(), Int()
        if not self.shape.XShapeQueryVersion(d, C.byref(major), C.byref(minor)) or (
                major.value, minor.value) < (1, 1):
            raise RuntimeError("X11 不支持点击穿透，已取消显示浮窗")
        info = VisualInfo()
        if not x.XMatchVisualInfo(d, self.screen, 32, 4, C.byref(info)):  # TrueColor
            raise RuntimeError("当前显示不支持 32 位透明窗口")
        self.visual = info.visual
        self.colormap = x.XCreateColormap(d, self.root, self.visual, 0)
        attrs = WindowAttributes(override_redirect=1, event_mask=EXPOSURE_MASK, colormap=self.colormap)
        # CWBackPixel | CWBorderPixel | CWOverrideRedirect | CWEventMask | CWColormap
        mask = (1 << 1) | (1 << 3) | (1 << 9) | (1 << 11) | (1 << 13)
        x.XSelectInput(d, self.root, STRUCTURE_NOTIFY_MASK)
        self.dimensions = self._geometry()
        self.window = x.XCreateWindow(d, self.root, 0, 0, *self.dimensions, 0, 32, 1,
                                      self.visual, mask, C.byref(attrs))
        x.XChangeProperty(d, self.window, self.overlay_atom, XA_CARDINAL, 32, 0, C.byref(XID(1)), 1)
        # ICCCM WM_HINTS: InputHint is set and input is false. No key or pointer events.
        hints = x.XInternAtom(d, b"WM_HINTS", False)
        x.XChangeProperty(d, self.window, hints, hints, 32, 0, (XID * 9)(1, 0), 9)
        # ShapeInput, ShapeSet, zero rectangles. Check server errors before mapping.
        self.shape.XShapeCombineRectangles(d, self.window, 2, 0, 0, None, 0, 0, 0)
        self._sync()
        self.surface = self.cairo.cairo_xlib_surface_create(d, self.window, self.visual, *self.dimensions)
        # A 32-bit visual alone doesn't guarantee a usable alpha channel.
        if (self.cairo.cairo_surface_status(self.surface)
                or self.cairo.cairo_surface_get_content(self.surface) != 0x3000):  # COLOR_ALPHA
            raise RuntimeError("Cairo 无法创建透明浮窗")

    def _decode(self, png):
        offset = 0

        @PngRead
        def read_png(_closure, dest, length):
            nonlocal offset
            if offset + length > len(png):
                return 10  # CAIRO_STATUS_READ_ERROR
            C.memmove(dest, png[offset:offset + length], length)
            offset += length
            return 0

        image = self.cairo.cairo_image_surface_create_from_png_stream(read_png, None)
        if self.cairo.cairo_surface_status(image):
            self.cairo.cairo_surface_destroy(image)
            raise ValueError("无法解码浮窗 PNG")
        return image

    def _circle_mask(self, backing):
        c = self.cairo
        width, height = backing
        # The circle is fixed in screen space. Build a single antialiased
        # A8 mask per backing size and reuse it as the terrain rotates.
        # Match Cairo's clip bounds in whole device pixels.
        left = int(13.5 * width / IMAGE_SIZE[0])
        top = int(6 * height / IMAGE_SIZE[1])
        bottom = math.ceil(339 * height / IMAGE_SIZE[1])
        mask = c.cairo_image_surface_create(2, width - 2 * left, bottom - top)
        ctx = c.cairo_create(mask)
        try:
            c.cairo_translate(ctx, -left, -top)
            c.cairo_scale(ctx, width / IMAGE_SIZE[0], height / IMAGE_SIZE[1])
            c.cairo_arc(ctx, 180, 172.5, 166.5, 0, 6.284)
            c.cairo_clip(ctx)
            c.cairo_paint(ctx)
            if c.cairo_status(ctx) or c.cairo_surface_status(mask):
                c.cairo_surface_destroy(mask)
                raise RuntimeError("无法创建圆形地图蒙版")
            return mask, left, top
        finally:
            c.cairo_destroy(ctx)

    def _compose(self, scene, scale):
        c = self.cairo
        for slot, (raw, width, height) in scene.put.items():
            new = self._decode(raw)
            if slot in self.layers:
                c.cairo_surface_destroy(self.layers[slot][0])
            self.layers[slot] = (new, width, height)
        # Compose at the native HUD size. A 1:1 X11 copy avoids resampling
        # the full backing surface and keeps the upload below a third of a
        # MiB on the built-in display. Bound memory on external displays.
        backing = tuple(max(1, round(n * min(1.5, scale))) for n in IMAGE_SIZE)
        if not self.image or not isinstance(self.frame.png, Scene) or self.backing != backing:
            if self.image:
                c.cairo_surface_destroy(self.image)
            if self.mask:
                c.cairo_surface_destroy(self.mask[0])
                self.mask = None
            self.backing = backing
            self.image = c.cairo_image_surface_create(0, *backing)  # ARGB32
        ctx = c.cairo_create(self.image)
        try:
            c.cairo_scale(ctx, backing[0]/IMAGE_SIZE[0], backing[1]/IMAGE_SIZE[1])
            c.cairo_set_operator(ctx, 0)
            c.cairo_paint(ctx)
            c.cairo_set_operator(ctx, 2)
            for item in scene.draw:
                slot, x, y = item[:3]
                if slot not in self.layers:
                    raise ValueError("浮窗需要重新加载图层")
                image, width, height = self.layers[slot]
                c.cairo_save(ctx)
                if slot == 0:
                    if not self.mask:
                        self.mask = self._circle_mask(backing)
                    c.cairo_save(ctx)
                    c.cairo_identity_matrix(ctx)
                    c.cairo_set_source_rgb(ctx, 16/255, 34/255, 49/255)
                    c.cairo_mask_surface(ctx, *self.mask)
                    c.cairo_restore(ctx)
                c.cairo_translate(ctx, x, y)
                if len(item) >= 4:
                    c.cairo_rotate(ctx, item[3]/1000)
                if slot == 0:
                    c.cairo_scale(ctx, item[4]/width, item[4]/height)
                c.cairo_set_source_surface(ctx, image, -width/2, -height/2)
                # GOOD can run a convolution for every 1.5x label and rim.
                # Bilinear keeps the antialiased edges on rotating markers.
                c.cairo_pattern_set_filter(c.cairo_get_source(ctx), 4)  # CAIRO_FILTER_BILINEAR
                if slot == 0:
                    c.cairo_identity_matrix(ctx)
                    c.cairo_mask_surface(ctx, *self.mask)
                else:
                    c.cairo_paint(ctx)
                c.cairo_restore(ctx)
            if c.cairo_status(ctx) or c.cairo_surface_status(self.image):
                raise RuntimeError("浮窗图层合成失败")
        finally:
            c.cairo_destroy(ctx)

    def update(self, frame: Frame):
        if isinstance(frame.png, Scene):
            self._compose(frame.png, placement(*self.dimensions, frame.position, frame.size)[2])
        elif not self.frame or frame.png != self.frame.png:
            image = self._decode(frame.png)
            if self.image:
                self.cairo.cairo_surface_destroy(self.image)
            self.image = image
            self.backing = IMAGE_SIZE
        if self.frame is None:
            self.x.XMapRaised(self.display, self.window)
        self.frame = frame
        self._paint()

    def _paint(self):
        c, frame = self.cairo, self.frame
        x, y, scale = placement(*self.dimensions, frame.position, frame.size)
        ctx = c.cairo_create(self.surface)
        try:
            # With fixed placement, touch only the HUD rectangle. Clear the
            # whole transparent plane on startup, a move, or a screen resize.
            bounds = (self.dimensions, x, y, scale)
            if bounds == self.bounds:
                c.cairo_rectangle(ctx, x-2, y-2, IMAGE_SIZE[0]*scale+4, IMAGE_SIZE[1]*scale+4)
                c.cairo_clip(ctx)
            self.bounds = bounds
            if frame.opacity < 1:
                c.cairo_set_operator(ctx, 0)  # CLEAR, including the previous position
                c.cairo_paint(ctx)
                c.cairo_set_operator(ctx, 2)  # OVER, premultiplied ARGB
            else:
                c.cairo_set_operator(ctx, 1)  # SOURCE also replaces transparent pixels
            c.cairo_translate(ctx, x, y)
            c.cairo_scale(ctx, scale*IMAGE_SIZE[0]/self.backing[0], scale*IMAGE_SIZE[1]/self.backing[1])
            c.cairo_set_source_surface(ctx, self.image, 0, 0)
            c.cairo_paint_with_alpha(ctx, frame.opacity)
            c.cairo_surface_flush(self.surface)
            if c.cairo_status(ctx) or c.cairo_surface_status(self.surface):
                raise RuntimeError("Cairo 绘制浮窗失败")
        finally:
            c.cairo_destroy(ctx)
        self._sync()

    def events(self):
        event = XEvent()
        while self.x.XPending(self.display):
            resize = repaint = False
            while self.x.XPending(self.display):
                self.x.XNextEvent(self.display, C.byref(event))
                resize |= event.type == CONFIGURE_NOTIFY
                repaint |= event.type == EXPOSE
            if resize:
                dimensions = self._geometry()
                if dimensions != self.dimensions:
                    self.dimensions = dimensions
                    self.x.XResizeWindow(self.display, self.window, *dimensions)
                    self.cairo.cairo_xlib_surface_set_size(self.surface, *dimensions)
                    repaint = True
            if repaint and self.frame:
                self._paint()

    def close(self):
        for image, _, _ in self.layers.values():
            self.cairo.cairo_surface_destroy(image)
        self.layers.clear()
        if self.mask:
            self.cairo.cairo_surface_destroy(self.mask[0])
            self.mask = None
        if self.image:
            self.cairo.cairo_surface_destroy(self.image)
        if self.surface:
            self.cairo.cairo_surface_destroy(self.surface)
        if self.window:
            self.x.XDestroyWindow(self.display, self.window)
        if self.colormap:
            self.x.XFreeColormap(self.display, self.colormap)
        if self.display:
            self.x.XCloseDisplay(self.display)
        self.x.XSetErrorHandler(self.previous_handler)


def requests(overlay):
    """Wait for stdin or X events without polling. Drain oversized lines with bounded memory."""
    pending = bytearray()
    while True:
        if overlay is not None:
            overlay.events()
        fds = [0] if overlay is None else [0, overlay.fd]
        readable, _, _ = select.select(fds, [], [])
        if 0 not in readable:
            continue
        chunk = os.read(0, 65536)
        if not chunk:
            return
        parts = chunk.split(b"\n")
        for index, part in enumerate(parts):
            pending.extend(part[:MAX_LINE + 1 - len(pending)])
            if index < len(parts) - 1:
                overlay = yield bytes(pending)
                pending.clear()


def main():
    overlay = None
    lines = requests(None)
    try:
        line = next(lines, None)
        while line is not None:
            try:
                frame = parse_frame(line)
                if overlay is None:
                    overlay = Overlay()
                overlay.update(frame)
                response = {"ok": True}
            except (ValueError, OSError, RuntimeError, AttributeError) as exc:
                response = {"ok": False, "error": str(exc)[:240]}
            print(json.dumps(response, separators=(",", ":")), flush=True)
            try:
                line = lines.send(overlay)
            except StopIteration:
                break
    except BrokenPipeError:
        pass
    finally:
        if overlay:
            overlay.close()


if __name__ == "__main__":
    main()
