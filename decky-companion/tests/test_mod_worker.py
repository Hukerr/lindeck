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

    def test_main_py_rejects_gid_zero_passes_extra_groups_and_handles_timeout(self) -> None:
        self.assertGreaterEqual(plugin_main.MOD_WORKER_TIMEOUT, 120.0)

        fake_pw = types.SimpleNamespace(pw_uid=1000, pw_gid=1000, pw_dir="/home/deck")
        fake_pwd = types.SimpleNamespace(getpwnam=lambda _name: fake_pw)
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
            mock.patch.object(
                plugin_main.os,
                "getgrouplist",
                create=True,
                return_value=[1000, 0, 998, 100],
            ),
            mock.patch.dict(
                plugin_main.os.environ,
                {"DECKY_USER": "deck", "DECKY_USER_HOME": "/home/deck"},
                clear=False,
            ),
            mock.patch.object(plugin_main.subprocess, "run", side_effect=fake_subproc_run),
        ):
            res = plugin_main.invoke_mod_worker_sync(["list"])

        self.assertTrue(res["ok"])
        self.assertEqual(captured["kwargs"]["user"], 1000)
        self.assertEqual(captured["kwargs"]["group"], 1000)
        self.assertEqual(captured["kwargs"]["extra_groups"], [100, 998, 1000])
        self.assertNotIn(0, captured["kwargs"]["extra_groups"])

        # Reject gid == 0 even when uid != 0
        bad_gid_pw = types.SimpleNamespace(pw_uid=1000, pw_gid=0, pw_dir="/home/deck")
        with (
            mock.patch.object(plugin_main, "pwd", types.SimpleNamespace(getpwnam=lambda _: bad_gid_pw)),
            mock.patch.object(plugin_main.os, "geteuid", create=True, return_value=0),
        ):
            refused = plugin_main.invoke_mod_worker_sync(["list"])
        self.assertFalse(refused["ok"])
        self.assertEqual(refused["error_code"], "privilege_drop_failed")

        # Clean timeout handling
        with (
            mock.patch.object(plugin_main, "pwd", fake_pwd),
            mock.patch.object(plugin_main.os, "geteuid", create=True, return_value=0),
            mock.patch.object(
                plugin_main.subprocess,
                "run",
                side_effect=plugin_main.subprocess.TimeoutExpired(cmd=["python3"], timeout=120.0),
            ),
        ):
            timed_out = plugin_main.invoke_mod_worker_sync(["list"])
        self.assertFalse(timed_out["ok"])
        self.assertEqual(timed_out["error_code"], "worker_timeout")

    def test_atomic_reconcile_preserves_orig_backups_and_pre_mutation_state_on_failures(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            paks_dir = install_path / "Paks"
            paks_dir.mkdir(parents=True, exist_ok=True)
            v1 = paks_dir / "01_first.pak"
            v2 = paks_dir / "02_second.pak"
            v1.write_bytes(b"VANILLA_ONE")
            v2.write_bytes(b"VANILLA_TWO")

            staging, entries = self._stage_mod(
                lib_root,
                "2358720",
                "mod_a",
                {"01_first.pak": b"MOD_ONE", "02_second.pak": b"MOD_TWO"},
            )
            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "2358720": {
                            "appid": "2358720",
                            "name": "Wukong",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "unreal",
                            "mods": [
                                {
                                    "id": "mod_a",
                                    "name": "Mod A",
                                    "enabled": False,
                                    "priority": 100,
                                    "mod_type": "ue_pak",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "Paks",
                                    "staging_dir": str(staging),
                                    "files": entries,
                                    "dll_overrides": [],
                                    "source_archive": "a.zip",
                                    "installed_at": "2026-12-12T00:00:00Z",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            real_deploy = mod_worker._deploy_file_hardlink_or_copy
            calls = {"count": 0}

            def fail_on_second(src: Path, dst: Path) -> str:
                calls["count"] += 1
                if calls["count"] == 2:
                    raise OSError(errno.ENOSPC, "No space left on device")
                return real_deploy(src, dst)

            with mock.patch.object(mod_worker, "_deploy_file_hardlink_or_copy", side_effect=fail_on_second):
                with self.assertRaises(OSError):
                    mod_worker.toggle_mod("2358720", "mod_a", True, data_dir=data_dir, proc_root=proc_root)

            # Registry on disk MUST still have pre-mutation enabled=False and both backup refs!
            reg_after_fail = mod_worker.load_registry(data_dir)
            game_after_fail = reg_after_fail["games"]["2358720"]
            self.assertFalse(game_after_fail["mods"][0]["enabled"])
            self.assertEqual(len(game_after_fail["deployed_files"]), 2)
            self.assertTrue(
                all("backup_rel_path" in r for r in game_after_fail["deployed_files"].values())
            )

            backup_dir = lib_root / ".lindeck-mods-backups" / "2358720"
            self.assertEqual(len(list(backup_dir.glob("*.orig"))), 2)

            # Recover by toggling False -> restores vanilla files; simulate Phase-3 save failure first
            real_save = mod_worker.save_registry_atomic
            with mock.patch.object(
                mod_worker,
                "save_registry_atomic",
                side_effect=OSError(errno.EIO, "Simulated save failure"),
            ):
                with self.assertRaises(OSError):
                    mod_worker.toggle_mod("2358720", "mod_a", False, data_dir=data_dir, proc_root=proc_root)

            # `.orig` backups MUST remain on disk when final save fails!
            self.assertEqual(v1.read_bytes(), b"VANILLA_ONE")
            self.assertEqual(v2.read_bytes(), b"VANILLA_TWO")
            self.assertEqual(len(list(backup_dir.glob("*.orig"))), 2)

            # Retry cleanly -> saves registry and unlinks `.orig` backups
            res_recover = mod_worker.toggle_mod(
                "2358720", "mod_a", False, data_dir=data_dir, proc_root=proc_root
            )
            self.assertTrue(res_recover["ok"])
            self.assertEqual(v1.read_bytes(), b"VANILLA_ONE")
            self.assertEqual(v2.read_bytes(), b"VANILLA_TWO")
            self.assertEqual(list(backup_dir.glob("*.orig")), [])
            self.assertIs(mod_worker.save_registry_atomic, real_save)

    def test_case_insensitive_conflict_and_sha256_copy_fast_path_plus_symlink_reject(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            staging_a, entries_a = self._stage_mod(lib_root, "1091500", "mod_a", {"Sub/Foo.pak": b"AAAA"})
            staging_b, entries_b = self._stage_mod(lib_root, "1091500", "mod_b", {"sub/foo.pak": b"BBBB"})
            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "1091500": {
                            "appid": "1091500",
                            "name": "CP2077",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "cyberpunk",
                            "mods": [
                                {
                                    "id": "mod_a",
                                    "name": "Mod A",
                                    "enabled": True,
                                    "priority": 10,
                                    "mod_type": "cyberpunk",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "Data",
                                    "staging_dir": str(staging_a),
                                    "files": entries_a,
                                    "dll_overrides": [],
                                    "source_archive": "a.zip",
                                    "installed_at": "2026-12-12T00:00:00Z",
                                    "notes": "",
                                },
                                {
                                    "id": "mod_b",
                                    "name": "Mod B",
                                    "enabled": False,
                                    "priority": 20,
                                    "mod_type": "cyberpunk",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "data",
                                    "staging_dir": str(staging_b),
                                    "files": entries_b,
                                    "dll_overrides": [],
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

            # Force copy fallback so method == "copy"
            with mock.patch.object(mod_worker.os, "link", side_effect=OSError(errno.EXDEV, "EXDEV")):
                res = mod_worker.toggle_mod(
                    "1091500", "mod_b", True, data_dir=data_dir, proc_root=proc_root
                )
            self.assertEqual(res["game"]["conflict_count"], 1)

            reg = mod_worker.load_registry(data_dir)
            deployed = reg["games"]["1091500"]["deployed_files"]
            self.assertEqual(len(deployed), 1)
            deployed_path = Path(next(iter(deployed.keys())))
            self.assertEqual(deployed_path.read_bytes(), b"BBBB")

            # Tamper deployed file with same length ("XXXX" == 4 bytes) -> fast-path must NOT skip!
            deployed_path.write_bytes(b"XXXX")
            with mock.patch.object(mod_worker.os, "link", side_effect=OSError(errno.EXDEV, "EXDEV")):
                res2 = mod_worker.toggle_mod(
                    "1091500", "mod_b", True, data_dir=data_dir, proc_root=proc_root
                )
            self.assertEqual(res2["stats"]["deployed_count"], 1)
            self.assertEqual(deployed_path.read_bytes(), b"BBBB")

            # Intact copy matching SHA-256 -> fast-path skips cleanly
            res3 = mod_worker.toggle_mod(
                "1091500", "mod_b", True, data_dir=data_dir, proc_root=proc_root
            )
            self.assertEqual(res3["stats"]["deployed_count"], 0)

            # Leaf symlink rejection on target path
            orig_is_symlink = Path.is_symlink

            def fake_is_symlink(self_path: Path) -> bool:
                if self_path.name.lower() == "foo.pak":
                    return True
                return orig_is_symlink(self_path)

            with mock.patch.object(Path, "is_symlink", fake_is_symlink):
                with self.assertRaises(mod_worker.ModWorkerError) as sym_ctx:
                    mod_worker.toggle_mod(
                        "1091500", "mod_b", False, data_dir=data_dir, proc_root=proc_root
                    )
                self.assertEqual(sym_ctx.exception.error_code, "symlink_rejected")

    def test_brand_new_files_fail_mid_deploy_never_creates_fake_orig_on_retry(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            data_dir, lib_root, install_path = self._setup_game_env(tmp)
            proc_root = tmp / "fake_proc"
            proc_root.mkdir()

            paks_dir = install_path / "Paks"
            paks_dir.mkdir(parents=True, exist_ok=True)
            # Neither new_a.pak nor new_b.pak exists on disk; also include an existing vanilla file
            # to verify existing `.orig` backup preservation alongside brand-new files.
            new_a_dst = paks_dir / "new_a.pak"
            new_b_dst = paks_dir / "new_b.pak"
            existing_dst = paks_dir / "existing_vanilla.pak"
            existing_dst.write_bytes(b"VANILLA_EXISTING")

            staging, entries = self._stage_mod(
                lib_root,
                "2358720",
                "mod_d",
                {
                    "existing_vanilla.pak": b"MOD_EXISTING",
                    "new_a.pak": b"NEW_A",
                    "new_b.pak": b"NEW_B",
                },
            )
            self._write_registry(
                data_dir,
                {
                    "schema_version": 1,
                    "updated_at": "",
                    "games": {
                        "2358720": {
                            "appid": "2358720",
                            "name": "Wukong",
                            "install_path": str(install_path),
                            "proton_drive_c": "",
                            "library_root": str(lib_root),
                            "engine": "unreal",
                            "mods": [
                                {
                                    "id": "mod_d",
                                    "name": "Mod D",
                                    "enabled": False,
                                    "priority": 100,
                                    "mod_type": "ue_pak",
                                    "target_root": str(install_path),
                                    "target_rel_dir": "Paks",
                                    "staging_dir": str(staging),
                                    "files": entries,
                                    "dll_overrides": [],
                                    "source_archive": "d.zip",
                                    "installed_at": "2026-12-12T00:00:00Z",
                                    "notes": "",
                                }
                            ],
                            "deployed_files": {},
                        }
                    },
                },
            )

            real_deploy = mod_worker._deploy_file_hardlink_or_copy

            def fail_on_new_b(src: Path, dst: Path) -> str:
                if dst.name == "new_b.pak":
                    raise OSError(errno.ENOSPC, "No space left on device")
                return real_deploy(src, dst)

            # 1. Enable Mod D -> new_a.pak written, new_b.pak fails with ENOSPC
            with mock.patch.object(mod_worker, "_deploy_file_hardlink_or_copy", side_effect=fail_on_new_b):
                with self.assertRaises(OSError):
                    mod_worker.toggle_mod("2358720", "mod_d", True, data_dir=data_dir, proc_root=proc_root)

            self.assertEqual(new_a_dst.read_bytes(), b"NEW_A")
            self.assertFalse(new_b_dst.exists())

            # Phase-1 checkpoint MUST have persisted enabled=False and all 3 entries (new_a/new_b without backup_rel_path)
            reg_after_fail = mod_worker.load_registry(data_dir)
            game_after_fail = reg_after_fail["games"]["2358720"]
            self.assertFalse(game_after_fail["mods"][0]["enabled"])
            self.assertEqual(len(game_after_fail["deployed_files"]), 3)
            self.assertNotIn("backup_rel_path", game_after_fail["deployed_files"][str(new_a_dst)])
            self.assertNotIn("backup_rel_path", game_after_fail["deployed_files"][str(new_b_dst)])
            self.assertIn("backup_rel_path", game_after_fail["deployed_files"][str(existing_dst)])

            backup_dir = lib_root / ".lindeck-mods-backups" / "2358720"
            self.assertEqual(len(list(backup_dir.glob("*.orig"))), 1)

            # 2. Retry enabling Mod D -> MUST NOT treat partially deployed new_a.pak as vanilla `.orig`
            res_retry = mod_worker.toggle_mod(
                "2358720", "mod_d", True, data_dir=data_dir, proc_root=proc_root
            )
            self.assertTrue(res_retry["ok"])
            self.assertEqual(new_a_dst.read_bytes(), b"NEW_A")
            self.assertEqual(new_b_dst.read_bytes(), b"NEW_B")
            self.assertEqual(existing_dst.read_bytes(), b"MOD_EXISTING")
            self.assertEqual(len(list(backup_dir.glob("*.orig"))), 1)

            # 3. Disable Mod D -> new_a.pak and new_b.pak MUST be deleted, existing_vanilla.pak restored
            res_off = mod_worker.toggle_mod(
                "2358720", "mod_d", False, data_dir=data_dir, proc_root=proc_root
            )
            self.assertTrue(res_off["ok"])
            self.assertFalse(new_a_dst.exists())
            self.assertFalse(new_b_dst.exists())
            self.assertEqual(existing_dst.read_bytes(), b"VANILLA_EXISTING")
            self.assertEqual(list(backup_dir.glob("*.orig")), [])
            reg_final = mod_worker.load_registry(data_dir)
            self.assertEqual(reg_final["games"]["2358720"]["deployed_files"], {})


if __name__ == "__main__":
    unittest.main()
