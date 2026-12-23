"""Touch layout and GTK event loop. All coordinates are GTK logical pixels."""
import ctypes as C
from collections import deque
from dataclasses import dataclass
from functools import lru_cache
import os
import time

import desktop as ui
from desktop import P, I, S, D, bind
from keyboard import Keyboard
from pinyin import Pinyin


cairo = C.CDLL("libcairo.so.2")
pango = C.CDLL("libpangocairo-1.0.so.0")
rgb = bind(cairo, "cairo_set_source_rgb", None, P, D, D, D)
new_path = bind(cairo, "cairo_new_path", None, P)
arc = bind(cairo, "cairo_arc", None, P, D, D, D, D, D)
move_to = bind(cairo, "cairo_move_to", None, P, D, D)
fill = bind(cairo, "cairo_fill", None, P)
paint = bind(cairo, "cairo_paint", None, P)
layout_new = bind(pango, "pango_cairo_create_layout", P, P)
layout_draw = bind(pango, "pango_cairo_show_layout", None, P, P)
font_new = bind(pango, "pango_font_description_from_string", P, S)
font_size = bind(pango, "pango_font_description_set_absolute_size", None, P, D)
font_free = bind(pango, "pango_font_description_free", None, P)
set_font = bind(pango, "pango_layout_set_font_description", None, P, P)
set_text = bind(pango, "pango_layout_set_text", None, P, S, I)
set_width = bind(pango, "pango_layout_set_width", None, P, I)
set_ellipsis = bind(pango, "pango_layout_set_ellipsize", None, P, I)
layout_size = bind(pango, "pango_layout_get_pixel_size", None, P, P, P)
unref = bind(pango, "g_object_unref", None, P)

BASE = "121925"
COLORS = {
    "key": ("39465a", "f9fbff"),
    "space": ("44536a", "f9fbff"),
    "accent": ("83e4df", "0c343b"),
    "active": ("28535f", "93f4ed"),
    "tool": ("253246", "d2dfee"),
    "digit": ("1e293a", "d0dff0"),
    "empty": (BASE, BASE),
    "first": ("1c404b", "94f7f0"),
    "word": ("1c293c", "f9fbff"),
    "display": (BASE, "93f4ed"),
    "notice": (BASE, "ffd597"),
}


@lru_cache(maxsize=32)
def color(value):
    return tuple(int(value[i:i+2], 16)/255 for i in (0, 2, 4))


def tile(ctx, x, y, w, h, radius, bg):
    new_path(ctx)
    rgb(ctx, *color(bg))
    half_pi = 1.57079632679
    for k, (a, b) in enumerate(((x+w-radius, y+h-radius), (x+radius, y+h-radius),
                                (x+radius, y+radius), (x+w-radius, y+radius))):
        arc(ctx, a, b, radius, k * half_pi, (k+1) * half_pi)
    fill(ctx)


def geometry(area, top, folded):
    x, y, width, height = area
    w = min(width, 1280)
    h = min(height, 412, max(272, round(height * .46)))
    if folded:
        return x + width - 84, y + (12 if top else height - 70), 76, 62
    return x + (width - w)//2, y if top else y + height - h, w, h


def boxes(rows, width, height):
    step = (height - 8) / len(rows)
    for r, row in enumerate(rows):
        unit = (width - 8) / sum(k.weight for k in row)
        left = 4
        for k in row:
            right = left + k.weight * unit
            top = round(4 + r * step)
            yield k, round(left), top, round(right) - round(left), round(4 + (r+1)*step) - top
            left = right


def render(ctx, cells, pressed):
    rgb(ctx, *color(BASE))
    paint(ctx)
    layout = layout_new(ctx)
    font = font_new(b"Sans Medium")
    try:
        for k, x, y, w, h in cells:
            if not k.label:
                continue
            bg, fg = COLORS[k.color]
            if k.action and k.action in pressed:
                bg, fg = "99f3ec", "12333b"
            if bg != BASE:
                tile(ctx, x+3, y+3, w-6, h-6, min(11, h//5, w//5), bg)
            if not k.action and k.color == "tool":
                fg = "65768c"
            px = min(29, h * (.48 if len(k.label) == 1 and k.color != "digit" else .36))
            display = k.color in ("notice", "display")
            if not display:
                px = min(px, (w-13) / max(1, len(k.label) * (.6 if k.label.isascii() else 1)))
            font_size(font, max(14, px) * 1024)
            set_font(layout, font)
            set_width(layout, (w-14) * 1024)
            set_ellipsis(layout, 1 if display else 3)
            set_text(layout, k.label.encode("utf-8"), -1)
            tw, th = I(), I()
            layout_size(layout, C.byref(tw), C.byref(th))
            rgb(ctx, *color(fg))
            move_to(ctx, x+(12 if display else (w-tw.value)//2), y+(h-th.value)//2)
            layout_draw(ctx, layout)
    finally:
        font_free(font)
        unref(layout)


# Keep one backing surface per visible keyboard. Most taps change the preview,
# the candidates and one key. The unchanged letter keys need no shaping work.
surface_new = bind(cairo, "cairo_image_surface_create", P, I, I, I)
surface_scale = bind(cairo, "cairo_surface_set_device_scale", None, P, D, D)
surface_free = bind(cairo, "cairo_surface_destroy", None, P)
set_source = bind(cairo, "cairo_set_source_surface", None, P, P, D, D)
context_new = bind(cairo, "cairo_create", P, P)
context_free = bind(cairo, "cairo_destroy", None, P)
rectangle = bind(cairo, "cairo_rectangle", None, P, D, D, D, D)
clip = bind(cairo, "cairo_clip", None, P)
widget_scale = bind(ui.gtk, "gtk_widget_get_scale_factor", I, P)


class Frame:
    def __init__(self, width, height, scale):
        self.surface = surface_new(0, width * scale, height * scale)
        surface_scale(self.surface, scale, scale)
        self.previous = {}
        self.pressed = set()

    def close(self):
        if self.surface:
            surface_free(self.surface)
            self.surface = None

    def show(self, ctx, cells, pressed):
        current = {cell[1:]: cell[0] for cell in cells}
        toggled = pressed ^ self.pressed
        changed = [c for c in cells if self.previous.get(c[1:]) != c[0]
                   or c[0].action in toggled]
        if changed:
            buf = context_new(self.surface)
            try:
                if self.previous:
                    for _, x, y, w, h in changed:
                        rectangle(buf, x, y, w, h)
                    clip(buf)
                render(buf, changed, pressed)
            finally:
                context_free(buf)
        self.previous, self.pressed = current, pressed
        set_source(ctx, self.surface, 0, 0)
        paint(ctx)


@dataclass
class Touch:
    action: str
    at: float
    x: float
    y: float
    pinyin: bool
    buffering: bool
    target: tuple
    rect: tuple
    swiped: bool = False
    done: bool = False
    choice: object = None
    repeating: bool = False
    steps: int = 0


class Panel:
    def __init__(self, packed, portal):
        self.window = ui.popup()
        self.typing = ui.Typing(self.window, portal)
        self.kb = Keyboard(Pinyin(packed), self.typing)
        self.touches = {}
        self.pending = deque()
        self.preedit_receiver = None
        self.closing = False
        self.lit = {}
        self.ticking = False
        self.frame = None
        self.callbacks = []
        self.close_at = self.repeat_at = 0
        self.area = ui.monitor()
        self.set_geometry()
        self.signal("draw", self.draw)
        for name in ("button-press-event", "button-release-event",
                     "touch-event", "motion-notify-event"):
            self.signal(name, self.pointer)
        self.tick_callback = C.CFUNCTYPE(I, P)(self.tick)
        self.control_callback = C.CFUNCTYPE(I, I, I, P)(self.control)
        self.idle_callback = C.CFUNCTYPE(I, P)(self.check_desktop)
        ui.watch_fd(0, 1 | 8 | 16, self.control_callback, None)  # IN | ERR | HUP
        ui.timer(1000, self.idle_callback, None)

    def request_wayland(self):
        ui.hide(self.window)
        self.typing.portal.begin(self.portal_ready)

    def portal_ready(self, ready):
        self.kb.notice = "已允许直输，请点输入框" if ready else "未授权，可整句复制"
        self.set_geometry()

    def signal(self, name, method):
        cb = C.CFUNCTYPE(I, P, P, P)(method)
        self.callbacks.append(cb)
        ui.connect(self.window, name.encode(), cb, None, None, 0)

    def set_geometry(self):
        x, y, self.width, self.height = geometry(self.area, self.kb.top, self.kb.folded)
        self.touches.clear()
        self.pending.clear()
        self.lit.clear()
        if self.frame:
            self.frame.close()
        self.frame = Frame(self.width, self.height, widget_scale(self.window))
        ui.resize(self.window, self.width, self.height)
        ui.move(self.window, x, y)
        ui.show(self.window)
        ui.bind(ui.gtk, "gdk_window_raise", None, P)(ui.window_of(self.window))
        self.refresh()

    def refresh(self):
        self.cells = list(boxes(self.kb.rows(self.width), self.width, self.height))
        ui.redraw(self.window)

    def draw(self, win, ctx, data):
        pressed = self.lit.keys() | {touch.action for touch in self.touches.values()}
        self.frame.show(ctx, self.cells, pressed)
        return 1

    def activate(self, action, receiver=None):
        if not action:
            return
        # Recover earlier queued text before accepting a newer key. Retrying
        # submit or deleting the recovered draft must be a separate action.
        paused = self.typing.pause_if_moved(self.kb)
        if paused:
            self.closing = False
            self.close_at = 0
            if action in ("enter", "buffer", "back", "copy", "close", "left", "right"):
                self.refresh()
                return
        if action == "close":
            if not self.kb.composing or self.close_at > time.monotonic():
                # Keep serving the clipboard until the last paste settles.
                if self.typing.queue or self.typing.after > time.monotonic():
                    self.closing = True
                    self.wake()
                else:
                    ui.quit_loop()
                return
            self.close_at = time.monotonic() + 3
            self.kb.notice = "还有未上屏的字，再点 × 丢弃"
        else:
            self.close_at = 0
            self.closing = False
            # An entire preedit belongs to the window in which it began.
            # An explicit draft submission targets the new tap instead.
            if receiver is None:
                receiver = self.typing.receiver()
            owner = self.preedit_receiver if self.kb.raw and not self.kb.buffering else None
            self.typing.expected = (receiver, owner) if owner else (receiver,)
            try:
                self.kb.keypress(action)
            finally:
                self.typing.expected = ()
            self.preedit_receiver = (owner or receiver) if self.kb.raw else None
            if paused:
                self.kb.notice = self.typing.PAUSED
            if self.typing.queue:
                self.wake()
        if action in ("flip", "fold"):
            self.set_geometry()
        else:
            self.refresh()

    def cell_at(self, x, y):
        return next((cell for cell in self.cells if cell[1] <= x < cell[1] + cell[3]
                     and cell[2] <= y < cell[2] + cell[4]), None)

    def pointer(self, win, event, data):
        kind = ui.event_type(event)
        x, y = D(), D()
        ui.position(event, C.byref(x), C.byref(y))
        if kind in (4, 7):
            button = I()
            if not ui.event_button(event, C.byref(button)) or button.value != 1:
                return 1
        # GdkEventType mouse press/motion/release and touch begin/update/end/cancel.
        self.touch(ui.sequence(event), kind, x.value, y.value)
        return 1

    def feedback(self, action):
        if action.startswith(("type:", "literal:")) or action in ("back", "space"):
            self.lit[action] = time.monotonic() + .075
            self.wake()

    def dispatch(self):
        # Respect press order even if the second thumb lifts first.
        while self.pending and self.pending[0].done:
            tap = self.pending.popleft()
            action = tap.action
            if not action:
                continue
            # An earlier finger may have changed the meaning of a key.
            # In particular, selecting a word must never become Enter, or
            # send a draft recovered while another finger was still down.
            if action in ("enter", "buffer", "copy", "back", "left", "right"):
                if tap.buffering != self.kb.buffering or (tap.pinyin and not self.kb.raw):
                    continue
            if action == "space" and tap.pinyin and not self.kb.raw:
                continue
            if tap.swiped:
                self.move_caret(tap)
                continue
            if tap.choice:
                idx = int(action[5:])
                if idx >= len(self.kb.choices) or tap.choice != self.kb.choices[idx]:
                    continue
            if action == "back" and tap.target != self.typing.receiver():
                continue
            # Shift and the letter may both have been pressed while the old
            # layout was still visible. Resolve case in dispatch order.
            if action.startswith("type:") and action[5:].isascii() and action[5:].isalpha():
                letter = action[5:]
                action = "type:" + (letter.upper() if self.kb.shift else letter.lower())
            self.feedback(action)
            self.activate(action, tap.target)

    def move_caret(self, tap):
        if (tap.steps and tap.target == self.typing.receiver()
                and tap.buffering == self.kb.buffering and (not tap.pinyin or self.kb.raw)):
            for _ in range(abs(tap.steps)):
                self.activate("right" if tap.steps > 0 else "left", tap.target)
        tap.steps = 0

    def touch(self, token, kind, x, y):
        old = self.touches.get(token)
        if not old and kind not in (4, 37):
            return
        cell = self.cell_at(x, y)
        action = cell[0].action if cell else ""
        if kind in (4, 37):
            if not action or old:
                return
            # A new key ends an older hold. It must never erase freshly typed
            # text or keep deleting after a change of editing mode.
            for finger, active in list(self.touches.items()):
                if active.repeating:
                    del self.touches[finger]
            tap = Touch(action, time.monotonic(), x, y, bool(self.kb.raw), self.kb.buffering,
                        self.typing.receiver(), cell[1:])
            if action.startswith("pick:"):
                tap.choice = self.kb.choices[int(action[5:])]
            self.touches[token] = tap
            if action == "back" and not self.pending:
                tap.repeating = True
                self.activate("back", tap.target)
                self.repeat_at = tap.at + .39
            else:
                self.pending.append(tap)
            self.wake()
            ui.redraw(self.window)
            return
        if kind not in (3, 7, 38, 39, 40):
            return
        dx, dy = x - old.x, y - old.y
        end = kind in (7, 39, 40)
        if end:
            del self.touches[token]
        if kind != 40 and old.action == "space" and abs(dx) >= 28 and abs(dy) < old.rect[3]:
            count = min(8, int(abs(dx) / 28))
            old.steps += count if dx > 0 else -count
            old.x += (28 if dx > 0 else -28) * count
            old.swiped = True
            # A second thumb may be sliding before the preceding letter has
            # been released. Wait for that letter before moving its caret.
            if self.pending and self.pending[0] is old:
                self.move_caret(old)
        if old.choice and kind != 40 and abs(dx) > 50 and abs(dx) > 1.5 * abs(dy):
            if not old.swiped:
                self.activate("next" if dx < 0 else "prev")
                old.swiped = True
        if not end:
            if old.repeating and action != "back":
                del self.touches[token]
                ui.redraw(self.window)
            return
        if old.repeating:
            ui.redraw(self.window)
            return
        if old.action.startswith(("type:", "literal:")):
            left, top, w, h = old.rect
            # Ignore a small roll off the key edge. Sliding well off a key
            # cancels it, without dispatching the neighbouring control.
            slack = min(14, h * .22)
            if kind == 40 or not (left-slack <= x < left+w+slack and top-slack <= y < top+h+slack):
                old.action = ""
        elif kind == 40 or (old.action != action and not old.swiped):
            old.action = ""
        old.done = True
        self.dispatch()
        ui.redraw(self.window)

    def control(self, fd, condition, data):
        cmd = os.read(fd, 128)
        if not cmd or b"q" in cmd:
            ui.quit_loop()
            return 0
        self.kb.folded = False
        portal = self.typing.portal
        if not portal or not portal.deadline:
            self.set_geometry()
        return 1

    def check_desktop(self, data):
        portal = self.typing.portal
        if portal and portal.deadline and time.monotonic() >= portal.deadline:
            portal.finish(False)
        area = ui.monitor()
        if area != self.area and not (portal and portal.deadline):
            self.area = area
            self.set_geometry()
        return 1

    def wake(self):
        if not self.ticking:
            self.ticking = True
            ui.timer(8, self.tick_callback, None)

    def tick(self, data):
        now = time.monotonic()
        if self.lit and any(deadline <= now for deadline in self.lit.values()):
            self.lit = {a: t for a, t in self.lit.items() if t > now}
            ui.redraw(self.window)
        for token, touch in list(self.touches.items()):
            if touch.repeating and now >= self.repeat_at:
                # Never delete committed text when a hold started in preedit.
                if (touch.pinyin != bool(self.kb.raw) or (touch.pinyin and not self.kb.caret)
                        or touch.buffering != self.kb.buffering
                        or touch.target != self.typing.receiver()):
                    del self.touches[token]
                    ui.redraw(self.window)
                    continue
                self.repeat_at = now + (.055 if now - touch.at > 1.05 else .085)
                self.activate("back", touch.target)
        if self.typing.tick(self.kb):
            self.closing = False
            self.close_at = 0
            self.refresh()
        if self.closing and not self.typing.queue and now >= self.typing.after:
            ui.quit_loop()
            return 0
        self.ticking = bool(self.closing or self.typing.queue or self.lit or
                            any(t.repeating for t in self.touches.values()))
        return int(self.ticking)
