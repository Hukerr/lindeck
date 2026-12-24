"""Linux x86_64 smoke check, run with python3 -I -B after package_plugin.py --verify."""
import ctypes as C
import json
from pathlib import Path
import sys
import tempfile
import zipfile


def screen(text, x, size=22):
    # A clean, synthetic 1280x800 HUD. No game image or game fonts.
    w, h = 1280, 800
    pixels = C.create_string_buffer(bytes((45, 35, 25, 0)) * w * h, w * h * 4)
    lib = C.CDLL("libcairo.so.2")
    p, i, f = C.c_void_p, C.c_int, C.c_double
    def call(name, out, types, *args):
        fn = getattr(lib, "cairo_" + name)
        fn.restype, fn.argtypes = out, types
        return fn(*args)
    surface = call("image_surface_create_for_data", p, [p, i, i, i, i], pixels, 1, w, h, 4*w)
    ctx = call("create", p, [p], surface)
    try:
        call("select_font_face", None, [p, C.c_char_p, i, i], ctx, b"WenQuanYi Zen Hei", 0, 0)
        call("set_font_size", None, [p, f], ctx, size)
        call("set_source_rgb", None, [p, f, f, f], ctx, 1, 1, 1)
        call("move_to", None, [p, f, f], ctx, 92, 210)
        call("show_text", None, [p, C.c_char_p], ctx, text.encode())
        call("surface_flush", None, [p], surface)
    finally:
        call("destroy", None, [p], ctx)
        call("surface_destroy", None, [p], surface)
    for a, b in [(62, 201), (x, 420)]:
        for dy in range(-13, 14):
            for dx in range(-13, 14):
                d = abs(dx) + abs(dy)
                if d <= 12:
                    k = ((b+dy)*w+a+dx)*4
                    pixels[k:k+3] = bytes((249, 204, 152) if d <= 3 else (185, 132, 72))
    return pixels.raw


def run(root):
    sys.path.insert(0, str(root))
    import main
    from quest_capture import Scanner
    reader = Scanner()
    settings = root.parent / "quest-index.json"
    info, tracker = main._quest_catalog(settings)
    assert info["steps"] >= 16900
    assert not info["guidesMissing"] and info["guided"] >= 254 and info["endings"] >= 102
    hit = tracker.db.search("幸运的可能性")[0]
    assert hit["paths"][hit["matchPath"]]["label"] == "幸运的可能性"
    assert not hit["steps"] and tracker.current is None
    try:
        for text, x, story, step, label in [
            ("一同前往地中之盐", 950, 11022, 0, "北稍偏东"),
            ("根据钟离提示，点亮附近的方碑", 385, 11022, 5, "南 → 东 → 西 → 北"),
            ("收集柴禾", 950, 73002, 11, "枯枝"),
        ]:
            pixels = screen(text, x)
            # Exercise both read-only frames and the writable ctypes view
            # used while a Gamescope buffer is mapped.
            with memoryview(pixels) as frame, memoryview(bytearray(pixels)) as mapped:
                replies = [main._quest_reply(json.dumps(reader.scan(view, 1280, 800)), tracker)
                           for view in (frame, mapped)]
            first, active = replies
            assert first["state"] == "checking", first
            assert active["story"] == story and active["step"] == step, active
            assert label in active["instruction"], active
            assert active["direction"] == ("画面右侧 →" if x > 640 else "← 画面左侧"), active
            assert "lines" not in active
        blank = reader.scan(bytes(1280*800*4), 1280, 800)
        assert main._quest_reply(json.dumps(blank), tracker) == {"ok": True, "state": "waiting"}
        assert not settings.exists()
        print("Packaged CPU OCR, catalog, live step changes, left/right and occlusion passed")
    finally:
        reader.reader.runtime.close()


if __name__ == "__main__":
    base = Path(__file__).resolve().parents[1]
    version = json.loads((base / "plugin.json").read_bytes())["version"]
    archive = base / "out" / f"LinDeckGenshinRoutes-{version}.zip"
    with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(archive) as z:
        z.extractall(tmp)
        run(Path(tmp) / "LinDeckGenshinRoutes")
