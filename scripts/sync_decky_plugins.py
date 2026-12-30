#!/usr/bin/env python3
"""Build and publish LinDeck's sharded, strictly compliant Decky plugin catalog mirror.

Outputs into --output-dir:
  - <plugin-id>-<version>.zip (validated compiled Decky plugin archives)
  - PluginLoader-stable       (official Decky Loader stable x86_64 ELF binary, GPL-2.0)
  - PluginLoader-prerelease   (official Decky Loader pre-release x86_64 ELF binary, GPL-2.0)
  - i18n-packs.json           (compiled curated Chinese localization dictionary packs)
  - plugins-catalog.json      (schema_version 1 sharded catalog consumed by LinDeck)
  - PLUGINS_SHA256SUMS.txt    (standard sha256sum manifest)
  - ATTRIBUTION.md            (upstream repo, tag/version & OSI license attribution)

Sharded release architecture (100% backward-compatible with LinDeck v0.7.0/v0.7.1):
  - Index release tag (`plugins-catalog`): holds ONLY metadata & Decky Loader binaries
    (plugins-catalog.json, PLUGINS_SHA256SUMS.txt, ATTRIBUTION.md, i18n-packs.json,
    PluginLoader-stable, PluginLoader-prerelease).
  - Shard release tags (`plugins-catalog-s1`, `plugins-catalog-s2`, ...): deterministically
    hold <= 40 plugin .zip archives per shard (sorted by plugin id). Every catalog item emits
    explicit `shard_tag`, `download_url_gitcode`, and `download_url_github`.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

CATALOG_SCHEMA_VERSION = 1
I18N_PACKS_SCHEMA_VERSION = 1
DEFAULT_TAG = "plugins-catalog"
DEFAULT_GITHUB_REPO = "Hukerr/lindeck"
DEFAULT_GITCODE_REPO = "alltogether/lindeck"
DEFAULT_MIN_PLUGINS = 15
MAX_ZIPS_PER_SHARD = 40
MAX_ZIP_BYTES = 200 * 1024 * 1024  # 200 MiB safety ceiling
MAX_RELEASE_BODY_BYTES = 28_000  # Strict ceiling under GitCode/GitHub 30 KiB truncation limit
GITCODE_UPLOAD_PACING_SECS = 0.35  # Polite pacing between GitCode attachment uploads

DECKY_STORE_CATALOG_URL = "https://plugins.deckbrew.xyz/plugins"
DECKY_STORE_CDN_TEMPLATE = (
    "https://cdn.tzatzikiweeb.moe/file/steam-deck-homebrew/versions/{hash}.zip"
)
DECKY_DB_GITMODULES_URL = (
    "https://raw.githubusercontent.com/SteamDeckHomebrew/decky-plugin-database/main/.gitmodules"
)
DECKY_LOADER_REPO = "SteamDeckHomebrew/decky-loader"
DECKY_LOADER_RELEASES_URL = (
    f"https://api.github.com/repos/{DECKY_LOADER_REPO}/releases?per_page=15"
)
GITHUB_API_BASE = "https://api.github.com"
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
USER_AGENT = "LinDeck-Plugin-Mirror/2.0"

ALLOWED_OSI_LICENSES = frozenset(
    {
        "MIT",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "Apache-2.0",
        "GPL-2.0",
        "GPL-2.0-or-later",
        "GPL-3.0",
        "GPL-3.0-or-later",
        "LGPL-2.1",
        "LGPL-2.1-or-later",
        "LGPL-3.0",
        "LGPL-3.0-or-later",
        "ISC",
        "MPL-2.0",
        "Unlicense",
        "0BSD",
        "Zlib",
    }
)

# Explicit non-commercial unmodified redistribution allowance for Decky LSFG-VK v0.14.4+:
# Plugin source is BSD-3-Clause; bundled unmodified lsfg-vk 2.0.0 archive is CC BY-NC-ND 4.0
# by PancakeTAS (https://lsfg-vk.dev), which permits unmodified non-commercial mirroring with attribution.
ALLOWED_PLUGIN_LICENSE_EXCEPTIONS: dict[str, str] = {
    "decky-lsfg-vk": "BSD-3-Clause (含未修改 lsfg-vk 2.0.0 CC BY-NC-ND 4.0)",
}

ALLOWED_CATEGORIES = frozenset({"gameplay", "appearance", "performance", "utility"})
ALLOWED_CN_NETWORK_TIERS = frozenset({"direct", "partial", "overseas"})
ALLOWED_I18N_STATUSES = frozenset(
    {"native_zh", "steam_tokens", "patch_available", "english_only"}
)

# Strict compliance denylist (NEVER mirror proxy/VPN/DPI/OptiScaler/political plugins)
BLOCKED_STORE_NAMES = frozenset(
    {
        "decky-framegen",
        "optiscaler",
        "decky clash",
        "decky-clash",
        "decky-spoofdpi",
        "shadowdeck",
        "tunneldeck",
        "tailscale control",
        "decky zerotier",
        "decky-zerotier",
        "tomoon",
        "varta",
    }
)

COMPLIANCE_BLOCK_RE = re.compile(
    r"clash|shadowsocks|v2ray|xray|sing-box|spoofdpi|vpn|proxy|tomoon|"
    r"optiscaler|framegen|zerotier|tailscale|varta|tunneldeck|mihomo",
    re.IGNORECASE,
)

# Stale store duplicates, obsolete SteamOS <3.5 plugins, and platform-excluded entries skipped during Layer-2 auto-ingest
SKIPPED_STORE_NAMES = frozenset(
    {
        "musiccontrol",  # stale duplicate (#42) superseded by "Music Control" (#57)
        "mixer",  # stale duplicate (#110) superseded by "Volume Mixer" (#32)
        "vibrantdeck",  # obsolete/broken on SteamOS 3.5+ (native saturation slider)
        "speed test",  # redundant with LinDeck's built-in speed test & rejected by GitCode attachment moderation
        "speed-test",
    }
)

SHA256_HEX_RE = re.compile(r"^[0-9a-fA-F]{64}$")
SAFE_DIR_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 _.-]{0,119}$")
OWNER_REPO_RE = re.compile(r"^[A-Za-z0-9_.-]{1,80}/[A-Za-z0-9_.-]{1,80}$")

# Gettext .mo magic bytes (little-endian and big-endian)
GETTEXT_MO_MAGICS = (b"\xde\x12\x04\x95", b"\x95\x04\x12\xde")

# CJK / Kana / Hangul / Simplified-Chinese-distinctive sets for empirical 5-way i18n detection
CJK_RE = re.compile(r"[\u4e00-\u9fff]")
KANA_OR_HANGUL_RE = re.compile(r"[\u3040-\u30ff\u31f0-\u31ff\uff66-\uff9f\uac00-\ud7af\u1100-\u11ff]")
KANA_RE = re.compile(r"[\u3040-\u30ff\u31f0-\u31ff\uff66-\uff9f]")
LANG_SELECTOR_NOISE = frozenset(
    {
        "中文",
        "简体中文",
        "繁体中文",
        "繁體中文",
        "汉语",
        "漢語",
        "中国",
        "中國",
        "日本語",
        "한국어",
    }
)

# Simplified-Chinese characters that do NOT appear in standard Japanese Shinjitai UI labels.
# Used to disambiguate bundles shipping ja.json (e.g., Decky LSFG-VK v0.14.4) from real zh-CN UI.
SIMPLIFIED_ZH_EXCLUSIVE_CHARS = frozenset(
    "设启关闭开载显隐删确选默语网游戏档题图标换录频电连接传帧备还检测动"
    "户账号码页签栏钮项级调节优简体请将为与无时间长数据库夹径错误败帮说"
    "欢点击键屏风内缓释暂继续刷搜编辑应进状态系统务权装卸粘贴导离蓝机扬"
    "声静噪唤锁震灯截略翻译义荐热门仅异警报这个们对会里么样让给过没经需"
    "获处创览找插单恢休认划拨滤镜亮润色盖"
)

ZH_UI_COMMON_CHARS = SIMPLIFIED_ZH_EXCLUSIVE_CHARS | frozenset(
    "设置启用禁用关闭开启加载插件菜单显示隐藏重置恢复删除清理保存确认取消"
    "选择默认语言网络游戏存档封面主题性能功耗音量休眠刷新版本关于安装卸载"
    "更新自动手动切换连接断开搜索列表名称状态错误成功提示警告完成返回添加"
    "移除编辑复制同步备份还原蓝牙手柄电池亮度风扇屏幕截图攻略翻译音乐播放"
)

# Normalized SPDX license map for Layer-2 verification
SPDX_NORMALIZE_MAP: dict[str, str] = {
    "mit": "MIT",
    "mit license": "MIT",
    "bsd-2-clause": "BSD-2-Clause",
    "bsd 2-clause": "BSD-2-Clause",
    "bsd-3-clause": "BSD-3-Clause",
    "bsd 3-clause": "BSD-3-Clause",
    "bsd-3": "BSD-3-Clause",
    "bsd": "BSD-3-Clause",
    "apache-2.0": "Apache-2.0",
    "apache 2.0": "Apache-2.0",
    "apache license 2.0": "Apache-2.0",
    "gpl-2.0": "GPL-2.0",
    "gpl-2.0-only": "GPL-2.0",
    "gplv2": "GPL-2.0",
    "gpl-2.0-or-later": "GPL-2.0-or-later",
    "gpl-2.0+": "GPL-2.0-or-later",
    "gpl-3.0": "GPL-3.0",
    "gpl-3.0-only": "GPL-3.0",
    "gplv3": "GPL-3.0",
    "gpl3": "GPL-3.0",
    "gpl-3.0-or-later": "GPL-3.0-or-later",
    "gpl-3.0+": "GPL-3.0-or-later",
    "lgpl-2.1": "LGPL-2.1",
    "lgpl-2.1-only": "LGPL-2.1",
    "lgpl-2.1-or-later": "LGPL-2.1-or-later",
    "lgpl-3.0": "LGPL-3.0",
    "lgpl-3.0-only": "LGPL-3.0",
    "lgplv3": "LGPL-3.0",
    "lgpl-3.0-or-later": "LGPL-3.0-or-later",
    "isc": "ISC",
    "mpl-2.0": "MPL-2.0",
    "unlicense": "Unlicense",
    "0bsd": "0BSD",
    "zlib": "Zlib",
}


@dataclass(frozen=True)
class CuratedPluginSpec:
    id: str
    name: str
    zh_name: str
    category: str  # "gameplay" | "appearance" | "performance" | "utility"
    source_type: str  # "github" | "decky_store" | "local_zip"
    repo: str  # Upstream owner/repo slug
    license: str
    cn_network_tier: str  # "direct" | "partial" | "overseas"
    cn_network_note: str
    summary: str
    aliases: tuple[str, ...] = ()
    store_name: str | None = None
    upstream_url_override: str | None = None
    prefer_asset_keyword: str | None = None
    is_first_party: bool = False

    @property
    def upstream_url(self) -> str:
        return self.upstream_url_override or f"https://github.com/{self.repo}"


CURATED_PLUGINS: tuple[CuratedPluginSpec, ...] = (
    # =========================================================================
    # First-Party LinDeck Official Plugin
    # =========================================================================
    CuratedPluginSpec(
        id="lindeck-companion",
        name="LinDeck Companion",
        zh_name="LinDeck 助手 · Wi-Fi快切 & 模组开关",
        category="utility",
        source_type="local_zip",
        repo="Hukerr/lindeck",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="LinDeck 官方第一方开源插件，经 GitCode 国内直连安装，纯本地离线运行",
        summary="LinDeck 第一方游戏模式伴侣插件：侧边栏极速切换 Wi-Fi（支持隐藏网络与已存密码），并联动桌面端模组管理器一键开关游戏 Mod",
        aliases=("WiFi", "Wi-Fi", "无线切换", "模组", "Mod", "LinDeck", "LinDeck助手"),
        is_first_party=True,
    ),
    # =========================================================================
    # Category: gameplay (游戏玩法、补帧、存档与情报)
    # =========================================================================
    CuratedPluginSpec(
        id="decky-lsfg-vk",
        name="Decky LSFG-VK",
        zh_name="小黄鸭补帧 LSFG-VK v2",
        category="gameplay",
        source_type="github",
        repo="xXJSONDeruloXx/decky-lsfg-vk",
        store_name="Decky LSFG-VK",
        license="BSD-3-Clause (含未修改 lsfg-vk 2.0.0 CC BY-NC-ND 4.0)",
        cn_network_tier="direct",
        cn_network_note="内置 v2.0 底层离线解压部署，游戏模式纯离线可用（需正版 Lossless Scaling 切换 lsfg-vk 分支）",
        summary="正版 Lossless Scaling 小黄鸭 v2.0 补帧面板，支持 2×/3×/4× 补帧与按游戏自动生效，免手填启动项",
        aliases=("小黄鸭", "补帧", "LSFG", "Lossless Scaling", "插帧"),
    ),
    CuratedPluginSpec(
        id="cheatdeck",
        name="CheatDeck",
        zh_name="CheatDeck 风灵月影修改器",
        category="gameplay",
        source_type="github",
        repo="SheffeyG/CheatDeck",
        store_name="CheatDeck",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线加载本地风灵月影等 .exe 修改器，零外网依赖",
        summary="在 Steam 游戏同前缀内伴随启动风灵月影等 Windows 修改器，按 Steam 键随时切换窗口",
        aliases=("风灵月影", "修改器", "金手指", "Trainer"),
    ),
    CuratedPluginSpec(
        id="reroll",
        name="Reroll",
        zh_name="Reroll 离线内存修改器",
        category="gameplay",
        source_type="decky_store",
        repo="kayon/decky-reroll",
        store_name="Reroll",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地内存扫描与数值修改，零外网依赖",
        summary="高性能单机离线内存扫描修改器，无需外部修改器直接修改金币、血量等游戏数值",
        aliases=("内存修改", "CE", "Cheat Engine", "数值修改"),
    ),
    CuratedPluginSpec(
        id="decky-guide",
        name="Decky Guide",
        zh_name="Decky Guide 游民中文攻略",
        category="gameplay",
        source_type="github",
        repo="Logic-mle/decky-guide",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="对接游民星空等国内攻略站，国内 Wi-Fi 直连可用",
        summary="在游戏模式侧边栏自动识别当前游戏并查阅游民星空中文图文攻略，支持分章节阅读",
        aliases=("游民星空", "攻略", "图文攻略"),
    ),
    CuratedPluginSpec(
        id="decky-llm-translator",
        name="Decky-LLM-Translator",
        zh_name="大模型游戏截屏翻译",
        category="gameplay",
        source_type="github",
        repo="Raindropx/Decky-LLM-Translator",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="配 DeepSeek 等国内 API 可直连",
        summary="游戏内一键截屏 OCR 识别并浮层翻译，支持接入 DeepSeek 等国内 OpenAI 兼容大模型润色",
        aliases=("翻译", "截屏翻译", "OCR", "DeepSeek", "AI翻译"),
    ),
    CuratedPluginSpec(
        id="playtime",
        name="PlayTime",
        zh_name="PlayTime 全游戏时长统计",
        category="gameplay",
        source_type="decky_store",
        repo="0u73r-h34v3n/SDH-PlayTime",
        store_name="PlayTime",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地记录与图表统计，零外网依赖",
        summary="精准统计 Steam、非 Steam 与模拟器游戏的日/周/总游玩时长与统计图表",
        aliases=("游玩时长", "时间统计", "游戏时长"),
    ),
    CuratedPluginSpec(
        id="game-sync",
        name="Game Sync",
        zh_name="Game Sync 云存档同步",
        category="gameplay",
        source_type="decky_store",
        repo="AkazaRenn/SDH-GameSync",
        store_name="Game Sync",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="配坚果云 WebDAV 国内直连同步",
        summary="基于 rclone 在进出游戏时自动同步非 Steam 与模拟器存档，配合坚果云 WebDAV 可国内直连",
        aliases=("云存档", "rclone", "坚果云", "WebDAV", "存档同步"),
    ),
    CuratedPluginSpec(
        id="decky-ludusavi",
        name="Decky Ludusavi",
        zh_name="Ludusavi 多版本存档备份",
        category="gameplay",
        source_type="decky_store",
        repo="GedasFX/decky-ludusavi",
        store_name="Decky Ludusavi",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="本地多版本备份纯离线可用，配坚果云 WebDAV 可国内直连云同步",
        summary="自动识别 Steam、非 Steam 与模拟器存档，支持多版本本地快照备份与一键回滚",
        aliases=("存档备份", "Ludusavi", "回滚", "WebDAV"),
    ),
    CuratedPluginSpec(
        id="pause-games",
        name="Pause Games",
        zh_name="Pause Games 游戏暂停",
        category="gameplay",
        source_type="decky_store",
        repo="wynn1212/SDH-PauseGames",
        store_name="Pause Games",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地进程冻结与恢复，零网络依赖",
        summary="一键冻结/恢复运行中的游戏进程（含无暂停键游戏与过场动画），切后台省电防掉帧",
        aliases=("暂停", "冻结", "挂起"),
    ),
    CuratedPluginSpec(
        id="decky-clipper",
        name="Decky-Clipper",
        zh_name="Decky-Clipper 全屏录屏",
        category="gameplay",
        source_type="decky_store",
        repo="Managor/Decky-Clipper",
        store_name="Decky-Clipper",
        license="GPL-2.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地 PipeWire 全屏录屏，零网络依赖",
        summary="基于 Gamescope PipeWire 的现代全屏录屏插件，支持录制 Steam UI 与非游戏界面",
        aliases=("录屏", "录像", "录制", "Recorder"),
    ),
    CuratedPluginSpec(
        id="protondb-badges",
        name="ProtonDB Badges",
        zh_name="ProtonDB 兼容徽章",
        category="gameplay",
        source_type="decky_store",
        repo="bschelst/protondb-decky",
        store_name="ProtonDB Badges",
        license="GPL-3.0",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时实时请求 protondb.com，国内直连易超时",
        summary="在游戏详情页直接显示白金/黄金兼容评级与社区调优建议",
        aliases=("兼容评级", "白金", "黄金", "ProtonDB"),
    ),
    CuratedPluginSpec(
        id="hltb-for-deck",
        name="HLTB for Deck",
        zh_name="HLTB 通关时长",
        category="gameplay",
        source_type="decky_store",
        repo="morwy/hltb-for-deck",
        store_name="HLTB for Deck",
        license="MIT",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时请求 howlongtobeat.com，国内直连易受拦截",
        summary="直接在游戏详情页显示主线与全收集平均通关时长参考",
        aliases=("通关时间", "通关时长", "HowLongToBeat"),
    ),
    CuratedPluginSpec(
        id="junk-store",
        name="Junk-Store",
        zh_name="Junk-Store Epic 商店集成",
        category="gameplay",
        source_type="decky_store",
        repo="ebenbruyns/junkstore",
        store_name="Junk-Store",
        license="BSD-3-Clause",
        cn_network_tier="overseas",
        cn_network_note="插件本体经 GitCode 国内直连安装；登录下载 Epic 游戏依赖海外商店服务",
        summary="在游戏模式无缝浏览、安装并启动 Epic 游戏库（开源核心版；GOG 扩展需另行支持）",
        aliases=("Epic", "Epic游戏", "第三方商店", "JunkStore"),
    ),
    CuratedPluginSpec(
        id="emudecky",
        name="EmuDecky",
        zh_name="EmuDecky 模拟器快捷控制",
        category="gameplay",
        source_type="decky_store",
        repo="EmuDeck/EmuDecky",
        store_name="EmuDecky",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线读取与切换本地 EmuDeck 模拟器配置与快捷键",
        summary="在游戏模式侧边栏查看 EmuDeck 模拟器快捷键提示与常用设置开关",
        aliases=("模拟器", "EmuDeck", "快捷键", "复古游戏"),
    ),
    CuratedPluginSpec(
        id="free-loader",
        name="Free Loader",
        zh_name="Free Loader 喜加一限免推送",
        category="gameplay",
        source_type="decky_store",
        repo="jwhitlow45/free-loader",
        store_name="Free Loader",
        license="BSD-3-Clause",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时拉取 Steam/Epic/GOG 限免接口需海外网络",
        summary="汇总 Steam、Epic、GOG 与 Itch.io 限时免费喜加一游戏并在侧边栏提醒领取",
        aliases=("喜加一", "限免", "免费游戏", "Epic限免"),
    ),
    CuratedPluginSpec(
        id="isthereanydeal",
        name="IsThereAnyDeal for Deck",
        zh_name="IsThereAnyDeal 史低比价",
        category="gameplay",
        source_type="decky_store",
        repo="JtdeGraaf/IsThereAnyDeal-DeckyPlugin",
        store_name="IsThereAnyDeal for Deck",
        license="GPL-3.0",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时查询 isthereanydeal.com 价格历史需海外网络",
        summary="在 Steam 商店详情页直接显示历史最低价与全平台正规渠道当前折扣对比",
        aliases=("史低", "比价", "打折", "ITAD", "价格历史"),
    ),
    CuratedPluginSpec(
        id="playcount",
        name="PlayCount",
        zh_name="PlayCount 实时在线人数",
        category="gameplay",
        source_type="decky_store",
        repo="itsOwen/playcount-decky",
        store_name="PlayCount",
        license="BSD-3-Clause",
        cn_network_tier="partial",
        cn_network_note="插件经 GitCode 国内直连安装；实时人数查询依赖 Steam Web API，偶发波动",
        summary="在游戏详情页顶部展示当前 Steam 实时在线玩家数与历史峰值",
        aliases=("在线人数", "游玩人数", "玩家数"),
    ),
    CuratedPluginSpec(
        id="emuchievements",
        name="Emuchievements",
        zh_name="Emuchievements 复古模拟器成就",
        category="gameplay",
        source_type="decky_store",
        repo="EmuDeck/Emuchievements",
        store_name="Emuchievements",
        license="GPL-3.0",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；同步 RetroAchievements 复古成就需海外网络",
        summary="对接 RetroAchievements，在游戏模式浏览已解锁的模拟器复古游戏成就进度",
        aliases=("模拟器成就", "复古成就", "RetroAchievements"),
    ),
    CuratedPluginSpec(
        id="decky-cloud-save",
        name="Decky Cloud Save",
        zh_name="Decky Cloud Save rclone 云存档",
        category="gameplay",
        source_type="decky_store",
        repo="GedasFX/decky-cloud-save",
        store_name="Decky Cloud Save",
        license="BSD-3-Clause",
        cn_network_tier="partial",
        cn_network_note="配坚果云/NAS WebDAV 国内直连同步；OneDrive/Google Drive 等海外网盘需外网",
        summary="内置 rclone 自动备份并同步非 Steam 与模拟器存档到 WebDAV 或云盘",
        aliases=("云存档", "rclone", "WebDAV", "坚果云", "非Steam存档"),
    ),
    CuratedPluginSpec(
        id="memory-deck",
        name="Memory Deck",
        zh_name="Memory Deck 内存扫描修改",
        category="gameplay",
        source_type="decky_store",
        repo="CameronRedmore/memory-deck",
        store_name="Memory Deck",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地 scanmem 内存数值扫描与锁定，零网络依赖",
        summary="基于 scanmem 的离线单机内存修改器，支持快速搜索、筛选并锁定游戏数值",
        aliases=("内存修改", "金手指", "scanmem", "数值修改"),
    ),
    CuratedPluginSpec(
        id="steamback",
        name="Steamback",
        zh_name="Steamback 存档自动快照回滚",
        category="gameplay",
        source_type="decky_store",
        repo="geeksville/steamback",
        store_name="Steamback",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地监听并备份游戏存档快照，零网络依赖",
        summary="在游戏退出时自动保存多版本存档快照，遇到坏档或选错分支可一键回滚",
        aliases=("存档快照", "自动备份存档", "回档", "SL"),
    ),
    CuratedPluginSpec(
        id="crosshair",
        name="Crosshair",
        zh_name="Crosshair 屏幕准星浮层",
        category="gameplay",
        source_type="decky_store",
        repo="xXJSONDeruloXx/crosshair-plugin",
        store_name="Crosshair",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地画面中心准星绘制，零网络依赖",
        summary="为 FPS 与第三人称射击游戏提供自定义颜色、大小与样式的屏幕中心准星浮层",
        aliases=("准星", "FPS准星", "屏幕中心点", "射击辅助"),
    ),
    CuratedPluginSpec(
        id="decky-translator",
        name="Decky Translator",
        zh_name="Decky Translator 屏幕译词",
        category="gameplay",
        source_type="decky_store",
        repo="cat-in-a-box/Decky-Translator",
        store_name="Decky Translator",
        license="GPL-3.0",
        cn_network_tier="partial",
        cn_network_note="插件经 GitCode 国内直连安装；在线翻译引擎取决于所选翻译接口可用性",
        summary="侧边栏快捷截屏翻译外语游戏对话与界面文本，支持多语言识别",
        aliases=("屏幕翻译", "游戏翻译", "OCR翻译"),
    ),
    CuratedPluginSpec(
        id="deck-progress-tracker",
        name="Deck Progress Tracker",
        zh_name="Deck Progress Tracker 通关与成就追踪",
        category="gameplay",
        source_type="decky_store",
        repo="maroun2/deck-progress-tracker",
        store_name="Deck Progress Tracker",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯本地追踪游戏成就进度与待玩列表标签，国内直连可用",
        summary="自动统计全库游戏成就进度，按完成度归类待玩清单与已通关游戏",
        aliases=("成就进度", "待玩清单", "通关记录", "白金进度"),
    ),
    CuratedPluginSpec(
        id="suggestme",
        name="SuggestMe",
        zh_name="SuggestMe 随机挑吃灰游戏",
        category="gameplay",
        source_type="decky_store",
        repo="lemossilva/suggestme-decky-plugin",
        store_name="SuggestMe",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线按本地游戏库条件随机推荐游戏，零网络依赖",
        summary="按已安装状态、游玩时长与标签智能随机抽取下一款游戏，专治电子阳痿与选择困难",
        aliases=("随机选游戏", "玩什么", "吃灰游戏", "DeckRoulette"),
    ),
    # =========================================================================
    # Category: appearance (美化、主题、封面、音效与显示)
    # =========================================================================
    CuratedPluginSpec(
        id="tabmaster",
        name="TabMaster",
        zh_name="TabMaster 游戏库标签整理",
        category="appearance",
        source_type="decky_store",
        repo="Tormak9970/TabMaster",
        store_name="TabMaster",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地整理游戏库标签页，零网络依赖",
        summary="自由新建、排序、隐藏游戏库标签页，按条件自动归类非 Steam 与模拟器游戏",
        aliases=("标签页", "游戏库整理", "分类"),
    ),
    CuratedPluginSpec(
        id="deck-shelves",
        name="Deck Shelves",
        zh_name="Deck Shelves 首页自定义货架",
        category="appearance",
        source_type="decky_store",
        repo="santojon/Deck-Shelves",
        store_name="Deck Shelves",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线定制主屏幕游戏货架，零网络依赖",
        summary="在主屏幕直接注入自定义收藏、标签与筛选游戏货架，大幅提升主页找游戏效率",
        aliases=("货架", "主页美化", "首页"),
    ),
    CuratedPluginSpec(
        id="decky-music",
        name="Decky Music",
        zh_name="Decky Music QQ/网易云音乐",
        category="appearance",
        source_type="github",
        repo="jinzhongjia/decky-music",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="直连 QQ 音乐与网易云音乐，已镜像自包含完整包免额外下载",
        summary="游戏模式原生大屏音乐播放器，支持 QQ 音乐与网易云音乐扫码登录、歌单与耳机线控",
        aliases=("QQ音乐", "网易云", "听歌", "播放器"),
        prefer_asset_keyword=".full.zip",
    ),
    CuratedPluginSpec(
        id="themedeck",
        name="ThemeDeck",
        zh_name="ThemeDeck 本地游戏主题曲",
        category="appearance",
        source_type="github",
        repo="BrenticusMaximus/ThemeDeck",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="直接播放本地 MP3/FLAC/OGG 音频，100% 纯离线可用",
        summary="离线优先的游戏主题音乐插件，绑定本地音频即可为游戏详情页与主界面播放专属 BGM",
        aliases=("主题曲", "本地BGM", "背景音乐"),
    ),
    CuratedPluginSpec(
        id="decky-font-picker",
        name="DeckyFontPicker",
        zh_name="DeckyFontPicker 中文字体替换",
        category="appearance",
        source_type="github",
        repo="redsoap-blip/DeckyFontPicker",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="纯离线本地字体替换，已镜像内置 fontTools 完整版开箱即用",
        summary="一键为 SteamOS 大屏模式更换苹方、思源黑体等中文字体，支持西文与 CJK 分槽注入",
        aliases=("字体", "中文字体", "苹方", "思源黑体"),
    ),
    CuratedPluginSpec(
        id="css-loader",
        name="CSS Loader",
        zh_name="CSS Loader 界面主题",
        category="appearance",
        source_type="decky_store",
        repo="DeckThemes/SDH-CssLoader",
        store_name="CSS Loader",
        license="GPL-3.0",
        cn_network_tier="partial",
        cn_network_note="插件经 GitCode 国内直连安装，已装主题纯离线生效；内置 deckthemes.com 商店需外网",
        summary="海量游戏模式 UI 主题、圆角布局与状态栏样式美化",
        aliases=("主题", "美化", "UI主题", "DeckThemes"),
    ),
    CuratedPluginSpec(
        id="audio-loader",
        name="Audio Loader",
        zh_name="Audio Loader 界面音效与音乐",
        category="appearance",
        source_type="decky_store",
        repo="DeckThemes/SDH-AudioLoader",
        store_name="Audio Loader",
        license="MIT",
        cn_network_tier="partial",
        cn_network_note="插件经 GitCode 国内直连安装，已装音效离线生效；内置在线音效库受海外 CDN 影响",
        summary="替换 SteamOS 菜单按键音效并添加主界面背景音乐（Switch / PS5 等经典音色包）",
        aliases=("音效", "菜单音乐", "Switch音效", "PS5音效"),
    ),
    CuratedPluginSpec(
        id="animation-changer",
        name="Animation Changer",
        zh_name="开机动画切换",
        category="appearance",
        source_type="decky_store",
        repo="TheLogicMaster/SDH-AnimationChanger",
        store_name="Animation Changer",
        license="BSD-3-Clause",
        cn_network_tier="partial",
        cn_network_note="插件经 GitCode 国内直连安装，已装本地 .webm 动画离线生效；内置在线库直连较慢",
        summary="自由更换或随机轮播 Steam Deck 开机动画与休眠唤醒动画",
        aliases=("开机动画", "启动视频", "休眠动画"),
    ),
    CuratedPluginSpec(
        id="steamgriddb",
        name="SteamGridDB",
        zh_name="SteamGridDB 封面美化",
        category="appearance",
        source_type="decky_store",
        repo="SteamGridDB/decky-steamgriddb",
        store_name="SteamGridDB",
        license="GPL-3.0-or-later",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时实时拉取 steamgriddb.com 封面与图片 CDN 需外网",
        summary="一键更换 Steam 与非 Steam 游戏库封面、背景横幅、Logo 与图标",
        aliases=("封面", "海报", "图标", "横幅", "SGDB"),
    ),
    CuratedPluginSpec(
        id="game-theme-music",
        name="Game Theme Music",
        zh_name="Game Theme Music 游戏详情页主题曲",
        category="appearance",
        source_type="decky_store",
        repo="MegalonVII/SDH-GameThemeMusic",
        store_name="Game Theme Music",
        license="GPL-3.0",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；自动搜索播放在线曲库走 YouTube 需海外网络（离线推荐 ThemeDeck）",
        summary="打开游戏详情页自动播放专属主题曲 BGM，打造主机级游戏库浏览体验",
        aliases=("游戏主题曲", "BGM", "详情页音乐", "YouTube音乐"),
    ),
    CuratedPluginSpec(
        id="huesync",
        name="HueSync",
        zh_name="HueSync 掌机 RGB 灯效控制",
        category="appearance",
        source_type="decky_store",
        repo="honjow/HueSync",
        store_name="HueSync",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地硬件 LED 灯光调节，零网络依赖",
        summary="控制 ROG Ally / Legion Go / AYANEO 等 SteamOS 掌机摇杆与机身 RGB 灯效",
        aliases=("RGB灯效", "摇杆灯", "掌机灯效", "ROG Ally", "Legion Go"),
    ),
    CuratedPluginSpec(
        id="brightness-bar",
        name="Brightness Bar",
        zh_name="Brightness Bar 屏幕亮度浮条",
        category="appearance",
        source_type="decky_store",
        repo="rasitayaz/decky-brightness-bar",
        store_name="Brightness Bar",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地亮度滑块提示，零网络依赖",
        summary="按快捷键调节亮度时在屏幕顶部显示直观的亮度百分比进度条",
        aliases=("亮度条", "屏幕亮度", "亮度滑块"),
    ),
    CuratedPluginSpec(
        id="xr-gaming",
        name="XR Gaming",
        zh_name="XR Gaming AR 眼镜巨幕与 3DoF",
        category="appearance",
        source_type="decky_store",
        repo="wheaney/decky-XRGaming",
        store_name="XR Gaming",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地驱动 XREAL/Rokid/雷鸟/VITURE 等 AR 眼镜，零网络依赖",
        summary="支持 XREAL、Rokid、VITURE、雷鸟等 AR 眼镜的 3DoF 空间悬停、跟随与虚拟巨幕体验",
        aliases=("AR眼镜", "XREAL", "Rokid", "雷鸟", "VITURE", "3DoF", "虚拟巨幕"),
    ),
    CuratedPluginSpec(
        id="letmereshade",
        name="LetMeReShade",
        zh_name="LetMeReShade 游戏画质滤镜管理",
        category="appearance",
        source_type="decky_store",
        repo="itsOwen/LetMeReShade",
        store_name="LetMeReShade",
        license="BSD-3-Clause",
        cn_network_tier="partial",
        cn_network_note="插件经 GitCode 国内直连安装，本地着色器离线生效；首次在线拉取 ReShade 组件依赖 GitHub",
        summary="现代 ReShade 画质滤镜管理插件，支持一键为游戏注入锐化、HDR 调色与色彩滤镜",
        aliases=("ReShade", "画质滤镜", "锐化", "调色", "着色器滤镜"),
    ),
    CuratedPluginSpec(
        id="non-steam-badges",
        name="Non-Steam Badges",
        zh_name="Non-Steam Badges 非 Steam 平台角标",
        category="appearance",
        source_type="decky_store",
        repo="sebet/decky-nonsteam-badges",
        store_name="Non-Steam Badges",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地为封面叠加平台徽章，零网络依赖",
        summary="在游戏库封面自动显示 Epic、GOG、Ubisoft、模拟器等来源平台角标，一目了然",
        aliases=("非Steam角标", "平台徽章", "Epic角标", "GOG角标", "模拟器标签"),
    ),
    CuratedPluginSpec(
        id="dimmer-deck",
        name="Dimmer Deck",
        zh_name="Dimmer Deck 夜间超低亮度护眼",
        category="appearance",
        source_type="decky_store",
        repo="chenx-dust/DimmerDeck",
        store_name="Dimmer Deck",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="纯离线本地软件调暗滤层，零网络依赖",
        summary="突破 SteamOS 最低亮度下限，关灯被窝游玩更柔和护眼不刺眼",
        aliases=("极暗模式", "夜间护眼", "超低亮度", "被窝模式"),
    ),
    # =========================================================================
    # Category: performance (性能、功耗、屏幕校准、兼容层与存储)
    # =========================================================================
    CuratedPluginSpec(
        id="powertools",
        name="PowerTools",
        zh_name="PowerTools 性能调校",
        category="performance",
        source_type="decky_store",
        repo="NGnius/PowerTools",
        store_name="PowerTools",
        upstream_url_override="https://gitlab.com/NGnius/PowerTools",
        license="GPL-3.0-or-later",
        cn_network_tier="direct",
        cn_network_note="纯离线底层硬件性能调校，零网络依赖",
        summary="深度调节 CPU 核心开关、SMT 超线程、频率上限与电池充电限制",
        aliases=("性能调校", "超线程", "SMT", "充电限制", "锁核"),
    ),
    CuratedPluginSpec(
        id="simple-decky-tdp",
        name="SimpleDeckyTDP",
        zh_name="SimpleDeckyTDP 分游戏功耗",
        category="performance",
        source_type="github",
        repo="aarron-lee/SimpleDeckyTDP",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地功耗与睿频控制，零网络依赖",
        summary="分游戏及插电/电池模式自动切换 TDP 功耗上限与 CPU 睿频配置，省电降噪",
        aliases=("TDP", "功耗", "睿频", "省电", "降噪"),
    ),
    CuratedPluginSpec(
        id="mangopeel",
        name="MangoPeel",
        zh_name="MangoPeel 监控浮层美化",
        category="performance",
        source_type="decky_store",
        repo="Gawah/MangoPeel",
        store_name="MangoPeel",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线自定义系统 MangoHud 监控样式，零网络依赖",
        summary="深度定制 SteamOS 内置 MangoHud 帧率、功耗与温度监控浮层的排版、字体与显示项",
        aliases=("性能监控", "帧率", "FPS", "MangoHud"),
    ),
    CuratedPluginSpec(
        id="muradeck",
        name="MuraDeck",
        zh_name="MuraDeck OLED 抹布屏校准",
        category="performance",
        source_type="decky_store",
        repo="Moonveil-Kanata/MuraDeck",
        store_name="MuraDeck",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线 OLED 屏幕色彩与 Gamma 校准，零网络依赖",
        summary="专为 Steam Deck OLED 提供自适应 Mura、Gamma 与抖动校正，改善暗部发绿颗粒感",
        aliases=("抹布屏", "OLED", "校准", "暗部发绿", "Gamma"),
    ),
    CuratedPluginSpec(
        id="storage-cleaner",
        name="Storage Cleaner",
        zh_name="Storage Cleaner 着色器清理",
        category="performance",
        source_type="decky_store",
        repo="mcarlucci/decky-storage-cleaner",
        store_name="Storage Cleaner",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地扫描并清理游戏缓存，零网络依赖",
        summary="在游戏模式快速查看并清理各游戏的着色器缓存与兼容前缀，释放 SSD 空间",
        aliases=("着色器", "清理缓存", "compatdata", "释放空间"),
    ),
    CuratedPluginSpec(
        id="wine-cellar",
        name="Wine Cellar",
        zh_name="Wine Cellar 红酒杯 · 兼容层管理",
        category="performance",
        source_type="decky_store",
        repo="FlashyReese/decky-wine-cellar",
        store_name="Wine Cellar",
        license="MIT",
        cn_network_tier="partial",
        cn_network_note="插件本体经 GitCode 国内直连安装，切换已装兼容层离线可用；插件内在线拉取 GE-Proton 走 GitHub/Codeberg；另注：桌面 Discover 的 Protontricks 为独立工具",
        summary="玩家常称「红酒杯」，在游戏模式便捷管理、切换与安装 GE-Proton / Proton-CachyOS 兼容层（修改前缀 DLL 请用桌面 Protontricks 或 Games Prefix Manager）",
        aliases=("红酒杯", "酒窖", "GE-Proton", "Proton-GE", "Protontricks"),
    ),
    CuratedPluginSpec(
        id="fantastic",
        name="Fantastic",
        zh_name="Fantastic 自定义风扇曲线",
        category="performance",
        source_type="decky_store",
        repo="NGnius/Fantastic",
        store_name="Fantastic",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地调节掌机风扇温控曲线，零网络依赖",
        summary="可视化编辑 Steam Deck 温度-转速风扇曲线，按需平衡静音与散热性能",
        aliases=("风扇", "自定义风扇曲线", "散热", "降噪"),
    ),
    CuratedPluginSpec(
        id="deck-settings",
        name="Deck Settings",
        zh_name="Deck Settings 最佳画质设置库",
        category="performance",
        source_type="decky_store",
        repo="DeckSettings/decky-game-settings",
        store_name="Deck Settings",
        license="BSD-3-Clause",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时拉取社区画质配置库需海外网络",
        summary="在游戏详情页直接查看 Steam Deck 玩家实测的推荐画质、帧率与功耗配置方案",
        aliases=("画质预设", "最佳设置", "画面设置", "ShareDeck"),
    ),
    CuratedPluginSpec(
        id="battery-tracker",
        name="Battery Tracker",
        zh_name="Battery Tracker 电池续航与健康曲线",
        category="performance",
        source_type="decky_store",
        repo="safijari/steam-deck-battery-tracker",
        store_name="Battery Tracker",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地统计电池充放电历史与健康度，零网络依赖",
        summary="图形化记录每次充电后的续航曲线、实时功耗与电池健康度衰减趋势",
        aliases=("电池健康", "续航", "电量曲线", "掉电"),
    ),
    CuratedPluginSpec(
        id="microsdeck",
        name="MicroSDeck",
        zh_name="MicroSDeck 多张 TF 卡库管理",
        category="performance",
        source_type="decky_store",
        repo="CEbbinghaus/MicroSDeck",
        store_name="MicroSDeck",
        license="GPL-2.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地索引多张 microSD 卡游戏清单，零网络依赖",
        summary="记录每张 microSD 内存卡里装了哪些游戏，多卡玩家无需反复插拔找游戏",
        aliases=("多TF卡", "SD卡管理", "内存卡库", "microSD"),
    ),
    CuratedPluginSpec(
        id="decky-undervolt",
        name="Decky-Undervolt",
        zh_name="Decky-Undervolt CPU 降压降温",
        category="performance",
        source_type="decky_store",
        repo="totallynotbakadestroyer/Decky-Undervolt",
        store_name="Decky-Undervolt",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地调用 ryzenadj 调整 CPU 降压曲线，零网络依赖（请小步微调）",
        summary="在游戏模式快速调节 Ryzen CPU 降压曲线（Curve Optimizer），降低发热与功耗",
        aliases=("降压", "超频降压", "ryzenadj", "曲线优化", "降温"),
    ),
    CuratedPluginSpec(
        id="decky-proton-launch",
        name="Decky Proton Launch",
        zh_name="Decky Proton Launch 环境变量开关",
        category="performance",
        source_type="decky_store",
        repo="moi952/decky-proton-launch",
        store_name="Decky Proton Launch",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地切换游戏 Proton 启动环境变量，零网络依赖",
        summary="在游戏模式免敲命令一键开关 PROTON_FSR4、HDR、Wayland 等常用 Proton 环境变量",
        aliases=("Proton环境变量", "FSR4", "启动变量", "兼容层开关"),
    ),
    CuratedPluginSpec(
        id="launch-options",
        name="Launch Options",
        zh_name="Launch Options 启动项预设管理",
        category="performance",
        source_type="decky_store",
        repo="Wurielle/decky-launch-options",
        store_name="Launch Options",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地保存与一键应用 Steam 启动项模板，零网络依赖",
        summary="可视化保存并复用常用 Steam 游戏启动选项预设，告别手柄在虚拟键盘手打命令",
        aliases=("启动项管理", "启动参数预设", "环境变量"),
    ),
    CuratedPluginSpec(
        id="games-prefix-manager",
        name="Games Prefix Manager",
        zh_name="Games Prefix Manager Proton 前缀管理",
        category="performance",
        source_type="decky_store",
        repo="Saad-Alareqi/GamesPrefixManager",
        store_name="Games Prefix Manager",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地管理与清理各游戏 Proton compatdata 前缀目录，零网络依赖",
        summary="可视化查看、备份、移动和清理游戏 Proton 兼容前缀（compatdata），解决前置依赖报错",
        aliases=("前缀管理", "compatdata", "Wine前缀", "红酒杯", "Protontricks"),
    ),
    # =========================================================================
    # Category: utility (传文件、音频、串流、外设与实用工具)
    # =========================================================================
    CuratedPluginSpec(
        id="volume-mixer",
        name="Volume Mixer",
        zh_name="Volume Mixer 音量合成器",
        category="utility",
        source_type="decky_store",
        repo="isiah-lloyd/VolumeMixer-decky",
        store_name="Volume Mixer",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="纯离线分应用调节系统与蓝牙音频音量，零网络依赖",
        summary="在游戏模式独立调节运行中的游戏、后台音乐与语音软件各自音量",
        aliases=("音量", "混音器", "分应用音量"),
    ),
    CuratedPluginSpec(
        id="deckmtp",
        name="DeckMTP",
        zh_name="DeckMTP USB 手机模式传文件",
        category="utility",
        source_type="decky_store",
        repo="dafta/DeckMTP",
        store_name="DeckMTP",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="USB 数据线本地高速直传文件，纯离线可用",
        summary="插上数据线即变安卓式 MTP 设备，直接从电脑资源管理器拖放 ROM、存档与大文件",
        aliases=("USB传文件", "MTP", "手机模式", "数据线"),
    ),
    CuratedPluginSpec(
        id="friendeck",
        name="Friendeck",
        zh_name="Friendeck 局域网免线互传",
        category="utility",
        source_type="github",
        repo="panyiwei-home/Friendeck",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯局域网扫码免线互传文件与截图，零外网依赖",
        summary="游戏模式一键开启局域网传输，手机或电脑扫码免线互传文件、修改器与游戏截图",
        aliases=("局域网传文件", "免线互传", "扫码传文件", "截图传输"),
    ),
    CuratedPluginSpec(
        id="moondeck",
        name="MoonDeck",
        zh_name="MoonDeck 电脑串流 3A",
        category="utility",
        source_type="decky_store",
        repo="MoonDeckTeam/moondeck",
        store_name="MoonDeck",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="直连家中局域网 PC 的 Sunshine / Moonlight，零外网依赖",
        summary="配合 PC 端 Sunshine 与 MoonDeckBuddy，直接在 Steam 游戏库一键串流高配电脑 3A 游戏",
        aliases=("串流", "Moonlight", "Sunshine", "远程游玩"),
    ),
    CuratedPluginSpec(
        id="wifi-locker",
        name="WiFi Locker",
        zh_name="WiFi Locker 锁频防串流卡顿",
        category="utility",
        source_type="decky_store",
        repo="felipejfc/decky-wifi-locker",
        store_name="WiFi Locker",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地锁定当前 Wi-Fi AP，零外网依赖",
        summary="锁定当前 Wi-Fi 接入点防止后台扫描切换导致的周期性高延迟与串流卡顿",
        aliases=("锁WiFi", "防断流", "防卡顿", "串流优化"),
    ),
    CuratedPluginSpec(
        id="bluetooth",
        name="Bluetooth",
        zh_name="Bluetooth 蓝牙快切",
        category="utility",
        source_type="decky_store",
        repo="Outpox/Bluetooth",
        store_name="Bluetooth",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地蓝牙设备管理，零网络依赖",
        summary="按 ... 键极速连接、断开和切换已配对的蓝牙耳机与无线手柄",
        aliases=("蓝牙", "耳机", "手柄切换"),
    ),
    CuratedPluginSpec(
        id="magicpods",
        name="MagicPods",
        zh_name="MagicPods AirPods 电量面板",
        category="utility",
        source_type="decky_store",
        repo="steam3d/MagicPodsDecky",
        store_name="MagicPods",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地蓝牙协议通信，零网络依赖",
        summary="在游戏模式实时查看 AirPods / Beats / Galaxy Buds 电量并一键切换降噪与通透模式",
        aliases=("AirPods", "苹果耳机", "电量", "降噪"),
    ),
    CuratedPluginSpec(
        id="magicblack",
        name="MagicBlack",
        zh_name="MagicBlack OLED 熄屏下载",
        category="utility",
        source_type="decky_store",
        repo="steam3d/MagicBlackDecky",
        store_name="MagicBlack",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线全黑画面遮罩，零网络依赖",
        summary="一键纯黑屏幕挂机下载游戏，保护 OLED 面板防烧屏并大幅省电",
        aliases=("熄屏", "黑屏下载", "防烧屏", "OLED熄屏"),
    ),
    CuratedPluginSpec(
        id="autosuspend",
        name="AutoSuspend",
        zh_name="AutoSuspend 低电量自动休眠",
        category="utility",
        source_type="decky_store",
        repo="jurassicplayer/decky-autosuspend",
        store_name="AutoSuspend",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地电量检测与安全休眠，零网络依赖",
        summary="电量低于阈值自动提示并安全休眠防断电丢档，支持高电量提醒",
        aliases=("低电量休眠", "防关机", "省电"),
    ),
    CuratedPluginSpec(
        id="autoflatpaks",
        name="AutoFlatpaks",
        zh_name="AutoFlatpaks 自动更新软件",
        category="utility",
        source_type="decky_store",
        repo="jurassicplayer/decky-autoflatpaks",
        store_name="AutoFlatpaks",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="可在游戏模式配合国内 Flathub 镜像源一键更新所有 Flatpak 软件",
        summary="无需切桌面模式，在游戏模式定时检查并一键更新全部 Flatpak 软件",
        aliases=("Flatpak更新", "自动更新", "软件更新"),
    ),
    CuratedPluginSpec(
        id="web-browser",
        name="Web Browser",
        zh_name="Web Browser 游戏内多标签浏览器",
        category="utility",
        source_type="decky_store",
        repo="jessebofill/DeckWebBrowser",
        store_name="Web Browser",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="访问 B 站、攻略站等国内网站直连畅通",
        summary="侧边栏随时打开多标签网页查攻略或看视频，支持切回游戏后台播放音频",
        aliases=("浏览器", "查攻略", "网页", "B站"),
    ),
    CuratedPluginSpec(
        id="controller-tools",
        name="Controller Tools",
        zh_name="Controller Tools 外接手柄电量与灯效",
        category="utility",
        source_type="decky_store",
        repo="jfernandez/ControllerTools",
        store_name="Controller Tools",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地读取与控制蓝牙手柄状态，零网络依赖",
        summary="实时显示 PS5 DualSense、Xbox、Switch Pro 等外接手柄电量并调节灯条颜色",
        aliases=("手柄电量", "DualSense", "PS5手柄", "Xbox手柄", "Switch手柄", "灯条"),
    ),
    CuratedPluginSpec(
        id="volume-boost",
        name="Volume Boost",
        zh_name="Volume Boost 音量突破增强",
        category="utility",
        source_type="decky_store",
        repo="saumya-banthia/volume-boost",
        store_name="Volume Boost",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地 PipeWire 音频增益，零网络依赖",
        summary="突破系统 100% 音量上限，放大扬声器或低灵敏度耳机输出音量",
        aliases=("音量放大", "扬声器增强", "超100%音量"),
    ),
    CuratedPluginSpec(
        id="quick-launch",
        name="Quick Launch",
        zh_name="Quick Launch 侧边栏快捷启动",
        category="utility",
        source_type="decky_store",
        repo="Fisch03/SDH-QuickLaunch",
        store_name="Quick Launch",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地一键拉起已配置应用，零网络依赖",
        summary="在快捷菜单侧边栏直接启动常用非 Steam 工具与应用，无需退回主库查找",
        aliases=("快速启动", "非Steam快捷启动", "侧边栏启动"),
    ),
    CuratedPluginSpec(
        id="bt-wake-control",
        name="BT Wake Control",
        zh_name="BT Wake Control 蓝牙防误触唤醒",
        category="utility",
        source_type="decky_store",
        repo="finewolf-projects/decky-plugin-bluetooth-wake-control",
        store_name="BT Wake Control",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="纯离线本地蓝牙设备唤醒权限控制，零网络依赖",
        summary="按蓝牙设备单独开关“休眠唤醒”权限，防止耳机或手柄放包里误唤醒掌机发热",
        aliases=("蓝牙唤醒", "防误触唤醒", "蓝牙休眠"),
    ),
    CuratedPluginSpec(
        id="kde-connect",
        name="KDE Connect",
        zh_name="KDE Connect 手机电脑互联",
        category="utility",
        source_type="decky_store",
        repo="safijari/Decky-KDE-Connect",
        store_name="KDE Connect",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯局域网设备配对互联，零外网依赖",
        summary="游戏模式直连手机端 KDE Connect，支持同步手机通知、无线传文件与共享剪贴板",
        aliases=("手机互联", "通知同步", "局域网传文件", "剪贴板"),
    ),
    CuratedPluginSpec(
        id="notebook",
        name="Notebook",
        zh_name="Notebook 游戏内随手笔记",
        category="utility",
        source_type="decky_store",
        repo="wynn1212/SDH-Notebook",
        store_name="Notebook",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地保存游戏笔记与清单，零网络依赖",
        summary="按游戏保存解谜密码、配方表与任务备忘录，随时呼出侧边栏查阅",
        aliases=("笔记本", "便签", "备忘录", "游戏笔记"),
    ),
    CuratedPluginSpec(
        id="virtual-surround-sound",
        name="Virtual Surround Sound",
        zh_name="Virtual Surround Sound 虚拟 7.1 环绕声",
        category="utility",
        source_type="decky_store",
        repo="DeckSettings/decky-virtual-surround-sound",
        store_name="Virtual Surround Sound",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地 PipeWire 双耳空间声场渲染，零网络依赖",
        summary="为普通立体声耳机一键启用虚拟 7.1 环绕声场，提升 FPS 听声辨位体验",
        aliases=("虚拟7.1", "环绕声", "空间音频", "耳机音效"),
    ),
    CuratedPluginSpec(
        id="decky-terminal",
        name="Decky Terminal",
        zh_name="Decky Terminal 游戏模式终端",
        category="utility",
        source_type="decky_store",
        repo="Alex4386/decky-terminal",
        store_name="Decky Terminal",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地 Bash 终端会话，零网络依赖",
        summary="无需切换桌面模式，直接在游戏模式打开终端排查日志或执行系统命令",
        aliases=("终端", "命令行", "Bash", "Shell", "Konsole"),
    ),
    CuratedPluginSpec(
        id="music-control",
        name="Music Control",
        zh_name="Music Control 后台音乐播放控制",
        category="utility",
        source_type="decky_store",
        repo="martinpl/MusicControl",
        store_name="Music Control",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地 MPRIS 媒体控制，零网络依赖",
        summary="通过 MPRIS 协议在侧边栏直接切歌、暂停并调节后台播放器的音量",
        aliases=("媒体控制", "切歌", "播放控制", "MPRIS", "后台音乐"),
    ),
    CuratedPluginSpec(
        id="decky-file-server",
        name="DeckyFileServer",
        zh_name="DeckyFileServer 局域网网页传文件",
        category="utility",
        source_type="decky_store",
        repo="grimkor/DeckyFileServer",
        store_name="DeckyFileServer",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯局域网 HTTP 网页文件管理，零外网依赖",
        summary="一键开启局域网网页文件服务，手机或电脑浏览器直接上传下载掌机任意文件",
        aliases=("网页传文件", "局域网传文件", "文件服务器", "HTTP传输"),
    ),
    CuratedPluginSpec(
        id="decky-sunshine",
        name="Decky Sunshine",
        zh_name="Decky Sunshine 掌机画面投屏串流",
        category="utility",
        source_type="decky_store",
        repo="s0t7x/decky-sunshine",
        store_name="Decky Sunshine",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯局域网 Sunshine 串流服务控制，零外网依赖",
        summary="在游戏模式快速启停 Sunshine 服务端，将 Steam Deck 画面低延迟串流到平板或电脑",
        aliases=("反向串流", "Sunshine", "投屏", "局域网串流"),
    ),
    CuratedPluginSpec(
        id="steamdeck-input-disabler",
        name="steamdeck-input-disabler",
        zh_name="机身手柄禁用器（外接手柄修复）",
        category="utility",
        source_type="decky_store",
        repo="BurritoSpray/steamdeck-input-disabler",
        store_name="steamdeck-input-disabler",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地输入设备开关，零网络依赖",
        summary="一键临时禁用 Steam Deck 内置手柄，解决接电视外接手柄被识别为 2P 的经典问题",
        aliases=("禁用机身手柄", "外接手柄顺序", "蓝牙手柄修复", "接电视"),
    ),
    CuratedPluginSpec(
        id="syncthing",
        name="Syncthing",
        zh_name="Syncthing P2P 局域网存档同步",
        category="utility",
        source_type="decky_store",
        repo="theCapypara/steamdeck-decky-syncthing",
        store_name="Syncthing",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯局域网/P2P 加密直连同步，无需第三方网盘",
        summary="在游戏模式一键启停 Syncthing 同步服务，多设备自动双向同步模拟器 ROM 与存档",
        aliases=("局域网同步", "P2P同步", "存档同步", "文件同步"),
    ),
    CuratedPluginSpec(
        id="decksp",
        name="DeckSP",
        zh_name="DeckSP 分游戏音频均衡器 DSP",
        category="utility",
        source_type="decky_store",
        repo="jessebofill/DeckSP",
        store_name="DeckSP",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地实时音频 EQ 与混响处理，零网络依赖",
        summary="为每个游戏独立配置多段均衡器、低音增强、动态压缩与混响音效",
        aliases=("均衡器", "EQ", "音频DSP", "低音增强", "混响"),
    ),
    CuratedPluginSpec(
        id="better-keyboard",
        name="Better Keyboard",
        zh_name="Better Keyboard 实体键盘体验优化",
        category="utility",
        source_type="decky_store",
        repo="chenx-dust/BetterKeyboard",
        store_name="Better Keyboard",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地键盘交互增强，零网络依赖",
        summary="改善外接蓝牙/USB 实体键盘在游戏模式下的焦点切换与快捷输入体验",
        aliases=("外接键盘", "实体键盘", "输入体验"),
    ),
    CuratedPluginSpec(
        id="shotty",
        name="Shotty",
        zh_name="Shotty 游戏截图一键整理导出",
        category="utility",
        source_type="decky_store",
        repo="safijari/Shotty",
        store_name="Shotty",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地复制 Steam 截图至 ~/Pictures，零网络依赖",
        summary="自动将深藏在 userdata 中的 Steam 截图按游戏名整理复制到 ~/Pictures 方便导出",
        aliases=("截图导出", "截屏整理", "Pictures", "相册"),
    ),
    CuratedPluginSpec(
        id="download-all",
        name="Download All",
        zh_name="Download All 一键全部更新下载",
        category="utility",
        source_type="decky_store",
        repo="bentemple/decky-download-all",
        store_name="Download All",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯本地操作 Steam 下载队列，国内直连可用",
        summary="一键把所有预约排队的 Steam 游戏更新立即加入下载队列，不用逐个点下载",
        aliases=("一键全部下载", "更新队列", "批量更新游戏"),
    ),
    CuratedPluginSpec(
        id="steam-status",
        name="Steam Status",
        zh_name="Steam Status 服务器状态检测",
        category="utility",
        source_type="decky_store",
        repo="bschelst/steamstatus-decky",
        store_name="Steam Status",
        license="GPL-3.0",
        cn_network_tier="overseas",
        cn_network_note="插件经 GitCode 国内直连安装；运行时查询海外 Steam 状态监测接口可能较慢",
        summary="随时查看 Steam 商店、社区、周二维护及各联机服务当前在线状态",
        aliases=("服务器状态", "Steam宕机检测", "网络状态"),
    ),
    CuratedPluginSpec(
        id="screensaver",
        name="ScreenSaver",
        zh_name="ScreenSaver 防自动息屏休眠",
        category="utility",
        source_type="decky_store",
        repo="xfangfang/DeckyInhibitScreenSaver",
        store_name="ScreenSaver",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地抑制系统自动息屏休眠，零网络依赖",
        summary="在看视频、挂机下载或导文件时一键阻止 Steam Deck 自动黑屏与休眠",
        aliases=("防休眠", "防息屏", "屏幕常亮", "看视频防锁屏"),
    ),
    CuratedPluginSpec(
        id="decky-localsend",
        name="Decky Localsend",
        zh_name="Decky Localsend 局域网闪传",
        category="utility",
        source_type="decky_store",
        repo="MoYoez/decky-localsend",
        store_name="Decky Localsend",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯局域网 LocalSend 协议免线高速互传，零外网依赖",
        summary="在游戏模式直接通过 LocalSend 与 iPhone/安卓/Windows/Mac 互传文件、文本和截图",
        aliases=("LocalSend", "局域网传文件", "免线互传", "跨设备传输", "传截图"),
    ),
    CuratedPluginSpec(
        id="decky-clipboard",
        name="Decky Clipboard",
        zh_name="Decky Clipboard 局域网剪贴板输入",
        category="utility",
        source_type="decky_store",
        repo="Torther/DeckyClipboard",
        store_name="Decky Clipboard",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯局域网扫码推送文字到掌机剪贴板，零外网依赖",
        summary="手机扫码发送中文、密码或启动命令到掌机剪贴板，彻底告别难打的虚拟键盘",
        aliases=("局域网剪贴板", "手机发文字", "远程输入", "粘贴文本"),
    ),
    CuratedPluginSpec(
        id="desktop-apps",
        name="Desktop Apps",
        zh_name="Desktop Apps 直启桌面软件",
        category="utility",
        source_type="decky_store",
        repo="allmazz/decky-desktop-apps",
        store_name="Desktop Apps",
        license="GPL-3.0",
        cn_network_tier="direct",
        cn_network_note="纯离线本地扫描并启动已装 Flatpak/桌面软件，零网络依赖",
        summary="无需手动添加非 Steam 快捷方式，直接在游戏模式启动已安装的桌面端软件",
        aliases=("桌面应用", "Flatpak启动", "不加快捷方式启动"),
    ),
    CuratedPluginSpec(
        id="quick-user-switcher",
        name="Quick User Switcher",
        zh_name="Quick User Switcher 多账号极速切号",
        category="utility",
        source_type="decky_store",
        repo="nikitaclicks/decky-multi-user",
        store_name="Quick User Switcher",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯本地切换已登录 Steam 账号配置，零额外网络依赖",
        summary="家庭共享或多号玩家在游戏模式侧边栏一键切换不同 Steam 账号，免反复输密码",
        aliases=("多账号切换", "切换Steam账号", "家庭共享切号"),
    ),
    CuratedPluginSpec(
        id="docky",
        name="Docky",
        zh_name="Docky 底座与插电自动化",
        category="utility",
        source_type="decky_store",
        repo="datbird/docky",
        store_name="Docky",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="纯离线本地硬件事件触发自动化脚本，零网络依赖",
        summary="在插入底座、连接电源或连上手柄时自动触发自定义分辨率、音频与脚本规则",
        aliases=("底座自动化", "插电规则", "扩展坞", "自动脚本"),
    ),
    CuratedPluginSpec(
        id="output-manager",
        name="Output Manager",
        zh_name="Output Manager 音视频输出快切",
        category="utility",
        source_type="decky_store",
        repo="joeatethebeans/OutputManager",
        store_name="Output Manager",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地切换系统扬声器/耳机/HDMI 输出，零网络依赖",
        summary="侧边栏一键切换蓝牙耳机、3.5mm、机身扬声器与外接电视 HDMI 音视频输出",
        aliases=("音视频输出切换", "HDMI输出", "耳机切换", "外接显示器"),
    ),
    CuratedPluginSpec(
        id="mute-on-sleep",
        name="MuteOnSleep",
        zh_name="MuteOnSleep 休眠唤醒自动静音",
        category="utility",
        source_type="decky_store",
        repo="genc-v/mute-on-sleep",
        store_name="MuteOnSleep",
        license="BSD-3-Clause",
        cn_network_tier="direct",
        cn_network_note="纯离线本地休眠事件监听静音，零网络依赖",
        summary="休眠或唤醒掌机时自动静音，防止地铁或办公室开机外放游戏声音社死",
        aliases=("休眠静音", "唤醒防社死", "自动静音"),
    ),
    CuratedPluginSpec(
        id="ssh-switch",
        name="SSH Switch",
        zh_name="SSH Switch 快捷开关 SSH",
        category="utility",
        source_type="decky_store",
        repo="nicholasyoannou/decky-ssh-switch",
        store_name="SSH Switch",
        license="MIT",
        cn_network_tier="direct",
        cn_network_note="纯局域网本地管理 sshd 服务开关，零外网依赖",
        summary="在游戏模式侧边栏一键启停 SteamOS SSH 服务并查看本机局域网 IP，方便远程管理",
        aliases=("SSH开关", "远程连接", "开启SSH"),
    ),
)


@dataclass
class ValidatedZipMetadata:
    plugin_dir: str
    name: str
    author: str
    version: str
    description: str
    flags: list[str]
    requires_root: bool


def is_compliance_blocked(
    name: str,
    description: str = "",
    plugin_id: str = "",
    repo: str = "",
) -> tuple[bool, str]:
    """Enforce strict compliance denylist (exact store names + case-insensitive regex)."""
    for field_name, raw in (
        ("name", name),
        ("id", plugin_id),
    ):
        cleaned = raw.strip().lower()
        if cleaned in BLOCKED_STORE_NAMES:
            return True, f"exact blocked {field_name}: {raw!r}"

    for field_name, raw in (
        ("name", name),
        ("id", plugin_id),
        ("repo", repo),
        ("description", description),
    ):
        if not raw:
            continue
        m = COMPLIANCE_BLOCK_RE.search(raw)
        if m:
            return True, f"regex blocked in {field_name} ({m.group(0)!r})"

    return False, ""


def verify_curated_licenses() -> None:
    seen_ids: set[str] = set()
    for spec in CURATED_PLUGINS:
        if spec.id in seen_ids:
            raise ValueError(f"Duplicate curated plugin id: {spec.id}")
        seen_ids.add(spec.id)
        blocked, reason = is_compliance_blocked(spec.name, "", spec.id, spec.repo)
        if blocked:
            raise ValueError(f"Curated plugin '{spec.id}' violates compliance denylist: {reason}")
        if spec.category not in ALLOWED_CATEGORIES:
            raise ValueError(f"Plugin '{spec.id}' has invalid category '{spec.category}'")
        if spec.cn_network_tier not in ALLOWED_CN_NETWORK_TIERS:
            raise ValueError(
                f"Plugin '{spec.id}' has invalid cn_network_tier '{spec.cn_network_tier}'"
            )
        if not spec.cn_network_note.strip():
            raise ValueError(f"Plugin '{spec.id}' is missing cn_network_note")
        if spec.source_type not in ("github", "decky_store", "local_zip"):
            raise ValueError(f"Plugin '{spec.id}' has invalid source_type '{spec.source_type}'")
        is_allowed_osi = spec.license in ALLOWED_OSI_LICENSES
        is_allowed_exc = ALLOWED_PLUGIN_LICENSE_EXCEPTIONS.get(spec.id) == spec.license
        if not (is_allowed_osi or is_allowed_exc):
            raise ValueError(
                f"Plugin '{spec.id}' has non-allowlisted license '{spec.license}'"
            )
        if not OWNER_REPO_RE.fullmatch(spec.repo):
            raise ValueError(f"Invalid upstream repo slug for '{spec.id}': {spec.repo}")
        if spec.upstream_url_override is not None:
            ensure_https_url(spec.upstream_url_override)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def sanitize_version_for_filename(raw_version: str) -> str:
    cleaned = raw_version.strip().lstrip("vV").strip()
    slug = re.sub(r"[^A-Za-z0-9._-]+", "-", cleaned)
    slug = re.sub(r"-{2,}", "-", slug).strip(".-_")
    if not slug:
        return "0.0.0"
    return slug[:64]


def normalize_display_version(raw_version: str) -> str:
    cleaned = raw_version.strip()
    if len(cleaned) >= 2 and cleaned[0] in ("v", "V") and cleaned[1].isdigit():
        cleaned = cleaned[1:]
    return cleaned or "0.0.0"


def slugify_plugin_id(name: str, existing_ids: set[str]) -> str:
    base = re.sub(r"[^a-z0-9]+", "-", name.strip().lower()).strip("-")
    if not base:
        base = "decky-plugin"
    candidate = base[:64]
    suffix = 2
    while candidate in existing_ids:
        candidate = f"{base[:58]}-{suffix}"
        suffix += 1
    return candidate


def ensure_https_url(url: str) -> str:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or not parsed.netloc:
        raise ValueError(f"Refusing non-HTTPS URL: {url}")
    if parsed.port not in (None, 443):
        raise ValueError(f"Refusing non-443 port in URL: {url}")
    return url


def http_get_bytes(
    url: str,
    headers: dict[str, str] | None = None,
    timeout: int = 60,
    retries: int = 2,
    max_bytes: int = MAX_ZIP_BYTES,
) -> bytes:
    ensure_https_url(url)
    req_headers = {"User-Agent": USER_AGENT}
    if headers:
        req_headers.update(headers)

    last_exc: Exception | None = None
    for attempt in range(retries + 1):
        try:
            req = urllib.request.Request(url, headers=req_headers, method="GET")
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                buf = bytearray()
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    buf.extend(chunk)
                    if len(buf) > max_bytes:
                        raise ValueError(
                            f"Download from {url} exceeded {max_bytes} byte limit"
                        )
                return bytes(buf)
        except urllib.error.HTTPError as e:
            body_preview = e.read(300).decode("utf-8", errors="replace")
            last_exc = RuntimeError(f"HTTP {e.code} for {url}: {body_preview}")
            if e.code < 500 and e.code != 429:
                raise last_exc from e
        except (urllib.error.URLError, TimeoutError, OSError) as e:
            last_exc = e

        if attempt < retries:
            time.sleep(1.5 * (attempt + 1))

    raise RuntimeError(f"GET failed after retries for {url}: {last_exc}")


def http_get_json(
    url: str,
    headers: dict[str, str] | None = None,
    timeout: int = 30,
) -> object:
    raw = http_get_bytes(url, headers=headers, timeout=timeout, max_bytes=20 * 1024 * 1024)
    return json.loads(raw.decode("utf-8"))


def github_headers(github_token: str) -> dict[str, str]:
    headers = {
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if github_token:
        headers["Authorization"] = f"Bearer {github_token}"
    return headers


def validate_zip_member_path(raw_name: str) -> list[str]:
    if not raw_name or "\x00" in raw_name:
        raise ValueError(f"Invalid empty or NUL zip member name: {raw_name!r}")
    if raw_name.startswith("/") or raw_name.startswith("\\"):
        raise ValueError(f"Zip-Slip absolute path rejected: {raw_name!r}")
    normalized = raw_name.replace("\\", "/")
    parts = [p for p in normalized.split("/") if p and p != "."]
    if not parts:
        raise ValueError(f"Empty normalized zip path: {raw_name!r}")
    for seg in parts:
        if seg == "..":
            raise ValueError(f"Zip-Slip traversal rejected: {raw_name!r}")
    if ":" in parts[0] and (len(parts[0]) >= 2 and parts[0][1] == ":"):
        raise ValueError(f"Zip-Slip drive prefix rejected: {raw_name!r}")
    if re.match(r"^[A-Za-z]:", normalized):
        raise ValueError(f"Zip-Slip drive prefix rejected: {raw_name!r}")
    return parts


def inspect_and_validate_plugin_zip(
    zip_bytes: bytes,
    fallback_version: str = "",
    fallback_name: str = "",
    fallback_author: str = "",
    fallback_description: str = "",
) -> ValidatedZipMetadata:
    """Validate Zip-Slip/symlink safety and extract Decky plugin.json metadata."""
    if not zip_bytes:
        raise ValueError("ZIP payload is empty")

    with zipfile.ZipFile(io.BytesIO(zip_bytes), "r") as zf:
        infos = zf.infolist()
        if not infos:
            raise ValueError("ZIP archive contains no entries")

        top_dirs: set[str] = set()
        member_map: dict[str, zipfile.ZipInfo] = {}

        for info in infos:
            if info.is_dir() and info.filename.replace("\\", "/").strip("/") in ("", "."):
                continue
            parts = validate_zip_member_path(info.filename)

            # Reject symlinks embedded inside ZIP archives
            unix_mode = info.external_attr >> 16
            if stat.S_ISLNK(unix_mode):
                raise ValueError(f"Symlink entry rejected in plugin ZIP: {info.filename!r}")

            if parts[0] == "__MACOSX":
                continue
            if len(parts) == 1 and not info.is_dir():
                if parts[0] == ".DS_Store":
                    continue
                raise ValueError(
                    f"Plugin ZIP must contain a single top-level directory, found root file: {info.filename!r}"
                )

            top_dirs.add(parts[0])
            canonical = "/".join(parts)
            if not info.is_dir():
                member_map[canonical] = info

        if len(top_dirs) != 1:
            raise ValueError(
                f"Plugin ZIP must have exactly 1 top-level directory, found {sorted(top_dirs)}"
            )

        plugin_dir = next(iter(top_dirs))
        if not SAFE_DIR_RE.fullmatch(plugin_dir) or ".." in plugin_dir:
            raise ValueError(f"Unsafe plugin top-level directory name: {plugin_dir!r}")

        plugin_json_key = f"{plugin_dir}/plugin.json"
        if plugin_json_key not in member_map:
            raise ValueError(f"Missing required {plugin_json_key} inside plugin ZIP")

        dist_index_key = f"{plugin_dir}/dist/index.js"
        if dist_index_key not in member_map:
            raise ValueError(
                f"Missing compiled frontend {dist_index_key} (refusing unbuilt source archive)"
            )

        plugin_json_raw = zf.read(member_map[plugin_json_key]).decode("utf-8")
        plugin_json = json.loads(plugin_json_raw)
        if not isinstance(plugin_json, dict):
            raise ValueError(f"{plugin_json_key} is not a JSON object")

        raw_flags = plugin_json.get("flags") or []
        if not isinstance(raw_flags, list):
            raw_flags = []
        flags = [str(f).strip() for f in raw_flags if isinstance(f, str) and f.strip()]
        requires_root = any(f.lower() == "root" for f in flags)

        version_candidate = ""
        if isinstance(plugin_json.get("version"), str) and plugin_json["version"].strip():
            version_candidate = plugin_json["version"].strip()

        if not version_candidate:
            pkg_key = f"{plugin_dir}/package.json"
            if pkg_key in member_map:
                try:
                    pkg_json = json.loads(zf.read(member_map[pkg_key]).decode("utf-8"))
                    if isinstance(pkg_json, dict) and isinstance(pkg_json.get("version"), str):
                        version_candidate = pkg_json["version"].strip()
                except Exception:
                    pass

        if not version_candidate:
            version_candidate = fallback_version

        version = normalize_display_version(version_candidate)

        name = str(plugin_json.get("name") or "").strip() or fallback_name or plugin_dir
        author = str(plugin_json.get("author") or "").strip() or fallback_author or "Unknown"

        publish_obj = plugin_json.get("publish")
        publish_desc = ""
        if isinstance(publish_obj, dict) and isinstance(publish_obj.get("description"), str):
            publish_desc = publish_obj["description"].strip()
        description = publish_desc or fallback_description

        return ValidatedZipMetadata(
            plugin_dir=plugin_dir,
            name=name,
            author=author,
            version=version,
            description=description,
            flags=flags,
            requires_root=requires_root,
        )


# ---------------------------------------------------------------------------
# OSI License Verification & .gitmodules Resolution (Layer 2 Auto-Ingest)
# ---------------------------------------------------------------------------


def normalize_spdx_license(raw: str) -> str | None:
    cleaned = raw.strip().strip("()")
    if not cleaned:
        return None
    if cleaned in ALLOWED_OSI_LICENSES:
        return cleaned
    lower = cleaned.lower()
    mapped = SPDX_NORMALIZE_MAP.get(lower)
    if mapped and mapped in ALLOWED_OSI_LICENSES:
        return mapped
    return None


def _detect_osi_license_from_text(text: str) -> str | None:
    head = text[:4096]
    lower = head.lower()
    if "gnu general public license" in lower:
        if "version 3" in lower:
            return "GPL-3.0"
        if "version 2" in lower:
            return "GPL-2.0"
    if "gnu lesser general public license" in lower:
        if "version 3" in lower:
            return "LGPL-3.0"
        if "version 2.1" in lower:
            return "LGPL-2.1"
    if "apache license" in lower and "version 2.0" in lower:
        return "Apache-2.0"
    if "mozilla public license" in lower and "version 2.0" in lower:
        return "MPL-2.0"
    if (
        "permission is hereby granted, free of charge" in lower
        and "deal in the software without restriction" in lower
    ):
        return "MIT"
    if "redistribution and use in source and binary forms" in lower:
        if "neither the name of" in lower or "3." in head[:2048]:
            return "BSD-3-Clause"
        return "BSD-2-Clause"
    if "isc license" in lower or (
        "permission to use, copy, modify, and/or distribute this software for any purpose" in lower
    ):
        return "ISC"
    if "unencumbered software released into the public domain" in lower or "the unlicense" in lower:
        return "Unlicense"
    return None


def detect_osi_license_from_zip(zip_bytes: bytes) -> str | None:
    """Verify OSI license directly from package.json, plugin.json, or LICENSE/COPYING inside ZIP."""
    with zipfile.ZipFile(io.BytesIO(zip_bytes), "r") as zf:
        infos = [i for i in zf.infolist() if not i.is_dir()]
        by_rel: dict[str, zipfile.ZipInfo] = {}
        for info in infos:
            parts = info.filename.replace("\\", "/").split("/")
            if len(parts) >= 2 and parts[0] != "__MACOSX":
                rel = "/".join(parts[1:]).lower()
                by_rel[rel] = info

        # 1. Inspect LICENSE / COPYING text files first (most authoritative)
        for lic_name in (
            "license",
            "license.md",
            "license.txt",
            "copying",
            "copying.md",
            "copying.txt",
        ):
            info = by_rel.get(lic_name)
            if info is not None and info.file_size <= 256 * 1024:
                try:
                    lic_text = zf.read(info).decode("utf-8", errors="replace")
                    detected = _detect_osi_license_from_text(lic_text)
                    if detected:
                        return detected
                except Exception:
                    pass

        # 2. Check package.json / plugin.json SPDX declaration
        for json_name in ("package.json", "plugin.json"):
            info = by_rel.get(json_name)
            if info is not None and info.file_size <= 512 * 1024:
                try:
                    parsed = json.loads(zf.read(info).decode("utf-8", errors="replace"))
                    if isinstance(parsed, dict):
                        lic_val = parsed.get("license")
                        if isinstance(lic_val, str):
                            norm = normalize_spdx_license(lic_val)
                            if norm:
                                return norm
                        elif isinstance(lic_val, dict) and isinstance(lic_val.get("type"), str):
                            norm = normalize_spdx_license(lic_val["type"])
                            if norm:
                                return norm
                except Exception:
                    pass
    return None


def extract_repo_url_from_zip(zip_bytes: bytes) -> str | None:
    """Best-effort HTTPS repo URL extraction from package.json / plugin.json inside ZIP."""
    with zipfile.ZipFile(io.BytesIO(zip_bytes), "r") as zf:
        for info in zf.infolist():
            if info.is_dir():
                continue
            parts = info.filename.replace("\\", "/").split("/")
            if len(parts) != 2 or parts[0] == "__MACOSX":
                continue
            if parts[1].lower() not in ("package.json", "plugin.json"):
                continue
            try:
                parsed = json.loads(zf.read(info).decode("utf-8", errors="replace"))
            except Exception:
                continue
            if not isinstance(parsed, dict):
                continue
            candidates: list[str] = []
            repo_field = parsed.get("repository")
            if isinstance(repo_field, str):
                candidates.append(repo_field)
            elif isinstance(repo_field, dict) and isinstance(repo_field.get("url"), str):
                candidates.append(repo_field["url"])
            if isinstance(parsed.get("homepage"), str):
                candidates.append(parsed["homepage"])
            pub = parsed.get("publish")
            if isinstance(pub, dict) and isinstance(pub.get("url"), str):
                candidates.append(pub["url"])
            for raw in candidates:
                cleaned = normalize_git_remote_url(raw)
                if cleaned:
                    return cleaned
    return None


def normalize_git_remote_url(raw_url: str) -> str | None:
    cleaned = raw_url.strip()
    if not cleaned:
        return None
    if cleaned.startswith("git+"):
        cleaned = cleaned[4:]
    m_ssh = re.match(r"^git@([A-Za-z0-9.-]+):(.+)$", cleaned)
    if m_ssh:
        cleaned = f"https://{m_ssh.group(1)}/{m_ssh.group(2)}"
    if cleaned.startswith("http://github.com/") or cleaned.startswith("http://gitlab.com/"):
        cleaned = "https://" + cleaned[len("http://") :]
    if cleaned.endswith(".git"):
        cleaned = cleaned[:-4]
    cleaned = cleaned.rstrip("/")
    try:
        ensure_https_url(cleaned)
    except ValueError:
        return None
    parsed = urllib.parse.urlparse(cleaned)
    host = (parsed.hostname or "").lower()
    if host not in ("github.com", "gitlab.com", "codeberg.org", "git.sr.ht"):
        return None
    return cleaned


def parse_gitmodules(content: str) -> dict[str, str]:
    """Parse SteamDeckHomebrew/decky-plugin-database .gitmodules into lookup keys -> HTTPS repo URL."""
    mapping: dict[str, str] = {}
    current_name = ""
    current_path = ""
    current_url = ""

    def flush() -> None:
        if not current_url:
            return
        norm_url = normalize_git_remote_url(current_url)
        if not norm_url:
            return
        keys: set[str] = set()
        for raw_key in (
            current_name,
            current_name.split("/")[-1],
            current_path.split("/")[-1],
            norm_url.rstrip("/").split("/")[-1],
        ):
            k = raw_key.strip().lower()
            if k:
                keys.add(k)
                compact = re.sub(r"[^a-z0-9]", "", k)
                if compact:
                    keys.add(compact)
        for k in keys:
            mapping.setdefault(k, norm_url)

    for raw_line in content.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or line.startswith(";"):
            continue
        m_hdr = re.match(r'^\[submodule\s+"([^"]+)"\]$', line)
        if m_hdr:
            flush()
            current_name = m_hdr.group(1).strip()
            current_path = ""
            current_url = ""
            continue
        if "=" in line:
            k, v = line.split("=", 1)
            k = k.strip().lower()
            v = v.strip()
            if k == "path":
                current_path = v
            elif k == "url":
                current_url = v
    flush()
    return mapping


def fetch_decky_db_gitmodules(github_token: str) -> dict[str, str]:
    """Fetch and parse SteamDeckHomebrew/decky-plugin-database/.gitmodules once per run."""
    try:
        raw = http_get_bytes(DECKY_DB_GITMODULES_URL, timeout=30, max_bytes=2 * 1024 * 1024)
        parsed = parse_gitmodules(raw.decode("utf-8", errors="replace"))
        print(f"Loaded {len(parsed)} repo lookup keys from decky-plugin-database .gitmodules.")
        return parsed
    except Exception as e:
        print(
            f"[warn] Could not fetch decky-plugin-database .gitmodules ({e}); "
            "falling back to ZIP metadata for Layer-2 repo URLs.",
            file=sys.stderr,
        )
        return {}


def lookup_gitmodules_repo(
    gitmodules: dict[str, str],
    store_name: str,
    plugin_dir: str,
) -> str | None:
    for candidate in (store_name, plugin_dir):
        k = candidate.strip().lower()
        if k in gitmodules:
            return gitmodules[k]
        compact = re.sub(r"[^a-z0-9]", "", k)
        if compact in gitmodules:
            return gitmodules[compact]
    return None


def fetch_github_repo_license(
    repo_url: str,
    github_token: str,
    cache: dict[str, str | None],
) -> str | None:
    if repo_url in cache:
        return cache[repo_url]
    parsed = urllib.parse.urlparse(repo_url)
    if (parsed.hostname or "").lower() != "github.com":
        cache[repo_url] = None
        return None
    parts = [p for p in parsed.path.strip("/").split("/") if p]
    if len(parts) < 2:
        cache[repo_url] = None
        return None
    slug = f"{parts[0]}/{parts[1]}"
    if not OWNER_REPO_RE.fullmatch(slug):
        cache[repo_url] = None
        return None
    try:
        data = http_get_json(
            f"{GITHUB_API_BASE}/repos/{slug}",
            headers=github_headers(github_token),
            timeout=20,
        )
        if isinstance(data, dict):
            lic_obj = data.get("license")
            if isinstance(lic_obj, dict):
                spdx = str(lic_obj.get("spdx_id") or "").strip()
                norm = normalize_spdx_license(spdx)
                cache[repo_url] = norm
                return norm
    except Exception:
        pass
    cache[repo_url] = None
    return None


def infer_layer2_category(name: str, description: str, tags: list[str]) -> str:
    blob = " ".join([name, description, *tags]).lower()
    if any(
        w in blob
        for w in (
            "theme",
            "css",
            "font",
            "color",
            "colour",
            "icon",
            "badge",
            "animation",
            "visual",
            "rgb",
            "led",
            "wallpaper",
            "overlay",
            "blur",
            "pip",
            "picture in picture",
            "pixel",
        )
    ):
        return "appearance"
    if any(
        w in blob
        for w in (
            "tdp",
            "cpu",
            "gpu",
            "clock",
            "fan",
            "battery",
            "power",
            "undervolt",
            "shader",
            "storage",
            "proton",
            "performance",
            "fps",
            "refresh",
            "hz",
            "memory",
        )
    ):
        return "performance"
    if any(
        w in blob
        for w in (
            "save",
            "achievement",
            "cheat",
            "trainer",
            "emulator",
            "rom",
            "game",
            "play",
            "store",
            "deal",
            "price",
            "steam",
            "ffxiv",
            "xiv",
        )
    ):
        return "gameplay"
    return "utility"


def infer_layer2_cn_network(name: str, description: str, tags: list[str]) -> tuple[str, str]:
    blob = " ".join([name, description, *tags]).lower()
    if any(
        w in blob
        for w in (
            "discord",
            "youtube",
            "twitch",
            "imgur",
            "twitter",
            "reddit",
            "google",
            "spotify",
            "tidal",
            "retroachievements",
            "protondb",
            "howlongtobeat",
        )
    ):
        return (
            "overseas",
            "插件经 GitCode 国内直连安装；运行时依赖海外在线服务，国内直连可能超时",
        )
    if any(
        w in blob
        for w in ("online", "radio", "stream", "cloud", "upload", "dns", "speed test", "speedtest", "weather")
    ):
        return (
            "partial",
            "插件经 GitCode 国内直连安装；部分在线联网功能受上游服务器网络影响",
        )
    return (
        "direct",
        "插件经 GitCode 国内直连安装，核心功能以本地/局域网为主",
    )


# ---------------------------------------------------------------------------
# Empirical 5-Way i18n Detection & i18n/decky-packs/*.json Compilation
# ---------------------------------------------------------------------------


def _decode_js_string_escapes(raw: str) -> str:
    """Decode standard JS string escapes (\\uXXXX, \\u{XXXXX}, \\xXX, \\n, etc.)."""
    if "\\" not in raw:
        return raw
    out: list[str] = []
    i = 0
    n = len(raw)
    simple = {
        "n": "\n",
        "r": "\r",
        "t": "\t",
        "b": "\b",
        "f": "\f",
        "v": "\v",
        "0": "\0",
        "\\": "\\",
        "'": "'",
        '"': '"',
        "`": "`",
    }
    while i < n:
        ch = raw[i]
        if ch != "\\" or i + 1 >= n:
            out.append(ch)
            i += 1
            continue
        nxt = raw[i + 1]
        if nxt in simple:
            out.append(simple[nxt])
            i += 2
        elif nxt == "u":
            if i + 2 < n and raw[i + 2] == "{":
                end = raw.find("}", i + 3)
                if end != -1:
                    hex_str = raw[i + 3 : end]
                    try:
                        cp = int(hex_str, 16)
                        if 0 <= cp <= 0x10FFFF:
                            out.append(chr(cp))
                            i = end + 1
                            continue
                    except ValueError:
                        pass
            elif i + 6 <= n:
                hex_str = raw[i + 2 : i + 6]
                try:
                    out.append(chr(int(hex_str, 16)))
                    i += 6
                    continue
                except ValueError:
                    pass
            out.append("u")
            i += 2
        elif nxt == "x" and i + 4 <= n:
            hex_str = raw[i + 2 : i + 4]
            try:
                out.append(chr(int(hex_str, 16)))
                i += 4
                continue
            except ValueError:
                pass
            out.append("x")
            i += 2
        elif nxt in ("\n", "\r"):
            # Line continuation
            i += 2
            if nxt == "\r" and i < n and raw[i] == "\n":
                i += 1
        else:
            out.append(nxt)
            i += 2
    return "".join(out)


def extract_js_string_literals_and_strip_comments(js_source: str) -> tuple[str, list[str]]:
    """Lex JS to strip // and /* */ comments and extract decoded string/template literals.

    Handles regex literals safely enough that '/' inside regexes never swallows string tokens.
    """
    code_chunks: list[str] = []
    literals: list[str] = []
    i = 0
    n = len(js_source)
    prev_sig_char = ""
    prev_ident = ""

    regex_prev_keywords = frozenset(
        {"return", "case", "throw", "in", "of", "typeof", "void", "delete", "new", "yield", "await"}
    )
    regex_prev_chars = set("([{:;,=!?&|+-*%^~<>")

    while i < n:
        ch = js_source[i]

        # Line comment //
        if ch == "/" and i + 1 < n and js_source[i + 1] == "/":
            nl = js_source.find("\n", i + 2)
            code_chunks.append(" ")
            i = n if nl == -1 else nl + 1
            continue

        # Block comment /* ... */
        if ch == "/" and i + 1 < n and js_source[i + 1] == "*":
            end = js_source.find("*/", i + 2)
            code_chunks.append(" ")
            i = n if end == -1 else end + 2
            continue

        # Single or double quoted string literal
        if ch in ('"', "'"):
            quote = ch
            start = i + 1
            j = start
            while j < n:
                c = js_source[j]
                if c == "\\":
                    j += 2
                    continue
                if c == quote:
                    break
                if c in ("\n", "\r"):
                    break
                j += 1
            raw_lit = js_source[start:j]
            decoded = _decode_js_string_escapes(raw_lit)
            literals.append(decoded)
            code_chunks.append(js_source[i : min(j + 1, n)])
            i = j + 1 if j < n else n
            prev_sig_char = quote
            prev_ident = ""
            continue

        # Template literal `...` (extract static text chunks, recurse minimally around ${})
        if ch == "`":
            j = i + 1
            chunk_start = j
            depth = 0
            while j < n:
                c = js_source[j]
                if c == "\\":
                    j += 2
                    continue
                if depth == 0:
                    if c == "`":
                        if j > chunk_start:
                            literals.append(_decode_js_string_escapes(js_source[chunk_start:j]))
                        j += 1
                        break
                    if c == "$" and j + 1 < n and js_source[j + 1] == "{":
                        if j > chunk_start:
                            literals.append(_decode_js_string_escapes(js_source[chunk_start:j]))
                        depth = 1
                        j += 2
                        continue
                else:
                    if c == "{":
                        depth += 1
                    elif c == "}":
                        depth -= 1
                        if depth == 0:
                            chunk_start = j + 1
                    elif c in ('"', "'"):
                        q = c
                        k = j + 1
                        while k < n:
                            if js_source[k] == "\\":
                                k += 2
                                continue
                            if js_source[k] == q:
                                break
                            k += 1
                        literals.append(_decode_js_string_escapes(js_source[j + 1 : k]))
                        j = k + 1
                        continue
                j += 1
            code_chunks.append(js_source[i:j])
            i = j
            prev_sig_char = "`"
            prev_ident = ""
            continue

        # Heuristic regex literal /.../flags
        if ch == "/" and (
            prev_sig_char == ""
            or prev_sig_char in regex_prev_chars
            or prev_ident in regex_prev_keywords
        ):
            j = i + 1
            in_class = False
            valid_regex = False
            while j < n:
                c = js_source[j]
                if c == "\\":
                    j += 2
                    continue
                if c in ("\n", "\r"):
                    break
                if c == "[":
                    in_class = True
                elif c == "]":
                    in_class = False
                elif c == "/" and not in_class:
                    j += 1
                    while j < n and js_source[j].isalpha():
                        j += 1
                    valid_regex = True
                    break
                j += 1
            if valid_regex:
                code_chunks.append(js_source[i:j])
                i = j
                prev_sig_char = "/"
                prev_ident = ""
                continue

        # Identifier tracking for regex disambiguation
        if ch.isalpha() or ch in ("_", "$"):
            j = i + 1
            while j < n and (js_source[j].isalnum() or js_source[j] in ("_", "$")):
                j += 1
            ident = js_source[i:j]
            code_chunks.append(ident)
            prev_ident = ident
            prev_sig_char = ident[-1]
            i = j
            continue

        code_chunks.append(ch)
        if not ch.isspace():
            prev_sig_char = ch
            prev_ident = ""
        i += 1

    return "".join(code_chunks), literals


def _count_real_zh_strings(strings: list[str]) -> tuple[int, int]:
    """Return (distinct_zh_ui_count, kana_literal_count) cleanly filtering JA/KO traps."""
    kana_count = 0
    candidate_cjk: set[str] = set()
    simplified_exclusive_cjk: set[str] = set()
    common_ui_cjk: set[str] = set()

    for raw in strings:
        s = raw.strip()
        if not s or len(s) > 400:
            continue
        if KANA_RE.search(s):
            kana_count += 1
            continue
        if KANA_OR_HANGUL_RE.search(s):
            continue
        if not CJK_RE.search(s):
            continue
        if s in LANG_SELECTOR_NOISE:
            continue
        candidate_cjk.add(s)
        if any(c in SIMPLIFIED_ZH_EXCLUSIVE_CHARS for c in s):
            simplified_exclusive_cjk.add(s)
            common_ui_cjk.add(s)
        elif any(c in ZH_UI_COMMON_CHARS for c in s):
            common_ui_cjk.add(s)

    # If the bundle ships a Japanese locale (kana_count >= 5), require Simplified-Chinese-exclusive
    # characters so pure-Kanji Japanese strings (e.g. 設定/詳細/削除/自動 in Decky LSFG-VK ja.json)
    # NEVER trigger a false-positive native_zh classification.
    if kana_count >= 5:
        return len(simplified_exclusive_cjk), kana_count

    # Otherwise accept distinct kana/hangul-free CJK strings as long as real Chinese UI chars exist
    if len(common_ui_cjk) >= 2:
        return len(candidate_cjk), kana_count
    return len(simplified_exclusive_cjk), kana_count


def _has_external_zh_locale_in_zip(zf: zipfile.ZipFile, plugin_dir: str) -> bool:
    """Check for genuine external Chinese runtime locale files (.mo/.po/.json/.ftl) in ZIP."""
    locale_dir_hints = ("translations/", "locales/", "i18n/", "lang/", "localization/")
    zh_stem_re = re.compile(
        r"(?:^|/)(?:zh[-_]?cn|zh[-_]?hans|schinese|zh)(?:\.(?:mo|po|json|ftl))$",
        re.IGNORECASE,
    )
    prefix = f"{plugin_dir}/"

    for info in zf.infolist():
        if info.is_dir():
            continue
        norm = info.filename.replace("\\", "/")
        if not norm.startswith(prefix):
            continue
        rel = norm[len(prefix) :]
        rel_lower = rel.lower()
        if not any(hint in rel_lower for hint in locale_dir_hints):
            continue
        if not zh_stem_re.search(rel_lower):
            continue

        if rel_lower.endswith(".mo"):
            if info.file_size < 400 or info.file_size > 5 * 1024 * 1024:
                continue
            data = zf.read(info)
            if data[:4] in GETTEXT_MO_MAGICS:
                return True
        elif info.file_size <= 2 * 1024 * 1024:
            text = zf.read(info).decode("utf-8", errors="replace")
            extracted: list[str] = []
            if rel_lower.endswith(".json"):
                try:
                    parsed = json.loads(text)
                    stack: list[object] = [parsed]
                    while stack:
                        cur = stack.pop()
                        if isinstance(cur, str):
                            extracted.append(cur)
                        elif isinstance(cur, dict):
                            stack.extend(cur.values())
                        elif isinstance(cur, list):
                            stack.extend(cur)
                except Exception:
                    continue
            elif rel_lower.endswith(".po"):
                for m in re.finditer(r'msgstr\s+"((?:\\.|[^"\\])*)"', text):
                    extracted.append(_decode_js_string_escapes(m.group(1)))
            else:  # .ftl
                for line in text.splitlines():
                    stripped = line.strip()
                    if not stripped or stripped.startswith("#"):
                        continue
                    if "=" in stripped:
                        extracted.append(stripped.split("=", 1)[1].strip())
            zh_count, _ = _count_real_zh_strings(extracted)
            if zh_count >= 5:
                return True
    return False


def _is_steam_token_delegated(stripped_js: str, bundle_bytes: int) -> bool:
    """Detect compact plugins (e.g. Bluetooth) delegating UI text to Steam LocalizationManager."""
    if bundle_bytes >= 100 * 1024:
        return False
    token_calls = len(
        re.findall(
            r"(?:LocalizationManager\.m_map(?:Fallback)?Tokens|LocalizeString\s*\()",
            stripped_js,
        )
    )
    if token_calls < 1:
        return False
    # Reject bundles with substantial hardcoded English UI props (e.g. TabMaster)
    hardcoded_ui = re.findall(
        r"""\b(?:label|title|description|strTitle|strDescription)\s*:\s*["']([A-Za-z][A-Za-z0-9 ,.!?'/-]{2,})["']""",
        stripped_js,
    )
    if len(set(hardcoded_ui)) >= 5:
        return False
    return True


def _normalize_match_key(value: str) -> str:
    return re.sub(r"[^a-z0-9]+", "", value.strip().lower())


def find_matching_i18n_pack(
    packs: list[dict],
    plugin_id: str,
    plugin_dir: str,
    plugin_name: str,
) -> dict | None:
    id_key = _normalize_match_key(plugin_id)
    dir_key = _normalize_match_key(plugin_dir)
    name_key = _normalize_match_key(plugin_name)

    for pack in packs:
        pack_id = str(pack.get("id") or "")
        if pack_id == plugin_id or _normalize_match_key(pack_id) == id_key:
            return pack
        for d in pack.get("match_dirs") or []:
            if isinstance(d, str) and _normalize_match_key(d) == dir_key:
                return pack
        for nm in pack.get("match_names") or []:
            if isinstance(nm, str) and _normalize_match_key(nm) == name_key:
                return pack
    return None


def dry_run_pack_matches(literals: list[str], pack: dict) -> int:
    """Count how many curated pack entries match literal strings inside dist/index.js."""
    literal_set = set(literals)
    hits = 0
    for entry in pack.get("entries") or []:
        if isinstance(entry, dict):
            en = entry.get("en")
            if isinstance(en, str) and en in literal_set:
                hits += 1
    return hits


def detect_zip_i18n_status(
    zip_bytes: bytes,
    plugin_id: str,
    plugin_dir: str,
    plugin_name: str,
    packs: list[dict],
) -> tuple[str, int, dict]:
    """Empirical 5-way i18n detector matching src-tauri/src/core/decky_i18n.rs.

    Returns (i18n_status, i18n_entry_count, audit_details) where i18n_status is one of:
      "native_zh" | "steam_tokens" | "patch_available" | "english_only"
    """
    audit: dict[str, object] = {}
    with zipfile.ZipFile(io.BytesIO(zip_bytes), "r") as zf:
        # 1. External locale files (translations/zh-CN.mo, locales/zh-CN.json, etc.)
        if _has_external_zh_locale_in_zip(zf, plugin_dir):
            audit["reason"] = "external_zh_locale"
            return "native_zh", 0, audit

        dist_key = f"{plugin_dir}/dist/index.js"
        try:
            js_bytes = zf.read(dist_key)
        except KeyError:
            return "english_only", 0, {"reason": "missing_dist_index"}

    js_source = js_bytes.decode("utf-8", errors="replace")
    stripped_js, literals = extract_js_string_literals_and_strip_comments(js_source)

    # 2. Compact bundle delegating all UI strings via Steam LocalizationManager.m_mapTokens
    if _is_steam_token_delegated(stripped_js, len(js_bytes)):
        audit["reason"] = "steam_m_map_tokens"
        return "steam_tokens", 0, audit

    # 3. Bundled Simplified Chinese UI string literals (comments stripped, \uXXXX decoded,
    #    Kana/Hangul excluded, Japanese Kanji disambiguated)
    zh_count, kana_count = _count_real_zh_strings(literals)
    audit["zh_ui_literals"] = zh_count
    audit["kana_literals"] = kana_count
    if zh_count >= 8:
        audit["reason"] = "bundled_zh_literals"
        return "native_zh", 0, audit

    # 4. Matched curated i18n pack -> patch_available
    matched_pack = find_matching_i18n_pack(packs, plugin_id, plugin_dir, plugin_name)
    if matched_pack is not None:
        entries = matched_pack.get("entries") or []
        entry_count = len(entries) if isinstance(entries, list) else 0
        dry_hits = dry_run_pack_matches(literals, matched_pack)
        min_matches = int(matched_pack.get("min_matches") or 1)
        audit["pack_id"] = matched_pack.get("id")
        audit["dry_run_hits"] = dry_hits
        audit["min_matches"] = min_matches
        if dry_hits >= min_matches:
            return "patch_available", dry_hits, audit
        audit["reason"] = "pack_below_min_matches"
        return "english_only", 0, audit

    # 5. English-only (no curated dictionary pack yet)
    return "english_only", 0, audit


def load_i18n_packs(packs_dir: Path | None) -> list[dict]:
    """Load and validate i18n/decky-packs/*.json (gracefully returns [] if absent)."""
    if packs_dir is None or not packs_dir.is_dir():
        return []

    packs: list[dict] = []
    seen_ids: set[str] = set()
    allowed_ctx = {"prop", "text", "i18n_table", "locale", "phrase"}

    for path in sorted(packs_dir.glob("*.json"), key=lambda p: p.name):
        raw = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(raw, dict):
            raise ValueError(f"i18n pack {path.name} must be a JSON object")
        schema_ver = int(raw.get("schema_version") or 1)
        if schema_ver != I18N_PACKS_SCHEMA_VERSION:
            raise ValueError(f"Unsupported i18n pack schema_version in {path.name}: {schema_ver}")
        pack_id = str(raw.get("id") or "").strip()
        if not pack_id:
            raise ValueError(f"i18n pack {path.name} missing non-empty 'id'")
        if pack_id in seen_ids:
            raise ValueError(f"Duplicate i18n pack id {pack_id!r} in {path.name}")
        seen_ids.add(pack_id)

        entries = raw.get("entries")
        if not isinstance(entries, list):
            raise ValueError(f"i18n pack {path.name} 'entries' must be a list")

        clean_entries: list[dict] = []
        for idx, ent in enumerate(entries):
            if not isinstance(ent, dict):
                raise ValueError(f"i18n pack {path.name} entry #{idx} must be an object")
            ctx = str(ent.get("ctx") or "text").strip()
            if ctx not in allowed_ctx:
                raise ValueError(f"i18n pack {path.name} entry #{idx} invalid ctx {ctx!r}")
            en = str(ent.get("en") or "")
            zh = str(ent.get("zh") or "")
            if not en.strip() or not zh.strip():
                raise ValueError(f"i18n pack {path.name} entry #{idx} missing en/zh text")
            item = {"ctx": ctx, "en": en, "zh": zh}
            if ent.get("key") is not None:
                item["key"] = str(ent["key"]).strip()
            clean_entries.append(item)

        pack_obj = dict(raw)
        pack_obj["schema_version"] = I18N_PACKS_SCHEMA_VERSION
        pack_obj["id"] = pack_id
        pack_obj["match_dirs"] = [
            str(x).strip() for x in (raw.get("match_dirs") or []) if isinstance(x, str) and x.strip()
        ]
        pack_obj["match_names"] = [
            str(x).strip()
            for x in (raw.get("match_names") or [])
            if isinstance(x, str) and x.strip()
        ]
        pack_obj["mode"] = str(raw.get("mode") or "js_ui_literals").strip()
        pack_obj["min_matches"] = max(1, int(raw.get("min_matches") or 3))
        pack_obj["entries"] = clean_entries
        packs.append(pack_obj)

    return packs


def compile_i18n_packs_bundle(packs: list[dict], generated_at: str) -> bytes:
    bundle = {
        "schema_version": I18N_PACKS_SCHEMA_VERSION,
        "generated_at": generated_at,
        "pack_count": len(packs),
        "packs": packs,
    }
    return (json.dumps(bundle, indent=2, ensure_ascii=False) + "\n").encode("utf-8")


# ---------------------------------------------------------------------------
# Official Decky Loader Binary Mirroring (GPL-2.0)
# ---------------------------------------------------------------------------


def validate_x86_64_elf(data: bytes) -> None:
    """Verify binary is a genuine little-endian 64-bit x86_64 ELF executable."""
    if len(data) < 64:
        raise ValueError(f"Binary too small to be a valid ELF ({len(data)} bytes)")
    if data[:4] != b"\x7fELF":
        raise ValueError(f"Invalid ELF magic header: {data[:4]!r}")
    if data[4] != 2:
        raise ValueError(f"Expected 64-bit ELF (ELFCLASS64=2), got class={data[4]}")
    if data[5] != 1:
        raise ValueError(f"Expected little-endian ELF (ELFDATA2LSB=1), got data={data[5]}")
    e_machine = int.from_bytes(data[18:20], "little")
    if e_machine != 0x3E:
        raise ValueError(f"Expected x86_64 ELF (EM_X86_64=0x3E), got e_machine=0x{e_machine:x}")


def _find_plugin_loader_asset(release_obj: dict) -> dict | None:
    assets = release_obj.get("assets") or []
    if not isinstance(assets, list):
        return None
    for asset in assets:
        if not isinstance(asset, dict):
            continue
        name = str(asset.get("name") or "").strip()
        url = str(asset.get("browser_download_url") or "").strip()
        if name == "PluginLoader" and url.startswith("https://"):
            return asset
    for asset in assets:
        if not isinstance(asset, dict):
            continue
        name = str(asset.get("name") or "").strip()
        lower = name.lower()
        url = str(asset.get("browser_download_url") or "").strip()
        if (
            lower.startswith("pluginloader")
            and not lower.endswith((".sha256", ".sig", ".txt", ".json", ".zip", ".tar.gz"))
            and url.startswith("https://")
        ):
            return asset
    return None


def truncate_utf8_bytes(text: str, max_bytes: int = MAX_RELEASE_BODY_BYTES) -> str:
    """Truncate `text` cleanly on a UTF-8 character boundary to at most `max_bytes` bytes."""
    encoded = text.encode("utf-8")
    if len(encoded) <= max_bytes:
        return text
    if max_bytes <= 0:
        return ""
    cut = max_bytes
    while cut > 0 and (encoded[cut] & 0xC0) == 0x80:
        cut -= 1
    return encoded[:cut].decode("utf-8")


def recover_previous_decky_loader_binaries(
    output_dir: Path,
    github_repo: str,
    gitcode_repo: str,
    index_tag: str,
    prev_loader_meta: dict | None = None,
    prev_loader_bytes: dict[str, bytes] | None = None,
) -> tuple[dict, list[Path]] | None:
    """Recover previously mirrored Decky Loader metadata and ELF binaries on transient GitHub API error."""
    loader_meta: dict | None = None
    if isinstance(prev_loader_meta, dict) and (
        isinstance(prev_loader_meta.get("stable"), dict)
        or isinstance(prev_loader_meta.get("prerelease"), dict)
    ):
        loader_meta = prev_loader_meta

    if loader_meta is None:
        encoded_tag = urllib.parse.quote(index_tag, safe="")
        candidate_catalog_urls = [
            f"https://github.com/{github_repo}/releases/download/{encoded_tag}/plugins-catalog.json",
            f"https://gitcode.com/{gitcode_repo}/releases/download/{encoded_tag}/plugins-catalog.json",
        ]
        for cat_url in candidate_catalog_urls:
            try:
                prev_doc = http_get_json(cat_url, timeout=20)
                if isinstance(prev_doc, dict):
                    cand = prev_doc.get("decky_loader")
                    if isinstance(cand, dict) and (
                        isinstance(cand.get("stable"), dict)
                        or isinstance(cand.get("prerelease"), dict)
                    ):
                        loader_meta = cand
                        break
            except Exception as err:
                print(
                    f"[warn] Could not fetch previous catalog from {cat_url}: {err}",
                    file=sys.stderr,
                )

    if loader_meta is None:
        return None

    written_paths: list[Path] = []
    recovered_channels: dict[str, dict] = {}
    cached_bytes = prev_loader_bytes or {}
    for ch_key, default_fname in (
        ("stable", "PluginLoader-stable"),
        ("prerelease", "PluginLoader-prerelease"),
    ):
        ch = loader_meta.get(ch_key)
        if not isinstance(ch, dict):
            continue
        asset_name = str(ch.get("asset_name") or default_fname).strip() or default_fname
        expected_sha = str(ch.get("sha256") or "").strip().lower()
        raw_bytes: bytes | None = None

        local_snap = cached_bytes.get(asset_name)
        if local_snap is not None:
            try:
                validate_x86_64_elf(local_snap)
                if not expected_sha or sha256_bytes(local_snap) == expected_sha:
                    raw_bytes = local_snap
            except Exception:
                raw_bytes = None

        if raw_bytes is None:
            for url_key in ("download_url_github", "download_url_gitcode"):
                dl_url = str(ch.get(url_key) or "").strip()
                if not dl_url.startswith("https://"):
                    continue
                try:
                    cand_bytes = http_get_bytes(dl_url, timeout=120, max_bytes=MAX_ZIP_BYTES)
                    validate_x86_64_elf(cand_bytes)
                    if expected_sha and sha256_bytes(cand_bytes) != expected_sha:
                        raise RuntimeError(
                            f"SHA-256 mismatch for cached {asset_name}: "
                            f"expected={expected_sha}, actual={sha256_bytes(cand_bytes)}"
                        )
                    raw_bytes = cand_bytes
                    break
                except Exception as dl_err:
                    print(
                        f"[warn] Could not fetch cached {asset_name} from {dl_url}: {dl_err}",
                        file=sys.stderr,
                    )

        if raw_bytes is not None:
            dest = output_dir / asset_name
            write_file_atomic(dest, raw_bytes)
            written_paths.append(dest)
            recovered_channels[ch_key] = ch

    if not written_paths:
        return None

    recovered_meta: dict[str, object] = {
        "license": str(loader_meta.get("license") or "GPL-2.0"),
        "upstream_url": str(
            loader_meta.get("upstream_url") or f"https://github.com/{DECKY_LOADER_REPO}"
        ),
    }
    recovered_meta.update(recovered_channels)
    return recovered_meta, written_paths


def fetch_and_mirror_decky_loader_binaries(
    output_dir: Path,
    github_token: str,
    github_repo: str,
    gitcode_repo: str,
    index_tag: str,
) -> tuple[dict | None, list[Path]]:
    """Mirror official SteamDeckHomebrew/decky-loader stable & prerelease binaries (GPL-2.0)."""
    releases = http_get_json(
        DECKY_LOADER_RELEASES_URL,
        headers=github_headers(github_token),
        timeout=30,
    )
    if not isinstance(releases, list):
        raise RuntimeError("Unexpected GitHub releases payload for decky-loader")

    stable_pair: tuple[dict, dict] | None = None
    prerelease_pair: tuple[dict, dict] | None = None

    for rel in releases:
        if not isinstance(rel, dict) or rel.get("draft"):
            continue
        asset = _find_plugin_loader_asset(rel)
        if asset is None:
            continue
        is_pre = bool(rel.get("prerelease"))
        if not is_pre and stable_pair is None:
            stable_pair = (rel, asset)
        elif is_pre and prerelease_pair is None:
            prerelease_pair = (rel, asset)
        if stable_pair is not None and prerelease_pair is not None:
            break

    if stable_pair is None and prerelease_pair is None:
        return None, []

    written_paths: list[Path] = []
    channels: dict[str, dict] = {}

    for channel_key, pair, asset_filename in (
        ("stable", stable_pair, "PluginLoader-stable"),
        ("prerelease", prerelease_pair, "PluginLoader-prerelease"),
    ):
        if pair is None:
            continue
        rel, asset = pair
        tag_name = str(rel.get("tag_name") or "").strip()
        published_at = str(rel.get("published_at") or "").strip()
        dl_url = str(asset["browser_download_url"]).strip()

        print(f"Downloading official Decky Loader ({channel_key} {tag_name}) ...")
        raw_bytes = http_get_bytes(dl_url, timeout=180, max_bytes=MAX_ZIP_BYTES)
        validate_x86_64_elf(raw_bytes)

        expected_size = asset.get("size")
        if expected_size is not None and len(raw_bytes) != int(expected_size):
            raise RuntimeError(
                f"Decky Loader {channel_key} size mismatch: expected={expected_size}, actual={len(raw_bytes)}"
            )

        digest = sha256_bytes(raw_bytes)
        gh_digest = str(asset.get("digest") or "").strip().lower()
        if gh_digest.startswith("sha256:"):
            expected_sha = gh_digest.removeprefix("sha256:")
            if SHA256_HEX_RE.fullmatch(expected_sha) and digest != expected_sha:
                raise RuntimeError(
                    f"Decky Loader {channel_key} SHA-256 mismatch: expected={expected_sha}, actual={digest}"
                )

        dest = output_dir / asset_filename
        write_file_atomic(dest, raw_bytes)
        written_paths.append(dest)

        channel_meta: dict[str, object] = {
            "version": tag_name,
            "published_at": published_at,
            "asset_name": asset_filename,
            "sha256": digest,
            "size_bytes": len(raw_bytes),
            "source_url": f"https://github.com/{DECKY_LOADER_REPO}/archive/refs/tags/{tag_name}.tar.gz",
            "download_url_gitcode": (
                f"https://gitcode.com/{gitcode_repo}/releases/download/{index_tag}/{asset_filename}"
            ),
            "download_url_github": (
                f"https://github.com/{github_repo}/releases/download/{index_tag}/{asset_filename}"
            ),
        }
        if channel_key == "prerelease":
            channel_meta["steam_beta_note"] = (
                "适配最新 Steam Beta 界面变动；Steam 正式版用户请优先使用正式版"
            )
        channels[channel_key] = channel_meta
        print(
            f"[ok] Decky Loader {channel_key} ({tag_name}) -> {asset_filename} "
            f"({len(raw_bytes)} bytes, sha256={digest[:12]}...)"
        )

    loader_meta: dict[str, object] = {
        "license": "GPL-2.0",
        "upstream_url": f"https://github.com/{DECKY_LOADER_REPO}",
    }
    if "stable" in channels:
        loader_meta["stable"] = channels["stable"]
    if "prerelease" in channels:
        loader_meta["prerelease"] = channels["prerelease"]
    return loader_meta, written_paths


# ---------------------------------------------------------------------------
# Deterministic Sharding (<= 40 .zips per shard)
# ---------------------------------------------------------------------------


def assign_plugin_shards(
    plugin_entries: list[dict],
    index_tag: str = DEFAULT_TAG,
    github_repo: str = DEFAULT_GITHUB_REPO,
    gitcode_repo: str = DEFAULT_GITCODE_REPO,
    max_per_shard: int = MAX_ZIPS_PER_SHARD,
) -> dict[str, list[dict]]:
    """Deterministically assign plugins (sorted by id) to <=max_per_shard shards.

    Mutates each plugin entry in-place with explicit `shard_tag`, `download_url_gitcode`,
    and `download_url_github` for 100% backward compatibility with LinDeck v0.7.0/v0.7.1.
    """
    if max_per_shard < 1:
        raise ValueError(f"max_per_shard must be >= 1, got {max_per_shard}")

    sorted_items = sorted(plugin_entries, key=lambda item: str(item["id"]))
    shards: dict[str, list[dict]] = {}
    for idx, item in enumerate(sorted_items):
        shard_num = (idx // max_per_shard) + 1
        shard_tag = f"{index_tag}-s{shard_num}"
        zip_name = str(item["zip_name"])
        item["shard_tag"] = shard_tag
        item["download_url_gitcode"] = (
            f"https://gitcode.com/{gitcode_repo}/releases/download/{shard_tag}/{zip_name}"
        )
        item["download_url_github"] = (
            f"https://github.com/{github_repo}/releases/download/{shard_tag}/{zip_name}"
        )
        shards.setdefault(shard_tag, []).append(item)

    return shards


# ---------------------------------------------------------------------------
# Upstream Plugin Resolvers (Decky Store / GitHub Releases / Local Zip)
# ---------------------------------------------------------------------------


def fetch_decky_store_index() -> dict[str, dict]:
    """Fetch Decky Store plugin catalog once and index by lowercased name."""
    raw = http_get_json(DECKY_STORE_CATALOG_URL, timeout=30)
    if not isinstance(raw, list):
        raise RuntimeError("Unexpected Decky Store catalog payload (expected JSON array)")

    by_name: dict[str, dict] = {}
    for entry in raw:
        if not isinstance(entry, dict):
            continue
        name = str(entry.get("name") or "").strip()
        if not name:
            continue
        key = name.lower()
        existing = by_name.get(key)
        if existing is None:
            by_name[key] = entry
            continue
        # Prefer visible entries, then higher download count if duplicate names exist
        cur_vis = bool(entry.get("visible"))
        old_vis = bool(existing.get("visible"))
        cur_dl = int(entry.get("downloads") or 0)
        old_dl = int(existing.get("downloads") or 0)
        if (cur_vis and not old_vis) or (cur_vis == old_vis and cur_dl > old_dl):
            by_name[key] = entry
    return by_name


def _extract_store_downloads(store_entry: dict | None) -> int:
    if not isinstance(store_entry, dict):
        return 0
    try:
        return max(0, int(store_entry.get("downloads") or 0))
    except (TypeError, ValueError):
        return 0


def resolve_store_entry_zip(
    plugin_id: str,
    entry: dict,
    fallback_name: str = "",
    fallback_author: str = "",
    fallback_description: str = "",
) -> tuple[bytes, ValidatedZipMetadata, str, int]:
    versions = entry.get("versions")
    if not isinstance(versions, list) or not versions:
        raise RuntimeError(f"Plugin '{plugin_id}' has no published versions in Decky Store")

    chosen_ver: dict | None = None
    for ver in versions:
        if not isinstance(ver, dict):
            continue
        h = str(ver.get("hash") or "").strip()
        if SHA256_HEX_RE.fullmatch(h):
            chosen_ver = ver
            break

    if chosen_ver is None:
        raise RuntimeError(f"Plugin '{plugin_id}' has no valid SHA-256 version hash in Decky Store")

    expected_hash = str(chosen_ver["hash"]).strip().lower()
    store_version = str(chosen_ver.get("name") or "").strip()
    cdn_url = DECKY_STORE_CDN_TEMPLATE.format(hash=expected_hash)
    zip_bytes = http_get_bytes(cdn_url, timeout=120)

    actual_hash = sha256_bytes(zip_bytes)
    if actual_hash != expected_hash:
        raise RuntimeError(
            f"SHA-256 mismatch for '{plugin_id}' from Decky CDN: "
            f"expected={expected_hash}, actual={actual_hash}"
        )

    store_name = str(entry.get("name") or "").strip() or fallback_name
    store_author = str(entry.get("author") or "").strip() or fallback_author or "Unknown"
    store_desc = str(entry.get("description") or "").strip()
    meta = inspect_and_validate_plugin_zip(
        zip_bytes,
        fallback_version=store_version,
        fallback_name=store_name,
        fallback_author=store_author,
        fallback_description=store_desc or fallback_description,
    )
    if store_version and meta.version == "0.0.0":
        meta.version = normalize_display_version(store_version)

    upstream_ref = f"decky-store:{store_version or meta.version} ({expected_hash[:12]})"
    downloads = _extract_store_downloads(entry)
    return zip_bytes, meta, upstream_ref, downloads


def resolve_store_plugin(
    spec: CuratedPluginSpec,
    store_index: dict[str, dict],
) -> tuple[bytes, ValidatedZipMetadata, str, int]:
    lookup_name = (spec.store_name or spec.name).strip().lower()
    entry = store_index.get(lookup_name)
    if not entry:
        raise RuntimeError(
            f"Plugin '{spec.store_name or spec.name}' not found in Decky Store catalog"
        )
    return resolve_store_entry_zip(
        plugin_id=spec.id,
        entry=entry,
        fallback_name=spec.name,
        fallback_author=spec.repo.split("/")[0],
        fallback_description=spec.summary,
    )


def resolve_local_zip_plugin(
    spec: CuratedPluginSpec,
    zip_path: Path,
) -> tuple[bytes, ValidatedZipMetadata, str]:
    if not zip_path.is_file():
        raise FileNotFoundError(f"Local plugin archive not found for '{spec.id}': {zip_path}")
    zip_bytes = zip_path.read_bytes()
    meta = inspect_and_validate_plugin_zip(
        zip_bytes,
        fallback_version="1.0.0",
        fallback_name=spec.name,
        fallback_author="LinDeck",
        fallback_description=spec.summary,
    )
    return zip_bytes, meta, f"first-party:v{meta.version} ({zip_path.name})"


def score_github_zip_asset(spec: CuratedPluginSpec, asset_name: str) -> tuple[int, str]:
    lower = asset_name.lower()
    score = 0
    if spec.prefer_asset_keyword and spec.prefer_asset_keyword.lower() in lower:
        score += 100
    if "decky" in lower:
        score += 10
    if spec.id.replace("-", "") in lower.replace("-", "").replace("_", ""):
        score += 15
    repo_name = spec.repo.split("/")[-1].lower()
    if repo_name in lower:
        score += 12
    if ".full." in lower or "-full" in lower:
        score += 8
    if "-lite" in lower or ".lite." in lower:
        score -= 25
    for bad in ("source", "src", "debug", "symbol", "windows", "win64", "macos", "darwin"):
        if bad in lower:
            score -= 50
    return (-score, lower)


def resolve_github_release_plugin(
    spec: CuratedPluginSpec,
    github_token: str,
) -> tuple[bytes, ValidatedZipMetadata, str]:
    headers = github_headers(github_token)
    releases_to_try: list[dict] = []

    latest_url = f"{GITHUB_API_BASE}/repos/{spec.repo}/releases/latest"
    try:
        latest = http_get_json(latest_url, headers=headers, timeout=30)
        if isinstance(latest, dict) and latest.get("tag_name"):
            releases_to_try.append(latest)
    except Exception as e:
        print(
            f"[warn] {spec.id}: /releases/latest unavailable ({e}); falling back to /releases",
            file=sys.stderr,
        )

    if not releases_to_try:
        list_url = f"{GITHUB_API_BASE}/repos/{spec.repo}/releases?per_page=5"
        rel_list = http_get_json(list_url, headers=headers, timeout=30)
        if isinstance(rel_list, list):
            stable = [
                r
                for r in rel_list
                if isinstance(r, dict) and not r.get("draft") and not r.get("prerelease")
            ]
            pre = [
                r
                for r in rel_list
                if isinstance(r, dict) and not r.get("draft") and r.get("prerelease")
            ]
            releases_to_try.extend(stable or pre)

    if not releases_to_try:
        raise RuntimeError(f"No GitHub releases found for {spec.repo}")

    last_err: Exception | None = None
    for rel in releases_to_try:
        tag_name = str(rel.get("tag_name") or "").strip()
        assets = rel.get("assets") or []
        if not isinstance(assets, list):
            continue

        zip_assets = [
            a
            for a in assets
            if isinstance(a, dict)
            and str(a.get("name") or "").lower().endswith(".zip")
            and str(a.get("browser_download_url") or "").startswith("https://")
        ]
        zip_assets.sort(key=lambda a: score_github_zip_asset(spec, str(a.get("name") or "")))

        for asset in zip_assets:
            dl_url = str(asset["browser_download_url"]).strip()
            asset_name = str(asset["name"]).strip()
            try:
                zip_bytes = http_get_bytes(dl_url, timeout=120)
                meta = inspect_and_validate_plugin_zip(
                    zip_bytes,
                    fallback_version=tag_name,
                    fallback_name=spec.name,
                    fallback_author=spec.repo.split("/")[0],
                    fallback_description=spec.summary,
                )
                return zip_bytes, meta, f"github-release:{tag_name} ({asset_name})"
            except Exception as e:
                last_err = e
                print(
                    f"[warn] {spec.id}: skipping GitHub asset '{asset_name}': {e}",
                    file=sys.stderr,
                )

    raise RuntimeError(
        f"No valid compiled Decky plugin .zip asset found in GitHub releases for {spec.repo}: {last_err}"
    )


# ---------------------------------------------------------------------------
# Attribution & Concise Release Notes (< 30 KiB safe)
# ---------------------------------------------------------------------------


def render_attribution_md(
    generated_at: str,
    tag: str,
    plugin_entries: list[dict],
    upstream_refs: dict[str, str],
    decky_loader_meta: dict | None = None,
    shard_tags: list[str] | None = None,
    i18n_pack_count: int = 0,
) -> str:
    shard_display = ", ".join(f"`{s}`" for s in (shard_tags or [])) or f"`{tag}`"
    lines = [
        "# LinDeck Decky Plugin Catalog & Loader Mirror — Attribution & Licenses",
        "",
        f"- **Index Tag**: `{tag}`",
        f"- **Shard Tags**: {shard_display} (<= {MAX_ZIPS_PER_SHARD} archives/shard)",
        f"- **Generated At (UTC)**: `{generated_at}`",
        f"- **Mirrored Plugins**: `{len(plugin_entries)}` (strictly compliant OSI-licensed plugins + first-party MIT `LinDeck Companion` + unmodified `Decky LSFG-VK` v2 with explicit attribution)",
        f"- **Compiled Chinese Localization Packs**: `{i18n_pack_count}` (`i18n-packs.json`)",
        "",
        "LinDeck mirrors unmodified compiled plugin archives and official Decky Loader binaries",
        "strictly to improve download reliability for Steam Deck users on direct connections.",
        "All copyright, trademarks, and source code remain the property of their respective",
        "upstream authors. Complete corresponding source code for every GPL/BSD/MIT plugin and",
        "Decky Loader binary is available at the upstream repository links listed below.",
        "",
        "> **Special Attribution for `Decky LSFG-VK` (`decky-lsfg-vk`)**:",
        "> The `xXJSONDeruloXx/decky-lsfg-vk` plugin code is licensed under `BSD-3-Clause`.",
        "> Its upstream release ZIP bundles the unmodified `lsfg-vk` v2.0.0 Vulkan layer by",
        "> PancakeTAS ([https://lsfg-vk.dev](https://lsfg-vk.dev)), licensed under `CC BY-NC-ND 4.0`,",
        "> which permits unmodified non-commercial redistribution with attribution. LinDeck mirrors",
        "> the upstream release archive strictly unmodified and non-commercially.",
        "",
    ]

    if decky_loader_meta:
        lines.extend(
            [
                "## Official Decky Loader Binaries (`GPL-2.0`)",
                "",
                f"- **Upstream Repository**: [{DECKY_LOADER_REPO}](https://github.com/{DECKY_LOADER_REPO})",
                "- **License**: `GPL-2.0` (corresponding upstream tag source tarballs linked below)",
                "",
                "| Channel | Version | Asset | Size | Corresponding Source | SHA-256 |",
                "| --- | --- | --- | --- | --- | --- |",
            ]
        )
        for ch_key in ("stable", "prerelease"):
            ch = decky_loader_meta.get(ch_key)
            if not isinstance(ch, dict):
                continue
            ver = ch.get("version", "")
            src_url = ch.get("source_url", "")
            lines.append(
                f"| `{ch_key}` "
                f"| `{ver}` "
                f"| `{ch.get('asset_name', '')}` "
                f"| `{ch.get('size_bytes', 0)}` B "
                f"| [{ver}.tar.gz]({src_url}) "
                f"| `{str(ch.get('sha256', ''))[:16]}…` |"
            )
        lines.append("")

    lines.extend(
        [
            "## Mirrored Decky Plugins",
            "",
            "| Plugin | Version | Shard | CN Network | i18n | License | Author | Upstream Repository | Upstream Ref | Mirror Archive | SHA-256 |",
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
        ]
    )
    for item in plugin_entries:
        ref = upstream_refs.get(item["id"], item["version"])
        upstream_url = str(item["upstream_url"])
        if upstream_url.startswith("https://github.com/"):
            repo_short = upstream_url.removeprefix("https://github.com/")
        else:
            repo_short = upstream_url.removeprefix("https://")
        tier = item.get("cn_network_tier", "direct")
        shard = item.get("shard_tag", tag)
        i18n_st = item.get("i18n_status", "english_only")
        lines.append(
            f"| {item['name']} (`{item['id']}`) "
            f"| `{item['version']}` "
            f"| `{shard}` "
            f"| `{tier}` "
            f"| `{i18n_st}` "
            f"| `{item['license']}` "
            f"| {item['author']} "
            f"| [{repo_short}]({upstream_url}) "
            f"| `{ref}` "
            f"| `{item['zip_name']}` "
            f"| `{item['sha256'][:16]}…` |"
        )
    lines.append("")
    lines.append(
        "> Full 64-character SHA-256 digests are published in `PLUGINS_SHA256SUMS.txt` "
        "and `plugins-catalog.json`."
    )
    lines.append("")
    return "\n".join(lines)


def render_release_notes_summary(
    catalog_doc: dict,
    shard_tag: str | None = None,
    shard_zip_count: int | None = None,
) -> str:
    """Render a concise release body guaranteed to stay well under 30 KiB (avoids truncation)."""
    index_tag = str(catalog_doc.get("tag") or DEFAULT_TAG)
    generated_at = str(catalog_doc.get("generated_at") or "")
    plugins = catalog_doc.get("plugins") or []
    shard_tags = catalog_doc.get("shard_tags") or []
    i18n_meta = catalog_doc.get("i18n_packs") or {}
    loader_meta = catalog_doc.get("decky_loader") or {}

    if shard_tag is not None:
        lines = [
            f"# LinDeck Decky Plugin Mirror Shard (`{shard_tag}`)",
            "",
            f"- **Parent Catalog Index Tag**: `{index_tag}`",
            f"- **Generated At (UTC)**: `{generated_at}`",
            f"- **Archives in This Shard**: `{shard_zip_count if shard_zip_count is not None else 0}` (cap: `{MAX_ZIPS_PER_SHARD}`)",
            "",
            "This prerelease is a deterministic archive shard referenced by `plugins-catalog.json` "
            f"on `{index_tag}`. Full upstream repository links, licenses, and SHA-256 checksums are "
            f"published in `ATTRIBUTION.md` and `PLUGINS_SHA256SUMS.txt` attached to `{index_tag}`.",
            "",
        ]
    else:
        lines = [
            "# LinDeck Decky Plugin Catalog Mirror (Index Release)",
            "",
            f"- **Index Tag**: `{index_tag}`",
            f"- **Generated At (UTC)**: `{generated_at}`",
            f"- **Mirrored Plugins**: `{len(plugins)}` across `{len(shard_tags)}` shard(s): "
            + (", ".join(f"`{t}`" for t in shard_tags) if shard_tags else "none"),
            f"- **Chinese Localization Packs (`i18n-packs.json`)**: `{i18n_meta.get('pack_count', 0)}`",
        ]
        if isinstance(loader_meta, dict) and (
            "stable" in loader_meta or "prerelease" in loader_meta
        ):
            stable_v = (loader_meta.get("stable") or {}).get("version", "N/A")
            pre_v = (loader_meta.get("prerelease") or {}).get("version", "N/A")
            lines.append(
                f"- **Official Decky Loader (`GPL-2.0`)**: stable `{stable_v}` (`PluginLoader-stable`), "
                f"prerelease `{pre_v}` (`PluginLoader-prerelease`)"
            )
        lines.extend(
            [
                "",
                "## Full License Attribution & Checksums",
                "",
                "- Full per-plugin license table, upstream source links, and `Decky LSFG-VK` / "
                "`SteamDeckHomebrew/decky-loader` (`GPL-2.0`) notices are attached in **`ATTRIBUTION.md`**.",
                "- Full 64-character SHA-256 digests for the catalog index, `i18n-packs.json`, "
                "`PluginLoader-*` binaries, and every sharded `.zip` are published in **`PLUGINS_SHA256SUMS.txt`**.",
                "",
            ]
        )

    body = "\n".join(lines)
    return truncate_utf8_bytes(body, MAX_RELEASE_BODY_BYTES)


def write_file_atomic(dest: Path, data: bytes) -> None:
    tmp = dest.with_name(f".{dest.name}.tmp")
    tmp.write_bytes(data)
    os.replace(tmp, dest)


# ---------------------------------------------------------------------------
# Full Hybrid 2-Layer Catalog Build
# ---------------------------------------------------------------------------


def build_catalog(
    output_dir: Path,
    tag: str,
    min_plugins: int,
    github_token: str,
    github_repo: str = DEFAULT_GITHUB_REPO,
    gitcode_repo: str = DEFAULT_GITCODE_REPO,
    local_companion_zip: Path | None = None,
    i18n_packs_dir: Path | None = None,
    enable_store_auto_ingest: bool = True,
    skip_decky_loader: bool = False,
) -> Path:
    verify_curated_licenses()
    output_dir.mkdir(parents=True, exist_ok=True)

    # Snapshot previous decky_loader metadata & binaries before cleaning output_dir
    prev_loader_meta: dict | None = None
    prev_loader_bytes: dict[str, bytes] = {}
    prev_catalog_path = output_dir / "plugins-catalog.json"
    if prev_catalog_path.is_file():
        try:
            prev_doc = json.loads(prev_catalog_path.read_text(encoding="utf-8"))
            if isinstance(prev_doc, dict) and isinstance(prev_doc.get("decky_loader"), dict):
                prev_loader_meta = prev_doc["decky_loader"]
        except Exception:
            prev_loader_meta = None
    for loader_name in ("PluginLoader-stable", "PluginLoader-prerelease"):
        lp = output_dir / loader_name
        if lp.is_file():
            try:
                prev_loader_bytes[loader_name] = lp.read_bytes()
            except OSError:
                pass

    # Remove stale artifacts from a prior local build in the same output dir
    for old_zip in output_dir.glob("*.zip"):
        old_zip.unlink()
    for stale_name in ("PluginLoader-stable", "PluginLoader-prerelease", "i18n-packs.json"):
        stale_file = output_dir / stale_name
        if stale_file.is_file():
            stale_file.unlink()

    i18n_packs = load_i18n_packs(i18n_packs_dir)
    print(f"Loaded {len(i18n_packs)} curated Chinese i18n pack(s) from {i18n_packs_dir}.")

    store_index: dict[str, dict] = {}
    try:
        print(f"Fetching Decky Store catalog from {DECKY_STORE_CATALOG_URL} ...")
        store_index = fetch_decky_store_index()
        print(f"Loaded {len(store_index)} entries from Decky Store.")
    except Exception as e:
        print(
            f"[warn] Failed to fetch Decky Store catalog ({e}); store plugins will be skipped.",
            file=sys.stderr,
        )

    plugin_entries: list[dict] = []
    upstream_refs: dict[str, str] = {}
    checksum_targets: list[Path] = []
    failures: list[str] = []
    covered_store_names: set[str] = set()
    used_ids: set[str] = set()

    # =========================================================================
    # Layer 1: Curated Plugins (including first-party LinDeck Companion)
    # =========================================================================
    for spec in CURATED_PLUGINS:
        store_lookup = (spec.store_name or spec.name).strip().lower()
        store_entry_for_dl = store_index.get(store_lookup)
        downloads = _extract_store_downloads(store_entry_for_dl)

        if spec.source_type == "local_zip":
            if local_companion_zip is None:
                print(
                    f"[warn] {spec.id}: --local-companion-zip not provided; skipping local first-party archive.",
                    file=sys.stderr,
                )
                continue
            zip_bytes, meta, upstream_ref = resolve_local_zip_plugin(spec, local_companion_zip)
        else:
            covered_store_names.add(store_lookup)
            if spec.store_name:
                covered_store_names.add(spec.store_name.strip().lower())
            covered_store_names.add(spec.name.strip().lower())
            try:
                if spec.source_type == "decky_store":
                    try:
                        if not store_index:
                            raise RuntimeError("Decky Store catalog unavailable")
                        zip_bytes, meta, upstream_ref, downloads = resolve_store_plugin(
                            spec, store_index
                        )
                    except Exception as store_err:
                        if spec.upstream_url_override is None:
                            print(
                                f"[warn] {spec.id}: Decky Store failed ({store_err}); falling back to GitHub releases",
                                file=sys.stderr,
                            )
                            zip_bytes, meta, upstream_ref = resolve_github_release_plugin(
                                spec, github_token
                            )
                        else:
                            raise
                elif spec.source_type == "github":
                    try:
                        zip_bytes, meta, upstream_ref = resolve_github_release_plugin(
                            spec, github_token
                        )
                    except Exception as gh_err:
                        if spec.store_name and store_index:
                            print(
                                f"[warn] {spec.id}: GitHub release failed ({gh_err}); falling back to Decky Store '{spec.store_name}'",
                                file=sys.stderr,
                            )
                            zip_bytes, meta, upstream_ref, downloads = resolve_store_plugin(
                                spec, store_index
                            )
                        else:
                            raise
                else:
                    raise ValueError(f"Unsupported source_type: {spec.source_type}")
            except Exception as e:
                failures.append(f"{spec.id}: {e}")
                print(f"[warn] Failed to sync curated plugin '{spec.id}': {e}", file=sys.stderr)
                continue

        safe_ver = sanitize_version_for_filename(meta.version)
        zip_name = f"{spec.id}-{safe_ver}.zip"
        zip_path = output_dir / zip_name
        write_file_atomic(zip_path, zip_bytes)

        digest = sha256_bytes(zip_bytes)
        size_bytes = len(zip_bytes)
        i18n_status, i18n_entry_count, i18n_audit = detect_zip_i18n_status(
            zip_bytes, spec.id, meta.plugin_dir, spec.name, i18n_packs
        )
        if i18n_status == "patch_available":
            dry_hits = int(i18n_audit.get("dry_run_hits") or 0)
            min_hits = int(i18n_audit.get("min_matches") or 1)
            if dry_hits < min_hits:
                print(
                    f"[warn] [i18n] {spec.id}: pack '{i18n_audit.get('pack_id')}' matched only "
                    f"{dry_hits}/{i18n_entry_count} literals (min_matches={min_hits}).",
                    file=sys.stderr,
                )

        entry = {
            "id": spec.id,
            "plugin_dir": meta.plugin_dir,
            "name": spec.name,
            "zh_name": spec.zh_name,
            "aliases": list(spec.aliases),
            "category": spec.category,
            "cn_network_tier": spec.cn_network_tier,
            "cn_network_note": spec.cn_network_note,
            "summary": spec.summary,
            "description": meta.description or spec.summary,
            "author": meta.author,
            "license": spec.license,
            "upstream_url": spec.upstream_url,
            "version": meta.version,
            "downloads": downloads,
            "is_first_party": spec.is_first_party,
            "i18n_status": i18n_status,
            "i18n_entry_count": i18n_entry_count,
            "zip_name": zip_name,
            "sha256": digest,
            "size_bytes": size_bytes,
            "requires_root": meta.requires_root,
        }
        plugin_entries.append(entry)
        upstream_refs[spec.id] = upstream_ref
        checksum_targets.append(zip_path)
        used_ids.add(spec.id)
        print(
            f"[ok] [L1] {spec.id} -> {zip_name} ({size_bytes} B, dl={downloads}, "
            f"i18n={i18n_status}/{i18n_entry_count}, root={meta.requires_root}, sha256={digest[:12]}...)"
        )

    # =========================================================================
    # Layer 2: Compliant Visible Decky Store Auto-Ingest
    # =========================================================================
    if enable_store_auto_ingest and store_index:
        gitmodules = fetch_decky_db_gitmodules(github_token)
        gh_license_cache: dict[str, str | None] = {}

        remaining_entries = sorted(
            [
                e
                for k, e in store_index.items()
                if e.get("visible") is True
                and k not in covered_store_names
                and k not in SKIPPED_STORE_NAMES
            ],
            key=lambda e: (-_extract_store_downloads(e), str(e.get("name") or "").lower()),
        )
        print(
            f"Layer-2 auto-ingest evaluating {len(remaining_entries)} remaining visible Decky Store entries ..."
        )

        for store_entry in remaining_entries:
            store_name = str(store_entry.get("name") or "").strip()
            store_desc = str(store_entry.get("description") or "").strip()
            store_tags = [
                str(t).strip()
                for t in (store_entry.get("tags") or [])
                if isinstance(t, str) and t.strip()
            ]
            tentative_id = slugify_plugin_id(store_name, used_ids)

            blocked, reason = is_compliance_blocked(store_name, store_desc, tentative_id, "")
            if blocked:
                print(f"[compliance] Blocked store plugin '{store_name}': {reason}")
                continue

            try:
                zip_bytes, meta, upstream_ref, downloads = resolve_store_entry_zip(
                    plugin_id=tentative_id,
                    entry=store_entry,
                    fallback_name=store_name,
                )

                repo_url = (
                    lookup_gitmodules_repo(gitmodules, store_name, meta.plugin_dir)
                    or extract_repo_url_from_zip(zip_bytes)
                    or ""
                )

                # Re-check compliance against extracted zip metadata & resolved repo URL
                blocked2, reason2 = is_compliance_blocked(
                    meta.name, meta.description, tentative_id, repo_url
                )
                if blocked2:
                    print(f"[compliance] Blocked store plugin '{store_name}' post-inspect: {reason2}")
                    continue

                osi_license = detect_osi_license_from_zip(zip_bytes)
                if osi_license is None and repo_url:
                    osi_license = fetch_github_repo_license(repo_url, github_token, gh_license_cache)
                if osi_license is None or osi_license not in ALLOWED_OSI_LICENSES:
                    print(
                        f"[warn] [L2] Skipping '{store_name}': could not verify allowlisted OSI license.",
                        file=sys.stderr,
                    )
                    continue

                if not repo_url:
                    repo_url = "https://plugins.deckbrew.xyz/"

                safe_ver = sanitize_version_for_filename(meta.version)
                zip_name = f"{tentative_id}-{safe_ver}.zip"
                zip_path = output_dir / zip_name
                write_file_atomic(zip_path, zip_bytes)

                digest = sha256_bytes(zip_bytes)
                size_bytes = len(zip_bytes)
                category = infer_layer2_category(store_name, meta.description or store_desc, store_tags)
                cn_tier, cn_note = infer_layer2_cn_network(
                    store_name, meta.description or store_desc, store_tags
                )
                i18n_status, i18n_entry_count, _ = detect_zip_i18n_status(
                    zip_bytes, tentative_id, meta.plugin_dir, store_name, i18n_packs
                )

                entry = {
                    "id": tentative_id,
                    "plugin_dir": meta.plugin_dir,
                    "name": store_name,
                    "zh_name": store_name,
                    "aliases": [meta.plugin_dir] if meta.plugin_dir != store_name else [],
                    "category": category,
                    "cn_network_tier": cn_tier,
                    "cn_network_note": cn_note,
                    "summary": meta.description or store_desc or f"Decky 商店社区插件：{store_name}",
                    "description": meta.description or store_desc,
                    "author": meta.author,
                    "license": osi_license,
                    "upstream_url": repo_url,
                    "version": meta.version,
                    "downloads": downloads,
                    "is_first_party": False,
                    "i18n_status": i18n_status,
                    "i18n_entry_count": i18n_entry_count,
                    "zip_name": zip_name,
                    "sha256": digest,
                    "size_bytes": size_bytes,
                    "requires_root": meta.requires_root,
                }
                plugin_entries.append(entry)
                upstream_refs[tentative_id] = upstream_ref
                checksum_targets.append(zip_path)
                used_ids.add(tentative_id)
                print(
                    f"[ok] [L2] {tentative_id} -> {zip_name} ({size_bytes} B, dl={downloads}, "
                    f"lic={osi_license}, i18n={i18n_status}, sha256={digest[:12]}...)"
                )
            except Exception as e:
                failures.append(f"L2:{store_name}: {e}")
                print(f"[warn] [L2] Failed to ingest store plugin '{store_name}': {e}", file=sys.stderr)

    if len(plugin_entries) < min_plugins:
        raise RuntimeError(
            f"Only {len(plugin_entries)} plugins succeeded "
            f"(minimum required: {min_plugins}). Failures: {'; '.join(failures)}"
        )

    # =========================================================================
    # Deterministic Sharding (<= 40 .zips per shard)
    # =========================================================================
    shards = assign_plugin_shards(
        plugin_entries,
        index_tag=tag,
        github_repo=github_repo,
        gitcode_repo=gitcode_repo,
        max_per_shard=MAX_ZIPS_PER_SHARD,
    )
    shard_tags = list(shards.keys())
    print(
        f"Assigned {len(plugin_entries)} plugins across {len(shard_tags)} shard(s): "
        + ", ".join(f"{st}={len(items)}" for st, items in shards.items())
    )

    # =========================================================================
    # Official Decky Loader Stable + Pre-Release Binaries (GPL-2.0)
    # =========================================================================
    decky_loader_meta: dict | None = None
    loader_files: list[Path] = []
    if not skip_decky_loader:
        try:
            decky_loader_meta, loader_files = fetch_and_mirror_decky_loader_binaries(
                output_dir=output_dir,
                github_token=github_token,
                github_repo=github_repo,
                gitcode_repo=gitcode_repo,
                index_tag=tag,
            )
            checksum_targets.extend(loader_files)
        except Exception as e:
            print(
                f"[warn] Failed to mirror Decky Loader binaries from GitHub ({e}); "
                "attempting to preserve previous mirrored decky_loader metadata...",
                file=sys.stderr,
            )
            recovered = recover_previous_decky_loader_binaries(
                output_dir=output_dir,
                github_repo=github_repo,
                gitcode_repo=gitcode_repo,
                index_tag=tag,
                prev_loader_meta=prev_loader_meta,
                prev_loader_bytes=prev_loader_bytes,
            )
            if recovered is None:
                raise RuntimeError(
                    f"Failed to mirror Decky Loader binaries ({e}) and no previous mirrored "
                    "decky_loader metadata was available; refusing to drop decky_loader from catalog"
                ) from e
            decky_loader_meta, loader_files = recovered
            checksum_targets.extend(loader_files)

    # =========================================================================
    # Compile i18n-packs.json, plugins-catalog.json, ATTRIBUTION.md, SHA256SUMS
    # =========================================================================
    generated_at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    i18n_packs_bytes = compile_i18n_packs_bundle(i18n_packs, generated_at)
    i18n_packs_path = output_dir / "i18n-packs.json"
    write_file_atomic(i18n_packs_path, i18n_packs_bytes)
    i18n_packs_sha = sha256_bytes(i18n_packs_bytes)
    i18n_packs_meta = {
        "schema_version": I18N_PACKS_SCHEMA_VERSION,
        "asset_name": "i18n-packs.json",
        "pack_count": len(i18n_packs),
        "sha256": i18n_packs_sha,
        "size_bytes": len(i18n_packs_bytes),
        "download_url_gitcode": (
            f"https://gitcode.com/{gitcode_repo}/releases/download/{tag}/i18n-packs.json"
        ),
        "download_url_github": (
            f"https://github.com/{github_repo}/releases/download/{tag}/i18n-packs.json"
        ),
    }

    catalog_doc: dict[str, object] = {
        "schema_version": CATALOG_SCHEMA_VERSION,
        "generated_at": generated_at,
        "tag": tag,
        "shard_tags": shard_tags,
        "max_zips_per_shard": MAX_ZIPS_PER_SHARD,
        "i18n_packs": i18n_packs_meta,
        "i18n_packs_sha256": i18n_packs_sha,
        "plugins": plugin_entries,
    }
    if decky_loader_meta is not None:
        catalog_doc["decky_loader"] = decky_loader_meta

    catalog_path = output_dir / "plugins-catalog.json"
    catalog_bytes = (json.dumps(catalog_doc, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    write_file_atomic(catalog_path, catalog_bytes)

    attribution_path = output_dir / "ATTRIBUTION.md"
    attribution_text = render_attribution_md(
        generated_at=generated_at,
        tag=tag,
        plugin_entries=plugin_entries,
        upstream_refs=upstream_refs,
        decky_loader_meta=decky_loader_meta,
        shard_tags=shard_tags,
        i18n_pack_count=len(i18n_packs),
    )
    write_file_atomic(attribution_path, attribution_text.encode("utf-8"))

    # Standard `<sha256>  <filename>` manifest for index files, loader binaries, and every .zip
    manifest_lines = [
        f"{sha256_file(catalog_path)}  {catalog_path.name}",
        f"{i18n_packs_sha}  {i18n_packs_path.name}",
        f"{sha256_file(attribution_path)}  {attribution_path.name}",
    ]
    for lf in sorted(loader_files, key=lambda p: p.name):
        manifest_lines.append(f"{sha256_file(lf)}  {lf.name}")
    for zp in sorted([p for p in checksum_targets if p.suffix == ".zip"], key=lambda p: p.name):
        manifest_lines.append(f"{sha256_file(zp)}  {zp.name}")
    sums_path = output_dir / "PLUGINS_SHA256SUMS.txt"
    write_file_atomic(sums_path, ("\n".join(manifest_lines) + "\n").encode("utf-8"))

    print(
        f"Built sharded catalog in {output_dir}: {len(plugin_entries)} plugins across "
        f"{len(shard_tags)} shard(s), {len(i18n_packs)} i18n pack(s), "
        f"{len(loader_files)} loader binary(ies) ({len(failures)} warning(s))."
    )
    return output_dir


# ---------------------------------------------------------------------------
# Sharded Upload Layout Helper (Shared by GitHub & GitCode Publishers)
# ---------------------------------------------------------------------------


def plan_sharded_release_uploads(
    asset_dir: Path,
    index_tag: str,
) -> tuple[dict, dict[str, list[Path]], list[Path]]:
    """Read plugins-catalog.json and produce deterministic shard + index upload plans.

    Returns (catalog_doc, shard_files_map, ordered_index_files).
    Index files are ordered with i18n-packs.json BEFORE plugins-catalog.json,
    and plugins-catalog.json strictly LAST for atomic visibility.
    """
    catalog_file = asset_dir / "plugins-catalog.json"
    sums_file = asset_dir / "PLUGINS_SHA256SUMS.txt"
    attr_file = asset_dir / "ATTRIBUTION.md"
    i18n_file = asset_dir / "i18n-packs.json"
    loader_stable = asset_dir / "PluginLoader-stable"
    loader_pre = asset_dir / "PluginLoader-prerelease"

    if not catalog_file.is_file():
        raise FileNotFoundError(f"Missing {catalog_file}")
    if not sums_file.is_file():
        raise FileNotFoundError(f"Missing {sums_file}")

    catalog_doc = json.loads(catalog_file.read_text(encoding="utf-8"))
    plugins = catalog_doc.get("plugins") or []
    if not isinstance(plugins, list) or not plugins:
        raise ValueError("plugins-catalog.json contains no plugin entries")

    shard_files: dict[str, list[Path]] = {}
    for item in plugins:
        if not isinstance(item, dict):
            continue
        zip_name = str(item.get("zip_name") or "").strip()
        shard_tag = str(item.get("shard_tag") or "").strip() or f"{index_tag}-s1"
        zp = asset_dir / zip_name
        if not zp.is_file():
            raise FileNotFoundError(f"Catalog references missing plugin archive: {zp}")
        shard_files.setdefault(shard_tag, []).append(zp)

    for st in list(shard_files.keys()):
        shard_files[st] = sorted(shard_files[st], key=lambda p: p.name)
        if len(shard_files[st]) > MAX_ZIPS_PER_SHARD:
            raise ValueError(
                f"Shard '{st}' has {len(shard_files[st])} archives, exceeding cap {MAX_ZIPS_PER_SHARD}"
            )

    # Order shard tags canonically
    ordered_shards: dict[str, list[Path]] = {}
    declared_shards = catalog_doc.get("shard_tags")
    if isinstance(declared_shards, list):
        for st in declared_shards:
            if st in shard_files:
                ordered_shards[st] = shard_files[st]
    for st in sorted(shard_files.keys()):
        ordered_shards.setdefault(st, shard_files[st])

    # Index release upload order: i18n-packs.json FIRST, Loader binaries, ATTRIBUTION, SHA256SUMS,
    # and plugins-catalog.json STRICTLY LAST!
    index_files: list[Path] = []
    if i18n_file.is_file():
        index_files.append(i18n_file)
    if loader_stable.is_file():
        index_files.append(loader_stable)
    if loader_pre.is_file():
        index_files.append(loader_pre)
    if attr_file.is_file():
        index_files.append(attr_file)
    index_files.append(sums_file)
    index_files.append(catalog_file)

    return catalog_doc, ordered_shards, index_files


# ---------------------------------------------------------------------------
# GitHub Sharded Prerelease Sync (via gh CLI + digest skip)
# ---------------------------------------------------------------------------


def _run_gh(args: list[str], check: bool = True) -> subprocess.CompletedProcess:
    proc = subprocess.run(["gh", *args], capture_output=True, text=True, check=False)
    if check and proc.returncode != 0:
        raise RuntimeError(
            f"gh {' '.join(args[:4])} failed (exit={proc.returncode}): {proc.stderr.strip()[:400]}"
        )
    return proc


def _fetch_github_release_assets(owner_repo: str, tag: str) -> dict[str, dict] | None:
    encoded_tag = urllib.parse.quote(tag, safe="")
    proc = _run_gh(["api", f"repos/{owner_repo}/releases/tags/{encoded_tag}"], check=False)
    if proc.returncode != 0:
        return None
    try:
        parsed = json.loads(proc.stdout)
    except json.JSONDecodeError:
        return {}
    assets: dict[str, dict] = {}
    for a in parsed.get("assets") or []:
        if isinstance(a, dict) and a.get("name"):
            assets[str(a["name"])] = a
    return assets


def _is_github_asset_unchanged(local_file: Path, remote_asset: dict | None) -> bool:
    if not remote_asset:
        return False
    remote_size = remote_asset.get("size")
    local_size = local_file.stat().st_size
    if remote_size is not None and int(remote_size) != local_size:
        return False
    remote_digest = str(remote_asset.get("digest") or "").strip().lower()
    if remote_digest.startswith("sha256:"):
        remote_digest = remote_digest.removeprefix("sha256:")
    if SHA256_HEX_RE.fullmatch(remote_digest):
        return remote_digest == sha256_file(local_file).lower()
    return False


def _sync_single_github_release(
    owner_repo: str,
    tag: str,
    title: str,
    notes_text: str,
    files: list[Path],
    target_sha: str,
    prune_extra_zips: bool,
) -> None:
    existing_assets = _fetch_github_release_assets(owner_repo, tag)
    with tempfile.NamedTemporaryFile("w", encoding="utf-8", suffix=".md", delete=False) as tf:
        tf.write(notes_text)
        notes_path = Path(tf.name)

    try:
        if existing_assets is None:
            print(f"Creating GitHub prerelease '{tag}' on {owner_repo}...")
            create_cmd = [
                "release",
                "create",
                tag,
                "--repo",
                owner_repo,
                "--prerelease",
                "--title",
                title,
                "--notes-file",
                str(notes_path),
            ]
            if target_sha:
                create_cmd.extend(["--target", target_sha])
            _run_gh(create_cmd)
            existing_assets = {}
        else:
            _run_gh(
                [
                    "release",
                    "edit",
                    tag,
                    "--repo",
                    owner_repo,
                    "--prerelease",
                    "--title",
                    title,
                    "--notes-file",
                    str(notes_path),
                ]
            )

        to_upload: list[Path] = []
        skipped = 0
        for f in files:
            if _is_github_asset_unchanged(f, existing_assets.get(f.name)):
                skipped += 1
                continue
            to_upload.append(f)

        # Upload in deterministic order (batch small groups for shards, strictly sequential for index)
        is_index_release = any(f.name == "plugins-catalog.json" for f in files)
        if is_index_release:
            for f in to_upload:
                print(f"Uploading GitHub index asset '{f.name}' -> {owner_repo}@{tag} ...")
                _run_gh(["release", "upload", tag, str(f), "--repo", owner_repo, "--clobber"])
        else:
            batch_size = 15
            for start in range(0, len(to_upload), batch_size):
                batch = to_upload[start : start + batch_size]
                print(
                    f"Uploading {len(batch)} archive(s) to GitHub {owner_repo}@{tag} "
                    f"({start + len(batch)}/{len(to_upload)}) ..."
                )
                _run_gh(
                    [
                        "release",
                        "upload",
                        tag,
                        *[str(p) for p in batch],
                        "--repo",
                        owner_repo,
                        "--clobber",
                    ]
                )

        if prune_extra_zips:
            target_names = {f.name for f in files}
            for remote_name in sorted(existing_assets.keys()):
                if remote_name.endswith(".zip") and remote_name not in target_names:
                    print(f"Pruning obsolete GitHub archive '{remote_name}' from {tag} ...")
                    _run_gh(
                        ["release", "delete-asset", tag, remote_name, "--repo", owner_repo, "--yes"],
                        check=False,
                    )

        print(
            f"GitHub sync complete for {owner_repo}@{tag}: "
            f"uploaded={len(to_upload)}, skipped={skipped}."
        )
    finally:
        notes_path.unlink(missing_ok=True)


def sync_directory_to_github(
    asset_dir: Path,
    owner_repo: str,
    tag: str,
    target_sha: str = "",
) -> None:
    cleaned_repo = owner_repo.strip().strip("/")
    if not OWNER_REPO_RE.fullmatch(cleaned_repo):
        raise ValueError(f"Invalid GitHub owner/repo slug: {owner_repo!r}")

    catalog_doc, ordered_shards, index_files = plan_sharded_release_uploads(asset_dir, tag)

    # 1. Sync all shard releases FIRST (upload new zips without pruning old zips yet)
    #    so every URL in the upcoming plugins-catalog.json is live before index update.
    for shard_tag, shard_zips in ordered_shards.items():
        shard_notes = render_release_notes_summary(
            catalog_doc, shard_tag=shard_tag, shard_zip_count=len(shard_zips)
        )
        _sync_single_github_release(
            owner_repo=cleaned_repo,
            tag=shard_tag,
            title=f"LinDeck Decky Plugin Mirror Shard ({shard_tag})",
            notes_text=shard_notes,
            files=shard_zips,
            target_sha=target_sha,
            prune_extra_zips=False,
        )

    # 2. Sync index release (i18n-packs.json BEFORE plugins-catalog.json; plugins-catalog.json LAST)
    #    and prune any legacy .zip archives from the index release AFTER plugins-catalog.json is live!
    index_notes = render_release_notes_summary(catalog_doc)
    _sync_single_github_release(
        owner_repo=cleaned_repo,
        tag=tag,
        title="LinDeck Decky Plugin Catalog Mirror",
        notes_text=index_notes,
        files=index_files,
        target_sha=target_sha,
        prune_extra_zips=True,
    )

    # 3. Prune obsolete .zip archives from shard releases AFTER plugins-catalog.json is live.
    for shard_tag, shard_zips in ordered_shards.items():
        existing_assets = _fetch_github_release_assets(cleaned_repo, shard_tag) or {}
        keep_names = {f.name for f in shard_zips}
        for remote_name in sorted(existing_assets.keys()):
            if remote_name.endswith(".zip") and remote_name not in keep_names:
                print(f"Pruning obsolete GitHub archive '{remote_name}' from {shard_tag} ...")
                _run_gh(
                    ["release", "delete-asset", shard_tag, remote_name, "--repo", cleaned_repo, "--yes"],
                    check=False,
                )


# ---------------------------------------------------------------------------
# GitCode Release v5 Sharded Sync
# ---------------------------------------------------------------------------


def _parse_retry_after_seconds(raw_value: str | None) -> float | None:
    """Parse HTTP Retry-After header (delta-seconds or HTTP-date), clamped to [1, 60]s."""
    if not raw_value:
        return None
    text = str(raw_value).strip()
    if not text:
        return None
    try:
        return max(1.0, min(60.0, float(text)))
    except ValueError:
        pass
    try:
        dt = parsedate_to_datetime(text)
        if dt is not None:
            if dt.tzinfo is None:
                dt = dt.replace(tzinfo=timezone.utc)
            delta = (dt - datetime.now(timezone.utc)).total_seconds()
            return max(1.0, min(60.0, delta))
    except (TypeError, ValueError, OverflowError):
        pass
    return None


def gitcode_api_request(
    method: str,
    url: str,
    token: str,
    payload: dict | None = None,
    retries: int = 5,
) -> tuple[int, str]:
    ensure_https_url(url)
    headers = {
        "Accept": "application/json",
        "Authorization": f"Bearer {token}",
        "User-Agent": USER_AGENT,
    }
    data = None
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"

    last_status = 0
    last_body = ""
    for attempt in range(retries + 1):
        req = urllib.request.Request(url, data=data, headers=headers, method=method)
        delay: float | None = None
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                return resp.status, resp.read().decode("utf-8", errors="replace")
        except urllib.error.HTTPError as e:
            body = e.read().decode("utf-8", errors="replace")
            last_status, last_body = e.code, body
            if e.code == 429:
                retry_after_hdr = e.headers.get("Retry-After") if e.headers else None
                delay = _parse_retry_after_seconds(retry_after_hdr)
                if delay is None:
                    delay = min(60.0, 5.0 * (2**attempt))
            elif e.code in (500, 502, 503, 504):
                delay = min(30.0, 2.0 * (2**attempt))
            else:
                return e.code, body
        except (urllib.error.URLError, TimeoutError, OSError) as e:
            last_status, last_body = 0, str(e)
            delay = min(30.0, 2.0 * (2**attempt))
        if attempt < retries and delay is not None:
            print(
                f"[warn] GitCode API {method} returned HTTP {last_status} "
                f"(attempt {attempt + 1}/{retries + 1}); retrying in {delay:.1f}s...",
                file=sys.stderr,
            )
            time.sleep(delay)

    return last_status, last_body


def ensure_gitcode_prerelease(
    owner_repo: str,
    tag: str,
    token: str,
    release_body: str,
    release_name: str = "LinDeck Decky Plugin Catalog Mirror",
) -> dict:
    encoded_tag = urllib.parse.quote(tag, safe="")
    check_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, body = gitcode_api_request("GET", check_url, token)
    safe_body = truncate_utf8_bytes(release_body, MAX_RELEASE_BODY_BYTES)

    if status == 200:
        print(f"GitCode release '{tag}' already exists.")
        try:
            existing = json.loads(body)
        except json.JSONDecodeError:
            existing = {}

        release_id = existing.get("id") if isinstance(existing, dict) else None
        patch_urls = [f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}"]
        if release_id is not None:
            patch_urls.append(f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}")
        patch_urls.append(f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}")

        patch_payload = {
            "tag_name": tag,
            "name": release_name,
            "body": safe_body,
            "prerelease": True,
        }
        patched = False
        last_patch_err = ""
        for patch_url in patch_urls:
            p_status, p_body = gitcode_api_request("PATCH", patch_url, token, patch_payload)
            if p_status in (200, 201):
                print(f"Updated GitCode release '{tag}' metadata via PATCH ({patch_url}).")
                patched = True
                break
            last_patch_err = f"HTTP {p_status} ({patch_url}): {p_body[:200]}"
        if not patched:
            print(
                f"[warn] Could not PATCH GitCode release '{tag}' metadata ({last_patch_err}).",
                file=sys.stderr,
            )
        return existing if isinstance(existing, dict) else {}

    create_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases"
    payload = {
        "tag_name": tag,
        "target_commitish": "main",
        "name": release_name,
        "body": safe_body,
        "prerelease": True,
    }
    status, body = gitcode_api_request("POST", create_url, token, payload)
    if status in (200, 201):
        print(f"Created GitCode prerelease '{tag}'.")
        try:
            parsed = json.loads(body)
            return parsed if isinstance(parsed, dict) else {}
        except json.JSONDecodeError:
            return {}
    if status == 409 or "already exist" in body.lower():
        print(f"GitCode release '{tag}' already exists (409).")
        return {}
    raise RuntimeError(
        f"Failed to create GitCode release '{tag}': HTTP {status} - {body[:400]}"
    )


def _extract_gitcode_attachments(
    owner_repo: str,
    tag: str,
    release_obj: dict,
    token: str,
) -> list[dict]:
    """Collect non-source release attachments from GitCode release JSON (or attach_files API)."""
    encoded_tag = urllib.parse.quote(tag, safe="")
    candidates: list[dict] = []
    for key in ("attach_files", "assets"):
        items = release_obj.get(key)
        if isinstance(items, list):
            for item in items:
                if not isinstance(item, dict):
                    continue
                if str(item.get("type") or "").lower() == "source":
                    continue
                candidates.append(item)

    if not candidates:
        list_urls = [f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/attach_files"]
        release_id = release_obj.get("id")
        if release_id is not None:
            list_urls.append(
                f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}/attach_files"
            )
        for list_url in list_urls:
            l_status, l_body = gitcode_api_request("GET", list_url, token)
            if l_status == 200:
                try:
                    parsed = json.loads(l_body)
                    if isinstance(parsed, list):
                        for item in parsed:
                            if isinstance(item, dict) and str(item.get("type") or "").lower() != "source":
                                candidates.append(item)
                        if candidates:
                            break
                except json.JSONDecodeError:
                    pass
    return candidates


def _delete_gitcode_attachment(
    owner_repo: str,
    tag: str,
    release_id: object | None,
    att_id_str: str,
    att_name: str,
    token: str,
) -> bool:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(att_name, safe="")
    del_urls = [
        f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/attach_files/{att_id_str}",
        f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/attach_files/{encoded_name}",
    ]
    if release_id is not None:
        del_urls.append(
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}/attach_files/{att_id_str}"
        )
    del_urls.append(f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/assets/{att_id_str}")

    last_err = ""
    for del_url in del_urls:
        status, body = gitcode_api_request("DELETE", del_url, token)
        if status in (200, 204):
            print(f"Deleted existing GitCode attachment '{att_name}' (id={att_id_str}) on '{tag}'.")
            return True
        last_err = f"HTTP {status} ({del_url}): {body[:160]}"
    print(
        f"[warn] Could not delete existing GitCode attachment '{att_name}' "
        f"(id={att_id_str}) on '{tag}': {last_err}",
        file=sys.stderr,
    )
    return False


def reconcile_gitcode_attachments(
    owner_repo: str,
    tag: str,
    release_obj: dict,
    files: list[Path],
    token: str,
    prune_extra_zips: bool = True,
    defer_delete_names: set[str] | None = None,
) -> list[Path]:
    """Delete stale/changed GitCode attachments and skip re-uploading identical ones."""
    release_id = release_obj.get("id")
    candidates = _extract_gitcode_attachments(owner_repo, tag, release_obj, token)

    target_meta: dict[str, tuple[str, int]] = {
        f.name: (sha256_file(f).lower(), f.stat().st_size) for f in files
    }
    target_filenames = set(target_meta.keys())
    deferred = defer_delete_names or set()

    unchanged_names: set[str] = set()
    seen_ids: set[str] = set()

    for item in candidates:
        att_id = item.get("id") or item.get("attach_file_id")
        att_name = str(item.get("file_name") or item.get("name") or "").strip()
        if att_id is None or not att_name:
            continue
        att_id_str = str(att_id)
        if att_id_str in seen_ids:
            continue
        seen_ids.add(att_id_str)

        if att_name in target_meta:
            local_sha, local_size = target_meta[att_name]
            remote_digest = str(item.get("digest") or "").strip().lower()
            if remote_digest.startswith("sha256:"):
                remote_digest = remote_digest.removeprefix("sha256:")
            remote_size = item.get("size")
            size_matches = remote_size is None or int(remote_size) == local_size

            if remote_digest == local_sha and size_matches and att_name not in unchanged_names:
                unchanged_names.add(att_name)
                print(
                    f"Skipping unchanged GitCode attachment '{att_name}' on '{tag}' "
                    f"(id={att_id_str}, sha256={local_sha[:12]}...)."
                )
                continue

            if att_name in deferred:
                continue

            _delete_gitcode_attachment(
                owner_repo, tag, release_id, att_id_str, att_name, token
            )
        elif prune_extra_zips and att_name.endswith(".zip") and att_name not in target_filenames:
            _delete_gitcode_attachment(
                owner_repo, tag, release_id, att_id_str, att_name, token
            )

    return [f for f in files if f.name not in unchanged_names]


def _delete_deferred_gitcode_attachment(
    owner_repo: str,
    tag: str,
    release_obj: dict,
    filename: str,
    token: str,
) -> None:
    release_id = release_obj.get("id")
    for item in _extract_gitcode_attachments(owner_repo, tag, release_obj, token):
        att_id = item.get("id") or item.get("attach_file_id")
        att_name = str(item.get("file_name") or item.get("name") or "").strip()
        if att_id is not None and att_name == filename:
            _delete_gitcode_attachment(owner_repo, tag, release_id, str(att_id), att_name, token)


def prune_gitcode_legacy_zips(
    owner_repo: str,
    tag: str,
    token: str,
    keep_names: set[str],
) -> None:
    """Remove legacy .zip attachments from index release AFTER plugins-catalog.json is verified."""
    encoded_tag = urllib.parse.quote(tag, safe="")
    url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, body = gitcode_api_request("GET", url, token)
    if status != 200:
        return
    try:
        release_obj = json.loads(body)
    except json.JSONDecodeError:
        return
    if not isinstance(release_obj, dict):
        return
    release_id = release_obj.get("id")
    candidates = _extract_gitcode_attachments(owner_repo, tag, release_obj, token)
    for item in candidates:
        att_id = item.get("id") or item.get("attach_file_id")
        att_name = str(item.get("file_name") or item.get("name") or "").strip()
        if att_id is None or not att_name:
            continue
        if att_name.endswith(".zip") and att_name not in keep_names:
            _delete_gitcode_attachment(owner_repo, tag, release_id, str(att_id), att_name, token)


class GitCodeModerationError(RuntimeError):
    """Raised when GitCode rejects an attachment under its content-moderation rules."""


def _is_gitcode_moderation_rejection(status: int, body: str) -> bool:
    if status != 400:
        return False
    lowered = body.lower()
    return (
        "violates the rules" in lowered
        or "附件名称" in body
        or "违规" in body
    )


def _prune_rejected_zips_from_dist(asset_dir: Path, rejected_zip_names: set[str]) -> dict:
    """Cleanly exclude GitCode moderation-rejected plugins from local dist manifests before index/GitHub publish."""
    catalog_file = asset_dir / "plugins-catalog.json"
    sums_file = asset_dir / "PLUGINS_SHA256SUMS.txt"
    attr_file = asset_dir / "ATTRIBUTION.md"

    catalog_doc = json.loads(catalog_file.read_text(encoding="utf-8"))
    orig_plugins = catalog_doc.get("plugins") or []
    kept_plugins = [
        item
        for item in orig_plugins
        if not (isinstance(item, dict) and str(item.get("zip_name") or "").strip() in rejected_zip_names)
    ]
    if not kept_plugins:
        raise RuntimeError(
            "All plugins were rejected by GitCode moderation; refusing to publish an empty catalog."
        )

    active_shards = {
        str(item.get("shard_tag") or "").strip()
        for item in kept_plugins
        if isinstance(item, dict) and str(item.get("shard_tag") or "").strip()
    }
    declared_shards = catalog_doc.get("shard_tags")
    if isinstance(declared_shards, list):
        catalog_doc["shard_tags"] = [st for st in declared_shards if st in active_shards]

    catalog_doc["plugins"] = kept_plugins
    catalog_bytes = (json.dumps(catalog_doc, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    write_file_atomic(catalog_file, catalog_bytes)

    for zname in rejected_zip_names:
        zp = asset_dir / zname
        if zp.is_file():
            zp.unlink(missing_ok=True)

    if attr_file.is_file():
        attr_lines = attr_file.read_text(encoding="utf-8").splitlines()
        filtered_attr = [
            line
            for line in attr_lines
            if not any(f"`{zname}`" in line for zname in rejected_zip_names)
        ]
        write_file_atomic(attr_file, ("\n".join(filtered_attr) + "\n").encode("utf-8"))

    if sums_file.is_file():
        new_sums: list[str] = []
        refreshed_hashes = {
            catalog_file.name: sha256_file(catalog_file),
        }
        if attr_file.is_file():
            refreshed_hashes[attr_file.name] = sha256_file(attr_file)

        for raw_line in sums_file.read_text(encoding="utf-8").splitlines():
            parts = raw_line.split(None, 1)
            if len(parts) != 2:
                if raw_line.strip():
                    new_sums.append(raw_line)
                continue
            fname = parts[1].strip()
            if fname in rejected_zip_names:
                continue
            if fname in refreshed_hashes:
                new_sums.append(f"{refreshed_hashes[fname]}  {fname}")
            else:
                new_sums.append(raw_line)
        write_file_atomic(sums_file, ("\n".join(new_sums) + "\n").encode("utf-8"))

    return catalog_doc


def request_gitcode_upload_url(
    owner_repo: str,
    tag: str,
    filename: str,
    token: str,
) -> tuple[str, dict]:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(filename, safe="")

    primary_url = (
        f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/upload_url"
        f"?file_name={encoded_name}"
    )
    status, body = gitcode_api_request("GET", primary_url, token)
    if status == 200:
        parsed = json.loads(body)
        upload_url = parsed.get("url") or parsed.get("upload_url")
        headers = parsed.get("headers") or {}
        if upload_url:
            return upload_url, headers

    if _is_gitcode_moderation_rejection(status, body):
        raise GitCodeModerationError(
            f"GitCode moderation rejected attachment '{filename}': HTTP {status} (file_name): {body[:300]}"
        )

    primary_err = f"HTTP {status} (file_name): {body[:300]}"

    # Only fall back to legacy `name=` query param on HTTP 400 (non-moderation) so rate-limit (429),
    # server (5xx), auth (401/403), or network errors from `file_name` are never masked.
    if status == 400:
        fallback_url = (
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/upload_url"
            f"?name={encoded_name}"
        )
        fb_status, fb_body = gitcode_api_request("GET", fallback_url, token)
        if fb_status == 200:
            parsed = json.loads(fb_body)
            upload_url = parsed.get("url") or parsed.get("upload_url")
            headers = parsed.get("headers") or {}
            if upload_url:
                return upload_url, headers
        fallback_err = f"HTTP {fb_status} (name): {fb_body[:300]}"
        raise RuntimeError(
            f"Could not obtain GitCode upload_url for {filename}: "
            f"{primary_err}; legacy fallback: {fallback_err}"
        )

    raise RuntimeError(f"Could not obtain GitCode upload_url for {filename}: {primary_err}")


def upload_file_via_curl(upload_url: str, headers: dict, file_path: Path) -> None:
    ensure_https_url(upload_url)
    size = file_path.stat().st_size
    cmd = [
        "curl",
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        "300",
        "-X",
        "PUT",
    ]
    has_ct = False
    for k, v in headers.items():
        if str(k).lower() == "content-type":
            has_ct = True
        cmd.extend(["-H", f"{k}: {v}"])
    if not has_ct:
        cmd.extend(["-H", "Content-Type: application/octet-stream"])
    cmd.extend(["--upload-file", str(file_path), upload_url])

    last_err = ""
    for attempt in range(2):
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode == 0:
            print(f"Uploaded {file_path.name} ({size} bytes) to GitCode.")
            return
        last_err = f"exit={proc.returncode} stderr={proc.stderr.strip()[:300]}"
        if attempt == 0:
            time.sleep(2.0)

    raise RuntimeError(f"Failed to PUT {file_path.name}: {last_err}")


def collect_upload_files(asset_dir: Path) -> list[Path]:
    """Collect index release files in atomic upload order (i18n-packs.json BEFORE plugins-catalog.json)."""
    _, _, index_files = plan_sharded_release_uploads(asset_dir, DEFAULT_TAG)
    return index_files


def sync_directory_to_gitcode(asset_dir: Path, owner_repo: str, tag: str) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        print("GITCODE_TOKEN is not set; skipping GitCode plugins-catalog sync.")
        return

    cleaned_repo = owner_repo.strip().strip("/")
    if not OWNER_REPO_RE.fullmatch(cleaned_repo):
        raise ValueError(f"Invalid GitCode owner/repo slug: {owner_repo!r}")

    catalog_doc, ordered_shards, index_files = plan_sharded_release_uploads(asset_dir, tag)

    sync_failed = False
    try:
        # Step 1: Publish/update all shard releases FIRST (<= 40 .zips per shard)
        total_uploaded = 0
        total_files = 0
        rejected_zip_names: set[str] = set()
        for shard_tag, shard_zips in ordered_shards.items():
            shard_body = render_release_notes_summary(
                catalog_doc, shard_tag=shard_tag, shard_zip_count=len(shard_zips)
            )
            shard_rel = ensure_gitcode_prerelease(
                cleaned_repo,
                shard_tag,
                token,
                shard_body,
                release_name=f"LinDeck Decky Plugin Mirror Shard ({shard_tag})",
            )
            shard_to_upload = reconcile_gitcode_attachments(
                cleaned_repo,
                shard_tag,
                shard_rel,
                shard_zips,
                token,
                prune_extra_zips=False,  # Upload new versioned .zips FIRST, then prune obsolete .zips
            )
            shard_uploaded_now = 0
            shard_rejected_now = 0
            for f in shard_to_upload:
                try:
                    upload_url, headers = request_gitcode_upload_url(cleaned_repo, shard_tag, f.name, token)
                except GitCodeModerationError as mod_err:
                    print(
                        f"[warn] Respecting GitCode moderation rejection for '{f.name}' on '{shard_tag}'; "
                        f"excluding plugin from catalog and continuing: {mod_err}",
                        file=sys.stderr,
                    )
                    rejected_zip_names.add(f.name)
                    shard_rejected_now += 1
                    continue
                upload_file_via_curl(upload_url, headers, f)
                shard_uploaded_now += 1
                time.sleep(GITCODE_UPLOAD_PACING_SECS)
            total_uploaded += shard_uploaded_now
            total_files += len(shard_zips) - shard_rejected_now
            print(
                f"Synced GitCode shard {cleaned_repo}@{shard_tag}: "
                f"uploaded={shard_uploaded_now}/{len(shard_zips) - shard_rejected_now} "
                f"(skipped {len(shard_zips) - len(shard_to_upload)} unchanged"
                + (f", excluded {shard_rejected_now} moderated" if shard_rejected_now else "")
                + ")."
            )

        if rejected_zip_names:
            print(
                f"[compliance] Excluding {len(rejected_zip_names)} GitCode moderation-rejected "
                f"plugin archive(s) from plugins-catalog.json & PLUGINS_SHA256SUMS.txt: "
                f"{sorted(rejected_zip_names)}"
            )
            _prune_rejected_zips_from_dist(asset_dir, rejected_zip_names)
            catalog_doc, ordered_shards, index_files = plan_sharded_release_uploads(asset_dir, tag)

        # Step 2: Publish/update index release (`plugins-catalog`) with concise body (<30 KiB),
        # uploading i18n-packs.json BEFORE plugins-catalog.json and plugins-catalog.json LAST.
        index_body = render_release_notes_summary(catalog_doc)
        index_rel = ensure_gitcode_prerelease(
            cleaned_repo,
            tag,
            token,
            index_body,
            release_name="LinDeck Decky Plugin Catalog Mirror",
        )
        index_to_upload = reconcile_gitcode_attachments(
            cleaned_repo,
            tag,
            index_rel,
            index_files,
            token,
            prune_extra_zips=False,  # Defer pruning legacy index .zips until plugins-catalog.json is verified!
            defer_delete_names={"plugins-catalog.json"},
        )
        for f in index_to_upload:
            if f.name == "plugins-catalog.json":
                _delete_deferred_gitcode_attachment(cleaned_repo, tag, index_rel, f.name, token)
            upload_url, headers = request_gitcode_upload_url(cleaned_repo, tag, f.name, token)
            upload_file_via_curl(upload_url, headers, f)
            time.sleep(GITCODE_UPLOAD_PACING_SECS)
        total_uploaded += len(index_to_upload)
        total_files += len(index_files)

        # Verify plugins-catalog.json on GitCode updated to the freshly generated SHA-256
        catalog_file = asset_dir / "plugins-catalog.json"
        expected_catalog_sha = sha256_file(catalog_file).lower()
        expected_catalog_size = catalog_file.stat().st_size
        encoded_tag = urllib.parse.quote(tag, safe="")
        verify_url = f"{GITCODE_API_BASE}/repos/{cleaned_repo}/releases/tags/{encoded_tag}"
        v_status, v_body = gitcode_api_request("GET", verify_url, token)
        if v_status == 200:
            try:
                v_obj = json.loads(v_body)
                remote_assets = _extract_gitcode_attachments(cleaned_repo, tag, v_obj, token)
                cat_assets = [
                    a
                    for a in remote_assets
                    if str(a.get("file_name") or a.get("name") or "").strip() == "plugins-catalog.json"
                ]
                if not cat_assets:
                    raise RuntimeError("GitCode verification failed: plugins-catalog.json missing after sync")
                cat_digest = str(cat_assets[-1].get("digest") or "").strip().lower().removeprefix("sha256:")
                cat_size = cat_assets[-1].get("size")
                if cat_digest and cat_digest != expected_catalog_sha:
                    raise RuntimeError(
                        "GitCode verification failed: remote plugins-catalog.json digest mismatch "
                        f"(remote={cat_digest}, expected={expected_catalog_sha}, remote_size={cat_size}, "
                        f"expected_size={expected_catalog_size})"
                    )
                print(
                    f"Verified GitCode plugins-catalog.json digest={expected_catalog_sha[:12]}... "
                    f"({expected_catalog_size} bytes)."
                )
            except json.JSONDecodeError:
                pass

        # Step 3: Now that plugins-catalog.json points clients to shard tags, prune obsolete .zips
        #         from index tag and shard tags atomically AFTER manifest verification.
        prune_gitcode_legacy_zips(cleaned_repo, tag, token, keep_names={f.name for f in index_files})
        for shard_tag, shard_zips in ordered_shards.items():
            prune_gitcode_legacy_zips(
                cleaned_repo,
                shard_tag,
                token,
                keep_names={f.name for f in shard_zips},
            )

        print(
            f"Successfully synced {total_uploaded}/{total_files} file(s) across "
            f"{len(ordered_shards)} shard(s) + index tag '{tag}' on GitCode {cleaned_repo}."
        )
    except BaseException:
        sync_failed = True
        raise
    finally:
        # Step 4: Always restore GitCode /releases/latest to the highest stable vX.Y.Z release,
        # even if a shard or index upload aborted partway through.
        try:
            restore_gitcode_latest_semver_release(cleaned_repo, token)
        except Exception as restore_err:
            if sync_failed:
                print(
                    f"[warn] Failed to restore GitCode /releases/latest during error cleanup: {restore_err}",
                    file=sys.stderr,
                )
            else:
                raise


def restore_gitcode_latest_semver_release(owner_repo: str, token: str) -> None:
    """Keep GitCode /releases/latest pointing at the highest stable vX.Y.Z release."""
    latest_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/latest"
    l_status, l_body = gitcode_api_request("GET", latest_url, token)
    current_latest_tag = ""
    if l_status == 200:
        try:
            parsed_latest = json.loads(l_body)
            if isinstance(parsed_latest, dict):
                current_latest_tag = str(parsed_latest.get("tag_name") or "").strip()
        except json.JSONDecodeError:
            pass

    semver_re = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
    # GitCode returns oldest entries first. Never change latest using a partial
    # list, including when a later page failed or the API ignored pagination.
    releases = []
    seen: set[str] = set()
    page = 1
    while True:
        list_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases?per_page=100&page={page}"
        status, body = gitcode_api_request("GET", list_url, token)
        if status != 200:
            raise RuntimeError(f"Could not read GitCode release page {page}: HTTP {status}")
        batch = json.loads(body)
        if not isinstance(batch, list):
            raise ValueError(f"Invalid GitCode release page {page}")
        tags = {r.get("tag_name") for r in batch if isinstance(r, dict) and r.get("tag_name")}
        if batch and not tags.difference(seen):
            raise RuntimeError(f"GitCode returned a repeated release page {page}")
        seen.update(tags)
        releases.extend(batch)
        if len(batch) < 100:
            break
        page += 1

    best_tuple: tuple[int, int, int] | None = None
    best_rel: dict | None = None
    for rel in releases:
        if not isinstance(rel, dict) or rel.get("prerelease"):
            continue
        t = str(rel.get("tag_name") or "").strip()
        m = semver_re.fullmatch(t)
        if not m:
            continue
        ver = (int(m.group(1)), int(m.group(2)), int(m.group(3)))
        if best_tuple is None or ver > best_tuple:
            best_tuple = ver
            best_rel = rel

    if best_rel is None:
        return

    best_tag = str(best_rel.get("tag_name") or "").strip()
    current = semver_re.fullmatch(current_latest_tag)
    if current and tuple(map(int, current.groups())) > best_tuple:
        raise RuntimeError(f"Refusing to move GitCode latest from {current_latest_tag} to {best_tag}")
    if current_latest_tag == best_tag:
        print(f"GitCode /releases/latest already points to stable release '{best_tag}'.")
        return

    encoded_best = urllib.parse.quote(best_tag, safe="")
    patch_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_best}"
    patch_payload = {
        "tag_name": best_tag,
        "name": str(best_rel.get("name") or f"LinDeck {best_tag}"),
        "body": str(best_rel.get("body") or ""),
        "prerelease": False,
    }
    p_status, p_body = gitcode_api_request("PATCH", patch_url, token, patch_payload)
    if p_status in (200, 201):
        print(
            f"Restored GitCode /releases/latest to '{best_tag}' via idempotent PATCH "
            f"(was '{current_latest_tag}')."
        )
    else:
        raise RuntimeError(f"Could not restore GitCode /releases/latest to '{best_tag}': HTTP {p_status}")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Build and sync LinDeck sharded OSI-licensed Decky plugin catalog mirror."
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=None,
        help="Directory to download, validate, and generate catalog files into.",
    )
    parser.add_argument(
        "--upload-only-dir",
        type=Path,
        default=None,
        help="Skip fetching upstream plugins; publish an already-built directory.",
    )
    parser.add_argument(
        "--local-companion-zip",
        type=Path,
        default=None,
        help="Path to locally built first-party LinDeck Companion plugin .zip.",
    )
    parser.add_argument(
        "--i18n-packs-dir",
        type=Path,
        default=Path("i18n/decky-packs"),
        help="Directory containing curated i18n/decky-packs/*.json files (default: i18n/decky-packs).",
    )
    parser.add_argument(
        "--github-repo",
        type=str,
        default=os.environ.get("GITHUB_REPOSITORY") or DEFAULT_GITHUB_REPO,
        help=f"GitHub owner/repo for download URLs (default: {DEFAULT_GITHUB_REPO}).",
    )
    parser.add_argument(
        "--gitcode-repo",
        type=str,
        default=os.environ.get("GITCODE_REPO") or DEFAULT_GITCODE_REPO,
        help=f"GitCode owner/repo for download URLs (default: {DEFAULT_GITCODE_REPO}).",
    )
    parser.add_argument(
        "--sync-github",
        type=str,
        default="",
        help="Optional GitHub owner/repo (e.g. Hukerr/lindeck) to publish sharded prereleases via gh CLI.",
    )
    parser.add_argument(
        "--target-sha",
        type=str,
        default=os.environ.get("GITHUB_SHA", ""),
        help="Target commit SHA when creating new GitHub prerelease tags.",
    )
    parser.add_argument(
        "--sync-gitcode",
        type=str,
        default="",
        help="Optional GitCode owner/repo (e.g. alltogether/lindeck) to publish sharded prereleases.",
    )
    parser.add_argument(
        "--tag",
        type=str,
        default=DEFAULT_TAG,
        help=f"Index release tag name (default: {DEFAULT_TAG}).",
    )
    parser.add_argument(
        "--min-plugins",
        type=int,
        default=DEFAULT_MIN_PLUGINS,
        help=f"Minimum number of plugins that must succeed (default: {DEFAULT_MIN_PLUGINS}).",
    )
    parser.add_argument(
        "--no-store-auto-ingest",
        action="store_true",
        help="Disable Layer-2 auto-ingest of remaining visible compliant Decky Store plugins.",
    )
    parser.add_argument(
        "--skip-decky-loader",
        action="store_true",
        help="Skip downloading and mirroring official Decky Loader binaries.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    if args.output_dir is None and args.upload_only_dir is None:
        print(
            "Error: specify either --output-dir <dir> or --upload-only-dir <dir>.",
            file=sys.stderr,
        )
        return 2
    if args.output_dir is not None and args.upload_only_dir is not None:
        print(
            "Error: --output-dir and --upload-only-dir are mutually exclusive.",
            file=sys.stderr,
        )
        return 2

    if args.upload_only_dir is not None:
        asset_dir = args.upload_only_dir
        if not asset_dir.is_dir():
            print(f"Error: upload directory does not exist: {asset_dir}", file=sys.stderr)
            return 1
    else:
        github_token = os.environ.get("GITHUB_TOKEN", "").strip()
        asset_dir = build_catalog(
            output_dir=args.output_dir,
            tag=args.tag,
            min_plugins=args.min_plugins,
            github_token=github_token,
            github_repo=args.github_repo.strip(),
            gitcode_repo=args.gitcode_repo.strip(),
            local_companion_zip=args.local_companion_zip,
            i18n_packs_dir=args.i18n_packs_dir,
            enable_store_auto_ingest=not args.no_store_auto_ingest,
            skip_decky_loader=args.skip_decky_loader,
        )

    if args.sync_github.strip():
        sync_directory_to_github(
            asset_dir,
            args.sync_github.strip(),
            args.tag,
            target_sha=args.target_sha.strip(),
        )

    if args.sync_gitcode.strip():
        sync_directory_to_gitcode(asset_dir, args.sync_gitcode.strip(), args.tag)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
