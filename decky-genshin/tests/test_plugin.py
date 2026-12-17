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
