"""Exercise the read-only Deck input path without a controller or Steam."""
import asyncio
import os
from pathlib import Path
import socket
import sys
import tempfile
import unittest
from unittest.mock import AsyncMock, Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import main


def report(mask=0):
    data = bytearray(64)
    data[:4] = b"\x01\x00\x09\x40"
    data[13] = (mask & 3) << 1
    data[9] = 0x80 if mask & 4 else 0
    data[10] = 1 if mask & 8 else 0
    return data


class DeckGripTests(unittest.IsolatedAsyncioTestCase):
    def test_only_back_buttons_and_steam_menu_chords_are_recognized(self):
        for mask in range(16):
            data = report(mask)
            data[8] = 0xff  # face buttons, triggers and shoulders
            data[9] |= 0x5f  # D-pad, Start, Select
            data[10] |= 0xfe
            data[13] |= 0xf9
            data[14] = 0xfb
            self.assertEqual(main._deck_grip_mask(data), mask)
        for byte, bit in ((9, 0x20), (14, 0x04)):
            data = report(2)
            data[byte] |= bit
            self.assertEqual(main._deck_grip_mask(data), -1)
        for invalid in (report()[:-1], bytes(64), bytes(65), b"\x01\x00\x01" + bytes(61)):
            self.assertIsNone(main._deck_grip_mask(invalid))

    def test_opens_only_the_builtin_controller_vendor_interface_read_only(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for index, (product, interface) in enumerate((("1205", "00"), ("1205", "01"), ("1142", "02"), ("1205", "02"))):
                device = root / f"hidraw{index}" / "device"
                device.mkdir(parents=True)
                (device / "uevent").write_bytes(f"HID_ID=0003:000028DE:0000{product}\n".encode())
                (device.parent / "bInterfaceNumber").write_bytes((interface + "\n").encode())
            with (patch.object(main, "Path", side_effect=lambda p: root if p == "/sys/class/hidraw" else Path(p)),
                  patch.object(main.os, "O_NOFOLLOW", 0x20000, create=True),
                  patch.object(main.os, "O_NONBLOCK", 0x800, create=True),
                  patch.object(main.os, "open", return_value=71) as opened):
                self.assertEqual(main._open_deck_grips(), 71)
                opened.assert_called_once_with(Path("/dev/hidraw3"), os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
                (root / "hidraw3" / "bInterfaceNumber").unlink()
                with self.assertRaises(FileNotFoundError):
                    main._open_deck_grips()
                opened.assert_called_once()

    async def test_only_live_unprivileged_sessions_can_watch_and_an_old_stop_is_ignored(self):
        plugin = main.Plugin()
        plugin._visible, plugin._hiding, plugin._child = False, 0, Mock(returncode=None)
        with (patch.object(main, "decky", Mock(emit=AsyncMock())),
              patch.object(main.sys, "platform", "linux"),
              patch.object(main.os, "geteuid", return_value=1000, create=True) as user,
              patch.object(main, "_open_deck_grips", side_effect=PermissionError) as opened):
            self.assertFalse(await plugin.set_back_keys(5, True))
            plugin._visible = True
            for session, enabled in ((False, True), (0, True), (1, "true")):
                self.assertFalse(await plugin.set_back_keys(session, enabled))
            user.return_value = 0
            self.assertFalse(await plugin.set_back_keys(5, True))
            opened.assert_not_called()
            user.return_value = 1000
            self.assertTrue(await plugin.set_back_keys(5, True))
            first = plugin._grip_task
            await asyncio.sleep(0)
            self.assertEqual(main.decky.emit.await_args.args[:3], ("back_keys", 5, "denied"))
            opened.side_effect = FileNotFoundError
            self.assertTrue(await plugin.set_back_keys(6, True))
            second = plugin._grip_task
            await plugin.set_back_keys(5, False)
            await asyncio.sleep(0)
            self.assertTrue(first.cancelled())
            self.assertEqual(main.decky.emit.await_args.args[:3], ("back_keys", 6, "missing"))
            self.assertIs(plugin._grip_task, second)
            await plugin.set_back_keys(6, False)
            await asyncio.sleep(0)
            self.assertTrue(second.cancelled())
            self.assertIsNone(plugin._grip_task)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux fd readiness")
    async def test_linux_input_stream_only_sends_changes_and_closes_on_hide(self):
        events = asyncio.Queue()

        async def emit(*args):
            await events.put(args)

        plugin = main.Plugin()
        reader, writer = socket.socketpair(type=socket.SOCK_DGRAM)
        with reader, writer:
            reader.setblocking(False)
            fd = reader.fileno()
            with (patch.object(main, "decky", Mock(DECKY_PLUGIN_SETTINGS_DIR=".", emit=emit)),
                  patch.object(main.os, "geteuid", return_value=1000),
                  patch.object(main, "_open_deck_grips", side_effect=reader.detach)):
                await plugin._main()
                try:
                    plugin._visible = True
                    plugin._child = Mock(returncode=None, wait=AsyncMock())
                    self.assertTrue(await plugin.set_back_keys(9, True))
                    watcher = plugin._grip_task
                    for packet in (bytes(64), report(), report(), report(2), report(2), report(), report(12)):
                        writer.send(packet)
                    for mask in (0, 2, 0, 12):
                        event, session, state, at = await asyncio.wait_for(events.get(), 1)
                        self.assertEqual((event, session, state), ("back_keys", 9, mask))
                        self.assertIsInstance(at, int)
                    await plugin.hide_overlay()
                    await asyncio.gather(watcher, return_exceptions=True)
                    self.assertTrue(watcher.cancelled())
                    self.assertTrue(events.empty())
                    with self.assertRaises(OSError):
                        os.fstat(fd)
                finally:
                    await plugin._unload()
