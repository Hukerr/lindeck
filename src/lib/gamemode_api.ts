import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";

// ==================== Exact Tauri IPC Types ====================

export type SteamCheckStatus = "ok" | "warn" | "error";

export interface SteamCheckItem {
  id: string;
  title: string;
  status: SteamCheckStatus | string;
  summary: string;
  detail: string;
}

export interface SteamEndpointProbe {
  id: string;
  label: string;
  host: string;
  ok: boolean;
  latency_ms: number;
  ip_version: string;
  error: string | null;
}

export interface SteamLoginDiagnostics {
  checked_at: string;
  active_wifi_name: string | null;
  active_wifi_device: string | null;
  wifi_ipv6_method: string;
  wifi_dns_servers: string[];
  wifi_ignore_auto_dns: boolean;
  resolv_nameservers: string[];
  stale_proxy_dns_detected: boolean;
  endpoints: SteamEndpointProbe[];
  htmlcache_bytes: number;
  httpcache_bytes: number;
  package_tmp_bytes: number;
  decky_service_active: boolean;
  cef_enabled: boolean;
  port_8080_conflict: string | null;
  ntp_synchronized: boolean | null;
  home_available_bytes: number;
  checks: SteamCheckItem[];
  recommended_actions: string[];
}

export interface SteamCacheRepairResult {
  steam_stopped: boolean;
  cleared_paths: string[];
  freed_bytes: number;
  message: string;
}

export type WifiOptimizeMode = "cn_ipv4_clean" | "restore_auto";

export interface WifiOptimizeResult {
  connection_name: string;
  mode: WifiOptimizeMode | string;
  applied_ipv6_method: string;
  applied_dns: string;
  message: string;
}

export interface InstalledDeckyPlugin {
  dir_name: string;
  name: string;
  author: string;
  version: string;
  description: string;
  enabled: boolean;
  requires_root: boolean;
  flags: string[];
  size_bytes: number;
  settings_bytes: number;
  path: string;
}

export interface FramegenEnvStatus {
  lossless_scaling_installed: boolean;
  lossless_scaling_path: string | null;
  lossless_beta_key: string | null;
  lossless_beta_ready: boolean;
  lsfg_vk_dll_found: boolean;
  lsfg_vk_dll_path: string | null;
  lossless_dll_found: boolean;
  lossless_dll_path: string | null;
  lsfg_vk_layer_found: boolean;
  lsfg_vk_config_found: boolean;
  bundled_lsfg_tar_found: boolean;
  bundled_lsfg_tar_path: string | null;
  legacy_v1_leftovers: string[];
  decky_lsfg_vk_installed: boolean;
  decky_lsfg_vk_version: string | null;
  summary: string;
}

export interface LsfgDeployResult {
  extracted_from: string;
  cleaned_legacy_items: string[];
  config_path: string;
  dll_configured: string | null;
  message: string;
}

export interface DeckyPasswordlessStatus {
  enabled: boolean;
  needs_refresh: boolean;
  configured_user: string | null;
  steamos_persist: boolean;
  helper_path: string;
  rule_path: string;
  summary: string;
}

export interface DeckyPasswordlessResult {
  enabled: boolean;
  steamos_persist: boolean;
  message: string;
  status: DeckyPasswordlessStatus;
}

export interface DeckyEnvironmentStatus {
  decky_installed: boolean;
  loader_binary_path: string | null;
  service_active: boolean;
  service_enabled: boolean;
  cef_enabled: boolean;
  homebrew_dir: string;
  plugins_dir_writable: boolean;
  user_password_set: boolean | null;
  port_8080_conflict: string | null;
  installed_plugins: InstalledDeckyPlugin[];
  framegen: FramegenEnvStatus;
  passwordless: DeckyPasswordlessStatus;
}

export type DeckyServiceAction = "restart" | "stop" | "start";

export interface DeckyServiceResult {
  action: DeckyServiceAction | string;
  service_active: boolean;
  service_enabled: boolean;
  message: string;
}

export type PluginCategory = "gameplay" | "appearance" | "performance" | "utility";
export type CnNetworkTier = "direct" | "partial" | "overseas";

export interface CatalogPluginItem {
  id: string;
  plugin_dir: string;
  name: string;
  zh_name: string;
  category: PluginCategory | string;
  cn_network_tier: CnNetworkTier | string;
  cn_network_note: string;
  summary: string;
  description: string;
  author: string;
  license: string;
  upstream_url: string;
  version: string;
  zip_name: string;
  sha256: string;
  size_bytes: number;
  requires_root: boolean;
  download_url_gitcode: string;
  download_url_github: string;
  installed: boolean;
  installed_version: string | null;
  update_available: boolean;
}

export interface PluginCatalogReport {
  fetched_at: string;
  selected_source: string | null;
  selected_label: string;
  gitcode_ok: boolean;
  gitcode_latency_ms: number;
  github_ok: boolean;
  github_latency_ms: number;
  catalog_updated_at: string | null;
  notice: string | null;
  plugins: CatalogPluginItem[];
}

export interface PluginInstallResult {
  plugin_name: string;
  plugin_dir: string;
  version: string;
  source_used: string;
  sha256_hex: string | null;
  requires_root: boolean;
  restarted_decky: boolean;
  message: string;
}

export interface DeckyBackupResult {
  output_path: string;
  filename: string;
  size_bytes: number;
  plugin_count: number;
}

// ==================== Stateful Preview-Mode Fixtures (!isTauriRuntime) ====================

interface MockCatalogSeed {
  id: string;
  plugin_dir: string;
  name: string;
  zh_name: string;
  category: PluginCategory;
  cn_network_tier: CnNetworkTier;
  cn_network_note: string;
  summary: string;
  description: string;
  author: string;
  license: string;
  upstream_url: string;
  version: string;
  size_bytes: number;
  requires_root: boolean;
  sha256: string;
}

const MOCK_CATALOG_SEEDS: MockCatalogSeed[] = [
  // ---- gameplay: 玩法与补帧 ----
  {
    id: "decky-lsfg-vk",
    plugin_dir: "Decky LSFG-VK",
    name: "Decky LSFG-VK",
    zh_name: "小黄鸭补帧面板 (LSFG-VK v2.0)",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "纯本地运行，内置 lsfg-vk 2.0.0 底层并配合本机 Steam 正版 Lossless Scaling 离线使用",
    summary: "小黄鸭 v2.0 游戏模式 2X/3X 补帧控制面板，支持 ... 菜单分游戏免启动项一键开关",
    description:
      "为开源 lsfg-vk v2.0 Vulkan 补帧层提供游戏模式快捷菜单 (...) 控制面板，自动读取本机正版 Lossless Scaling (lsfg-vk 测试分支) 的 lsfg-vk.dll，支持实时调节 2X/3X 倍率、流式缩放与性能模式。",
    author: "xXJSONDeruloXx",
    license: "BSD-3-Clause (含未修改 lsfg-vk 2.0.0 CC BY-NC-ND 4.0)",
    upstream_url: "https://github.com/xXJSONDeruloXx/decky-lsfg-vk",
    version: "0.12.0",
    size_bytes: 3_480_000,
    requires_root: false,
    sha256: "b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a",
  },
  {
    id: "cheatdeck",
    plugin_dir: "CheatDeck",
    name: "CheatDeck",
    zh_name: "CheatDeck 修改器 / 风灵月影",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "完全本地运行，可在游戏启动时挂接本机风灵月影/单机修改器，无需外网",
    summary: "在游戏模式为单机游戏一键挂载风灵月影等 Windows 修改器并快捷键呼出",
    description:
      "在游戏属性页为任意 Proton 游戏配置本机修改器 .exe 路径，与游戏同前缀启动并在 Steam 菜单中无缝切窗操作。",
    author: "SheffeyG",
    license: "GPL-3.0",
    upstream_url: "https://github.com/SheffeyG/CheatDeck",
    version: "1.3.2",
    size_bytes: 1_240_000,
    requires_root: false,
    sha256: "c1d2e3f405162738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f11",
  },
  {
    id: "decky-guide",
    plugin_dir: "decky-guide",
    name: "Decky Guide",
    zh_name: "Decky Guide 游民中文攻略",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "直连国内游民星空图文攻略源，国内 Wi-Fi 免代理秒开查卡关攻略",
    summary: "玩游戏时按 ... 键直接翻阅当前游戏的游民星空中文图文流程与全收集攻略",
    description:
      "专为中文掌机玩家打造的攻略插件，自动识别正在运行的游戏并检索国内游民星空图文攻略，无需切出游戏或掏手机。",
    author: "Logic-mle",
    license: "MIT",
    upstream_url: "https://github.com/Logic-mle/decky-guide",
    version: "1.2.0",
    size_bytes: 1_680_000,
    requires_root: false,
    sha256: "d2e3f405162738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f1122",
  },
  {
    id: "decky-llm-translator",
    plugin_dir: "Decky-LLM-Translator",
    name: "Decky-LLM-Translator",
    zh_name: "大模型游戏截屏实时翻译",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "配置 DeepSeek / 智谱 / 通义千问等国内大模型 API 即可直连翻译生肉游戏",
    summary: "一键截屏调用视觉/文本大模型实时翻译日英生肉剧情与道具说明",
    description:
      "支持自定义 OpenAI 兼容接口（可配 DeepSeek、智谱 GLM、硅基流动等国内直连模型），按快捷键即可悬浮显示中文翻译结果。",
    author: "Raindropx",
    license: "GPL-3.0",
    upstream_url: "https://github.com/Raindropx/Decky-LLM-Translator",
    version: "0.9.6",
    size_bytes: 2_310_000,
    requires_root: false,
    sha256: "e3f405162738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f112233",
  },
  {
    id: "playtime",
    plugin_dir: "PlayTime",
    name: "PlayTime",
    zh_name: "PlayTime 全游戏时长统计",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "纯本地 SQLite 记录 Steam 与非 Steam / 模拟器游戏时长，完全离线可用",
    summary: "精准统计非 Steam、模拟器与离线模式游玩时长，生成日/周/月游戏报告",
    description:
      "弥补 Steam 无法记录非 Steam 游戏与离线时长的痛点，在游戏模式内展示详尽的游玩时段分布与总耗时排行榜。",
    author: "0u73r-h34v3n",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/0u73r-h34v3n/SDH-PlayTime",
    version: "1.4.0",
    size_bytes: 1_960_000,
    requires_root: false,
    sha256: "f405162738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f11223344",
  },
  {
    id: "game-sync",
    plugin_dir: "Game Sync",
    name: "Game Sync",
    zh_name: "Game Sync 云存档同步",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "配置坚果云 WebDAV 或局域网 NAS 即可国内直连同步非 Steam 存档",
    summary: "为学习版/非 Steam 游戏与模拟器存档自动同步至坚果云 WebDAV 或 NAS",
    description:
      "在进入与退出游戏时自动触发存档上传/拉取，支持坚果云、Alist 等国内直连 WebDAV，多设备续玩不怕丢档。",
    author: "AkazaRenn",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/AkazaRenn/SDH-GameSync",
    version: "1.5.1",
    size_bytes: 1_450_000,
    requires_root: false,
    sha256: "05162738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f1122334455",
  },
  {
    id: "pause-games",
    plugin_dir: "Pause Games",
    name: "Pause Games",
    zh_name: "Pause Games 游戏暂停",
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "纯本地进程冻结与恢复，完全离线运行",
    summary: "一键冻结/恢复运行中的游戏进程，切后台查攻略或临时挂机大幅省电",
    description:
      "通过 SIGSTOP/SIGCONT 安全挂起前台或后台游戏进程，多开切换或临时查攻略时显著降低功耗与风扇噪声。",
    author: "wynn1212",
    license: "GPL-3.0",
    upstream_url: "https://github.com/wynn1212/SDH-PauseGames",
    version: "1.2.3",
    size_bytes: 1_120_000,
    requires_root: true,
    sha256: "5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f708192a3b4",
  },
  {
    id: "protondb-badges",
    plugin_dir: "ProtonDB Badges",
    name: "ProtonDB Badges",
    zh_name: "ProtonDB 兼容性徽章",
    category: "gameplay",
    cn_network_tier: "overseas",
    cn_network_note: "运行时需实时请求 ProtonDB 国际站接口获取评分，国内直连可能超时",
    summary: "在游戏详情页直接显示白金/黄金兼容评级与社区实测启动参数建议",
    description:
      "自动在游戏模式详情页叠加 ProtonDB 兼容等级徽章，点按即可快速查阅社区实测的 Proton 版本与启动项建议。",
    author: "bschelst",
    license: "GPL-3.0",
    upstream_url: "https://github.com/bschelst/protondb-decky",
    version: "1.0.15",
    size_bytes: 820_000,
    requires_root: false,
    sha256: "e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d",
  },
  {
    id: "hltb-for-deck",
    plugin_dir: "HLTB for Deck",
    name: "HLTB for Deck",
    zh_name: "HLTB 通关时长",
    category: "gameplay",
    cn_network_tier: "overseas",
    cn_network_note: "需访问 HowLongToBeat 国际接口查询通关耗时，国内直连较易失败",
    summary: "直接在游戏详情页显示主线/全收集平均通关时长，方便安排通关计划",
    description:
      "在游戏库详情页展示 HowLongToBeat 统计的主线流程、主线+支线与全成就预计耗时。",
    author: "morwy",
    license: "MIT",
    upstream_url: "https://github.com/morwy/hltb-for-deck",
    version: "1.4.2",
    size_bytes: 690_000,
    requires_root: false,
    sha256: "f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e",
  },

  // ---- appearance: 美化与音乐 ----
  {
    id: "tabmaster",
    plugin_dir: "TabMaster",
    name: "TabMaster",
    zh_name: "TabMaster 游戏库标签整理",
    category: "appearance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地自定义游戏库分页与多条件筛选规则，完全离线可用",
    summary: "自由增删、排序游戏库顶部标签页，按已装/非 Steam/合集精准整理大游戏库",
    description:
      "彻底接管 Steam 游戏库分页栏，支持隐藏自带无用标签、创建按标签/大小/兼容度组合的自定义分页。",
    author: "Tormak9970",
    license: "GPL-3.0",
    upstream_url: "https://github.com/Tormak9970/TabMaster",
    version: "2.8.1",
    size_bytes: 1_540_000,
    requires_root: false,
    sha256: "162738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f112233445566",
  },
  {
    id: "decky-music",
    plugin_dir: "decky-music",
    name: "Decky Music",
    zh_name: "Decky Music QQ/网易云音乐",
    category: "appearance",
    cn_network_tier: "direct",
    cn_network_note: "直连国内网易云音乐 / QQ 音乐歌单与歌词服务，国内 Wi-Fi 满血可用",
    summary: "游戏模式内边玩边听网易云/QQ 音乐，支持歌单搜索、切歌与桌面歌词",
    description:
      "专为国内玩家开发的掌机背景音乐播放器，无需切桌面开浏览器即可在 ... 侧边栏畅听个人收藏歌单。",
    author: "jinzhongjia",
    license: "MIT",
    upstream_url: "https://github.com/jinzhongjia/decky-music",
    version: "1.3.4",
    size_bytes: 2_890_000,
    requires_root: false,
    sha256: "2738495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f11223344556677",
  },
  {
    id: "css-loader",
    plugin_dir: "CSS Loader",
    name: "CSS Loader",
    zh_name: "CSS Loader 界面主题",
    category: "appearance",
    cn_network_tier: "partial",
    cn_network_note: "本地加载与切换已装主题完全离线；在线浏览 DeckThemes 商店下载新主题需外网",
    summary: "海量游戏模式 UI 主题、圆角布局、底部导航与状态栏样式深度美化",
    description:
      "安全加载社区 CSS 主题包，支持 Art Hero、Round、Clean Gameview、Switch Like Home 等高人气界面主题组合。",
    author: "DeckThemes",
    license: "GPL-3.0",
    upstream_url: "https://github.com/DeckThemes/SDH-CssLoader",
    version: "2.1.2",
    size_bytes: 3_150_000,
    requires_root: false,
    sha256: "d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c",
  },
  {
    id: "animation-changer",
    plugin_dir: "Animation Changer",
    name: "Animation Changer",
    zh_name: "开机动画切换",
    category: "appearance",
    cn_network_tier: "partial",
    cn_network_note: "切换本机存放的开机视频完全离线；在插件商店在线浏览社区动画需外网",
    summary: "自由更换 Steam Deck 开机动画、休眠唤醒动画并支持随机轮播",
    description:
      "管理本地或社区精选启动视频，支持自定义随机轮换开机、待机唤醒与游戏模式切换过场动画。",
    author: "TheLogicMaster",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/TheLogicMaster/SDH-AnimationChanger",
    version: "1.4.0",
    size_bytes: 1_240_000,
    requires_root: false,
    sha256: "0718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f",
  },
  {
    id: "steamgriddb",
    plugin_dir: "SteamGridDB",
    name: "SteamGridDB",
    zh_name: "SteamGridDB 封面美化",
    category: "appearance",
    cn_network_tier: "overseas",
    cn_network_note: "需实时连接 SteamGridDB 国际图库搜索下载封面，国内直连加载较慢或超时",
    summary: "一键更换 Steam 与非 Steam 游戏竖版封面、背景横幅、Logo 与图标",
    description:
      "在游戏模式中直接接入 SteamGridDB 社区图库，为游戏库快速替换高清竖版封面、胶囊图与 Hero 横幅。",
    author: "SteamGridDB",
    license: "GPL-3.0-or-later",
    upstream_url: "https://github.com/SteamGridDB/decky-steamgriddb",
    version: "1.6.1",
    size_bytes: 2_680_000,
    requires_root: false,
    sha256: "c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b",
  },

  // ---- performance: 性能与存储 ----
  {
    id: "powertools",
    plugin_dir: "PowerTools",
    name: "PowerTools",
    zh_name: "PowerTools 性能调校",
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地硬件参数控制，无任何外网依赖",
    summary: "深度调节 CPU 核心开关、SMT 超线程、频率上限与电池充电限制",
    description:
      "针对模拟器与吃单核游戏提供细粒度硬件调校，支持按游戏独立保存 SMT 开关、GPU 频率区间与充电上限策略。",
    author: "NGnius",
    license: "GPL-3.0-or-later",
    upstream_url: "https://gitlab.com/NGnius/PowerTools",
    version: "1.4.4",
    size_bytes: 5_460_000,
    requires_root: true,
    sha256: "18293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f70",
  },
  {
    id: "simple-decky-tdp",
    plugin_dir: "SimpleDeckyTDP",
    name: "SimpleDeckyTDP",
    zh_name: "SimpleDeckyTDP 分游戏功耗",
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地 TDP 功耗与调度策略控制，完全离线运行",
    summary: "比系统自带更精细的分游戏 TDP 功耗墙、CPU 睿频与插电/电池双方案切换",
    description:
      "支持为插电与电池模式分别预设 TDP 与 GPU 频率策略，游戏切换时自动应用，兼顾续航静音与满血帧率。",
    author: "aarron-lee",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/aarron-lee/SimpleDeckyTDP",
    version: "0.10.2",
    size_bytes: 2_120_000,
    requires_root: true,
    sha256: "38495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f1122334455667788",
  },
  {
    id: "mangopeel",
    plugin_dir: "MangoPeel",
    name: "MangoPeel",
    zh_name: "MangoPeel 监控浮层美化",
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地读写 MangoHud 配置，零网络依赖",
    summary: "自由定制性能监控浮层字体、透明度、布局位置与显示的传感器项目",
    description:
      "可视化调整 SteamOS 内置 MangoHud 性能浮层，打造精简横条或自定义角落布局，不再遮挡游戏血条。",
    author: "Gawah",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/Gawah/MangoPeel",
    version: "1.1.3",
    size_bytes: 1_040_000,
    requires_root: false,
    sha256: "495a6b7c8d9e0f102132435465768798a9bacbdcedfe0f112233445566778899",
  },
  {
    id: "muradeck",
    plugin_dir: "MuraDeck",
    name: "MuraDeck",
    zh_name: "MuraDeck OLED 抹布屏校准",
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地 OLED 屏幕灰阶与 Mura 补偿微调，完全离线可用",
    summary: "针对 Steam Deck OLED 暗部颗粒感/抹布屏的一键灰阶补偿与色彩微调",
    description:
      "在游戏模式实时切换与微调 OLED Mura 校准方案，显著改善暗场绿偏与颗粒感，随时无损还原出厂设置。",
    author: "Moonveil-Kanata",
    license: "GPL-3.0",
    upstream_url: "https://github.com/Moonveil-Kanata/MuraDeck",
    version: "1.2.1",
    size_bytes: 920_000,
    requires_root: false,
    sha256: "5a6b7c8d9e0f102132435465768798a9bacbdcedfe0f112233445566778899aa",
  },
  {
    id: "storage-cleaner",
    plugin_dir: "Storage Cleaner",
    name: "Storage Cleaner",
    zh_name: "Storage Cleaner 着色器清理",
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地扫描与清理游戏缓存目录，完全离线运行",
    summary: "在游戏模式快速查看并清理各游戏的着色器缓存与兼容前缀",
    description:
      "游戏模式快捷抽屉内直观查看各游戏 Shader Cache 与 Compatdata 空间占用，配合 LinDeck 桌面端清理更顺手。",
    author: "mcarlucci",
    license: "GPL-3.0",
    upstream_url: "https://github.com/mcarlucci/decky-storage-cleaner",
    version: "1.2.1",
    size_bytes: 760_000,
    requires_root: false,
    sha256: "3a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f708192",
  },
  {
    id: "wine-cellar",
    plugin_dir: "Wine Cellar",
    name: "Wine Cellar",
    zh_name: "Wine Cellar 兼容层管理",
    category: "performance",
    cn_network_tier: "partial",
    cn_network_note: "本地切换与清理已装兼容层离线可用；在线下载新 GE-Proton 需访问 GitHub",
    summary: "在游戏模式快捷管理、清理与在线更新 GE-Proton 等兼容层版本",
    description:
      "免切桌面即可查看已安装的 GE-Proton / Luxtorpeda 兼容层并清理冗余版本，辅助解决老游戏视频解码问题。",
    author: "FlashyReese",
    license: "MIT",
    upstream_url: "https://github.com/FlashyReese/decky-wine-cellar",
    version: "0.1.7",
    size_bytes: 1_510_000,
    requires_root: false,
    sha256: "293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f7081",
  },

  // ---- utility: 传文件与实用 ----
  {
    id: "volume-mixer",
    plugin_dir: "Volume Mixer",
    name: "Volume Mixer",
    zh_name: "Volume Mixer 音量合成器",
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "纯本地 PipeWire 音轨独立混音控制，完全离线可用",
    summary: "像 Windows 音量合成器一样分别调节游戏、后台音乐与语音软件音量",
    description:
      "在游戏模式侧边栏实时列出所有发声进程，支持单独静音或拉低背景音乐音量，联机开黑与挂歌必备。",
    author: "isiah-lloyd",
    license: "MIT",
    upstream_url: "https://github.com/isiah-lloyd/VolumeMixer-decky",
    version: "1.1.0",
    size_bytes: 860_000,
    requires_root: false,
    sha256: "6b7c8d9e0f102132435465768798a9bacbdcedfe0f112233445566778899aabb",
  },
  {
    id: "deckmtp",
    plugin_dir: "DeckMTP",
    name: "DeckMTP",
    zh_name: "DeckMTP USB 手机模式传文件",
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "插 Type-C 数据线直连电脑传文件，完全不依赖网络",
    summary: "把 Steam Deck 变成安卓手机一样插 USB 线直连 Windows 电脑拷 Mod 和游戏",
    description:
      "一键开启 USB MTP 传输模式，无需 U 盘中转或配 SSH，直接通过数据线把大体积 ROM/Mod/存档拖进内置盘或 SD 卡。",
    author: "dafta",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/dafta/DeckMTP",
    version: "0.9.1",
    size_bytes: 1_180_000,
    requires_root: true,
    sha256: "7c8d9e0f102132435465768798a9bacbdcedfe0f112233445566778899aabbcc",
  },
  {
    id: "friendeck",
    plugin_dir: "Friendeck",
    name: "Friendeck",
    zh_name: "Friendeck 局域网免线互传",
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "局域网 Wi-Fi 直传文件与文本，国内网络满速直连",
    summary: "手机/电脑浏览器扫码直连掌机，免数据线高速互传压缩包、Mod 与剪贴板",
    description:
      "启动轻量局域网传书页，手机或 PC 同一 Wi-Fi 下扫码即可上传下载文件，免切桌面即可完成补丁与存档导入。",
    author: "panyiwei-home",
    license: "GPL-3.0",
    upstream_url: "https://github.com/panyiwei-home/Friendeck",
    version: "1.1.2",
    size_bytes: 1_320_000,
    requires_root: false,
    sha256: "8d9e0f102132435465768798a9bacbdcedfe0f112233445566778899aabbccdd",
  },
  {
    id: "moondeck",
    plugin_dir: "MoonDeck",
    name: "MoonDeck",
    zh_name: "MoonDeck 电脑串流 3A",
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "局域网内直连台式机 Sunshine / Apollo 串流，无需外网",
    summary: "与台式机 Sunshine / Moonlight 深度集成，在游戏库直接一键串流 3A 大作",
    description:
      "在每个游戏详情页直接添加串流按钮，自动匹配掌机分辨率并唤醒电脑，躺床上以低功耗畅玩 PC 满画质 3A。",
    author: "MoonDeckTeam",
    license: "GPL-3.0",
    upstream_url: "https://github.com/MoonDeckTeam/moondeck",
    version: "1.9.4",
    size_bytes: 2_460_000,
    requires_root: false,
    sha256: "9e0f102132435465768798a9bacbdcedfe0f112233445566778899aabbccddee",
  },
  {
    id: "bluetooth",
    plugin_dir: "Bluetooth",
    name: "Bluetooth",
    zh_name: "Bluetooth 蓝牙快切面板",
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "纯本地蓝牙设备连接与电量读取，完全离线",
    summary: "按 ... 键极速连接、断开和切换蓝牙耳机与无线手柄并实时查看电量",
    description:
      "无需退出游戏进入系统设置层层翻找，在右侧快捷菜单中一键重连蓝牙耳机、手柄并显示设备电量。",
    author: "Outpox",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/Outpox/Bluetooth",
    version: "2.3.1",
    size_bytes: 940_000,
    requires_root: false,
    sha256: "4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f708192a3",
  },
  {
    id: "magicblack",
    plugin_dir: "MagicBlack",
    name: "MagicBlack",
    zh_name: "MagicBlack OLED 熄屏下载",
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "纯本地 OLED 纯黑熄屏遮罩，完全离线可用",
    summary: "一键纯黑熄屏挂机下载大游戏，保护 OLED 面板防烧屏并大幅省电",
    description:
      "挂机下载大型 3A 游戏时一键将屏幕置为纯黑，OLED 机型像素完全关闭以防烧屏并大幅降低待机耗电。",
    author: "steam3d",
    license: "GPL-3.0",
    upstream_url: "https://github.com/steam3d/MagicBlackDecky",
    version: "1.0.5",
    size_bytes: 580_000,
    requires_root: false,
    sha256: "6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f708192a3b4c5",
  },
];

let mockDeckyState = {
  decky_installed: true,
  loader_binary_path: "/home/deck/homebrew/services/PluginLoader",
  service_active: true,
  service_enabled: true,
  cef_enabled: true,
  homebrew_dir: "/home/deck/homebrew",
  plugins_dir_writable: false,
  user_password_set: true as boolean | null,
  port_8080_conflict: null as string | null,
  passwordless_enabled: false,
};

function buildMockPasswordlessStatus(): DeckyPasswordlessStatus {
  if (mockDeckyState.passwordless_enabled) {
    return {
      enabled: true,
      needs_refresh: false,
      configured_user: "deck",
      steamos_persist: true,
      helper_path: "/etc/lindeck/decky-plugin-op.sh",
      rule_path: "/etc/polkit-1/rules.d/49-lindeck-decky.rules",
      summary:
        "已开启免密管理（root 只读受限脚本 + SteamOS 更新自动保留），装卸/启停插件与重启 Decky 均不再弹密码框。",
    };
  }
  return {
    enabled: false,
    needs_refresh: false,
    configured_user: null,
    steamos_persist: false,
    helper_path: "/etc/lindeck/decky-plugin-op.sh",
    rule_path: "/etc/polkit-1/rules.d/49-lindeck-decky.rules",
    summary: "未开启免密：每次安装、卸载或启停插件需输入系统密码；开启后只需输最后 1 次密码。",
  };
}

let mockInstalledPlugins: InstalledDeckyPlugin[] = [
  {
    dir_name: "SteamGridDB",
    name: "SteamGridDB",
    author: "SteamGridDB",
    version: "1.6.1",
    description: "一键更换游戏库封面、背景横幅、Logo 与图标",
    enabled: true,
    requires_root: false,
    flags: [],
    size_bytes: 2_680_000,
    settings_bytes: 420_000,
    path: "/home/deck/homebrew/plugins/SteamGridDB",
  },
  {
    dir_name: "CSS Loader",
    name: "CSS Loader",
    author: "DeckThemes",
    version: "2.1.2",
    description: "海量游戏模式 UI 主题、圆角布局与状态栏样式美化",
    enabled: true,
    requires_root: false,
    flags: [],
    size_bytes: 3_150_000,
    settings_bytes: 1_840_000,
    path: "/home/deck/homebrew/plugins/CSS Loader",
  },
  {
    dir_name: "Decky LSFG-VK",
    name: "Decky LSFG-VK",
    author: "xXJSONDeruloXx",
    version: "0.11.4",
    description: "小黄鸭 v2.0 游戏模式 2X/3X 补帧控制面板，支持 ... 菜单分游戏一键开关",
    enabled: true,
    requires_root: false,
    flags: [],
    size_bytes: 3_420_000,
    settings_bytes: 96_000,
    path: "/home/deck/homebrew/plugins/Decky LSFG-VK",
  },
];

let mockLsfgV2State = {
  lossless_scaling_installed: true,
  lossless_scaling_path: "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling" as string | null,
  lossless_beta_key: "lsfg-vk" as string | null,
  lossless_beta_ready: true,
  lsfg_vk_dll_found: true,
  lsfg_vk_dll_path: "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/lsfg-vk.dll" as string | null,
  lossless_dll_found: true,
  lossless_dll_path: "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/Lossless.dll" as string | null,
  lsfg_vk_layer_found: false,
  lsfg_vk_config_found: false,
  legacy_v1_leftovers: [
    "/home/deck/lsfg",
    "/home/deck/.local/share/vulkan/implicit_layer.d/VkLayer_LS_frame_generation.json",
  ],
};

let mockWifiState = {
  active_wifi_name: "HomeWiFi-5G" as string | null,
  active_wifi_device: "wlan0" as string | null,
  wifi_ipv6_method: "auto",
  wifi_dns_servers: [] as string[],
  wifi_ignore_auto_dns: false,
  resolv_nameservers: ["192.168.1.1"],
  stale_proxy_dns_detected: false,
  htmlcache_bytes: 186_400_000,
  httpcache_bytes: 94_200_000,
  package_tmp_bytes: 48_600_000,
  ntp_synchronized: true as boolean | null,
  home_available_bytes: 153_600_000_000,
};

function compareSemverLoose(a: string, b: string): number {
  const pa = a.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  const pb = b.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i++) {
    const da = pa[i] ?? 0;
    const db = pb[i] ?? 0;
    if (da !== db) return da - db;
  }
  return 0;
}

function buildMockFramegenStatus(): FramegenEnvStatus {
  const lsfgPlugin = mockInstalledPlugins.find(
    (p) =>
      (p.dir_name.toLowerCase().includes("lsfg") || p.name.toLowerCase().includes("lsfg")) &&
      p.enabled,
  );
  const deckyInstalled = Boolean(lsfgPlugin);
  const bundledTarFound = deckyInstalled;
  const bundledTarPath = deckyInstalled
    ? `/home/deck/homebrew/plugins/${lsfgPlugin!.dir_name}/bin/lsfg-vk-2.0.0.tar.xz`
    : null;

  let summary = "";
  if (!mockLsfgV2State.lossless_scaling_installed) {
    summary = "未检测到本机正版 Lossless Scaling (AppID 993090)，请先在 Steam 安装正版";
  } else if (!mockLsfgV2State.lossless_beta_ready || !mockLsfgV2State.lsfg_vk_dll_found) {
    summary = "已检测到正版 Lossless Scaling，请在 Steam 属性将测试版切换为 lsfg-vk 以获取 lsfg-vk.dll";
  } else if (
    mockLsfgV2State.lsfg_vk_layer_found &&
    mockLsfgV2State.lsfg_vk_config_found &&
    mockLsfgV2State.legacy_v1_leftovers.length === 0
  ) {
    summary = "小黄鸭 LSFG-VK v2.0 环境已全部就绪，游戏模式按 ... 即可分游戏一键开关补帧";
  } else if (mockLsfgV2State.legacy_v1_leftovers.length > 0) {
    summary = `正版 lsfg-vk.dll 已就绪，但检测到 ${mockLsfgV2State.legacy_v1_leftovers.length} 项旧版 v1 残留，建议点击「一键部署/修复 v2.0 底层」`;
  } else {
    summary = "正版 lsfg-vk.dll 已就绪，点击「一键部署/修复 v2.0 底层」即可完成免密码离线部署";
  }

  return {
    lossless_scaling_installed: mockLsfgV2State.lossless_scaling_installed,
    lossless_scaling_path: mockLsfgV2State.lossless_scaling_path,
    lossless_beta_key: mockLsfgV2State.lossless_beta_key,
    lossless_beta_ready: mockLsfgV2State.lossless_beta_ready,
    lsfg_vk_dll_found: mockLsfgV2State.lsfg_vk_dll_found,
    lsfg_vk_dll_path: mockLsfgV2State.lsfg_vk_dll_path,
    lossless_dll_found: mockLsfgV2State.lossless_dll_found,
    lossless_dll_path: mockLsfgV2State.lossless_dll_path,
    lsfg_vk_layer_found: mockLsfgV2State.lsfg_vk_layer_found,
    lsfg_vk_config_found: mockLsfgV2State.lsfg_vk_config_found,
    bundled_lsfg_tar_found: bundledTarFound,
    bundled_lsfg_tar_path: bundledTarPath,
    legacy_v1_leftovers: [...mockLsfgV2State.legacy_v1_leftovers],
    decky_lsfg_vk_installed: deckyInstalled,
    decky_lsfg_vk_version: lsfgPlugin?.version ?? null,
    summary,
  };
}

function buildMockDiagnostics(): SteamLoginDiagnostics {
  const ipv6Disabled = mockWifiState.wifi_ipv6_method === "disabled";
  const cacheTotal =
    mockWifiState.htmlcache_bytes +
    mockWifiState.httpcache_bytes +
    mockWifiState.package_tmp_bytes;
  const defaultLatency = ipv6Disabled ? 124 : 1840;

  const endpoints: SteamEndpointProbe[] = [
    {
      id: "steam_api_v4",
      label: "Steam 登录 API · IPv4",
      host: "api.steampowered.com",
      ok: true,
      latency_ms: 126,
      ip_version: "IPv4",
      error: null,
    },
    {
      id: "steam_cdn_v4",
      label: "Steam 更新节点 · IPv4",
      host: "client-update.fastly.steamstatic.com",
      ok: true,
      latency_ms: 84,
      ip_version: "IPv4",
      error: null,
    },
    {
      id: "steam_api_default",
      label: "默认网络栈 · IPv6 对比",
      host: "api.steampowered.com",
      ok: true,
      latency_ms: defaultLatency,
      ip_version: ipv6Disabled ? "IPv4 (已关闭 IPv6)" : "Auto (IPv6 优先)",
      error: null,
    },
  ];

  const checks: SteamCheckItem[] = [
    {
      id: "wifi_ipv6",
      title: "Wi-Fi IPv6 策略",
      status: ipv6Disabled ? "ok" : "warn",
      summary: ipv6Disabled
        ? `已关闭 IPv6，走干净 IPv4 直连 (${mockWifiState.active_wifi_name ?? "Wi-Fi"})`
        : `当前 Wi-Fi (${mockWifiState.active_wifi_name ?? "Wi-Fi"}) 为 IPv6 auto，直连极易卡 Steam 登录转圈`,
      detail: ipv6Disabled
        ? "ipv6.method=disabled · ipv4.ignore-auto-dns=yes"
        : "国内运营商家庭宽带 IPv6 访问 Valve 登录节点常出现黑洞丢包，建议点击上方「一键直连优化」。",
    },
    {
      id: "dns_health",
      title: "DNS 与代理残留",
      status: mockWifiState.stale_proxy_dns_detected ? "error" : "ok",
      summary: mockWifiState.stale_proxy_dns_detected
        ? "检测到异常代理 DNS 残留，可能导致域名解析失败"
        : `解析正常 · 当前 DNS: ${mockWifiState.resolv_nameservers.join(", ")}`,
      detail: ipv6Disabled
        ? "已锁定国内公共 DNS (223.5.5.5 / 119.29.29.29)，无 127.0.0.1 / 198.18.* 残留。"
        : "使用路由器 DHCP DNS，未检测到失效的本机代理监听残留。",
    },
    {
      id: "steam_endpoints",
      title: "Steam 登录与更新节点",
      status: ipv6Disabled ? "ok" : "warn",
      summary: ipv6Disabled
        ? "IPv4 与默认栈均畅通 (84~126 ms)"
        : "IPv4 节点快速 (126 ms)，但默认网络栈高达 1840 ms（明显受 IPv6 拖慢）",
      detail: ipv6Disabled
        ? "api.steampowered.com 与 client-update.fastly.steamstatic.com 响应稳定。"
        : "对比实测证实关闭 IPv6 后可显著缩短 Steam 客户端握手耗时。",
    },
    {
      id: "login_cache",
      title: "Steam 登录与更新缓存",
      status: cacheTotal > 200_000_000 ? "warn" : "ok",
      summary:
        cacheTotal > 0
          ? `登录与更新缓存共 ${(cacheTotal / (1024 * 1024)).toFixed(1)} MB${cacheTotal > 200_000_000 ? "（偏大，建议无损清理）" : ""}`
          : "登录与更新缓存已清空，下次启动将拉取全新会话",
      detail: "仅统计 htmlcache / httpcache / package/tmp，绝不涉及 steamapps 游戏本体与 userdata 存档。",
    },
    {
      id: "decky_port",
      title: "Decky 服务与 8080 端口",
      status: mockDeckyState.port_8080_conflict ? "error" : "ok",
      summary: mockDeckyState.port_8080_conflict
        ? `检测到 8080 端口冲突：${mockDeckyState.port_8080_conflict}`
        : `Decky ${mockDeckyState.service_active ? "运行中" : "已暂停"} · CEF ${mockDeckyState.cef_enabled ? "已开启" : "已关闭"} · 8080 端口无冲突`,
      detail: "SteamOS 大版本更新后若持续转圈，可先临时暂停 Decky 服务排查 CEF 注入兼容性。",
    },
    {
      id: "clock_disk",
      title: "系统时钟与 /home 空间",
      status: "ok",
      summary: "NTP 时钟已同步 · /home 剩余 143.1 GB",
      detail: "TLS 证书时间校验正常，主目录空间充足，不会触发 Steam 更新写盘失败。",
    },
  ];

  const recommended_actions: string[] = [];
  if (!ipv6Disabled) {
    recommended_actions.push("点击「一键直连优化」关闭当前 Wi-Fi 的 IPv6 并切换 223.5.5.5 / 119.29.29.29");
  }
  if (cacheTotal > 200_000_000) {
    recommended_actions.push("执行「清理 Steam 登录与更新缓存」清除陈旧登录态与损坏更新临时包");
  }

  return {
    checked_at: new Date().toISOString(),
    active_wifi_name: mockWifiState.active_wifi_name,
    active_wifi_device: mockWifiState.active_wifi_device,
    wifi_ipv6_method: mockWifiState.wifi_ipv6_method,
    wifi_dns_servers: [...mockWifiState.wifi_dns_servers],
    wifi_ignore_auto_dns: mockWifiState.wifi_ignore_auto_dns,
    resolv_nameservers: [...mockWifiState.resolv_nameservers],
    stale_proxy_dns_detected: mockWifiState.stale_proxy_dns_detected,
    endpoints,
    htmlcache_bytes: mockWifiState.htmlcache_bytes,
    httpcache_bytes: mockWifiState.httpcache_bytes,
    package_tmp_bytes: mockWifiState.package_tmp_bytes,
    decky_service_active: mockDeckyState.service_active,
    cef_enabled: mockDeckyState.cef_enabled,
    port_8080_conflict: mockDeckyState.port_8080_conflict,
    ntp_synchronized: mockWifiState.ntp_synchronized,
    home_available_bytes: mockWifiState.home_available_bytes,
    checks,
    recommended_actions,
  };
}

function buildMockCatalogReport(): PluginCatalogReport {
  const plugins: CatalogPluginItem[] = MOCK_CATALOG_SEEDS.map((seed) => {
    const zip_name = `${seed.id}-${seed.version}.zip`;
    const installedEntry = mockInstalledPlugins.find(
      (p) =>
        p.dir_name.toLowerCase() === seed.plugin_dir.toLowerCase() ||
        p.name.toLowerCase() === seed.name.toLowerCase(),
    );
    const installed = Boolean(installedEntry);
    const installed_version = installedEntry?.version ?? null;
    const update_available =
      installed && installed_version
        ? compareSemverLoose(seed.version, installed_version) > 0
        : false;

    return {
      id: seed.id,
      plugin_dir: seed.plugin_dir,
      name: seed.name,
      zh_name: seed.zh_name,
      category: seed.category,
      cn_network_tier: seed.cn_network_tier,
      cn_network_note: seed.cn_network_note,
      summary: seed.summary,
      description: seed.description,
      author: seed.author,
      license: seed.license,
      upstream_url: seed.upstream_url,
      version: seed.version,
      zip_name,
      sha256: seed.sha256,
      size_bytes: seed.size_bytes,
      requires_root: seed.requires_root,
      download_url_gitcode: `https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/${zip_name}`,
      download_url_github: `https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/${zip_name}`,
      installed,
      installed_version,
      update_available,
    };
  });

  return {
    fetched_at: new Date().toISOString(),
    selected_source: "gitcode",
    selected_label: "GitCode 国内源",
    gitcode_ok: true,
    gitcode_latency_ms: 42,
    github_ok: true,
    github_latency_ms: 218,
    catalog_updated_at: new Date(Date.now() - 3_600_000 * 6).toISOString(),
    notice: null,
    plugins,
  };
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

// ==================== 12 Tauri IPC Wrappers ====================

export async function diagnoseSteamLogin(): Promise<SteamLoginDiagnostics> {
  if (isTauriRuntime()) return invoke<SteamLoginDiagnostics>("diagnose_steam_login");
  await delay(140);
  return buildMockDiagnostics();
}

export async function repairSteamLoginCache(): Promise<SteamCacheRepairResult> {
  if (isTauriRuntime()) return invoke<SteamCacheRepairResult>("repair_steam_login_cache");
  await delay(260);
  const freed =
    mockWifiState.htmlcache_bytes +
    mockWifiState.httpcache_bytes +
    mockWifiState.package_tmp_bytes;
  mockWifiState.htmlcache_bytes = 0;
  mockWifiState.httpcache_bytes = 0;
  mockWifiState.package_tmp_bytes = 0;
  return {
    steam_stopped: true,
    cleared_paths: [
      "/home/deck/.local/share/Steam/config/htmlcache",
      "/home/deck/.local/share/Steam/appcache/httpcache",
      "/home/deck/.local/share/Steam/package/tmp",
    ],
    freed_bytes: freed,
    message:
      freed > 0
        ? "已安全关闭 Steam 并清理登录与更新缓存（未触碰任何游戏与存档）"
        : "登录与更新缓存本来就是空的（未触碰任何游戏与存档）",
  };
}

export async function optimizeWifiForSteam(params: {
  connectionName: string;
  mode: WifiOptimizeMode;
}): Promise<WifiOptimizeResult> {
  if (isTauriRuntime()) {
    return invoke<WifiOptimizeResult>("optimize_wifi_for_steam", {
      connectionName: params.connectionName,
      mode: params.mode,
    });
  }
  await delay(240);
  const conn = params.connectionName.trim() || mockWifiState.active_wifi_name || "HomeWiFi-5G";
  if (params.mode === "cn_ipv4_clean") {
    mockWifiState.wifi_ipv6_method = "disabled";
    mockWifiState.wifi_dns_servers = ["223.5.5.5", "119.29.29.29"];
    mockWifiState.wifi_ignore_auto_dns = true;
    mockWifiState.resolv_nameservers = ["223.5.5.5", "119.29.29.29"];
    return {
      connection_name: conn,
      mode: "cn_ipv4_clean",
      applied_ipv6_method: "disabled",
      applied_dns: "223.5.5.5 119.29.29.29",
      message: `已为「${conn}」关闭 IPv6 并切换国内干净 DNS (223.5.5.5 / 119.29.29.29)`,
    };
  }
  mockWifiState.wifi_ipv6_method = "auto";
  mockWifiState.wifi_dns_servers = [];
  mockWifiState.wifi_ignore_auto_dns = false;
  mockWifiState.resolv_nameservers = ["192.168.1.1"];
  return {
    connection_name: conn,
    mode: "restore_auto",
    applied_ipv6_method: "auto",
    applied_dns: "",
    message: `已将「${conn}」恢复为自动获取 IPv6 与默认 DHCP DNS`,
  };
}

export async function inspectDeckyEnvironment(): Promise<DeckyEnvironmentStatus> {
  if (isTauriRuntime()) return invoke<DeckyEnvironmentStatus>("inspect_decky_environment");
  await delay(110);
  return {
    decky_installed: mockDeckyState.decky_installed,
    loader_binary_path: mockDeckyState.loader_binary_path,
    service_active: mockDeckyState.service_active,
    service_enabled: mockDeckyState.service_enabled,
    cef_enabled: mockDeckyState.cef_enabled,
    homebrew_dir: mockDeckyState.homebrew_dir,
    plugins_dir_writable: mockDeckyState.plugins_dir_writable,
    user_password_set: mockDeckyState.user_password_set,
    port_8080_conflict: mockDeckyState.port_8080_conflict,
    installed_plugins: mockInstalledPlugins.map((p) => ({ ...p, flags: [...p.flags] })),
    framegen: buildMockFramegenStatus(),
    passwordless: buildMockPasswordlessStatus(),
  };
}

export async function setDeckyPasswordlessMode(params: {
  enable: boolean;
}): Promise<DeckyPasswordlessResult> {
  if (isTauriRuntime()) {
    return invoke<DeckyPasswordlessResult>("set_decky_passwordless_mode", {
      enable: params.enable,
    });
  }
  await delay(240);
  mockDeckyState.passwordless_enabled = params.enable;
  const status = buildMockPasswordlessStatus();
  return {
    enabled: status.enabled,
    steamos_persist: status.steamos_persist,
    message: params.enable
      ? "已开启插件免密管理（并写入 SteamOS 更新保留清单），此后装卸/启停插件与重启 Decky 均无需再输密码！"
      : "已关闭插件免密管理并彻底清理 Polkit 规则与受限脚本，已恢复为每次弹窗输密码。",
    status,
  };
}

export async function setDeckyServiceState(params: {
  action: DeckyServiceAction;
}): Promise<DeckyServiceResult> {
  if (isTauriRuntime()) {
    return invoke<DeckyServiceResult>("set_decky_service_state", { action: params.action });
  }
  await delay(220);
  if (params.action === "stop") {
    mockDeckyState.service_active = false;
    return {
      action: "stop",
      service_active: false,
      service_enabled: mockDeckyState.service_enabled,
      message: "已临时暂停 Decky Loader 服务 (plugin_loader.service)",
    };
  }
  mockDeckyState.service_active = true;
  return {
    action: params.action,
    service_active: true,
    service_enabled: mockDeckyState.service_enabled,
    message:
      params.action === "restart"
        ? "已重启 Decky Loader 服务，插件列表已刷新"
        : "已启动 Decky Loader 服务 (plugin_loader.service)",
  };
}

export async function toggleCefDebugging(params: { enable: boolean }): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("toggle_cef_debugging", { enable: params.enable });
  }
  await delay(120);
  mockDeckyState.cef_enabled = params.enable;
  return mockDeckyState.cef_enabled;
}

export async function fetchPluginCatalog(): Promise<PluginCatalogReport> {
  if (isTauriRuntime()) return invoke<PluginCatalogReport>("fetch_plugin_catalog");
  await delay(140);
  return buildMockCatalogReport();
}

export async function installCatalogPlugin(params: {
  pluginId: string;
  source: string;
  downloadUrl: string;
  expectedSha256: string;
}): Promise<PluginInstallResult> {
  if (isTauriRuntime()) {
    return invoke<PluginInstallResult>("install_catalog_plugin", {
      pluginId: params.pluginId,
      source: params.source,
      downloadUrl: params.downloadUrl,
      expectedSha256: params.expectedSha256,
    });
  }
  await delay(360);
  const seed = MOCK_CATALOG_SEEDS.find((s) => s.id === params.pluginId);
  if (!seed) {
    throw new Error(`未在商店目录中找到插件：${params.pluginId}`);
  }
  const existingIdx = mockInstalledPlugins.findIndex(
    (p) => p.dir_name.toLowerCase() === seed.plugin_dir.toLowerCase(),
  );
  const nextEntry: InstalledDeckyPlugin = {
    dir_name: seed.plugin_dir,
    name: seed.name,
    author: seed.author,
    version: seed.version,
    description: seed.summary,
    enabled: true,
    requires_root: seed.requires_root,
    flags: seed.requires_root ? ["root"] : [],
    size_bytes: seed.size_bytes,
    settings_bytes: existingIdx >= 0 ? mockInstalledPlugins[existingIdx].settings_bytes : 64_000,
    path: `/home/deck/homebrew/plugins/${seed.plugin_dir}`,
  };
  if (existingIdx >= 0) {
    mockInstalledPlugins = mockInstalledPlugins.map((p, idx) =>
      idx === existingIdx ? nextEntry : p,
    );
  } else {
    mockInstalledPlugins = [nextEntry, ...mockInstalledPlugins];
  }
  mockDeckyState.service_active = true;
  return {
    plugin_name: seed.name,
    plugin_dir: seed.plugin_dir,
    version: seed.version,
    source_used: params.source || "gitcode",
    sha256_hex: seed.sha256,
    requires_root: seed.requires_root,
    restarted_decky: true,
    message: `已完成 SHA-256 校验并部署 ${seed.name} v${seed.version}，已自动重启 Decky Loader`,
  };
}

export async function installLocalPluginZip(params: {
  zipPath: string;
}): Promise<PluginInstallResult> {
  if (isTauriRuntime()) {
    return invoke<PluginInstallResult>("install_local_plugin_zip", {
      zipPath: params.zipPath,
    });
  }
  await delay(300);
  const raw = params.zipPath.trim();
  if (!raw || !raw.toLowerCase().endsWith(".zip")) {
    throw new Error("请输入有效的本地 .zip 插件压缩包路径（例如 ~/Downloads/SimpleDeckyTDP.zip）");
  }
  const baseName = raw.split(/[\\/]/).pop() || "CustomPlugin.zip";
  const dirName = baseName
    .replace(/\.zip$/i, "")
    .replace(/[-_]?v?\d+(\.\d+)*$/i, "")
    .trim() || "LocalPlugin";
  const isTdp = dirName.toLowerCase().includes("tdp");
  const isMako = dirName.toLowerCase().includes("mako");

  const nextEntry: InstalledDeckyPlugin = {
    dir_name: dirName,
    name: dirName,
    author: isTdp ? "aarron-lee" : isMako ? "社区作者" : "本地导入",
    version: "1.0.0",
    description: isTdp
      ? "本地离线导入的 TDP 功耗墙与电池性能控制插件"
      : isMako
        ? "本地离线导入的游戏模式第三方工具插件"
        : `从本地压缩包 ${baseName} 校验解压导入的 Decky 插件`,
    enabled: true,
    requires_root: isTdp,
    flags: isTdp ? ["root"] : [],
    size_bytes: 1_820_000,
    settings_bytes: 0,
    path: `/home/deck/homebrew/plugins/${dirName}`,
  };

  const existingIdx = mockInstalledPlugins.findIndex(
    (p) => p.dir_name.toLowerCase() === dirName.toLowerCase(),
  );
  if (existingIdx >= 0) {
    mockInstalledPlugins = mockInstalledPlugins.map((p, idx) =>
      idx === existingIdx ? nextEntry : p,
    );
  } else {
    mockInstalledPlugins = [nextEntry, ...mockInstalledPlugins];
  }
  mockDeckyState.service_active = true;

  return {
    plugin_name: nextEntry.name,
    plugin_dir: nextEntry.dir_name,
    version: nextEntry.version,
    source_used: "local_zip",
    sha256_hex: null,
    requires_root: nextEntry.requires_root,
    restarted_decky: true,
    message: `已通过 Zip-Slip 安全预检并导入本地插件 ${nextEntry.name}，已自动重启 Decky Loader`,
  };
}

export async function toggleDeckyPlugin(params: {
  dirName: string;
  enable: boolean;
}): Promise<InstalledDeckyPlugin> {
  if (isTauriRuntime()) {
    return invoke<InstalledDeckyPlugin>("toggle_decky_plugin", {
      dirName: params.dirName,
      enable: params.enable,
    });
  }
  await delay(180);
  let updated: InstalledDeckyPlugin | null = null;
  mockInstalledPlugins = mockInstalledPlugins.map((p) => {
    if (p.dir_name === params.dirName) {
      updated = {
        ...p,
        enabled: params.enable,
        path: params.enable
          ? `/home/deck/homebrew/plugins/${p.dir_name}`
          : `/home/deck/homebrew/plugins_disabled/${p.dir_name}`,
      };
      return updated;
    }
    return p;
  });
  if (!updated) {
    throw new Error(`未找到已安装插件目录：${params.dirName}`);
  }
  return updated;
}

export async function uninstallDeckyPlugin(params: {
  dirName: string;
  removeSettings: boolean;
}): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("uninstall_decky_plugin", {
      dirName: params.dirName,
      removeSettings: params.removeSettings,
    });
  }
  await delay(200);
  mockInstalledPlugins = mockInstalledPlugins.filter((p) => p.dir_name !== params.dirName);
  return true;
}

export async function backupDeckySettings(): Promise<DeckyBackupResult> {
  if (isTauriRuntime()) return invoke<DeckyBackupResult>("backup_decky_settings");
  await delay(240);
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const filename = `LinDeck-Decky配置备份-${stamp}.zip`;
  const totalSettingsBytes = mockInstalledPlugins.reduce(
    (acc, p) => acc + Math.max(p.settings_bytes, 24_000),
    0,
  );
  return {
    output_path: `/home/deck/Downloads/${filename}`,
    filename,
    size_bytes: Math.max(128_000, Math.round(totalSettingsBytes * 0.65)),
    plugin_count: mockInstalledPlugins.length,
  };
}

export async function deployLsfgVkV2(): Promise<LsfgDeployResult> {
  if (isTauriRuntime()) return invoke<LsfgDeployResult>("deploy_lsfg_vk_v2");
  await delay(320);
  const lsfgPlugin = mockInstalledPlugins.find(
    (p) =>
      (p.dir_name.toLowerCase().includes("lsfg") || p.name.toLowerCase().includes("lsfg")) &&
      p.enabled,
  );
  if (!lsfgPlugin) {
    throw new Error("未检测到已启用的 Decky LSFG-VK 插件，请先在热门插件商店一键安装");
  }
  const cleaned = [...mockLsfgV2State.legacy_v1_leftovers];
  mockLsfgV2State.legacy_v1_leftovers = [];
  mockLsfgV2State.lsfg_vk_layer_found = true;
  mockLsfgV2State.lsfg_vk_config_found = true;

  const tarPath = `/home/deck/homebrew/plugins/${lsfgPlugin.dir_name}/bin/lsfg-vk-2.0.0.tar.xz`;
  const configPath = "/home/deck/.config/lsfg-vk/conf.toml";
  return {
    extracted_from: tarPath,
    cleaned_legacy_items: cleaned,
    config_path: configPath,
    dll_configured: mockLsfgV2State.lsfg_vk_dll_path,
    message:
      cleaned.length > 0
        ? `已清理 ${cleaned.length} 项旧版 v1 残留，离线解压部署 lsfg-vk v2.0 底层并写入 conf.toml（零密码）`
        : "已离线解压部署 lsfg-vk v2.0 底层并写入 conf.toml（零密码）",
  };
}
