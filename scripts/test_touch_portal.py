"""Exercise the real GIO calls against a private, simulated desktop bus."""
from pathlib import Path
import subprocess
import sys
import time


PATH = "/org/freedesktop/portal/desktop"
SERVICE = "org.freedesktop.portal.Desktop"
REMOTE = "org.freedesktop.portal.RemoteDesktop"
SESSION = "org.freedesktop.portal.Session"
HANDLE = PATH + "/session/test/keyboard"
CLIPBOARD = "org.kde.klipper"
KLIPPER = "org.kde.klipper.klipper"


def simulate(case):
    from gi.repository import Gio, GLib
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    loop = GLib.MainLoop()
    for service in (SERVICE, CLIPBOARD):
        result = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                               "RequestName", GLib.Variant("(su)", (service, 0)), None, 0, 1000, None)
        assert result.unpack() == (1,)
    counter = 0
    events = []
    def on_call(conn, sender, path, interface, method, params, call):
        nonlocal counter
        values = params.unpack()
        if method in ("CreateSession", "SelectDevices", "Start"):
            counter += 1
            request = PATH + "/request/test/r" + str(counter)
            answer = {}
            status = 0
            if method == "CreateSession":
                answer["session_handle"] = GLib.Variant("s", HANDLE)
            elif method == "SelectDevices":
                assert values == (HANDLE, {"types": 1})
            elif method == "Start":
                assert values == (HANDLE, "", {})
                status = 1 if case == "deny" else 0
                answer["devices"] = GLib.Variant("u", 1 if case != "no_keyboard" else 0)
            call.return_value(GLib.Variant("(o)", (request,)))
            conn.emit_signal(sender, request, "org.freedesktop.portal.Request", "Response",
                             GLib.Variant("(ua{sv})", (status, answer)))
            return
        if method == "NotifyKeyboardKeycode":
            assert values[0] == HANDLE
            events.append(values[2:])
        if method == "setClipboardContents":
            assert values == ("你好 ' 世界",)
        call.return_value(GLib.Variant("()", ()))
        if case == "revoke" and len(events) == 4:
            conn.emit_signal(sender, HANDLE, SESSION, "Closed", GLib.Variant("(a{sv})", ({},)))
            loop.quit()
        if method == "Close":
            loop.quit()
    def register(path, name, calls):
        xml = f'<node><interface name="{name}">'
        for method, inputs in calls.items():
            xml += f'<method name="{method}">'
            xml += ''.join(f'<arg type="{sig}" direction="in"/>' for sig in inputs)
            if method in ("CreateSession", "SelectDevices", "Start"):
                xml += '<arg type="o" direction="out"/>'
            xml += '</method>'
        xml += '</interface></node>'
        info = Gio.DBusNodeInfo.new_for_xml(xml)
        bus.register_object(path, info.interfaces[0], on_call, None, None)
    register(PATH, REMOTE, {"CreateSession":["a{sv}"],"SelectDevices":["o","a{sv}"],
             "Start":["o","s","a{sv}"], "NotifyKeyboardKeycode":["o","a{sv}","i","u"]})
    register("/klipper", KLIPPER, {"setClipboardContents":["s"]})
    register(HANDLE, SESSION, {"Close":[]})
    print("ready", flush=True)
    loop.run()
    bus.flush_sync(None)
    assert counter == 3
    if case in ("deny", "no_keyboard"):
        assert not events
    else:
        assert events == [(29, 1), (47, 1), (47, 0), (29, 0)], events


def exercise():
    from gi.repository import GLib
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src-tauri/src/core/touch_keyboard"))
    from portal import Portal
    ctx = GLib.MainContext.default()
    def pump(condition):
        start = time.monotonic()
        while not condition() and time.monotonic() < start + 3:
            ctx.iteration(False)
            time.sleep(.003)
        assert condition(), "portal timeout"
    keep_callbacks = []
    for case in ("ok", "deny", "no_keyboard", "revoke"):
        with subprocess.Popen([sys.executable, "-B", __file__, "--mock", case],
                              stdout=subprocess.PIPE) as mock:
            try:
                assert mock.stdout.readline() == b"ready\n"
                p = Portal()
                keep_callbacks.append(p)
                result = []
                assert p.clipboard("你好 ' 世界")
                p.begin(result.append)
                pump(lambda: len(result) == 1)
                assert p.active == (case in ("ok", "revoke")), (case, result)
                assert p.send("text") == (case in ("ok", "revoke"))
                if case == "revoke":
                    pump(lambda: not p.active)
                    assert not p.send("text")
                p.close()
                assert mock.wait(timeout=2) == 0
                print(case, result)
            finally:
                if mock.poll() is None:
                    mock.kill()


if __name__ == "__main__":
    if "--mock" in sys.argv:
        simulate(sys.argv[-1])
    elif "--private" in sys.argv:
        exercise()
    else:
        subprocess.run(["dbus-run-session", "--", sys.executable, "-B", __file__, "--private"],
                       timeout=25, check=True)
