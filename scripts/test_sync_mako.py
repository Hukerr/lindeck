import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from scripts import sync_mako as mirror


def release(v="5.9.0", **overrides):
    tag = f"plugin-v{v}"
    name = f"MAKO-Decky-v{v}.zip"
    return dict({
        "tag_name": tag, "draft": False, "prerelease": False,
        "assets": [{"name": name, "size": 123, "digest": "sha256:" + "a" * 64,
                    "browser_download_url": f"{mirror.REPO_URL}/releases/download/{tag}/{name}"}],
    }, **overrides)


def fake_zip(path, *, flags=None, wrong_hash=False, notices=True):
    data = io.BytesIO()
    terms = 'Credit "MAKO FG by Test"'
    with tarfile.open(fileobj=data, mode="w:xz") as tar:
        docs = {"LICENSE": "MAKO FG V1.0\n" + terms}
        if notices:
            docs["THIRD_PARTY_NOTICES"] = "Included"
        for name, body in docs.items():
            entry = tarfile.TarInfo("./share/doc/mako-render/mako-fg/" + name)
            entry.size = len(body)
            tar.addfile(entry, io.BytesIO(body.encode()))
    engine = {
        "name": "MAKO-Renderer-v5.9.0-linux.tar.xz", "host_architectures": ["x86_64"],
        "source_commit": "b" * 40,
        "sha256hash": "bad" if wrong_hash else hashlib.sha256(data.getvalue()).hexdigest(),
    }
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("Mako/plugin.json", json.dumps({"name": "MAKO - Frame Generation", "flags": flags or []}))
        z.writestr("Mako/package.json", json.dumps({
            "name": "mako-plugin", "version": "5.9.0", "license": "GPL-3.0-or-later",
            "remote_binary": [engine],
        }))
        z.writestr("Mako/bin/" + engine["name"], data.getvalue())
        for file in ("main.py", "dist/index.js", "py_modules/mako_plugin/installation.py",
                     "THIRD_PARTY_NOTICES.md", "LICENSE.md"):
            z.writestr("Mako/" + file, "data")
    entry = release()
    asset = entry["assets"][0]
    asset["digest"] = "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
    asset["size"] = path.stat().st_size
    return entry


class MakoMirrorTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "MAKO-Decky-v5.9.0.zip"
        terms = hashlib.sha256(b'Credit "MAKO FG by Test"').hexdigest()
        mock = patch.object(mirror, "FG_TERMS", terms)
        mock.start()
        self.addCleanup(mock.stop)

    def test_selects_only_latest_stable_decky_release(self):
        manifest, _ = mirror.select_release([
            release(tag_name="render-v9.0.0"), release("6.0.0", draft=True),
            release("6.0.0-rc.1"), release("8.0.0", prerelease=True),
            release("5.10.0"), release("5.9.0"),
        ])
        self.assertEqual(manifest["file"], "MAKO-Decky-v5.10.0.zip")
        self.assertEqual(manifest["tag"], "plugin-v5.10.0")

    def test_bad_latest_does_not_republish_an_older_release(self):
        for key, value in [("name", "renderer.zip"), ("browser_download_url", "https://other.invalid/a.zip"),
                           ("size", 0), ("size", mirror.decky.MAX_ZIP_BYTES + 1), ("digest", None)]:
            bad = release("6.0.0")
            bad["assets"][0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                mirror.select_release([bad, release()])

    def test_manifest_original_and_attribution(self):
        entry = fake_zip(self.path)
        original = self.path.read_bytes()
        with patch.object(mirror.decky, "http_get_json", return_value=[entry]):
            files = mirror.stage(self.root)
        self.assertEqual(original, files[0].read_bytes())
        self.assertIn("MAKO FG by Test", files[1].read_text(encoding="utf-8"))
        self.assertEqual(files[-1].name, mirror.INDEX)
        self.assertEqual(json.loads(files[-1].read_text()), mirror.select_release([entry])[0])
        release_data = {"tag_name": mirror.TAG, "prerelease": True, "body": files[1].read_text(encoding="utf-8"),
                        "assets": [{"name": f.name, "digest": "sha256:" + mirror.decky.sha256_file(f),
                                    "size": f.stat().st_size} for f in files]}
        self.assertTrue(mirror.current(release_data, files))
        release_data["prerelease"] = False  # GitCode API
        self.assertTrue(mirror.current(release_data, files))
        release_data["assets"].pop()
        self.assertFalse(mirror.current(release_data, files))

    def test_broken_package_or_licence_change_stops_before_publish(self):
        for config in [{"flags": ["root"]}, {"wrong_hash": True}, {"notices": False}]:
            entry = fake_zip(self.path, **config)
            with self.subTest(config=config), self.assertRaises(ValueError):
                mirror.inspect_package(self.path, mirror.select_release([entry])[0])
        manifest = mirror.select_release([fake_zip(self.path)])[0]
        with patch.object(mirror, "FG_TERMS", "unreviewed"), self.assertRaises(ValueError):
            mirror.inspect_package(self.path, manifest)
        self.path.write_bytes(b"invalid")
        with self.assertRaises(ValueError):
            mirror.inspect_package(self.path, manifest)

    def test_failed_domestic_upload_keeps_old_index(self):
        with patch.object(mirror.decky, "http_get_json", return_value=[fake_zip(self.path)]):
            files = mirror.stage(self.root)
        with (patch.dict(os.environ, GITCODE_TOKEN="test"),
              patch.object(mirror.decky, "gitcode_api_request", return_value=(404, "")),
              patch.object(mirror.decky, "ensure_gitcode_prerelease", return_value={}),
              patch.object(mirror.decky, "reconcile_gitcode_attachments", return_value=[files[0]]) as plan,
              patch.object(mirror.decky, "request_gitcode_upload_url", return_value=("https://test.invalid", {})),
              patch.object(mirror.decky, "upload_file_via_curl", side_effect=RuntimeError("upload failed")),
              patch.object(mirror.decky, "restore_gitcode_latest_semver_release") as restore,
              self.assertRaisesRegex(RuntimeError, "upload failed")):
            mirror.publish_gitcode(files)
        plan.assert_called_once()
        self.assertNotIn(files[-1], plan.call_args.args[3])
        self.assertFalse(plan.call_args.kwargs["prune_extra_zips"])
        restore.assert_called_once()
