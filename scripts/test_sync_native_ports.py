#!/usr/bin/env python3
"""Unit tests for scripts/sync_native_ports.py."""

from __future__ import annotations

import json
from pathlib import Path
import stat
import struct
import tempfile
import unittest
import zipfile

import sync_native_ports as snp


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


class TestSyncNativePorts(unittest.TestCase):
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


if __name__ == "__main__":
    unittest.main()
