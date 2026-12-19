"""Headless tests. All native calls and the stdin event loop are simulated."""

import base64
import ctypes as C
import io
import json
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import Mock, call, patch
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import overlay  # noqa: E402


def png(width=360, height=510):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    pixels = zlib.compress(bytes((width * 4 + 1) * height))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", pixels) + chunk(b"IEND", b"")


PNG = png()
ENCODED = base64.b64encode(PNG).decode("ascii")


def line(**options):
    return json.dumps({"png": ENCODED, **options}).encode("ascii")


class TestOverlay(unittest.TestCase):
    def test_frame_validation(self):
        self.assertEqual(overlay.parse_frame(line()), overlay.Frame(PNG, "right", "small", 1))
        self.assertEqual(overlay.parse_frame(line(size="large", position="left", opacity=0.5)),
                         overlay.Frame(PNG, "left", "large", 0.5))
        for bad in (
            b"{}", b"[]", b"not json", line(png="not base64"), line(png="YWJj"),
            line(png=base64.b64encode(png(600, 248)).decode("ascii")),
            line(size="huge"), line(position="top"), line(opacity=True),
            line(opacity=float("nan")), line(opacity=0.49), line(opacity=1.1),
        ):
            with self.subTest(data=bad[-32:]), self.assertRaises(ValueError):
                overlay.parse_frame(bad)

    def test_scene_protocol_rejects_bad_transforms_and_unbounded_images_before_cairo(self):
        def scene(raw, put=None):
            data = dict(draw=base64.b64encode(raw).decode("ascii"))
            if put is not None:
                data["put"] = put
            return overlay.parse_frame(line(png=data)).png
        ground = struct.pack(">BhhhH", 128, -42, 160, -1571, 764)
        label = struct.pack(">Bhh", 3, 120, 80)
        rotating = struct.pack(">Bhhh", 132, 241, 55, 785)
        blob = base64.b64encode(png(100, 60)).decode("ascii")
        result = scene(ground + label + rotating, [[3, blob]])
        self.assertEqual(result.draw, [[0, -42, 160, -1571, 764], [3, 120, 80], [4, 241, 55, 785]])
        self.assertEqual(result.put[3][1:], (100, 60))
        for raw, put in [
            (ground[:-1], []), (label + ground, []), (ground + ground, []), (label*41, []),
            (struct.pack(">Bhh", 3, 8193, 1), []), (ground, [[0, blob]]),
            (label, [[3, blob], [3, blob]]), (label, [[4, blob]]), (label, [[3, ENCODED]]),
            (label, [[3, "!!!"]]), (label, [[3, 42]]), (rotating[:-1], []),
        ]:
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                scene(raw, put)

    def test_rotation_reuses_one_screen_space_mask_and_releases_it_on_resize_and_close(self):
        c = Mock()
        c.cairo_surface_status.return_value = c.cairo_status.return_value = 0
        c.cairo_image_surface_create.side_effect = [10, 11, 12, 13]
        with (patch.object(overlay.os, "geteuid", return_value=1000, create=True),
              patch.object(overlay, "libraries", return_value=(Mock(), Mock(), c)),
              patch.object(overlay.Overlay, "_connect"), patch.object(overlay.Overlay, "_create_window")):
            window = overlay.Overlay()
        try:
            window.layers[0] = (20, 400, 400)
            window.layers[1] = (21, 346, 346)
            scene = overlay.Scene([[0, 180, 173, 0, 700], [1, 180, 173]], {})
            window.frame = overlay.Frame(scene, "right", "small", 1)
            for angle in (0, 150, -3142):
                scene.draw[0][3] = angle
                window._compose(scene, 2/3)
            self.assertEqual(c.cairo_arc.call_count, 1)
            self.assertEqual(c.cairo_mask_surface.call_count, 6)
            self.assertEqual(window.mask, (11, 9, 4))
            c.cairo_surface_destroy.assert_not_called()
            window._compose(scene, 1.3 * 2/3)
            self.assertEqual(c.cairo_arc.call_count, 2)
            self.assertEqual(window.mask, (13, 11, 5))
            self.assertIn(call(11), c.cairo_surface_destroy.call_args_list)
            self.assertIn(call(2, 222, 222), c.cairo_image_surface_create.call_args_list)
            window._compose(overlay.Scene([[1, 180, 173]], {}), 1.3 * 2/3)
            self.assertEqual(c.cairo_mask_surface.call_count, 8)
        finally:
            window.close()
        self.assertCountEqual(c.cairo_surface_destroy.call_args_list, [call(i) for i in (10, 11, 12, 13, 20, 21)])

    def test_placement_scales_and_stays_on_screen(self):
        x, y, scale = overlay.placement(1280, 800, "right", "small")
        self.assertEqual((x, y, round(scale * 360), round(scale * 510)), (912, 92, 240, 340))
        _, large_y, large_scale = overlay.placement(1280, 800, "right", "large")
        self.assertEqual(round(large_scale * 360), 312)
        self.assertLess(large_y + large_scale * 510, 550)
        self.assertGreater(overlay.placement(3840, 2160, "right", "small")[2], scale * 2)
        for width, height in ((800, 480), (1280, 800), (1920, 1080), (5120, 1440), (800, 1280)):
            for size in ("small", "large"):
                left, middle, right = [
                    overlay.placement(width, height, p, size) for p in ("left", "center", "right")
                ]
                self.assertLess(left[0], middle[0])
                self.assertLess(middle[0], right[0])
                self.assertLessEqual(abs(middle[0] * 2 + round(360 * middle[2]) - width), 1)
                self.assertEqual(left[0], width - right[0] - round(360 * right[2]))
                self.assertLess(right[1] + 510 * right[2], height)

    def test_local_displays_only_and_root_refused_before_loading_libraries(self):
        for display in (None, "", ":0", "example.com:0"):
            self.assertEqual(overlay.display_candidates(display), (":0",))
        self.assertEqual(overlay.display_candidates(":1.0"), (":1.0", ":0"))
        with (patch.object(overlay.os, "geteuid", return_value=0, create=True),
              patch.object(overlay, "libraries") as libraries,
              self.assertRaisesRegex(RuntimeError, "root")):
            overlay.Overlay()
        libraries.assert_not_called()

    def test_stdio_partial_input_oversized_lines_and_eof(self):
        first, last = line(), line(position="center")
        chunks = [first[:54], first[54:] + b"\ninvalid\n"]
        chunks += [b"x" * 65536] * 17
        chunks += [b"\n" + last + b"\n", b""]
        out = io.StringIO()
        with (patch.object(overlay, "Overlay") as renderer,
              patch.object(overlay.os, "read", side_effect=chunks),
              patch.object(overlay.select, "select", return_value=([0], [], [])),
              patch.object(sys, "stdout", out)):
            overlay.main()
        replies = [json.loads(r) for r in out.getvalue().splitlines()]
        self.assertEqual([r["ok"] for r in replies], [True, False, False, True])
        self.assertIn("error", replies[2])
        renderer.return_value.update.assert_has_calls([
            call(overlay.parse_frame(first)), call(overlay.parse_frame(last))
        ])
        renderer.return_value.close.assert_called_once()

    def test_click_through_is_set_before_mapping_and_resize_redraws(self):
        x, shape, cairo = Mock(), Mock(), Mock()
        x.XOpenDisplay.side_effect = [100, 101]
        x.XInternAtom.return_value = 42
        x.XCreateColormap.return_value = 99
        x.XCreateWindow.return_value = 123
        cairo.cairo_surface_status.return_value = cairo.cairo_status.return_value = 0
        cairo.cairo_surface_get_content.return_value = 0x3000
        cairo.cairo_xlib_surface_create.return_value = 600

        def version(_display, major, minor):
            major._obj.value = minor._obj.value = 1
            return True

        def decode(read, _):
            buf = C.create_string_buffer(len(PNG))
            self.assertEqual(read(None, buf, len(PNG)), 0)
            self.assertEqual(buf.raw, PNG)
            self.assertNotEqual(read(None, buf, 1), 0)
            return 234

        def receive(_display, event):
            event._obj.type = overlay.CONFIGURE_NOTIFY

        shape.XShapeQueryVersion.side_effect = version
        cairo.cairo_image_surface_create_from_png_stream.side_effect = decode
        with (patch.object(overlay.os, "geteuid", return_value=1000, create=True),
              patch.dict(overlay.os.environ, {"DISPLAY": ":1"}),
              patch.object(overlay, "libraries", return_value=(x, shape, cairo)),
              patch.object(overlay, "root_cardinal", side_effect=[1, 0]),
              patch.object(overlay.Overlay, "_geometry", side_effect=[(1280, 800), (1920, 1080)])):
            window = overlay.Overlay()
            try:
                self.assertEqual(x.XOpenDisplay.call_args_list, [call(b":1"), call(b":0")])
                x.XCloseDisplay.assert_called_once_with(100)
                self.assertEqual(x.XCreateWindow.call_args.args[4:9], (1280, 800, 0, 32, 1))
                self.assertEqual(x.XCreateWindow.call_args.args[-1]._obj.override_redirect, 1)
                prop = x.XChangeProperty.call_args_list[0].args
                self.assertEqual(prop[2:6], (42, overlay.XA_CARDINAL, 32, 0))
                self.assertEqual(prop[6]._obj.value, 1)
                shape.XShapeCombineRectangles.assert_called_once_with(101, 123, 2, 0, 0, None, 0, 0, 0)
                x.XMapRaised.assert_not_called()
                window.update(overlay.parse_frame(line()))
                window.update(overlay.parse_frame(line(opacity=0.6)))
                x.XMapRaised.assert_called_once_with(101, 123)
                cairo.cairo_image_surface_create_from_png_stream.assert_called_once()
                x.XPending.side_effect = [1, 1, 0, 0]
                x.XNextEvent.side_effect = receive
                window.events()
                x.XResizeWindow.assert_called_once_with(101, 123, 1920, 1080)
                cairo.cairo_xlib_surface_set_size.assert_called_once_with(600, 1920, 1080)
                self.assertEqual(cairo.cairo_paint_with_alpha.call_count, 3)
                self.assertEqual(cairo.cairo_paint_with_alpha.call_args.args[1], 0.6)
            finally:
                window.close()
        x.XDestroyWindow.assert_called_once_with(101, 123)
        x.XCloseDisplay.assert_called_with(101)
        cairo.cairo_surface_destroy.assert_has_calls([call(234), call(600)])


if __name__ == "__main__":
    unittest.main()
