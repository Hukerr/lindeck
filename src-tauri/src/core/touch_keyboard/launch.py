"""Private child of LinDeck. Read only bundled resources from its anonymous pipe."""
import os
import sys
import types


def resource():
    size = int.from_bytes(sys.stdin.buffer.read(4), "little")
    if not 0 < size <= 2_000_000:
        raise ValueError("bad bundled keyboard asset")
    data = sys.stdin.buffer.read(size)
    if len(data) != size:
        raise EOFError
    return data


def run():
    os.environ["GDK_BACKEND"] = "x11"
    os.environ["GTK_IM_MODULE"] = "gtk-im-context-simple"
    for name in ("pinyin", "keyboard", "desktop", "portal", "panel"):
        module = types.ModuleType(name)
        sys.modules[name] = module
        exec(compile(resource(), name + ".py", "exec"), module.__dict__)
    import desktop
    from panel import Panel
    from portal import Portal
    if not desktop.init(None, None):
        print("display")
        return
    portal = Portal() if "--wayland" in sys.argv else None
    panel = Panel(resource(), portal)
    print("ready")
    try:
        if portal and "--authorize" in sys.argv:
            panel.request_wayland()
        desktop.main_loop()
    finally:
        if portal:
            portal.close()


try:
    run()
except OSError:
    print("library")
except Exception:
    print("failed")
