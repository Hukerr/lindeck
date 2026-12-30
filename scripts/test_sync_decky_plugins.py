#!/usr/bin/env python3
"""Unit tests for LinDeck's sharded Decky plugin mirror & CI pipeline."""

from __future__ import annotations

import io
import json
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest import mock
import urllib.error
import urllib.request
import zipfile

SCRIPTS_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import sync_decky_plugins as sdp  # noqa: E402
import extract_changelog as ecl  # noqa: E402
import sync_gitcode_release as sgr  # noqa: E402


def make_plugin_zip(
    plugin_dir: str,
    plugin_json: dict,
    dist_index_js: str,
    extra_files: dict[str, bytes | str] | None = None,
) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr(f"{plugin_dir}/plugin.json", json.dumps(plugin_json))
        zf.writestr(f"{plugin_dir}/dist/index.js", dist_index_js)
        if extra_files:
            for rel, content in extra_files.items():
                data = content.encode("utf-8") if isinstance(content, str) else content
                zf.writestr(f"{plugin_dir}/{rel}", data)
    return buf.getvalue()


def make_valid_x86_64_elf(payload_size: int = 128) -> bytes:
    header = bytearray(max(64, payload_size))
    header[0:4] = b"\x7fELF"
    header[4] = 2  # ELFCLASS64
    header[5] = 1  # ELFDATA2LSB
    header[6] = 1  # EV_CURRENT
    header[16:18] = (2).to_bytes(2, "little")  # ET_EXEC
    header[18:20] = (0x3E).to_bytes(2, "little")  # EM_X86_64
    return bytes(header)


class CuratedCatalogTests(unittest.TestCase):
    def test_curated_licenses_and_metadata_valid(self) -> None:
        sdp.verify_curated_licenses()
        self.assertGreaterEqual(len(sdp.CURATED_PLUGINS), 90)

        by_id = {p.id: p for p in sdp.CURATED_PLUGINS}

        # Verify wine-cellar "红酒杯" upgrade
        wc = by_id["wine-cellar"]
        self.assertEqual(wc.zh_name, "Wine Cellar 红酒杯 · 兼容层管理")
        for alias in ("红酒杯", "酒窖", "GE-Proton", "Proton-GE", "Protontricks"):
            self.assertIn(alias, wc.aliases)
        self.assertEqual(wc.cn_network_tier, "partial")
        self.assertIn("GitCode", wc.cn_network_note)
        self.assertIn("Protontricks", wc.cn_network_note)

        # Verify first-party LinDeck Companion entry
        lc = by_id["lindeck-companion"]
        self.assertEqual(lc.source_type, "local_zip")
        self.assertTrue(lc.is_first_party)
        self.assertEqual(lc.cn_network_tier, "direct")
        for alias in ("WiFi", "Wi-Fi", "无线切换", "模组", "Mod", "LinDeck"):
            self.assertIn(alias, lc.aliases)

        # Verify all 55 top curated famous store plugins are present
        required_store_names = {
            "Junk-Store",
            "EmuDecky",
            "Game Theme Music",
            "Free Loader",
            "IsThereAnyDeal for Deck",
            "Fantastic",
            "PlayCount",
            "Emuchievements",
            "Deck Settings",
            "Controller Tools",
            "Battery Tracker",
            "Volume Boost",
            "Quick Launch",
            "HueSync",
            "Brightness Bar",
            "Decky Cloud Save",
            "Memory Deck",
            "BT Wake Control",
            "KDE Connect",
            "MicroSDeck",
            "Notebook",
            "XR Gaming",
            "Virtual Surround Sound",
            "Decky-Undervolt",
            "LetMeReShade",
            "Decky Terminal",
            "Music Control",
            "DeckyFileServer",
            "Decky Sunshine",
            "steamdeck-input-disabler",
            "Syncthing",
            "DeckSP",
            "Better Keyboard",
            "Shotty",
            "Decky Proton Launch",
            "Non-Steam Badges",
            "Steamback",
            "Launch Options",
            "Dimmer Deck",
            "Crosshair",
            "Decky Translator",
            "Deck Progress Tracker",
            "Download All",
            "Steam Status",
            "SuggestMe",
            "ScreenSaver",
            "Decky Localsend",
            "Games Prefix Manager",
            "Decky Clipboard",
            "Desktop Apps",
            "Quick User Switcher",
            "Docky",
            "Output Manager",
            "MuteOnSleep",
            "SSH Switch",
        }
        present_names = {p.store_name or p.name for p in sdp.CURATED_PLUGINS}
        missing = required_store_names - present_names
        self.assertEqual(missing, set(), f"Missing curated famous plugins: {sorted(missing)}")


class ComplianceDenylistTests(unittest.TestCase):
    def test_explicit_prohibited_plugins_blocked(self) -> None:
        must_block = [
            ("Decky-Framegen", "Enable FSR3 via OptiScaler"),
            ("OptiScaler", "DLSS/XeSS/FSR bridge"),
            ("Decky Clash", "Clash Meta / Mihomo proxy manager"),
            ("ToMoon", "Proxy helper for Steam Deck"),
            ("ShadowDeck", "Shadowsocks client for Steam Deck"),
            ("Decky-SpoofDPI", "Bypass DPI packet inspection"),
            ("Tailscale Control", "Manage Tailscale mesh VPN"),
            ("Decky Zerotier", "ZeroTier mesh VPN toggle"),
            ("VARTA", "Flag game developers"),
            ("TunnelDeck", "OpenVPN tunnel client"),
            ("Custom Xray Client", "Run sing-box and v2ray locally"),
        ]
        for name, desc in must_block:
            blocked, reason = sdp.is_compliance_blocked(name, desc)
            self.assertTrue(blocked, f"Expected '{name}' to be blocked by compliance denylist")
            self.assertTrue(reason)

    def test_legitimate_curated_plugins_not_blocked(self) -> None:
        for spec in sdp.CURATED_PLUGINS:
            blocked, reason = sdp.is_compliance_blocked(
                spec.name, spec.summary, spec.id, spec.repo
            )
            self.assertFalse(
                blocked,
                f"Legitimate curated plugin '{spec.id}' falsely blocked: {reason}",
            )

    def test_stale_duplicates_and_vibrantdeck_skipped(self) -> None:
        self.assertIn("musiccontrol", sdp.SKIPPED_STORE_NAMES)
        self.assertIn("mixer", sdp.SKIPPED_STORE_NAMES)
        self.assertIn("vibrantdeck", sdp.SKIPPED_STORE_NAMES)
        self.assertNotIn("music control", sdp.SKIPPED_STORE_NAMES)
        self.assertNotIn("volume mixer", sdp.SKIPPED_STORE_NAMES)


class ShardingTests(unittest.TestCase):
    def test_deterministic_sharding_and_urls(self) -> None:
        items_a = [
            {"id": f"plugin-{i:03d}", "zip_name": f"plugin-{i:03d}-1.0.0.zip"}
            for i in range(115)
        ]
        items_b = list(reversed([dict(x) for x in items_a]))

        shards_a = sdp.assign_plugin_shards(
            items_a,
            index_tag="plugins-catalog",
            github_repo="Hukerr/lindeck",
            gitcode_repo="alltogether/lindeck",
            max_per_shard=40,
        )
        shards_b = sdp.assign_plugin_shards(
            items_b,
            index_tag="plugins-catalog",
            github_repo="Hukerr/lindeck",
            gitcode_repo="alltogether/lindeck",
            max_per_shard=40,
        )

        self.assertEqual(
            list(shards_a.keys()),
            ["plugins-catalog-s1", "plugins-catalog-s2", "plugins-catalog-s3"],
        )
        self.assertEqual(len(shards_a["plugins-catalog-s1"]), 40)
        self.assertEqual(len(shards_a["plugins-catalog-s2"]), 40)
        self.assertEqual(len(shards_a["plugins-catalog-s3"]), 35)
        for st, members in shards_a.items():
            self.assertLessEqual(len(members), sdp.MAX_ZIPS_PER_SHARD)
            for m in members:
                self.assertEqual(m["shard_tag"], st)
                self.assertEqual(
                    m["download_url_gitcode"],
                    f"https://gitcode.com/alltogether/lindeck/releases/download/{st}/{m['zip_name']}",
                )
                self.assertEqual(
                    m["download_url_github"],
                    f"https://github.com/Hukerr/lindeck/releases/download/{st}/{m['zip_name']}",
                )

        map_a = {x["id"]: x["shard_tag"] for x in items_a}
        map_b = {x["id"]: x["shard_tag"] for x in items_b}
        self.assertEqual(map_a, map_b)

    def test_plan_sharded_uploads_orders_i18n_before_catalog_and_keeps_index_zip_free(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            plugins = []
            for i in range(42):
                pid = f"plug-{i:02d}"
                zname = f"{pid}-1.0.0.zip"
                (root / zname).write_bytes(b"PK\x05\x06" + b"\x00" * 18)
                plugins.append({"id": pid, "zip_name": zname})

            shards = sdp.assign_plugin_shards(plugins, index_tag="plugins-catalog")
            (root / "i18n-packs.json").write_text('{"schema_version":1,"packs":[]}\n', encoding="utf-8")
            (root / "PluginLoader-stable").write_bytes(make_valid_x86_64_elf())
            (root / "PluginLoader-prerelease").write_bytes(make_valid_x86_64_elf())
            (root / "ATTRIBUTION.md").write_text("# Attribution\n", encoding="utf-8")
            (root / "PLUGINS_SHA256SUMS.txt").write_text("00  plugins-catalog.json\n", encoding="utf-8")
            (root / "plugins-catalog.json").write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "tag": "plugins-catalog",
                        "shard_tags": list(shards.keys()),
                        "plugins": plugins,
                    }
                ),
                encoding="utf-8",
            )

            _, planned_shards, index_files = sdp.plan_sharded_release_uploads(
                root, "plugins-catalog"
            )
            self.assertEqual(list(planned_shards.keys()), ["plugins-catalog-s1", "plugins-catalog-s2"])
            self.assertEqual(len(planned_shards["plugins-catalog-s1"]), 40)
            self.assertEqual(len(planned_shards["plugins-catalog-s2"]), 2)

            index_names = [p.name for p in index_files]
            self.assertFalse(any(n.endswith(".zip") for n in index_names))
            self.assertIn("i18n-packs.json", index_names)
            self.assertIn("PluginLoader-stable", index_names)
            self.assertIn("PluginLoader-prerelease", index_names)
            self.assertLess(
                index_names.index("i18n-packs.json"),
                index_names.index("plugins-catalog.json"),
            )
            self.assertEqual(index_names[-1], "plugins-catalog.json")


class FiveWayI18nDetectorTests(unittest.TestCase):
    def setUp(self) -> None:
        self.sample_packs = [
            {
                "schema_version": 1,
                "id": "decky-lsfg-vk",
                "match_dirs": ["Decky LSFG-VK", "decky-lsfg-vk"],
                "match_names": ["Decky LSFG-VK"],
                "mode": "js_ui_literals",
                "min_matches": 2,
                "entries": [
                    {"ctx": "prop", "key": "label", "en": "Enable Frame Generation", "zh": "启用补帧"},
                    {"ctx": "prop", "key": "label", "en": "Multiplier", "zh": "补帧倍率"},
                ],
            },
            {
                "schema_version": 1,
                "id": "hltb-for-deck",
                "match_dirs": ["hltb-for-deck"],
                "match_names": ["HLTB for Deck"],
                "mode": "js_ui_literals",
                "min_matches": 2,
                "entries": [
                    {"ctx": "text", "en": "Main Story", "zh": "主线时长"},
                    {"ctx": "text", "en": "Completionist", "zh": "全收集"},
                ],
            },
            {
                "schema_version": 1,
                "id": "wine-cellar",
                "match_dirs": ["decky-wine-cellar"],
                "match_names": ["Wine Cellar"],
                "mode": "js_ui_literals",
                "min_matches": 1,
                "entries": [
                    {"ctx": "text", "en": "Install Tool", "zh": "安装兼容层"},
                ],
            },
        ]

    def test_detects_external_gettext_mo_as_native_zh(self) -> None:
        mo_bytes = b"\xde\x12\x04\x95" + (b"\x00" * 512)
        z = make_plugin_zip(
            "PowerTools",
            {"name": "PowerTools", "version": "2.0.3"},
            "export default function() { return init_tr(navigator.languages[0]); }",
            extra_files={"translations/zh-CN.mo": mo_bytes},
        )
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "powertools", "PowerTools", "PowerTools", self.sample_packs
        )
        self.assertEqual(status, "native_zh")
        self.assertEqual(count, 0)

    def test_detects_external_zh_json_but_rejects_english_stub_json(self) -> None:
        zh_json = json.dumps(
            {
                "s1": "启用功耗限制",
                "s2": "关闭睿频加速",
                "s3": "保存当前设置",
                "s4": "重置默认配置",
                "s5": "电池模式功耗",
                "s6": "插电模式功耗",
            },
            ensure_ascii=False,
        )
        z_zh = make_plugin_zip(
            "SimpleDeckyTDP",
            {"name": "SimpleDeckyTDP", "version": "1.0.8"},
            "console.log('ok');",
            extra_files={"locales/zh-CN.json": zh_json},
        )
        status_zh, _, _ = sdp.detect_zip_i18n_status(
            z_zh, "simple-decky-tdp", "SimpleDeckyTDP", "SimpleDeckyTDP", self.sample_packs
        )
        self.assertEqual(status_zh, "native_zh")

        en_stub = json.dumps({"s1": "Enable", "s2": "Disable", "s3": "Save"})
        z_en = make_plugin_zip(
            "StubPlugin",
            {"name": "StubPlugin", "version": "1.0.0"},
            "console.log('ok');",
            extra_files={"locales/zh-CN.json": en_stub},
        )
        status_en, _, _ = sdp.detect_zip_i18n_status(
            z_en, "stub-plugin", "StubPlugin", "StubPlugin", self.sample_packs
        )
        self.assertEqual(status_en, "english_only")

    def test_detects_steam_m_map_tokens_delegation(self) -> None:
        js = "\n".join(
            [
                "const a = LocalizationManager.m_mapTokens.get('Settings_Bluetooth_Title');",
                "const b = LocalizationManager.m_mapTokens.get('Settings_Bluetooth_Pair');",
                "const c = LocalizationManager.m_mapTokens.get('Settings_Bluetooth_Connect');",
                "const d = LocalizationManager.m_mapTokens.get('Settings_Bluetooth_Disconnect');",
                "const e = LocalizationManager.m_mapTokens.get('Settings_Bluetooth_Devices');",
                "const f = LocalizationManager.m_mapTokens.get('Settings_Bluetooth_Forget');",
            ]
        )
        z = make_plugin_zip("Bluetooth", {"name": "Bluetooth", "version": "3.1.1"}, js)
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "bluetooth", "Bluetooth", "Bluetooth", self.sample_packs
        )
        self.assertEqual(status, "steam_tokens")
        self.assertEqual(count, 0)

    def test_japanese_kanji_trap_does_not_false_positive_native_zh(self) -> None:
        # Simulates Decky LSFG-VK v0.14.4 with ja.json (Kana + pure Kanji labels) and NO zh.json
        js = """
        const steam_language_map = { schinese: "简体中文", japanese: "日本語" };
        const ja = {
          k1: "設定", k2: "詳細情報", k3: "自動", k4: "削除",
          k5: "有効", k6: "無効", k7: "音量", k8: "保存",
          k9: "倍率", k10: "再起動", k11: "基本設定", k12: "性能",
          h1: "フレーム生成を有効にする", h2: "パフォーマンスモード",
          h3: "ゲームごとに設定を保存します", h4: "バージョン情報を表示",
          h5: "キャンセルして戻る", h6: "アップデートを確認する"
        };
        const ui = { label: "Enable Frame Generation", second: "Multiplier" };
        """
        z = make_plugin_zip("Decky LSFG-VK", {"name": "Decky LSFG-VK", "version": "0.14.4"}, js)
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "decky-lsfg-vk", "Decky LSFG-VK", "Decky LSFG-VK", self.sample_packs
        )
        self.assertEqual(status, "patch_available")
        self.assertEqual(count, 2)

    def test_empty_zh_cn_english_stub_trap_does_not_false_positive(self) -> None:
        # Simulates HLTB for Deck v2.0.12 where var zhCn exists but has 100% English values
        js = """
        var zhCn = {
          mainStory: "Main Story",
          completionist: "Completionist",
          hideView: "Hide View",
          language: "中文"
        };
        """
        z = make_plugin_zip("hltb-for-deck", {"name": "HLTB for Deck", "version": "2.0.12"}, js)
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "hltb-for-deck", "hltb-for-deck", "HLTB for Deck", self.sample_packs
        )
        self.assertEqual(status, "patch_available")
        self.assertEqual(count, 2)

    def test_jsdoc_comment_cjk_trap_does_not_false_positive(self) -> None:
        # Simulates Wine Cellar v0.2.1 with CJK strings strictly inside JS comments
        js = """
        /**
         * Example locale array: ['中文', '设置', '启用', '禁用', '关闭', '开启', '加载', '插件', '菜单', '显示', '隐藏', '删除']
         */
        // 更多中文注释：重置 恢复 清理 保存 确认 取消 选择 默认 语言 网络 游戏 存档
        const btn = { children: "Install Tool" };
        """
        z = make_plugin_zip(
            "decky-wine-cellar", {"name": "Wine Cellar", "version": "0.2.1"}, js
        )
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "wine-cellar", "decky-wine-cellar", "Wine Cellar", self.sample_packs
        )
        self.assertEqual(status, "patch_available")
        self.assertEqual(count, 1)

    def test_unicode_escaped_zh_literals_detect_native_zh(self) -> None:
        # Simulates Decky Guide v1.0.0 using \uXXXX escapes for Simplified Chinese UI strings
        zh_terms = [
            "启用攻略插件",
            "关闭自动刷新",
            "搜索游戏攻略",
            "加载章节列表",
            "保存阅读进度",
            "重置插件设置",
            "网络直连正常",
            "清理本地缓存",
            "显示图文目录",
        ]
        escaped = [
            "".join(f"\\u{ord(c):04x}" for c in term) for term in zh_terms
        ]
        js = "const labels = [" + ", ".join(f'"{e}"' for e in escaped) + "];"
        z = make_plugin_zip("decky-guide", {"name": "Decky Guide", "version": "1.0.0"}, js)
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "decky-guide", "decky-guide", "Decky Guide", self.sample_packs
        )
        self.assertEqual(status, "native_zh")
        self.assertEqual(count, 0)

    def test_korean_hangul_excluded_from_native_zh(self) -> None:
        js = """
        const ko = [
          "설정 열기", "플러그인 활성화", "네트워크 연결", "게임 저장",
          "화면 밝기", "음량 조절", "배터리 상태", "언어 선택", "자동 업데이트"
        ];
        """
        z = make_plugin_zip("KoreanOnly", {"name": "KoreanOnly", "version": "1.0.0"}, js)
        status, count, _ = sdp.detect_zip_i18n_status(
            z, "korean-only", "KoreanOnly", "KoreanOnly", self.sample_packs
        )
        self.assertEqual(status, "english_only")
        self.assertEqual(count, 0)


class LoaderI18nAndAttributionTests(unittest.TestCase):
    def test_load_i18n_packs_missing_dir_returns_empty(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            missing = Path(td) / "does-not-exist"
            packs = sdp.load_i18n_packs(missing)
            self.assertEqual(packs, [])
            compiled = json.loads(
                sdp.compile_i18n_packs_bundle(packs, "2026-12-12T00:00:00Z").decode("utf-8")
            )
            self.assertEqual(compiled["schema_version"], 1)
            self.assertEqual(compiled["pack_count"], 0)
            self.assertEqual(compiled["packs"], [])

    def test_validate_x86_64_elf(self) -> None:
        sdp.validate_x86_64_elf(make_valid_x86_64_elf())
        with self.assertRaises(ValueError):
            sdp.validate_x86_64_elf(b"not an elf" * 20)
        with self.assertRaises(ValueError):
            sdp.validate_x86_64_elf(b"\x7fELF" + b"\x00" * 10)
        arm64 = bytearray(make_valid_x86_64_elf())
        arm64[18:20] = (0xB7).to_bytes(2, "little")  # EM_AARCH64
        with self.assertRaises(ValueError):
            sdp.validate_x86_64_elf(bytes(arm64))

    def test_gitmodules_and_osi_license_detection(self) -> None:
        sample_gm = """
[submodule "plugins/Decky Localsend"]
\tpath = plugins/Decky Localsend
\turl = https://github.com/MoYoez/decky-localsend.git
[submodule "plugins/PowerTools"]
\tpath = plugins/PowerTools
\turl = git@gitlab.com:NGnius/PowerTools.git
"""
        parsed = sdp.parse_gitmodules(sample_gm)
        self.assertEqual(
            sdp.lookup_gitmodules_repo(parsed, "Decky Localsend", "decky-localsend"),
            "https://github.com/MoYoez/decky-localsend",
        )
        self.assertEqual(
            sdp.lookup_gitmodules_repo(parsed, "PowerTools", "PowerTools"),
            "https://gitlab.com/NGnius/PowerTools",
        )

        mit_zip = make_plugin_zip(
            "SamplePlugin",
            {"name": "SamplePlugin", "version": "1.0.0"},
            "export default {};",
            extra_files={
                "LICENSE": "MIT License\nPermission is hereby granted, free of charge, to any person obtaining a copy to deal in the software without restriction."
            },
        )
        self.assertEqual(sdp.detect_osi_license_from_zip(mit_zip), "MIT")

        prop_zip = make_plugin_zip(
            "ClosedPlugin",
            {"name": "ClosedPlugin", "version": "1.0.0"},
            "export default {};",
            extra_files={"package.json": json.dumps({"license": "UNLICENSED"})},
        )
        self.assertIsNone(sdp.detect_osi_license_from_zip(prop_zip))

    def test_attribution_full_and_release_body_under_30kib(self) -> None:
        plugins = []
        refs = {}
        for i in range(150):
            pid = f"plugin-{i:03d}"
            plugins.append(
                {
                    "id": pid,
                    "name": f"Example Decky Plugin {i:03d}",
                    "version": "1.2.3",
                    "cn_network_tier": "direct",
                    "i18n_status": "patch_available",
                    "license": "BSD-3-Clause",
                    "author": "CommunityAuthor",
                    "upstream_url": f"https://github.com/example-org/decky-plugin-{i:03d}",
                    "zip_name": f"{pid}-1.2.3.zip",
                    "sha256": f"{i:064x}",
                }
            )
            refs[pid] = "decky-store:1.2.3 (abcdef012345)"

        shards = sdp.assign_plugin_shards(plugins, index_tag="plugins-catalog")
        loader_meta = {
            "license": "GPL-2.0",
            "upstream_url": "https://github.com/SteamDeckHomebrew/decky-loader",
            "stable": {
                "version": "v3.3.1",
                "asset_name": "PluginLoader-stable",
                "size_bytes": 35277600,
                "sha256": "a" * 64,
                "source_url": "https://github.com/SteamDeckHomebrew/decky-loader/archive/refs/tags/v3.3.1.tar.gz",
            },
            "prerelease": {
                "version": "v4.0.0-pre2",
                "asset_name": "PluginLoader-prerelease",
                "size_bytes": 35325176,
                "sha256": "b" * 64,
                "source_url": "https://github.com/SteamDeckHomebrew/decky-loader/archive/refs/tags/v4.0.0-pre2.tar.gz",
            },
        }
        attr_md = sdp.render_attribution_md(
            generated_at="2026-12-12T08:00:00Z",
            tag="plugins-catalog",
            plugin_entries=plugins,
            upstream_refs=refs,
            decky_loader_meta=loader_meta,
            shard_tags=list(shards.keys()),
            i18n_pack_count=30,
        )
        # Full ATTRIBUTION.md holds all 150 plugins + GPL-2.0 Decky Loader credit (exceeds 30 KiB!)
        self.assertGreater(len(attr_md.encode("utf-8")), 30_000)
        self.assertIn("SteamDeckHomebrew/decky-loader", attr_md)
        self.assertIn("GPL-2.0", attr_md)
        self.assertIn("plugin-149", attr_md)

        catalog_doc = {
            "schema_version": 1,
            "generated_at": "2026-12-12T08:00:00Z",
            "tag": "plugins-catalog",
            "shard_tags": list(shards.keys()),
            "i18n_packs": {"pack_count": 30},
            "decky_loader": loader_meta,
            "plugins": plugins,
        }
        index_body = sdp.render_release_notes_summary(catalog_doc)
        shard_body = sdp.render_release_notes_summary(
            catalog_doc, shard_tag="plugins-catalog-s1", shard_zip_count=40
        )
        self.assertLess(len(index_body.encode("utf-8")), 30_000)
        self.assertLess(len(shard_body.encode("utf-8")), 30_000)
        self.assertIn("ATTRIBUTION.md", index_body)
        self.assertIn("PLUGINS_SHA256SUMS.txt", index_body)
        self.assertIn("PluginLoader-stable", index_body)


class ShardedGitCodeSyncOrderTests(unittest.TestCase):
    def test_sharded_gitcode_sync_order_and_single_restore(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            plugins = []
            for i in range(45):
                pid = f"p-{i:02d}"
                zname = f"{pid}-1.0.0.zip"
                (root / zname).write_bytes(f"zip-payload-{i}".encode("utf-8"))
                plugins.append({"id": pid, "zip_name": zname})

            shards = sdp.assign_plugin_shards(plugins, index_tag="plugins-catalog")
            (root / "i18n-packs.json").write_text('{"schema_version":1,"packs":[]}\n', encoding="utf-8")
            (root / "PluginLoader-stable").write_bytes(make_valid_x86_64_elf())
            (root / "ATTRIBUTION.md").write_text("# Attr\n", encoding="utf-8")
            (root / "PLUGINS_SHA256SUMS.txt").write_text("deadbeef  plugins-catalog.json\n", encoding="utf-8")
            cat_path = root / "plugins-catalog.json"
            cat_path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "tag": "plugins-catalog",
                        "shard_tags": list(shards.keys()),
                        "plugins": plugins,
                    }
                ),
                encoding="utf-8",
            )
            cat_sha = sdp.sha256_file(cat_path)
            unchanged_zip_sha = sdp.sha256_file(root / "p-00-1.0.0.zip")
            unchanged_zip_size = (root / "p-00-1.0.0.zip").stat().st_size

            events: list[tuple[str, str, str]] = []

            def fake_ensure(owner_repo: str, tag: str, token: str, body: str, release_name: str = "") -> dict:
                self.assertLess(len(body.encode("utf-8")), 30_000)
                events.append(("ensure", tag, ""))
                if tag == "plugins-catalog-s1":
                    return {
                        "id": 101,
                        "assets": [
                            {
                                "id": 1,
                                "name": "p-00-1.0.0.zip",
                                "digest": f"sha256:{unchanged_zip_sha}",
                                "size": unchanged_zip_size,
                            }
                        ],
                    }
                if tag == "plugins-catalog":
                    return {
                        "id": 100,
                        "assets": [{"id": 999, "name": "legacy-old-1.0.0.zip", "size": 10}],
                    }
                return {"id": 102, "assets": []}

            def fake_req_url(owner_repo: str, tag: str, filename: str, token: str) -> tuple[str, dict]:
                events.append(("upload", tag, filename))
                return f"https://upload.example.invalid/{tag}/{filename}", {}

            def fake_api(method: str, url: str, token: str, payload=None, retries=2):
                if method == "GET" and "/releases/tags/plugins-catalog" in url:
                    return 200, json.dumps(
                        {
                            "id": 100,
                            "assets": [
                                {"id": 999, "name": "legacy-old-1.0.0.zip", "size": 10},
                                {
                                    "id": 1000,
                                    "name": "plugins-catalog.json",
                                    "digest": f"sha256:{cat_sha}",
                                    "size": cat_path.stat().st_size,
                                },
                            ],
                        }
                    )
                if method == "DELETE":
                    events.append(("delete", url, ""))
                    return 204, ""
                return 200, "{}"

            restore_calls: list[str] = []

            def fake_restore(owner_repo: str, token: str) -> None:
                restore_calls.append(owner_repo)
                events.append(("restore_latest", owner_repo, ""))

            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "test-token"}),
                mock.patch.object(sdp, "ensure_gitcode_prerelease", side_effect=fake_ensure),
                mock.patch.object(sdp, "request_gitcode_upload_url", side_effect=fake_req_url),
                mock.patch.object(sdp, "upload_file_via_curl"),
                mock.patch.object(sdp, "gitcode_api_request", side_effect=fake_api),
                mock.patch.object(sdp, "restore_gitcode_latest_semver_release", side_effect=fake_restore),
                mock.patch.object(sdp.time, "sleep"),
            ):
                sdp.sync_directory_to_gitcode(root, "alltogether/lindeck", "plugins-catalog")

            uploads = [(tag, fname) for kind, tag, fname in events if kind == "upload"]
            # p-00-1.0.0.zip was unchanged so skipped; 39 uploaded to s1 + 5 to s2
            self.assertNotIn(("plugins-catalog-s1", "p-00-1.0.0.zip"), uploads)
            s1_uploads = [f for t, f in uploads if t == "plugins-catalog-s1"]
            s2_uploads = [f for t, f in uploads if t == "plugins-catalog-s2"]
            idx_uploads = [f for t, f in uploads if t == "plugins-catalog"]
            self.assertEqual(len(s1_uploads), 39)
            self.assertEqual(len(s2_uploads), 5)

            # Index uploads happen AFTER all shard uploads, i18n-packs.json BEFORE plugins-catalog.json
            last_shard_pos = max(i for i, (t, _) in enumerate(uploads) if t != "plugins-catalog")
            first_idx_pos = min(i for i, (t, _) in enumerate(uploads) if t == "plugins-catalog")
            self.assertLess(last_shard_pos, first_idx_pos)
            self.assertLess(
                idx_uploads.index("i18n-packs.json"),
                idx_uploads.index("plugins-catalog.json"),
            )
            self.assertEqual(idx_uploads[-1], "plugins-catalog.json")

            # Legacy zip on index tag pruned AFTER plugins-catalog.json upload
            cat_upload_ev = events.index(("upload", "plugins-catalog", "plugins-catalog.json"))
            del_evs = [i for i, e in enumerate(events) if e[0] == "delete" and "999" in e[1]]
            self.assertTrue(del_evs)
            self.assertGreater(del_evs[0], cat_upload_ev)

            # restore_gitcode_latest_semver_release called ONCE at the very end
            self.assertEqual(restore_calls, ["alltogether/lindeck"])
            self.assertEqual(events[-1][0], "restore_latest")


class EndToEndBuildCatalogTests(unittest.TestCase):
    def test_build_catalog_hybrid_layers_companion_i18n_and_decky_loader(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            out_dir = root / "dist-plugins"
            packs_dir = root / "packs"
            packs_dir.mkdir()

            # Write a real curated pack for wine-cellar
            (packs_dir / "wine-cellar.json").write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "id": "wine-cellar",
                        "match_dirs": ["decky-wine-cellar"],
                        "match_names": ["Wine Cellar"],
                        "mode": "js_ui_literals",
                        "min_matches": 1,
                        "entries": [
                            {"ctx": "text", "en": "Install Tool", "zh": "安装兼容层"},
                            {"ctx": "text", "en": "Manage Tools", "zh": "管理兼容层"},
                        ],
                    },
                    ensure_ascii=False,
                ),
                encoding="utf-8",
            )

            # Local first-party LinDeck Companion zip
            companion_zip_bytes = make_plugin_zip(
                "LinDeckCompanion",
                {"name": "LinDeck 助手", "author": "LinDeck", "version": "1.0.0", "flags": ["root"]},
                'const ui = ["无线网络切换","模组开关管理","已连接网络","扫描附近热点","断开当前连接","连接隐藏网络","刷新模组列表","启用选中模组","游戏运行中已锁定"];',
                extra_files={"LICENSE": "MIT License\nPermission is hereby granted, free of charge, to any person obtaining a copy to deal in the software without restriction."},
            )
            companion_zip_path = root / "LinDeckCompanion-1.0.0.zip"
            companion_zip_path.write_bytes(companion_zip_bytes)

            # Synthetic store zips
            wc_zip = make_plugin_zip(
                "decky-wine-cellar",
                {"name": "Wine Cellar", "author": "FlashyReese", "version": "0.2.1"},
                '/* ["中文","设置","启用","禁用","关闭","开启","加载","插件","菜单"] */ const a = "Install Tool"; const b = "Manage Tools";',
                extra_files={"package.json": json.dumps({"license": "MIT"})},
            )
            l2_ok_zip = make_plugin_zip(
                "SimpleTimer",
                {"name": "Simple Timer", "author": "CommunityDev", "version": "1.1.0"},
                'const a = { label: "Start Timer" };',
                extra_files={"package.json": json.dumps({"license": "MIT"})},
            )
            l2_nolic_zip = make_plugin_zip(
                "ClosedWidget",
                {"name": "Closed Widget", "author": "Someone", "version": "1.0.0"},
                'const a = { label: "Hello" };',
                extra_files={"package.json": json.dumps({"license": "PROPRIETARY"})},
            )

            wc_sha = sdp.sha256_bytes(wc_zip)
            l2_ok_sha = sdp.sha256_bytes(l2_ok_zip)
            l2_nolic_sha = sdp.sha256_bytes(l2_nolic_zip)

            fake_store_index = {
                "wine cellar": {
                    "name": "Wine Cellar",
                    "author": "FlashyReese",
                    "description": "Manage Proton-GE compat tools",
                    "visible": True,
                    "downloads": 254417,
                    "versions": [{"name": "0.2.1", "hash": wc_sha}],
                },
                "simple timer": {
                    "name": "Simple Timer",
                    "author": "CommunityDev",
                    "description": "Lightweight local countdown timer",
                    "visible": True,
                    "downloads": 8200,
                    "versions": [{"name": "1.1.0", "hash": l2_ok_sha}],
                },
                "closed widget": {
                    "name": "Closed Widget",
                    "author": "Someone",
                    "description": "Unlicensed widget",
                    "visible": True,
                    "downloads": 500,
                    "versions": [{"name": "1.0.0", "hash": l2_nolic_sha}],
                },
                "decky clash": {
                    "name": "Decky Clash",
                    "description": "Clash proxy manager",
                    "visible": True,
                    "downloads": 99999,
                    "versions": [{"name": "1.0.0", "hash": l2_ok_sha}],
                },
                "decky-framegen": {
                    "name": "Decky-Framegen",
                    "description": "OptiScaler framegen",
                    "visible": True,
                    "downloads": 88888,
                    "versions": [{"name": "1.0.0", "hash": l2_ok_sha}],
                },
                "vibrantdeck": {
                    "name": "vibrantDeck",
                    "description": "Obsolete saturation",
                    "visible": True,
                    "downloads": 530000,
                    "versions": [{"name": "1.0.0", "hash": l2_ok_sha}],
                },
            }

            stable_elf = make_valid_x86_64_elf(256)
            pre_elf = make_valid_x86_64_elf(320)
            stable_sha = sdp.sha256_bytes(stable_elf)
            pre_sha = sdp.sha256_bytes(pre_elf)

            fake_loader_releases = [
                {
                    "tag_name": "v4.0.0-pre2",
                    "draft": False,
                    "prerelease": True,
                    "published_at": "2026-12-04T06:39:00Z",
                    "assets": [
                        {
                            "name": "PluginLoader",
                            "size": len(pre_elf),
                            "digest": f"sha256:{pre_sha}",
                            "browser_download_url": "https://github.com/SteamDeckHomebrew/decky-loader/releases/download/v4.0.0-pre2/PluginLoader",
                        }
                    ],
                },
                {
                    "tag_name": "v3.3.1",
                    "draft": False,
                    "prerelease": False,
                    "published_at": "2026-10-27T04:26:19Z",
                    "assets": [
                        {
                            "name": "PluginLoader",
                            "size": len(stable_elf),
                            "digest": f"sha256:{stable_sha}",
                            "browser_download_url": "https://github.com/SteamDeckHomebrew/decky-loader/releases/download/v3.3.1/PluginLoader",
                        }
                    ],
                },
            ]

            def fake_http_get_bytes(url: str, headers=None, timeout=60, retries=2, max_bytes=sdp.MAX_ZIP_BYTES) -> bytes:
                if wc_sha in url:
                    return wc_zip
                if l2_ok_sha in url:
                    return l2_ok_zip
                if l2_nolic_sha in url:
                    return l2_nolic_zip
                if "v3.3.1/PluginLoader" in url:
                    return stable_elf
                if "v4.0.0-pre2/PluginLoader" in url:
                    return pre_elf
                raise RuntimeError(f"Unexpected URL in mock: {url}")

            def fake_http_get_json(url: str, headers=None, timeout=30):
                if "decky-loader/releases" in url:
                    return fake_loader_releases
                raise RuntimeError(f"Unexpected JSON URL in mock: {url}")

            subset_curated = tuple(
                p for p in sdp.CURATED_PLUGINS if p.id in ("lindeck-companion", "wine-cellar")
            )

            with (
                mock.patch.object(sdp, "CURATED_PLUGINS", subset_curated),
                mock.patch.object(sdp, "fetch_decky_store_index", return_value=fake_store_index),
                mock.patch.object(
                    sdp,
                    "fetch_decky_db_gitmodules",
                    return_value={"simpletimer": "https://github.com/CommunityDev/SimpleTimer"},
                ),
                mock.patch.object(sdp, "http_get_bytes", side_effect=fake_http_get_bytes),
                mock.patch.object(sdp, "http_get_json", side_effect=fake_http_get_json),
            ):
                sdp.build_catalog(
                    output_dir=out_dir,
                    tag="plugins-catalog",
                    min_plugins=3,
                    github_token="",
                    github_repo="Hukerr/lindeck",
                    gitcode_repo="alltogether/lindeck",
                    local_companion_zip=companion_zip_path,
                    i18n_packs_dir=packs_dir,
                    enable_store_auto_ingest=True,
                    skip_decky_loader=False,
                )

            catalog = json.loads((out_dir / "plugins-catalog.json").read_text(encoding="utf-8"))
            by_id = {p["id"]: p for p in catalog["plugins"]}

            # Exactly 3 plugins: lindeck-companion, wine-cellar, simple-timer
            # Blocked (Decky Clash, Decky-Framegen), skipped (vibrantDeck), unlicensed (Closed Widget) excluded!
            self.assertEqual(set(by_id.keys()), {"lindeck-companion", "wine-cellar", "simple-timer"})

            self.assertTrue(by_id["lindeck-companion"]["is_first_party"])
            self.assertEqual(by_id["lindeck-companion"]["i18n_status"], "native_zh")

            self.assertEqual(by_id["wine-cellar"]["downloads"], 254417)
            self.assertIn("红酒杯", by_id["wine-cellar"]["aliases"])
            self.assertEqual(by_id["wine-cellar"]["i18n_status"], "patch_available")
            self.assertEqual(by_id["wine-cellar"]["i18n_entry_count"], 2)
            self.assertEqual(by_id["wine-cellar"]["shard_tag"], "plugins-catalog-s1")

            self.assertEqual(by_id["simple-timer"]["license"], "MIT")
            self.assertEqual(
                by_id["simple-timer"]["upstream_url"],
                "https://github.com/CommunityDev/SimpleTimer",
            )
            self.assertEqual(by_id["simple-timer"]["i18n_status"], "english_only")

            # Verify Decky Loader mirror outputs & metadata
            self.assertTrue((out_dir / "PluginLoader-stable").is_file())
            self.assertTrue((out_dir / "PluginLoader-prerelease").is_file())
            self.assertEqual(catalog["decky_loader"]["license"], "GPL-2.0")
            self.assertEqual(catalog["decky_loader"]["stable"]["version"], "v3.3.1")
            self.assertEqual(catalog["decky_loader"]["stable"]["sha256"], stable_sha)
            self.assertEqual(catalog["decky_loader"]["prerelease"]["version"], "v4.0.0-pre2")
            self.assertEqual(catalog["decky_loader"]["prerelease"]["sha256"], pre_sha)

            # Verify i18n-packs.json & SHA256SUMS & ATTRIBUTION
            i18n_bundle = json.loads((out_dir / "i18n-packs.json").read_text(encoding="utf-8"))
            self.assertEqual(i18n_bundle["pack_count"], 1)
            self.assertEqual(catalog["i18n_packs"]["pack_count"], 1)
            self.assertEqual(
                catalog["i18n_packs"]["sha256"],
                sdp.sha256_file(out_dir / "i18n-packs.json"),
            )
            sums_text = (out_dir / "PLUGINS_SHA256SUMS.txt").read_text(encoding="utf-8")
            self.assertIn("plugins-catalog.json", sums_text)
            self.assertIn("i18n-packs.json", sums_text)
            self.assertIn("PluginLoader-stable", sums_text)
            self.assertIn("PluginLoader-prerelease", sums_text)
            attr_text = (out_dir / "ATTRIBUTION.md").read_text(encoding="utf-8")
            self.assertIn("SteamDeckHomebrew/decky-loader", attr_text)
            self.assertIn("GPL-2.0", attr_text)

    def test_repo_i18n_packs_validate_when_present(self) -> None:
        real_packs_dir = REPO_ROOT / "i18n" / "decky-packs"
        if real_packs_dir.is_dir():
            packs = sdp.load_i18n_packs(real_packs_dir)
            self.assertGreater(len(packs), 0)


class WorkflowInvariantsTests(unittest.TestCase):
    def test_workflow_never_uses_secrets_in_if_and_builds_companion(self) -> None:
        wf_path = REPO_ROOT / ".github" / "workflows" / "sync-decky-plugins.yml"
        text = wf_path.read_text(encoding="utf-8")
        for lineno, line in enumerate(text.splitlines(), start=1):
            if re.match(r"^\s*if\s*:", line):
                self.assertNotIn(
                    "secrets.",
                    line,
                    f"Line {lineno} must not reference secrets.* inside an if: expression",
                )
        self.assertIn("node-version: 22", text)
        self.assertIn("pnpm/action-setup", text)
        self.assertIn("pnpm install --frozen-lockfile", text)
        self.assertIn("pnpm run build", text)
        self.assertIn("npx tsc --noEmit", text)
        self.assertIn("package_plugin.py --verify", text)
        self.assertIn("decky-companion/tests", text)
        self.assertIn("scripts/test_sync_decky_plugins.py", text)
        self.assertIn("--local-companion-zip", text)
        self.assertIn("--sync-github", text)
        self.assertIn("--sync-gitcode", text)
        self.assertLess(
            text.index("--sync-gitcode"),
            text.index("--sync-github"),
            "GitCode sync must run before GitHub publish so both platforms receive identical manifests",
        )


class GitCodeResilienceTests(unittest.TestCase):
    def test_request_gitcode_upload_url_preserves_non_400_error_without_legacy_fallback(self) -> None:
        calls: list[str] = []

        def fake_req(method: str, url: str, token: str, payload=None, retries: int = 5):
            calls.append(url)
            return 429, '{"error_message":"rate limit exceeded"}'

        with mock.patch.object(sdp, "gitcode_api_request", side_effect=fake_req):
            with self.assertRaises(RuntimeError) as ctx:
                sdp.request_gitcode_upload_url(
                    "alltogether/lindeck", "plugins-catalog-s3", "speed-test-1.0.2.zip", "tok"
                )

        # Must NOT have called legacy ?name= fallback on HTTP 429
        self.assertEqual(len(calls), 1)
        self.assertIn("file_name=speed-test-1.0.2.zip", calls[0])
        msg = str(ctx.exception)
        self.assertIn("HTTP 429 (file_name)", msg)
        self.assertIn("rate limit exceeded", msg)
        self.assertNotIn("(name)", msg)

    def test_request_gitcode_upload_url_falls_back_only_on_400_and_preserves_both_errors(self) -> None:
        calls: list[str] = []

        def fake_req(method: str, url: str, token: str, payload=None, retries: int = 5):
            calls.append(url)
            if "file_name=" in url:
                return 400, '{"error_message":"unknown param file_name"}'
            return 400, '{"error_message":"missing file_name"}'

        with mock.patch.object(sdp, "gitcode_api_request", side_effect=fake_req):
            with self.assertRaises(RuntimeError) as ctx:
                sdp.request_gitcode_upload_url(
                    "alltogether/lindeck", "plugins-catalog-s3", "demo-1.0.0.zip", "tok"
                )

        self.assertEqual(len(calls), 2)
        self.assertIn("file_name=", calls[0])
        self.assertIn("name=", calls[1])
        msg = str(ctx.exception)
        self.assertIn("HTTP 400 (file_name)", msg)
        self.assertIn("legacy fallback: HTTP 400 (name)", msg)

    def test_gitcode_api_request_retries_429_with_retry_after(self) -> None:
        class FakeResp:
            status = 200

            def read(self) -> bytes:
                return b'{"ok":true}'

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

        err_429 = urllib.error.HTTPError(
            url="https://api.gitcode.com/api/v5/test",
            code=429,
            msg="Too Many Requests",
            hdrs={"Retry-After": "7"},
            fp=io.BytesIO(b'{"error":"slow down"}'),
        )
        sleep_calls: list[float] = []

        with (
            mock.patch.object(urllib.request, "urlopen", side_effect=[err_429, FakeResp()]),
            mock.patch.object(sdp.time, "sleep", side_effect=lambda s: sleep_calls.append(s)),
        ):
            status, body = sdp.gitcode_api_request(
                "GET", "https://api.gitcode.com/api/v5/test", "tok", retries=3
            )

        self.assertEqual(status, 200)
        self.assertEqual(body, '{"ok":true}')
        self.assertEqual(sleep_calls, [7.0])

    def test_sync_directory_to_gitcode_restores_latest_release_on_mid_sync_failure(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            asset_dir = Path(td)
            z1 = asset_dir / "alpha-1.0.0.zip"
            z1.write_bytes(b"PK\x03\x04dummy")
            cat = {
                "schema_version": 1,
                "tag": "plugins-catalog",
                "shard_tags": ["plugins-catalog-s1"],
                "plugins": [
                    {
                        "id": "alpha",
                        "name": "Alpha",
                        "version": "1.0.0",
                        "zip_name": "alpha-1.0.0.zip",
                        "shard_tag": "plugins-catalog-s1",
                        "sha256": sdp.sha256_file(z1),
                    }
                ],
            }
            (asset_dir / "plugins-catalog.json").write_text(json.dumps(cat), encoding="utf-8")
            (asset_dir / "PLUGINS_SHA256SUMS.txt").write_text(
                f"{sdp.sha256_file(z1)}  alpha-1.0.0.zip\n", encoding="utf-8"
            )
            (asset_dir / "ATTRIBUTION.md").write_text("# Attribution\n", encoding="utf-8")

            restored: list[tuple[str, str]] = []

            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "dummy-token"}),
                mock.patch.object(sdp, "ensure_gitcode_prerelease", return_value={"id": 1}),
                mock.patch.object(sdp, "reconcile_gitcode_attachments", return_value=[z1]),
                mock.patch.object(
                    sdp,
                    "request_gitcode_upload_url",
                    side_effect=RuntimeError("simulated mid-shard 429 failure"),
                ),
                mock.patch.object(
                    sdp,
                    "restore_gitcode_latest_semver_release",
                    side_effect=lambda repo, tok: restored.append((repo, tok)),
                ),
            ):
                with self.assertRaises(RuntimeError) as ctx:
                    sdp.sync_directory_to_gitcode(asset_dir, "alltogether/lindeck", "plugins-catalog")

            self.assertIn("simulated mid-shard 429 failure", str(ctx.exception))
            self.assertEqual(restored, [("alltogether/lindeck", "dummy-token")])

    def test_speed_test_in_skipped_store_names(self) -> None:
        self.assertIn("speed test", sdp.SKIPPED_STORE_NAMES)
        self.assertIn("speed-test", sdp.SKIPPED_STORE_NAMES)

    def test_request_gitcode_upload_url_raises_moderation_error_without_legacy_fallback(self) -> None:
        calls: list[str] = []

        def fake_req(method: str, url: str, token: str, payload=None, retries: int = 5):
            calls.append(url)
            return (
                400,
                '{"error_code":400,"error_message":"The content of 附件名称 violates the rules. Please modify it and submit again."}',
            )

        with mock.patch.object(sdp, "gitcode_api_request", side_effect=fake_req):
            with self.assertRaises(sdp.GitCodeModerationError) as ctx:
                sdp.request_gitcode_upload_url(
                    "alltogether/lindeck", "plugins-catalog-s3", "flagged-1.0.0.zip", "tok"
                )

        self.assertEqual(len(calls), 1)
        self.assertIn("violates the rules", str(ctx.exception))

    def test_sync_directory_to_gitcode_cleanly_skips_and_prunes_moderated_plugin(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            asset_dir = Path(td)
            z_good = asset_dir / "good-ok-1.0.0.zip"
            z_bad = asset_dir / "flagged-mod-1.0.0.zip"
            z_good.write_bytes(b"PK\x03\x04good-plugin")
            z_bad.write_bytes(b"PK\x03\x04flagged-plugin")

            cat = {
                "schema_version": 1,
                "tag": "plugins-catalog",
                "shard_tags": ["plugins-catalog-s1"],
                "plugins": [
                    {
                        "id": "good-ok",
                        "name": "Good OK",
                        "version": "1.0.0",
                        "zip_name": "good-ok-1.0.0.zip",
                        "shard_tag": "plugins-catalog-s1",
                        "sha256": sdp.sha256_file(z_good),
                    },
                    {
                        "id": "flagged-mod",
                        "name": "Flagged Mod",
                        "version": "1.0.0",
                        "zip_name": "flagged-mod-1.0.0.zip",
                        "shard_tag": "plugins-catalog-s1",
                        "sha256": sdp.sha256_file(z_bad),
                    },
                ],
            }
            cat_file = asset_dir / "plugins-catalog.json"
            cat_file.write_text(json.dumps(cat, indent=2) + "\n", encoding="utf-8")
            attr_file = asset_dir / "ATTRIBUTION.md"
            attr_file.write_text(
                "| Plugin | Asset |\n"
                "| Good OK | `good-ok-1.0.0.zip` |\n"
                "| Flagged Mod | `flagged-mod-1.0.0.zip` |\n",
                encoding="utf-8",
            )
            sums_file = asset_dir / "PLUGINS_SHA256SUMS.txt"
            sums_file.write_text(
                f"{sdp.sha256_file(cat_file)}  plugins-catalog.json\n"
                f"{sdp.sha256_file(attr_file)}  ATTRIBUTION.md\n"
                f"{sdp.sha256_file(z_good)}  good-ok-1.0.0.zip\n"
                f"{sdp.sha256_file(z_bad)}  flagged-mod-1.0.0.zip\n",
                encoding="utf-8",
            )

            uploaded_names: list[str] = []
            restored: list[str] = []

            def fake_upload_url(repo: str, tag: str, filename: str, token: str):
                if filename == "flagged-mod-1.0.0.zip":
                    raise sdp.GitCodeModerationError(
                        "GitCode moderation rejected attachment 'flagged-mod-1.0.0.zip': "
                        "HTTP 400 (file_name): The content of 附件名称 violates the rules."
                    )
                return f"https://obs.example.invalid/{tag}/{filename}", {}

            def fake_put(upload_url: str, headers: dict, file_path: Path):
                uploaded_names.append(file_path.name)

            def fake_verify_get(method: str, url: str, token: str, payload=None, retries: int = 5):
                # Return matching digest of the freshly pruned plugins-catalog.json
                cur_sha = sdp.sha256_file(cat_file)
                cur_size = cat_file.stat().st_size
                return 200, json.dumps(
                    {
                        "id": 99,
                        "assets": [
                            {
                                "id": 500,
                                "name": "plugins-catalog.json",
                                "digest": f"sha256:{cur_sha}",
                                "size": cur_size,
                            }
                        ],
                    }
                )

            with (
                mock.patch.dict("os.environ", {"GITCODE_TOKEN": "dummy-token"}),
                mock.patch.object(sdp, "ensure_gitcode_prerelease", return_value={"id": 1}),
                mock.patch.object(
                    sdp, "reconcile_gitcode_attachments", side_effect=lambda _r, _t, _o, files, _tok, **kw: list(files)
                ),
                mock.patch.object(sdp, "request_gitcode_upload_url", side_effect=fake_upload_url),
                mock.patch.object(sdp, "upload_file_via_curl", side_effect=fake_put),
                mock.patch.object(sdp, "gitcode_api_request", side_effect=fake_verify_get),
                mock.patch.object(sdp, "prune_gitcode_legacy_zips"),
                mock.patch.object(sdp, "restore_gitcode_latest_semver_release", side_effect=lambda r, t: restored.append(r)),
                mock.patch.object(sdp.time, "sleep"),
            ):
                sdp.sync_directory_to_gitcode(asset_dir, "alltogether/lindeck", "plugins-catalog")

            # Compliant plugin & updated index files uploaded; moderated plugin excluded
            self.assertIn("good-ok-1.0.0.zip", uploaded_names)
            self.assertNotIn("flagged-mod-1.0.0.zip", uploaded_names)
            self.assertEqual(uploaded_names[-1], "plugins-catalog.json")
            self.assertEqual(restored, ["alltogether/lindeck"])

            # Local dist manifests pruned cleanly so subsequent GitHub sync publishes identical state
            self.assertFalse(z_bad.exists())
            updated_cat = json.loads(cat_file.read_text(encoding="utf-8"))
            self.assertEqual([p["id"] for p in updated_cat["plugins"]], ["good-ok"])

            updated_attr = attr_file.read_text(encoding="utf-8")
            self.assertIn("good-ok-1.0.0.zip", updated_attr)
            self.assertNotIn("flagged-mod-1.0.0.zip", updated_attr)

            updated_sums = sums_file.read_text(encoding="utf-8")
            self.assertNotIn("flagged-mod-1.0.0.zip", updated_sums)
            self.assertIn(f"{sdp.sha256_file(cat_file)}  plugins-catalog.json", updated_sums)
            self.assertIn(f"{sdp.sha256_file(attr_file)}  ATTRIBUTION.md", updated_sums)

    def test_decky_loader_transient_error_preserves_previous_or_fails_cleanly(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            out_dir = root / "dist-plugins"
            out_dir.mkdir(parents=True)
            packs_dir = root / "packs"
            packs_dir.mkdir()

            companion_zip_bytes = make_plugin_zip(
                "LinDeckCompanion",
                {"name": "LinDeck 助手", "author": "LinDeck", "version": "1.0.0", "flags": ["root"]},
                'const ui = ["无线网络切换","模组开关管理","已连接网络","扫描附近热点","断开当前连接","连接隐藏网络","刷新模组列表","启用选中模组","游戏运行中已锁定"];',
                extra_files={"LICENSE": "MIT License\nPermission is hereby granted, free of charge, to any person obtaining a copy to deal in the software without restriction."},
            )
            companion_zip_path = root / "LinDeckCompanion-1.0.0.zip"
            companion_zip_path.write_bytes(companion_zip_bytes)
            subset_curated = tuple(p for p in sdp.CURATED_PLUGINS if p.id == "lindeck-companion")

            # Case 1: Transient GitHub error with NO previous mirrored decky_loader metadata -> fails cleanly
            with (
                mock.patch.object(sdp, "CURATED_PLUGINS", subset_curated),
                mock.patch.object(sdp, "fetch_decky_store_index", return_value={}),
                mock.patch.object(
                    sdp,
                    "fetch_and_mirror_decky_loader_binaries",
                    side_effect=RuntimeError("GitHub 502 Bad Gateway"),
                ),
                mock.patch.object(
                    sdp,
                    "http_get_json",
                    side_effect=RuntimeError("no previous catalog"),
                ),
            ):
                with self.assertRaises(RuntimeError) as ctx:
                    sdp.build_catalog(
                        output_dir=out_dir,
                        tag="plugins-catalog",
                        min_plugins=1,
                        github_token="",
                        local_companion_zip=companion_zip_path,
                        i18n_packs_dir=packs_dir,
                        enable_store_auto_ingest=False,
                        skip_decky_loader=False,
                    )
                self.assertIn("refusing to drop decky_loader", str(ctx.exception))

            # Case 2: Transient GitHub error WITH previous mirrored catalog & ELF -> preserves decky_loader
            stable_elf = make_valid_x86_64_elf(256)
            stable_sha = sdp.sha256_bytes(stable_elf)
            (out_dir / "PluginLoader-stable").write_bytes(stable_elf)
            prev_loader_meta = {
                "license": "GPL-2.0",
                "upstream_url": "https://github.com/SteamDeckHomebrew/decky-loader",
                "stable": {
                    "version": "v3.3.1",
                    "asset_name": "PluginLoader-stable",
                    "sha256": stable_sha,
                    "size_bytes": len(stable_elf),
                    "source_url": "https://github.com/SteamDeckHomebrew/decky-loader/archive/refs/tags/v3.3.1.tar.gz",
                    "download_url_github": "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/PluginLoader-stable",
                    "download_url_gitcode": "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/PluginLoader-stable",
                },
            }
            (out_dir / "plugins-catalog.json").write_text(
                json.dumps({"schema_version": 1, "decky_loader": prev_loader_meta, "plugins": []}),
                encoding="utf-8",
            )

            with (
                mock.patch.object(sdp, "CURATED_PLUGINS", subset_curated),
                mock.patch.object(sdp, "fetch_decky_store_index", return_value={}),
                mock.patch.object(
                    sdp,
                    "fetch_and_mirror_decky_loader_binaries",
                    side_effect=RuntimeError("GitHub 503 Service Unavailable"),
                ),
            ):
                sdp.build_catalog(
                    output_dir=out_dir,
                    tag="plugins-catalog",
                    min_plugins=1,
                    github_token="",
                    local_companion_zip=companion_zip_path,
                    i18n_packs_dir=packs_dir,
                    enable_store_auto_ingest=False,
                    skip_decky_loader=False,
                )
            cat = json.loads((out_dir / "plugins-catalog.json").read_text(encoding="utf-8"))
            self.assertEqual(cat["decky_loader"]["stable"]["version"], "v3.3.1")
            self.assertEqual(cat["decky_loader"]["stable"]["sha256"], stable_sha)
            self.assertTrue((out_dir / "PluginLoader-stable").is_file())

            # Case 3: Remote metadata found (no local PluginLoader-* snapshot), but all remote binary
            # downloads fail -> recover_previous_decky_loader_binaries returns None and build_catalog fails cleanly
            empty_out = root / "dist-plugins-empty"
            empty_out.mkdir(parents=True)

            def fake_prev_catalog_only(url: str, headers=None, timeout=30):
                if url.endswith("plugins-catalog.json"):
                    return {"schema_version": 1, "decky_loader": prev_loader_meta, "plugins": []}
                return {}

            with (
                mock.patch.object(sdp, "CURATED_PLUGINS", subset_curated),
                mock.patch.object(sdp, "fetch_decky_store_index", return_value={}),
                mock.patch.object(
                    sdp,
                    "fetch_and_mirror_decky_loader_binaries",
                    side_effect=RuntimeError("GitHub 503 Service Unavailable"),
                ),
                mock.patch.object(sdp, "http_get_json", side_effect=fake_prev_catalog_only),
                mock.patch.object(sdp, "http_get_bytes", side_effect=RuntimeError("CDN timeout")),
            ):
                with self.assertRaises(RuntimeError) as ctx3:
                    sdp.build_catalog(
                        output_dir=empty_out,
                        tag="plugins-catalog",
                        min_plugins=1,
                        github_token="",
                        local_companion_zip=companion_zip_path,
                        i18n_packs_dir=packs_dir,
                        enable_store_auto_ingest=False,
                        skip_decky_loader=False,
                    )
                self.assertIn("refusing to drop decky_loader", str(ctx3.exception))


class ChangelogAndGitCodeReleaseTests(unittest.TestCase):
    def test_plugin_mirror_restores_stable_across_oldest_first_release_pages(self):
        first = [{"tag_name": f"v0.8.{i}"} for i in range(100)]
        last = [{"tag_name": "v0.9.34", "body": "keep notes", "name": "LinDeck v0.9.34"},
                {"tag_name": "mako-decky", "prerelease": False},
                {"tag_name": "v0.10.0", "prerelease": True}]
        with mock.patch.object(sdp, "gitcode_api_request", side_effect=[
            (200, '{"tag_name":"v0.9.10"}'), (200, json.dumps(first)), (200, json.dumps(last)),
            (200, "{}"),
        ]) as api:
            sdp.restore_gitcode_latest_semver_release("alltogether/lindeck", "tok")
        self.assertIn("&page=2", api.call_args_list[2].args[1])
        self.assertEqual(api.call_args.args[0], "PATCH")
        self.assertEqual(api.call_args.args[3], {**last[0], "prerelease": False})

    def test_partial_release_list_must_never_move_latest(self):
        first = (200, json.dumps([{"tag_name": f"v0.8.{i}"} for i in range(100)]))
        for rest in ([first, (429, "")], [first, first], [(200, '[{"tag_name":"v0.9.10"}]')]):
            with mock.patch.object(sdp, "gitcode_api_request", side_effect=[
                (200, '{"tag_name":"v0.9.34"}'), *rest,
            ]) as api, self.assertRaises(RuntimeError):
                sdp.restore_gitcode_latest_semver_release("alltogether/lindeck", "tok")
            self.assertTrue(all(call.args[0] == "GET" for call in api.call_args_list))

    def test_utf8_byte_limit_truncation_in_extract_changelog_and_sync_release(self) -> None:
        # 12,000 Chinese chars = 36,000 UTF-8 bytes (> 30 KiB, even though char count < 30,000!)
        long_zh = "中文安全加固更新说明，防止截断破坏编码。" * 600
        self.assertLess(len(long_zh), 30_000)
        self.assertGreater(len(long_zh.encode("utf-8")), 30_000)

        with tempfile.TemporaryDirectory() as td:
            cl = Path(td) / "CHANGELOG.md"
            cl.write_text(f"# Changelog\n\n## [v0.9.3] - 2026-12-13\n\n- {long_zh}\n", encoding="utf-8")
            notes, matched = ecl.extract_release_notes("v0.9.3", cl)
            self.assertTrue(matched)
            self.assertLessEqual(len(notes.encode("utf-8")), ecl.MAX_RELEASE_BODY_BYTES)
            self.assertIn("SHA256SUMS.txt", notes)

        truncated = sgr.truncate_utf8_bytes(long_zh, sgr.MAX_BODY_BYTES)
        self.assertLessEqual(len(truncated.encode("utf-8")), sgr.MAX_BODY_BYTES)
        truncated.encode("utf-8").decode("utf-8")  # Must be 100% valid UTF-8

    def test_sync_gitcode_release_restores_highest_semver_on_old_backfill(self) -> None:
        patched_urls: list[tuple[str, dict]] = []

        def fake_api(method: str, url: str, token: str, payload=None):
            if method == "GET" and url.endswith("/releases/latest"):
                return 200, json.dumps({"tag_name": "v0.8.5"})
            if method == "GET" and "/releases?per_page=" in url:
                return 200, json.dumps(
                    [
                        {"id": 1, "tag_name": "v0.8.5", "name": "LinDeck v0.8.5", "body": "old", "prerelease": False},
                        {"id": 2, "tag_name": "v0.9.3", "name": "LinDeck v0.9.3", "body": "new", "prerelease": False},
                        {"id": 3, "tag_name": "plugins-catalog", "name": "Catalog", "body": "cat", "prerelease": True},
                    ]
                )
            if method == "PATCH":
                patched_urls.append((url, payload))
                return 200, "{}"
            return 200, "{}"

        with mock.patch.object(sgr, "api_request", side_effect=fake_api):
            sgr.restore_gitcode_latest_semver_release("alltogether/lindeck", "tok")

        self.assertEqual(len(patched_urls), 1)
        self.assertIn("v0.9.3", patched_urls[0][0])
        self.assertEqual(patched_urls[0][1]["tag_name"], "v0.9.3")


if __name__ == "__main__":
    unittest.main()
