#!/usr/bin/env python3
"""Unit tests for scripts/sync_native_ports.py."""

from __future__ import annotations

import hashlib
import io
import json
import os
from pathlib import Path
import stat
import struct
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_native_ports as snp  # noqa: E402


def make_fake_elf64_x86_64(size: int = 256) -> bytes:
    hdr = bytearray(max(size, 64))
    hdr[0:4] = b"\x7fELF"
    hdr[4] = 2  # ELFCLASS64
    hdr[5] = 1  # ELFDATA2LSB
    struct.pack_into("<H", hdr, 18, 62)  # EM_X86_64
    return bytes(hdr)


def make_fake_mpq(size: int = 256) -> bytes:
    buf = bytearray(max(size, 32))
    buf[0:4] = b"MPQ\x1a"
    return bytes(buf)


def make_fake_o2r(path: Path) -> Path:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as zf:
        zf.writestr("textures/chinese_font.bin", b"A" * 256)
    return path


def zip_bytes(**files: bytes) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)
    return buffer.getvalue()


def asset_record(name: str, data: bytes) -> dict:
    return {
        "name": name,
        "browser_download_url": f"https://github.com/example/repo/releases/download/test/{name}",
        "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
        "size": len(data),
    }


class TestSyncNativePorts(unittest.TestCase):
    def test_release_metadata_and_nested_archives(self) -> None:
        # Match the upstream release layout without fetching or running any binaries.
        app = make_fake_elf64_x86_64(snp.MIN_APPIMAGE_BYTES)
        mpq = make_fake_mpq(snp.MIN_MPQ_BYTES)
        font = zip_bytes(font=b"A" * snp.MIN_O2R_BYTES)
        menu = zip_bytes(menu=b"B" * snp.MIN_O2R_BYTES)
        payloads = {
            "devilutionx-linux-x86_64.appimage": app,
            "fonts.mpq": mpq,
            "spawn.mpq": mpq,
            "SoH-Ackbar-Delta-CN-Linux.zip": zip_bytes(**{"soh.appimage": app, "readme.txt": b"README"}),
            "chinese_font_hd.o2r.zip": zip_bytes(**{"chinese_font_hd.o2r": font}),
            "chinese_menu_hd.o2r.zip": zip_bytes(**{"chinese_menu_hd.o2r": menu}),
            "SoH-Dewey-Charlie.appimage": app,
        }
        dev, fonts, spawn, cn, hd_font, hd_menu, upstream = [
            asset_record(name, data) for name, data in payloads.items()
        ]
        releases = {
            snp.DEFAULT_DEVILUTIONX_REPO: {"tag_name": "1.5.5", "assets": [dev]},
            snp.DEFAULT_DEVILUTIONX_ASSETS_REPO: {"tag_name": "v5", "assets": [fonts, spawn]},
            snp.DEFAULT_SOH_CN_REPO: {
                "tag_name": "9.2.3-cn-rc2",
                "assets": [hd_font, hd_menu, cn, {"name": "SoH-Ackbar-Delta-CN-Mac.zip"}],
            },
            snp.DEFAULT_SOH_UPSTREAM_REPO: {"tag_name": "9.3.2", "assets": [upstream]},
        }

        def serve(req, timeout):
            return io.BytesIO(payloads[req.full_url.rsplit("/", 1)[1]])

        with (tempfile.TemporaryDirectory() as td,
              patch.object(snp, "fetch_github_release", side_effect=lambda repo, tag: releases[repo]),
              patch.object(snp.urllib.request, "build_opener") as opener):
            opener.return_value.open.side_effect = serve
            snp.main(["--output-dir", td])
            self.assertEqual(opener.return_value.open.call_count, 7)
            manifest = json.loads((Path(td) / snp.MANIFEST_FILENAME).read_text(encoding="utf-8"))
            cn = manifest["ports"]["soh-cn"]
            for key, expected in (("runtime", app), ("hd_font_o2r", font), ("hd_menu_o2r", menu)):
                item = cn[key]
                self.assertEqual(item["sha256"], hashlib.sha256(expected).hexdigest())
                self.assertEqual(item["size_bytes"], len(expected))
                self.assertTrue(item["download_url_github"].endswith("/native-ports/" + item["asset_name"]))
                self.assertTrue(item["download_url_gitcode"].endswith("/native-ports/" + item["asset_name"]))
            self.assertEqual(len(snp.list_staged_assets(Path(td))), 10)

    def test_rejects_unverified_upstream_before_installing_download(self) -> None:
        with tempfile.TemporaryDirectory() as td, patch.object(snp.urllib.request, "build_opener") as opener:
            dest = Path(td) / "font.zip"
            asset = asset_record(dest.name, b"original")
            for digest, data in ((None, b"original"), (asset["digest"], b"modified"), (asset["digest"], b"short")):
                opener.return_value.open.return_value = io.BytesIO(data)
                with self.subTest(digest=digest, data=data), self.assertRaises(ValueError):
                    snp.download_release_asset({**asset, "digest": digest}, dest, 1024)
                self.assertEqual(list(Path(td).iterdir()), [])
            with self.assertRaises(ValueError):
                snp.DownloadRedirectHandler().redirect_request(None, None, 302, "", {}, "https://example.com/file")

    def test_validate_elf64_accepts_x86_64_and_rejects_arm64(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            ok_path = Path(td) / "ok.appimage"
            ok_path.write_bytes(make_fake_elf64_x86_64(512))
            self.assertEqual(snp.validate_elf64_x86_64(ok_path, min_bytes=64, max_bytes=4096), 512)

            arm_bytes = bytearray(make_fake_elf64_x86_64(512))
            struct.pack_into("<H", arm_bytes, 18, 183)  # EM_AARCH64
            arm_path = Path(td) / "arm.appimage"
            arm_path.write_bytes(bytes(arm_bytes))
            with self.assertRaises(ValueError):
                snp.validate_elf64_x86_64(arm_path, min_bytes=64, max_bytes=4096)

    def test_validate_mpq_checks_magic(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            good = Path(td) / "fonts.mpq"
            good.write_bytes(make_fake_mpq(256))
            self.assertEqual(snp.validate_mpq_file(good, min_bytes=64, max_bytes=4096), 256)

            bad = Path(td) / "bad.mpq"
            bad.write_bytes(b"HTML" + b"\x00" * 252)
            with self.assertRaises(ValueError):
                snp.validate_mpq_file(bad, min_bytes=64, max_bytes=4096)

    def test_extract_zip_rejects_zip_slip_and_symlinks(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            slip_zip = Path(td) / "slip.zip"
            with zipfile.ZipFile(slip_zip, "w") as zf:
                zf.writestr("../evil.appimage", make_fake_elf64_x86_64(128))
            with self.assertRaises(ValueError):
                snp.extract_single_matching_from_zip(slip_zip, Path(td) / "out.appimage", ".appimage")

            link_zip = Path(td) / "link.zip"
            with zipfile.ZipFile(link_zip, "w") as zf:
                zi = zipfile.ZipInfo("soh.appimage")
                zi.external_attr = (stat.S_IFLNK | 0o777) << 16
                zf.writestr(zi, "/etc/passwd")
            with self.assertRaises(ValueError):
                snp.extract_single_matching_from_zip(link_zip, Path(td) / "out.appimage", ".appimage")

    def test_stage_native_ports_from_local_builds_complete_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "src"
            src.mkdir()
            out = root / "dist"

            dev_app = src / "dev.appimage"
            dev_app.write_bytes(make_fake_elf64_x86_64(512))
            fonts_mpq = src / "fonts.mpq"
            fonts_mpq.write_bytes(make_fake_mpq(512))
            spawn_mpq = src / "spawn.mpq"
            spawn_mpq.write_bytes(make_fake_mpq(512))
            soh_cn = src / "soh-cn.appimage"
            soh_cn.write_bytes(make_fake_elf64_x86_64(512))
            soh_up = src / "soh-up.appimage"
            soh_up.write_bytes(make_fake_elf64_x86_64(512))
            hd_font = make_fake_o2r(src / "chinese_font_hd.o2r")
            hd_menu = make_fake_o2r(src / "chinese_menu_hd.o2r")

            manifest, staged = snp.stage_native_ports_from_local(
                output_dir=out,
                devilutionx_version="1.5.5",
                devilutionx_appimage=dev_app,
                devilutionx_assets_version="v5",
                devilutionx_fonts_mpq=fonts_mpq,
                devilutionx_spawn_mpq=spawn_mpq,
                soh_cn_version="9.2.3-cn-rc2",
                soh_cn_appimage=soh_cn,
                soh_cn_hd_font_o2r=hd_font,
                soh_cn_hd_menu_o2r=hd_menu,
                soh_upstream_version="9.3.2",
                soh_upstream_appimage=soh_up,
                min_appimage_bytes=64,
                min_mpq_bytes=64,
                min_o2r_bytes=32,
            )

            self.assertEqual(manifest["schema_version"], 1)
            self.assertEqual(len(staged), 10)  # 7 assets + manifest + sums + attribution
            parsed = json.loads((out / snp.MANIFEST_FILENAME).read_text(encoding="utf-8"))
            self.assertEqual(parsed["ports"]["devilutionx"]["version"], "1.5.5")
            self.assertEqual(parsed["ports"]["soh-cn"]["version"], "9.2.3-cn-rc2")
            self.assertEqual(parsed["ports"]["soh-upstream"]["version"], "9.3.2")
            self.assertEqual(len(snp.list_staged_assets(out)), 10)
            notes = out / snp.ATTRIBUTION_FILENAME
            self.assertIn("soh-cn-chinese_menu_hd.o2r", notes.read_text(encoding="utf-8"))
            for path in (notes, out / snp.SUMS_FILENAME, out / "devilutionx-fonts.mpq"):
                original = path.read_bytes()
                path.write_bytes(original + b"!")
                with self.subTest(path=path), self.assertRaises(ValueError):
                    snp.list_staged_assets(out)
                path.write_bytes(original)

    def set_up_publish(self, root: Path) -> tuple[list[Path], dict]:
        files = [root / name for name in ("engine.appimage", snp.ATTRIBUTION_FILENAME, snp.MANIFEST_FILENAME)]
        for path in files:
            path.write_text("New " + path.name, encoding="utf-8")
        release = {
            "body": files[1].read_text(encoding="utf-8"),
            "assets": [asset_record(path.name, path.read_bytes()) for path in files],
        }
        return files, release

    def test_github_refreshes_existing_notes_and_uploads_manifest_last(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            files, release = self.set_up_publish(Path(td))
            with (patch.object(snp, "list_staged_assets", return_value=files),
                  patch.object(snp, "fetch_github_release", return_value=release),
                  patch.object(snp.subprocess, "run", return_value=Mock(returncode=0)) as run):
                snp.sync_to_github(Path(td), "example/repo", snp.DEFAULT_TAG, None)
            view, payloads, manifest, edit = [call.args[0] for call in run.call_args_list]
            self.assertEqual(view[:3], ["gh", "release", "view"])
            self.assertNotIn(str(files[-1]), payloads)
            self.assertEqual(manifest[-1], str(files[-1]))
            self.assertEqual(edit[:3], ["gh", "release", "edit"])
            self.assertIn("--prerelease", edit)
            self.assertEqual(edit[edit.index("--notes-file") + 1], str(files[1]))

    def test_gitcode_updates_existing_prerelease_and_restores_latest(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            files, release = self.set_up_publish(Path(td))
            original = {"id": 1, "body": "Old", "assets": [{"id": 2, "name": files[-1].name}]}
            replies = [(200, json.dumps(original)), (200, "{}"), (204, ""), (200, json.dumps(release))]
            with (patch.dict(os.environ, {"GITCODE_TOKEN": "test"}),
                  patch.object(snp, "list_staged_assets", return_value=files),
                  patch.object(snp.gitcode, "gitcode_api_request", side_effect=replies) as api,
                  patch.object(snp.gitcode, "request_gitcode_upload_url", return_value=("test", {})),
                  patch.object(snp.gitcode, "upload_file_via_curl") as upload,
                  patch.object(snp.gitcode, "restore_gitcode_latest_semver_release") as restore,
                  patch.object(snp.time, "sleep")):
                snp.sync_to_gitcode(Path(td), "example/repo", snp.DEFAULT_TAG)
            self.assertEqual([call.args[0] for call in api.call_args_list], ["GET", "PATCH", "DELETE", "GET"])
            metadata = api.call_args_list[1].args[3]
            self.assertEqual(metadata["body"], release["body"])
            self.assertTrue(metadata["prerelease"])
            self.assertEqual([call.args[-1] for call in upload.call_args_list], files)
            restore.assert_called_once()

    def test_rejects_stale_published_digest_or_notes(self) -> None:
        with tempfile.TemporaryDirectory() as td, patch.object(snp.time, "sleep"):
            files, release = self.set_up_publish(Path(td))
            with self.assertRaisesRegex(RuntimeError, "release notes"):
                snp.verify_published_release(lambda: {**release, "body": "Old"}, files)
            release["assets"][0]["digest"] = "sha256:" + "0" * 64
            with self.assertRaisesRegex(RuntimeError, "engine.appimage"):
                snp.verify_published_release(lambda: release, files)


if __name__ == "__main__":
    unittest.main()
