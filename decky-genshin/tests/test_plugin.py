"""RPC tests without a display server, Decky, subprocesses or live HTTP."""
import asyncio
import base64
import json
import math
import os
from pathlib import Path
import ssl
import sys
import tempfile
import threading
import unittest
from unittest.mock import AsyncMock, Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import main
from test_overlay import ENCODED

META = ("a"*32, 24207, 16411, 36864, 32768)
WEBP = b"RIFF" + (16).to_bytes(4, "little") + b"WEBPVP8L" + (4).to_bytes(4, "little") + bytes(4)
TILE = base64.b64encode(WEBP).decode("ascii")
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
    def test_map_https_uses_decky_ca_even_with_empty_system_trust(self):
        # Decky's Linux binary can point at a CA directory absent on SteamOS.
        # The platform store and certifi are additive. Neither failure may
        # turn off certificate or hostname verification.
        def empty_store():
            return ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)

        def reset():
            main._map_ssl_context.cache_clear()

        reset()
        self.addCleanup(reset)
        for bundle in ("decky-ca.pem", None):
            reset()
            where = Mock(return_value=bundle)
            certifi = Mock(where=where) if bundle else None
            with (patch.dict(sys.modules, {"certifi": certifi}),
                  patch.object(ssl, "create_default_context", side_effect=empty_store),
                  patch.object(ssl.SSLContext, "load_verify_locations") as load,
                  patch.object(main, "urlopen") as connect):
                connect.return_value.__enter__.return_value.read.return_value = WEBP
                self.assertEqual(main._read(main.INFO, 4096), WEBP)
                context = connect.call_args.kwargs["context"]
                self.assertTrue(context.check_hostname)
                self.assertEqual(context.verify_mode, ssl.CERT_REQUIRED)
                if bundle:
                    load.assert_called_once_with(cafile=bundle)
                self.assertIs(main._map_ssl_context(), context)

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

    def test_map7_uses_its_own_projection_and_tile_namespace(self):
        tiles = list(main._region(main.ENKANOMIYA_META, 0, 0, 512, overview=True, map_id=7))
        self.assertTrue(tiles)
        self.assertTrue(all(url.startswith("https://act-webstatic.mihoyo.com/ys-map-op/map/7/") for url, *_ in tiles))
        self.assertIn(main.ENKANOMIYA_META[0], tiles[0][0])
        self.assertEqual(main._cache_directory(7).name, "map-7")
        self.assertNotEqual(next(main._region(main.ATLAS_META, 0, 0, 512, overview=True))[0], tiles[0][0])

    async def test_old_sea_uses_map_34_for_tiles_and_local_cache_only(self):
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        self.assertEqual(main._geometry(34), ("9af6a4747bab91f96c598f8e8a9b7ce5", 2144, 2140, 4096, 4096))
        self.assertEqual(main._cache_directory(34).name, "map-34")
        with patch.object(main, "_tile", return_value=WEBP) as request:
            first = await widget.map_tiles(0, 0, 512, True, True, 34)
            self.assertTrue(first)
            self.assertTrue(await widget.overview_tiles(0, 0, 3072, True, 34))
            self.assertTrue(all("/map/34/" + main.SEA_META[0] in call.args[0] for call in request.call_args_list))
            request.reset_mock()
            await widget.set_map_online(False)
            self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, 34), first)
            for other in (2, 7, 9, 36, "34", True):
                self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, other), [])
            request.assert_not_called()

    async def test_sacred_mountain_has_its_own_tiles_even_when_the_old_sea_is_cached(self):
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        self.assertEqual(main._geometry(36), ("bb19ccbed47e8d9dca730050219d0b90", 2200, 1823, 4096, 4096))
        self.assertEqual(main._cache_directory(36).name, "map-36")
        with patch.object(main, "_tile", return_value=WEBP) as request:
            self.assertTrue(await widget.map_tiles(0, 0, 512, True, True, 34))
            request.reset_mock()
            self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, 36), [])
            first = await widget.map_tiles(0, 0, 512, True, True, 36)
            self.assertTrue(first)
            self.assertTrue(await widget.overview_tiles(0, 0, 3072, True, 36))
            self.assertTrue(request.called)
            self.assertTrue(all("/map/36/" + main.MOUNTAIN_META[0] in call.args[0] for call in request.call_args_list))
            request.reset_mock()
            await widget.set_map_online(False)
            self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, 36), first)
            for wrong in (2, 7, 9, "36", True, 36.0):
                self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, wrong), [])
            request.assert_not_called()

    async def test_moon_and_temple_keep_separate_cache_and_stop_at_the_last_published_level(self):
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        for mid, meta, last in [(37, main.TEMPLE_META, "N2"), (40, main.MOON_META, "N3")]:
            with patch.object(main, "_tile", return_value=WEBP) as request:
                self.assertEqual(main._cache_directory(mid).name, f"map-{mid}")
                self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, mid), [])
                await widget.set_map_online(True)
                tiles = await widget.map_tiles(0, 0, 512, True, True, mid)
                self.assertTrue(tiles)
                self.assertTrue(all(f"/map/{mid}/{meta[0]}" in c.args[0] for c in request.call_args_list))
                request.reset_mock()
                self.assertTrue(await widget.overview_tiles(0, 0, 8192, True, mid))
                self.assertTrue(request.called)
                self.assertTrue(all(last in c.args[0] for c in request.call_args_list))
                await widget.set_map_online(False)
                request.reset_mock()
                self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, mid), tiles)
                self.assertEqual(await widget.map_tiles(0, 0, 512, True, False, str(mid)), [])
                request.assert_not_called()

    def test_northern_copies_keep_original_bytes_even_after_switching_to_sky_maps(self):
        for nation in ["挪德卡莱", "至冬"]:
            with tempfile.TemporaryDirectory() as folder:
                original = Path(folder) / "progress.json"
                path = original.with_name("progress-smart.json")
                source = "guide:" + nation
                anchor = 88198 if nation == "挪德卡莱" else 100740
                ledger = {"confirmed": [], "visited": [anchor], "cursor": {source: anchor}}
                main._save(original, {"route": source, "ledger": ledger})
                before = original.read_bytes()
                state = {"route": source+":collect", "ledger": ledger, "northCounts": {"101945": 2}}
                data = {"version": 1, "active": True, "state": state, "anchor": anchor, "source": source}
                main._write_smart(path, data, None)
                for key in ["guide:霜月", "guide:空之神殿"]:
                    state.update(route=key + ":collect")
                    main._write_smart(path, data, True)
                    with self.assertRaises(ValueError):
                        main._write_smart(path, dict(data, source=key), True)
                    self.assertEqual(main._read_smart(path), data)
                self.assertEqual(original.read_bytes(), before)

    async def test_online_map_without_login_or_custom_url_and_offline_fallback(self):
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        with patch.object(main, "_geometry", return_value=META), patch.object(main, "_tile", return_value=WEBP) as tile:
            result = await widget.map_tiles(4, 73.75, 40)
            self.assertEqual(len(result), 1)
            self.assertTrue(tile.call_args.args[0].endswith("/94_64_P0.webp"))
            self.assertEqual(result[0]["webp"], TILE)
        widget._map_cache = main._MapCache()
        with (patch.object(main, "_geometry", side_effect=TimeoutError),
              patch.object(main, "_tile", side_effect=TimeoutError)):
            self.assertEqual(await widget.map_tiles(0, 0, 100), [])

    async def test_registration_detail_is_limited_to_nine_public_tiles(self):
        for span in (40, 256, 257, 512, 513, 1024):
            tiles = list(main._region(META, 0, 0, span, True))
            self.assertTrue(1 <= len(tiles) <= 9)
            self.assertTrue(all(t[0].endswith("_P0.webp" if span <= 512 else "_N1.webp") for t in tiles))
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        with patch.object(main, "_geometry", return_value=META), patch.object(main, "_tile", return_value=WEBP):
            self.assertEqual(len(await widget.map_tiles(0, 0, 512, True)), 9)
            self.assertEqual(len(await widget.map_tiles(0, 0, 512)), 4)
            self.assertEqual(await widget.map_tiles(0, 0, 1025, True), [])

    def test_overview_maximum_zoom_and_clipped_edges(self):
        for span, suffix in ((40, "P0"), (512, "P0"), (513, "N1"), (2048, "N2"),
                             (4096, "N3"), (8192, "N4"), (9999, "N4"), (32768, "N4")):
            for x, y in ((0, 0), (-12148, 3098), (-24207, -16411), (12657, 16357)):
                tiles = list(main._region(META, x, y, span, overview=True))
                self.assertTrue(1 <= len(tiles) <= 9)
                for url, left, top, side in tiles:
                    self.assertTrue(url.endswith(f"_{suffix}.webp"))
                    self.assertTrue(left < 1 and top < 1 and left + side > 0 and top + side > 0)
                    self.assertTrue(0 <= x + META[1] + (left - 0.5) * span < META[3])
                    self.assertTrue(0 <= y + META[2] + (top - 0.5) * span < META[4])
        # The one in-bounds quarter keeps its original projection on the canvas.
        corner = list(main._region(META, -24207, -16411, 512, overview=True))
        self.assertEqual(corner, [(f"{main.TILES}/{META[0]}/0_0_P0.webp", 0.5, 0.5, 0.5)])
        self.assertEqual(list(main._region(META, 30000, 30000, 512, overview=True)), [])

    async def test_overview_skips_missing_tiles_without_changing_local_registration(self):
        widget = main.Plugin()
        widget._maps = asyncio.Semaphore(1)
        failed = next(main._region(META, 0, 0, 512, overview=True))[0]

        def read(url):
            if url == failed:
                raise TimeoutError()
            return WEBP

        with (patch.object(main, "_geometry", return_value=META),
              patch.object(main, "_tile", side_effect=read) as tile):
            result = await widget.overview_tiles(0, 0, 512)
            self.assertEqual(len(result), 8)
            self.assertTrue(all(t["webp"] == TILE for t in result))
            self.assertEqual(tile.call_count, 9)
            self.assertEqual(await widget.map_tiles(0, 0, 512, True), [])
            await widget.overview_tiles(0, 0, 32768)
            self.assertLessEqual(tile.call_count, 27)
        with (patch.object(main, "_geometry", return_value=META),
              patch.object(main, "_tile") as tile):
            for span in (39, 32769, False, math.nan, 10**500):
                self.assertEqual(await widget.overview_tiles(0, 0, span), [])
            self.assertEqual(await widget.overview_tiles(math.inf, 0, 1024), [])
            tile.assert_not_called()
        widget._map_cache = main._MapCache()
        with (patch.object(main, "_geometry", side_effect=TimeoutError()),
              patch.object(main, "_tile", side_effect=TimeoutError())):
            self.assertEqual(await widget.overview_tiles(0, 0, 4096), [])

    async def test_progress_survives_restart_and_failed_write(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=folder)):
            plugin = main.Plugin()
            await plugin._main()
            self.assertEqual(await plugin.get_progress(), {})
            state = {"progress": {"knights": {"index": 2, "collected": [2118]},
                                  "全区": {"index": 9487, "collected": list(range(100000, 109488))}}}
            await plugin.save_progress(state)
            with self.assertRaises(ValueError):
                await plugin.save_progress({"large": "x" * main.PROGRESS_LIMIT})
            await plugin._unload()
            plugin = main.Plugin()
            await plugin._main()
            self.assertEqual(await plugin.get_progress(), state)
            await plugin._unload()

    async def test_smart_copy_survives_restart_without_rewriting_original(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=folder)):
            original = Path(folder) / "progress.json"
            baseline = b'{ "route": "legacy", "progress": {"legacy": {"index": 55}} }\n'
            original.write_bytes(baseline)
            path = Path(folder) / "progress-smart.json"
            ledger = {"confirmed": [2614], "visited": [3703], "cursor": {"guide:璃月": 3941}}
            copy = {"version": 1, "active": True, "anchor": 3941, "state": {"ledger": ledger}}
            plugin = main.Plugin()
            await plugin._main()
            try:
                self.assertIsNone(await plugin.get_smart_progress())
                self.assertFalse(path.exists())
                await plugin.save_smart_progress(copy, None)
                ledger["confirmed"].append(3941)
                await plugin.save_smart_progress(copy, True)
                with self.assertRaises(ValueError):
                    await plugin.save_smart_progress(copy, None)
                with self.assertRaises(ValueError):
                    await plugin.save_progress({"route": "stale"})
                self.assertEqual(json.loads(path.read_bytes()), copy)
                self.assertEqual(original.read_bytes(), baseline)
            finally:
                await plugin._unload()

            plugin = main.Plugin()
            await plugin._main()
            try:
                with self.assertRaises(ValueError):
                    await plugin.save_progress({})
                self.assertEqual(await plugin.get_smart_progress(), copy)
                self.assertEqual(await plugin.get_progress(), json.loads(baseline))
                await plugin.save_smart_progress(dict(copy, active=False), True)
                self.assertEqual(original.read_bytes(), baseline)
                with self.assertRaises(ValueError):
                    await plugin.save_smart_progress(copy, True)
                await plugin.save_progress({"route": "old", "ledger": ledger})
                self.assertEqual((await plugin.get_progress())["route"], "old")
                await plugin.save_smart_progress(copy, False)
                self.assertEqual(await plugin.get_smart_progress(), copy)
                self.assertEqual((await plugin.get_progress())["route"], "old")
            finally:
                await plugin._unload()

    def test_smart_source_is_fixed_across_map_changes_and_legacy_saves(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "progress-smart.json"
            ledger = {"confirmed": [12843], "visited": [], "cursor": {}}
            state = {"route": "guide:渊下宫:complete", "ledger": ledger}
            data = {"version": 1, "active": True, "state": state, "anchor": 12843, "source": "guide:稻妻"}
            main._write_smart(path, data, None)
            before = path.read_bytes()
            for source in ("guide:渊下宫", "guide:璃月", "guide:稻妻:complete", "unknown", None):
                with self.assertRaises(ValueError):
                    main._write_smart(path, dict(data, source=source), True)
            legacy = dict(data)
            del legacy["source"]
            with self.assertRaises(ValueError):
                main._write_smart(path, legacy, True)
            self.assertEqual(path.read_bytes(), before)
            main._save(path, legacy)
            with self.assertRaises(ValueError):
                main._write_smart(path, data, True)
            main._write_smart(path, dict(legacy, source="guide:璃月"), True)
            self.assertEqual(main._read_smart(path)["source"], "guide:璃月")

    def test_fontaine_copy_keeps_its_source_while_switching_to_the_sea(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "progress-smart.json"
            original = path.with_name("progress.json")
            ledger = {"confirmed": [50088], "visited": [52152], "cursor": {"guide:枫丹": 50173}}
            main._save(original, {"route": "guide:枫丹", "ledger": ledger})
            before = original.read_bytes()
            state = {"route": "guide:枫丹:complete", "ledger": ledger,
                     "feeding": 3, "fontaineDone": ["mineral0"], "earlierTerrain": ["tower"]}
            data = {"version": 1, "active": True, "state": state, "anchor": 50173, "source": "guide:枫丹"}
            main._write_smart(path, data, None)
            state["route"] = "guide:旧日之海"
            ledger["cursor"][state["route"]] = 340068626
            main._write_smart(path, data, True)
            with self.assertRaises(ValueError):
                main._write_smart(path, dict(data, source=state["route"]), True)
            self.assertEqual(main._read_smart(path), data)
            self.assertEqual(original.read_bytes(), before)

    def test_mondstadt_copy_keeps_mountain_notes_separate_and_the_original_unchanged(self):
        with tempfile.TemporaryDirectory() as folder:
            original = Path(folder) / "progress.json"
            path = original.with_name("progress-smart.json")
            source = "guide:蒙德"
            ledger = {"confirmed": [24676, 393], "visited": [90], "cursor": {source: 383}}
            main._save(original, {"route": source, "ledger": ledger})
            before = original.read_bytes()
            state = {"route": source + ":complete", "ledger": ledger, "mondDone": ["tree", "pit"],
                     "mondFox": 4, "mondSeals": 1}
            data = {"version": 1, "active": True, "state": state, "anchor": 383, "source": source}
            main._write_smart(path, data, None)
            state.update(route=source + ":thaw", mondFox=5)
            main._write_smart(path, data, True)
            with self.assertRaises(ValueError):
                main._write_smart(path, dict(data, source=source + ":snow"), True)
            self.assertEqual(main._read_smart(path), data)
            self.assertEqual(before, original.read_bytes())

    def test_natlan_legacy_copy_may_visit_map_36_but_cannot_change_its_source(self):
        with tempfile.TemporaryDirectory() as folder:
            original = Path(folder) / "progress.json"
            path = original.with_name("progress-smart.json")
            source, other = "guide:纳塔", "guide:远古圣山"
            ledger = {"confirmed": [72094], "visited": [72304], "cursor": {source: 72355}}
            main._save(original, {"route": source, "ledger": ledger})
            before = original.read_bytes()
            state = {"route": source + ":complete", "ledger": ledger, "natlanDone": ["root"],
                     "natlanBefore": ["collapse"], "obsidian": [1, 0, 2, 0, 0, 3], "natlanOre": 2}
            data = {"version": 1, "active": True, "state": state, "anchor": 72355, "source": source}
            main._write_smart(path, data, None)
            state["route"] = other
            ledger["cursor"][other] = 360084429
            main._write_smart(path, data, True)
            for name in (other, "guide:枫丹"):
                with self.assertRaises(ValueError):
                    main._write_smart(path, dict(data, source=name), True)
            self.assertEqual(main._read_smart(path), data)
            self.assertEqual(original.read_bytes(), before)

    def test_sumeru_copy_survives_switch_to_another_region_and_preserves_original(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "progress-smart.json"
            original = path.with_name("progress.json")
            ledger = {"confirmed": [11569], "visited": [33015], "cursor": {"guide:须弥": 28835}}
            main._save(original, {"route": "guide:须弥", "ledger": ledger})
            before = original.read_bytes()
            state = {"route": "guide:须弥:complete", "ledger": ledger, "sumeruCamp": 3,
                     "sumeruDone": ["gold", "power"]}
            data = {"version": 1, "active": True, "state": state, "anchor": 28835, "source": "guide:须弥"}
            main._write_smart(path, data, None)
            state["route"] = "guide:稻妻:complete"
            main._write_smart(path, data, True)
            with self.assertRaises(ValueError):
                main._write_smart(path, dict(data, source="guide:稻妻"), True)
            self.assertEqual(main._read_smart(path), data)
            main._write_smart(path, dict(data, active=False), True)
            self.assertEqual(original.read_bytes(), before)

    async def test_smart_failure_or_stale_client_cannot_clobber_either_save(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=folder)):
            original = Path(folder) / "progress.json"
            baseline = b'{"progress":{"legacy":{"index":55}}}'
            original.write_bytes(baseline)
            path = Path(folder) / "progress-smart.json"
            copy = {"version": 1, "active": True, "anchor": None,
                    "state": {"ledger": {"confirmed": [1], "visited": [], "cursor": {}}}}
            plugin = main.Plugin()
            await plugin._main()
            try:
                for invalid in (dict(copy, active=1), dict(copy, version=2), dict(copy, state={}),
                                dict(copy, anchor="invalid"), dict(copy, extra="x" * main.PROGRESS_LIMIT)):
                    with self.assertRaises(ValueError):
                        await plugin.save_smart_progress(invalid, None)
                self.assertFalse(path.exists())
                self.assertIsNone(await plugin.get_smart_progress())
                # An older instance still has the pre-switch snapshot.
                main._save(path, copy)
                with self.assertRaises(ValueError):
                    await plugin.save_progress({})
                snapshot = path.read_bytes()
                with patch.object(main.os, "fsync", side_effect=OSError("disk full")):
                    with self.assertRaises(OSError):
                        await plugin.save_smart_progress(dict(copy, active=False), True)
                self.assertEqual(path.read_bytes(), snapshot)
                self.assertEqual(set(Path(folder).iterdir()), {original, path})
                path.write_bytes(b"{")
                with self.assertRaises(ValueError):
                    await plugin.save_smart_progress(copy, None)
                self.assertEqual(path.read_bytes(), b"{")
                path.unlink()
                path.hardlink_to(original)
                with self.assertRaises(ValueError):
                    await plugin.save_smart_progress(copy, None)
                self.assertEqual(original.read_bytes(), baseline)
            finally:
                await plugin._unload()

    def test_progress_size_is_measured_in_utf8_bytes_and_oversized_state_survives(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "child" / "progress.json"
            limit = main.PROGRESS_LIMIT
            self.assertEqual(limit, 1024 * 1024)
            main._save(path, {"value": "x" * (limit - 12)})
            self.assertEqual(path.stat().st_size, limit)
            self.assertEqual(len(main._load(path)["value"]), limit - 12)
            with self.assertRaises(ValueError):
                main._save(path, {"value": "中" * (limit // 3)})
            self.assertEqual(len(main._load(path)["value"]), limit - 12)
            main._save(path, {"value": "已读回大存档"})
            self.assertEqual(main._load(path)["value"], "已读回大存档")
            path.write_bytes(b"x" * (limit + 1))
            with self.assertRaises(ValueError):
                main._load(path)
            with self.assertRaises(ValueError):
                main._save(path, {})
            self.assertEqual(path.stat().st_size, limit + 1)

    def test_progress_rejects_links_without_modifying_any_target(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            target = root / "target.json"
            original = b'{"private":true}'
            target.write_bytes(original)
            path = root / "progress.json"
            path.hardlink_to(target)
            for operation in (main._load, lambda p: main._save(p, {})):
                with self.assertRaises(ValueError):
                    operation(path)
            path.unlink()
            try:
                path.symlink_to(target)
                (root / "linked").symlink_to(root, target_is_directory=True)
            except OSError as exc:
                if getattr(exc, "winerror", None) != 1314:
                    raise
            else:
                for unsafe in (path, root / "linked" / "target.json"):
                    for operation in (main._load, lambda p: main._save(p, {})):
                        with self.assertRaises((ValueError, OSError)):
                            operation(unsafe)
            self.assertEqual(target.read_bytes(), original)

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


class MapCacheTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.base = Path(folder.name)
        self.directory = self.base / "cache" / "lindeck-genshin" / "map-2"
        for mocked in (
            patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=str(self.base / "settings"))),
            patch.dict(os.environ, {"XDG_CACHE_HOME": str(self.base / "cache")}),
        ):
            mocked.start()
            self.addCleanup(mocked.stop)

    async def plugin(self):
        plugin = main.Plugin()
        await plugin._main()
        self.addAsyncCleanup(plugin._unload)
        return plugin

    @staticmethod
    def read(url, limit):
        if url == main.INFO:
            fields = dict(map_version=META[0], origin=META[1:3], total_size=META[3:])
            return json.dumps({"data": {"info": {"detail_v2": fields}}}).encode()
        return WEBP

    async def test_cape_chest_three_on_a_cold_start_during_map_info_outage(self):
        atlas = json.loads((main.ROOT / "src" / "atlas.json").read_text(encoding="utf-8"))
        self.assertEqual((atlas["mapId"], atlas["mapVersion"]), (2, main.ATLAS_META[0]))
        self.assertEqual(main.ATLAS_META[1:], META[1:])
        widget = await self.plugin()
        cape = (1254, 897.5, 448, True)
        walk = (1235, 901.25, 448, True)
        with (patch.object(main, "_geometry", side_effect=TimeoutError) as info,
              patch.object(main, "_tile", return_value=WEBP) as tile):
            shown = await widget.map_tiles(*cape)
            self.assertEqual(len(shown), 9)
            self.assertEqual(len(await widget.map_tiles(*walk)), 9)
            self.assertEqual(tile.call_count, 9)
            self.assertEqual(info.call_count, 1)
            self.assertTrue(all(f"/{atlas['mapVersion']}/" in c.args[0] for c in tile.call_args_list))
            self.assertTrue(any(c.args[0].endswith("/99_67_P0.webp") for c in tile.call_args_list))
        # Never date the bundled map as a successful server refresh.
        self.assertFalse((self.directory / "geometry").exists())
        reopened = await self.plugin()
        with patch.object(main, "_read") as read:
            self.assertEqual(await reopened.map_tiles(*cape, False), shown)
            read.assert_not_called()
        with (patch.object(main, "_geometry", return_value=META),
              patch.object(main, "_tile", return_value=WEBP) as tile):
            self.assertEqual(len(await reopened.map_tiles(*cape)), 9)
            self.assertEqual(tile.call_count, 9)
            self.assertTrue(all(META[0] in c.args[0] for c in tile.call_args_list))

    async def test_cape_coarser_terrain_works_without_a_central_detail_tile(self):
        widget = await self.plugin()

        def incomplete(url):
            if url.endswith("/99_67_P0.webp"):
                raise TimeoutError()
            return WEBP

        with (patch.object(main, "_geometry", return_value=META),
              patch.object(main, "_tile", side_effect=incomplete)):
            self.assertEqual(await widget.map_tiles(1254, 897.5, 448, True), [])
            self.assertEqual(await widget.map_tiles(1254, 897.5, 240), [])
            terrain = await widget.map_tiles(1254, 897.5, 512)
            self.assertEqual(len(terrain), 4)
            self.assertTrue(all(t["side"] == 1 for t in terrain))
            # Visual registration still requires a complete detailed reference.
            self.assertEqual(await widget.map_tiles(1254, 897.5, 512, True), [])

    async def test_region_hints_are_offline_bounded_and_do_not_accept_partial_or_swapped_tiles(self):
        widget = await self.plugin()
        cells = [[0, 0], [1280, 640], [-1920, 0]]
        with patch.object(main, "_read", side_effect=self.read):
            self.assertEqual(len(await widget.map_tiles(1280, 640, 1024, True)), 9)
        with patch.object(main, "_read") as network:
            reopened = await self.plugin()
            self.assertEqual(await reopened.cached_regions(cells), [1])
            self.assertEqual(await reopened.cached_regions(cells*60), [])
            self.assertEqual(await reopened.cached_regions([[True, 0], None, [1], [42, 0], ["xx", 0]]), [])
            self.assertEqual(await reopened.cached_regions([[1280, 640], [10**500, 0]]), [0])
            url = next(main._region(META, 1280, 640, 1024, True))[0]
            path = self.directory / (main.sha256(url.encode()).hexdigest()+".tile")
            path.unlink()
            self.assertEqual(await reopened.cached_regions(cells), [])
            # An advisory hit can go stale. Actual reads must still verify
            # the checksum and may never fall through to the network.
            path.write_bytes(bytes(96))
            self.assertFalse(await reopened.map_tiles(1280, 640, 1024, True, False))
            network.assert_not_called()

    async def test_private_cache_survives_restart_and_never_requests_when_offline(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read) as read:
            self.assertEqual(await widget.map_tiles(4, 73.75, 40, False, False), [])
            self.assertFalse(await widget.set_map_online(False))
            self.assertEqual(await widget.overview_tiles(4, 73.75, 40, True), [])
            read.assert_not_called()
            self.assertFalse(self.directory.exists())
            self.assertTrue(await widget.set_map_online(True))
            shown = await widget.map_tiles(4, 73.75, 40)
            self.assertEqual(shown[0]["webp"], TILE)
            self.assertEqual(read.call_count, 2)
            self.assertEqual(await widget.overview_tiles(4, 73.75, 40), shown)
            self.assertTrue(widget._map_cache._memory)
            await widget.set_map_online(False, True)
            self.assertFalse(widget._map_cache._memory)
            self.assertEqual(await widget.map_tiles(4, 73.75, 40), shown)
            self.assertEqual(read.call_count, 2)
        self.assertEqual(len(list(self.directory.iterdir())), 2)
        self.assertFalse((self.base / "settings").exists())
        if sys.platform.startswith("linux"):
            self.assertEqual(self.directory.stat().st_mode & 0o777, 0o700)
        raw = (self.directory / "geometry").read_bytes()[32:]
        self.assertEqual(json.loads(raw)[1], list(META))
        self.assertNotIn(b"73.75", raw)
        cached = await self.plugin()
        with patch.object(main, "_read") as read:
            self.assertEqual(await cached.map_tiles(4, 73.75, 40), shown)
            await cached.set_map_online(False)
            self.assertEqual(await cached.map_tiles(4, 73.75, 40, True), shown)
            self.assertEqual(await cached.overview_tiles(4, 73.75, 4096), [])
            self.assertEqual(await cached.map_tiles(300, 73.75, 40), [])
            read.assert_not_called()

    async def test_stale_metadata_is_reusable_during_outage_and_new_version_uses_new_tiles(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read), patch.object(main.time, "time", return_value=123456):
            shown = await widget.map_tiles(4, 73.75, 40)
        self.assertEqual(shown[0]["webp"], TILE)
        with patch.object(main, "_read", side_effect=TimeoutError()) as read:
            cached = await self.plugin()
            self.assertEqual(await cached.overview_tiles(4, 73.75, 40, False), shown)
            read.assert_not_called()
            self.assertEqual(await cached.map_tiles(4, 73.75, 40), shown)
            self.assertEqual(await cached.map_tiles(4, 73.75, 40), shown)
            # One failed version refresh, no repeat per frame.
            read.assert_called_once_with(main.INFO, 512 * 1024)
        replacement = WEBP[:-1] + b"B"
        with (patch.object(main, "_geometry", return_value=("b" * 32, *META[1:])),
              patch.object(main, "_read", return_value=replacement) as read):
            updated = await self.plugin()
            data = await updated.map_tiles(4, 73.75, 40)
            self.assertEqual(base64.b64decode(data[0]["webp"]), replacement)
            self.assertIn("/" + "b"*32 + "/", read.call_args.args[0])
            self.assertEqual(len(list(self.directory.glob("*.tile"))), 2)

    async def test_complete_previous_map_survives_partial_version_rollout_and_restart(self):
        widget = await self.plugin()
        with (patch.object(main, "_geometry", return_value=META),
              patch.object(main, "_tile", return_value=WEBP)):
            old = await widget.map_tiles(0, 0, 512, True)
        self.assertEqual(len(old), 9)
        widget._map_cache._check_after = 0
        updated = ("b" * 32, *META[1:])
        fresh = WEBP[:-1] + b"B"
        missing = next(main._region(updated, 0, 0, 512, True))[0]

        def partial(url):
            if url == missing:
                raise TimeoutError()
            return fresh

        with (patch.object(main, "_geometry", return_value=updated),
              patch.object(main, "_tile", side_effect=partial) as download):
            self.assertEqual(await widget.map_tiles(0, 0, 512, True), old)
            self.assertEqual(download.call_count, 9)
            self.assertTrue(all(updated[0] in call.args[0] for call in download.call_args_list))
        offline = await self.plugin()
        with patch.object(main, "_read") as read:
            self.assertEqual(await offline.map_tiles(0, 0, 512, True, False), old)
            self.assertEqual(await offline.overview_tiles(0, 0, 512, False), old)
            read.assert_not_called()

        # A gap in each version cannot be patched with a tile from the other.
        old_url = list(main._region(META, 0, 0, 512, True))[-1][0]
        (self.directory / (main.sha256(old_url.encode()).hexdigest()+".tile")).unlink()
        incomplete = await self.plugin()
        with patch.object(main, "_read") as read:
            self.assertEqual(await incomplete.map_tiles(0, 0, 512, True, False), [])
            overview = await incomplete.overview_tiles(0, 0, 512, False)
            self.assertEqual(len(overview), 8)
            self.assertTrue(all(base64.b64decode(p["webp"]) == fresh for p in overview))
            read.assert_not_called()

    async def test_changed_projection_never_reuses_previous_tiles(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read):
            self.assertTrue(await widget.map_tiles(4, 73.75, 40))
        widget._map_cache._check_after = 0
        shifted = ("b" * 32, META[1] + 1, *META[2:])
        with (patch.object(main, "_geometry", return_value=shifted),
              patch.object(main, "_tile", side_effect=TimeoutError)):
            self.assertEqual(await widget.map_tiles(4, 73.75, 40), [])
        previous = json.loads((self.directory / "geometry").read_bytes()[32:])
        # Even a cached metadata file containing inconsistent geometry is rejected.
        widget._map_cache._store("geometry", json.dumps([*previous[:2], META]).encode())
        reopened = await self.plugin()
        with patch.object(main, "_read") as read:
            self.assertEqual(await reopened.map_tiles(4, 73.75, 40, False, False), [])
            read.assert_not_called()

    async def test_offline_reads_never_wait_on_an_inflight_online_download(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read):
            shown = await widget.map_tiles(4, 73.75, 40)
        widget._maps = asyncio.Semaphore(1)
        started, release = threading.Event(), threading.Event()

        def waiting(*args):
            started.set()
            release.wait(3)
            return self.read(*args)

        with patch.object(main, "_read", side_effect=waiting) as read:
            request = asyncio.create_task(widget.map_tiles(260, 73.75, 40))
            try:
                self.assertTrue(await asyncio.to_thread(started.wait, 1))
                await widget.set_map_online(False)
                self.assertEqual(await asyncio.wait_for(widget.map_tiles(4, 73.75, 40), 1), shown)
                read.assert_called_once()
            finally:
                release.set()
            self.assertEqual(await request, [])

    async def test_tampered_cache_and_readonly_directory_cannot_replace_valid_online_result(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read):
            shown = await widget.map_tiles(4, 73.75, 40)
        tile, = self.directory.glob("*.tile")
        tile.write_bytes(tile.read_bytes()[:-1] + b"!")
        reopened = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read) as read:
            self.assertEqual(await reopened.map_tiles(4, 73.75, 40, False, False), [])
            read.assert_not_called()
            with patch.object(main, "_replace", side_effect=PermissionError()):
                self.assertEqual(await reopened.map_tiles(4, 73.75, 40), shown)
            self.assertEqual(read.call_count, 1)
            self.assertEqual(await reopened.map_tiles(4, 73.75, 40, False, False), shown)
            self.assertEqual(read.call_count, 1)
        (self.directory / "geometry").write_bytes(b"not valid")
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read) as read:
            self.assertEqual(await widget.overview_tiles(4, 73.75, 40, False), [])
            read.assert_not_called()
            self.assertEqual(await widget.map_tiles(4, 73.75, 40), shown)
            self.assertEqual(read.call_count, 2)
        self.assertEqual(len(list(self.directory.iterdir())), 2)

    async def test_cache_quota_only_evicts_owned_tile_names_and_preserves_link_targets(self):
        widget = await self.plugin()
        self.directory.mkdir(mode=0o700, parents=True)
        keep = self.directory / "unrelated.tile"
        keep.write_bytes(b"keep")
        link = self.directory / ("f"*64 + ".tile")
        link.hardlink_to(keep)
        with (patch.object(main, "_read", side_effect=self.read),
              patch.object(main, "CACHE_LIMIT", (len(WEBP) + 32) * 3),
              patch.object(main, "CACHE_ITEMS", 2)):
            for x in range(0, 1536, 256):
                self.assertTrue(await widget.map_tiles(x, 73.75, 40))
            self.assertEqual(len(list(self.directory.glob("*.tile"))), 4)
            with patch.object(main, "CACHE_LIMIT", len(WEBP) + 32):
                self.assertTrue(await widget.map_tiles(2048, 73.75, 40))
            self.assertEqual(len(list(self.directory.glob("*.tile"))), 3)
        self.assertEqual(keep.read_bytes(), b"keep")
        self.assertTrue(link.samefile(keep))

    async def test_swapped_tiles_and_bad_network_responses_are_never_used_for_navigation(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read):
            first = await widget.map_tiles(4, 73.75, 40)
            self.assertTrue(first)
            path, = self.directory.glob("*.tile")
            self.assertTrue(await widget.map_tiles(260, 73.75, 40))
        other, = [p for p in self.directory.glob("*.tile") if p != path]
        path.write_bytes(other.read_bytes())
        widget = await self.plugin()
        with patch.object(main, "_read", return_value=WEBP[:-1]) as read:
            self.assertEqual(await widget.map_tiles(4, 73.75, 40, False, False), [])
            read.assert_not_called()
            self.assertEqual(await widget.map_tiles(4, 73.75, 40), [])
            self.assertEqual(read.call_count, 1)
        with patch.object(main, "_read", side_effect=self.read):
            self.assertEqual(await widget.map_tiles(4, 73.75, 40), first)

    async def test_disabling_during_metadata_fetch_prevents_late_tile_requests(self):
        widget = await self.plugin()
        started, release = threading.Event(), threading.Event()

        def blocked(url, limit):
            started.set()
            release.wait(2)
            return self.read(url, limit)

        with patch.object(main, "_read", side_effect=blocked) as read:
            batch = asyncio.create_task(widget.overview_tiles(4, 73.75, 40))
            self.assertTrue(await asyncio.to_thread(started.wait, 1))
            await widget.set_map_online(False)
            release.set()
            self.assertEqual(await batch, [])
            read.assert_called_once_with(main.INFO, 512 * 1024)
            self.assertFalse(self.directory.exists())

    async def test_shared_requests_fetch_once_and_disabling_drops_queued_downloads(self):
        widget = await self.plugin()
        with patch.object(main, "_read", side_effect=self.read) as read:
            frames = await asyncio.gather(widget.map_tiles(4, 73.75, 40), widget.overview_tiles(4, 73.75, 40))
            self.assertEqual(frames[0], frames[1])
            self.assertEqual(read.call_count, 2)
        widget._maps = asyncio.Semaphore(1)
        widget._map_cache._downloads = asyncio.Semaphore(1)
        started = threading.Event()
        release = threading.Event()

        def pending(url, limit):
            started.set()
            release.wait(2)
            return WEBP

        with patch.object(main, "_read", side_effect=pending) as read:
            batch = asyncio.create_task(widget.map_tiles(2000, 2000, 512, True))
            self.assertTrue(await asyncio.to_thread(started.wait, 1))
            queued = asyncio.create_task(widget.map_tiles(-2000, -2000, 512, True))
            await asyncio.sleep(0)
            await widget.set_map_online(False)
            await widget.set_map_online(True)
            release.set()
            self.assertEqual(await asyncio.gather(batch, queued), [[], []])
            self.assertEqual(read.call_count, 1)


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

    async def test_quest_scanning_does_not_use_user_progress_or_search_for_detection(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.plugin._path = Path(folder.name)/"progress.json"
        original = b'{"route":"old","ledger":{"confirmed":[11569]}}'
        self.plugin._path.write_bytes(original)
        packet = {"ok":True, "lines":[["收集柴禾",.96],["1/3",.95]],"direction":"画面右侧 →"}
        self.reader.stdout.readline.return_value=json.dumps(packet).encode()
        with patch.object(main, "_quest_read") as http:
            self.assertFalse((await self.plugin.capture_quest(1,0))["ok"])
            self.assertEqual(self.spawn.await_count,0)
            await self.show()
            self.assertFalse((await self.plugin.capture_quest(True,0))["ok"])
            info = await self.plugin.quest_library()
            self.assertTrue(info["ok"])
            self.assertIn("传说", info["kinds"])
            self.assertTrue(await self.plugin.quest_search("钟离"))
            linked = await self.plugin.quest_search("", 0, "", ["盐花"])
            self.assertEqual([r["story"] for r in linked], list(range(11020, 11025)))
            self.assertIn("南 → 东", linked[2]["tips"][5])
            self.assertIn("交谈", linked[2]["actions"][1])
            for bad in ("盐花", {}, [], [""], [True], ["盐花"] * 9, ["x" * 61]):
                self.assertEqual(await self.plugin.quest_search("", 0, "", bad), [])
            self.assertEqual(await self.plugin.quest_search("无关", 0, "", ["盐花"]), [])
            self.assertFalse(await self.plugin.quest_search("钟离", 0, []))
            self.assertFalse(await self.plugin.quest_search("深锁之迹", 0, "世界"))
            manual, = await self.plugin.quest_search("深锁之迹", 0, "传说")
            self.assertIn("交谈", manual["actions"][1])
            self.assertNotIn(5, manual["actions"])
            self.assertNotIn("actions", next(r for r in self.plugin._catalog[1].db.rows if r.get("story") == 11022))
            self.assertEqual((await self.plugin.capture_quest(5,0))["state"],"checking")
            salt, = await self.plugin.quest_search("深锁之迹")
            self.assertIn("南 → 东",salt["tips"][5])
            result = await self.plugin.capture_quest(5,0)
            self.assertEqual((result["name"],result["count"],result["direction"]),("远足","1/3","画面右侧 →"))
            self.assertNotIn("lines",result)
            self.assertEqual((await self.plugin.capture_quest(6,0))["state"],"checking")
            self.reader.stdin.write.assert_called_with(b"quest\n")
            await self.plugin.stop_capture()
            self.assertIsNone(self.plugin._catalog[1].pending)
            await self.plugin.hide_overlay()
            self.assertFalse((await self.plugin.capture_quest(6,0))["ok"])
            http.assert_not_called()
        self.assertEqual(self.plugin._path.read_bytes(),original)
        self.assertEqual(list(Path(folder.name).iterdir()), [self.plugin._path])

    async def test_quest_rpc_drop_reply_after_overlay_close(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.plugin._path = Path(folder.name)/"progress.json"
        await self.show()
        await self.plugin.quest_library()
        started, release = asyncio.Event(), asyncio.Event()
        async def pull():
            started.set()
            await release.wait()
            return json.dumps({"ok":True,"lines":[["收集柴禾",1]]}).encode()
        self.reader.stdout.readline.side_effect = pull
        event=asyncio.create_task(self.plugin.capture_quest(123,0))
        await asyncio.wait_for(started.wait(),2)
        await self.plugin.hide_overlay()
        release.set()
        self.assertFalse((await event)["ok"])
        self.assertIsNone(self.plugin._catalog[1].pending)

    async def test_overlay_generation_changes_only_when_the_worker_is_recreated(self):
        self.spawn.side_effect = [self.overlay, worker({"ok": True})]

        async def draw():
            result = await self.plugin.show_overlay(ENCODED, "right", "small", 1)
            self.assertTrue(result["ok"])
            return result["generation"]

        first = await draw()
        self.assertEqual(await draw(), first)
        await self.plugin._stop()  # watchdog cleanup while the frontend sleeps
        self.assertNotEqual(await draw(), first)

    async def test_overlay_scene_is_delivered_without_new_worker_and_bounded(self):
        await self.show()
        pose = {"draw": "AwABAAM="}
        self.assertTrue((await self.plugin.show_overlay(pose, "right", "small", 1))["ok"])
        self.assertEqual(json.loads(self.overlay.stdin.write.call_args.args[0])["png"], pose)
        self.spawn.assert_awaited_once()
        for bad in [{}, {"draw": []}, {"draw": "x" * 400}, dict(pose, put=[[1, "x"*960000]])]:
            with self.assertRaises(ValueError):
                main._frame(bad, "right", "large", 1)

    def test_sparse_capture_reply_requires_exact_sample_count_or_matching_token(self):
        token = "9" * 32
        data = dict(MINIMAP, token=token, rgb="A" * 21348)
        self.assertEqual(main._capture_reply(json.dumps(data), ""), data)
        compact = dict(data, grid=[119, 119], rgb="A" * (3373*4))
        self.assertEqual(main._capture_reply(json.dumps(compact), ""), compact)
        for grid in (False, [0, 1], [119], [160, 160], [119, 1000], [True, 119]):
            with self.assertRaises(ValueError):
                main._capture_reply(json.dumps(dict(compact, grid=grid)), "")
        del data["rgb"]
        self.assertEqual(main._capture_reply(json.dumps(data), token), data)
        for item in [data, dict(data, rgb="A" * 21344), dict(data, token="x" * 32), MINIMAP]:
            with self.assertRaises(ValueError):
                main._capture_reply(json.dumps(item), "")
        with self.assertRaises(ValueError):
            main._crop_command(dict(CROP, samples=17))

    def test_cadence_hints_require_a_valid_prior_token(self):
        for pace in ("turn", "watch"):
            data = dict(CROP, samples="1"*32, pace=pace)
            self.assertEqual(json.loads(main._crop_command(data)), data)
        for invalid in (dict(pace="turn"), dict(samples="", pace="watch"), dict(samples="1"*32, pace=60)):
            with self.assertRaises(ValueError):
                main._crop_command(dict(CROP, **invalid))

    async def test_hidden_panel_delay_cancelled_before_sampling_and_bounded(self):
        await self.show()
        for invalid in (True, -1, 0.25, 1001):
            self.assertFalse((await self.plugin.capture_minimap(CROP, invalid))["ok"])
        pending = asyncio.create_task(self.plugin.capture_minimap(CROP, 1000))
        await asyncio.sleep(0)
        self.assertTrue(self.plugin._capture_wait)
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
        await self.plugin.stop_capture()
        self.assertFalse((await asyncio.wait_for(pending, .5))["ok"])
        self.spawn.assert_awaited_once()
        self.assertEqual(await self.plugin.capture_minimap(CROP, 1), MINIMAP)
        self.assertIsNone(self.plugin._capture_wait)
        self.assertEqual(json.loads(self.reader.stdin.write.call_args.args[0]), CROP)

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

    async def test_hiding_during_overlay_spawn_rejects_the_old_frame_and_queued_writes(self):
        started, release = asyncio.Event(), asyncio.Event()

        async def spawn(*args, **kwargs):
            started.set()
            await release.wait()
            return self.overlay

        self.spawn.side_effect = spawn
        show = self.plugin.show_overlay
        first = asyncio.create_task(show(ENCODED, "right", "small", 1))
        await asyncio.wait_for(started.wait(), 1)
        queued = asyncio.create_task(show(ENCODED, "right", "small", 1))
        await asyncio.sleep(0)
        hiding = asyncio.create_task(self.plugin.hide_overlay())
        await asyncio.sleep(0)
        self.assertTrue(self.plugin._hiding)
        self.assertFalse(await self.plugin.heartbeat())
        release.set()
        self.assertFalse((await first)["ok"])
        self.assertFalse((await queued)["ok"])
        await asyncio.wait_for(hiding, 1)
        self.spawn.assert_awaited_once()
        self.overlay.stdin.write.assert_not_called()
        self.overlay.stdin.close.assert_called_once()

    async def test_cancelled_overlay_frame_reaps_both_workers_and_drops_reply(self):
        await self.show()
        self.assertTrue((await self.plugin.capture_minimap(CROP))["ok"])
        started = asyncio.Event()

        async def unread():
            started.set()
            await asyncio.Future()

        self.overlay.stdout.readline.side_effect = unread
        request = asyncio.create_task(self.show())
        await asyncio.wait_for(started.wait(), 1)
        request.cancel()
        with self.assertRaises(asyncio.CancelledError):
            await request
        self.reader.stdin.close.assert_called_once()
        self.overlay.stdin.close.assert_called_once()
        self.assertFalse(await self.plugin.heartbeat())
        fresh = worker({"ok": True})
        self.spawn.side_effect = [fresh]
        await self.show()
        fresh.stdin.write.assert_called_once()

    async def test_spawn_timeout_and_corrupt_replies_leave_no_overlay(self):
        self.spawn.side_effect = asyncio.TimeoutError()
        result = await self.plugin.show_overlay(ENCODED, "right", "small", 1)
        self.assertFalse(result["ok"])
        self.assertIn("超时", result["error"])
        for malformed in ([], {"ok": "true"}, {"ok": 1}, {}):
            broken = worker(malformed)
            self.spawn.side_effect = [broken]
            result = await self.plugin.show_overlay(ENCODED, "right", "small", 1)
            self.assertFalse(result["ok"])
            self.assertFalse(await self.plugin.heartbeat())
            broken.stdin.close.assert_called_once()

    async def test_hide_before_overlay_reply_cannot_acknowledge_a_new_frame(self):
        await self.show()
        started, release = asyncio.Event(), asyncio.Event()

        async def late():
            started.set()
            await release.wait()
            return b'{"ok":true}\n'

        self.overlay.stdout.readline.side_effect = late
        pending = asyncio.create_task(self.plugin.show_overlay(ENCODED, "right", "small", 1))
        await asyncio.wait_for(started.wait(), 1)
        hiding = asyncio.create_task(self.plugin.hide_overlay())
        await asyncio.sleep(0)
        self.assertFalse(await self.plugin.heartbeat())
        release.set()
        self.assertFalse((await pending)["ok"])
        await asyncio.wait_for(hiding, 1)
        self.overlay.stdin.close.assert_called_once()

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
        self.assertTrue(self.plugin._watching.is_set())
        stopped = asyncio.Event()
        original = self.plugin._stop

        async def stop():
            await original()
            stopped.set()

        self.plugin._stop = stop
        with patch.object(main.asyncio, "sleep", new=AsyncMock()) as timer:
            watch = asyncio.create_task(self.plugin._watch())
            await asyncio.wait_for(stopped.wait(), 1)
            self.assertFalse(self.plugin._watching.is_set())
            watch.cancel()
            await asyncio.gather(watch, return_exceptions=True)
            timer.assert_awaited_once_with(4)
        self.reader.stdin.close.assert_called_once()
        self.overlay.stdin.close.assert_called_once()
        self.assertFalse((await self.plugin.capture_minimap(CROP))["ok"])
