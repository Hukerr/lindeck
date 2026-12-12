"""Unit tests for py_modules/mod_worker.py and main.py privilege-drop boundary."""

from __future__ import annotations

import errno
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest import mock

PLUGIN_ROOT = Path(__file__).resolve().parents[1]
if str(PLUGIN_ROOT) not in sys.path:
    sys.path.insert(0, str(PLUGIN_ROOT))

import main as plugin_main  # noqa: E402
from py_modules import mod_worker  # noqa: E402


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class TestModWorker(unittest.TestCase):
    def _setup_game_env(self, tmp: Path) -> tuple[Path, Path, Path]:
        data_dir = tmp / "xdg_data" / "lindeck" / "mods"
        library_root = tmp / "steam_lib"
        install_path = library_root / "steamapps" / "common" / "BlackMythWukong"
        install_path.mkdir(parents=True, exist_ok=True)
        data_dir.mkdir(parents=True, exist_ok=True)
        return data_dir, library_root, install_path

    def _stage_mod(
        self,
        library_root: Path,
        appid: str,
        mod_id: str,
        files: dict[str, bytes],
    ) -> tuple[Path, list[dict]]:
        staging = library_root / ".lindeck-mods-staging" / appid / mod_id
        entries = []
        for rel, content in files.items():
            fp = staging / Path(rel)
            fp.parent.mkdir(parents=True, exist_ok=True)
            fp.write_bytes(content)
            entries.append(
                {
                    "rel_path": rel,
                    "sha256": _sha256_bytes(content),
                    "size": len(content),
                }
            )
        return staging, entries

    def _write_registry(self, data_dir: Path, registry: dict) -> None:
        (data_dir / "registry.json").write_text(
            json.dumps(registry, ensure_ascii=False, indent=2),
            encoding="utf-8",
        )

    def test_refuses_root_execution(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            data_dir = Path(td)
            with mock.patch.object(mod_worker.os, "geteuid", create=True, return_value=0):
                with self.assertRaises(mod_worker.ModWorkerError) as ctx:
                    mod_worker.list_mods(data_dir=data_dir)
                self.assertEqual(ctx.exception.error_code, "root_forbidden")

                with self.assertRaises(mod_worker.ModWorkerError) as ctx2:
                    mod_worker.toggle_mod("2358720", "m1", True, data_dir=data_dir)
                self.assertEqual(ctx2.exception.error_code, "root_forbidden")

    def test_main_py_drops_privileges_when_running_as_root(self) -> None:
        fake_pw = types.SimpleNamespace(pw_uid=1000, pw_gid=1000, pw_dir="/home/deck")
        fake_pwd = types.SimpleNamespace(getpwnam=lambda name: fake_pw)
        captured: dict = {}

        def fake_subproc_run(cmd, **kwargs):
            captured["cmd"] = cmd
            captured["kwargs"] = kwargs
            return types.SimpleNamespace(
                returncode=0,
                stdout=json.dumps({"ok": True, "games": []}) + "\n",
                stderr="",
            )

        with (
            mock.patch.object(plugin_main, "pwd", fake_pwd),
            mock.patch.object(plugin_main.os, "geteuid", create=True, return_value=0),
            mock.patch.dict(
                plugin_main.os.environ,
                {
                    "DECKY_USER": "deck",
                    "DECKY_USER_HOME": "/home/deck",
                    "LD_LIBRARY_PATH": "/tmp/_MEI12345",
                },
                clear=False,
            ),
            mock.patch.object(plugin_main.subprocess, "run", side_effect=fake_subproc_run),
        ):
            res = plugin_main.invoke_mod_worker_sync(["list"])

        self.assertTrue(res["ok"])
        self.assertEqual(captured["kwargs"]["user"], 1000)
        self.assertEqual(captured["kwargs"]["group"], 1000)
        self.assertEqual(captured["kwargs"]["env"]["HOME"], "/home/deck")
        self.assertNotIn("LD_LIBRARY_PATH", captured["kwargs"]["env"])

        # Must refuse if pwd resolves UID 0
        root_pw = types.SimpleNamespace(pw_uid=0, pw_gid=0, pw_dir="/root")
        with (
            mock.patch.object(plugin_main, "pwd", types.SimpleNamespace(getpwnam=lambda _: root_pw)),
            mock.patch.object(plugin_main.os, "geteuid", create=True, return_value=0),
        ):
            refused = plugin_main.invoke_mod_worker_sync(["list"])
        self.assertFalse(refused["ok"])
        self.assertEqual(refused["error_code"], "privilege_drop_failed")

    def test_deploy_vanilla_backup_and_restore_plus_empty_dir_prune(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            # Create an existing vanilla file
            vanilla_file = install_path / "b1" / "Content" / "Paks" / "vanilla.pak"
            vanilla_file.parent.mkdir(parents=True, exist_ok=True)
            vanilla_file.write_bytes(b"VANILLA_ORIGINAL_CONTENT")

            staging, file_entries = self._stage_mod(
                lib_root,
                "2358720",
                "mod_wukong_hd",
                {
                    "vanilla.pak": b"MODDED_CONTENT_V1",
                    "sub/extra_addon.pak": b"EXTRA_MOD_FILE",
                },
            )

            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "2026-12-12T00:00:00Z",
                    "games": {
                        "2358720": {
                            "appid": "2358720",
                            "name": "黑神话：悟空",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "unreal",
                            "mods": [
                                {
                                    "id": "mod_wukong_hd",
                                    "name": "悟空高清材质",
                                    "enabled": False,
                                    "priority": 100,
                                    "mod_type": "ue_pak",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "b1/Content/Paks",
                                    "staging_dir": str(staging),
                                    "files": file_entries,
                                    "dll_overrides": ["dwmapi"],
                                    "source_archive": "wukong_hd.zip",
                                    "installed_at": "2026-12-12T00:00:00Z",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            # Enable mod
            res_on = mod_worker.toggle_mod(
                "2358720", "mod_wukong_hd", True, data_dir=data_dir, proc_root=proc_root
            )
            self.assertTrue(res_on["ok"])
            self.assertEqual(vanilla_file.read_bytes(), b"MODDED_CONTENT_V1")
            extra_file = install_path / "b1" / "Content" / "Paks" / "sub" / "extra_addon.pak"
            self.assertEqual(extra_file.read_bytes(), b"EXTRA_MOD_FILE")
            self.assertEqual(
                res_on["game"]["recommended_launch_options"],
                'WINEDLLOVERRIDES="dwmapi=n,b" %command%',
            )

            # Backup must exist under <library_root>/.lindeck-mods-backups/<appid>/
            backup_dir = lib_root / ".lindeck-mods-backups" / "2358720"
            backup_files = list(backup_dir.glob("*.orig"))
            self.assertEqual(len(backup_files), 1)
            self.assertEqual(backup_files[0].read_bytes(), b"VANILLA_ORIGINAL_CONTENT")

            # Disable mod -> vanilla file restored, extra file & empty `sub/` pruned, `Paks/` preserved
            res_off = mod_worker.toggle_mod(
                "2358720", "mod_wukong_hd", False, data_dir=data_dir, proc_root=proc_root
            )
            self.assertTrue(res_off["ok"])
            self.assertEqual(vanilla_file.read_bytes(), b"VANILLA_ORIGINAL_CONTENT")
            self.assertFalse(extra_file.exists())
            self.assertFalse(extra_file.parent.exists())  # empty `sub/` pruned
            self.assertTrue(vanilla_file.parent.is_dir())  # `Paks/` kept
            self.assertEqual(list(backup_dir.glob("*.orig")), [])
            self.assertEqual(res_off["game"]["recommended_launch_options"], "")

    def test_cross_device_copy_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            staging, entries = self._stage_mod(
                lib_root, "413150", "stardew_mod", {"Mods/Test/manifest.json": b'{"Name":"T"}'}
            )
            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "413150": {
                            "appid": "413150",
                            "name": "星露谷物语",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "stardew",
                            "mods": [
                                {
                                    "id": "stardew_mod",
                                    "name": "测试模组",
                                    "enabled": False,
                                    "priority": 10,
                                    "mod_type": "stardew",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "",
                                    "staging_dir": str(staging),
                                    "files": entries,
                                    "dll_overrides": [],
                                    "source_archive": "s.zip",
                                    "installed_at": "2026-12-12T00:00:00Z",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            with mock.patch.object(
                mod_worker.os,
                "link",
                side_effect=OSError(errno.EXDEV, "Invalid cross-device link"),
            ):
                res = mod_worker.toggle_mod(
                    "413150", "stardew_mod", True, data_dir=data_dir, proc_root=proc_root
                )
            self.assertTrue(res["ok"])
            reg = mod_worker.load_registry(data_dir)
            deployed = reg["games"]["413150"]["deployed_files"]
            self.assertEqual(len(deployed), 1)
            rec = next(iter(deployed.values()))
            self.assertEqual(rec["method"], "copy")
            # No backup_rel_path key emitted when no vanilla file was overwritten
            self.assertNotIn("backup_rel_path", rec)

    def test_conflict_resolution_preserves_vanilla_backup_across_priority_changes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            shared_target = install_path / "Data" / "shared.bin"
            shared_target.parent.mkdir(parents=True, exist_ok=True)
            shared_target.write_bytes(b"VANILLA_SHARED")

            staging_a, entries_a = self._stage_mod(
                lib_root, "1091500", "mod_a", {"shared.bin": b"MOD_A_DATA"}
            )
            staging_b, entries_b = self._stage_mod(
                lib_root, "1091500", "mod_b", {"shared.bin": b"MOD_B_HIGH_PRIO"}
            )

            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "1091500": {
                            "appid": "1091500",
                            "name": "赛博朋克 2077",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "cyberpunk",
                            "mods": [
                                {
                                    "id": "mod_a",
                                    "name": "低优先级模组 A",
                                    "enabled": False,
                                    "priority": 10,
                                    "mod_type": "cyberpunk",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "Data",
                                    "staging_dir": str(staging_a),
                                    "files": entries_a,
                                    "dll_overrides": ["winmm"],
                                    "source_archive": "a.zip",
                                    "installed_at": "2026-12-12T00:00:00Z",
                                    "notes": "",
                                },
                                {
                                    "id": "mod_b",
                                    "name": "高优先级模组 B",
                                    "enabled": False,
                                    "priority": 50,
                                    "mod_type": "cyberpunk",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "Data",
                                    "staging_dir": str(staging_b),
                                    "files": entries_b,
                                    "dll_overrides": ["version"],
                                    "source_archive": "b.zip",
                                    "installed_at": "2026-12-12T00:01:00Z",
                                    "notes": "",
                                },
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            # Enable A first -> A deployed, vanilla backed up
            mod_worker.toggle_mod("1091500", "mod_a", True, data_dir=data_dir, proc_root=proc_root)
            self.assertEqual(shared_target.read_bytes(), b"MOD_A_DATA")

            # Enable B (higher priority) -> B wins, conflict detected, vanilla backup NOT overwritten
            res_b = mod_worker.toggle_mod(
                "1091500", "mod_b", True, data_dir=data_dir, proc_root=proc_root
            )
            self.assertEqual(shared_target.read_bytes(), b"MOD_B_HIGH_PRIO")
            self.assertEqual(res_b["game"]["conflict_count"], 1)
            self.assertEqual(
                res_b["game"]["recommended_launch_options"],
                'WINEDLLOVERRIDES="version,winmm=n,b" %command%',
            )
            by_id = {m["id"]: m for m in res_b["game"]["mods"]}
            self.assertEqual(by_id["mod_b"]["conflict_count"], 1)
            self.assertEqual(by_id["mod_b"]["overridden_count"], 0)
            self.assertEqual(by_id["mod_a"]["conflict_count"], 1)
            self.assertEqual(by_id["mod_a"]["overridden_count"], 1)

            # Disable B -> A automatically restored to shared.bin
            mod_worker.toggle_mod("1091500", "mod_b", False, data_dir=data_dir, proc_root=proc_root)
            self.assertEqual(shared_target.read_bytes(), b"MOD_A_DATA")

            # Disable A -> original VANILLA_SHARED restored!
            mod_worker.toggle_mod("1091500", "mod_a", False, data_dir=data_dir, proc_root=proc_root)
            self.assertEqual(shared_target.read_bytes(), b"VANILLA_SHARED")

    def test_running_game_guard_blocks_toggle(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            (proc_root / "1001").mkdir(parents=True)
            (proc_root / "1001" / "environ").write_bytes(
                b"PATH=/usr/bin\x00SteamAppId=2358720\x00HOME=/home/deck\x00"
            )
            (proc_root / "2002").mkdir(parents=True)
            (proc_root / "2002" / "environ").write_bytes(
                b"STEAM_COMPAT_APP_ID=1091500\x00"
            )

            staging, entries = self._stage_mod(lib_root, "2358720", "m1", {"a.pak": b"123"})
            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "2358720": {
                            "appid": "2358720",
                            "name": "黑神话：悟空",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "unreal",
                            "mods": [
                                {
                                    "id": "m1",
                                    "name": "测试",
                                    "enabled": False,
                                    "priority": 1,
                                    "mod_type": "ue_pak",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "",
                                    "staging_dir": str(staging),
                                    "files": entries,
                                    "dll_overrides": [],
                                    "source_archive": "",
                                    "installed_at": "",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            listed = mod_worker.list_mods(data_dir=data_dir, proc_root=proc_root)
            self.assertTrue(listed["ok"])
            self.assertTrue(listed["games"][0]["is_running"])
            self.assertIn("1091500", listed["running_appids"])

            with self.assertRaises(mod_worker.ModWorkerError) as ctx:
                mod_worker.toggle_mod(
                    "2358720", "m1", True, data_dir=data_dir, proc_root=proc_root
                )
            self.assertEqual(ctx.exception.error_code, "game_running")

    def test_path_traversal_and_protected_roots_rejected(self) -> None:
        for bad_rel in (
            "../evil.pak",
            "sub/../../escape.dll",
            "/etc/passwd",
            "C:\\Windows\\system32\\cmd.exe",
            "bad\x00name.pak",
        ):
            with self.assertRaises(mod_worker.ModWorkerError):
                mod_worker.validate_safe_rel_path(bad_rel)

        for bad_root in ("/", "/usr", "/usr/bin", "/etc/systemd", "/root"):
            with self.assertRaises(mod_worker.ModWorkerError) as ctx:
                mod_worker.validate_not_protected_system_path(Path(bad_root))
            self.assertEqual(ctx.exception.error_code, "unsafe_root")

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()
            staging = lib_root / ".lindeck-mods-staging" / "2358720" / "evil_mod"
            staging.mkdir(parents=True)

            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "2358720": {
                            "appid": "2358720",
                            "name": "Evil Test",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "unreal",
                            "mods": [
                                {
                                    "id": "evil_mod",
                                    "name": "Traversal Attempt",
                                    "enabled": False,
                                    "priority": 1,
                                    "mod_type": "ue_pak",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "",
                                    "staging_dir": str(staging),
                                    "files": [
                                        {"rel_path": "../../escaped.txt", "sha256": "", "size": 3}
                                    ],
                                    "dll_overrides": [],
                                    "source_archive": "",
                                    "installed_at": "",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            with self.assertRaises(mod_worker.ModWorkerError) as ctx:
                mod_worker.toggle_mod(
                    "2358720", "evil_mod", True, data_dir=data_dir, proc_root=proc_root
                )
            self.assertEqual(ctx.exception.error_code, "path_traversal")

    def test_storage_unavailable_blocks_toggle(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir = tmp / "xdg_data" / "lindeck" / "mods"
            data_dir.mkdir(parents=True)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            missing_sd = tmp / "unmounted_sdcard" / "GameA"
            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "990080": {
                            "appid": "990080",
                            "name": "TF 卡游戏",
                            "install_path": str(missing_sd),
                            "proton_drive_c": "",
                            "library_root": str(tmp / "unmounted_sdcard"),
                            "engine": "unreal",
                            "mods": [
                                {
                                    "id": "m1",
                                    "name": "Mod1",
                                    "enabled": False,
                                    "priority": 1,
                                    "mod_type": "ue_pak",
                                    "target_root": str(missing_sd),
                                    "target_rel_dir": "",
                                    "staging_dir": str(tmp / "unmounted_sdcard" / "s"),
                                    "files": [],
                                    "dll_overrides": [],
                                    "source_archive": "",
                                    "installed_at": "",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            listed = mod_worker.list_mods(data_dir=data_dir, proc_root=proc_root)
            self.assertFalse(listed["games"][0]["storage_available"])

            with self.assertRaises(mod_worker.ModWorkerError) as ctx:
                mod_worker.toggle_mod(
                    "990080", "m1", True, data_dir=data_dir, proc_root=proc_root
                )
            self.assertEqual(ctx.exception.error_code, "storage_unavailable")


if __name__ == "__main__":
    unittest.main()
