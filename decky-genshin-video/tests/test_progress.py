import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

with patch.dict(sys.modules, {"decky": SimpleNamespace()}):
    import main


class ProgressTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        main.decky.DECKY_PLUGIN_SETTINGS_DIR = temp.name
        self.path = Path(temp.name) / "video-progress.json"
        self.state = {"version": 1, "last": 27798929901, "positions": {"27798929901": 452},
                      "completed": [], "settings": {"speed": 0.75}}
        self.plugin = main.Plugin()
        await self.plugin._main()

    async def test_round_trip_and_no_map_files(self):
        with self.assertRaises(ValueError):
            await self.plugin.save_video_state(self.state)
        self.assertIsNone(await self.plugin.get_video_state())
        await self.plugin.save_video_state(self.state)
        await self.plugin._unload()
        await self.plugin._main()
        self.assertEqual(await self.plugin.get_video_state(), self.state)
        self.assertEqual(list(self.path.parent.iterdir()), [self.path])

    async def test_malformed_and_oversized_files_survive(self):
        for bad in (b"[", b"null", b"{}", b"x" * (main.MAX_BYTES + 1)):
            self.path.write_bytes(bad)
            with self.assertRaises(ValueError):
                await self.plugin.get_video_state()
            with self.assertRaises(ValueError):
                await self.plugin.save_video_state(self.state)
            self.assertEqual(self.path.read_bytes(), bad)

    async def test_interrupted_write_leaves_previous_progress(self):
        await self.plugin.get_video_state()
        await self.plugin.save_video_state(self.state)
        newer = {**self.state, "last": 12}
        with patch.object(main.os, "replace", side_effect=OSError("full disk")), self.assertRaises(OSError):
            await self.plugin.save_video_state(newer)
        self.assertEqual(json.loads(self.path.read_bytes()), self.state)
        self.assertEqual(list(self.path.parent.iterdir()), [self.path])
