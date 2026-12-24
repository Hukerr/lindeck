"""Exercise the packager with synthetic files, independent of pnpm and real build output."""

import hashlib
import json
from pathlib import Path
import stat
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from package_plugin import RUNTIME_FILES, STAGED, build_plugin_zip, verify_plugin_zip  # noqa: E402


class TestPackage(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.files = {
            "plugin.json": json.dumps({
                "name": "原神跑图助手", "version": "0.2.0", "api_version": 1, "flags": [],
            }).encode(),
            "package.json": b'{"name":"lindeck-genshin-routes","version":"0.2.0","type":"module"}',
            "LICENSE": b"MIT",
            "main.py": b"class Plugin:\r\n    pass\r\n",
            "overlay.py": b"def draw():\r    pass\r",
            "capture.py": b"def crop():\r\n    return None\r\n",
            "dist/index.js": b"export default function plugin() {}",
        }
        self.files.update({name: b"pass\n" for name in RUNTIME_FILES if name not in self.files})
        row = {"name": "a", "wiki": 1, "kind": "b", "steps": []}
        self.files["quests.json"] = json.dumps({"schema": 1, "sources": ["example"], "rows": [row]}).encode()
        self.files["quest_guides.json"] = json.dumps({
            "1": {"name": "a", "kind": "b", "paths": [{"steps": [["gate", "turn right"]]}]}
        }).encode()
        patch = mock.patch.dict(STAGED, {n: hashlib.sha256(self.files[n]).hexdigest() for n in STAGED})
        patch.start()
        self.addCleanup(patch.stop)
        (self.root / "dist").mkdir()
        (self.root / "out/quest-ocr").mkdir(parents=True)
        for name, data in self.files.items():
            self.source(name).write_bytes(data)

    def source(self, name):
        return (self.root / "out/quest-ocr" if name in STAGED else self.root) / name

    def test_ocr_hash_and_quest_index_required(self):
        path = build_plugin_zip(self.root)
        data = path.read_bytes()
        for name in STAGED:
            self.source(name).write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                build_plugin_zip(self.root)
            self.assertEqual(data, path.read_bytes())
            self.source(name).write_bytes(self.files[name])
        self.source("quests.json").write_bytes(b'{}')
        with self.assertRaisesRegex(ValueError, "Missing quest catalog"):
            build_plugin_zip(self.root)

    def test_missing_or_mislinked_local_guides_do_not_replace_valid_zip(self):
        path = build_plugin_zip(self.root)
        original = path.read_bytes()
        for content in (b"{}", self.files["quest_guides.json"].replace(b'"a"', b'"x"'),
                        self.files["quest_guides.json"].replace(b'"turn right"', b'""')):
            self.source("quest_guides.json").write_bytes(content)
            with self.assertRaises(ValueError):
                build_plugin_zip(self.root)
            self.assertEqual(path.read_bytes(), original)

    def test_reproducible_allowlist_and_lf_without_editing_sources(self):
        for name in ("dist/index.js.map", "tests/private.py", "node_modules/lib.js", ".env"):
            path = self.root / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(b"ignore")
        path = build_plugin_zip(self.root)
        self.assertEqual(path, self.root / "out/LinDeckGenshinRoutes-0.2.0.zip")
        original = path.read_bytes()
        self.assertEqual(verify_plugin_zip(path)["file_count"], 21)
        with zipfile.ZipFile(path) as archive:
            self.assertEqual(archive.namelist(), [f"LinDeckGenshinRoutes/{n}" for n in self.files])
            for name, data in self.files.items():
                self.assertEqual(self.source(name).read_bytes(), data)
                if name.endswith(".py"):
                    data = data.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
                    (self.root / name).write_bytes(data)
                self.assertEqual(archive.read(f"LinDeckGenshinRoutes/{name}"), data)
        self.assertEqual(build_plugin_zip(self.root).read_bytes(), original)

    def test_failure_keeps_previous_verified_output(self):
        path = build_plugin_zip(self.root)
        original = path.read_bytes()
        (self.root / "overlay.py").write_bytes(b"if\n")
        with self.assertRaises(SyntaxError):
            build_plugin_zip(self.root)
        self.assertEqual(path.read_bytes(), original)
        self.assertEqual(set(path.parent.iterdir()), {path, path.parent / "quest-ocr"})
        (self.root / "package.json").write_bytes(b'{"version":"0.3.0"}')
        with self.assertRaisesRegex(ValueError, "versions differ"):
            build_plugin_zip(self.root)
        (self.root / "dist/index.js").unlink()
        with self.assertRaisesRegex(ValueError, "dist/index.js"):
            build_plugin_zip(self.root)

    def test_capture_module_is_required(self):
        (self.root / "capture.py").unlink()
        with self.assertRaisesRegex(ValueError, r"capture\.py"):
            build_plugin_zip(self.root)

    def test_rejects_linked_runtime_or_dist_directory(self):
        target = self.root / "other"
        (self.root / "dist").rename(target)
        try:
            (self.root / "dist").symlink_to(target, target_is_directory=True)
        except OSError as exc:
            if getattr(exc, "winerror", None) != 1314:
                raise
            # Windows without Developer Mode cannot create unprivileged links.
            # Exercise both path checks against the same temporary tree.
            target.rename(self.root / "dist")
            for linked in (self.root / "dist", self.root / "main.py"):
                with mock.patch.object(Path, "is_symlink", lambda path: path == linked):
                    with self.assertRaisesRegex(ValueError, "linked path"):
                        build_plugin_zip(self.root)
            return
        with self.assertRaisesRegex(ValueError, "linked path"):
            build_plugin_zip(self.root)
        (self.root / "dist").unlink()
        target.rename(self.root / "dist")
        (self.root / "main.py").unlink()
        (self.root / "main.py").symlink_to(self.root / "overlay.py")
        with self.assertRaisesRegex(ValueError, "linked path"):
            build_plugin_zip(self.root)

    def test_rejects_unexpected_paths_and_archive_symlinks(self):
        path = build_plugin_zip(self.root)
        with zipfile.ZipFile(path, "a") as archive:
            archive.writestr("other/main.py", b"extra")
        with self.assertRaisesRegex(ValueError, "unique runtime files"):
            verify_plugin_zip(path)
        with zipfile.ZipFile(path, "w") as archive:
            for name, data in self.files.items():
                member = zipfile.ZipInfo(f"LinDeckGenshinRoutes/{name}")
                member.create_system = 3
                mode = stat.S_IFLNK if name == "main.py" else stat.S_IFREG
                member.external_attr = (mode | 0o644) << 16
                archive.writestr(member, data)
        with self.assertRaisesRegex(ValueError, "Non-regular ZIP member"):
            verify_plugin_zip(path)
