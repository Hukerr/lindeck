#!/usr/bin/env python3
"""Offline unit tests for LinDeck's verified open-source emulator runtime mirror."""

from __future__ import annotations

import hashlib
import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_emulator_runtimes as ser


def _make_fake_elf64_appimage(
    path: Path,
    *,
    payload_size: int = 8192,
    magic: bytes = b"\x7fELF",
    ei_class: int = 2,
    ei_data: int = 1,
    e_machine: int = 62,
) -> bytes:
    """Create a synthetic ELF64 header + deterministic payload for offline tests."""
    header = bytearray(64)
    header[0:4] = magic[:4]
    header[4] = ei_class
    header[5] = ei_data
    header[6] = 1  # EV_CURRENT
    struct.pack_into("<H", header, 16, 3)  # ET_DYN (PIE / uruntime)
    struct.pack_into("<H", header, 18, e_machine)
    struct.pack_into("<I", header, 20, 1)  # EV_CURRENT

    body_len = max(0, payload_size - len(header))
    pattern = bytes(range(256))
    body = (pattern * ((body_len // len(pattern)) + 1))[:body_len]
    data = bytes(header) + body
    path.write_bytes(data)
    return data


def _sample_release_payload(
    *,
    tag: str = "v2.0",
    asset_name: str = "PPSSPP-v2.0-anylinux-x86_64.AppImage",
    digest: str | None = "sha256:" + ("a" * 64),
    download_url: str | None = None,
    extra_assets: list[dict] | None = None,
) -> dict:
    if download_url is None:
        download_url = f"https://github.com/hrydgard/ppsspp/releases/download/{tag}/{asset_name}"
    main_asset: dict = {
        "name": asset_name,
        "browser_download_url": download_url,
    }
    if digest is not None:
        main_asset["digest"] = digest

    assets = [
        {
            "name": f"{asset_name}.zsync",
            "browser_download_url": f"{download_url}.zsync",
        },
        {
            "name": f"PPSSPP-{tag}-android.apk",
            "browser_download_url": f"https://github.com/hrydgard/ppsspp/releases/download/{tag}/PPSSPP-{tag}-android.apk",
        },
        main_asset,
    ]
    if extra_assets:
        assets.extend(extra_assets)
    return {
        "tag_name": tag,
        "html_url": f"https://github.com/hrydgard/ppsspp/releases/tag/{tag}",
        "assets": assets,
    }


class SyncEmulatorRuntimesTest(unittest.TestCase):
    def test_select_ppsspp_asset_exact_and_regex_fallback_and_rejects_invalid(self) -> None:
        spec = ser.default_ppsspp_spec()

        # 1. Exact tag match preferred
        rel = _sample_release_payload(tag="v2.0", asset_name="PPSSPP-v2.0-anylinux-x86_64.AppImage")
        tag, html_url, asset = ser.select_release_asset(rel, spec)
        self.assertEqual(tag, "v2.0")
        self.assertEqual(html_url, "https://github.com/hrydgard/ppsspp/releases/tag/v2.0")
        self.assertEqual(asset["name"], "PPSSPP-v2.0-anylinux-x86_64.AppImage")

        # 2. Regex fallback when upstream tag omits leading 'v'
        rel_regex = _sample_release_payload(tag="2.0", asset_name="PPSSPP-v2.0-anylinux-x86_64.AppImage")
        tag2, _, asset2 = ser.select_release_asset(rel_regex, spec)
        self.assertEqual(tag2, "2.0")
        self.assertEqual(asset2["name"], "PPSSPP-v2.0-anylinux-x86_64.AppImage")

        # 3. Missing official AppImage fails closed
        rel_missing = {
            "tag_name": "v2.0",
            "assets": [
                {
                    "name": "PPSSPP-v2.0-anylinux-aarch64.AppImage",
                    "browser_download_url": "https://github.com/hrydgard/ppsspp/releases/download/v2.0/PPSSPP-v2.0-anylinux-aarch64.AppImage",
                },
                {
                    "name": "PPSSPP-v2.0-anylinux-x86_64.AppImage.zsync",
                    "browser_download_url": "https://github.com/hrydgard/ppsspp/releases/download/v2.0/PPSSPP-v2.0-anylinux-x86_64.AppImage.zsync",
                },
            ],
        }
        with self.assertRaises(ValueError):
            ser.select_release_asset(rel_missing, spec)

        # 4. Ambiguous multiple regex matches without exact match fails closed
        rel_ambig = _sample_release_payload(
            tag="2.0",
            asset_name="PPSSPP-v2.0-a-anylinux-x86_64.AppImage",
            extra_assets=[
                {
                    "name": "PPSSPP-v2.0-b-anylinux-x86_64.AppImage",
                    "browser_download_url": "https://github.com/hrydgard/ppsspp/releases/download/2.0/PPSSPP-v2.0-b-anylinux-x86_64.AppImage",
                }
            ],
        )
        with self.assertRaises(ValueError):
            ser.select_release_asset(rel_ambig, spec)

        # 5. Non-HTTPS download URL rejected
        rel_http = _sample_release_payload(
            tag="v2.0",
            asset_name="PPSSPP-v2.0-anylinux-x86_64.AppImage",
            download_url="http://example.com/PPSSPP-v2.0-anylinux-x86_64.AppImage",
        )
        with self.assertRaises(ValueError):
            ser.select_release_asset(rel_http, spec)

    def test_validate_elf64_x86_64_header_and_size_bounds(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # Valid ELF64 little-endian x86_64
            valid = root / "valid.AppImage"
            _make_fake_elf64_appimage(valid, payload_size=4096)
            self.assertEqual(
                ser.validate_appimage_elf64_x86_64(valid, min_bytes=64, max_bytes=16384),
                4096,
            )

            # Default 10 MiB lower bound rejects tiny ELF64
            with self.assertRaises(ValueError):
                ser.validate_appimage_elf64_x86_64(valid)

            # Upper bound (> max_bytes) rejected
            with self.assertRaises(ValueError):
                ser.validate_appimage_elf64_x86_64(valid, min_bytes=64, max_bytes=2048)

            # Truncated file (< 64 bytes) rejected
            trunc = root / "truncated.AppImage"
            trunc.write_bytes(b"\x7fELF\x02\x01" + b"\x00" * 10)
            with self.assertRaises(ValueError):
                ser.validate_appimage_elf64_x86_64(trunc, min_bytes=1, max_bytes=1024)

            # Wrong magic rejected
            script_file = root / "not-elf.AppImage"
            script_file.write_bytes(b"#!/bin/sh\necho hi\n" + b"A" * 128)
            with self.assertRaises(ValueError):
                ser.validate_appimage_elf64_x86_64(script_file, min_bytes=64, max_bytes=1024)

            # ELF32 (ei_class=1) rejected
            elf32 = root / "elf32.AppImage"
            _make_fake_elf64_appimage(elf32, payload_size=512, ei_class=1)
            with self.assertRaises(ValueError):
                ser.validate_appimage_elf64_x86_64(elf32, min_bytes=64, max_bytes=1024)

            # Big-endian (ei_data=2) rejected
            be_elf = root / "bigendian.AppImage"
            _make_fake_elf64_appimage(be_elf, payload_size=512, ei_data=2)
            with self.assertRaises(ValueError):
                ser.validate_appimage_elf64_x86_64(be_elf, min_bytes=64, max_bytes=1024)

            # Wrong arch (AArch64 e_machine=183 and x86 e_machine=3) rejected
            for bad_arch in (3, 183, 243):
                arm = root / f"arch-{bad_arch}.AppImage"
                _make_fake_elf64_appimage(arm, payload_size=512, e_machine=bad_arch)
                with self.assertRaises(ValueError, msg=f"Expected rejection for e_machine={bad_arch}"):
                    ser.validate_appimage_elf64_x86_64(arm, min_bytes=64, max_bytes=1024)

    def test_sha256_digest_fail_closed_missing_and_mismatch(self) -> None:
        good_hex = "3246e24f7eac5f53f19022bda9e75f59acce7e8c2f71ef1bf3718a20e3668ef7"
        self.assertEqual(
            ser.parse_github_asset_sha256_digest({"digest": f"sha256:{good_hex.upper()}"}),
            good_hex,
        )
        for bad_asset in (
            {},
            {"digest": None},
            {"digest": ""},
            {"digest": good_hex},  # missing sha256: prefix
            {"digest": f"sha512:{good_hex}"},
            {"digest": "sha256:not-hex"},
            {"digest": "sha256:" + ("a" * 63)},
        ):
            with self.assertRaises(ValueError, msg=f"Expected rejection for {bad_asset!r}"):
                ser.parse_github_asset_sha256_digest(bad_asset)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_src = root / "src.AppImage"
            raw = _make_fake_elf64_appimage(fake_src, payload_size=4096)
            actual_sha = hashlib.sha256(raw).hexdigest()
            wrong_sha = ("0" if actual_sha[0] != "0" else "1") + actual_sha[1:]

            def fake_download(_url: str, dest: Path, **_kw: object) -> None:
                dest.write_bytes(raw)

            # 1. Missing upstream digest fails closed by default
            rel_no_digest = _sample_release_payload(digest=None)
            with (
                mock.patch.object(ser, "fetch_upstream_release", return_value=rel_no_digest),
                mock.patch.object(ser, "download_url_to_file", side_effect=fake_download),
            ):
                with self.assertRaises(ValueError):
                    ser.build_emulator_mirror(
                        output_dir=root / "out-missing",
                        github_repo="Hukerr/lindeck",
                        gitcode_repo="alltogether/lindeck",
                        tag="emulator-runtimes",
                        min_bytes=64,
                        max_bytes=16384,
                    )

            # 2. Digest mismatch fails closed (even if allow_missing_digest=True!)
            rel_wrong_digest = _sample_release_payload(digest=f"sha256:{wrong_sha}")
            for allow_missing in (False, True):
                with (
                    mock.patch.object(ser, "fetch_upstream_release", return_value=rel_wrong_digest),
                    mock.patch.object(ser, "download_url_to_file", side_effect=fake_download),
                ):
                    with self.assertRaises(ValueError):
                        ser.build_emulator_mirror(
                            output_dir=root / f"out-mismatch-{allow_missing}",
                            github_repo="Hukerr/lindeck",
                            gitcode_repo="alltogether/lindeck",
                            tag="emulator-runtimes",
                            allow_missing_digest=allow_missing,
                            min_bytes=64,
                            max_bytes=16384,
                        )

            # 3. Explicit dev flag allow_missing_digest=True permits missing digest only
            with (
                mock.patch.object(ser, "fetch_upstream_release", return_value=rel_no_digest),
                mock.patch.object(ser, "download_url_to_file", side_effect=fake_download),
            ):
                manifest = ser.build_emulator_mirror(
                    output_dir=root / "out-allow-missing",
                    github_repo="Hukerr/lindeck",
                    gitcode_repo="alltogether/lindeck",
                    tag="emulator-runtimes",
                    allow_missing_digest=True,
                    min_bytes=64,
                    max_bytes=16384,
                )
            self.assertEqual(manifest["runtimes"][0]["sha256"], actual_sha)

    def test_single_file_mode_and_exact_schema_v1_and_attribution(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            asset_name = "PPSSPP-v2.0-anylinux-x86_64.AppImage"
            fake_src = root / asset_name
            raw = _make_fake_elf64_appimage(fake_src, payload_size=6000)
            actual_sha = hashlib.sha256(raw).hexdigest()

            out_dir = root / "dist-emulators"
            out_dir.mkdir()
            # Pre-seed stale files from an older version to verify cleanup
            (out_dir / "PPSSPP-v1.20.1-anylinux-x86_64.AppImage").write_bytes(b"stale")
            (out_dir / "PPSSPP-v1.20.1-anylinux-x86_64.AppImage.part00").write_bytes(b"stale")

            manifest = ser.build_emulator_mirror(
                output_dir=out_dir,
                github_repo="Hukerr/lindeck",
                gitcode_repo="alltogether/lindeck",
                tag="emulator-runtimes",
                chunk_bytes=70 * 1024 * 1024,
                local_appimage=fake_src,
                local_sha256=actual_sha,
                min_bytes=64,
                max_bytes=1024 * 1024,
            )

            # Stale files removed; single direct .AppImage staged (zero .part files)
            self.assertFalse((out_dir / "PPSSPP-v1.20.1-anylinux-x86_64.AppImage").exists())
            self.assertFalse((out_dir / "PPSSPP-v1.20.1-anylinux-x86_64.AppImage.part00").exists())
            self.assertEqual(list(out_dir.glob("*.part*")), [])
            staged_bin = out_dir / asset_name
            self.assertTrue(staged_bin.is_file())
            self.assertEqual(staged_bin.read_bytes(), raw)

            # Exact schema v1 verification
            self.assertEqual(set(manifest.keys()), {"schema_version", "generated_at", "runtimes"})
            self.assertEqual(manifest["schema_version"], 1)
            self.assertTrue(manifest["generated_at"].endswith("Z"))
            self.assertEqual(len(manifest["runtimes"]), 1)

            rt = manifest["runtimes"][0]
            self.assertEqual(
                set(rt.keys()),
                {
                    "emulator_id",
                    "runtime_id",
                    "display_name",
                    "version",
                    "upstream_repo",
                    "upstream_tag",
                    "license",
                    "format",
                    "asset_name",
                    "sha256",
                    "size_bytes",
                    "parts",
                },
            )
            self.assertEqual(rt["emulator_id"], "psp")
            self.assertEqual(rt["runtime_id"], "ppsspp")
            self.assertEqual(rt["display_name"], "PPSSPP (PSP 开源模拟器)")
            self.assertEqual(rt["version"], "v2.0")
            self.assertEqual(rt["upstream_repo"], "hrydgard/ppsspp")
            self.assertEqual(rt["upstream_tag"], "v2.0")
            self.assertEqual(rt["license"], "GPL-2.0-or-later")
            self.assertEqual(rt["format"], "appimage")
            self.assertEqual(rt["asset_name"], asset_name)
            self.assertEqual(rt["sha256"], actual_sha)
            self.assertEqual(rt["size_bytes"], len(raw))

            self.assertEqual(len(rt["parts"]), 1)
            part = rt["parts"][0]
            self.assertEqual(
                set(part.keys()),
                {"name", "sha256", "size_bytes", "gitcode_url", "github_url"},
            )
            self.assertEqual(part["name"], asset_name)
            self.assertEqual(part["sha256"], actual_sha)
            self.assertEqual(part["size_bytes"], len(raw))
            self.assertEqual(
                part["gitcode_url"],
                f"https://gitcode.com/alltogether/lindeck/releases/download/emulator-runtimes/{asset_name}",
            )
            self.assertEqual(
                part["github_url"],
                f"https://github.com/Hukerr/lindeck/releases/download/emulator-runtimes/{asset_name}",
            )

            # Verify disk files (strict LF, checksums match, attribution compliant)
            manifest_disk = (out_dir / "emulator-runtimes.json").read_bytes()
            self.assertNotIn(b"\r\n", manifest_disk)
            self.assertEqual(json.loads(manifest_disk.decode("utf-8")), manifest)

            attr_text = (out_dir / "ATTRIBUTION.md").read_text(encoding="utf-8")
            self.assertNotIn("\r\n", attr_text)
            self.assertIn("https://github.com/hrydgard/ppsspp", attr_text)
            self.assertIn("GPL-2.0-or-later", attr_text)
            self.assertIn("ZERO BIOS", attr_text)
            self.assertIn("ZERO game ROMs", attr_text)

            sums_text = (out_dir / "EMULATOR_SHA256SUMS.txt").read_text(encoding="utf-8")
            self.assertNotIn("\r\n", sums_text)
            sum_entries = [line.split("  ", 1) for line in sums_text.strip().splitlines()]
            sum_names = [fname for _, fname in sum_entries]
            self.assertEqual(len(sum_names), len(set(sum_names)))  # no duplicate lines
            self.assertEqual(
                set(sum_names),
                {asset_name, "emulator-runtimes.json", "ATTRIBUTION.md"},
            )
            for digest, fname in sum_entries:
                self.assertEqual(
                    hashlib.sha256((out_dir / fname).read_bytes()).hexdigest(),
                    digest,
                )

    def test_multipart_chunking_reassembles_byte_identically(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            asset_name = "PPSSPP-v2.5-anylinux-x86_64.AppImage"
            fake_src = root / asset_name
            raw = _make_fake_elf64_appimage(fake_src, payload_size=5500)
            actual_sha = hashlib.sha256(raw).hexdigest()

            out_dir = root / "dist-emulators"
            out_dir.mkdir()
            # Pre-seed an unchunked AppImage to confirm transition to chunks cleans it
            (out_dir / asset_name).write_bytes(b"old-unchunked")

            manifest = ser.build_emulator_mirror(
                output_dir=out_dir,
                github_repo="Hukerr/lindeck",
                gitcode_repo="alltogether/lindeck",
                tag="emulator-runtimes",
                chunk_bytes=2048,
                local_appimage=fake_src,
                local_sha256=actual_sha,
                min_bytes=64,
                max_bytes=1024 * 1024,
            )

            # Unchunked AppImage must NOT remain in output_dir when split into parts
            self.assertFalse((out_dir / asset_name).exists())

            rt = manifest["runtimes"][0]
            self.assertEqual(rt["version"], "v2.5")
            self.assertEqual(rt["sha256"], actual_sha)
            self.assertEqual(rt["size_bytes"], len(raw))
            self.assertEqual(len(rt["parts"]), 3)  # 2048 + 2048 + 1404 = 5500

            reassembled = bytearray()
            for idx, part in enumerate(rt["parts"]):
                expected_name = f"{asset_name}.part{idx:02d}"
                self.assertEqual(part["name"], expected_name)
                pfile = out_dir / expected_name
                self.assertTrue(pfile.is_file())
                pdata = pfile.read_bytes()
                self.assertEqual(len(pdata), part["size_bytes"])
                self.assertEqual(hashlib.sha256(pdata).hexdigest(), part["sha256"])
                self.assertEqual(
                    part["gitcode_url"],
                    f"https://gitcode.com/alltogether/lindeck/releases/download/emulator-runtimes/{expected_name}",
                )
                self.assertEqual(
                    part["github_url"],
                    f"https://github.com/Hukerr/lindeck/releases/download/emulator-runtimes/{expected_name}",
                )
                reassembled.extend(pdata)

            self.assertEqual(bytes(reassembled), raw)
            self.assertEqual(hashlib.sha256(bytes(reassembled)).hexdigest(), actual_sha)

            sums_text = (out_dir / "EMULATOR_SHA256SUMS.txt").read_text(encoding="utf-8")
            self.assertIn(f"{actual_sha}  {asset_name}", sums_text)
            for idx in range(3):
                self.assertIn(f"{asset_name}.part{idx:02d}", sums_text)

    def test_fetch_upstream_release_supports_latest_and_tag_override(self) -> None:
        seen_urls: list[str] = []

        class _FakeResp:
            def __init__(self, body: bytes) -> None:
                self._bio = io.BytesIO(body)

            def read(self) -> bytes:
                return self._bio.read()

            def __enter__(self) -> "_FakeResp":
                return self

            def __exit__(self, *_exc: object) -> None:
                return None

        def fake_urlopen(req: object, timeout: int = 30) -> _FakeResp:
            seen_urls.append(getattr(req, "full_url"))
            return _FakeResp(json.dumps({"tag_name": "v2.0", "assets": []}).encode("utf-8"))

        with mock.patch.object(ser.urllib.request, "urlopen", side_effect=fake_urlopen):
            ser.fetch_upstream_release("hrydgard/ppsspp", "")
            ser.fetch_upstream_release("hrydgard/ppsspp", "tok", release_tag="v2.0")

        self.assertEqual(
            seen_urls,
            [
                "https://api.github.com/repos/hrydgard/ppsspp/releases/latest",
                "https://api.github.com/repos/hrydgard/ppsspp/releases/tags/v2.0",
            ],
        )

        # Unsafe tag rejected before any network attempt
        with self.assertRaises(ValueError):
            ser.fetch_upstream_release("hrydgard/ppsspp", "", release_tag="../evil")

    def test_sync_to_gitcode_uploads_manifest_last_prunes_after_and_restores_latest_on_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp)
            bin_name = "PPSSPP-v2.0-anylinux-x86_64.AppImage"
            (out_dir / bin_name).write_bytes(b"appimage-bytes")
            (out_dir / "ATTRIBUTION.md").write_text("# Attr\n", encoding="utf-8")
            (out_dir / "EMULATOR_SHA256SUMS.txt").write_text("00  a\n", encoding="utf-8")
            (out_dir / "emulator-runtimes.json").write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "runtimes": [{"parts": [{"name": bin_name}]}],
                    }
                )
                + "\n",
                encoding="utf-8",
            )

            events: list[tuple[str, str]] = []
            existing_atts = [
                {"id": 10, "file_name": "PPSSPP-v1.20.1-anylinux-x86_64.AppImage"},
                {"id": 11, "file_name": "PPSSPP-v1.19.0-anylinux-x86_64.AppImage.part00"},
                {"id": 12, "file_name": "emulator-runtimes.json"},
                {"id": 13, "file_name": "README.md"},
            ]

            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "tok"}),
                mock.patch.object(ser, "ensure_gitcode_prerelease", return_value={"id": 1}),
                mock.patch.object(ser, "list_gitcode_attachments", return_value=existing_atts),
                mock.patch.object(
                    ser,
                    "delete_gitcode_attachment",
                    side_effect=lambda _r, _t, _id, name, _tok: events.append(("delete", name)),
                ),
                mock.patch.object(
                    ser,
                    "upload_gitcode_asset",
                    side_effect=lambda _r, _t, p, _tok: events.append(("upload", p.name)),
                ),
                mock.patch.object(
                    ser,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: events.append(("restore_latest", repo)),
                ),
                mock.patch.object(ser.time, "sleep"),
            ):
                ser.sync_to_gitcode(out_dir, "alltogether/lindeck", "emulator-runtimes")

            uploads = [name for kind, name in events if kind == "upload"]
            self.assertEqual(uploads[0], bin_name)
            self.assertEqual(uploads[-1], "emulator-runtimes.json")

            manifest_upload_idx = events.index(("upload", "emulator-runtimes.json"))
            # Stale binaries (both old .AppImage and old .part00) pruned strictly AFTER manifest upload
            self.assertGreater(
                events.index(("delete", "PPSSPP-v1.20.1-anylinux-x86_64.AppImage")),
                manifest_upload_idx,
            )
            self.assertGreater(
                events.index(("delete", "PPSSPP-v1.19.0-anylinux-x86_64.AppImage.part00")),
                manifest_upload_idx,
            )
            # Non-runtime attachment README.md is never pruned
            self.assertNotIn(("delete", "README.md"), events)
            self.assertEqual(events[-1], ("restore_latest", "alltogether/lindeck"))

            # Verify finally restores /releases/latest even when upload fails mid-flight,
            # and stale binaries are NOT pruned when upload fails.
            err_events: list[tuple[str, str]] = []
            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "tok"}),
                mock.patch.object(ser, "ensure_gitcode_prerelease", return_value={"id": 1}),
                mock.patch.object(ser, "list_gitcode_attachments", return_value=existing_atts),
                mock.patch.object(
                    ser,
                    "delete_gitcode_attachment",
                    side_effect=lambda _r, _t, _id, name, _tok: err_events.append(("delete", name)),
                ),
                mock.patch.object(ser, "upload_gitcode_asset", side_effect=RuntimeError("upload boom")),
                mock.patch.object(
                    ser,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: err_events.append(("restore_latest", repo)),
                ),
                mock.patch.object(ser.time, "sleep"),
            ):
                with self.assertRaises(RuntimeError):
                    ser.sync_to_gitcode(out_dir, "alltogether/lindeck", "emulator-runtimes")

            self.assertEqual(err_events, [("restore_latest", "alltogether/lindeck")])

    def test_restore_gitcode_latest_semver_release_pins_highest_stable_semver(self) -> None:
        patched: list[tuple[str, dict]] = []

        def fake_req(method: str, url: str, _token: str, payload: dict | None = None) -> tuple[int, str]:
            if method == "GET" and url.endswith("/releases/latest"):
                return 200, json.dumps({"tag_name": "emulator-runtimes"})
            if method == "GET" and "/releases?per_page=100" in url:
                return 200, json.dumps(
                    [
                        {"tag_name": "emulator-runtimes", "prerelease": True},
                        {"tag_name": "proton-runtimes", "prerelease": True},
                        {"tag_name": "v0.3.2", "prerelease": False, "name": "LinDeck v0.3.2", "body": "notes"},
                        {"tag_name": "v0.4.0", "prerelease": False, "name": "LinDeck v0.4.0", "body": "latest notes"},
                        {"tag_name": "v0.4.1-rc1", "prerelease": False},
                    ]
                )
            if method == "PATCH":
                patched.append((url, payload or {}))
                return 200, "{}"
            raise AssertionError(f"Unexpected call: {method} {url}")

        with mock.patch.object(ser, "gitcode_api_request", side_effect=fake_req):
            ser.restore_gitcode_latest_semver_release("alltogether/lindeck", "tok")

        self.assertEqual(len(patched), 1)
        self.assertTrue(patched[0][0].endswith("/releases/v0.4.0"))
        self.assertEqual(patched[0][1]["tag_name"], "v0.4.0")
        self.assertIs(patched[0][1]["prerelease"], False)

    def test_sync_to_github_uploads_manifest_last_and_prunes_after(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp)
            p0 = "PPSSPP-v2.0-anylinux-x86_64.AppImage.part00"
            p1 = "PPSSPP-v2.0-anylinux-x86_64.AppImage.part01"
            (out_dir / p0).write_bytes(b"p0")
            (out_dir / p1).write_bytes(b"p1")
            (out_dir / "ATTRIBUTION.md").write_text("# Attr\n", encoding="utf-8")
            (out_dir / "EMULATOR_SHA256SUMS.txt").write_text("00  a\n", encoding="utf-8")
            (out_dir / "emulator-runtimes.json").write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "runtimes": [{"parts": [{"name": p0}, {"name": p1}]}],
                    }
                )
                + "\n",
                encoding="utf-8",
            )

            # Case 1: Updating existing release
            commands: list[list[str]] = []

            def fake_run_existing(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
                commands.append(cmd)
                if cmd[:3] == ["gh", "release", "view"]:
                    return subprocess.CompletedProcess(
                        cmd,
                        0,
                        stdout=json.dumps(
                            {
                                "assets": [
                                    {"name": "PPSSPP-v1.20.1-anylinux-x86_64.AppImage"},
                                    {"name": "emulator-runtimes.json"},
                                    {"name": p0},
                                ]
                            }
                        ),
                        stderr="",
                    )
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with mock.patch.object(ser.subprocess, "run", side_effect=fake_run_existing):
                ser.sync_to_github(out_dir, "Hukerr/lindeck", "emulator-runtimes", "deadbeef")

            upload_cmds = [c for c in commands if c[:3] == ["gh", "release", "upload"]]
            self.assertEqual(len(upload_cmds), 2)
            # First upload: binaries + aux, NO manifest
            self.assertFalse(any("emulator-runtimes.json" in arg for arg in upload_cmds[0]))
            self.assertTrue(any(p0 in arg for arg in upload_cmds[0]))
            self.assertTrue(any(p1 in arg for arg in upload_cmds[0]))
            # Second upload: ONLY manifest
            self.assertTrue(any("emulator-runtimes.json" in arg for arg in upload_cmds[1]))
            # Stale delete happens strictly AFTER manifest upload
            delete_cmds = [i for i, c in enumerate(commands) if c[:3] == ["gh", "release", "delete-asset"]]
            manifest_cmd_idx = commands.index(upload_cmds[1])
            self.assertEqual(len(delete_cmds), 1)
            self.assertGreater(delete_cmds[0], manifest_cmd_idx)
            self.assertIn("PPSSPP-v1.20.1-anylinux-x86_64.AppImage", commands[delete_cmds[0]])

            # Case 2: Creating release from scratch still uploads manifest in separate final step
            create_cmds: list[list[str]] = []

            def fake_run_create(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
                create_cmds.append(cmd)
                if cmd[:3] == ["gh", "release", "view"]:
                    return subprocess.CompletedProcess(cmd, 1, stdout="", stderr="not found")
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with mock.patch.object(ser.subprocess, "run", side_effect=fake_run_create):
                ser.sync_to_github(out_dir, "Hukerr/lindeck", "emulator-runtimes", "abc1234")

            create_step = [c for c in create_cmds if c[:3] == ["gh", "release", "create"]][0]
            self.assertIn("--prerelease", create_step)
            self.assertIn("--target", create_step)
            self.assertIn("abc1234", create_step)
            upload_steps = [c for c in create_cmds if c[:3] == ["gh", "release", "upload"]]
            self.assertEqual(len(upload_steps), 2)
            self.assertFalse(any("emulator-runtimes.json" in arg for arg in upload_steps[0]))
            self.assertTrue(any("emulator-runtimes.json" in arg for arg in upload_steps[1]))

    def test_collect_staged_upload_files_fails_closed_when_part_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp)
            (out_dir / "emulator-runtimes.json").write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "runtimes": [
                            {"parts": [{"name": "PPSSPP-v2.0-anylinux-x86_64.AppImage"}]}
                        ],
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            with self.assertRaises(FileNotFoundError):
                ser.collect_staged_upload_files(out_dir)


if __name__ == "__main__":
    unittest.main()
