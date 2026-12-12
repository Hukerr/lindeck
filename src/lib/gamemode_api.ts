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
  lossless_dll_found: boolean;
  lossless_dll_path: string | null;
  lsfg_vk_layer_found: boolean;
  lsfg_vk_config_found: boolean;
  lsfg_wrapper_found: boolean;
  decky_lsfg_vk_installed: boolean;
  decky_framegen_installed: boolean;
  launch_option_lsfg: string;
  launch_option_framegen: string;
  summary: string;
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
}

export type DeckyServiceAction = "restart" | "stop" | "start";

export interface DeckyServiceResult {
  action: DeckyServiceAction | string;
  service_active: boolean;
  service_enabled: boolean;
  message: string;
}

export type PluginCategory = "framegen" | "appearance" | "performance" | "utility";

export interface CatalogPluginItem {
  id: string;
  plugin_dir: string;
  name: string;
  zh_name: string;
  category: PluginCategory | string;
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
  {
    id: "decky-framegen",
    plugin_dir: "Decky-Framegen",
    name: "Decky-Framegen",
    zh_name: "Decky-Framegen 插帧 (OptiScaler)",
    category: "framegen",
    summary: "无需购买小黄鸭，通过 OptiScaler 将游戏 DLSS 转为 FSR 3/4 与 XeSS 插帧及超分",
    description:
      "自动部署 OptiScaler / fgmod 到 ~/fgmod，支持在游戏属性添加 ~/fgmod/fgmod %command% 后为支持 DLSS 的 DX12 游戏开启 FSR 3.1/4 或 XeSS 插帧与超分辨率。",
    author: "xXJSONDeruloXx",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/xXJSONDeruloXx/Decky-Framegen",
    version: "0.11.0",
    size_bytes: 18_420_000,
    requires_root: false,
    sha256: "a1b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef0",
  },
  {
    id: "decky-lsfg-vk",
    plugin_dir: "decky-lsfg-vk",
    name: "Decky LSFG-VK",
    zh_name: "小黄鸭补帧面板 (LSFG-VK)",
    category: "framegen",
    summary: "Lossless Scaling (lsfg-vk) 游戏模式 2X/3X 插帧控制面板（需配合 Steam 正版 Lossless Scaling）",
    description:
      "为开源 lsfg-vk Vulkan 补帧层提供游戏模式快捷菜单 (...) 控制面板，支持实时调节 2X/3X 倍率、流式倍率与性能模式。",
    author: "xXJSONDeruloXx",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/xXJSONDeruloXx/decky-lsfg-vk",
    version: "0.9.4",
    size_bytes: 1_940_000,
    requires_root: false,
    sha256: "b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a",
  },
  {
    id: "steamgriddb",
    plugin_dir: "SteamGridDB",
    name: "SteamGridDB",
    zh_name: "SteamGridDB 封面美化",
    category: "appearance",
    summary: "一键更换游戏库封面、背景横幅、Logo 与图标",
    description:
      "在游戏模式中直接接入 SteamGridDB 社区图库，为 Steam 游戏与非 Steam 游戏快速替换高清竖版封面、胶囊图与 Hero 横幅。",
    author: "SteamGridDB",
    license: "GPL-3.0-or-later",
    upstream_url: "https://github.com/SteamGridDB/decky-steamgriddb",
    version: "1.6.1",
    size_bytes: 2_680_000,
    requires_root: false,
    sha256: "c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b",
  },
  {
    id: "css-loader",
    plugin_dir: "CSS Loader",
    name: "CSS Loader",
    zh_name: "CSS Loader 界面主题",
    category: "appearance",
    summary: "海量游戏模式 UI 主题、圆角布局与状态栏样式美化",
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
    id: "protondb-badges",
    plugin_dir: "ProtonDB Badges",
    name: "ProtonDB Badges",
    zh_name: "ProtonDB 兼容性徽章",
    category: "appearance",
    summary: "在游戏详情页直接显示白金/黄金兼容评级与社区调优建议",
    description:
      "自动在游戏模式详情页叠加 ProtonDB 兼容等级徽章，点按即可快速查阅社区实测的 Proton 版本与启动项建议。",
    author: "OMGDuke",
    license: "GPL-3.0",
    upstream_url: "https://github.com/OMGDuke/protondb-decky",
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
    category: "appearance",
    summary: "直接在游戏详情页显示主线/全收集平均通关时长",
    description:
      "在游戏库详情页展示 HowLongToBeat 统计的主线流程、主线+支线与全成就预计耗时，轻松安排游玩计划。",
    author: "hulkrelax",
    license: "MIT",
    upstream_url: "https://github.com/hulkrelax/hltb-for-deck",
    version: "1.4.2",
    size_bytes: 690_000,
    requires_root: false,
    sha256: "f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e",
  },
  {
    id: "animation-changer",
    plugin_dir: "Animation Changer",
    name: "Animation Changer",
    zh_name: "开机动画切换",
    category: "appearance",
    summary: "自由更换 Steam Deck 开机动画与休眠唤醒动画",
    description:
      "浏览与管理社区精选启动视频，支持自定义随机轮换开机、待机唤醒与游戏模式切换过场动画。",
    author: "TheLogicMaster",
    license: "GPL-3.0",
    upstream_url: "https://github.com/TheLogicMaster/SDH-AnimationChanger",
    version: "1.4.0",
    size_bytes: 1_240_000,
    requires_root: false,
    sha256: "0718293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f",
  },
  {
    id: "powertools",
    plugin_dir: "PowerTools",
    name: "PowerTools",
    zh_name: "PowerTools 性能调校",
    category: "performance",
    summary: "深度调节 CPU 核心开关、SMT 超线程、频率上限与电池充电限制",
    description:
      "针对模拟器与吃单核游戏提供细粒度硬件调校，支持按游戏独立保存 SMT 开关、GPU 频率区间与充电上限策略。",
    author: "NGnius",
    license: "GPL-3.0",
    upstream_url: "https://github.com/NGnius/PowerTools",
    version: "1.4.4",
    size_bytes: 5_460_000,
    requires_root: true,
    sha256: "18293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f70",
  },
  {
    id: "wine-cellar",
    plugin_dir: "Wine Cellar",
    name: "Wine Cellar",
    zh_name: "Wine Cellar 兼容层",
    category: "performance",
    summary: "在游戏模式快捷管理与切换 Proton-GE 等兼容层版本",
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
  {
    id: "storage-cleaner",
    plugin_dir: "Storage Cleaner",
    name: "Storage Cleaner",
    zh_name: "Storage Cleaner 清理",
    category: "performance",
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
    id: "bluetooth",
    plugin_dir: "Bluetooth",
    name: "Bluetooth",
    zh_name: "蓝牙快切面板",
    category: "utility",
    summary: "按 ... 键极速连接、断开和切换蓝牙耳机与无线手柄",
    description:
      "无需退出游戏进入系统设置层层翻找，在右侧快捷菜单中一键重连蓝牙耳机、手柄并显示设备电量。",
    author: "Outpox",
    license: "MIT",
    upstream_url: "https://github.com/Outpox/Bluetooth",
    version: "2.3.1",
    size_bytes: 940_000,
    requires_root: false,
    sha256: "4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f708192a3",
  },
  {
    id: "pause-games",
    plugin_dir: "Pause Games",
    name: "Pause Games",
    zh_name: "Pause Games 游戏暂停",
    category: "utility",
    summary: "一键冻结/恢复运行中的游戏进程，切后台省电防掉帧",
    description:
      "通过 SIGSTOP/SIGCONT 挂起前台或后台游戏进程，多开切换或临时查攻略时显著降低功耗与风扇噪声。",
    author: "popsUlfr",
    license: "GPL-3.0",
    upstream_url: "https://github.com/popsUlfr/SDH-PauseGames",
    version: "1.2.3",
    size_bytes: 1_120_000,
    requires_root: true,
    sha256: "5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f708192a3b4",
  },
  {
    id: "magicblack",
    plugin_dir: "MagicBlack",
    name: "MagicBlack",
    zh_name: "MagicBlack OLED 息屏",
    category: "utility",
    summary: "一键纯黑屏幕挂机下载游戏，保护 OLED 面板并省电",
    description:
      "挂机下载大型 3A 游戏时一键将屏幕置为纯黑，OLED 机型像素完全关闭以防烧屏并大幅降低待机耗电。",
    author: "V10lator",
    license: "MIT",
    upstream_url: "https://github.com/V10lator/MagicBlack",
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
};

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
    dir_name: "Decky-Framegen",
    name: "Decky-Framegen",
    author: "xXJSONDeruloXx",
    version: "0.10.4",
    description: "通过 OptiScaler 将游戏 DLSS 转为 FSR 3/4 与 XeSS 插帧及超分",
    enabled: true,
    requires_root: false,
    flags: [],
    size_bytes: 17_950_000,
    settings_bytes: 128_000,
    path: "/home/deck/homebrew/plugins/Decky-Framegen",
  },
];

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
  const hasFramegen = mockInstalledPlugins.some(
    (p) => p.dir_name.toLowerCase() === "decky-framegen" && p.enabled,
  );
  const hasLsfgPlugin = mockInstalledPlugins.some(
    (p) => p.dir_name.toLowerCase() === "decky-lsfg-vk" && p.enabled,
  );
  const summary =
    hasFramegen && hasLsfgPlugin
      ? "OptiScaler (Decky-Framegen) 与小黄鸭 LSFG-VK 双路线均已就绪"
      : hasFramegen
        ? "已检测到正版 Lossless.dll 与 Decky-Framegen；可在商店安装小黄鸭 LSFG-VK 控制面板"
        : "已检测到本机正版 Lossless Scaling (993090)，可从商店一键部署插帧插件";

  return {
    lossless_scaling_installed: true,
    lossless_scaling_path: "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling",
    lossless_dll_found: true,
    lossless_dll_path: "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/Lossless.dll",
    lsfg_vk_layer_found: true,
    lsfg_vk_config_found: true,
    lsfg_wrapper_found: true,
    decky_lsfg_vk_installed: hasLsfgPlugin,
    decky_framegen_installed: hasFramegen,
    launch_option_lsfg: "~/lsfg %command%",
    launch_option_framegen: "~/fgmod/fgmod %command%",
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
    ...mockDeckyState,
    installed_plugins: mockInstalledPlugins.map((p) => ({ ...p, flags: [...p.flags] })),
    framegen: buildMockFramegenStatus(),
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
