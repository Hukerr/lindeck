"""Local, in-memory HUD reader for the isolated capture worker."""
from __future__ import annotations

import ctypes as C
from pathlib import Path

from quest_marker import marker
from quest_ocr import Reader


def viewport(frame, width, height):
    """Gamescope can centre a 16:9 game inside the Deck's 16:10 screen."""
    pad = round((height - width * 9 / 16) / 2)
    if 4 <= pad <= height * .12:
        def dark(y):
            # Ignore the unused X byte, which can be 255 even in a black bar.
            offset = y * width * 4
            return all(max(frame[offset+x:offset+x+3]) <= 8 for x in range(0, width*4, 4*max(1,width//28)))

        if (all(dark(y) for y in (2, pad-3, height-pad+2, height-3))
                and not dark(pad+5) and not dark(height-pad-6)):
            return pad, height-2*pad
    return 0, height


class Scanner:
    def __init__(self, root=Path(__file__).resolve().parent):
        self.reader = Reader(root)

    def scan(self, frame, width, height):
        if not (640 <= width <= 4096 and 400 <= height <= 2160
                and len(frame) == width * height * 4):
            raise RuntimeError("任务识别支持 640×400 至 4K 的游戏画面")

        pad, active_height = viewport(frame, width, height)
        if pad:
            frame = frame[4*width*pad:4*width*(height-pad)]
            height = active_height

        def crop(l, t, r, b):
            x0, y0 = round(width*l), round(height*t)
            x1, y1 = round(width*r), round(height*b)
            strip = b"".join(frame[4*(i*width+x0):4*(i*width+x1)] for i in range(y0, y1))
            return self.reader.read(strip, x1-x0, y1-y0)

        # Read only the pinned HUD, not dialogues, chat, login or UID areas.
        lines = crop(.028, .20, .355, .395)
        # A list of quest names is not reliable evidence. Read the right-hand
        # details only if the corresponding button says it is actively tracked.
        controls = crop(.715, .863, .984, .971)
        active = any(any(k in t for k in ("停止追踪", "取消追踪", "停止跟踪")) and p > .83
                     for t, p in controls)
        if active:
            return {"ok": True, "page": True, "lines": crop(.44, .062, .948, .327)}
        if any("追踪" in t and p > .83 for t, p in controls):
            # Clear evidence from the old HUD without using the highlighted task.
            return {"ok": True, "page": True, "lines": []}
        # A clipped button may leave the active state unreadable. Remember
        # the detail title as a hint only. It must agree with the next HUD.
        if any("任务" in t and "任务区" not in t for t, _ in lines) and any(
                "进行中" in t and p > .87 for t, p in crop(.012, .004, .19, .07)):
            return {"ok": True, "page": "hint", "lines": crop(.44, .062, .948, .327)}
        direction = ""
        if lines and not any("任务区" in t for t, _ in lines):
            # Normalize scale, retain aspect. The marker finder sees pixels
            # only; no text extraction on the rest of the screen.
            h = 596
            w = min(1536, round(width*h/height))
            buf = self.reader.scale(frame, width, height, (0, 0, width, height), w, h)
            direction = marker(buf, w, h)
        return {"ok": True, "page": False, "lines": lines, "direction": direction}

    def read_buffer(self, gst, buf, width, height, map_info):
        if width > 4096 or height > 2160:
            raise RuntimeError("请将游戏画面设为 4K 或更低")
        if gst.gst_buffer_n_memory(buf) == 1 and gst.gst_buffer_map(buf, C.byref(map_info), 1):
            try:
                if not map_info.data or map_info.size != width * height * 4:
                    raise RuntimeError("任务画面不完整")
                # Keep the mapping alive only while consuming this frame.
                frame = (C.c_ubyte * map_info.size).from_address(map_info.data)
                with memoryview(frame).cast("B") as view:
                    return self.scan(view, width, height)
            finally:
                gst.gst_buffer_unmap(buf, C.byref(map_info))
        size = 4 * width * height
        local = C.create_string_buffer(size)
        if gst.gst_buffer_extract(buf, 0, local, size) != size:
            raise RuntimeError("任务画面取帧失败")
        return self.scan(local, width, height)
