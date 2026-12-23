"""Linux desktop adapter for a non-activating popup.

Only the keyboard child uses X11, including on Plasma Wayland (XWayland).
GTK, GIO and XTest are system libraries. No Python packages are installed.
"""
from collections import deque
import ctypes as C
import time

P, I, U, L, S, D = C.c_void_p, C.c_int, C.c_uint, C.c_ulong, C.c_char_p, C.c_double


def bind(lib, name, result, *args):
    fn = getattr(lib, name)
    fn.restype, fn.argtypes = result, args
    return fn


gtk = C.CDLL("libgtk-3.so.0")
init = bind(gtk, "gtk_init_check", I, P, P)
main_loop = bind(gtk, "gtk_main", None)
quit_loop = bind(gtk, "gtk_main_quit", None)
make_window = bind(gtk, "gtk_window_new", P, I)
move = bind(gtk, "gtk_window_move", None, P, I, I)
resize = bind(gtk, "gtk_window_resize", None, P, I, I)
show = bind(gtk, "gtk_widget_show_all", None, P)
hide = bind(gtk, "gtk_widget_hide", None, P)
redraw = bind(gtk, "gtk_widget_queue_draw", None, P)
position = bind(gtk, "gdk_event_get_coords", I, P, P, P)
sequence = bind(gtk, "gdk_event_get_event_sequence", P, P)
event_type = bind(gtk, "gdk_event_get_event_type", I, P)
event_button = bind(gtk, "gdk_event_get_button", I, P, P)
connect = bind(gtk, "g_signal_connect_data", L, P, S, P, P, P, I)
timer = bind(gtk, "g_timeout_add", U, U, P, P)
watch_fd = bind(gtk, "g_unix_fd_add", U, I, I, P, P)
window_of = bind(gtk, "gtk_widget_get_window", P, P)
window_id = bind(gtk, "gdk_x11_window_get_xid", L, P)
display = bind(gtk, "gdk_display_get_default", P)
set_clipboard = bind(gtk, "gtk_clipboard_set_text", None, P, S, I)


def monitor():
    rect = (I * 4)()
    primary = bind(gtk, "gdk_display_get_primary_monitor", P, P)(display())
    if not primary:
        primary = bind(gtk, "gdk_display_get_monitor", P, P, I)(display(), 0)
    if not primary:
        raise RuntimeError("monitor")
    bind(gtk, "gdk_monitor_get_workarea", None, P, P)(primary, rect)
    return tuple(rect)


def popup():
    win = make_window(1)  # GTK_WINDOW_POPUP bypasses window-manager activation.
    bind(gtk, "gtk_window_set_title", None, P, S)(win, b"LinDeck Touch Keyboard")
    bind(gtk, "gtk_window_set_accept_focus", None, P, I)(win, 0)
    bind(gtk, "gtk_window_set_focus_on_map", None, P, I)(win, 0)
    # Motion, button press/release, and native multitouch.
    bind(gtk, "gtk_widget_add_events", None, P, I)(win, (1<<2)|(1<<8)|(1<<9)|(1<<22))
    return win


class Typing:
    PAUSED = "窗口或权限已变，已暂停"
    KEYS = {"backspace": 0xff08, "enter": 0xff0d, "left": 0xff51, "right": 0xff53}

    def __init__(self, win, portal=None):
        self.win = win
        self.portal = portal
        self.x = bind(gtk, "gdk_x11_display_get_xdisplay", P, P)(display())
        lib = C.CDLL("libX11.so.6")
        self.focus = bind(lib, "XGetInputFocus", I, P, P, P)
        self.root = bind(lib, "XDefaultRootWindow", L, P)(self.x)
        self.code = bind(lib, "XKeysymToKeycode", C.c_ubyte, P, L)
        self.sync = bind(lib, "XSync", I, P, I)
        self.fake = None
        try:
            xt = C.CDLL("libXtst.so.6")
            query = bind(xt, "XTestQueryExtension", I, P, P, P, P, P)
            if query(self.x, *(C.byref(I()) for _ in range(4))):
                self.fake = bind(xt, "XTestFakeKeyEvent", I, P, U, I, L)
        except OSError:
            pass
        atom = bind(gtk, "gdk_atom_intern", P, S, I)(b"CLIPBOARD", 0)
        self.board = bind(gtk, "gtk_clipboard_get", P, P)(atom)
        self.queue = deque()
        self.after = 0
        self.expected = ()

    def target(self):
        focus = L()
        self.focus(self.x, C.byref(focus), C.byref(I()))
        if focus.value in (0, 1, self.root, window_id(window_of(self.win))):
            return None
        return focus.value

    def receiver(self):
        # Never silently change delivery methods while a gesture is active.
        return self.target(), bool(self.portal and self.portal.active)

    def put(self, text, native):
        if native and self.portal and self.portal.clipboard(text):
            return True
        set_clipboard(self.board, text.encode("utf-8"), -1)
        self.sync(self.x, 0)
        return not native or not self.portal

    def send(self, key):
        syms = (0xffe3, ord("v")) if key == "text" else (self.KEYS[key],)
        codes = [self.code(self.x, sym) for sym in syms]
        pressed = []
        try:
            for code in codes:
                if not code or not self.fake(self.x, code, 1, 0):
                    return False
                pressed.append(code)
            return True
        finally:
            for code in reversed(pressed):
                self.fake(self.x, code, 0, 0)
            self.sync(self.x, 0)

    def __call__(self, key, text):
        if key == "copy":
            if self.queue or time.monotonic() < self.after:
                return "正在上屏，请稍后再复制"
            self.put(text, True)
            return
        target, via_portal = self.receiver()
        if any(owner != (target, via_portal) for owner in self.expected):
            return self.PAUSED
        if not (target and self.fake) and not via_portal:
            return "点输入框，或用整句复制"
        if self.queue:
            previous, kind, pending, route = self.queue[-1]
            if (previous, route) != (target, via_portal):
                return self.PAUSED
            if kind == "text":
                # Combine only contiguous text for the same receiver. Caret
                # moves, enter and permission changes are ordering barriers.
                if key == "text":
                    self.queue[-1] = (target, kind, pending + text, route)
                    return
                if key == "backspace" and pending:
                    self.queue.pop()
                    if len(pending) > 1:
                        self.queue.append((target, kind, pending[:-1], route))
                    return
        self.queue.append((target, key, text, via_portal))

    def pause(self, kb):
        remaining = "".join(v for _, _, v, _ in self.queue)
        self.queue.clear()
        if remaining:
            kb.edit_draft(remaining, 0)
        kb.notice = self.PAUSED
        return True

    def pause_if_moved(self, kb):
        if self.queue:
            target, _, _, via_portal = self.queue[0]
            if (target, via_portal) != self.receiver():
                return self.pause(kb)
        return False

    def tick(self, kb):
        if not self.queue:
            return
        if self.pause_if_moved(kb):
            return True
        # Let the preceding paste finish reading the clipboard.
        if time.monotonic() < self.after:
            return
        target, key, text, via_portal = self.queue[0]
        if key == "text" and not self.put(text, via_portal):
            return self.pause(kb)
        # Both XSync and a native clipboard call can outlive a focus change.
        if (target, via_portal) != self.receiver():
            return self.pause(kb)
        deliver = self.portal.send if via_portal else self.send
        if not deliver(key):
            return self.pause(kb)
        self.queue.popleft()
        self.after = time.monotonic() + (.072 if key == "text" else .022)
