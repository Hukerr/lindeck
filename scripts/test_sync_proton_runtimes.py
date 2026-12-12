#!/usr/bin/env python3
"""Unit tests for LinDeck's chunked open-source Proton runtime mirror pipeline."""

from __future__ import annotations

import hashlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_proton_runtimes as spr


def _make_fake_proton_tarball(
    tar_path: Path,
    root_dir: str = "dwproton-11.0-18",
    tool_id: str = "dwproton-11.0-18",
    display_name: str = "dwproton-11.0-18",
    payload_bytes: bytes = b"fake-proton-runtime-data" * 512,
    bad_member_name: str | None = None,
) -> None:
    vdf = (
        '"compatibilitytools"\n{\n  "compat_tools"\n  {\n'
        f'    "{tool_id}"\n    {{\n'
        '      "install_path" "."\n'
        f'      "display_name" "{display_name}"\n'
        '      "from_oslist" "windows"\n'
        '      "to_oslist" "linux"\n'
        "    }\n  }\n}\n"
    ).encode("utf-8")
    proton_sh = b"#!/usr/bin/env python3\nprint('ok')\n"

    with tarfile.open(tar_path, mode="w:xz") as tf:
        for rel, data in (
            (f"{root_dir}/compatibilitytool.vdf", vdf),
            (f"{root_dir}/proton", proton_sh),
            (f"{root_dir}/files/payload.bin", payload_bytes),
        ):
            info = tarfile.TarInfo(name=rel)
            info.size = len(data)
            tf.addfile(info, io.BytesIO(data))
        if bad_member_name is not None:
            bad = tarfile.TarInfo(name=bad_member_name)
            bad.size = 4
            tf.addfile(bad, io.BytesIO(b"evil"))


class SyncProtonRuntimesTest(unittest.TestCase):
    def test_parses_sha512sum_and_vdf_metadata(self) -> None:
        digest = "a" * 128
        raw = f"{digest}  dwproton-11.0-18-x86_64.tar.xz\n"
        self.assertEqual(
            spr.parse_sha512sum_text(raw, "dwproton-11.0-18-x86_64.tar.xz"),
            digest,
        )
        with self.assertRaises(ValueError):
            spr.parse_sha512sum_text("not-a-hash file.tar.xz", "file.tar.xz")

        vdf = (
            '"compatibilitytools"\n{\n  // Valve comment\n  "compat_tools"\n  {\n'
            '    "dwproton-11.0-18" // inline comment\n    {\n'
            '      "display_name" "DW-Proton 11.0-18"\n      "from_oslist" "windows"\n'
            "    }\n  }\n}\n"
        )
        self.assertEqual(
            spr.parse_compatibilitytool_vdf_meta(vdf),
            ("dwproton-11.0-18", "DW-Proton 11.0-18"),
        )

    def test_rejects_tarball_path_traversal(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad_tar = Path(tmp) / "evil.tar.xz"
            _make_fake_proton_tarball(bad_tar, bad_member_name="dwproton-11.0-18/../../etc/passwd")
            with self.assertRaises(ValueError):
                spr.inspect_and_validate_proton_tarball(bad_tar)

    def test_builds_chunked_manifest_and_reassembles_byte_identically(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            tar_path = root / "dwproton-11.0-18-x86_64.tar.xz"
            _make_fake_proton_tarball(tar_path, payload_bytes=bytes(range(256)) * 200)
            sha256_orig, sha512_orig, orig_size = spr.hash_file(tar_path)
            sha512_file = root / "dwproton-11.0-18-x86_64.sha512sum"
            sha512_file.write_text(f"{sha512_orig}  {tar_path.name}\n", encoding="utf-8")

            out_dir = root / "dist-proton"
            manifest = spr.build_proton_mirror(
                output_dir=out_dir,
                github_repo="Hukerr/lindeck",
                gitcode_repo="alltogether/lindeck",
                tag="proton-runtimes",
                upstream_repo="dawn-winery/dwproton-mirror",
                chunk_bytes=2048,
                github_token="",
                local_tarball=tar_path,
                local_sha512=sha512_file,
            )

            self.assertEqual(manifest["schema_version"], 1)
            self.assertEqual(len(manifest["runtimes"]), 1)
            rt = manifest["runtimes"][0]
            self.assertEqual(rt["tool_id"], "dwproton-11.0-18")
            self.assertEqual(rt["sha256"], sha256_orig)
            self.assertEqual(rt["total_bytes"], orig_size)
            self.assertGreaterEqual(len(rt["parts"]), 1)

            # Reassemble chunks and verify exact SHA-256 match
            reassembled = bytearray()
            for part in rt["parts"]:
                pfile = out_dir / part["name"]
                self.assertTrue(pfile.is_file())
                pdata = pfile.read_bytes()
                self.assertEqual(hashlib.sha256(pdata).hexdigest(), part["sha256"])
                self.assertTrue(part["url_gitcode"].startswith("https://gitcode.com/alltogether/lindeck/releases/download/proton-runtimes/"))
                self.assertTrue(part["url_github"].startswith("https://github.com/Hukerr/lindeck/releases/download/proton-runtimes/"))
                reassembled.extend(pdata)

            self.assertEqual(len(reassembled), orig_size)
            self.assertEqual(hashlib.sha256(bytes(reassembled)).hexdigest(), sha256_orig)

            # Manifest and checksums files exist on disk
            self.assertTrue((out_dir / "proton-runtimes.json").is_file())
            self.assertTrue((out_dir / "PROTON_SHA256SUMS.txt").is_file())
            self.assertTrue((out_dir / "ATTRIBUTION.md").is_file())
            parsed_disk = json.loads((out_dir / "proton-runtimes.json").read_text(encoding="utf-8"))
            self.assertEqual(parsed_disk["runtimes"][0]["sha256"], sha256_orig)


if __name__ == "__main__":
    unittest.main()
