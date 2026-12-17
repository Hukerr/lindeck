"""RPC tests without a display server, Decky, subprocesses or live HTTP."""
import asyncio
import base64
import json
import math
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import AsyncMock, Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import main
from test_overlay import ENCODED

META = ("a"*32, 24207, 16411, 36864, 32768)
CROP = dict(x=0.0125, y=0.016, width=0.16, height=0.25, size=160)
MINIMAP = dict(ok=True, rgb=base64.b64encode(bytes(160 * 160 * 3)).decode("ascii"),
               width=160, height=160, screen_width=1280, screen_height=800)


def worker(reply):
    child = Mock(returncode=None)
    child.stdin.drain = AsyncMock()
    child.stdout.readline = AsyncMock(return_value=json.dumps(reply).encode() + b"\n")
    child.wait = AsyncMock()
    return child


class PluginTests(unittest.IsolatedAsyncioTestCase):
    def test_projection_handles_tile_boundaries(self):
        for span in (40, 90, 256, 300, 512, 1024):
            tiles = list(main._region(META, 0, 0, span))
            self.assertTrue(1 <= len(tiles) <= 4)
            for url, left, top, width in tiles:
                self.assertTrue(url.startswith(main.TILES + "/" + META[0] + "/"))
                self.assertTrue(left < 1 and top < 1 and left + width > 0 and top + width > 0)
        for pos in ((0,0,0), (0,0,1025), (math.inf,0,40), (-24500,308,40), ("evil",5,42)):
            with self.assertRaises(ValueError):
                list(main._region(META, *pos))

    async def test_online_map_without_login_or_custom_url_and_offline_fallback(self):
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        with patch.object(main, "_geometry", return_value=META), patch.object(main, "_tile",return_value="webp") as tile:
            result = await widget.map_tiles(4, 73.75, 40)
            self.assertEqual(len(result), 1)
            self.assertTrue(tile.call_args.args[0].endswith("/94_64_P0.webp"))
            self.assertEqual(result[0]["webp"], "webp")
        with patch.object(main, "_geometry", side_effect=TimeoutError):
            self.assertEqual(await widget.map_tiles(0, 0, 100), [])

    async def test_registration_detail_is_limited_to_nine_public_tiles(self):
        for span in (40, 256, 257, 512, 513, 1024):
            tiles = list(main._region(META, 0, 0, span, True))
            self.assertTrue(1 <= len(tiles) <= 9)
            self.assertTrue(all(t[0].endswith("_P0.webp" if span <= 512 else "_N1.webp") for t in tiles))
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        with patch.object(main, "_geometry", return_value=META), patch.object(main, "_tile", return_value="mock"):
            self.assertEqual(len(await widget.map_tiles(0, 0, 512, True)), 9)
            self.assertEqual(len(await widget.map_tiles(0, 0, 512)), 4)
            self.assertEqual(await widget.map_tiles(0, 0, 1025, True), [])

    async def test_progress_survives_restart_and_failed_write(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=folder)):
            plugin = main.Plugin()
            await plugin._main()
            self.assertEqual(await plugin.get_progress(), {})
            state = {"progress": {"knights": {"index": 2, "collected": [2118]}}}
            await plugin.save_progress(state)
            with self.assertRaises(ValueError):
                await plugin.save_progress({"large": "x" * 41000})
            await plugin._unload()
            plugin = main.Plugin()
            await plugin._main()
            self.assertEqual(await plugin.get_progress(), state)
            await plugin._unload()

    async def test_only_explicit_frames_start_a_worker_and_hiding_closes_its_input(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=folder)), \
             patch.object(main.os, "geteuid", return_value=1000, create=True), \
             patch.object(main.asyncio, "create_subprocess_exec", new_callable=AsyncMock) as spawn:
            plugin = main.Plugin()
            await plugin._main()
            spawn.assert_not_called()
            child = Mock(returncode=None)
            child.stdin.drain = AsyncMock()
            child.stdout.readline = AsyncMock(return_value=b'{"ok":true}\n')
            child.wait = AsyncMock()
            spawn.return_value = child
            rejected = await plugin.show_overlay("invalid", "right", "small", 0.9)
            self.assertFalse(rejected["ok"])
            spawn.assert_not_called()
            for pos in ("right", "left"):
                self.assertTrue((await plugin.show_overlay(ENCODED, pos, "small", 0.9))["ok"])
            spawn.assert_awaited_once()
            self.assertTrue(await plugin.heartbeat())
            sent = json.loads(child.stdin.write.call_args.args[0])
            self.assertEqual(sent["position"], "left")
            self.assertTrue(base64.b64decode(sent["png"]).startswith(b"\x89PNG"))
            await plugin.hide_overlay()
            child.stdin.close.assert_called_once()
            self.assertFalse(await plugin.heartbeat())
            await plugin._unload()


class CaptureRpcTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.overlay = worker({"ok": True})
        self.reader = worker(MINIMAP)
        self.spawn = AsyncMock(side_effect=[self.overlay, self.reader])
        for mocked in (
            patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=".")),
            patch.object(main.os, "geteuid", return_value=1000, create=True),
            patch.object(main.asyncio, "create_subprocess_exec", self.spawn),
        ):
            mocked.start()
            self.addCleanup(mocked.stop)
        self.plugin = main.Plugin()
        await self.plugin._main()
        self.addAsyncCleanup(self.plugin._unload)

    async def show(self):
        self.assertTrue((await self.plugin.show_overlay(ENCODED, "right", "small", 1))["ok"])

    async def test_requires_visible_overlay_and_explicit_valid_crop(self):
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
        self.spawn.assert_not_called()
        await self.show()
        for invalid in (None, {}, {"probe": True}, {**CROP, "size": 192}, {**CROP, "x": 0.9},
                        {**CROP, "source": "camera"}, {**CROP, "width": math.inf}):
            self.assertFalse((await self.plugin.capture_minimap(invalid))["ok"])
        with patch.object(main.os, "geteuid", return_value=0):
            self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
        self.spawn.assert_awaited_once()
        self.assertEqual(await self.plugin.capture_minimap(CROP), MINIMAP)
        self.assertEqual(await self.plugin.capture_minimap(CROP), MINIMAP)
        self.assertEqual(self.spawn.await_count, 2)
        args, kwargs = self.spawn.call_args
        self.assertEqual(args, ("/usr/bin/python3", "-I", str(main.ROOT / "capture.py")))
        self.assertEqual(kwargs["env"]["XDG_RUNTIME_DIR"], "/run/user/1000")
        self.assertGreater(kwargs["limit"], len(json.dumps(MINIMAP)))
        self.assertEqual(json.loads(self.reader.stdin.write.call_args.args[0]), CROP)
        await self.plugin.stop_capture()
        self.reader.stdin.close.assert_called_once()
        self.overlay.stdin.close.assert_not_called()
        self.assertTrue(await self.plugin.heartbeat())

    async def test_hide_discards_a_late_frame_without_blocking_overlay_updates(self):
        await self.show()
        started, release = asyncio.Event(), asyncio.Event()

        async def pending():
            started.set()
            await release.wait()
            return json.dumps(MINIMAP).encode()

        self.reader.stdout.readline.side_effect = pending
        pending_rpc = asyncio.create_task(self.plugin.capture_minimap(CROP))
        await asyncio.wait_for(started.wait(), 1)
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
        await asyncio.wait_for(self.show(), 1)
        await asyncio.wait_for(self.plugin.hide_overlay(), 1)
        self.reader.stdin.close.assert_called_once()
        release.set()
        self.assertFalse((await pending_rpc)["ok"])
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
        self.assertEqual(self.spawn.await_count, 2)

    async def test_stop_during_launch_prevents_any_capture_request(self):
        await self.show()
        started, release = asyncio.Event(), asyncio.Event()

        async def delayed(*args, **kwargs):
            started.set()
            await release.wait()
            return self.reader

        self.spawn.side_effect = delayed
        pending_rpc = asyncio.create_task(self.plugin.capture_minimap(CROP))
        await asyncio.wait_for(started.wait(), 1)
        await self.plugin.stop_capture()
        release.set()
        self.assertFalse((await pending_rpc)["ok"])
        self.reader.stdin.write.assert_not_called()
        self.reader.stdin.close.assert_called_once()

    async def test_capture_timeout_and_bad_reply_cannot_leave_a_worker(self):
        await self.show()
        self.reader.stdout.readline.side_effect = asyncio.TimeoutError()
        self.reader.wait.side_effect = [asyncio.TimeoutError(), 0]
        failed = await self.plugin.capture_minimap(CROP)
        self.assertFalse(failed["ok"])
        self.assertIn("超时", failed["error"])
        self.reader.kill.assert_called_once()
        self.assertTrue(await self.plugin.heartbeat())
        bad = worker({**MINIMAP, "rgb": "bad"})
        self.spawn.side_effect = [bad]
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
        bad.stdin.close.assert_called_once()

    async def test_unload_stops_both_workers(self):
        await self.show()
        self.assertTrue((await self.plugin.capture_minimap(CROP))["ok"])
        await self.plugin._unload()
        self.reader.stdin.close.assert_called_once()
        self.overlay.stdin.close.assert_called_once()
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])

    async def test_heartbeat_timeout_reaps_overlay_and_capture(self):
        await self.show()
        self.assertTrue((await self.plugin.capture_minimap(CROP))["ok"])
        self.plugin._last_seen = asyncio.get_running_loop().time() - 20
        with patch.object(main.asyncio, "sleep", new=AsyncMock(side_effect=[None, asyncio.CancelledError()])):
            with self.assertRaises(asyncio.CancelledError):
                await self.plugin._watch()
        self.reader.stdin.close.assert_called_once()
        self.overlay.stdin.close.assert_called_once()
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
