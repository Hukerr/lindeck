"""End-to-end Linux keyboard smoke test, always confined to a fresh Xvfb."""
import ctypes as C
import os
from pathlib import Path
import select
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1] / "src-tauri/src/core/touch_keyboard"


def start(*options):
    proc = subprocess.Popen(
        [sys.executable, "-I", "-S", "-u", "-c", (ROOT / "launch.py").read_text(), *options],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    )
    try:
        for name in ("pinyin.py", "keyboard.py", "desktop.py", "portal.py", "panel.py", "pinyin.gz"):
            data = (ROOT / name).read_bytes()
            proc.stdin.write(len(data).to_bytes(4, "little") + data)
        proc.stdin.flush()
        if not select.select([proc.stdout], [], [], 6)[0] or proc.stdout.readline() != b"ready\n":
            raise RuntimeError("keyboard failed to start")
    except BaseException:
        proc.kill()
        proc.wait()
        raise
    return proc


def run():
    # No key or pointer events on an existing desktop even if invoked by hand.
    if not os.environ.get("LD_TEST_DISPLAY") or os.environ["DISPLAY"] != os.environ["LD_TEST_DISPLAY"]:
        raise RuntimeError("Xvfb required")
    sys.path.insert(0, str(ROOT))
    import desktop as g
    from desktop import bind, P, I, U, L, S
    from keyboard import Keyboard
    from pinyin import Pinyin
    from panel import Panel, geometry, boxes

    assert g.init(None, None)
    x = C.CDLL("libX11.so.6")
    xt = C.CDLL("libXtst.so.6")
    d = bind(x, "XOpenDisplay", P, S)(None)
    focus = bind(x, "XGetInputFocus", I, P, P, P)
    set_focus = bind(x, "XSetInputFocus", I, P, L, I, L)
    sync = bind(x, "XSync", I, P, I)
    mouse = bind(xt, "XTestFakeMotionEvent", I, P, I, I, I, L)
    button = bind(xt, "XTestFakeButtonEvent", I, P, U, I, L)
    event = bind(g.gtk, "gtk_main_iteration_do", I, I)
    read = bind(g.gtk, "gtk_entry_get_text", S, P)
    area = g.monitor()

    def pump(seconds):
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            event(0)
            time.sleep(.0005)

    def window():
        win = g.make_window(0)
        edit = bind(g.gtk, "gtk_entry_new", P)()
        bind(g.gtk, "gtk_container_add", None, P, P)(win, edit)
        g.show(win)
        pump(.05)
        return g.window_id(g.window_of(win)), edit

    target, entry = window()
    other, second = window()
    set_focus(d, target, 1, 0)
    sync(d, 0)
    pump(.05)
    model = Keyboard(Pinyin((ROOT/"pinyin.gz").read_bytes()), lambda *_: None)

    def click(action, pause=.045, hold=0):
        left, top, w, h = geometry(area, model.top, model.folded)
        k, a, b, kw, kh = next(c for c in boxes(model.rows(w), w, h) if c[0].action == action)
        mouse(d, 0, left + a + kw//2, top + b + kh//2, 0)
        button(d, 1, 1, 0)
        sync(d, 0)
        if hold:
            pump(hold)
        button(d, 1, 0, 0)
        sync(d, 0)
        model.keypress(action)
        pump(pause)
        actual = L()
        focus(d, C.byref(actual), C.byref(I()))
        assert actual.value == target, (actual.value, target)

    proc = start()
    try:
        pump(.12)
        for key in "nihao":
            click("type:" + key, .015)
        click("pick:0")
        click("type:，")
        for key in "shijie":
            click("type:" + key)
        click("pick:0")
        pump(.15)
        assert read(entry).decode() == "你好，世界", read(entry)
        click("flip", .12)
        click("fold", .12)
        click("fold", .12)
        click("flip", .12)
        click("lang")
        for key in "lindeck":
            click("type:" + key, .018)
        pump(.75)
        assert read(entry).decode() == "你好，世界lindeck", read(entry)
        click("left")
        click("back")
        pump(.13)
        assert read(entry).decode().endswith("lindek"), read(entry)
        click("buffer")
        for key in "hi":
            click("type:" + key)
        click("enter")
        pump(.15)
        assert read(entry).decode().endswith("lindehik"), read(entry)
        click("fold", .12)
        proc.stdin.write(b"s")
        proc.stdin.flush()
        pump(.12)
        model.keypress("fold")
        click("buffer")
        click("lang")
        for key in "nihao":
            click("type:" + key)
        click("back", .12, .98)
        pump(.2)
        assert read(entry).decode().endswith("lindehik"), "held delete escaped pinyin"
        assert not read(second)
        # Close directly after the last finger lifts. The popup must keep
        # serving the clipboard until the remaining text reaches this entry.
        click("lang")
        for letter in "lindeck1234567890":
            click("type:" + letter if letter.isalpha() else "literal:" + letter, .006)
        click("close", .01)
        pump(.42)
        assert read(entry).decode().endswith("lindehi" + "lindeck1234567890" + "k"), read(entry)
        assert proc.wait(3) == 0
        proc.stdin.close()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    print("Separate client received", read(entry).decode())

    # No queued text may follow focus to an unrelated window.
    panel = Panel((ROOT/"pinyin.gz").read_bytes(), None)
    panel.typing("text", "待发送")
    set_focus(d, other, 1, 0)
    sync(d, 0)
    panel.typing.tick(panel.kb)
    assert panel.kb.draft == "待发送"
    assert not read(second)

    # Stop a pending native paste if permission is withdrawn. Keep the user's
    # text editable even when an XWayland focus proxy exists.
    from types import SimpleNamespace
    panel.kb.draft = ""
    panel.kb.cursor = 0
    panel.kb.buffering = False
    panel.typing.portal = SimpleNamespace(active=True)
    panel.typing("text", "保留")
    panel.typing.portal.active = False
    panel.typing.tick(panel.kb)
    assert panel.kb.draft == "保留"
    panel.typing.portal = None
    assert not read(second)

    # GTK touch sequences are independent and a cancelled finger is ignored.
    panel.kb.draft = ""
    panel.kb.cursor = 0
    def finger(index, kind, action, dx=0):
        k, a, b, w, h = next(c for c in panel.cells if c[0].action == action)
        panel.touch(index, kind, a + w//2 + dx, b + h//2)
    finger(10, 37, "type:n")
    finger(11, 37, "type:i")
    finger(10, 39, "type:n")
    finger(11, 39, "type:i")
    finger(12, 37, "type:a")
    finger(12, 40, "type:a")
    assert panel.kb.raw == "ni"
    panel.activate("pick:0")
    finger(13, 37, "space")
    finger(13, 38, "space", -50)
    finger(13, 39, "space", -50)
    assert (panel.kb.draft, panel.kb.cursor) == ("你", 0)

    # The dispatch order follows finger-down events, including an overlapping
    # confirmation or delete. The second thumb may lift before the first.
    for i, (token, event_code, letter) in enumerate([
            (20, 37, "type:n"), (21, 37, "type:i"), (21, 39, "type:i"),
            (22, 37, "space"), (22, 39, "space"), (20, 39, "type:n")]):
        finger(token, event_code, letter)
        if i == 4:
            assert not panel.kb.raw
    assert (panel.kb.raw, panel.kb.draft) == ("", "你你")
    finger(21, 37, "type:x")
    finger(22, 37, "back")
    finger(22, 39, "back")
    finger(21, 39, "type:x")
    assert (panel.kb.raw, panel.kb.draft) == ("", "你你")
    finger(21, 37, "type:x")
    finger(22, 37, "type:i")
    finger(22, 39, "type:i")
    finger(21, 40, "type:x")
    assert panel.kb.raw == "i"
    assert not panel.pending and not panel.touches
    panel.activate("clear")

    # Roll across a key edge by seven pixels. A deliberate slide to a
    # different letter is still a cancellation.
    _, x0, y0, width, height = next(c for c in panel.cells if c[0].action == "type:n")
    panel.touch(25, 37, x0 + width - 4, y0 + height/2)
    panel.touch(25, 39, x0 + width + 3, y0 + height/2)
    finger(26, 37, "type:m")
    finger(26, 39, "type:j")
    assert panel.kb.raw == "n" and panel.lit["type:n"] > 0

    # Swipe by three steps in a single motion. Editing never commits preedit.
    for letter in "ihuo":
        panel.activate("type:" + letter)
    finger(28, 37, "space")
    finger(28, 38, "space", -93)
    finger(28, 39, "space", -93)
    assert (panel.kb.raw, panel.kb.caret) == ("nihuo", 2)
    panel.activate("right")
    panel.activate("right")
    panel.activate("back")
    panel.activate("type:a")
    assert (panel.kb.raw, panel.kb.caret) == ("nihao", 4)
    panel.activate("clear")
    for c in "shi":
        panel.activate("type:" + c)
    _, x0, y0, w, h = next(c for c in panel.cells if c[0].action == "pick:3")
    panel.touch(29, 37, x0+w/2, y0+h/2)
    panel.touch(29, 38, x0+w/2-85, y0+h/2)
    panel.touch(29, 39, x0+w/2-85, y0+h/2)
    assert panel.kb.page == 1 and panel.kb.raw == "shi"
    assert panel.kb.draft == "你你"

    # Only neighbouring text can share a paste. Never cross a navigation
    # or authorization boundary, never overwrite the clipboard mid-paste.
    typing = panel.typing
    typing("text", "你")
    typing("text", "好")
    typing("backspace", "")
    typing("left", "")
    typing("text", "世界")
    assert [(k, v) for _, k, v, _ in typing.queue] == [
        ("text", "你"), ("left", ""), ("text", "世界")]
    assert typing("copy", "别覆盖")
    typing.after = time.monotonic() + 1
    set_focus(d, target, 1, 0)
    sync(d, 0)
    typing.tick(panel.kb)
    assert not typing.queue and "你世界" in panel.kb.draft
    assert not read(second)

    def switch(window):
        set_focus(d, window, 1, 0)
        sync(d, 0)

    def reset(*, english=False, draft=False):
        assert not panel.pending and not panel.touches and not typing.queue
        switch(target)
        panel.kb = Keyboard(model.lexicon, typing)
        panel.kb.chinese = not english
        panel.kb.buffering = draft
        panel.preedit_receiver = None
        typing.after = 0
        panel.refresh()
        return panel.kb

    def tap(action):
        finger(90, 37, action)
        finger(90, 39, action)

    # A key pressed in one window must not follow the finger to the other.
    # Neither a stale Enter nor the mode switch may submit recovered text.
    for stale in ("enter", "buffer"):
        kb = reset(english=True)
        finger(80, 37, "type:a")
        switch(other)
        tap(stale)
        finger(80, 39, "type:a")
        assert kb.draft == "a" and not typing.queue
        tap("review")
        assert kb.rows(1280)[0][0].label == "a│" and not typing.queue

    # Moving away while composing and moving back before release must
    # still require the user to confirm where to send the word.
    for move_back in (False, True):
        kb = reset()
        for ch in "nihao":
            tap("type:" + ch)
        switch(other)
        finger(80, 37, "pick:0")
        if move_back:
            switch(target)
        finger(80, 39, "pick:0")
        assert kb.draft == "你好" and not typing.queue

    # A focus change can happen inside a blocking clipboard operation.
    kb = reset(english=True)
    tap("type:a")
    put = typing.put
    try:
        typing.put = lambda text, native: switch(other) or True
        assert typing.tick(kb)
    finally:
        typing.put = put
    assert not typing.queue and kb.draft == "a"

    # Recover before the next letter, or after a newer draft was started.
    for draft in (False, True):
        kb = reset(english=True)
        tap("type:a")
        if draft:
            tap("buffer")
            tap("type:b")
        switch(other)
        if draft:
            typing.tick(kb)
        else:
            tap("type:b")
        assert not typing.queue and (kb.draft, kb.cursor) == ("ab", 2)

    # Overlapping Shift is resolved at dispatch, not from stale key caps.
    kb = reset(english=True, draft=True)
    finger(80, 37, "shift")
    tap("type:l")
    finger(80, 39, "shift")
    tap("type:d")
    assert kb.draft == "Ld"

    # A held backspace cannot delete a new letter or cross out of draft.
    kb = reset()
    tap("type:n")
    finger(80, 37, "back")
    tap("type:a")
    panel.repeat_at = 0
    panel.tick(None)
    finger(80, 39, "back")
    assert kb.raw == "a" and not typing.queue
    kb = reset(english=True, draft=True)
    tap("type:a")
    finger(80, 37, "back")
    tap("buffer")
    panel.repeat_at = 0
    panel.tick(None)
    finger(80, 39, "back")
    assert not kb.buffering and not typing.queue

    # A swipe after an overlapping letter moves the completed preedit.
    # Pressing two selection keys never sends an extra Return to the app.
    kb = reset()
    tap("type:n")
    finger(80, 37, "type:i")
    finger(81, 37, "space")
    finger(81, 39, "space", -36)
    finger(80, 39, "type:i")
    assert (kb.raw, kb.caret) == ("ni", 1)
    finger(80, 37, "space")
    tap("enter")
    finger(80, 39, "space")
    assert [(k, v) for _, k, v, _ in typing.queue] == [("text", "你")]
    switch(other)
    typing.tick(kb)
    assert kb.draft == "你" and not typing.queue and not read(second)


if __name__ == "__main__":
    if "--inside" in sys.argv:
        run()
    else:
        env = dict(os.environ, GDK_BACKEND="x11", GTK_IM_MODULE="gtk-im-context-simple",
                   NO_AT_BRIDGE="1", GDK_SCALE="1")
        env.pop("WAYLAND_DISPLAY", None)
        env.pop("LD_TEST_DISPLAY", None)
        subprocess.run(["xvfb-run", "-a", "-s", "-screen 0 1280x800x24", "sh", "-c",
                        'export LD_TEST_DISPLAY="$DISPLAY" && exec "$@"', "test",
                        sys.executable, "-B", str(Path(__file__).resolve()), "--inside"],
                       env=env, timeout=20, check=True)
