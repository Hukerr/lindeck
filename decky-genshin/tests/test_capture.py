"""Synthetic pixels and mocked PipeWire/GStreamer only. No live display or media tools."""

import base64
import ctypes as C
import hashlib
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import capture  # noqa: E402


REQUEST = dict(x=0.0125, y=0.016, width=0.16, height=0.25, size=160)
FRAME = json.dumps(REQUEST).encode()
SOURCE = capture.Source(81, 1701)


def node(node_id=81, name="gamescope", kind="Video/Source", serial=1701, **props):
    return {"id": node_id, "type": capture.NODE, "info": {"props": {
        "node.name": name, "media.class": kind, "object.serial": serial, **props,
    }}}


def connected(output=81):
    return [
        node(), node(84, capture.CLIENT, "Stream/Input/Video", 1800),
        {"id": 85, "type": capture.LINK, "info": {"output-node-id": output, "input-node-id": 84}},
    ]


class TestCapture(unittest.TestCase):
    def test_accepts_only_an_explicit_unambiguous_gamescope_video_output(self):
        others = [node(name="camera"), node(name="gamescope-window"), node(kind="Audio/Source"),
                  node(kind="Stream/Output/Video"), node(serial="7 ! filesink"),
                  node(**{"api.v4l2.path": "/dev/video0"}), node(**{"device.id": 2})]
        self.assertEqual(capture.gamescope_source(others + [node(serial="1701")]), SOURCE)
        owner = {"id": 6, "type": "PipeWire:Interface:Client",
                 "info": {"props": {"application.process.binary": "different-app"}}}
        for objects in ([], others, [node(), node(82, serial=1990)], [node(**{"client.id": 6}), owner]):
            with self.assertRaises(RuntimeError):
                capture.gamescope_source(objects)

    def test_rejects_reused_ids_foreign_and_missing_links(self):
        capture.verify_link(connected(), SOURCE)
        for objects in (connected(88), connected()[:-1], connected() + connected(90)[-1:],
                        [node(serial=1999)] + connected()[1:]):
            with self.assertRaises(RuntimeError):
                capture.verify_link(objects, SOURCE)

    def test_single_target_and_bounded_queue(self):
        cmd = capture.pipeline_description(SOURCE).decode()
        self.assertIn("target-object=1701", cmd)
        for key in ("node.dont-fallback", "node.dont-reconnect", "node.dont-move"):
            self.assertIn(key + "=(string)true", cmd)
        self.assertIn("format=BGRx", cmd)
        self.assertIn("max-buffers=1 drop=true", cmd)
        self.assertIn("enable-last-sample=false", cmd)
        self.assertNotIn("filesink", cmd)

    def test_crop_validation(self):
        self.assertIsNone(capture.parse_request(b'{"probe":true}'))
        self.assertEqual(capture.parse_request(FRAME), capture.Crop(**REQUEST))
        for extra in ({"x": -0.1}, {"x": 0.4}, {"y": 0.7}, {"y": True}, {"height": 1},
                      {"width": float("nan")}, {"size": 500}, {"size": 128.0},
                      {"target": "camera"}, {"probe": True}):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                capture.parse_request(json.dumps({**REQUEST, **extra}).encode())
        with self.assertRaises(ValueError):
            capture.parse_request(b" " * (capture.MAX_LINE + 1))

    def test_copies_only_selected_rows_and_converts_bgrx_to_rgb(self):
        # In a synthetic 10x10 image, the 2x2 crop starts at pixel (1, 1).
        offsets = []

        def row(offset, length):
            offsets.append((offset, length))
            return bytes((1, 2, 3, 255, 4, 5, 6, 0))

        rgb = capture.crop_rgb(capture.Crop(0.1, 0.1, 0.2, 0.2, 4), 10, 10, row)
        self.assertEqual(offsets, [(44, 8), (84, 8)])
        self.assertEqual(rgb, (bytes((3, 2, 1)) * 2 + bytes((6, 5, 4)) * 2) * 4)

    def test_sparse_and_full_pixels_are_identical_on_scaled_crops(self):
        pairs = [(x, y) for y, row in enumerate(capture.sample_rows()) for x in row]
        self.assertEqual(len(pairs), 5337)
        self.assertEqual(hashlib.sha256(bytes(c for p in pairs for c in p)).hexdigest(),
                         "55f0cb39f8cb85bc97fd5f5c90d51e0fd9f543a235fad1f2bef1c2bd8ed90c90")
        crop = capture.Crop(80/1280, 31/800, 119/1280, 119/800, 160)
        for w, h in [(1280, 800), (960, 540), (1920, 820), (1080, 1920), (1920, 1080), (2560, 1600)]:
            def row(offset, length):
                return bytes((i + offset//64) % 251 for i in range(length))
            full = capture.crop_rgb(crop, w, h, row)
            part = capture.crop_rgb(crop._replace(sparse=True), w, h, row)
            positions = [((2*x+1)*round(crop.width*w)//320, (2*y+1)*round(crop.height*h)//320)
                         for x, y in pairs]
            unique = dict.fromkeys(positions)
            self.assertEqual(len(part), 3*len(unique))
            if w == 1280:
                self.assertEqual(len(unique), 3373)
            expanded = {p: part[i*3:i*3+3] for i, p in enumerate(unique)}
            self.assertEqual(b"".join(expanded[p] for p in positions),
                             b"".join(full[k:k+3] for k in (3*(x + y*160) for x, y in pairs)))

    def test_single_memory_maps_once_per_crop_with_matching_fallback_and_guaranteed_unmap(self):
        gst = Mock()
        screen = bytes(range(256)) * (1280 * 800 * 4 // 256)
        native = C.create_string_buffer(screen)
        crop = capture.Crop(80/1280, 31/800, 119/1280, 119/800, 160, True)

        def extract(buf, offset, dest, length):
            y, x = divmod(offset // 4, 1280)
            self.assertTrue(x == 80 and 31 <= y < 150 and length == 119*4)
            C.memmove(dest, screen[offset:offset + length], length)
            return length

        def acquire(buf, info, flags):
            self.assertEqual((buf, flags), (123, 1))
            info._obj.data = C.addressof(native)
            info._obj.size = len(screen)
            return True

        gst.gst_buffer_n_memory.return_value = 2
        gst.gst_buffer_extract.side_effect = extract
        ref = capture.buffer_rgb(gst, 123, crop, 1280, 800)
        self.assertEqual(gst.gst_buffer_extract.call_count, 73)
        gst.gst_buffer_map.assert_not_called()
        gst.gst_buffer_n_memory.return_value = 1
        gst.gst_buffer_map.side_effect = acquire
        self.assertEqual(capture.buffer_rgb(gst, 123, crop, 1280, 800), ref)
        self.assertEqual(gst.gst_buffer_extract.call_count, 73)
        self.assertEqual(gst.gst_buffer_map.call_count, 1)
        self.assertIs(gst.gst_buffer_map.call_args.args[1]._obj, gst.gst_buffer_unmap.call_args.args[1]._obj)
        with self.assertRaises(RuntimeError):
            capture.buffer_rgb(gst, 123, crop, 1280, 900)
        with patch.object(capture, "crop_rgb", side_effect=RuntimeError("crop failed")), self.assertRaises(RuntimeError):
            capture.buffer_rgb(gst, 123, crop, 1280, 800)
        self.assertEqual(gst.gst_buffer_unmap.call_count, 3)
        gst.gst_buffer_map.side_effect = None
        gst.gst_buffer_map.return_value = False
        self.assertEqual(capture.buffer_rgb(gst, 123, crop, 1280, 800), ref)
        self.assertEqual(gst.gst_buffer_unmap.call_count, 3)
        self.assertEqual(gst.gst_buffer_extract.call_count, 146)

    def test_native_capture_contract_and_cleanup(self):
        gst, app, glib = Mock(), Mock(), Mock()
        gst.gst_parse_launch.return_value = 1
        gst.gst_bin_get_by_name.return_value = 2
        gst.gst_structure_get_string.return_value = b"BGRx"
        gst.gst_buffer_get_size.return_value = 1280 * 800 * 4
        app.gst_app_sink_try_pull_sample.side_effect = [3, 4, 5, 6, None, None]

        def dimension(_spec, name, dest):
            dest._obj.value = 1280 if name == b"width" else 800
            return 1

        def read(_buffer, offset, dest, length):
            self.assertLessEqual(length, 205 * 4)
            self.assertLess(offset, 214 * 1280 * 4)
            C.memmove(dest, b"\x01\x02\x03\xff" * (length // 4), length)
            return length

        gst.gst_structure_get_int.side_effect = dimension
        gst.gst_buffer_extract.side_effect = read
        with (patch.object(capture, "graph", return_value=connected()),
              patch.object(capture, "libraries", return_value=(gst, app, glib))):
            session = capture.Capture()
            gst.gst_element_set_state.assert_not_called()
            result = session.read(capture.parse_request(FRAME))
            self.assertEqual((result["screen_width"], result["screen_height"]), (1280, 800))
            self.assertEqual(base64.b64decode(result["rgb"]), b"\x03\x02\x01" * 160 * 160)
            self.assertEqual(gst.gst_mini_object_unref.call_args_list, [call(3), call(4)])
            gst.gst_sample_get_buffer.assert_called_once_with(4)
            self.assertEqual(app.gst_app_sink_try_pull_sample.call_args_list,
                             [call(2, 1_100_000_000), call(2, 0)])
            self.assertEqual(gst.gst_buffer_extract.call_count, 160)
            reduced = capture.parse_request(json.dumps(dict(REQUEST, samples="")).encode())
            compact = session.read(reduced)
            self.assertEqual(len(compact["rgb"]), 21348)
            self.assertEqual(len(compact["token"]), 32)
            gst.gst_sample_get_buffer.assert_called_with(5)
            self.assertEqual(app.gst_app_sink_try_pull_sample.call_count, 3)
            # A slow graph check followed by no newer frame must not block.
            session.checked -= 6
            self.assertNotIn("rgb", session.read(reduced._replace(previous=compact["token"])))
            gst.gst_sample_get_buffer.assert_called_with(6)
            self.assertEqual(app.gst_app_sink_try_pull_sample.call_args_list[-1], call(2, 0))
            self.assertEqual(gst.gst_mini_object_unref.call_args_list, [call(i) for i in range(3, 7)])
            with self.assertRaisesRegex(RuntimeError, "超时"):
                session.read(capture.parse_request(FRAME))
            session.close()
            session.close()
            self.assertEqual(gst.gst_element_set_state.call_args_list, [call(1, 4), call(1, 1)])
            self.assertEqual(gst.gst_object_unref.call_args_list, [call(2), call(1)])

    def test_wrong_link_drops_sample_without_copying_any_pixels(self):
        gst, app, glib = Mock(), Mock(), Mock()
        app.gst_app_sink_try_pull_sample.return_value = 123
        with (patch.object(capture, "graph", return_value=connected(91)),
              patch.object(capture, "libraries", return_value=(gst, app, glib))):
            session = capture.Capture()
            with self.assertRaises(RuntimeError):
                session.read(capture.parse_request(FRAME))
            gst.gst_buffer_extract.assert_not_called()
            gst.gst_mini_object_unref.assert_called_once_with(123)
            session.close()

    def test_watch_responds_to_the_first_change_and_never_reads_after_close(self):
        idle = {"ok": True, "token": "2"*32}
        changed = {"ok": True, "token": "3"*32, "rgb": "test"}
        crop = capture.parse_request(json.dumps(dict(REQUEST, samples=idle["token"], pace="watch")).encode())
        for n in range(4):
            reader = Mock()
            reader.read.side_effect = [idle]*n + [changed]
            with (patch.object(capture.select, "select", return_value=([], [], [])) as wait,
                  patch.object(capture.time, "monotonic", return_value=1)):
                result, _ = capture.read_motion(reader, crop, 1)
            self.assertIs(result, changed)
            self.assertEqual(reader.read.call_count, n+1)
            self.assertEqual(wait.call_count, n)
            for task in wait.call_args_list:
                self.assertAlmostEqual(task.args[3], 1/30)
        for pace, closed, count in [("watch", False, 4), ("watch", True, 1), ("turn", False, 1), ("", False, 1)]:
            reader = Mock()
            reader.read.return_value = idle
            with patch.object(capture.select, "select", return_value=([0] if closed else [], [], [])):
                result, _ = capture.read_motion(reader, crop._replace(pace=pace), 0)
            self.assertIs(result, idle)
            self.assertEqual(reader.read.call_count, count)
        for bad in ({"pace":"turn"}, {"pace":"watch","samples":""}, {"pace":"bad","samples":"0"*32}):
            with self.assertRaises(ValueError):
                capture.parse_request(json.dumps(dict(REQUEST, **bad)).encode())

    def test_metadata_failure_is_bounded(self):
        with patch.object(capture.subprocess, "run", side_effect=capture.subprocess.TimeoutExpired("pw-dump", 1)) as run:
            with self.assertRaisesRegex(RuntimeError, "超时"):
                capture.graph()
            self.assertEqual(run.call_args.args[0], ["/usr/bin/pw-dump"])
            self.assertLessEqual(run.call_args.kwargs["timeout"], 2)

    def test_protocol_limiter_root_idle_and_eof(self):
        def simulate(uid, chunks):
            stdout = io.StringIO()
            with (patch.object(capture.os, "geteuid", return_value=uid, create=True),
                  patch.dict(capture.os.environ, {}),
                  patch.object(capture.os, "read", side_effect=chunks),
                  patch.object(capture.select, "select", return_value=([0], [], [])),
                  patch.object(capture.signal, "alarm", create=True),
                  patch.object(capture.time, "monotonic", return_value=10),
                  patch.object(capture.time, "sleep") as delay,
                  patch.object(capture, "Capture") as backend,
                  patch.object(sys, "stdout", stdout)):
                backend.return_value.read.return_value = {"ok": True, "rgb": "AA=="}
                capture.main()
                return backend, delay, [json.loads(line) for line in stdout.getvalue().splitlines()]

        backend, _, replies = simulate(0, [FRAME + b"\n", b""])
        backend.assert_not_called()
        self.assertIn("root", replies[0]["error"])
        backend, _, replies = simulate(1000, [b'{"probe":true}\n', b""])
        backend.return_value.read.assert_not_called()
        self.assertEqual(replies, [{"ok": True, "source": "gamescope"}])
        backend, delay, replies = simulate(1000, [b"bad\n" + FRAME[:20], FRAME[20:] + b"\n" + FRAME + b"\n", b""])
        self.assertEqual([r["ok"] for r in replies], [False, True, True])
        self.assertAlmostEqual(delay.call_args.args[0], 1 / 30)
        backend.return_value.close.assert_called_once()
        with patch.object(capture.select, "select", return_value=([], [], [])) as wait:
            self.assertEqual(list(capture.requests()), [])
            self.assertLessEqual(wait.call_args.args[3], 6)


if __name__ == "__main__":
    unittest.main()
