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
from unittest import mock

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
            for bad_name in (
                "dwproton-11.0-18/../../etc/passwd",
                "../evil",
                "./../evil",
                "/abs/evil",
                "dwproton-11.0-18\\evil",
            ):
                bad_tar = Path(tmp) / "evil.tar.xz"
                _make_fake_proton_tarball(bad_tar, bad_member_name=bad_name)
                with self.assertRaises(ValueError, msg=f"Expected rejection for {bad_name!r}"):
                    spr.inspect_and_validate_proton_tarball(bad_tar)

    def test_validates_hardlinks_relative_to_archive_root_and_rejects_devices(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vdf = (
                '"compatibilitytools"\n{\n  "compat_tools"\n  {\n'
                '    "dwproton-11.0-18"\n    {\n'
                '      "install_path" "."\n'
                '      "display_name" "dwproton-11.0-18"\n'
                "    }\n  }\n}\n"
            ).encode("utf-8")
            proton_sh = b"#!/bin/sh\necho ok\n"

            # Valid hardlink whose linkname is relative to archive root (starts with top_dir)
            good_tar = root / "good-hardlink.tar.xz"
            with tarfile.open(good_tar, mode="w:xz") as tf:
                for rel, data in (
                    ("dwproton-11.0-18/compatibilitytool.vdf", vdf),
                    ("dwproton-11.0-18/proton", proton_sh),
                    ("dwproton-11.0-18/files/bin/a", b"bin-a"),
                ):
                    info = tarfile.TarInfo(name=rel)
                    info.size = len(data)
                    tf.addfile(info, io.BytesIO(data))
                hl = tarfile.TarInfo(name="dwproton-11.0-18/files/bin/b")
                hl.type = tarfile.LNKTYPE
                hl.linkname = "dwproton-11.0-18/files/bin/a"
                tf.addfile(hl)
            dir_name, tool_id, _ = spr.inspect_and_validate_proton_tarball(good_tar)
            self.assertEqual(dir_name, "dwproton-11.0-18")
            self.assertEqual(tool_id, "dwproton-11.0-18")

            # Hardlink escaping top_dir via .. or targeting another root dir must fail
            for bad_link in ("../etc/passwd", "other-root/file", "/etc/passwd"):
                bad_hl_tar = root / "bad-hl.tar.xz"
                with tarfile.open(bad_hl_tar, mode="w:xz") as tf:
                    for rel, data in (
                        ("dwproton-11.0-18/compatibilitytool.vdf", vdf),
                        ("dwproton-11.0-18/proton", proton_sh),
                    ):
                        info = tarfile.TarInfo(name=rel)
                        info.size = len(data)
                        tf.addfile(info, io.BytesIO(data))
                    hl = tarfile.TarInfo(name="dwproton-11.0-18/files/bin/evil")
                    hl.type = tarfile.LNKTYPE
                    hl.linkname = bad_link
                    tf.addfile(hl)
                with self.assertRaises(ValueError, msg=f"Expected rejection for hardlink {bad_link!r}"):
                    spr.inspect_and_validate_proton_tarball(bad_hl_tar)

            # FIFO / char / block device nodes must be rejected
            for dev_type in (tarfile.FIFOTYPE, tarfile.CHRTYPE, tarfile.BLKTYPE):
                dev_tar = root / f"dev-{dev_type!r}.tar.xz"
                with tarfile.open(dev_tar, mode="w:xz") as tf:
                    for rel, data in (
                        ("dwproton-11.0-18/compatibilitytool.vdf", vdf),
                        ("dwproton-11.0-18/proton", proton_sh),
                    ):
                        info = tarfile.TarInfo(name=rel)
                        info.size = len(data)
                        tf.addfile(info, io.BytesIO(data))
                    dev = tarfile.TarInfo(name="dwproton-11.0-18/files/baddev")
                    dev.type = dev_type
                    tf.addfile(dev)
                with self.assertRaises(ValueError):
                    spr.inspect_and_validate_proton_tarball(dev_tar)

    def test_symlink_trailing_slash_dot_dot_and_unexpanded_hop_escapes_rejected_while_valid_so_chains_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vdf = (
                '"compatibilitytools"\n{\n  "compat_tools"\n  {\n'
                '    "dwproton-11.0-18"\n    {\n'
                '      "install_path" "."\n'
                '      "display_name" "dwproton-11.0-18"\n'
                "    }\n  }\n}\n"
            ).encode("utf-8")
            proton_sh = b"#!/bin/sh\necho ok\n"

            def build_with_links(name: str, links: list[tuple[str, str]], extra_files: list[str] = ()) -> Path:
                tp = root / name
                with tarfile.open(tp, mode="w:xz") as tf:
                    for rel, data in (
                        ("dwproton-11.0-18/compatibilitytool.vdf", vdf),
                        ("dwproton-11.0-18/proton", proton_sh),
                    ):
                        info = tarfile.TarInfo(name=rel)
                        info.size = len(data)
                        tf.addfile(info, io.BytesIO(data))
                    for ef in extra_files:
                        info = tarfile.TarInfo(name=ef)
                        info.size = 2
                        tf.addfile(info, io.BytesIO(b"ok"))
                    for lpath, ltarget in links:
                        sym = tarfile.TarInfo(name=lpath)
                        sym.type = tarfile.SYMTYPE
                        sym.linkname = ltarget
                        tf.addfile(sym)
                return tp

            # Valid DW-Proton .so -> .so.1 -> .so.1.2 chain and lib64 -> lib symlink pass
            good_tp = build_with_links(
                "valid-so-chain.tar.xz",
                links=[
                    ("dwproton-11.0-18/files/lib/libfoo.so", "libfoo.so.1"),
                    ("dwproton-11.0-18/files/lib/libfoo.so.1", "libfoo.so.1.2"),
                    ("dwproton-11.0-18/files/lib64", "lib"),
                ],
                extra_files=["dwproton-11.0-18/files/lib/libfoo.so.1.2"],
            )
            self.assertEqual(spr.inspect_and_validate_proton_tarball(good_tp)[0], "dwproton-11.0-18")

            # Symlinks ending in '/' pointing to '.' or '..' must be rejected
            for bad_dot_target in (".", "./", "..", "../", "sub/.", "sub/./", "sub/..", "sub/../"):
                bad_tp = build_with_links(
                    "bad-dot-sym.tar.xz",
                    links=[("dwproton-11.0-18/files/sub/dir_sym", bad_dot_target)],
                )
                with self.assertRaises(ValueError, msg=f"Expected rejection for {bad_dot_target!r}"):
                    spr.inspect_and_validate_proton_tarball(bad_tp)

            # Unexpanded symlink hop escape: short_sym -> ../../files, then x -> short_sym/../../outside
            # (Without segment-by-segment symlink expansion, short_sym/../.. lexically collapses to files/a!)
            hop_tp = build_with_links(
                "bad-unexpanded-hop.tar.xz",
                links=[
                    ("dwproton-11.0-18/files/a/short_sym", "../../files"),
                    ("dwproton-11.0-18/files/a/x", "short_sym/../../outside"),
                ],
            )
            with self.assertRaises(ValueError):
                spr.inspect_and_validate_proton_tarball(hop_tp)

            # Self-dir hop escape: ../selfdir/../outside where selfdir -> ../../files
            selfdir_tp = build_with_links(
                "bad-selfdir-hop.tar.xz",
                links=[
                    ("dwproton-11.0-18/files/selfdir", "../../dwproton-11.0-18"),
                    ("dwproton-11.0-18/files/a/escape", "../selfdir/../outside"),
                ],
            )
            with self.assertRaises(ValueError):
                spr.inspect_and_validate_proton_tarball(selfdir_tp)

            # Entry traversing through a declared symlink directory must be rejected
            trav_tp = build_with_links(
                "bad-trav-entry.tar.xz",
                links=[("dwproton-11.0-18/files/dir_sym", "lib")],
                extra_files=["dwproton-11.0-18/files/dir_sym/payload"],
            )
            with self.assertRaises(ValueError):
                spr.inspect_and_validate_proton_tarball(trav_tp)

    def test_sync_to_gitcode_uploads_manifest_last_prunes_after_and_restores_latest_on_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp)
            (out_dir / "dwproton-11.0-18.tar.xz.part00").write_bytes(b"part0")
            (out_dir / "ATTRIBUTION.md").write_text("# Attr\n", encoding="utf-8")
            (out_dir / "PROTON_SHA256SUMS.txt").write_text("00  a\n", encoding="utf-8")
            (out_dir / "proton-runtimes.json").write_text('{"schema_version":1}\n', encoding="utf-8")

            events: list[tuple[str, str]] = []
            existing_atts = [
                {"id": 10, "file_name": "dwproton-11.0-17.tar.xz.part00"},
                {"id": 11, "file_name": "proton-runtimes.json"},
            ]

            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "tok"}),
                mock.patch.object(spr, "ensure_gitcode_prerelease", return_value={"id": 1}),
                mock.patch.object(spr, "list_gitcode_attachments", return_value=existing_atts),
                mock.patch.object(
                    spr,
                    "delete_gitcode_attachment",
                    side_effect=lambda _r, _t, _id, name, _tok: events.append(("delete", name)),
                ),
                mock.patch.object(
                    spr,
                    "upload_gitcode_asset",
                    side_effect=lambda _r, _t, p, _tok: events.append(("upload", p.name)),
                ),
                mock.patch.object(
                    spr,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: events.append(("restore_latest", repo)),
                ),
                mock.patch.object(spr.time, "sleep"),
            ):
                spr.sync_to_gitcode(out_dir, "alltogether/lindeck", "proton-runtimes")

            uploads = [name for kind, name in events if kind == "upload"]
            self.assertEqual(uploads[0], "dwproton-11.0-18.tar.xz.part00")
            self.assertEqual(uploads[-1], "proton-runtimes.json")
            # Old-version .part00 is pruned AFTER new proton-runtimes.json is uploaded
            self.assertGreater(
                events.index(("delete", "dwproton-11.0-17.tar.xz.part00")),
                events.index(("upload", "proton-runtimes.json")),
            )
            self.assertEqual(events[-1], ("restore_latest", "alltogether/lindeck"))

            # Verify finally restores /releases/latest even when upload fails mid-flight
            restored_on_err: list[str] = []
            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "tok"}),
                mock.patch.object(spr, "ensure_gitcode_prerelease", return_value={"id": 1}),
                mock.patch.object(spr, "list_gitcode_attachments", return_value=[]),
                mock.patch.object(spr, "upload_gitcode_asset", side_effect=RuntimeError("boom")),
                mock.patch.object(
                    spr,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: restored_on_err.append(repo),
                ),
                mock.patch.object(spr.time, "sleep"),
            ):
                with self.assertRaises(RuntimeError):
                    spr.sync_to_gitcode(out_dir, "alltogether/lindeck", "proton-runtimes")
            self.assertEqual(restored_on_err, ["alltogether/lindeck"])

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
