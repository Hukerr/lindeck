#!/usr/bin/env python3
"""Unit tests for scripts/sync_rime_ice.py."""

import json
from pathlib import Path
import stat
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_rime_ice as mod  # noqa: E402


class TestSyncRimeIce(unittest.TestCase):
    def _make_sample_zip(self, path: Path, valid: bool = True, zip_slip: bool = False) -> None:
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            if zip_slip:
                zf.writestr("../evil.txt", "bad")
            if valid:
                zf.writestr("rime-ice-main/rime_ice.schema.yaml", "schema:\n  schema_id: rime_ice\n")
                zf.writestr("rime-ice-main/default.yaml", "config_version: '2026'\n")
                zf.writestr("rime-ice-main/cn_dicts/base.dict.yaml", "name: base\n")
            else:
                zf.writestr("random/readme.txt", "not rime-ice")

    def test_stage_valid_archive(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src_zip = root / "in.zip"
            out_dir = root / "out"
            self._make_sample_zip(src_zip, valid=True)

            manifest = mod.stage_from_local_zip(
                src_zip,
                version="2026.12.17-abc1234",
                commit_sha="abc1234567890",
                output_dir=out_dir,
                min_bytes=10,
            )
            self.assertEqual(manifest["rime_ice_version"], "2026.12.17-abc1234")
            self.assertEqual(manifest["license"], "GPL-3.0")
            self.assertTrue((out_dir / mod.ASSET_NAME).is_file())
            self.assertTrue((out_dir / mod.MANIFEST_FILENAME).is_file())
            self.assertTrue((out_dir / mod.SUMS_FILENAME).is_file())
            self.assertTrue((out_dir / mod.ATTRIBUTION_FILENAME).is_file())

            loaded = json.loads((out_dir / mod.MANIFEST_FILENAME).read_text(encoding="utf-8"))
            self.assertEqual(loaded["sha256"], manifest["sha256"])

    def test_rejects_missing_schema(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            src_zip = Path(td) / "bad.zip"
            self._make_sample_zip(src_zip, valid=False)
            with self.assertRaises(ValueError):
                mod.validate_rime_ice_zip(src_zip, min_bytes=10)

    def test_rejects_zip_slip(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            src_zip = Path(td) / "slip.zip"
            self._make_sample_zip(src_zip, valid=True, zip_slip=True)
            with self.assertRaises(ValueError):
                mod.validate_rime_ice_zip(src_zip, min_bytes=10)

    def test_rejects_symlink_entry(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            src_zip = Path(td) / "symlink.zip"
            with zipfile.ZipFile(src_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                zf.writestr("rime-ice-main/rime_ice.schema.yaml", "schema:\n  schema_id: rime_ice\n")
                zf.writestr("rime-ice-main/default.yaml", "config_version: '2026'\n")
                zf.writestr("rime-ice-main/cn_dicts/base.dict.yaml", "name: base\n")
                info = zipfile.ZipInfo("rime-ice-main/evil_link")
                info.external_attr = (stat.S_IFLNK | 0o777) << 16
                zf.writestr(info, "/etc/passwd")
            with self.assertRaises(ValueError):
                mod.validate_rime_ice_zip(src_zip, min_bytes=10)

    def test_rejects_uncompressed_size_bomb(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            src_zip = Path(td) / "bomb.zip"
            with zipfile.ZipFile(src_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                zf.writestr("rime-ice-main/rime_ice.schema.yaml", "schema:\n  schema_id: rime_ice\n")
                zf.writestr("rime-ice-main/default.yaml", "config_version: '2026'\n")
                zf.writestr("rime-ice-main/cn_dicts/base.dict.yaml", "A" * 4096)
            with self.assertRaises(ValueError):
                mod.validate_rime_ice_zip(src_zip, min_bytes=10, max_uncompressed_bytes=1024)


if __name__ == "__main__":
    unittest.main()
