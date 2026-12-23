"""Optional, keyboard-only XDG Desktop Portal session for native Wayland apps.

The desktop asks for consent. No screen, pointer, persistence or restore token.
Use the session bus via GTK's GIO so SteamOS needs no extra Python packages.
"""
import ctypes as C
import re
import time

from desktop import P, I, U, S, bind

gio = C.CDLL("libgio-2.0.so.0")
bus_get = bind(gio, "g_bus_get_sync", P, I, P, P)
call_sync = bind(gio, "g_dbus_connection_call_sync", P, P, S, S, S, S, P, P, I, I, P, P)
subscribe = bind(gio, "g_dbus_connection_signal_subscribe", U, P, S, S, S, S, S, I, P, P, P)
parse = bind(gio, "g_variant_parse", P, S, S, P, P, P)
child = bind(gio, "g_variant_get_child_value", P, P, C.c_size_t)
lookup = bind(gio, "g_variant_lookup_value", P, P, S, S)
as_string = bind(gio, "g_variant_get_string", S, P, P)
as_uint = bind(gio, "g_variant_get_uint32", U, P)
unref = bind(gio, "g_variant_unref", None, P)
new_string = bind(gio, "g_variant_new_string", P, S)
new_tuple = bind(gio, "g_variant_new_tuple", P, P, C.c_size_t)

SERVICE = b"org.freedesktop.portal.Desktop"
PATH = b"/org/freedesktop/portal/desktop"
REMOTE = b"org.freedesktop.portal.RemoteDesktop"
SESSION = b"org.freedesktop.portal.Session"
REQUEST = b"org.freedesktop.portal.Request"
RESPONSE = C.CFUNCTYPE(None, P, S, S, S, S, P, P)


class Portal:
    def __init__(self):
        self.bus = bus_get(2, None, None)
        self.active = False
        self.started = False
        self.session = self.request = None
        self.deadline = 0
        self.done = None
        self.callback = RESPONSE(self.signal)
        if self.bus:
            for iface, name in ((REQUEST, b"Response"), (SESSION, b"Closed")):
                subscribe(self.bus, SERVICE, iface, name, None, None, 0, self.callback, None, None)

    def clipboard(self, text):
        if not self.bus:
            return False
        # Pass clipboard contents as a string value, never as a command line.
        args = new_tuple((P * 1)(new_string(text.encode())), 1)
        reply = call_sync(self.bus, b"org.kde.klipper", b"/klipper",
                          b"org.kde.klipper.klipper", b"setClipboardContents",
                          args, None, 1, 350, None, None)
        if reply:
            unref(reply)
        return bool(reply)

    def call(self, method, signature, args, path=PATH, iface=REMOTE):
        if not self.bus:
            return False
        params = parse(signature, args.encode(), None, None, None)
        if not params:
            return False
        reply = call_sync(self.bus, SERVICE, path, iface, method, params,
                          None, 0, 1200, None, None)
        if not reply:
            return False
        try:
            if method in (b"CreateSession", b"SelectDevices", b"Start"):
                item = child(reply, 0)
                self.request = as_string(item, None)
                unref(item)
            return True
        finally:
            unref(reply)

    def begin(self, done):
        self.done = done
        self.deadline = time.monotonic() + 45
        if not self.call(b"CreateSession", b"(a{sv})",
                         "({'session_handle_token': <'lindeck_keyboard'>},)"):
            self.finish(False)

    def signal(self, conn, sender, path, interface, name, args, data):
        if interface == SESSION and path == self.session:
            self.session = None
            self.finish(False)
        if interface != REQUEST or path != self.request:
            return
        self.request = None
        result = child(args, 0)
        code = as_uint(result)
        unref(result)
        if code != 0:
            self.finish(False)
            return
        fields = child(args, 1)
        try:
            if not self.session:
                handle = lookup(fields, b"session_handle", b"s") or lookup(fields, b"session_handle", b"o")
                if not handle:
                    self.finish(False)
                    return
                session = as_string(handle, None)
                unref(handle)
                if not re.fullmatch(rb"/org/freedesktop/portal/desktop/session/[A-Za-z0-9_/]+", session):
                    self.finish(False)
                    return
                self.session = session
                if not self.call(b"SelectDevices", b"(oa{sv})",
                                 f"('{session.decode()}', {{'types': <uint32 1>}})"):
                    self.finish(False)
            elif not self.started:
                self.started = True
                if not self.call(b"Start", b"(osa{sv})", f"('{self.session.decode()}', '', {{}})"):
                    self.finish(False)
            else:
                devices = lookup(fields, b"devices", b"u")
                keyboard = bool(devices and as_uint(devices) & 1)
                if devices:
                    unref(devices)
                self.finish(keyboard)
        finally:
            unref(fields)

    def finish(self, active):
        self.deadline = 0
        self.active = active
        if not active:
            self.close()
        if self.done:
            self.done(active)

    def close(self):
        self.active = False
        if self.request:
            path, self.request = self.request, None
            self.call(b"Close", b"()", "()", path, REQUEST)
        if self.session:
            path, self.session = self.session, None
            self.call(b"Close", b"()", "()", path, SESSION)

    def send(self, key):
        if not self.active:
            return False
        # Linux evdev codes, not XKB codes. A chord is always released in reverse.
        codes = {"enter": (28,), "backspace": (14,), "left": (105,), "right": (106,),
                 "text": (29, 47)}[key]
        pressed = []
        ok = True
        def notify(code, state):
            return self.call(b"NotifyKeyboardKeycode", b"(oa{sv}iu)",
                             f"('{self.session.decode()}', {{}}, {code}, {state})")
        try:
            for code in codes:
                pressed.append(code)
                if not notify(code, 1):
                    ok = False
                    break
        finally:
            for code in reversed(pressed):
                ok = notify(code, 0) and ok
        if not ok:
            self.close()
        return ok
