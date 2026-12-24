"""Local PP-OCRv4 on a cropped BGRx quest ribbon. No Python native packages.

The process has one ORT environment and two CPU sessions. The ABI table is the
append-only OrtApi v20 in onnxruntime_c_api.h. Only the pinned files bundled
with this plugin are loaded. No custom operators, telemetry or image output.
"""
from __future__ import annotations

from array import array
import ctypes as C
from functools import lru_cache
from hashlib import sha256
from pathlib import Path

ASSETS = {
    "libonnxruntime.so.1.20.1": "be3dd32e78f6906fd4fa6208dbd296031fa1c3ffb42b40f706cf68d3de269f2b",
    "ch_PP-OCRv4_det_infer.onnx": "d2a7720d45a54257208b1e13e36a8479894cb74155a5efe29462512d42f49da9",
    "ch_PP-OCRv4_rec_infer.onnx": "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b",
}
P, S, I, N = C.c_void_p, C.c_char_p, C.c_int, C.c_size_t


class Runtime:
    def __init__(self, root):
        lib, det, rec = (root / name for name in ASSETS)
        for path in (lib, det, rec):
            if path.is_symlink() or sha256(path.read_bytes()).hexdigest() != ASSETS[path.name]:
                raise ValueError("识别组件校验失败，请重新安装完整插件")
        self.dll = C.CDLL(str(lib))
        self.dll.OrtGetApiBase.restype = C.POINTER(P)
        get_api = C.CFUNCTYPE(C.POINTER(P), C.c_uint32)(self.dll.OrtGetApiBase()[0])
        api = get_api(20)
        if not api:
            raise RuntimeError("任务识别组件版本不兼容")

        def bind(i, out, *args):
            return C.CFUNCTYPE(out, *args)(api[i])

        self.release = {i: bind(i, None, P) for i in (92, 93, 94, 95, 96, 99, 100)}
        self.calls = {i: bind(i, P, *args) for i, args in (
            (3, (I, S, P)), (6, (P,)), (7, (P, S, P, P)), (9, (P, P, P, P, N, P, N, P)),
            (10, (P,)), (23, (P, I)), (24, (P, I)), (25, (P, I)), (49, (P, P, N, P, N, I, P)),
            (51, (P, P)), (64, (P, P)), (65, (P, P)), (69, (I, I, P)),
        )}
        self.env, self.memory = P(), P()
        self.sessions = {}
        options = P()
        try:
            self.call(3, 3, b"lindeck", C.byref(self.env))
            self.call(6, self.env)
            self.call(69, 1, 0, C.byref(self.memory))
            self.call(10, C.byref(options))
            self.call(23, options, 99)
            self.call(24, options, 1)
            self.call(25, options, 1)
            for key, path in ((True, det), (False, rec)):
                session = P()
                self.call(7, self.env, bytes(path), options, C.byref(session))
                self.sessions[key] = session
        except BaseException:
            self.close()
            raise
        finally:
            self.release[100](options)
        # Last metadata field of this exact, hash-checked RapidOCR model.
        with rec.open("rb") as f:
            f.seek(-26249, 2)
            self.labels = [""] + f.read().decode().split("\n") + [" "]
        if len(self.labels) != 6625:
            raise ValueError("识别字典不匹配")

    def call(self, index, *args):
        status = self.calls[index](*args)
        if status:
            self.release[93](status)
            raise RuntimeError("本地文字识别失败")

    def close(self):
        for session in self.sessions.values():
            self.release[95](session)
        self.sessions.clear()
        self.release[94](self.memory)
        self.release[92](self.env)
        self.memory = self.env = None

    def infer(self, rgb, w, h, detect):
        planes = tensor(rgb, detect)
        size = len(planes)
        if size != 12 * w * h:
            raise ValueError("识别范围无效")
        shape = (C.c_int64 * 4)(1, 3, h, w)
        src, out, spec, data, n = P(), P(), P(), P(), N()
        name = S(b"x")
        target = S(b"sigmoid_0.tmp_0" if detect else b"softmax_11.tmp_0")
        try:
            self.call(49, self.memory, planes, size, shape, 4, 1, C.byref(src))
            self.call(9, self.sessions[detect], None, C.byref(name), C.byref(src), 1,
                      C.byref(target), 1, C.byref(out))
            self.call(65, out, C.byref(spec))
            self.call(64, spec, C.byref(n))
            if not (0 < n.value <= 3_000_000):
                raise ValueError("模型输出异常")
            self.call(51, out, C.byref(data))
            return C.string_at(data, n.value * 4)
        finally:
            self.release[99](spec)
            self.release[96](out)
            self.release[96](src)


@lru_cache(maxsize=4)
def tables(mean, std):
    lut = array("f", ((i / 255 - mean) / std for i in range(256))).tobytes()
    return tuple(lut[k::4] for k in range(4))


def tensor(pixels, detect):
    # Byte translations keep conversion to three float planes out of the Python pixel loop.
    out = bytearray(3 * len(pixels))
    for ch, (mean, std) in enumerate(zip((.485, .456, .406), (.229, .224, .225))):
        b = pixels[ch::4]
        for k, table in enumerate(tables(mean, std) if detect else tables(.5, .5)):
            i = len(pixels) * ch + k
            out[i:i+len(pixels):4] = b.translate(table)
    return bytes(out)


class Scaler:
    """Bilinear resizing via the platform Cairo already used by GTK."""
    def __init__(self):
        lib = C.CDLL("libcairo.so.2")
        self.lib = lib
        for method, restype, args in (
            ("image_surface_create_for_data", P, (P, I, I, I, I)),
            ("create", P, (P,)), ("destroy", None, (P,)), ("surface_destroy", None, (P,)),
            ("scale", None, (P, C.c_double, C.c_double)),
            ("set_source_surface", None, (P, P, C.c_double, C.c_double)),
            ("paint", None, (P,)), ("surface_flush", None, (P,)),
            ("get_source", P, (P,)), ("pattern_set_extend", None, (P, I)),
        ):
            f = getattr(lib, "cairo_" + method)
            f.restype = restype
            f.argtypes = args
            setattr(self, method, f)

    def resize(self, image, width, height, rect, w, h):
        x, y, dx, dy = rect
        if not (len(image) == width * height * 4 and 0 <= x < x+dx <= width
                and 0 <= y < y+dy <= height and 0 < w <= 1536 and 0 < h <= 800):
            raise ValueError("无效的识别尺寸")
        buf = C.create_string_buffer(w*h*4)
        source = image
        if isinstance(image, memoryview) and (image.readonly or not image.c_contiguous):
            source = image.tobytes()
        elif isinstance(image, (memoryview, bytearray)):
            source = (C.c_ubyte * len(image)).from_buffer(image)
        src = self.image_surface_create_for_data(source, 1, width, height, width * 4)
        dest = self.image_surface_create_for_data(buf, 1, w, h, w*4)
        ctx = self.create(dest)
        try:
            self.scale(ctx, w/dx, h/dy)
            self.set_source_surface(ctx, src, -x, -y)
            self.pattern_set_extend(self.get_source(ctx), 3)
            self.paint(ctx)
            self.surface_flush(dest)
            return buf.raw
        finally:
            self.destroy(ctx)
            self.surface_destroy(src)
            self.surface_destroy(dest)


def bands(indices, gap):
    start = prev = -100
    for i in indices:
        if i - prev > gap:
            if start >= 0:
                yield start, prev + 1
            start = i
        prev = i
    if start >= 0:
        yield start, prev + 1


def lines(data, width, height):
    if len(data) != width * height * 4:
        raise ValueError("文字位置解析失败")
    # Probabilities are positive little-endian floats. The high byte >= 0x3f means >= .5.
    mask = data[3::4].translate(bytes(i >= 63 for i in range(256)))
    rows = [mask[y:y+width] for y in range(0, len(mask), width)]
    for top, bottom in bands((j for j, row in enumerate(rows) if row.count(1) >= 5), 2):
        h = bottom - top
        if not 4 <= h <= height * .32:
            continue
        span = rows[top:bottom]
        xs = (x for x in range(width) if any(r[x] for r in span))
        for x, right in bands(xs, max(10, round(h*1.5))):
            if right - x < h or x > width * .6:
                continue
            left, y = max(0, x-round(h*.55)), max(0, top-round(h*.56))
            yield left, y, min(width, right+round(h*.55))-left, min(height, bottom+round(h*.56))-y


def decode(data, labels):
    count = len(labels)
    if len(data) % (count * 4):
        raise ValueError("文字输出维度异常")
    high = data[3::4]
    values = memoryview(data).cast("f")
    scores, text = [], []
    prev = None
    for i in range(0, len(high), count):
        row = high[i:i+count]
        # At most one CTC class can have probability strictly above 0.5.
        k = row.find(63)
        if k < 0:
            choices = values[i:i+count]
            k = max(range(count), key=choices.__getitem__)
        if k and k != prev:
            text.append(labels[k])
            scores.append(values[i+k])
        prev = k
    return "".join(text).strip(), round(sum(scores) / max(1, len(scores)), 3)


class Reader:
    def __init__(self, root=Path(__file__).resolve().parent):
        self.scale = Scaler().resize
        self.runtime = Runtime(root)

    def read(self, image, width, height):
        w, h = 512, max(96, min(224, round(height * 16 / width) * 32))
        detect = self.scale(image, width, height, (0, 0, width, height), w, h)
        locations = lines(self.runtime.infer(detect, w, h, True), w, h)
        result = []
        for rect in list(locations)[:6]:
            rw = min(1000, max(48, round(rect[2] * 48 / rect[3])))
            band = self.scale(detect, w, h, rect, rw, 48)
            text, confidence = decode(self.runtime.infer(band, rw, 48, False), self.runtime.labels)
            if len(text) >= 2 and confidence >= .48:
                result.append((text, confidence))
        return result
