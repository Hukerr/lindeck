#!/usr/bin/env python3
"""Build and publish LinDeck's curated, strictly OSI-licensed Decky plugin catalog mirror.

Outputs into --output-dir:
  - <plugin-id>-<version>.zip (validated compiled Decky plugin archives)
  - plugins-catalog.json      (schema_version 1 catalog consumed by LinDeck)
  - PLUGINS_SHA256SUMS.txt    (standard sha256sum manifest)
  - ATTRIBUTION.md            (upstream repo, tag/version & OSI license attribution)

Optionally syncs the generated (or existing --upload-only-dir) release assets to
GitCode Releases under tag `plugins-catalog` (`prerelease: true`).
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

CATALOG_SCHEMA_VERSION = 1
DEFAULT_TAG = "plugins-catalog"
DEFAULT_MIN_PLUGINS = 15
MAX_ZIP_BYTES = 200 * 1024 * 1024  # 200 MiB safety ceiling

DECKY_STORE_CATALOG_URL = "https://plugins.deckbrew.xyz/plugins"
DECKY_STORE_CDN_TEMPLATE = (
    "https://cdn.tzatzikiweeb.moe/file/steam-deck-homebrew/versions/{hash}.zip"
)
GITHUB_API_BASE = "https://api.github.com"
GITCODE_API_BASE = "https://api.gitcode.com/api/v5"
USER_AGENT = "LinDeck-Plugin-Mirror/1.0"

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
        "LGPL-3.0",
        "ISC",
        "MPL-2.0",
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

SHA256_HEX_RE = re.compile(r"^[0-9a-fA-F]{64}$")
SAFE_DIR_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 _.-]{0,119}$")
OWNER_REPO_RE = re.compile(r"^[A-Za-z0-9_.-]{1,80}/[A-Za-z0-9_.-]{1,80}$")


@dataclass(frozen=True)
class CuratedPluginSpec:
    id: str
    name: str
    zh_name: str
    category: str  # "gameplay" | "appearance" | "performance" | "utility"
    source_type: str  # "github" | "decky_store"
    repo: str  # Upstream owner/repo slug
    license: str
    cn_network_tier: str  # "direct" | "partial" | "overseas"
    cn_network_note: str
    summary: str
    store_name: str | None = None
    upstream_url_override: str | None = None
    prefer_asset_keyword: str | None = None

    @property
    def upstream_url(self) -> str:
        return self.upstream_url_override or f"https://github.com/{self.repo}"


CURATED_PLUGINS: tuple[CuratedPluginSpec, ...] = (
    # =========================================================================
    # Category: gameplay (游戏玩法与补帧) — 12 plugins
    # =========================================================================
    CuratedPluginSpec(
        id="decky-lsfg-vk",
        name="Decky LSFG-VK",
        zh_name="小黄鸭补帧 LSFG-VK v2",
        category="gameplay",
        source_type="github",
        repo="xXJSONDeruloXx/decky-lsfg-vk",
        license="BSD-3-Clause (含未修改 lsfg-vk 2.0.0 CC BY-NC-ND 4.0)",
        cn_network_tier="direct",
        cn_network_note="内置 v2.0 底层离线解压部署，游戏模式纯离线可用（需正版 Lossless Scaling 切换 lsfg-vk 分支）",
        summary="正版 Lossless Scaling 小黄鸭 v2.0 补帧面板，支持 2×/3×/4× 补帧与按游戏自动生效，免手填启动项",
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
        cn_network_note="运行时实时请求 protondb.com，国内直连极不稳定或超时",
        summary="在游戏详情页直接显示白金/黄金兼容评级与社区调优建议",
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
        cn_network_note="运行时请求 howlongtobeat.com，国内直连常遇防护拦截或空白",
        summary="直接在游戏详情页显示主线与全收集平均通关时长参考",
    ),
    # =========================================================================
    # Category: appearance (美化、音乐与库) — 9 plugins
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
        cn_network_note="已装主题纯离线生效；内置 deckthemes.com 商店需外网，支持手动放入主题目录",
        summary="海量游戏模式 UI 主题、圆角布局与状态栏样式美化",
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
        cn_network_note="已装音效离线生效；内置在线音效库受海外 CDN 影响，支持手动拷入音频包",
        summary="替换 SteamOS 菜单按键音效并添加主界面背景音乐（Switch / PS5 等经典音色包）",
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
        cn_network_note="已装本地 .webm 动画离线生效；内置 steamdeckrepo.com 在线库直连较慢",
        summary="自由更换或随机轮播 Steam Deck 开机动画与休眠唤醒动画",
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
        cn_network_note="实时拉取 steamgriddb.com 封面与图片 CDN，国内直连常超时无图",
        summary="一键更换 Steam 与非 Steam 游戏库封面、背景横幅、Logo 与图标",
    ),
    # =========================================================================
    # Category: performance (性能、屏幕与存储) — 6 plugins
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
    ),
    CuratedPluginSpec(
        id="wine-cellar",
        name="Wine Cellar",
        zh_name="Wine Cellar 兼容层管理",
        category="performance",
        source_type="decky_store",
        repo="FlashyReese/decky-wine-cellar",
        store_name="Wine Cellar",
        license="MIT",
        cn_network_tier="partial",
        cn_network_note="切换已装兼容层离线可用；在线下载新版 Proton-GE 走 GitHub 直连易断",
        summary="在游戏模式快捷管理与切换 Proton-GE 等兼容层版本",
    ),
    # =========================================================================
    # Category: utility (传文件、音频与实用) — 11 plugins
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


def verify_curated_licenses() -> None:
    seen_ids: set[str] = set()
    for spec in CURATED_PLUGINS:
        if spec.id in seen_ids:
            raise ValueError(f"Duplicate curated plugin id: {spec.id}")
        seen_ids.add(spec.id)
        if spec.category not in ALLOWED_CATEGORIES:
            raise ValueError(f"Plugin '{spec.id}' has invalid category '{spec.category}'")
        if spec.cn_network_tier not in ALLOWED_CN_NETWORK_TIERS:
            raise ValueError(
                f"Plugin '{spec.id}' has invalid cn_network_tier '{spec.cn_network_tier}'"
            )
        if not spec.cn_network_note.strip():
            raise ValueError(f"Plugin '{spec.id}' is missing cn_network_note")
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
        # Prefer visible entries if duplicate names exist
        if existing is None or (entry.get("visible") and not existing.get("visible")):
            by_name[key] = entry
    return by_name


def resolve_store_plugin(
    spec: CuratedPluginSpec,
    store_index: dict[str, dict],
) -> tuple[bytes, ValidatedZipMetadata, str]:
    lookup_name = (spec.store_name or spec.name).strip().lower()
    entry = store_index.get(lookup_name)
    if not entry:
        raise RuntimeError(
            f"Plugin '{spec.store_name or spec.name}' not found in Decky Store catalog"
        )

    versions = entry.get("versions")
    if not isinstance(versions, list) or not versions:
        raise RuntimeError(f"Plugin '{spec.id}' has no published versions in Decky Store")

    chosen_ver: dict | None = None
    for ver in versions:
        if not isinstance(ver, dict):
            continue
        h = str(ver.get("hash") or "").strip()
        if SHA256_HEX_RE.fullmatch(h):
            chosen_ver = ver
            break

    if chosen_ver is None:
        raise RuntimeError(f"Plugin '{spec.id}' has no valid SHA-256 version hash in Decky Store")

    expected_hash = str(chosen_ver["hash"]).strip().lower()
    store_version = str(chosen_ver.get("name") or "").strip()
    cdn_url = DECKY_STORE_CDN_TEMPLATE.format(hash=expected_hash)
    zip_bytes = http_get_bytes(cdn_url, timeout=120)

    actual_hash = sha256_bytes(zip_bytes)
    if actual_hash != expected_hash:
        raise RuntimeError(
            f"SHA-256 mismatch for '{spec.id}' from Decky CDN: "
            f"expected={expected_hash}, actual={actual_hash}"
        )

    store_author = str(entry.get("author") or "").strip() or spec.repo.split("/")[0]
    store_desc = str(entry.get("description") or "").strip()
    meta = inspect_and_validate_plugin_zip(
        zip_bytes,
        fallback_version=store_version,
        fallback_name=spec.name,
        fallback_author=store_author,
        fallback_description=store_desc or spec.summary,
    )
    # Decky Store version string is authoritative when plugin.json lacks version
    if store_version and meta.version == "0.0.0":
        meta.version = normalize_display_version(store_version)

    upstream_ref = f"decky-store:{store_version or meta.version} ({expected_hash[:12]})"
    return zip_bytes, meta, upstream_ref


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
            # Prefer non-draft, non-prerelease first; fall back to non-draft prerelease only if none exist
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
                # Never forward GITHUB_TOKEN to external CDN hosts; download public release asset cleanly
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


def render_attribution_md(
    generated_at: str,
    tag: str,
    plugin_entries: list[dict],
    upstream_refs: dict[str, str],
) -> str:
    lines = [
        "# LinDeck Curated Decky Plugin Catalog — Attribution & Licenses",
        "",
        f"- **Catalog Tag**: `{tag}`",
        f"- **Generated At (UTC)**: `{generated_at}`",
        f"- **Mirrored Plugins**: `{len(plugin_entries)}` (OSI-licensed open-source plugins + unmodified `Decky LSFG-VK` v2 with explicit attribution)",
        "",
        "LinDeck mirrors unmodified compiled plugin archives strictly to improve download",
        "reliability for Steam Deck users on direct connections. All copyright, trademarks,",
        "and source code remain the property of their respective upstream authors.",
        "Complete corresponding source code for every GPL/BSD/MIT plugin is available at the",
        "upstream repository links listed below.",
        "",
        "> **Special Attribution for `Decky LSFG-VK` (`decky-lsfg-vk`)**:",
        "> The `xXJSONDeruloXx/decky-lsfg-vk` plugin code is licensed under `BSD-3-Clause`.",
        "> Its upstream release ZIP bundles the unmodified `lsfg-vk` v2.0.0 Vulkan layer by",
        "> PancakeTAS ([https://lsfg-vk.dev](https://lsfg-vk.dev)), licensed under `CC BY-NC-ND 4.0`,",
        "> which permits unmodified non-commercial redistribution with attribution. LinDeck mirrors",
        "> the upstream release archive strictly unmodified and non-commercially.",
        "",
        "| Plugin | Version | CN Network | License | Author | Upstream Repository | Upstream Ref | Mirror Archive | SHA-256 |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for item in plugin_entries:
        ref = upstream_refs.get(item["id"], item["version"])
        upstream_url = str(item["upstream_url"])
        if upstream_url.startswith("https://github.com/"):
            repo_short = upstream_url.removeprefix("https://github.com/")
        else:
            repo_short = upstream_url.removeprefix("https://")
        tier = item.get("cn_network_tier", "direct")
        lines.append(
            f"| {item['name']} (`{item['id']}`) "
            f"| `{item['version']}` "
            f"| `{tier}` "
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


def write_file_atomic(dest: Path, data: bytes) -> None:
    tmp = dest.with_name(f".{dest.name}.tmp")
    tmp.write_bytes(data)
    os.replace(tmp, dest)


def build_catalog(
    output_dir: Path,
    tag: str,
    min_plugins: int,
    github_token: str,
) -> Path:
    verify_curated_licenses()
    output_dir.mkdir(parents=True, exist_ok=True)

    # Remove stale zip files from a prior local build in the same output dir
    for old_zip in output_dir.glob("*.zip"):
        old_zip.unlink()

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

    for spec in CURATED_PLUGINS:
        try:
            if spec.source_type == "decky_store":
                try:
                    if not store_index:
                        raise RuntimeError("Decky Store catalog unavailable")
                    zip_bytes, meta, upstream_ref = resolve_store_plugin(spec, store_index)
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
                        zip_bytes, meta, upstream_ref = resolve_store_plugin(spec, store_index)
                    else:
                        raise
            else:
                raise ValueError(f"Unsupported source_type: {spec.source_type}")

            safe_ver = sanitize_version_for_filename(meta.version)
            zip_name = f"{spec.id}-{safe_ver}.zip"
            zip_path = output_dir / zip_name
            write_file_atomic(zip_path, zip_bytes)

            digest = sha256_bytes(zip_bytes)
            size_bytes = len(zip_bytes)
            entry = {
                "id": spec.id,
                "plugin_dir": meta.plugin_dir,
                "name": spec.name,
                "zh_name": spec.zh_name,
                "category": spec.category,
                "cn_network_tier": spec.cn_network_tier,
                "cn_network_note": spec.cn_network_note,
                "summary": spec.summary,
                "description": meta.description or spec.summary,
                "author": meta.author,
                "license": spec.license,
                "upstream_url": spec.upstream_url,
                "version": meta.version,
                "zip_name": zip_name,
                "sha256": digest,
                "size_bytes": size_bytes,
                "requires_root": meta.requires_root,
            }
            plugin_entries.append(entry)
            upstream_refs[spec.id] = upstream_ref
            checksum_targets.append(zip_path)
            print(
                f"[ok] {spec.id} -> {zip_name} ({size_bytes} bytes, "
                f"dir={meta.plugin_dir}, root={meta.requires_root}, sha256={digest[:12]}...)"
            )
        except Exception as e:
            failures.append(f"{spec.id}: {e}")
            print(f"[warn] Failed to sync plugin '{spec.id}': {e}", file=sys.stderr)

    if len(plugin_entries) < min_plugins:
        raise RuntimeError(
            f"Only {len(plugin_entries)}/{len(CURATED_PLUGINS)} plugins succeeded "
            f"(minimum required: {min_plugins}). Failures: {'; '.join(failures)}"
        )

    generated_at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    catalog_doc = {
        "schema_version": CATALOG_SCHEMA_VERSION,
        "generated_at": generated_at,
        "tag": tag,
        "plugins": plugin_entries,
    }
    catalog_path = output_dir / "plugins-catalog.json"
    catalog_bytes = (json.dumps(catalog_doc, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    write_file_atomic(catalog_path, catalog_bytes)

    attribution_path = output_dir / "ATTRIBUTION.md"
    attribution_text = render_attribution_md(generated_at, tag, plugin_entries, upstream_refs)
    write_file_atomic(attribution_path, attribution_text.encode("utf-8"))

    # Standard `<sha256>  <filename>` manifest including plugins-catalog.json and every .zip
    manifest_lines = [f"{sha256_file(catalog_path)}  {catalog_path.name}"]
    for zp in sorted(checksum_targets, key=lambda p: p.name):
        manifest_lines.append(f"{sha256_file(zp)}  {zp.name}")
    sums_path = output_dir / "PLUGINS_SHA256SUMS.txt"
    write_file_atomic(sums_path, ("\n".join(manifest_lines) + "\n").encode("utf-8"))

    print(
        f"Built catalog in {output_dir}: {len(plugin_entries)}/{len(CURATED_PLUGINS)} plugins "
        f"({len(failures)} warning(s))."
    )
    return output_dir


# ---------------------------------------------------------------------------
# GitCode Release v5 Sync (matches scripts/sync_gitcode_release.py)
# ---------------------------------------------------------------------------


def gitcode_api_request(
    method: str,
    url: str,
    token: str,
    payload: dict | None = None,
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

    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            return resp.status, resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", errors="replace")
        return e.code, body


def ensure_gitcode_prerelease(
    owner_repo: str,
    tag: str,
    token: str,
    release_body: str,
) -> dict:
    encoded_tag = urllib.parse.quote(tag, safe="")
    check_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}"
    status, body = gitcode_api_request("GET", check_url, token)
    if status == 200:
        print(f"GitCode release '{tag}' already exists.")
        try:
            existing = json.loads(body)
        except json.JSONDecodeError:
            existing = {}

        # Best-effort PATCH to keep prerelease=true and refresh ATTRIBUTION notes.
        # GitCode v5 identifies releases by :tag in PATCH /repos/:owner/:repo/releases/:tag.
        release_id = existing.get("id") if isinstance(existing, dict) else None
        patch_urls = [f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}"]
        if release_id is not None:
            patch_urls.append(f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{release_id}")
        patch_urls.append(f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/tags/{encoded_tag}")

        patch_payload = {
            "tag_name": tag,
            "name": "LinDeck Decky Plugin Catalog Mirror",
            "body": release_body[:30000],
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
        "name": "LinDeck Decky Plugin Catalog Mirror",
        "body": release_body[:30000],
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
            print(f"Deleted existing GitCode attachment '{att_name}' (id={att_id_str}).")
            return True
        last_err = f"HTTP {status} ({del_url}): {body[:160]}"
    print(
        f"[warn] Could not delete existing GitCode attachment '{att_name}' "
        f"(id={att_id_str}): {last_err}",
        file=sys.stderr,
    )
    return False


def reconcile_gitcode_attachments(
    owner_repo: str,
    tag: str,
    release_obj: dict,
    files: list[Path],
    token: str,
) -> list[Path]:
    """Delete stale/changed GitCode attachments and skip re-uploading identical ones.

    GitCode v5 does NOT overwrite an existing attachment when uploading the same filename
    to the same release tag, so changed files (like plugins-catalog.json) MUST be deleted
    by attachment ID via DELETE /releases/:tag/attach_files/:attach_file_id first.
    """
    release_id = release_obj.get("id")
    candidates = _extract_gitcode_attachments(owner_repo, tag, release_obj, token)

    target_meta: dict[str, tuple[str, int]] = {
        f.name: (sha256_file(f).lower(), f.stat().st_size) for f in files
    }
    target_filenames = set(target_meta.keys())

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

            # Keep a single byte-identical existing attachment; delete stale or duplicate copies
            if remote_digest == local_sha and size_matches and att_name not in unchanged_names:
                unchanged_names.add(att_name)
                print(
                    f"Skipping unchanged GitCode attachment '{att_name}' "
                    f"(id={att_id_str}, sha256={local_sha[:12]}...)."
                )
                continue

            _delete_gitcode_attachment(
                owner_repo, tag, release_id, att_id_str, att_name, token
            )
        elif att_name.endswith(".zip") and att_name not in target_filenames:
            _delete_gitcode_attachment(
                owner_repo, tag, release_id, att_id_str, att_name, token
            )

    return [f for f in files if f.name not in unchanged_names]


def request_gitcode_upload_url(
    owner_repo: str,
    tag: str,
    filename: str,
    token: str,
) -> tuple[str, dict]:
    encoded_tag = urllib.parse.quote(tag, safe="")
    encoded_name = urllib.parse.quote(filename, safe="")

    last_err = ""
    for param_key in ("file_name", "name"):
        url = (
            f"{GITCODE_API_BASE}/repos/{owner_repo}/releases/{encoded_tag}/upload_url"
            f"?{param_key}={encoded_name}"
        )
        status, body = gitcode_api_request("GET", url, token)
        if status == 200:
            parsed = json.loads(body)
            upload_url = parsed.get("url") or parsed.get("upload_url")
            headers = parsed.get("headers") or {}
            if upload_url:
                return upload_url, headers
        last_err = f"HTTP {status} ({param_key}): {body[:300]}"

    raise RuntimeError(f"Could not obtain GitCode upload_url for {filename}: {last_err}")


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
    catalog_file = asset_dir / "plugins-catalog.json"
    sums_file = asset_dir / "PLUGINS_SHA256SUMS.txt"
    attr_file = asset_dir / "ATTRIBUTION.md"
    zips = sorted(asset_dir.glob("*.zip"), key=lambda p: p.name)

    if not catalog_file.is_file():
        raise FileNotFoundError(f"Missing {catalog_file}")
    if not sums_file.is_file():
        raise FileNotFoundError(f"Missing {sums_file}")
    if not zips:
        raise FileNotFoundError(f"No .zip plugin archives found in {asset_dir}")

    # Upload ZIP archives first, metadata next, and plugins-catalog.json LAST for atomic visibility
    ordered: list[Path] = list(zips)
    if attr_file.is_file():
        ordered.append(attr_file)
    ordered.append(sums_file)
    ordered.append(catalog_file)
    return ordered


def sync_directory_to_gitcode(asset_dir: Path, owner_repo: str, tag: str) -> None:
    token = os.environ.get("GITCODE_TOKEN", "").strip()
    if not token:
        print("GITCODE_TOKEN is not set; skipping GitCode plugins-catalog sync.")
        return

    cleaned_repo = owner_repo.strip().strip("/")
    if not OWNER_REPO_RE.fullmatch(cleaned_repo):
        raise ValueError(f"Invalid GitCode owner/repo slug: {owner_repo!r}")

    files = collect_upload_files(asset_dir)
    attr_path = asset_dir / "ATTRIBUTION.md"
    release_body = (
        attr_path.read_text(encoding="utf-8")
        if attr_path.is_file()
        else "LinDeck curated OSI-licensed Decky plugin catalog mirror (prerelease)."
    )

    release_obj = ensure_gitcode_prerelease(cleaned_repo, tag, token, release_body)
    files_to_upload = reconcile_gitcode_attachments(
        cleaned_repo,
        tag,
        release_obj,
        files,
        token,
    )

    for f in files_to_upload:
        upload_url, headers = request_gitcode_upload_url(cleaned_repo, tag, f.name, token)
        upload_file_via_curl(upload_url, headers, f)

    # Verify plugins-catalog.json on GitCode actually updated to the freshly generated SHA-256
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

    print(
        f"Successfully synced {len(files_to_upload)}/{len(files)} file(s) "
        f"(skipped {len(files) - len(files_to_upload)} unchanged) to GitCode {cleaned_repo}@{tag}."
    )

    restore_gitcode_latest_semver_release(cleaned_repo, token)


def restore_gitcode_latest_semver_release(owner_repo: str, token: str) -> None:
    """Keep GitCode /releases/latest pointing at the highest stable vX.Y.Z release.

    GitCode treats /releases/latest as the most recently updated release regardless of
    `prerelease: true`, so updating `plugins-catalog` temporarily moves /releases/latest
    away from the latest LinDeck AppImage release. A no-op PATCH on the highest stable
    semver release restores /releases/latest cleanly for both current and older clients.
    """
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
    list_url = f"{GITCODE_API_BASE}/repos/{owner_repo}/releases?per_page=30"
    r_status, r_body = gitcode_api_request("GET", list_url, token)
    if r_status != 200:
        print(
            f"[warn] Could not list GitCode releases to verify /releases/latest (HTTP {r_status}).",
            file=sys.stderr,
        )
        return

    try:
        releases = json.loads(r_body)
    except json.JSONDecodeError:
        return
    if not isinstance(releases, list):
        return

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
        print(
            f"[warn] Could not restore GitCode /releases/latest to '{best_tag}': "
            f"HTTP {p_status} - {p_body[:200]}",
            file=sys.stderr,
        )


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Build and sync LinDeck curated OSI-licensed Decky plugin catalog."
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
        help="Skip fetching upstream plugins; upload an already-built directory.",
    )
    parser.add_argument(
        "--sync-gitcode",
        type=str,
        default="",
        help="Optional GitCode owner/repo (e.g. alltogether/lindeck) to publish prerelease assets.",
    )
    parser.add_argument(
        "--tag",
        type=str,
        default=DEFAULT_TAG,
        help=f"Release tag name (default: {DEFAULT_TAG}).",
    )
    parser.add_argument(
        "--min-plugins",
        type=int,
        default=DEFAULT_MIN_PLUGINS,
        help=f"Minimum number of plugins that must succeed (default: {DEFAULT_MIN_PLUGINS}).",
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
        )

    if args.sync_gitcode.strip():
        sync_directory_to_gitcode(asset_dir, args.sync_gitcode.strip(), args.tag)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
