#!/usr/bin/env python3
"""Unit tests for scripts/sync_epic_runtime.py."""

from __future__ import annotations

import io
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_epic_runtime as mod  # noqa: E402


def make_fake_elf64_x86_64(size: int) -> bytes:
    hdr = bytearray(64)
    hdr[0:4] = b"\x7fELF"
    hdr[4] = 2  # ELFCLASS64
    hdr[5] = 1  # ELFDATA2LSB
    struct.pack_into("<H", hdr, 18, 62)  # EM_X86_64
    return bytes(hdr) + (b"\x00" * max(0, size - 64))


def make_fake_legendary_zipapp(pad_bytes: int = 2048) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_STORED) as zf:
        zf.writestr("__main__.py", "print('legendary')\n")
        zf.writestr("legendary/cli.py", "def main(): pass\n" + ("#" * pad_bytes))
    return b"#!/usr/bin/env python3\n" + buf.getvalue()


class TestSyncEpicRuntime(unittest.TestCase):
    def test_stage_and_validate_python3_zipapp_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "legendary_linux_x86_64"
            raw = make_fake_legendary_zipapp(2048)
            src.write_bytes(raw)
            out_dir = root / "out"

            manifest = mod.stage_from_local_binary(
                src,
                version="0.20.43",
                output_dir=out_dir,
                min_bytes=512,
                max_bytes=1024 * 1024,
            )

            self.assertEqual(manifest["version"], "0.20.43")
            self.assertEqual(manifest["size"], len(raw))
            self.assertEqual(len(manifest["sha256"]), 64)

    def test_stage_and_validate_elf64_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "legendary_linux_x86_64"
            src.write_bytes(make_fake_elf64_x86_64(4096))
            out_dir = root / "out"

            manifest = mod.stage_from_local_binary(
                src,
                version="0.20.43",
                output_dir=out_dir,
                min_bytes=1024,
                max_bytes=1024 * 1024,
            )

            self.assertEqual(manifest["schema_version"], 1)
            self.assertEqual(manifest["runtime_id"], "epic-legendary")
            self.assertEqual(manifest["version"], "0.20.43")
            self.assertEqual(manifest["asset_name"], "legendary_linux_x86_64")
            self.assertEqual(manifest["size"], 4096)
            self.assertEqual(len(manifest["sha256"]), 64)

            mf_disk = json.loads((out_dir / "epic-runtimes.json").read_text(encoding="utf-8"))
            self.assertEqual(mf_disk["sha256"], manifest["sha256"])
            self.assertTrue((out_dir / "EPIC_SHA256SUMS.txt").is_file())
            self.assertTrue((out_dir / "ATTRIBUTION.md").is_file())

    def test_rejects_non_elf_or_wrong_arch(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            bad = root / "not_elf"
            bad.write_bytes(b"MZ" + b"\x00" * 2048)
            with self.assertRaises(ValueError):
                mod.validate_elf64_x86_64(bad, min_bytes=1024, max_bytes=1024 * 1024)

            arm_hdr = bytearray(64)
            arm_hdr[0:4] = b"\x7fELF"
            arm_hdr[4] = 2
            arm_hdr[5] = 1
            struct.pack_into("<H", arm_hdr, 18, 183)  # EM_AARCH64
            arm = root / "arm_elf"
            arm.write_bytes(bytes(arm_hdr) + b"\x00" * 2048)
            with self.assertRaises(ValueError):
                mod.validate_elf64_x86_64(arm, min_bytes=1024, max_bytes=1024 * 1024)


if __name__ == "__main__":
    unittest.main()
