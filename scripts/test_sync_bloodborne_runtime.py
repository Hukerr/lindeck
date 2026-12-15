#!/usr/bin/env python3
"""Offline unit tests for LinDeck's Bloodborne Handheld No-DLSS build/audit/sign/publish pipeline."""

from __future__ import annotations

import base64
from datetime import datetime, timedelta, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock
import urllib.error

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sync_bloodborne_runtime as sbr


SAMPLE_UPSTREAM_SHARUN = """#!/usr/bin/env bash
set -euo pipefail
root=$PWD
work=$root/out/appimage
appdir=$work/AppDir
d=$appdir/share/bbport
cp run.sh VERSION LICENSE NOTICE "$d/"
cat > "$appdir/bin/bloodborne" <<'EOF'
#!/bin/sh
export BB_PREBUILT=1
export PYTHON="$APPDIR/bin/python3"
export BB_DATA_DIR="${BB_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/bbport}"
exec "$APPDIR/bin/python3" "$APPDIR/share/bbport/launcher/bbport_launcher.py" "$@"
EOF
chmod +x "$appdir/bin/bloodborne"
# DLSS block matching upstream ayozetr/bloodborne_linux
if [[ -f $root/out/libbbport_dlss.so ]]; then
    mkdir -p "$appdir/share/bbport/dlss"
    cp "$root"/out/libbbport_dlss.so "$root"/out/libnvidia-ngx-dlss.so.* \\
        "$root"/out/NVIDIA-DLSS-LICENSE.txt "$appdir/share/bbport/dlss/"
    for library in "$root"/out/libnvidia-ngx-dlssg.so.*; do
        [[ -f $library ]] && cp "$library" "$appdir/share/bbport/dlss/"
    done
fi
"$quick" --make-appimage
"""


def _make_fake_elf64_appimage(
    path: Path,
    *,
    payload_size: int = 8192,
    magic: bytes = b"\x7fELF",
    ei_class: int = 2,
    ei_data: int = 1,
    e_machine: int = 62,
) -> bytes:
    """Create a synthetic ELF64 x86_64 binary with deterministic payload for offline tests."""
    header = bytearray(64)
    header[0:4] = magic[:4]
    header[4] = ei_class
    header[5] = ei_data
    header[6] = 1
    struct.pack_into("<H", header, 16, 3)  # ET_DYN
    struct.pack_into("<H", header, 18, e_machine)
    struct.pack_into("<I", header, 20, 1)

    body_len = max(0, payload_size - len(header))
    pattern = bytes(range(256))
    body = (pattern * ((body_len // len(pattern)) + 1))[:body_len]
    data = bytes(header) + body
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return data


def _create_fake_upstream_checkout(source_dir: Path) -> None:
    (source_dir / "packaging").mkdir(parents=True, exist_ok=True)
    (source_dir / "assets" / "menu_prompts" / "xbox").mkdir(parents=True, exist_ok=True)
    (source_dir / "assets" / "menu_prompts" / "switch").mkdir(parents=True, exist_ok=True)
    (source_dir / "fsr4_shaders").mkdir(parents=True, exist_ok=True)
    (source_dir / "out").mkdir(parents=True, exist_ok=True)
    (source_dir / "src").mkdir(parents=True, exist_ok=True)

    (source_dir / "build.sh").write_text("#!/usr/bin/env bash\necho build\n", encoding="utf-8")
    (source_dir / "packaging" / "appimage-sharun.sh").write_text(
        SAMPLE_UPSTREAM_SHARUN, encoding="utf-8"
    )
    (source_dir / "LICENSE").write_text("GNU GENERAL PUBLIC LICENSE Version 3\n", encoding="utf-8")
    (source_dir / "NOTICE").write_text(
        "bbport - native PC port of Bloodborne\nhttps://github.com/ayozetr/bloodborne_linux\n",
        encoding="utf-8",
    )
    (source_dir / "src" / "main.cpp").write_text("int main() { return 0; }\n", encoding="utf-8")
    (source_dir / "fsr4_shaders" / "LICENSE-FSR4-v07.txt").write_text("MIT License\n", encoding="utf-8")
    (source_dir / "fsr4_shaders" / "rcas.spv").write_bytes(b"SPVDATA")

    # Non-commercial Dommo prompt assets
    (source_dir / "assets" / "menu_prompts" / "xbox" / "KG_A.dds").write_bytes(b"DDS")
    (source_dir / "assets" / "menu_prompts" / "switch" / "KG_A.dds").write_bytes(b"DDS")
    (source_dir / "assets" / "menu_prompts" / "gesturetop.json").write_text("{}\n", encoding="utf-8")
    (source_dir / "assets" / "menu_prompts" / "README.md").write_text(
        "By Dommo - non-commercial\n", encoding="utf-8"
    )

    # Pre-existing DLSS files under out/
    (source_dir / "out" / "libbbport_dlss.so").write_bytes(b"dlss")
    (source_dir / "out" / "libnvidia-ngx-dlss.so.310.9.1").write_bytes(b"ngx")
    (source_dir / "out" / "libnvsdk_ngx.a").write_bytes(b"ngx-a")
    (source_dir / "out" / "NVIDIA-DLSS-LICENSE.txt").write_text("NVIDIA\n", encoding="utf-8")


def _create_clean_extracted_appdir(extracted_dir: Path) -> None:
    (extracted_dir / "bin").mkdir(parents=True, exist_ok=True)
    (extracted_dir / "share" / "bbport" / "fsr4_shaders").mkdir(parents=True, exist_ok=True)
    (extracted_dir / "share" / "bbport" / "assets" / "menu_prompts").mkdir(
        parents=True, exist_ok=True
    )

    (extracted_dir / "bin" / "bloodborne").write_text(
        "#!/bin/sh\nexport BB_PREBUILT=1\nexport RECOMPLAUNCHER=1\nexec python3 launcher.py\n",
        encoding="utf-8",
    )
    (extracted_dir / "share" / "bbport" / "LICENSE").write_text("GPL-3.0-or-later\n", encoding="utf-8")
    (extracted_dir / "share" / "bbport" / "NOTICE").write_text(
        f"Upstream NOTICE\n\n{sbr.LINDECK_NOTICE_MARKER} §5(a)) ===\nModified by LinDeck.\n",
        encoding="utf-8",
    )
    (extracted_dir / "share" / "bbport" / "fsr4_shaders" / "LICENSE-FSR4-v07.txt").write_text(
        "MIT License (FSR4 v07)\n", encoding="utf-8"
    )
    (extracted_dir / "share" / "bbport" / "assets" / "menu_prompts" / "README.md").write_text(
        "Clean fallback\n", encoding="utf-8"
    )


def _generate_test_ed25519_keypair() -> tuple[bytes, str, str, str]:
    """Return `(seed_32b, seed_b64, pem_str, pubkey_hex)`."""
    priv = Ed25519PrivateKey.generate()
    seed = priv.private_bytes(
        encoding=serialization.Encoding.Raw,
        format=serialization.PrivateFormat.Raw,
        encryption_algorithm=serialization.NoEncryption(),
    )
    pem = priv.private_bytes(
        encoding=serialization.Encoding.PEM,
        format=serialization.PrivateFormat.PKCS8,
        encryption_algorithm=serialization.NoEncryption(),
    ).decode("utf-8")
    pub_hex = priv.public_key().public_bytes(
        encoding=serialization.Encoding.Raw,
        format=serialization.PublicFormat.Raw,
    ).hex()
    return seed, base64.b64encode(seed).decode("ascii"), pem, pub_hex


def _populate_meta_dir(meta_dir: Path, build_version: str = "0.70-linux.12-lindeck.1") -> None:
    meta_dir.mkdir(parents=True, exist_ok=True)
    (meta_dir / "LICENSE").write_text("GPL-3.0-or-later\n", encoding="utf-8")
    (meta_dir / "NOTICE").write_text("Upstream + LinDeck NOTICE\n", encoding="utf-8")
    (meta_dir / "ATTRIBUTION.md").write_text("# Attribution\n", encoding="utf-8")
    (meta_dir / "BUILD.md").write_text("# Build\n", encoding="utf-8")
    (meta_dir / "lindeck-nodlss.patch").write_text("--- a/x\n+++ b/x\n", encoding="utf-8")
    (meta_dir / sbr.make_source_archive_name(build_version)).write_bytes(b"fake-xz-source-archive")


def _write_signed_manifest(
    path: Path,
    seed: bytes,
    *,
    build_version: str,
    release_sequence: int = 4,
    upstream_tag: str = "0.70-linux.12",
    upstream_commit: str = sbr.DEFAULT_PINNED_COMMIT,
    published_at: str = "2026-04-01T00:00:00Z",
    expires_at: str = "2026-09-28T00:00:00Z",
    chunk_bytes_list: list[bytes] | None = None,
    write_sig: bool = True,
) -> tuple[dict, bytes, bytes]:
    """Create a schema-valid signed bloodborne-runtime.json (+ optional sibling .sig)."""
    raw_chunks = chunk_bytes_list or [b"chunk-0-payload", b"chunk-1-payload"]
    full_blob = b"".join(raw_chunks)
    asset_name = sbr.make_appimage_asset_name(build_version)
    chunks_meta = [
        {
            "name": f"{asset_name}.part{idx:02d}",
            "size": len(chunk),
            "sha256": hashlib.sha256(chunk).hexdigest(),
        }
        for idx, chunk in enumerate(raw_chunks)
    ]
    manifest = {
        "schema_version": sbr.MANIFEST_SCHEMA_VERSION,
        "runtime_id": sbr.RUNTIME_ID,
        "provider": sbr.PROVIDER,
        "display_name": sbr.DISPLAY_NAME_ZH,
        "platform": "linux",
        "arch": "x86_64",
        "license": sbr.LICENSE_ID,
        "key_id": sbr.DEFAULT_KEY_ID,
        "release_sequence": release_sequence,
        "published_at": published_at,
        "expires_at": expires_at,
        "upstream": {
            "repo": sbr.DEFAULT_UPSTREAM_REPO,
            "tag": upstream_tag,
            "commit": upstream_commit,
        },
        "build_version": build_version,
        "asset_name": asset_name,
        "size": len(full_blob),
        "sha256": hashlib.sha256(full_blob).hexdigest(),
        "chunks": chunks_meta,
        "source_archive": sbr.make_source_archive_name(build_version),
        "notes_zh": sbr._build_notes_zh(sbr.DEFAULT_UPSTREAM_REPO, upstream_tag),
    }
    manifest_bytes = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    priv = Ed25519PrivateKey.from_private_bytes(seed)
    sig_bytes = priv.sign(manifest_bytes)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(manifest_bytes)
    if write_sig:
        Path(f"{path}.sig").write_bytes(sig_bytes)
    return manifest, manifest_bytes, sig_bytes


class SyncBloodborneRuntimeTest(unittest.TestCase):
    def test_patch_source_strips_assets_patches_sharun_emits_gpl_docs_and_tarball(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src_dir = root / "bloodborne_linux"
            meta_dir = root / "meta"
            _create_fake_upstream_checkout(src_dir)

            summary = sbr.patch_source(
                source_dir=src_dir,
                upstream_tag="0.70-linux.12",
                upstream_commit=sbr.DEFAULT_PINNED_COMMIT,
                build_version="0.70-linux.12-lindeck.1",
                out_meta_dir=meta_dir,
                pack_source=True,
                mod_date="2026-04-01",
            )

            self.assertEqual(summary["build_version"], "0.70-linux.12-lindeck.1")
            self.assertEqual(
                summary["source_archive"],
                "bbport-lindeck-0.70-linux.12-lindeck.1-source.tar.xz",
            )

            # 1. Dommo non-commercial assets removed; clean README written
            self.assertFalse((src_dir / "assets" / "menu_prompts" / "xbox").exists())
            self.assertFalse((src_dir / "assets" / "menu_prompts" / "switch").exists())
            self.assertFalse((src_dir / "assets" / "menu_prompts" / "gesturetop.json").exists())
            readme_text = (src_dir / "assets" / "menu_prompts" / "README.md").read_text(
                encoding="utf-8"
            )
            self.assertNotIn("\r\n", readme_text)
            self.assertIn("letter prompts", readme_text.lower())

            # 2. Pre-existing DLSS files removed from out/
            for stale in (
                "libbbport_dlss.so",
                "libnvidia-ngx-dlss.so.310.9.1",
                "libnvsdk_ngx.a",
                "NVIDIA-DLSS-LICENSE.txt",
            ):
                self.assertFalse((src_dir / "out" / stale).exists())

            # 3. appimage-sharun.sh patched cleanly (RECOMPLAUNCHER=1 + hard-fail DLSS guard)
            sharun_text = (src_dir / "packaging" / "appimage-sharun.sh").read_text(encoding="utf-8")
            self.assertNotIn("\r\n", sharun_text)
            self.assertIn("export BB_PREBUILT=1\n", sharun_text)
            self.assertIn("export RECOMPLAUNCHER=1\n", sharun_text)
            self.assertLess(
                sharun_text.index("export BB_PREBUILT=1"),
                sharun_text.index("export RECOMPLAUNCHER=1"),
            )
            self.assertNotIn('cp "$root"/out/libbbport_dlss.so', sharun_text)
            self.assertIn("ERROR: Forbidden DLSS artifact detected", sharun_text)
            self.assertIn("exit 1", sharun_text)

            # 4. GPLv3 docs emitted into meta_dir (and NOTICE updated in source_dir too)
            for doc in sbr.REQUIRED_META_DOCS:
                p = meta_dir / doc
                self.assertTrue(p.is_file(), f"Missing {doc}")
                self.assertNotIn(b"\r\n", p.read_bytes(), f"CRLF found in {doc}")

            notice_text = (meta_dir / "NOTICE").read_text(encoding="utf-8")
            self.assertIn("2026-04-01", notice_text)
            self.assertIn("0.70-linux.12-lindeck.1", notice_text)
            self.assertIn(sbr.DEFAULT_PINNED_COMMIT, notice_text)
            self.assertIn("RECOMPLAUNCHER=1", notice_text)
            self.assertEqual((src_dir / "NOTICE").read_text(encoding="utf-8"), notice_text)

            patch_text = (meta_dir / "lindeck-nodlss.patch").read_text(encoding="utf-8")
            self.assertIn("--- a/packaging/appimage-sharun.sh", patch_text)
            self.assertIn("+export RECOMPLAUNCHER=1", patch_text)

            build_md = (meta_dir / "BUILD.md").read_text(encoding="utf-8")
            self.assertIn(sbr.DEFAULT_PINNED_COMMIT, build_md)
            self.assertIn("unset DLSS_SDK_ROOT", build_md)

            attr_md = (meta_dir / "ATTRIBUTION.md").read_text(encoding="utf-8")
            self.assertIn("ayozetr/bloodborne_linux", attr_md)
            self.assertIn("GPL-3.0-or-later", attr_md)

            # 5. Corresponding source tarball excludes out/, .spv, Dommo assets and keeps LICENSE-FSR4-v07.txt + patch
            tar_path = meta_dir / "bbport-lindeck-0.70-linux.12-lindeck.1-source.tar.xz"
            self.assertTrue(tar_path.is_file())
            with tarfile.open(tar_path, "r:xz") as tf:
                names = tf.getnames()
            self.assertTrue(any(n.endswith("/src/main.cpp") for n in names))
            self.assertTrue(any(n.endswith("/fsr4_shaders/LICENSE-FSR4-v07.txt") for n in names))
            self.assertTrue(any(n.endswith("/lindeck-meta/lindeck-nodlss.patch") for n in names))
            self.assertTrue(any(n.endswith("/lindeck-meta/sync_bloodborne_runtime.py") for n in names))
            self.assertFalse(any("/out/" in n for n in names))
            self.assertFalse(any("rcas.spv" in n for n in names))
            self.assertFalse(any("xbox" in n or "switch" in n or "gesturetop.json" in n for n in names))

            # 6. Re-running patch_source is idempotent
            sbr.patch_source(
                source_dir=src_dir,
                upstream_tag="0.70-linux.12",
                upstream_commit=sbr.DEFAULT_PINNED_COMMIT,
                build_version="0.70-linux.12-lindeck.1",
                out_meta_dir=meta_dir,
                pack_source=False,
                mod_date="2026-04-01",
            )
            sharun_again = (src_dir / "packaging" / "appimage-sharun.sh").read_text(encoding="utf-8")
            self.assertEqual(sharun_again.count("export RECOMPLAUNCHER=1"), 1)

    def test_patch_source_fails_closed_if_upstream_markers_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src_dir = root / "bad_src"
            _create_fake_upstream_checkout(src_dir)
            (src_dir / "packaging" / "appimage-sharun.sh").write_text(
                "#!/usr/bin/env bash\necho refactored\n", encoding="utf-8"
            )
            with self.assertRaises(ValueError):
                sbr.patch_source(
                    source_dir=src_dir,
                    upstream_tag="0.70-linux.12",
                    upstream_commit=sbr.DEFAULT_PINNED_COMMIT,
                    build_version="0.70-linux.12-lindeck.1",
                    out_meta_dir=root / "meta",
                )

    def test_audit_accepts_clean_and_rejects_every_forbidden_and_missing_required(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            appimage = root / "Bloodborne-bbport-x86_64.AppImage"
            _make_fake_elf64_appimage(appimage, payload_size=4096)

            clean_dir = root / "clean_appdir"
            _create_clean_extracted_appdir(clean_dir)
            summary_out = root / "licenses.md"

            report = sbr.audit_appimage(
                appimage,
                clean_dir,
                min_bytes=64,
                max_bytes=16384,
                out_licenses_summary=summary_out,
            )
            self.assertTrue(report["passed"], report)
            self.assertEqual(report["forbidden_hits"], [])
            self.assertTrue(summary_out.is_file())
            self.assertIn("LICENSE-FSR4-v07.txt", summary_out.read_text(encoding="utf-8"))

            # CLI exit code 0 for clean AppDir
            buf = io.StringIO()
            with mock.patch.object(sys, "stdout", buf):
                rc = sbr.main(
                    [
                        "audit",
                        "--appimage",
                        str(appimage),
                        "--extracted-dir",
                        str(clean_dir),
                        "--min-bytes",
                        "64",
                    ]
                )
            self.assertEqual(rc, 0)

            # Every single forbidden pattern must fail hard
            forbidden_cases = [
                "share/bbport/dlss/libnvidia-ngx-dlss.so.310.9.1",
                "share/bbport/dlss/libnvidia-ngx-dlssg.so.310.9.1",
                "share/bbport/dlss/libnvidia-ngx.so.1",
                "share/bbport/dlss/libbbport_dlss.so",
                "lib/libnvsdk_ngx.a",
                "share/bbport/nvngx_dlss.dll",
                "share/bbport/nvngx_dlssd.dll",
                "share/bbport/_nvngx.dll",
                "share/bbport/dlss/NVIDIA-DLSS-LICENSE.txt",
                "share/bbport/dlss/custom-dlss-license.txt",
                "share/bbport/assets/menu_prompts/xbox/a.png",
                "share/bbport/assets/menu_prompts/switch/a.png",
                "share/bbport/assets/menu_prompts/gesturetop.json",
                "share/bbport/tools/fsr4cap/amdxcffx64.dll",
            ]
            for idx, bad_rel in enumerate(forbidden_cases):
                bad_dir = root / f"bad_forbidden_{idx}"
                _create_clean_extracted_appdir(bad_dir)
                bad_file = bad_dir / Path(bad_rel)
                bad_file.parent.mkdir(parents=True, exist_ok=True)
                bad_file.write_bytes(b"forbidden")

                rep = sbr.audit_appimage(appimage, bad_dir, min_bytes=64, max_bytes=16384)
                self.assertFalse(rep["passed"], f"Expected audit failure for {bad_rel}")
                self.assertTrue(
                    len(rep["forbidden_hits"]) >= 1,
                    f"Expected forbidden_hits entry for {bad_rel}",
                )

                # CLI must return non-zero
                with mock.patch.object(sys, "stdout", io.StringIO()), mock.patch.object(
                    sys, "stderr", io.StringIO()
                ):
                    bad_rc = sbr.main(
                        [
                            "audit",
                            "--appimage",
                            str(appimage),
                            "--extracted-dir",
                            str(bad_dir),
                            "--min-bytes",
                            "64",
                        ]
                    )
                self.assertEqual(bad_rc, 1, f"Expected CLI exit 1 for {bad_rel}")

            # Missing RECOMPLAUNCHER=1 (or commented out) must fail
            for idx, script_body in enumerate(
                (
                    "#!/bin/sh\nexport BB_PREBUILT=1\n",
                    "#!/bin/sh\n# export RECOMPLAUNCHER=1\n",
                )
            ):
                ep_dir = root / f"bad_ep_{idx}"
                _create_clean_extracted_appdir(ep_dir)
                (ep_dir / "bin" / "bloodborne").write_text(script_body, encoding="utf-8")
                rep = sbr.audit_appimage(appimage, ep_dir, min_bytes=64, max_bytes=16384)
                self.assertFalse(rep["passed"])
                self.assertFalse(rep["required_checks"]["bin/bloodborne:RECOMPLAUNCHER=1"]["ok"])

            # Missing LICENSE, NOTICE, or LICENSE-FSR4-v07.txt must fail
            for missing_rel in (
                "share/bbport/LICENSE",
                "share/bbport/NOTICE",
                "share/bbport/fsr4_shaders/LICENSE-FSR4-v07.txt",
            ):
                m_dir = root / f"missing_{missing_rel.replace('/', '_')}"
                _create_clean_extracted_appdir(m_dir)
                (m_dir / Path(missing_rel)).unlink()
                rep = sbr.audit_appimage(appimage, m_dir, min_bytes=64, max_bytes=16384)
                self.assertFalse(rep["passed"], f"Expected failure when missing {missing_rel}")
                self.assertFalse(rep["required_checks"][missing_rel]["ok"])

            # Unmodified NOTICE missing LINDECK_NOTICE_MARKER (GPLv3 §5(a)) must fail
            unmodified_notice_dir = root / "unmodified_notice"
            _create_clean_extracted_appdir(unmodified_notice_dir)
            (unmodified_notice_dir / "share" / "bbport" / "NOTICE").write_text(
                "Plain upstream NOTICE without LinDeck modification notice.\n",
                encoding="utf-8",
            )
            rep_notice = sbr.audit_appimage(
                appimage, unmodified_notice_dir, min_bytes=64, max_bytes=16384
            )
            self.assertFalse(rep_notice["passed"])
            self.assertFalse(
                rep_notice["required_checks"]["share/bbport/NOTICE:LINDECK_NOTICE_MARKER"]["ok"]
            )
            with mock.patch.object(sys, "stdout", io.StringIO()), mock.patch.object(
                sys, "stderr", io.StringIO()
            ):
                notice_rc = sbr.main(
                    [
                        "audit",
                        "--appimage",
                        str(appimage),
                        "--extracted-dir",
                        str(unmodified_notice_dir),
                        "--min-bytes",
                        "64",
                    ]
                )
            self.assertEqual(notice_rc, 1)

            # Invalid ELF header (ARM64 e_machine=183) must raise ValueError
            bad_elf = root / "arm64.AppImage"
            _make_fake_elf64_appimage(bad_elf, payload_size=4096, e_machine=183)
            with self.assertRaises(ValueError):
                sbr.audit_appimage(bad_elf, clean_dir, min_bytes=64, max_bytes=16384)

    def test_sign_enforces_key_chunks_manifest_ed25519_tamper_and_sequence(self) -> None:
        _seed, seed_b64, pem_str, pub_hex = _generate_test_ed25519_keypair()
        _seed2, _seed2_b64, _pem2, wrong_pub_hex = _generate_test_ed25519_keypair()

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            appimage = root / "Bloodborne-bbport-x86_64.AppImage"
            raw_appimage = _make_fake_elf64_appimage(appimage, payload_size=5500)
            expected_appimage_sha = hashlib.sha256(raw_appimage).hexdigest()

            meta_dir = root / "meta"
            _populate_meta_dir(meta_dir, "0.70-linux.12-lindeck.1")

            # 1. Missing LINDECK_RUNTIME_SIGNING_KEY fails hard (no unsigned downgrade!)
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": ""}, clear=False):
                with self.assertRaises(sbr.SigningKeyError):
                    sbr.sign_release(
                        appimage_path=appimage,
                        meta_dir=meta_dir,
                        output_dir=root / "out-nokey",
                        chunk_bytes=2048,
                        min_bytes=64,
                        max_bytes=16384,
                    )

            # 2. Wrong expected_pubkey_hex fails hard
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                with self.assertRaises(sbr.SigningKeyError):
                    sbr.sign_release(
                        appimage_path=appimage,
                        meta_dir=meta_dir,
                        output_dir=root / "out-wrongpub",
                        chunk_bytes=2048,
                        min_bytes=64,
                        max_bytes=16384,
                        expected_pubkey_hex=wrong_pub_hex,
                    )

            # 3. Valid signing with base64 seed + monotonic auto sequence from signed previous manifest
            prev_manifest_path = root / "prev-manifest.json"
            _write_signed_manifest(
                prev_manifest_path,
                _seed,
                build_version="0.70-linux.11-lindeck.1",
                upstream_tag="0.70-linux.11",
                release_sequence=4,
            )

            out_dir = root / "dist-bloodborne"
            fixed_now = datetime(2026, 4, 15, 12, 0, 0, tzinfo=timezone.utc)
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                manifest = sbr.sign_release(
                    appimage_path=appimage,
                    meta_dir=meta_dir,
                    output_dir=out_dir,
                    upstream_tag="0.70-linux.12",
                    upstream_commit=sbr.DEFAULT_PINNED_COMMIT,
                    build_version="0.70-linux.12-lindeck.1",
                    key_id=sbr.DEFAULT_KEY_ID,
                    release_sequence=0,
                    expiry_days=180,
                    chunk_bytes=2048,
                    min_bytes=64,
                    max_bytes=16384,
                    previous_manifest_file=prev_manifest_path,
                    expected_pubkey_hex=pub_hex,
                    now_utc=fixed_now,
                )

            # Exact schema verification
            self.assertEqual(manifest["schema_version"], 1)
            self.assertEqual(manifest["runtime_id"], "bloodborne")
            self.assertEqual(manifest["provider"], "lindeck-nodlss")
            self.assertEqual(manifest["license"], "GPL-3.0-or-later")
            self.assertEqual(manifest["key_id"], "lindeck-runtime-2026-01")
            self.assertEqual(manifest["release_sequence"], 5)  # prev 4 + 1
            self.assertEqual(manifest["published_at"], "2026-04-15T12:00:00Z")
            self.assertEqual(manifest["expires_at"], "2026-10-12T12:00:00Z")
            self.assertEqual(manifest["size"], len(raw_appimage))
            self.assertEqual(manifest["sha256"], expected_appimage_sha)
            self.assertEqual(
                manifest["asset_name"],
                "Bloodborne-bbport-0.70-linux.12-lindeck.1-x86_64.AppImage",
            )
            self.assertEqual(len(manifest["chunks"]), 3)  # 2048 + 2048 + 1404 = 5500

            # Reassemble chunks byte-identically
            reassembled = bytearray()
            for idx, ch in enumerate(manifest["chunks"]):
                self.assertEqual(
                    ch["name"],
                    f"Bloodborne-bbport-0.70-linux.12-lindeck.1-x86_64.AppImage.part{idx:02d}",
                )
                self.assertLessEqual(ch["size"], 2048)
                pdata = (out_dir / ch["name"]).read_bytes()
                self.assertEqual(len(pdata), ch["size"])
                self.assertEqual(hashlib.sha256(pdata).hexdigest(), ch["sha256"])
                reassembled.extend(pdata)
            self.assertEqual(bytes(reassembled), raw_appimage)

            # Deterministic UTF-8 without BOM & raw 64-byte Ed25519 signature
            manifest_raw = (out_dir / sbr.MANIFEST_FILENAME).read_bytes()
            sig_raw = (out_dir / sbr.MANIFEST_SIG_FILENAME).read_bytes()
            self.assertFalse(manifest_raw.startswith(b"\xef\xbb\xbf"))
            self.assertNotIn(b"\r\n", manifest_raw)
            self.assertEqual(len(sig_raw), 64)
            sbr.verify_ed25519_signature(manifest_raw, sig_raw, pub_hex)
            sbr.verify_signed_bundle(out_dir, expected_pubkey_hex=pub_hex)

            # 1-bit flip tamper detection on manifest AND on signature
            flipped_manifest = bytearray(manifest_raw)
            flipped_manifest[10] ^= 0x01
            with self.assertRaises(ValueError):
                sbr.verify_ed25519_signature(bytes(flipped_manifest), sig_raw, pub_hex)

            flipped_sig = bytearray(sig_raw)
            flipped_sig[0] ^= 0x01
            with self.assertRaises(ValueError):
                sbr.verify_ed25519_signature(manifest_raw, bytes(flipped_sig), pub_hex)

            # Verify BLOODBORNE_SHA256SUMS.txt matches every listed asset on disk
            sums_text = (out_dir / sbr.SUMS_FILENAME).read_text(encoding="utf-8")
            self.assertNotIn("\r\n", sums_text)
            self.assertIn(f"# full-appimage: {expected_appimage_sha}", sums_text)
            for line in sums_text.splitlines():
                if not line or line.startswith("#"):
                    continue
                digest, fname = line.split("  ", 1)
                self.assertEqual(
                    hashlib.sha256((out_dir / fname).read_bytes()).hexdigest(),
                    digest,
                )

            # Non-monotonic explicit release_sequence rejected
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": pem_str}, clear=False):
                with self.assertRaises(ValueError):
                    sbr.sign_release(
                        appimage_path=appimage,
                        meta_dir=meta_dir,
                        output_dir=root / "out-nonmono",
                        release_sequence=4,
                        chunk_bytes=2048,
                        min_bytes=64,
                        max_bytes=16384,
                        previous_manifest_file=prev_manifest_path,
                    )

            # PEM key also signs cleanly & oversized source archive gets chunked
            big_src = meta_dir / sbr.make_source_archive_name("0.70-linux.12-lindeck.1")
            big_src.write_bytes(b"X" * 4500)
            out_pem = root / "dist-pem"
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": pem_str}, clear=False):
                sbr.sign_release(
                    appimage_path=appimage,
                    meta_dir=meta_dir,
                    output_dir=out_pem,
                    release_sequence=5,
                    chunk_bytes=2048,
                    min_bytes=64,
                    max_bytes=16384,
                    expected_pubkey_hex=pub_hex,
                )
            self.assertTrue(
                (out_pem / "bbport-lindeck-0.70-linux.12-lindeck.1-source.tar.xz.part00").is_file()
            )
            self.assertTrue(
                (out_pem / "bbport-lindeck-0.70-linux.12-lindeck.1-source.tar.xz.part02").is_file()
            )
            sbr.verify_signed_bundle(out_pem, expected_pubkey_hex=pub_hex)

    def test_publish_retention_keeps_two_builds_prunes_third_and_guards_gitcode_latest(self) -> None:
        # 1. Pure retention selector tests
        existing = [
            "Bloodborne-bbport-0.70-linux.9-lindeck.1-x86_64.AppImage.part00",
            "Bloodborne-bbport-0.70-linux.9-lindeck.1-x86_64.AppImage.part01",
            "bbport-lindeck-0.70-linux.9-lindeck.1-source.tar.xz",
            "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00",
            "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part01",
            "bbport-lindeck-0.70-linux.11-lindeck.1-source.tar.xz",
            "Bloodborne-bbport-0.70-linux.12-lindeck.1-x86_64.AppImage.part00",
            "bloodborne-runtime.json",
            "bloodborne-runtime.json.sig",
            "README.md",
        ]
        target = {
            "Bloodborne-bbport-0.70-linux.12-lindeck.1-x86_64.AppImage.part00",
            "bloodborne-runtime.json",
            "bloodborne-runtime.json.sig",
        }
        pruned = sbr.select_stale_assets_to_prune(
            existing,
            current_build_version="0.70-linux.12-lindeck.1",
            target_names=target,
            retain_builds=2,
        )
        # Keep .12 (current) AND .11 (previous); prune ONLY .9 (3rd oldest); never touch README.md
        self.assertEqual(
            set(pruned),
            {
                "Bloodborne-bbport-0.70-linux.9-lindeck.1-x86_64.AppImage.part00",
                "Bloodborne-bbport-0.70-linux.9-lindeck.1-x86_64.AppImage.part01",
                "bbport-lindeck-0.70-linux.9-lindeck.1-source.tar.xz",
            },
        )

        # With only 2 versions total, NOTHING is pruned
        pruned_two = sbr.select_stale_assets_to_prune(
            [
                "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00",
                "Bloodborne-bbport-0.70-linux.12-lindeck.1-x86_64.AppImage.part00",
            ],
            current_build_version="0.70-linux.12-lindeck.1",
            target_names={"Bloodborne-bbport-0.70-linux.12-lindeck.1-x86_64.AppImage.part00"},
            retain_builds=2,
        )
        self.assertEqual(pruned_two, [])

        # 2. Full dual-host publish ordering, signature gate, .retained-assets exclusion & /releases/latest guard
        _seed, seed_b64, _pem, pub_hex = _generate_test_ed25519_keypair()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            appimage = root / "Bloodborne-bbport-x86_64.AppImage"
            _make_fake_elf64_appimage(appimage, payload_size=3000)
            meta_dir = root / "meta"
            _populate_meta_dir(meta_dir, "0.70-linux.12-lindeck.1")
            out_dir = root / "dist"

            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                sbr.sign_release(
                    appimage_path=appimage,
                    meta_dir=meta_dir,
                    output_dir=out_dir,
                    build_version="0.70-linux.12-lindeck.1",
                    release_sequence=3,
                    chunk_bytes=2048,
                    min_bytes=64,
                    max_bytes=16384,
                    expected_pubkey_hex=pub_hex,
                )

            existing_gitcode_atts = [
                {"id": 1, "file_name": "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00"},
                {"id": 2, "file_name": "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00"},
                {"id": 3, "file_name": "bloodborne-runtime.json"},
                {"id": 4, "file_name": "bloodborne-runtime.json.sig"},
            ]
            gc_events: list[tuple[str, str]] = []
            gh_commands: list[list[str]] = []

            def fake_gh_run(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
                gh_commands.append(cmd)
                if cmd[:3] == ["gh", "release", "view"]:
                    return subprocess.CompletedProcess(
                        cmd,
                        0,
                        stdout=json.dumps(
                            {
                                "assets": [
                                    {"name": "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00"},
                                    {"name": "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00"},
                                    {"name": "bloodborne-runtime.json"},
                                    {"name": "bloodborne-runtime.json.sig"},
                                ]
                            }
                        ),
                        stderr="",
                    )
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with (
                mock.patch.dict(os.environ, {"GITCODE_TOKEN": "fake-tok"}, clear=False),
                mock.patch.object(sbr, "ensure_gitcode_prerelease", return_value={"id": 99}),
                mock.patch.object(sbr, "list_gitcode_attachments", return_value=existing_gitcode_atts),
                mock.patch.object(
                    sbr,
                    "delete_gitcode_attachment",
                    side_effect=lambda _r, _t, _id, name, _tok: gc_events.append(("delete", name)),
                ),
                mock.patch.object(
                    sbr,
                    "upload_gitcode_asset",
                    side_effect=lambda _r, _t, p, _tok: gc_events.append(("upload", p.name)),
                ),
                mock.patch.object(
                    sbr,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: gc_events.append(("restore_latest", repo)),
                ),
                mock.patch.object(sbr.time, "sleep"),
                mock.patch.object(sbr.subprocess, "run", side_effect=fake_gh_run),
            ):
                sbr.publish_release(
                    output_dir=out_dir,
                    tag="bloodborne-runtime",
                    github_repo="Hukerr/lindeck",
                    gitcode_repo="alltogether/lindeck",
                    publish_github=True,
                    publish_gitcode=True,
                    target_sha="deadbeef",
                    expected_pubkey_hex=pub_hex,
                )

            # GitCode checks: sig + manifest uploaded strictly LAST, .retained-assets.json NEVER uploaded
            gc_uploads = [name for kind, name in gc_events if kind == "upload"]
            self.assertNotIn(sbr.RETAINED_ASSETS_META_FILENAME, gc_uploads)
            self.assertEqual(
                gc_uploads[-2:],
                [sbr.MANIFEST_SIG_FILENAME, sbr.MANIFEST_FILENAME],
            )
            manifest_idx = gc_events.index(("upload", sbr.MANIFEST_FILENAME))
            # 3rd-oldest (.10) pruned AFTER manifest upload; 2nd-newest (.11) RETAINED!
            self.assertIn(
                ("delete", "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00"),
                gc_events,
            )
            self.assertGreater(
                gc_events.index(
                    ("delete", "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00")
                ),
                manifest_idx,
            )
            self.assertNotIn(
                ("delete", "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00"),
                gc_events,
            )
            self.assertEqual(gc_events[-1], ("restore_latest", "alltogether/lindeck"))

            # GitHub checks: 2 upload waves (chunks+docs first, sig+manifest last), prune .10 only
            gh_uploads = [c for c in gh_commands if c[:3] == ["gh", "release", "upload"]]
            self.assertEqual(len(gh_uploads), 2)
            self.assertFalse(any(sbr.MANIFEST_FILENAME in a for a in gh_uploads[0]))
            self.assertFalse(any(sbr.RETAINED_ASSETS_META_FILENAME in a for a in gh_uploads[0]))
            self.assertTrue(any(sbr.MANIFEST_SIG_FILENAME in a for a in gh_uploads[1]))
            self.assertTrue(any(sbr.MANIFEST_FILENAME in a for a in gh_uploads[1]))
            gh_deletes = [c for c in gh_commands if c[:3] == ["gh", "release", "delete-asset"]]
            self.assertEqual(len(gh_deletes), 1)
            self.assertIn(
                "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00",
                gh_deletes[0],
            )

            # 3. GitCode /releases/latest restoration still fires on mid-flight upload failure
            err_events: list[tuple[str, str]] = []
            with (
                mock.patch.dict(os.environ, {"GITCODE_TOKEN": "fake-tok"}, clear=False),
                mock.patch.object(sbr, "ensure_gitcode_prerelease", return_value={"id": 99}),
                mock.patch.object(sbr, "list_gitcode_attachments", return_value=[]),
                mock.patch.object(sbr, "upload_gitcode_asset", side_effect=RuntimeError("boom")),
                mock.patch.object(
                    sbr,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: err_events.append(("restore_latest", repo)),
                ),
                mock.patch.object(sbr.time, "sleep"),
            ):
                with self.assertRaises(RuntimeError):
                    sbr.publish_release(
                        output_dir=out_dir,
                        publish_gitcode=True,
                        publish_github=False,
                        expected_pubkey_hex=pub_hex,
                    )
            self.assertEqual(err_events, [("restore_latest", "alltogether/lindeck")])

            # 4. Tampered manifest refuses to upload a single byte
            tampered_path = out_dir / sbr.MANIFEST_FILENAME
            tampered_path.write_bytes(tampered_path.read_bytes() + b" ")
            with mock.patch.object(sbr, "sync_to_github") as m_gh, mock.patch.object(
                sbr, "sync_to_gitcode"
            ) as m_gc:
                with self.assertRaises(ValueError):
                    sbr.publish_release(
                        output_dir=out_dir,
                        publish_github=True,
                        publish_gitcode=True,
                        expected_pubkey_hex=pub_hex,
                    )
                m_gh.assert_not_called()
                m_gc.assert_not_called()

    def test_restore_gitcode_latest_semver_release_pins_highest_stable(self) -> None:
        patched: list[tuple[str, dict]] = []

        def fake_req(method: str, url: str, _token: str, payload: dict | None = None) -> tuple[int, str]:
            if method == "GET" and url.endswith("/releases/latest"):
                return 200, json.dumps({"tag_name": "bloodborne-runtime"})
            if method == "GET" and "/releases?per_page=100" in url:
                return 200, json.dumps(
                    [
                        {"tag_name": "bloodborne-runtime", "prerelease": True},
                        {"tag_name": "v0.9.8", "prerelease": False, "name": "LinDeck v0.9.8", "body": "a"},
                        {"tag_name": "v0.9.9", "prerelease": False, "name": "LinDeck v0.9.9", "body": "b"},
                        {"tag_name": "v1.0.0-rc1", "prerelease": False},
                    ]
                )
            if method == "PATCH":
                patched.append((url, payload or {}))
                return 200, "{}"
            raise AssertionError(f"Unexpected request: {method} {url}")

        with mock.patch.object(sbr, "gitcode_api_request", side_effect=fake_req):
            sbr.restore_gitcode_latest_semver_release("alltogether/lindeck", "tok")

        self.assertEqual(len(patched), 1)
        self.assertTrue(patched[0][0].endswith("/releases/v0.9.9"))
        self.assertIs(patched[0][1]["prerelease"], False)

    def test_compare_build_versions_natural_ordering(self) -> None:
        ordered = [
            "0.70-linux.9-lindeck.1",
            "0.70-linux.12-lindeck.1",
            "0.70-linux.12-lindeck.2",
            "0.70-linux.12-lindeck.10",
            "0.70-linux.13-lindeck.1",
        ]
        for i, a in enumerate(ordered):
            self.assertEqual(sbr.compare_build_versions(a, a), 0)
            for j, b in enumerate(ordered):
                expected = -1 if i < j else (1 if i > j else 0)
                self.assertEqual(
                    sbr.compare_build_versions(a, b),
                    expected,
                    f"compare_build_versions({a!r}, {b!r}) != {expected}",
                )

    def test_fetch_previous_manifest_verifies_https_sig_and_fails_closed(self) -> None:
        seed, _seed_b64, _pem, pub_hex = _generate_test_ed25519_keypair()
        _seed2, _seed2_b64, _pem2, wrong_pub_hex = _generate_test_ed25519_keypair()
        base_url = "https://github.com/Hukerr/lindeck/releases/download/bloodborne-runtime/bloodborne-runtime.json"
        sig_url = f"{base_url}.sig"

        with tempfile.TemporaryDirectory() as tmp:
            m_path = Path(tmp) / "live.json"
            _manifest, m_bytes, s_bytes = _write_signed_manifest(
                m_path,
                seed,
                build_version="0.70-linux.13-lindeck.1",
                upstream_tag="0.70-linux.13",
                release_sequence=7,
            )

            class _FakeResp:
                def __init__(self, payload: bytes) -> None:
                    self._payload = payload

                def read(self) -> bytes:
                    return self._payload

                def __enter__(self) -> _FakeResp:
                    return self

                def __exit__(self, *_exc: object) -> None:
                    return None

            # 1. Valid HTTPS manifest + sibling .sig verifies cleanly
            def fake_ok(req: object, timeout: int = 25) -> _FakeResp:
                url = getattr(req, "full_url", str(req))
                if url == base_url:
                    return _FakeResp(m_bytes)
                if url == sig_url:
                    return _FakeResp(s_bytes)
                raise AssertionError(f"Unexpected URL: {url}")

            with mock.patch.object(sbr.urllib.request, "urlopen", side_effect=fake_ok):
                fetched = sbr.fetch_previous_manifest(
                    previous_manifest_urls=[base_url],
                    expected_pubkey_hex=pub_hex,
                )
            self.assertIsNotNone(fetched)
            self.assertEqual(fetched["build_version"], "0.70-linux.13-lindeck.1")
            self.assertEqual(fetched["release_sequence"], 7)

            # 2. Wrong public key fails closed
            with mock.patch.object(sbr.urllib.request, "urlopen", side_effect=fake_ok):
                with self.assertRaises(ValueError):
                    sbr.fetch_previous_manifest(
                        previous_manifest_urls=[base_url],
                        expected_pubkey_hex=wrong_pub_hex,
                    )

            # 3. Manifest HTTP 404 returns None cleanly (initial release)
            def fake_404(req: object, timeout: int = 25) -> _FakeResp:
                url = getattr(req, "full_url", str(req))
                raise urllib.error.HTTPError(url, 404, "Not Found", {}, None)

            with mock.patch.object(sbr.urllib.request, "urlopen", side_effect=fake_404):
                self.assertIsNone(
                    sbr.fetch_previous_manifest(
                        previous_manifest_urls=[base_url],
                        expected_pubkey_hex=pub_hex,
                    )
                )

            # 4. Manifest 200 + missing sibling .sig (HTTP 404) FAILS CLOSED
            def fake_missing_sig(req: object, timeout: int = 25) -> _FakeResp:
                url = getattr(req, "full_url", str(req))
                if url == base_url:
                    return _FakeResp(m_bytes)
                raise urllib.error.HTTPError(url, 404, "Not Found", {}, None)

            with mock.patch.object(sbr.urllib.request, "urlopen", side_effect=fake_missing_sig):
                with self.assertRaises(ValueError):
                    sbr.fetch_previous_manifest(
                        previous_manifest_urls=[base_url],
                        expected_pubkey_hex=pub_hex,
                    )

            # 5. Tampered manifest bytes or UTF-8 BOM FAILS CLOSED
            tampered_bytes = m_bytes.replace(b"0.70-linux.13-lindeck.1", b"0.70-linux.12-lindeck.1")
            for bad_payload in (tampered_bytes, b"\xef\xbb\xbf" + m_bytes):
                def fake_bad(req: object, timeout: int = 25, _p: bytes = bad_payload) -> _FakeResp:
                    url = getattr(req, "full_url", str(req))
                    return _FakeResp(_p if url == base_url else s_bytes)

                with mock.patch.object(sbr.urllib.request, "urlopen", side_effect=fake_bad):
                    with self.assertRaises(ValueError):
                        sbr.fetch_previous_manifest(
                            previous_manifest_urls=[base_url],
                            expected_pubkey_hex=pub_hex,
                        )

            # 6. Non-404 HTTP error fails closed with RuntimeError
            def fake_500(req: object, timeout: int = 25) -> _FakeResp:
                url = getattr(req, "full_url", str(req))
                raise urllib.error.HTTPError(url, 500, "Server Error", {}, None)

            with mock.patch.object(sbr.urllib.request, "urlopen", side_effect=fake_500):
                with self.assertRaises(RuntimeError):
                    sbr.fetch_previous_manifest(
                        previous_manifest_urls=[base_url],
                        expected_pubkey_hex=pub_hex,
                    )

            # 7. Non-HTTPS URL rejected
            with self.assertRaises(ValueError):
                sbr.fetch_previous_manifest(
                    previous_manifest_urls=["http://example.com/bloodborne-runtime.json"],
                    expected_pubkey_hex=pub_hex,
                )

    def test_check_plan_schedule_and_workflow_dispatch_anti_downgrade(self) -> None:
        seed, _seed_b64, _pem, pub_hex = _generate_test_ed25519_keypair()
        fixed_now = datetime(2026, 6, 1, 0, 0, 0, tzinfo=timezone.utc)
        fresh_exp = sbr.format_rfc3339_utc(fixed_now + timedelta(days=90))
        expiring_exp = sbr.format_rfc3339_utc(fixed_now + timedelta(days=15))

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # 1. schedule: live == target (0.70-linux.12-lindeck.1) fresh -> skip_fresh
            m_same_fresh = root / "same_fresh.json"
            _write_signed_manifest(
                m_same_fresh,
                seed,
                build_version="0.70-linux.12-lindeck.1",
                release_sequence=3,
                expires_at=fresh_exp,
            )
            plan = sbr.compute_sync_plan(
                event_name="schedule",
                target_build_version="0.70-linux.12-lindeck.1",
                live_manifest_file=m_same_fresh,
                expected_pubkey_hex=pub_hex,
                now_utc=fixed_now,
            )
            self.assertEqual(plan["action"], "skip_fresh")
            self.assertFalse(plan["built"])
            self.assertFalse(plan["renew_only"])

            # 2. schedule: live == target expiring in 15 days -> renew (NO rebuild!)
            m_same_exp = root / "same_exp.json"
            _write_signed_manifest(
                m_same_exp,
                seed,
                build_version="0.70-linux.12-lindeck.1",
                release_sequence=3,
                expires_at=expiring_exp,
            )
            plan = sbr.compute_sync_plan(
                event_name="schedule",
                target_build_version="0.70-linux.12-lindeck.1",
                live_manifest_file=m_same_exp,
                expected_pubkey_hex=pub_hex,
                now_utc=fixed_now,
            )
            self.assertEqual(plan["action"], "renew")
            self.assertFalse(plan["built"])
            self.assertTrue(plan["renew_only"])

            # 3. schedule: live newer (0.70-linux.12-lindeck.2 AND 0.70-linux.13-lindeck.1) fresh -> skip_live_newer (NO downgrade!)
            for newer_ver, newer_tag in (
                ("0.70-linux.12-lindeck.2", "0.70-linux.12"),
                ("0.70-linux.13-lindeck.1", "0.70-linux.13"),
            ):
                m_newer = root / f"newer_{newer_ver}.json"
                _write_signed_manifest(
                    m_newer,
                    seed,
                    build_version=newer_ver,
                    upstream_tag=newer_tag,
                    release_sequence=8,
                    expires_at=fresh_exp,
                )
                plan = sbr.compute_sync_plan(
                    event_name="schedule",
                    target_build_version="0.70-linux.12-lindeck.1",
                    live_manifest_file=m_newer,
                    expected_pubkey_hex=pub_hex,
                    now_utc=fixed_now,
                )
                self.assertEqual(plan["action"], "skip_live_newer")
                self.assertFalse(plan["built"])
                self.assertFalse(plan["renew_only"])
                self.assertEqual(plan["live_build_version"], newer_ver)

            # 4. schedule: live newer (0.70-linux.13-lindeck.1) expiring in 15 days -> renew (NO downgrade!)
            m_newer_exp = root / "newer_exp.json"
            _write_signed_manifest(
                m_newer_exp,
                seed,
                build_version="0.70-linux.13-lindeck.1",
                upstream_tag="0.70-linux.13",
                release_sequence=9,
                expires_at=expiring_exp,
            )
            gh_out = root / "gh_output.txt"
            with mock.patch.object(sys, "stdout", io.StringIO()) as out_buf:
                rc = sbr.main(
                    [
                        "check-plan",
                        "--event-name",
                        "schedule",
                        "--target-build-version",
                        "0.70-linux.12-lindeck.1",
                        "--live-manifest-file",
                        str(m_newer_exp),
                        "--expected-pubkey-hex",
                        pub_hex,
                        "--now-utc",
                        sbr.format_rfc3339_utc(fixed_now),
                        "--github-output",
                        str(gh_out),
                    ]
                )
            self.assertEqual(rc, 0)
            cli_plan = json.loads(out_buf.getvalue())
            self.assertEqual(cli_plan["action"], "renew")
            self.assertFalse(cli_plan["built"])
            self.assertTrue(cli_plan["renew_only"])
            self.assertEqual(cli_plan["live_build_version"], "0.70-linux.13-lindeck.1")
            gh_raw = gh_out.read_bytes()
            self.assertNotIn(b"\r\n", gh_raw)
            gh_text = gh_raw.decode("utf-8")
            self.assertIn("action=renew\n", gh_text)
            self.assertIn("built=false\n", gh_text)
            self.assertIn("renew_only=true\n", gh_text)
            self.assertIn("live_build_version=0.70-linux.13-lindeck.1\n", gh_text)
            self.assertIn("live_release_sequence=9\n", gh_text)

            # 5. schedule: live older (0.70-linux.11-lindeck.1) -> build upgrade
            m_older = root / "older.json"
            _write_signed_manifest(
                m_older,
                seed,
                build_version="0.70-linux.11-lindeck.1",
                upstream_tag="0.70-linux.11",
                release_sequence=2,
                expires_at=fresh_exp,
            )
            plan = sbr.compute_sync_plan(
                event_name="schedule",
                target_build_version="0.70-linux.12-lindeck.1",
                live_manifest_file=m_older,
                expected_pubkey_hex=pub_hex,
                now_utc=fixed_now,
            )
            self.assertEqual(plan["action"], "build")
            self.assertTrue(plan["built"])
            self.assertFalse(plan["renew_only"])

            # 6. schedule: missing live manifest (404) -> build initial release
            plan = sbr.compute_sync_plan(
                event_name="schedule",
                target_build_version="0.70-linux.12-lindeck.1",
                live_manifest_file=root / "does-not-exist.json",
                expected_pubkey_hex=pub_hex,
                now_utc=fixed_now,
            )
            self.assertEqual(plan["action"], "build")
            self.assertTrue(plan["built"])
            self.assertFalse(plan["renew_only"])
            self.assertEqual(plan["live_build_version"], "")
            self.assertEqual(plan["live_release_sequence"], 0)

            # 7. Tampered live manifest or missing .sig FAILS CLOSED
            m_tampered = root / "tampered.json"
            _write_signed_manifest(
                m_tampered,
                seed,
                build_version="0.70-linux.13-lindeck.1",
                expires_at=fresh_exp,
            )
            m_tampered.write_bytes(m_tampered.read_bytes() + b" ")
            with self.assertRaises(ValueError):
                sbr.compute_sync_plan(
                    event_name="schedule",
                    target_build_version="0.70-linux.12-lindeck.1",
                    live_manifest_file=m_tampered,
                    expected_pubkey_hex=pub_hex,
                    now_utc=fixed_now,
                )

            m_unsigned = root / "unsigned.json"
            _write_signed_manifest(
                m_unsigned,
                seed,
                build_version="0.70-linux.13-lindeck.1",
                expires_at=fresh_exp,
                write_sig=False,
            )
            with self.assertRaises(FileNotFoundError):
                sbr.compute_sync_plan(
                    event_name="schedule",
                    target_build_version="0.70-linux.12-lindeck.1",
                    live_manifest_file=m_unsigned,
                    expected_pubkey_hex=pub_hex,
                    now_utc=fixed_now,
                )

            # 8. allow_downgrade=True rejected on schedule
            with self.assertRaises(ValueError):
                sbr.compute_sync_plan(
                    event_name="schedule",
                    target_build_version="0.70-linux.12-lindeck.1",
                    live_manifest_file=m_newer_exp,
                    expected_pubkey_hex=pub_hex,
                    allow_downgrade=True,
                    now_utc=fixed_now,
                )

            # 9. workflow_dispatch: downgrade rejected unless allow_downgrade=True
            with self.assertRaises(ValueError):
                sbr.compute_sync_plan(
                    event_name="workflow_dispatch",
                    mode="auto",
                    target_build_version="0.70-linux.12-lindeck.1",
                    live_manifest_file=m_newer_exp,
                    expected_pubkey_hex=pub_hex,
                    allow_downgrade=False,
                    now_utc=fixed_now,
                )

            dg_plan = sbr.compute_sync_plan(
                event_name="workflow_dispatch",
                mode="auto",
                target_build_version="0.70-linux.12-lindeck.1",
                live_manifest_file=m_newer_exp,
                expected_pubkey_hex=pub_hex,
                allow_downgrade=True,
                now_utc=fixed_now,
            )
            self.assertEqual(dg_plan["action"], "build_downgrade")
            self.assertTrue(dg_plan["built"])
            self.assertFalse(dg_plan["renew_only"])

            # 10. workflow_dispatch mode=renew_manifest works even when target < live, fails on 404
            renew_plan = sbr.compute_sync_plan(
                event_name="workflow_dispatch",
                mode="renew_manifest",
                target_build_version="0.70-linux.12-lindeck.1",
                live_manifest_file=m_newer_exp,
                expected_pubkey_hex=pub_hex,
                now_utc=fixed_now,
            )
            self.assertEqual(renew_plan["action"], "renew")
            self.assertFalse(renew_plan["built"])
            self.assertTrue(renew_plan["renew_only"])
            self.assertEqual(renew_plan["live_build_version"], "0.70-linux.13-lindeck.1")

            with self.assertRaises(ValueError):
                sbr.compute_sync_plan(
                    event_name="workflow_dispatch",
                    mode="renew_manifest",
                    target_build_version="0.70-linux.12-lindeck.1",
                    live_manifest_file=root / "missing-live.json",
                    expected_pubkey_hex=pub_hex,
                    now_utc=fixed_now,
                )

    def test_sign_release_anti_downgrade_and_previous_sig_verification(self) -> None:
        seed, seed_b64, _pem, pub_hex = _generate_test_ed25519_keypair()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            appimage = root / "Bloodborne-bbport-x86_64.AppImage"
            _make_fake_elf64_appimage(appimage, payload_size=4096)
            meta_dir = root / "meta"
            _populate_meta_dir(meta_dir, "0.70-linux.12-lindeck.1")

            # 1. Refuses signing 0.70-linux.12-lindeck.1 when verified live is .12-lindeck.2 or .13-lindeck.1
            for live_ver, live_tag in (
                ("0.70-linux.12-lindeck.2", "0.70-linux.12"),
                ("0.70-linux.13-lindeck.1", "0.70-linux.13"),
            ):
                prev_path = root / f"prev_{live_ver}.json"
                _write_signed_manifest(
                    prev_path,
                    seed,
                    build_version=live_ver,
                    upstream_tag=live_tag,
                    release_sequence=6,
                )
                with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                    with self.assertRaises(ValueError):
                        sbr.sign_release(
                            appimage_path=appimage,
                            meta_dir=meta_dir,
                            output_dir=root / f"out_blocked_{live_ver}",
                            upstream_tag="0.70-linux.12",
                            build_version="0.70-linux.12-lindeck.1",
                            chunk_bytes=2048,
                            min_bytes=64,
                            max_bytes=16384,
                            previous_manifest_file=prev_path,
                            expected_pubkey_hex=pub_hex,
                        )

            # 2. Allows controlled manual downgrade ONLY when allow_downgrade=True
            prev_13 = root / "prev_0.70-linux.13-lindeck.1.json"
            out_dg = root / "out_allow_downgrade"
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                dg_manifest = sbr.sign_release(
                    appimage_path=appimage,
                    meta_dir=meta_dir,
                    output_dir=out_dg,
                    upstream_tag="0.70-linux.12",
                    build_version="0.70-linux.12-lindeck.1",
                    chunk_bytes=2048,
                    min_bytes=64,
                    max_bytes=16384,
                    previous_manifest_file=prev_13,
                    expected_pubkey_hex=pub_hex,
                    allow_downgrade=True,
                )
            self.assertEqual(dg_manifest["build_version"], "0.70-linux.12-lindeck.1")
            self.assertEqual(dg_manifest["release_sequence"], 7)
            sbr.verify_signed_bundle(out_dg, expected_pubkey_hex=pub_hex)

            # 3. Rejects unsigned previous manifest (missing .sig)
            prev_unsigned = root / "prev_unsigned.json"
            _write_signed_manifest(
                prev_unsigned,
                seed,
                build_version="0.70-linux.11-lindeck.1",
                upstream_tag="0.70-linux.11",
                release_sequence=2,
                write_sig=False,
            )
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                with self.assertRaises(FileNotFoundError):
                    sbr.sign_release(
                        appimage_path=appimage,
                        meta_dir=meta_dir,
                        output_dir=root / "out_unsigned_prev",
                        upstream_tag="0.70-linux.12",
                        build_version="0.70-linux.12-lindeck.1",
                        chunk_bytes=2048,
                        min_bytes=64,
                        max_bytes=16384,
                        previous_manifest_file=prev_unsigned,
                        expected_pubkey_hex=pub_hex,
                    )

            # 4. Rejects tampered previous manifest
            prev_tampered = root / "prev_tampered.json"
            _write_signed_manifest(
                prev_tampered,
                seed,
                build_version="0.70-linux.11-lindeck.1",
                upstream_tag="0.70-linux.11",
                release_sequence=2,
            )
            prev_tampered.write_bytes(prev_tampered.read_bytes() + b"\n")
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                with self.assertRaises(ValueError):
                    sbr.sign_release(
                        appimage_path=appimage,
                        meta_dir=meta_dir,
                        output_dir=root / "out_tampered_prev",
                        upstream_tag="0.70-linux.12",
                        build_version="0.70-linux.12-lindeck.1",
                        chunk_bytes=2048,
                        min_bytes=64,
                        max_bytes=16384,
                        previous_manifest_file=prev_tampered,
                        expected_pubkey_hex=pub_hex,
                    )

    def test_renew_manifest_and_manifest_only_publish_preserves_live_binary_and_chunks(self) -> None:
        seed, seed_b64, _pem, pub_hex = _generate_test_ed25519_keypair()
        renew_now = datetime(2026, 9, 15, 8, 30, 0, tzinfo=timezone.utc)

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            live_path = root / "live" / sbr.MANIFEST_FILENAME
            live_manifest, _m_bytes, _s_bytes = _write_signed_manifest(
                live_path,
                seed,
                build_version="0.70-linux.13-lindeck.1",
                upstream_tag="0.70-linux.13",
                upstream_commit="a" * 40,
                release_sequence=9,
                published_at="2026-04-01T00:00:00Z",
                expires_at="2026-09-28T00:00:00Z",
                chunk_bytes_list=[b"live-13-part0" * 50, b"live-13-part1" * 40],
            )

            renew_dir = root / "dist-renew"
            with mock.patch.dict(os.environ, {"LINDECK_RUNTIME_SIGNING_KEY": seed_b64}, clear=False):
                renewed = sbr.renew_manifest(
                    output_dir=renew_dir,
                    live_manifest_file=live_path,
                    expiry_days=180,
                    expected_pubkey_hex=pub_hex,
                    now_utc=renew_now,
                )

            # Exact live binary payload & metadata preserved without downgrade
            for preserved_field in (
                "build_version",
                "upstream",
                "asset_name",
                "size",
                "sha256",
                "chunks",
                "source_archive",
                "notes_zh",
            ):
                self.assertEqual(
                    renewed[preserved_field],
                    live_manifest[preserved_field],
                    f"renew_manifest modified preserved field {preserved_field!r}",
                )
            self.assertEqual(renewed["build_version"], "0.70-linux.13-lindeck.1")
            self.assertEqual(renewed["release_sequence"], 10)
            self.assertEqual(renewed["published_at"], "2026-09-15T08:30:00Z")
            self.assertEqual(renewed["expires_at"], "2027-03-14T08:30:00Z")
            self.assertTrue((renew_dir / sbr.RENEW_ONLY_MARKER_FILENAME).is_file())
            self.assertTrue(sbr.is_renew_only_bundle(renew_dir))

            # Raw signature verification succeeds and bundle has NO local chunk files
            sbr.verify_signed_bundle(renew_dir, expected_pubkey_hex=pub_hex, manifest_only=True)
            with self.assertRaises(FileNotFoundError):
                sbr.verify_signed_bundle(renew_dir, expected_pubkey_hex=pub_hex, manifest_only=False)

            # Publish in manifest_only mode uploads ONLY .sig + .json, NEVER prunes chunks,
            # preserves GitCode release body (body_md=None), and guards /releases/latest
            existing_gitcode_atts = [
                {"id": 1, "file_name": "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00"},
                {"id": 2, "file_name": "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00"},
                {"id": 3, "file_name": "Bloodborne-bbport-0.70-linux.13-lindeck.1-x86_64.AppImage.part00"},
                {"id": 4, "file_name": "bloodborne-runtime.json"},
                {"id": 5, "file_name": "bloodborne-runtime.json.sig"},
            ]
            gc_events: list[tuple[str, object]] = []
            gh_commands: list[list[str]] = []

            def fake_ensure_gc(repo: str, tag: str, token: str, body_md: str | None = None) -> dict:
                gc_events.append(("ensure", body_md))
                return {"id": 99}

            def fake_gh_run(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
                gh_commands.append(cmd)
                if cmd[:3] == ["gh", "release", "view"]:
                    return subprocess.CompletedProcess(
                        cmd,
                        0,
                        stdout=json.dumps(
                            {
                                "assets": [
                                    {"name": "Bloodborne-bbport-0.70-linux.10-lindeck.1-x86_64.AppImage.part00"},
                                    {"name": "Bloodborne-bbport-0.70-linux.11-lindeck.1-x86_64.AppImage.part00"},
                                    {"name": "Bloodborne-bbport-0.70-linux.13-lindeck.1-x86_64.AppImage.part00"},
                                    {"name": "bloodborne-runtime.json"},
                                    {"name": "bloodborne-runtime.json.sig"},
                                ]
                            }
                        ),
                        stderr="",
                    )
                return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

            with (
                mock.patch.dict(os.environ, {"GITCODE_TOKEN": "fake-tok"}, clear=False),
                mock.patch.object(sbr, "ensure_gitcode_prerelease", side_effect=fake_ensure_gc),
                mock.patch.object(sbr, "list_gitcode_attachments", return_value=existing_gitcode_atts),
                mock.patch.object(
                    sbr,
                    "delete_gitcode_attachment",
                    side_effect=lambda _r, _t, _id, name, _tok: gc_events.append(("delete", name)),
                ),
                mock.patch.object(
                    sbr,
                    "upload_gitcode_asset",
                    side_effect=lambda _r, _t, p, _tok: gc_events.append(("upload", p.name)),
                ),
                mock.patch.object(
                    sbr,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, _tok: gc_events.append(("restore_latest", repo)),
                ),
                mock.patch.object(sbr.time, "sleep"),
                mock.patch.object(sbr.subprocess, "run", side_effect=fake_gh_run),
            ):
                published = sbr.publish_release(
                    output_dir=renew_dir,
                    tag="bloodborne-runtime",
                    github_repo="Hukerr/lindeck",
                    gitcode_repo="alltogether/lindeck",
                    publish_github=True,
                    publish_gitcode=True,
                    expected_pubkey_hex=pub_hex,
                    manifest_only=True,
                )

            self.assertEqual(published["build_version"], "0.70-linux.13-lindeck.1")
            self.assertEqual(published["release_sequence"], 10)

            # GitCode: body_md=None (keeps existing release notes), uploads ONLY .sig & .json,
            # NEVER deletes any chunk assets, NEVER uploads .renew-only.json, restores /releases/latest
            self.assertIn(("ensure", None), gc_events)
            gc_uploads = [name for kind, name in gc_events if kind == "upload"]
            self.assertEqual(gc_uploads, [sbr.MANIFEST_SIG_FILENAME, sbr.MANIFEST_FILENAME])
            gc_deletes = [name for kind, name in gc_events if kind == "delete"]
            self.assertEqual(gc_deletes, [sbr.MANIFEST_SIG_FILENAME, sbr.MANIFEST_FILENAME])
            self.assertNotIn(sbr.RENEW_ONLY_MARKER_FILENAME, gc_uploads)
            self.assertEqual(gc_events[-1], ("restore_latest", "alltogether/lindeck"))

            # GitHub: single upload wave with ONLY .sig + .json, ZERO deletes, ZERO edit
            gh_uploads = [c for c in gh_commands if c[:3] == ["gh", "release", "upload"]]
            self.assertEqual(len(gh_uploads), 1)
            uploaded_basenames = [
                Path(arg).name
                for arg in gh_uploads[0][4:]
                if not arg.startswith("--") and arg != "Hukerr/lindeck"
            ]
            self.assertEqual(
                uploaded_basenames,
                [sbr.MANIFEST_SIG_FILENAME, sbr.MANIFEST_FILENAME],
            )
            self.assertEqual([c for c in gh_commands if c[:3] == ["gh", "release", "delete-asset"]], [])
            self.assertEqual([c for c in gh_commands if c[:3] == ["gh", "release", "edit"]], [])

            # Auto-detection of .renew-only.json works even when manifest_only=False is omitted
            gh_auto_commands: list[list[str]] = []
            with mock.patch.object(
                sbr.subprocess,
                "run",
                side_effect=lambda cmd, **kw: (gh_auto_commands.append(cmd), fake_gh_run(cmd, **kw))[1],
            ):
                sbr.publish_release(
                    output_dir=renew_dir,
                    publish_github=True,
                    publish_gitcode=False,
                    expected_pubkey_hex=pub_hex,
                )
            self.assertEqual(len([c for c in gh_auto_commands if c[:3] == ["gh", "release", "upload"]]), 1)
            self.assertEqual([c for c in gh_auto_commands if c[:3] == ["gh", "release", "delete-asset"]], [])

    def test_workflow_security_and_lf_invariants(self) -> None:
        repo_root = Path(__file__).resolve().parent.parent
        wf_path = repo_root / ".github" / "workflows" / "sync-bloodborne-runtime.yml"
        raw = wf_path.read_bytes()
        self.assertNotIn(b"\r\n", raw)
        text = raw.decode("utf-8")

        # Least-privilege top-level permissions
        self.assertIn("\npermissions: {}\n", text)

        # NEVER reference secrets.* directly inside any if: expression
        for lineno, line in enumerate(text.splitlines(), 1):
            if re.match(r"^\s*if\s*:", line):
                self.assertNotIn(
                    "secrets.",
                    line,
                    f"secrets.* referenced directly in if: at line {lineno}: {line}",
                )

        # Signing key secret referenced strictly inside isolated sign job
        self.assertEqual(text.count("secrets.LINDECK_RUNTIME_SIGNING_KEY"), 1)
        self.assertIn("environment: runtime-signing", text)
        self.assertNotIn("build_dlss.sh", text)

        # Supply-chain hardening (P2-7): distro-signed python3-cryptography & ELF64-bounded hsqs search
        self.assertIn("python3-cryptography", text)
        self.assertNotIn("pip install", text)
        self.assertIn('data.find(b"hsqs", elf_end)', text)

        # Anti-downgrade & separate signature renewal wiring (P1-1)
        self.assertIn("check-plan", text)
        self.assertIn("renew-manifest", text)
        self.assertIn("--manifest-only", text)
        self.assertIn("allow_downgrade", text)
        self.assertIn("renew_manifest", text)


if __name__ == "__main__":
    unittest.main()
