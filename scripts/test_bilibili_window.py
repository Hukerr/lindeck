"""Test the one-shot X11 helper without connecting to the user's desktop."""

import importlib.util
from pathlib import Path
from unittest import TestCase, mock


source = Path(__file__).resolve().parents[1] / "src-tauri/src/core/software/window.py"
spec = importlib.util.spec_from_file_location("bilibili_window", source)
window = importlib.util.module_from_spec(spec)
spec.loader.exec_module(window)


class FakeDesktop:
    root = 0

    def __init__(self):
        self.props = {}
        self.actions = []

    def atom(self, name):
        return name

    def values(self, win, key):
        if win == self.root:
            return list(self.props)
        if key == "_NET_WM_PID":
            return [win]
        return self.props[win].get(key, [])

    def area(self, win):
        return self.props[win].get("area", 100)

    def hide_title_bar(self, win):
        self.actions.append(("hide", win))

    def fit_work_area(self, win):
        self.actions.append(("fit", win))


class WindowSetupTests(TestCase):
    def test_only_largest_normal_window_from_this_launch(self):
        desktop = FakeDesktop()
        desktop.props = {
            10: {"area": 9999},  # another launch
            11: {"_NET_WM_WINDOW_TYPE": ["_NET_WM_WINDOW_TYPE_DIALOG"]},
            12: {"WM_TRANSIENT_FOR": [10]},
            13: {"_NET_WM_STATE": ["_NET_WM_STATE_FULLSCREEN"]},
            14: {"_NET_WM_STATE": ["_NET_WM_STATE_HIDDEN"]},
            15: {"_NET_WM_STATE": ["_NET_WM_STATE_SKIP_TASKBAR"]},
            16: {"area": 0},
            17: {"area": 40, "_NET_WM_WINDOW_TYPE": ["_NET_WM_WINDOW_TYPE_NORMAL"]},
            18: {"area": 30},
        }
        with mock.patch.object(window, "launched_here", lambda pid, marker: pid != 10):
            self.assertEqual(window.main_window(desktop, b"token"), 17)

    def test_match_complete_launch_marker_only(self):
        marker = b"LINDECK_BILI_LAUNCH=123"
        with mock.patch("builtins.open", mock.mock_open(read_data=marker + b"4\0")):
            self.assertFalse(window.launched_here(1000, marker))
        with mock.patch("builtins.open", mock.mock_open(read_data=b"X=1\0" + marker + b"\0")):
            self.assertTrue(window.launched_here(1000, marker))
        with mock.patch("builtins.open", side_effect=PermissionError):
            self.assertFalse(window.launched_here(1000, marker))

    @mock.patch.object(window.time, "sleep")
    def test_wait_for_stable_window_and_never_follow_a_replacement(self, _sleep):
        desktop = FakeDesktop()
        with mock.patch.object(window, "main_window", side_effect=[None, 2, 3, 3, 4]):
            window.setup(desktop, b"token", True, True)
        self.assertEqual(desktop.actions, [("hide", 3), ("fit", 3)])

    @mock.patch.object(window.time, "sleep")
    def test_timeout_and_independent_controls(self, _sleep):
        desktop = FakeDesktop()
        with mock.patch.object(window, "main_window", return_value=None) as missing:
            window.setup(desktop, b"token", True, True)
            self.assertLessEqual(missing.call_count, 120)
        self.assertFalse(desktop.actions)
        with mock.patch.object(window, "main_window", return_value=2):
            window.setup(desktop, b"token", False, True)
            self.assertEqual(desktop.actions, [("fit", 2)])
            desktop.actions.clear()
            window.setup(desktop, b"token", True, False)
            self.assertEqual(set(desktop.actions), {("hide", 2)})

    def test_preserves_window_functions_and_skips_already_borderless(self):
        desktop = mock.Mock()
        desktop.values.return_value = [1, 62, 7, 3, 0]
        window.Desktop.hide_title_bar(desktop, 1)
        self.assertEqual(list(desktop.x.XChangeProperty.call_args.args[-2]), [3, 62, 0, 3, 0])
        desktop.values.return_value = [3, 62, 0, 3, 0]
        window.Desktop.hide_title_bar(desktop, 1)
        desktop.x.XChangeProperty.assert_called_once()
