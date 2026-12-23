"""One-shot X11/XWayland setup embedded in Bilibili's desktop launcher."""

import ctypes as c
import os
import signal
import sys
import time
from functools import lru_cache


class ClientMessage(c.Structure):
    # XClientMessageEvent, followed by enough space for the XEvent union.
    _fields_ = [
        ("type", c.c_int), ("serial", c.c_ulong), ("send_event", c.c_int),
        ("display", c.c_void_p), ("window", c.c_ulong), ("message_type", c.c_ulong),
        ("format", c.c_int), ("data", c.c_long * 5), ("padding", c.c_long * 24),
    ]


class Desktop:
    def __init__(self):
        x = self.x = c.CDLL("libX11.so.6")
        x.XOpenDisplay.restype = c.c_void_p
        self.display = c.c_void_p(x.XOpenDisplay(None))
        if not self.display:
            raise OSError("No X display")
        # A client can disappear between reading _NET_CLIENT_LIST and its properties.
        self.ignore_error = c.CFUNCTYPE(c.c_int, c.c_void_p, c.c_void_p)(lambda *_: 0)
        x.XSetErrorHandler(self.ignore_error)
        x.XDefaultRootWindow.restype = x.XInternAtom.restype = c.c_ulong
        self.root = x.XDefaultRootWindow(self.display)

    @lru_cache(maxsize=32)
    def atom(self, name):
        return self.x.XInternAtom(self.display, name.encode("ascii"), 0)

    def values(self, window, name):
        kind, count, left = c.c_ulong(), c.c_ulong(), c.c_ulong()
        bits = c.c_int()
        data = c.POINTER(c.c_ulong)()
        result = self.x.XGetWindowProperty(
            self.display, window, self.atom(name), 0, 4096, 0, 0,
            c.byref(kind), c.byref(bits), c.byref(count), c.byref(left), c.byref(data),
        )
        try:
            # Xlib expands format-32 data into native longs, including on LP64.
            if result == 0 and data and bits.value == 32 and not left.value:
                return data[:count.value]
            return []
        finally:
            if data:
                self.x.XFree(data)

    def area(self, window):
        root, x, y = c.c_ulong(), c.c_int(), c.c_int()
        w, h, border, depth = c.c_uint(), c.c_uint(), c.c_uint(), c.c_uint()
        if self.x.XGetGeometry(self.display, window, c.byref(root), c.byref(x), c.byref(y),
                               c.byref(w), c.byref(h), c.byref(border), c.byref(depth)):
            # Exclude small startup windows, tray icons and mini players.
            if w.value >= 640 and h.value >= 360:
                return w.value * h.value
        return 0

    def hide_title_bar(self, window):
        motif = self.atom("_MOTIF_WM_HINTS")
        hints = self.values(window, "_MOTIF_WM_HINTS") or [0] * 5
        if len(hints) != 5 or (hints[0] & 2 and hints[2] == 0):
            return
        hints[0] |= 2  # MWM_HINTS_DECORATIONS, preserve functions and input mode.
        hints[2] = 0
        self.x.XChangeProperty(self.display, window, motif, motif, 32, 0,
                               (c.c_ulong * 5)(*hints), 5)
        self.x.XFlush(self.display)

    def fit_work_area(self, window):
        # Request normal maximization, leaving panel reservations and monitor
        # selection to the WM. Do not move the window or enter fullscreen.
        event = ClientMessage(type=33, display=self.display, window=window,
                              message_type=self.atom("_NET_WM_STATE"), format=32)
        event.data[:] = (1, self.atom("_NET_WM_STATE_MAXIMIZED_HORZ"),
                         self.atom("_NET_WM_STATE_MAXIMIZED_VERT"), 1, 0)
        self.x.XSendEvent(self.display, self.root, 0, (1 << 20) | (1 << 19), c.byref(event))
        self.x.XFlush(self.display)


def launched_here(pid, marker):
    # Wine publishes the Unix PID. Never identify windows by title or class alone.
    try:
        with open(f"/proc/{pid}/environ", "rb") as env:
            return marker in env.read(1048576).split(b"\0")
    except OSError:
        return False


def main_window(desktop, marker):
    best, largest = None, 0
    for window in desktop.values(desktop.root, "_NET_CLIENT_LIST"):
        pid = desktop.values(window, "_NET_WM_PID")
        if len(pid) != 1 or not launched_here(pid[0], marker):
            continue
        kinds = desktop.values(window, "_NET_WM_WINDOW_TYPE")
        if kinds and kinds[0] != desktop.atom("_NET_WM_WINDOW_TYPE_NORMAL"):
            continue
        if desktop.values(window, "WM_TRANSIENT_FOR"):
            continue
        state = desktop.values(window, "_NET_WM_STATE")
        if any(desktop.atom("_NET_WM_STATE_" + key) in state
               for key in ("HIDDEN", "MODAL", "FULLSCREEN", "SKIP_TASKBAR")):
            continue
        area = desktop.area(window)
        if area > largest:
            best, largest = window, area
    return best


def setup(desktop, marker, hide, fit):
    previous = None
    for _ in range(120):
        window = main_window(desktop, marker)
        if window and window == previous:
            if hide:
                desktop.hide_title_bar(window)
            if fit:
                desktop.fit_work_area(window)
            # Wine may rewrite Motif hints while processing the initial resize.
            if hide:
                for delay in (0.25, 0.5, 1):
                    time.sleep(delay)
                    if main_window(desktop, marker) != window:
                        break
                    desktop.hide_title_bar(window)
            return
        previous = window
        time.sleep(0.25)


if __name__ == "__main__":
    signal.alarm(35)
    token = os.environb.get(b"LINDECK_BILI_LAUNCH")
    if token:
        setup(Desktop(), b"LINDECK_BILI_LAUNCH=" + token, sys.argv[1] == "1", sys.argv[2] == "1")
