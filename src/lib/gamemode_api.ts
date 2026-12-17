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

export type PluginI18nStatus =
  | "lindeck_patched"
  | "pack_upgradable"
  | "needs_repatch"
  | "native_zh"
  | "steam_tokens"
  | "patch_available"
  | "english_only";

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
  i18n_status?: PluginI18nStatus | string;
  i18n_label?: string;
  i18n_patched_entries?: number;
  i18n_pack_id?: string | null;
  i18n_can_apply?: boolean;
  i18n_can_restore?: boolean;
  i18n_needs_repatch?: boolean;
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

export interface I18nPacksMeta {
  file_name: string;
  sha256: string;
  size_bytes: number;
  pack_count: number;
  download_url_gitcode: string;
  download_url_github: string;
}

export interface DeckyLoaderReleaseInfo {
  version: string;
  published_at: string;
  asset_name: string;
  sha256: string;
  size_bytes: number;
  source_url: string;
  steam_beta_note: string;
  download_url_gitcode: string;
  download_url_github: string;
}

export interface DeckyLoaderMirrors {
  license: string;
  upstream_url: string;
  stable: DeckyLoaderReleaseInfo | null;
  prerelease: DeckyLoaderReleaseInfo | null;
}

export interface CatalogPluginItem {
  id: string;
  plugin_dir: string;
  name: string;
  zh_name: string;
  aliases?: string[];
  downloads?: number;
  shard_tag?: string;
  i18n_status?: string;
  i18n_entry_count?: number;
  is_first_party?: boolean;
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
  i18n_packs?: I18nPacksMeta | null;
  decky_loader?: DeckyLoaderMirrors | null;
}

export interface PluginInstallResult {
  plugin_name: string;
  plugin_dir: string;
  version: string;
  source_used: string;
  sha256_hex: string | null;
  requires_root: boolean;
  restarted_decky: boolean;
  localized?: boolean;
  i18n_status?: string;
  i18n_entries?: number;
  message: string;
}

export interface DeckyActionResult {
  ok: boolean;
  dir_name: string;
  restarted_decky: boolean;
  message: string;
}

export interface PluginI18nItemOutcome {
  dir_name: string;
  name: string;
  status:
    | "patched"
    | "skipped_native_zh"
    | "skipped_already_patched"
    | "skipped_no_pack"
    | "error"
    | string;
  matched_entries: number;
  pack_id: string | null;
  message: string;
}

export interface BatchI18nResult {
  total: number;
  patched_count: number;
  skipped_count: number;
  failed_count: number;
  restarted_decky: boolean;
  items: PluginI18nItemOutcome[];
  message: string;
}

export interface DeckyCulpritPlugin {
  dir_name: string;
  name: string;
  source: "journalctl" | "plugin_log" | "webhelper" | "loader_disabled" | string;
  reason: string;
  sample_line: string;
}

export interface DeckyRecoveryReport {
  checked_at: string;
  icon_action: "blocked" | "ports" | "stable" | "repair" | "cef" | "safe_mode" | "restore" | "verify";
  icon_hint: string;
  retained_plugin_count: number;
  settings_present: boolean;
  backend_listening: boolean | null;
  loader_binary_valid: boolean;
  overall_status: "healthy" | "degraded" | "broken" | "not_installed" | string;
  headline: string;
  unit_exists: boolean;
  unit_enabled: boolean;
  unit_active: boolean;
  unit_masked: boolean;
  legacy_user_unit_exists: boolean;
  cef_enabled: boolean;
  loader_binary_exists: boolean;
  loader_binary_root_owned: boolean;
  installed_loader_version: string | null;
  loader_branch: "stable" | "prerelease" | "testing" | string | null;
  mirrored_stable_version: string | null;
  mirrored_prerelease_version: string | null;
  loader_update_available: boolean;
  steamos_channel: string | null;
  steam_beta_channel: string | null;
  atomic_keep_exists: boolean;
  permissions_ok: boolean;
  permission_issues: string[];
  port_8080_conflict: string | null;
  port_1337_conflict: string | null;
  crash_loop_detected: boolean;
  safe_mode_active: boolean;
  safe_mode_saved_count: number;
  loader_disabled_plugins: string[];
  outdated_plugins_count: number;
  outdated_plugin_ids: string[];
  culprit_plugins: DeckyCulpritPlugin[];
  checks: SteamCheckItem[];
  recommended_actions: string[];
  decky_loader_mirrors: DeckyLoaderMirrors | null;
}

export interface DeckyRecoveryActionResult {
  ok: boolean;
  backup_path: string | null;
  backend_listening: boolean | null;
  action: string;
  channel: string | null;
  version: string | null;
  source_used: string | null;
  sha256_hex: string | null;
  service_active: boolean;
  service_enabled: boolean;
  atomic_keep_written: boolean;
  cef_enabled: boolean;
  message: string;
}

export interface DeckyDiagnostics {
  webpack_failure: boolean;
  module_ui: boolean;
  menu_ready: boolean;
  failing_plugins: string[];
  isolated_plugins: string[];
  backup: string | null;
  note: string;
}

// Decky tags use both plain releases and tags such as v4.0.0-pre2.
// Do not compare these with the loose catalog comparator that ignores suffixes.
function parseDeckyVersion(version: string | null | undefined) {
  const match = /^v?(\d+)\.(\d+)\.(\d+)(?:-([\da-z][\da-z.-]*))?(?:\+[\da-z.-]+)?$/i.exec(version?.trim() ?? "");
  if (!match) return null;
  const numbers = match.slice(1, 4).map(Number);
  if (!numbers.every(Number.isSafeInteger)) return null;
  return { numbers, suffix: match[4]?.toLowerCase() ?? "" };
}

export function deckySupportsModules(version: string | null | undefined): boolean {
  const parsed = parseDeckyVersion(version);
  if (!parsed) return false;
  const [major, minor, patch] = parsed.numbers;
  return major > 4 || (major === 4 && (minor > 0 || patch > 0 || !parsed.suffix));
}

export function deckyInstallWarning(
  channel: "stable" | "prerelease",
  target: string | null | undefined,
  installed: string | null | undefined,
  requireModules: boolean,
): string {
  const remote = parseDeckyVersion(target);
  if (!remote) return "暂无法核实镜像版本，请联网检查更新。";
  if (channel === "stable" && remote.suffix) return "正式版镜像返回了测试版，已停止安装。";
  if (channel === "prerelease" && !remote.suffix) return "测试版镜像与所选频道不匹配，已停止安装。";
  if (requireModules && !deckySupportsModules(target)) {
    return channel === "stable"
      ? "镜像尚未同步 Decky 4.0.0 或更高正式版，请稍后联网检查更新。"
      : "此测试版早于 4.0.0 正式版，与 Steam 新模块界面不兼容。";
  }
  const local = parseDeckyVersion(installed);
  if (local) {
    const diff = remote.numbers.map((n, i) => n - local.numbers[i]).find((n) => n !== 0);
    const older = diff != null
      ? diff < 0
      : remote.suffix !== "" && (!local.suffix || remote.suffix.localeCompare(local.suffix, "en", { numeric: true }) < 0);
    if (older) return `镜像 ${target} 早于本机 ${installed}，已阻止降级。`;
  }
  return "";
}

export interface BatchPluginUpdateItem {
  plugin_id: string;
  plugin_name: string;
  plugin_dir: string;
  from_version: string | null;
  to_version: string;
  ok: boolean;
  localized: boolean;
  message: string;
}

export interface BatchPluginUpdateResult {
  total: number;
  updated_count: number;
  failed_count: number;
  localized_count: number;
  restarted_decky: boolean;
  items: BatchPluginUpdateItem[];
  message: string;
}

export interface DeckySafeModeResult {
  safe_mode_active: boolean;
  affected_dirs: string[];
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
  aliases: string[];
  downloads: number;
  shard_tag: string;
  i18n_status: PluginI18nStatus;
  i18n_entry_count: number;
  is_first_party?: boolean;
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

const MOCK_DECKY_LOADER_MIRRORS: DeckyLoaderMirrors = {
  license: "GPL-2.0",
  upstream_url: "https://github.com/SteamDeckHomebrew/decky-loader",
  stable: {
    version: "v4.0.0",
    published_at: "2026-11-28T08:30:00Z",
    asset_name: "PluginLoader-stable",
    sha256: "9b2f5a8c4e1d0f7b3a6c9e2d5f8a1b4c7d0e3f6a9b2c5d8e1f4a7b0c3d6e9f2a",
    size_bytes: 18_420_000,
    source_url: "https://github.com/SteamDeckHomebrew/decky-loader/releases/tag/v4.0.0",
    steam_beta_note: "支持 Steam 新模块界面的正式版",
    download_url_gitcode:
      "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/PluginLoader-stable",
    download_url_github:
      "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/PluginLoader-stable",
  },
  prerelease: {
    version: "v3.4.0-pre3",
    published_at: "2026-12-10T14:20:00Z",
    asset_name: "PluginLoader-prerelease",
    sha256: "4e7b0c3d6e9f2a5b8c1d4e7f0a3b6c9d2e5f8a1b4c7d0e3f6a9b2c5d8e1f4a7b",
    size_bytes: 18_790_000,
    source_url: "https://github.com/SteamDeckHomebrew/decky-loader/releases/tag/v3.4.0-pre3",
    steam_beta_note: "适配最新 Steam Beta / 刚更新客户端界面变动，急救专用",
    download_url_gitcode:
      "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/PluginLoader-prerelease",
    download_url_github:
      "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/PluginLoader-prerelease",
  },
};

const MOCK_I18N_PACKS_META: I18nPacksMeta = {
  file_name: "i18n-packs.json",
  sha256: "3d6e9f2a5b8c1d4e7f0a3b6c9d2e5f8a1b4c7d0e3f6a9b2c5d8e1f4a7b0c3d6e",
  size_bytes: 142_600,
  pack_count: 30,
  download_url_gitcode:
    "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/i18n-packs.json",
  download_url_github:
    "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/i18n-packs.json",
};

const MOCK_CATALOG_SEEDS: MockCatalogSeed[] = [
  // ---- First-Party Official Plugin ----
  {
    id: "lindeck-companion",
    plugin_dir: "LinDeck Companion",
    name: "LinDeck Companion",
    zh_name: "LinDeck 助手 · Wi-Fi 与模组快切",
    aliases: ["LinDeck", "WiFi", "Wi-Fi", "卡登录", "模组", "Mod", "模组开关", "官方助手"],
    downloads: 128_400,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
    is_first_party: true,
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "LinDeck 官方自研游戏模式伴侣插件，纯本地运行，原生简体中文",
    summary: "在游戏模式按 ... 一键开关直连 Wi-Fi 优化（防卡登录）与已装游戏 Mod 开关，免切桌面",
    description:
      "LinDeck 官方自研伴侣插件，与桌面端「模组管理」和「卡登录急救」共享同一份配置注册表，支持在游戏模式右侧快捷菜单一键切换 Wi-Fi IPv4 干净 DNS 策略、查看与启停各游戏已装 Mod。",
    author: "LinDeck Team",
    license: "MIT",
    upstream_url: "https://github.com/Hukerr/lindeck",
    version: "0.8.0",
    size_bytes: 640_000,
    requires_root: false,
    sha256: "a1b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef0",
  },

  // ---- gameplay: 玩法与补帧 ----
  {
    id: "decky-lsfg-vk",
    plugin_dir: "Decky LSFG-VK",
    name: "Decky LSFG-VK",
    zh_name: "小黄鸭补帧面板 (LSFG-VK v2.0)",
    aliases: ["小黄鸭", "LSFG", "补帧", "插帧", "Lossless Scaling", "帧生成"],
    downloads: 254_600,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 28,
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "纯本地运行，内置 lsfg-vk 2.0.0 底层并配合本机 Steam 正版 Lossless Scaling 离线使用",
    summary: "小黄鸭 v2.0 游戏模式 2X/3X 补帧控制面板，支持 ... 菜单分游戏免启动项一键开关",
    description:
      "为开源 lsfg-vk v2.0 Vulkan 补帧层提供游戏模式快捷菜单 (...) 控制面板，自动读取本机正版 Lossless Scaling (lsfg-vk 测试分支) 的 lsfg-vk.dll，支持实时调节 2X/3X 倍率、流式缩放与性能模式。",
    author: "xXJSONDeruloXx",
    license: "BSD-3-Clause",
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
    aliases: ["风灵月影", "修改器", "金手指", "作弊", "Trainer"],
    downloads: 219_800,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    aliases: ["攻略", "游民星空", "查攻略", "图文攻略"],
    downloads: 86_200,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    aliases: ["翻译", "生肉翻译", "OCR", "DeepSeek", "截屏翻译"],
    downloads: 74_500,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    id: "junk-store",
    plugin_dir: "Junk-Store",
    name: "Junk-Store",
    zh_name: "Junk-Store Epic/GOG 游戏启动器",
    aliases: ["Epic", "GOG", "非Steam", "商城", "第三方平台"],
    downloads: 215_300,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 31,
    category: "gameplay",
    cn_network_tier: "overseas",
    cn_network_note: "安装包已国内镜像直连安装；登录下载 Epic / GOG 账号游戏库需外网",
    summary: "在游戏模式无缝浏览、安装和启动 Epic Games 与 GOG 游戏库",
    description:
      "免切桌面配置 Heroic，直接在 Steam Deck 游戏模式中完成 Epic / GOG 游戏下载安装并生成快捷启动项。",
    author: "JunkStore",
    license: "GPL-3.0",
    upstream_url: "https://github.com/ebenbruyns/junkstore",
    version: "1.1.8",
    size_bytes: 4_120_000,
    requires_root: false,
    sha256: "ab12cd34ef560192837465ab12cd34ef560192837465ab12cd34ef5601928374",
  },
  {
    id: "decky-cloud-save",
    plugin_dir: "Decky Cloud Save",
    name: "Decky Cloud Save",
    zh_name: "Decky Cloud Save 多网盘云存档",
    aliases: ["云存档", "rclone", "WebDAV", "坚果云", "OneDrive", "存档同步"],
    downloads: 146_800,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 27,
    category: "gameplay",
    cn_network_tier: "partial",
    cn_network_note: "配合坚果云 WebDAV / 局域网 NAS 国内直连；Google Drive / Dropbox 需外网",
    summary: "借助 rclone 自动把非 Steam 游戏与模拟器存档同步到 WebDAV 或主流云盘",
    description:
      "支持退出游戏时自动触发云端备份与双向同步，可对接坚果云 WebDAV、NAS、OneDrive 等多种存储后端。",
    author: "GedasFX",
    license: "GPL-3.0",
    upstream_url: "https://github.com/GedasFX/decky-cloud-save",
    version: "1.5.2",
    size_bytes: 2_040_000,
    requires_root: false,
    sha256: "bc23de45fa671203948576bc23de45fa671203948576bc23de45fa6712039485",
  },
  {
    id: "deck-settings",
    plugin_dir: "Deck Settings",
    name: "Deck Settings",
    zh_name: "Deck Settings 画质参数预设库",
    aliases: ["画质预设", "最佳设置", "帧率推荐", "ShareDeck", "画面设置"],
    downloads: 132_400,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 22,
    category: "gameplay",
    cn_network_tier: "partial",
    cn_network_note: "查看本地缓存预设离线可用；在线检索最新玩家画质报告需海外社区接口",
    summary: "按游戏查看社区实测最佳画质、TDP 功耗与锁帧参数推荐，少走调参弯路",
    description:
      "聚合 SteamDeckHQ 与 ShareDeck 社区实测报告，直接按当前打开的游戏展示 40/60 FPS 黄金画质与功耗建议。",
    author: "SteamDeckHQ",
    license: "GPL-3.0",
    upstream_url: "https://github.com/SteamDeckHQ/deck-settings",
    version: "1.3.0",
    size_bytes: 1_190_000,
    requires_root: false,
    sha256: "cd34ef56ab782314059687cd34ef56ab782314059687cd34ef56ab7823140596",
  },
  {
    id: "emudecky",
    plugin_dir: "EmuDecky",
    name: "EmuDecky",
    zh_name: "EmuDecky 模拟器快捷助手",
    aliases: ["模拟器", "EmuDeck", "RetroArch", "快捷键", "热键", "Switch", "PS2"],
    downloads: 164_900,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "english_only",
    i18n_entry_count: 0,
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "纯本地控制本机 EmuDeck 模拟器配置与热键速查表，完全离线可用",
    summary: "在游戏模式快速查阅各模拟器组合快捷键、切换 EmuDeck 滤镜与云存档状态",
    description:
      "专为 EmuDeck 用户打造的侧边栏伴侣，支持一键查阅 RetroArch/Dolphin/PCSX2/Cemu 组合热键并调整全局设置。",
    author: "EmuDeck",
    license: "GPL-3.0",
    upstream_url: "https://github.com/EmuDeck/EmuDecky",
    version: "1.0.9",
    size_bytes: 1_420_000,
    requires_root: false,
    sha256: "de45fa67bc893425160798de45fa67bc893425160798de45fa67bc8934251607",
  },
  {
    id: "playtime",
    plugin_dir: "PlayTime",
    name: "PlayTime",
    zh_name: "PlayTime 全游戏时长统计",
    aliases: ["时长统计", "游玩记录", "非Steam时长", "离线时长"],
    downloads: 178_400,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 25,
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
    aliases: ["存档同步", "坚果云", "WebDAV", "Alist"],
    downloads: 94_300,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 22,
    category: "gameplay",
    cn_network_tier: "direct",
    cn_network_note: "配置坚果云 WebDAV 或局域网 NAS 即可国内直连同步非 Steam 存档",
    summary: "为非 Steam 游戏与模拟器存档自动同步至坚果云 WebDAV 或 NAS",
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
    aliases: ["暂停游戏", "冻结进程", "后台挂机", "省电"],
    downloads: 186_200,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 16,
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
    id: "free-loader",
    plugin_dir: "Free Loader",
    name: "Free Loader",
    zh_name: "Free Loader 喜加一限免提醒",
    aliases: ["喜加一", "免费游戏", "Epic限免", "Steam限免", "白嫖"],
    downloads: 142_300,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 18,
    category: "gameplay",
    cn_network_tier: "overseas",
    cn_network_note: "安装包国内镜像直连下载；实时拉取 Epic/Steam 限免榜单需外网",
    summary: "在游戏模式集中提醒 Steam、Epic、GOG 与 Prime Gaming 当前免费喜加一游戏",
    description:
      "自动汇总多平台本周限时免费游戏并展示截止倒计时，不错过任何一款喜加一。",
    author: "TheLogicMaster",
    license: "BSD-3-Clause",
    upstream_url: "https://github.com/TheLogicMaster/SDH-FreeLoader",
    version: "1.2.4",
    size_bytes: 790_000,
    requires_root: false,
    sha256: "ef56ab78cd904536271809ef56ab78cd904536271809ef56ab78cd9045362718",
  },
  {
    id: "isthereanydeal",
    plugin_dir: "IsThereAnyDeal",
    name: "IsThereAnyDeal",
    zh_name: "IsThereAnyDeal 史低比价",
    aliases: ["史低", "比价", "打折", "ITAD", "价格", "促销"],
    downloads: 158_700,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 20,
    category: "gameplay",
    cn_network_tier: "overseas",
    cn_network_note: "安装包国内镜像直连安装；实时查询 IsThereAnyDeal 价格接口需外网",
    summary: "在 Steam 商店页直接显示当前游戏历史最低价与全平台正版 Key 折扣",
    description:
      "在游戏模式浏览商店时自动叠加史低价标签，一键比对 Steam、Humble、Fanatical、GOG 等正版渠道最低价。",
    author: "IsThereAnyDeal",
    license: "MIT",
    upstream_url: "https://github.com/IsThereAnyDeal/decky-plugin",
    version: "1.3.1",
    size_bytes: 910_000,
    requires_root: false,
    sha256: "fa67bc89de015647382910fa67bc89de015647382910fa67bc89de0156473829",
  },
  {
    id: "protondb-badges",
    plugin_dir: "ProtonDB Badges",
    name: "ProtonDB Badges",
    zh_name: "ProtonDB 兼容性徽章",
    aliases: ["兼容评分", "白金", "黄金", "ProtonDB"],
    downloads: 392_100,
    shard_tag: "plugins-catalog",
    i18n_status: "steam_tokens",
    i18n_entry_count: 0,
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
    aliases: ["通关时间", "流程时长", "HowLongToBeat"],
    downloads: 348_500,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 19,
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
    id: "css-loader",
    plugin_dir: "CSS Loader",
    name: "CSS Loader",
    zh_name: "CSS Loader 界面主题",
    aliases: ["主题", "美化", "CSS", "DeckThemes", "圆角", "UI美化"],
    downloads: 462_800,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 34,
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
    id: "steamgriddb",
    plugin_dir: "SteamGridDB",
    name: "SteamGridDB",
    zh_name: "SteamGridDB 封面美化",
    aliases: ["封面", "海报", "SGDB", "游戏封面", "横幅"],
    downloads: 418_900,
    shard_tag: "plugins-catalog",
    i18n_status: "steam_tokens",
    i18n_entry_count: 0,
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
  {
    id: "tabmaster",
    plugin_dir: "TabMaster",
    name: "TabMaster",
    zh_name: "TabMaster 游戏库标签整理",
    aliases: ["标签页", "游戏库整理", "分类", "合集"],
    downloads: 294_500,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 32,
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
    aliases: ["网易云", "QQ音乐", "听歌", "背景音乐", "歌词"],
    downloads: 112_700,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    id: "animation-changer",
    plugin_dir: "Animation Changer",
    name: "Animation Changer",
    zh_name: "开机动画切换",
    aliases: ["开机动画", "启动视频", "唤醒动画"],
    downloads: 326_400,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 23,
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

  // ---- performance: 性能与存储 ----
  {
    id: "wine-cellar",
    plugin_dir: "Wine Cellar",
    name: "Wine Cellar",
    zh_name: "Wine Cellar 红酒杯 · 兼容层管理",
    aliases: ["红酒杯", "酒窖", "GE-Proton", "Proton-GE", "Protontricks", "兼容层"],
    downloads: 184_200,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 26,
    category: "performance",
    cn_network_tier: "partial",
    cn_network_note: "本地切换与清理已装兼容层离线可用；在线下载新 GE-Proton 需访问 GitHub（安装插件本身国内直连）",
    summary: "「红酒杯」兼容层管理插件：在游戏模式一键管理、清理与更新 GE-Proton 版本",
    description:
      "社区俗称「红酒杯」，免切桌面即可查看已安装的 GE-Proton / Luxtorpeda 兼容层并清理冗余版本；如需桌面端图形化管理 Wine 前缀也可配合 Discover 商店的 Protontricks。",
    author: "FlashyReese",
    license: "MIT",
    upstream_url: "https://github.com/FlashyReese/decky-wine-cellar",
    version: "0.1.7",
    size_bytes: 1_510_000,
    requires_root: false,
    sha256: "293a4b5c6d7e8f90123456789abcdef0123456789abcdef01a2b3c4d5e6f7081",
  },
  {
    id: "powertools",
    plugin_dir: "PowerTools",
    name: "PowerTools",
    zh_name: "PowerTools 性能调校",
    aliases: ["性能调校", "CPU频率", "SMT", "超线程", "充电限制"],
    downloads: 389_400,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 36,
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
    id: "fantastic",
    plugin_dir: "Fantastic",
    name: "Fantastic",
    zh_name: "Fantastic 风扇曲线控制",
    aliases: ["风扇", "温控", "散热", "降噪", "转速曲线"],
    downloads: 274_100,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 19,
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地自定义风扇转速曲线，完全离线运行",
    summary: "可视化拖拽自定义温度-转速风扇曲线，有效压制满载发热或降低日常啸叫",
    description:
      "接管 SteamOS 默认风扇策略，允许在不同温度区间精确设定风扇转速百分比，并实时显示当前 APU 温度与 RPM。",
    author: "NGnius",
    license: "GPL-3.0",
    upstream_url: "https://github.com/NGnius/Fantastic",
    version: "0.4.3",
    size_bytes: 1_180_000,
    requires_root: true,
    sha256: "1029384756abcdef1029384756abcdef1029384756abcdef1029384756abcdef",
  },
  {
    id: "simple-decky-tdp",
    plugin_dir: "SimpleDeckyTDP",
    name: "SimpleDeckyTDP",
    zh_name: "SimpleDeckyTDP 分游戏功耗",
    aliases: ["TDP", "功耗墙", "睿频", "省电", "续航"],
    downloads: 204_800,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    id: "microsdeck",
    plugin_dir: "MicroSDeck",
    name: "MicroSDeck",
    zh_name: "MicroSDeck 多张内存卡库管理",
    aliases: ["SD卡", "TF卡", "microSD", "换卡", "内存卡", "多卡管理"],
    downloads: 108_400,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 24,
    category: "performance",
    cn_network_tier: "direct",
    cn_network_note: "纯本地记录各张 microSD 卡内已装游戏清单，完全离线可用",
    summary: "记录每张 microSD 内存卡里装了哪些游戏，换卡找游戏不再盲猜",
    description:
      "自动为每张插入的 microSD 卡建立标签与游戏索引，未插卡时也能在游戏库中一眼看出该游戏位于哪一张卡。",
    author: "cebbinghaus",
    license: "GPL-3.0",
    upstream_url: "https://github.com/cebbinghaus/MicroSDeck",
    version: "0.9.3",
    size_bytes: 1_260_000,
    requires_root: false,
    sha256: "2132435465768798a9bacbdcedfe0f102132435465768798a9bacbdcedfe0f10",
  },
  {
    id: "mangopeel",
    plugin_dir: "MangoPeel",
    name: "MangoPeel",
    zh_name: "MangoPeel 监控浮层美化",
    aliases: ["帧数监控", "MangoHud", "FPS浮层", "性能监视"],
    downloads: 162_500,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    aliases: ["抹布屏", "OLED", "绿屏", "暗部颗粒", "屏幕校准"],
    downloads: 91_400,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 18,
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
    aliases: ["着色器", "缓存清理", "Compatdata", "Shader"],
    downloads: 248_900,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 21,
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

  // ---- utility: 传文件与实用 ----
  {
    id: "decky-localsend",
    plugin_dir: "Decky Localsend",
    name: "Decky Localsend",
    zh_name: "Decky LocalSend 跨端快传",
    aliases: ["LocalSend", "隔空投送", "局域网互传", "传文件", "AirDrop"],
    downloads: 118_500,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "局域网 LocalSend 协议点对点传输，手机/电脑免代理直连秒传",
    summary: "在游戏模式一键启停 LocalSend 接收服务，手机和电脑直接投送 Mod、图片与安装包",
    description:
      "无需切回桌面打开 LocalSend 客户端，按 ... 即可控制接收目录与服务状态，全平台高速无损传文件。",
    author: "LocalSend Community",
    license: "MIT",
    upstream_url: "https://github.com/localsend/localsend",
    version: "1.1.0",
    size_bytes: 1_580_000,
    requires_root: false,
    sha256: "32435465768798a9bacbdcedfe0f102132435465768798a9bacbdcedfe0f1021",
  },
  {
    id: "controller-tools",
    plugin_dir: "Controller Tools",
    name: "Controller Tools",
    zh_name: "Controller Tools 外接手柄电量与管理",
    aliases: ["手柄", "电量", "DualSense", "PS5", "Xbox", "外接手柄"],
    downloads: 129_600,
    shard_tag: "plugins-catalog-s2",
    i18n_status: "patch_available",
    i18n_entry_count: 21,
    category: "utility",
    cn_network_tier: "direct",
    cn_network_note: "纯本地读取蓝牙/USB 外接手柄状态与电量，完全离线可用",
    summary: "直观显示 Xbox / PS5 / Switch Pro 外接手柄精准电量、灯条与省电休眠设置",
    description:
      "底座接电视游玩必备，在右侧快捷菜单中实时查看多只无线手柄电量并支持一键断开省电。",
    author: "BraxtonH",
    license: "MIT",
    upstream_url: "https://github.com/BraxtonH/ControllerTools",
    version: "1.2.0",
    size_bytes: 840_000,
    requires_root: false,
    sha256: "435465768798a9bacbdcedfe0f102132435465768798a9bacbdcedfe0f102132",
  },
  {
    id: "volume-mixer",
    plugin_dir: "Volume Mixer",
    name: "Volume Mixer",
    zh_name: "Volume Mixer 音量合成器",
    aliases: ["音量", "混音", "独立音量", "背景音乐音量"],
    downloads: 192_400,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 17,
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
    aliases: ["MTP", "USB传文件", "数据线", "拷贝文件"],
    downloads: 214_600,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 19,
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
    aliases: ["扫码传文件", "局域网互传", "剪贴板", "传压缩包"],
    downloads: 88_900,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
    aliases: ["串流", "Moonlight", "Sunshine", "Apollo", "远程游玩"],
    downloads: 236_100,
    shard_tag: "plugins-catalog",
    i18n_status: "patch_available",
    i18n_entry_count: 30,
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
    aliases: ["蓝牙", "耳机", "AirPods", "无线手柄"],
    downloads: 312_000,
    shard_tag: "plugins-catalog",
    i18n_status: "steam_tokens",
    i18n_entry_count: 0,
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
    aliases: ["熄屏", "黑屏下载", "防烧屏", "OLED"],
    downloads: 198_500,
    shard_tag: "plugins-catalog",
    i18n_status: "native_zh",
    i18n_entry_count: 0,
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
  unit_exists: true,
  unit_masked: false,
  legacy_user_unit_exists: false,
  loader_binary_root_owned: true,
  cef_enabled: true,
  homebrew_dir: "/home/deck/homebrew",
  plugins_dir_writable: false,
  user_password_set: true as boolean | null,
  port_8080_conflict: null as string | null,
  port_1337_conflict: null as string | null,
  passwordless_enabled: false,
  installed_loader_version: "v3.2.4",
  loader_branch: "stable" as "stable" | "prerelease",
  atomic_keep_exists: false,
  permissions_ok: true,
  permission_issues: [] as string[],
  crash_loop_detected: false,
  safe_mode_active: false,
  safe_mode_saved_dirs: [] as string[],
  culprit_plugins: [
    {
      dir_name: "CSS Loader",
      name: "CSS Loader",
      source: "webhelper",
      reason: "Steam 界面前端渲染崩溃（webhelper 日志指向此插件）",
      sample_line:
        "TypeError: Cannot read properties of undefined (reading 'themes') at 127.0.0.1:1337/plugins/CSS%20Loader/dist/index.js",
    },
  ] as DeckyCulpritPlugin[],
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
        "已开启免密管理（root 只读受限脚本 + SteamOS 更新自动保留），装卸/启停/汉化插件与重启 Decky 均不再弹密码框。",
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
    dir_name: "LinDeck Companion",
    name: "LinDeck Companion",
    author: "LinDeck Team",
    version: "0.8.0",
    description: "在游戏模式按 ... 一键开关直连 Wi-Fi 优化与各游戏已装 Mod，免切桌面",
    enabled: true,
    requires_root: false,
    flags: [],
    size_bytes: 640_000,
    settings_bytes: 28_000,
    path: "/home/deck/homebrew/plugins/LinDeck Companion",
    i18n_status: "native_zh",
    i18n_label: "原生中文",
    i18n_patched_entries: 0,
    i18n_pack_id: null,
    i18n_can_apply: false,
    i18n_can_restore: false,
    i18n_needs_repatch: false,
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
    i18n_status: "pack_upgradable",
    i18n_label: "词典可升级 (9→98 处)",
    i18n_patched_entries: 98,
    i18n_pack_id: "css-loader",
    i18n_can_apply: true,
    i18n_can_restore: true,
    i18n_needs_repatch: false,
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
    i18n_status: "needs_repatch",
    i18n_label: "插件已更新",
    i18n_patched_entries: 24,
    i18n_pack_id: "decky-lsfg-vk",
    i18n_can_apply: true,
    i18n_can_restore: true,
    i18n_needs_repatch: true,
  },
  {
    dir_name: "Wine Cellar",
    name: "Wine Cellar",
    author: "FlashyReese",
    version: "0.1.7",
    description: "红酒杯兼容层管理插件：在游戏模式一键管理、清理与更新 GE-Proton",
    enabled: true,
    requires_root: false,
    flags: [],
    size_bytes: 1_510_000,
    settings_bytes: 42_000,
    path: "/home/deck/homebrew/plugins/Wine Cellar",
    i18n_status: "patch_available",
    i18n_label: "可一键汉化",
    i18n_patched_entries: 0,
    i18n_pack_id: "wine-cellar",
    i18n_can_apply: true,
    i18n_can_restore: false,
    i18n_needs_repatch: false,
  },
  {
    dir_name: "PowerTools",
    name: "PowerTools",
    author: "NGnius",
    version: "1.4.2",
    description: "深度调节 CPU 核心开关、SMT 超线程、频率上限与电池充电限制",
    enabled: true,
    requires_root: true,
    flags: ["root"],
    size_bytes: 5_410_000,
    settings_bytes: 128_000,
    path: "/home/deck/homebrew/plugins/PowerTools",
    i18n_status: "patch_available",
    i18n_label: "可一键汉化",
    i18n_patched_entries: 0,
    i18n_pack_id: "powertools",
    i18n_can_apply: true,
    i18n_can_restore: false,
    i18n_needs_repatch: false,
  },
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
    i18n_status: "steam_tokens",
    i18n_label: "跟随 Steam 中文",
    i18n_patched_entries: 0,
    i18n_pack_id: null,
    i18n_can_apply: false,
    i18n_can_restore: false,
    i18n_needs_repatch: false,
  },
];

let mockLsfgV2State = {
  lossless_scaling_installed: true,
  lossless_scaling_path:
    "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling" as string | null,
  lossless_beta_key: "lsfg-vk" as string | null,
  lossless_beta_ready: true,
  lsfg_vk_dll_found: true,
  lsfg_vk_dll_path:
    "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/lsfg-vk.dll" as string | null,
  lossless_dll_found: true,
  lossless_dll_path:
    "/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/Lossless.dll" as string | null,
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
  const pa = a
    .replace(/^v/i, "")
    .split(/[-+]/)[0]
    .split(".")
    .map((n) => parseInt(n, 10) || 0);
  const pb = b
    .replace(/^v/i, "")
    .split(/[-+]/)[0]
    .split(".")
    .map((n) => parseInt(n, 10) || 0);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i++) {
    const da = pa[i] ?? 0;
    const db = pb[i] ?? 0;
    if (da !== db) return da - db;
  }
  return 0;
}

function resolveMockI18nFieldsForSeed(
  seed: MockCatalogSeed,
  autoLocalize: boolean,
): Pick<
  InstalledDeckyPlugin,
  | "i18n_status"
  | "i18n_label"
  | "i18n_patched_entries"
  | "i18n_pack_id"
  | "i18n_can_apply"
  | "i18n_can_restore"
  | "i18n_needs_repatch"
> {
  if (seed.i18n_status === "native_zh") {
    return {
      i18n_status: "native_zh",
      i18n_label: "原生中文",
      i18n_patched_entries: 0,
      i18n_pack_id: null,
      i18n_can_apply: false,
      i18n_can_restore: false,
      i18n_needs_repatch: false,
    };
  }
  if (seed.i18n_status === "steam_tokens") {
    return {
      i18n_status: "steam_tokens",
      i18n_label: "跟随 Steam 中文",
      i18n_patched_entries: 0,
      i18n_pack_id: null,
      i18n_can_apply: false,
      i18n_can_restore: false,
      i18n_needs_repatch: false,
    };
  }
  if (seed.i18n_status === "patch_available" && seed.i18n_entry_count > 0) {
    if (autoLocalize) {
      return {
        i18n_status: "lindeck_patched",
        i18n_label: "已汉化",
        i18n_patched_entries: seed.i18n_entry_count,
        i18n_pack_id: seed.id,
        i18n_can_apply: false,
        i18n_can_restore: true,
        i18n_needs_repatch: false,
      };
    }
    return {
      i18n_status: "patch_available",
      i18n_label: "可一键汉化",
      i18n_patched_entries: 0,
      i18n_pack_id: seed.id,
      i18n_can_apply: true,
      i18n_can_restore: false,
      i18n_needs_repatch: false,
    };
  }
  return {
    i18n_status: "english_only",
    i18n_label: "英文界面",
    i18n_patched_entries: 0,
    i18n_pack_id: null,
    i18n_can_apply: false,
    i18n_can_restore: false,
    i18n_needs_repatch: false,
  };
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
    recommended_actions.push(
      "点击「一键直连优化」关闭当前 Wi-Fi 的 IPv6 并切换 223.5.5.5 / 119.29.29.29",
    );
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
      aliases: [...seed.aliases],
      downloads: seed.downloads,
      shard_tag: seed.shard_tag,
      i18n_status: seed.i18n_status,
      i18n_entry_count: seed.i18n_entry_count,
      is_first_party: Boolean(seed.is_first_party),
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
      download_url_gitcode: `https://gitcode.com/alltogether/lindeck/releases/download/${seed.shard_tag}/${zip_name}`,
      download_url_github: `https://github.com/Hukerr/lindeck/releases/download/${seed.shard_tag}/${zip_name}`,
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
    catalog_updated_at: new Date(Date.now() - 3_600_000 * 4).toISOString(),
    notice: null,
    plugins,
    i18n_packs: { ...MOCK_I18N_PACKS_META },
    decky_loader: {
      ...MOCK_DECKY_LOADER_MIRRORS,
      stable: MOCK_DECKY_LOADER_MIRRORS.stable ? { ...MOCK_DECKY_LOADER_MIRRORS.stable } : null,
      prerelease: MOCK_DECKY_LOADER_MIRRORS.prerelease
        ? { ...MOCK_DECKY_LOADER_MIRRORS.prerelease }
        : null,
    },
  };
}

function buildMockRecoveryReport(): DeckyRecoveryReport {
  const catalog = buildMockCatalogReport();
  const outdatedIds = catalog.plugins
    .filter((p) => p.installed && p.update_available)
    .map((p) => p.id);

  const activeCulprits = mockDeckyState.culprit_plugins.filter((c) => {
    const inst = mockInstalledPlugins.find(
      (p) => p.dir_name.toLowerCase() === c.dir_name.toLowerCase(),
    );
    return !inst || inst.enabled;
  });

  const stableVer = MOCK_DECKY_LOADER_MIRRORS.stable?.version ?? "v3.3.2";
  const preVer = MOCK_DECKY_LOADER_MIRRORS.prerelease?.version ?? "v3.4.0-pre3";
  const targetVer = mockDeckyState.loader_branch === "prerelease" ? preVer : stableVer;
  const loaderUpdateAvailable =
    compareSemverLoose(targetVer, mockDeckyState.installed_loader_version) > 0;

  const checks: SteamCheckItem[] = [];
  const recommended_actions: string[] = [];

  // 1. plugin_loader.service
  if (!mockDeckyState.service_active || !mockDeckyState.unit_exists) {
    checks.push({
      id: "decky_service",
      title: "Decky 后台服务",
      status: "error",
      summary: "plugin_loader.service 当前未运行或系统更新后丢失",
      detail: "点击「一键修复服务与 CEF」可免下载秒级恢复服务，并保留所有已装插件与配置。",
    });
    recommended_actions.push("点击「一键修复服务与 CEF」恢复 plugin_loader.service");
  } else {
    checks.push({
      id: "decky_service",
      title: "Decky 后台服务",
      status: "ok",
      summary: "plugin_loader.service 正常运行且已开机自启",
      detail: "未检测到 8080 / 1337 端口冲突。",
    });
  }

  // 2. CEF marker
  if (mockDeckyState.cef_enabled) {
    checks.push({
      id: "decky_cef",
      title: "游戏模式注入开关 (CEF)",
      status: "ok",
      summary: "已开启 .cef-enable-remote-debugging",
      detail: "Steam 客户端已允许 Decky 在游戏模式右侧快捷菜单挂载插件入口。",
    });
  } else {
    checks.push({
      id: "decky_cef",
      title: "游戏模式注入开关 (CEF)",
      status: "error",
      summary: "缺少 .cef-enable-remote-debugging 标记（插件图标会消失）",
      detail: "点击「一键修复服务与 CEF」即可立即重建标记文件。",
    });
    recommended_actions.push("重建 Steam CEF 远程调试标记文件以恢复插件图标");
  }

  // 3. PluginLoader version vs mirror
  if (loaderUpdateAvailable) {
    checks.push({
      id: "decky_version",
      title: "Decky 核心版本与频道",
      status: "warn",
      summary: `当前版本 ${mockDeckyState.installed_loader_version}，国内镜像已有新版 ${targetVer}`,
      detail: `镜像正式版 ${stableVer} · 镜像抢先版 ${preVer}。Steam 更新后旧版 PluginLoader 易引发界面报错，建议无损升级。`,
    });
    recommended_actions.push("点击「国内镜像无损修复 Decky（正式版）」升级至最新镜像核心");
  } else {
    checks.push({
      id: "decky_version",
      title: "Decky 核心版本与频道",
      status: "ok",
      summary: `版本 ${mockDeckyState.installed_loader_version} · ${mockDeckyState.loader_branch === "prerelease" ? "抢先测试版" : "正式版"}`,
      detail: `镜像正式版=${stableVer} · 镜像抢先版=${preVer}`,
    });
  }

  // 4. Crash forensics & culprit plugins
  if (mockDeckyState.crash_loop_detected || activeCulprits.length > 0) {
    const names = activeCulprits.map((c) => c.name).join("、");
    checks.push({
      id: "decky_forensics",
      title: "崩溃日志与故障插件定位",
      status: mockDeckyState.crash_loop_detected ? "error" : "warn",
      summary: `近期 webhelper 日志发现 ${activeCulprits.length} 款疑似冲突插件：${names}`,
      detail: "历史记录仅供参考。请以最近一次启动的报错名单为准。",
    });
    recommended_actions.push(`临时停用疑似冲突插件（${names}）或一键进入安全模式排查`);
  } else {
    checks.push({
      id: "decky_forensics",
      title: "崩溃日志与故障插件定位",
      status: "ok",
      summary: "近期日志未发现崩溃循环或报错插件",
      detail: "已检查 plugin_loader 系统日志、插件运行日志与 Steam webhelper 崩溃记录。",
    });
  }

  // 5. SteamOS atomic update keep rule
  if (mockDeckyState.atomic_keep_exists) {
    checks.push({
      id: "decky_atomic_keep",
      title: "SteamOS 更新防丢失保护",
      status: "ok",
      summary: "已写入 /etc/atomic-update.conf.d/lindeck-decky-loader.conf",
      detail: "下次 SteamOS 系统更新后会自动保留 plugin_loader.service，不再丢失插件入口。",
    });
  } else {
    checks.push({
      id: "decky_atomic_keep",
      title: "SteamOS 更新防丢失保护",
      status: "warn",
      summary: "未配置 SteamOS 更新保留清单（官方脚本默认不写此文件）",
      detail: "点击「一键修复服务与 CEF」即可补齐保留规则，防止下次 SteamOS 更新后 Decky 再次消失。",
    });
    recommended_actions.push("补齐 SteamOS 更新保留清单，防止下次系统更新后再次丢失 Decky");
  }

  // 6. Directory permissions
  checks.push({
    id: "decky_perms",
    title: "目录与权限完整性",
    status: mockDeckyState.permissions_ok ? "ok" : "error",
    summary: mockDeckyState.permissions_ok
      ? "~/homebrew 配置、数据与核心文件权限正常"
      : `检测到 ${mockDeckyState.permission_issues.length} 项目录权限漂移`,
    detail: mockDeckyState.permissions_ok
      ? "settings / data / logs 均归属当前用户，PluginLoader 为 root 只读可执行。"
      : mockDeckyState.permission_issues.join("；"),
  });

  // 7. Safe mode & outdated plugins
  if (mockDeckyState.safe_mode_active) {
    checks.push({
      id: "decky_plugins_updates",
      title: "安全模式与插件更新",
      status: "warn",
      summary: `当前处于安全模式（已暂存 ${mockDeckyState.safe_mode_saved_dirs.length} 款待恢复插件）`,
      detail: "确认游戏模式恢复正常后，点击「一键恢复安全模式前插件」即可精确还原原有启用状态。",
    });
  } else if (outdatedIds.length > 0) {
    checks.push({
      id: "decky_plugins_updates",
      title: "安全模式与插件更新",
      status: "warn",
      summary: `未开启安全模式 · 有 ${outdatedIds.length} 款已装插件可国内镜像一键更新`,
      detail: "Steam 更新后旧版插件易触发界面报错，支持一键全量更新且全程仅重启一次 Decky。",
    });
    recommended_actions.push(`一键全量更新 ${outdatedIds.length} 款过期插件（同步自动汉化）`);
  } else {
    checks.push({
      id: "decky_plugins_updates",
      title: "安全模式与插件更新",
      status: "ok",
      summary: `安全模式未开启 · 已装 ${mockInstalledPlugins.length} 款插件均为最新镜像版本`,
      detail: "全部插件配置均完整保存在 ~/homebrew/settings 中。",
    });
  }

  const hasError = checks.some((c) => c.status === "error");
  const hasWarn = checks.some((c) => c.status === "warn");
  const overall_status = hasError ? "broken" : hasWarn ? "degraded" : "healthy";
  const headline = hasError
    ? "检测到 Decky 服务、注入开关或崩溃异常，按下方推荐方案即可 1 键无损恢复"
    : hasWarn
      ? "Decky 基础服务在线，但发现可优化项（防丢失保护 / 核心或插件更新 / 疑似报错插件）"
      : "Decky Loader 与已装插件全部健康，且已开启 SteamOS 更新防丢失保护";

  return {
    checked_at: new Date().toISOString(),
    icon_action: !mockDeckyState.service_active
      ? "repair"
      : !mockDeckyState.cef_enabled
        ? "cef"
        : mockDeckyState.safe_mode_active ? "restore" : "verify",
    icon_hint: !mockDeckyState.service_active
      ? "主程序仍在，可以离线重建并重启服务。"
      : !mockDeckyState.cef_enabled
        ? "请恢复 CEF 注入开关并重启 Steam。"
        : mockDeckyState.safe_mode_active
          ? "当前处于安全模式。确认游戏模式正常后可恢复此前启用的插件。"
          : "请完全重启 Steam，回到游戏模式按「…」确认小插头。仍未出现时可重装正式版。",
    retained_plugin_count: mockInstalledPlugins.length,
    settings_present: true,
    backend_listening: mockDeckyState.service_active,
    loader_binary_valid: mockDeckyState.decky_installed,
    overall_status,
    headline,
    unit_exists: mockDeckyState.unit_exists,
    unit_enabled: mockDeckyState.service_enabled,
    unit_active: mockDeckyState.service_active,
    unit_masked: mockDeckyState.unit_masked,
    legacy_user_unit_exists: mockDeckyState.legacy_user_unit_exists,
    cef_enabled: mockDeckyState.cef_enabled,
    loader_binary_exists: mockDeckyState.decky_installed,
    loader_binary_root_owned: mockDeckyState.loader_binary_root_owned,
    installed_loader_version: mockDeckyState.installed_loader_version,
    loader_branch: mockDeckyState.loader_branch,
    mirrored_stable_version: stableVer,
    mirrored_prerelease_version: preVer,
    loader_update_available: loaderUpdateAvailable,
    steamos_channel: "rel",
    steam_beta_channel: "public",
    atomic_keep_exists: mockDeckyState.atomic_keep_exists,
    permissions_ok: mockDeckyState.permissions_ok,
    permission_issues: [...mockDeckyState.permission_issues],
    port_8080_conflict: mockDeckyState.port_8080_conflict,
    port_1337_conflict: mockDeckyState.port_1337_conflict,
    crash_loop_detected: mockDeckyState.crash_loop_detected,
    safe_mode_active: mockDeckyState.safe_mode_active,
    safe_mode_saved_count: mockDeckyState.safe_mode_saved_dirs.length,
    loader_disabled_plugins: [],
    outdated_plugins_count: outdatedIds.length,
    outdated_plugin_ids: outdatedIds,
    culprit_plugins: activeCulprits,
    checks,
    recommended_actions,
    decky_loader_mirrors: {
      ...MOCK_DECKY_LOADER_MIRRORS,
      stable: MOCK_DECKY_LOADER_MIRRORS.stable ? { ...MOCK_DECKY_LOADER_MIRRORS.stable } : null,
      prerelease: MOCK_DECKY_LOADER_MIRRORS.prerelease
        ? { ...MOCK_DECKY_LOADER_MIRRORS.prerelease }
        : null,
    },
  };
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

// ==================== Tauri IPC Wrappers ====================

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
      ? "已开启插件免密管理（并写入 SteamOS 更新保留清单），此后装卸/启停/汉化插件与重启 Decky 均无需再输密码！"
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
  autoLocalize?: boolean;
}): Promise<PluginInstallResult> {
  const autoLocalize = params.autoLocalize ?? true;
  if (isTauriRuntime()) {
    return invoke<PluginInstallResult>("install_catalog_plugin", {
      pluginId: params.pluginId,
      source: params.source,
      downloadUrl: params.downloadUrl,
      expectedSha256: params.expectedSha256,
      autoLocalize,
    });
  }
  await delay(340);
  const seed = MOCK_CATALOG_SEEDS.find((s) => s.id === params.pluginId);
  if (!seed) {
    throw new Error(`未在商店目录中找到插件：${params.pluginId}`);
  }
  const existingIdx = mockInstalledPlugins.findIndex(
    (p) => p.dir_name.toLowerCase() === seed.plugin_dir.toLowerCase(),
  );
  const i18nFields = resolveMockI18nFieldsForSeed(seed, autoLocalize);
  const localized = i18nFields.i18n_status === "lindeck_patched";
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
    ...i18nFields,
  };
  if (existingIdx >= 0) {
    mockInstalledPlugins = mockInstalledPlugins.map((p, idx) =>
      idx === existingIdx ? nextEntry : p,
    );
  } else {
    mockInstalledPlugins = [nextEntry, ...mockInstalledPlugins];
  }
  mockDeckyState.service_active = true;
  const i18nNote = localized ? `（已同步自动汉化 ${i18nFields.i18n_patched_entries} 条界面）` : "";
  return {
    plugin_name: seed.name,
    plugin_dir: seed.plugin_dir,
    version: seed.version,
    source_used: params.source || "gitcode",
    sha256_hex: seed.sha256,
    requires_root: seed.requires_root,
    restarted_decky: true,
    localized,
    i18n_status: i18nFields.i18n_status,
    i18n_entries: i18nFields.i18n_patched_entries,
    message: `已完成 SHA-256 校验并部署 ${seed.name} v${seed.version}${i18nNote}，已自动重启 Decky Loader`,
  };
}

export async function installLocalPluginZip(params: {
  zipPath: string;
  autoLocalize?: boolean;
}): Promise<PluginInstallResult> {
  const autoLocalize = params.autoLocalize ?? true;
  if (isTauriRuntime()) {
    return invoke<PluginInstallResult>("install_local_plugin_zip", {
      zipPath: params.zipPath,
      autoLocalize,
    });
  }
  await delay(300);
  const raw = params.zipPath.trim();
  if (!raw || !raw.toLowerCase().endsWith(".zip")) {
    throw new Error("请输入有效的本地 .zip 插件压缩包路径（例如 ~/Downloads/SimpleDeckyTDP.zip）");
  }
  const baseName = raw.split(/[\\/]/).pop() || "CustomPlugin.zip";
  const dirName =
    baseName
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
    i18n_status: isTdp ? "native_zh" : autoLocalize ? "lindeck_patched" : "patch_available",
    i18n_label: isTdp ? "原生中文" : autoLocalize ? "已汉化" : "可一键汉化",
    i18n_patched_entries: isTdp ? 0 : autoLocalize ? 16 : 0,
    i18n_pack_id: isTdp ? null : dirName.toLowerCase(),
    i18n_can_apply: !isTdp && !autoLocalize,
    i18n_can_restore: !isTdp && autoLocalize,
    i18n_needs_repatch: false,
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

  const localized = nextEntry.i18n_status === "lindeck_patched";
  return {
    plugin_name: nextEntry.name,
    plugin_dir: nextEntry.dir_name,
    version: nextEntry.version,
    source_used: "local_zip",
    sha256_hex: null,
    requires_root: nextEntry.requires_root,
    restarted_decky: true,
    localized,
    i18n_status: nextEntry.i18n_status,
    i18n_entries: nextEntry.i18n_patched_entries,
    message: `已通过 Zip-Slip 安全预检并导入本地插件 ${nextEntry.name}${localized ? "（已自动汉化 16 条界面）" : ""}，已自动重启 Decky Loader`,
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

// ==================== v0.8.0 New Decky i18n, Recovery & Batch Update IPC Wrappers ====================

export async function localizeInstalledPlugins(dirNames: string[]): Promise<BatchI18nResult> {
  if (isTauriRuntime()) {
    return invoke<BatchI18nResult>("localize_installed_plugins", { dirNames });
  }
  await delay(300);
  const targetSet = new Set(dirNames.map((d) => d.toLowerCase()));
  const items: PluginI18nItemOutcome[] = [];
  let patched_count = 0;
  let skipped_count = 0;

  mockInstalledPlugins = mockInstalledPlugins.map((p) => {
    if (!targetSet.has(p.dir_name.toLowerCase())) return p;
    if (p.i18n_status === "native_zh" || p.i18n_status === "steam_tokens") {
      skipped_count += 1;
      items.push({
        dir_name: p.dir_name,
        name: p.name,
        status: "skipped_native_zh",
        matched_entries: 0,
        pack_id: null,
        message: "已原生支持中文，自动跳过",
      });
      return p;
    }
    if (p.i18n_status === "lindeck_patched" && !p.i18n_needs_repatch) {
      skipped_count += 1;
      items.push({
        dir_name: p.dir_name,
        name: p.name,
        status: "skipped_already_patched",
        matched_entries: p.i18n_patched_entries ?? 0,
        pack_id: p.i18n_pack_id ?? null,
        message: "当前版本已完成汉化，无需重复处理",
      });
      return p;
    }
    const seed = MOCK_CATALOG_SEEDS.find(
      (s) => s.plugin_dir.toLowerCase() === p.dir_name.toLowerCase(),
    );
    const entries = seed?.i18n_entry_count || Math.max(p.i18n_patched_entries ?? 0, 22);
    patched_count += 1;
    items.push({
      dir_name: p.dir_name,
      name: p.name,
      status: "patched",
      matched_entries: entries,
      pack_id: seed?.id ?? p.i18n_pack_id ?? p.dir_name.toLowerCase(),
      message: `已安全汉化 ${entries} 条界面文本并保留原版备份`,
    });
    return {
      ...p,
      i18n_status: "lindeck_patched",
      i18n_label: "已汉化",
      i18n_patched_entries: entries,
      i18n_pack_id: seed?.id ?? p.i18n_pack_id ?? p.dir_name.toLowerCase(),
      i18n_can_apply: false,
      i18n_can_restore: true,
      i18n_needs_repatch: false,
    };
  });

  return {
    total: dirNames.length,
    patched_count,
    skipped_count,
    failed_count: 0,
    restarted_decky: patched_count > 0,
    items,
    message:
      patched_count > 0
        ? `已成功汉化 ${patched_count} 款插件（跳过 ${skipped_count} 款），已统一重启一次 Decky Loader`
        : "所选插件均已支持中文或暂无需汉化",
  };
}

export async function restoreInstalledPluginI18n(dirName: string): Promise<DeckyActionResult> {
  if (isTauriRuntime()) {
    return invoke<DeckyActionResult>("restore_installed_plugin_i18n", { dirName });
  }
  await delay(220);
  let found = false;
  mockInstalledPlugins = mockInstalledPlugins.map((p) => {
    if (p.dir_name !== dirName) return p;
    found = true;
    return {
      ...p,
      i18n_status: "patch_available",
      i18n_label: "可一键汉化",
      i18n_patched_entries: 0,
      i18n_can_apply: true,
      i18n_can_restore: false,
      i18n_needs_repatch: false,
    };
  });
  if (!found) {
    throw new Error(`未找到已安装插件：${dirName}`);
  }
  return {
    ok: true,
    dir_name: dirName,
    restarted_decky: true,
    message: `已从 .lindeck-orig 备份无损还原「${dirName}」英文原版并重启 Decky Loader`,
  };
}

export async function diagnoseDeckyRecovery(localOnly = false): Promise<DeckyRecoveryReport> {
  if (isTauriRuntime()) return invoke<DeckyRecoveryReport>("diagnose_decky_recovery", { localOnly });
  await delay(160);
  return buildMockRecoveryReport();
}

export async function inspectDeckyDiagnostics(): Promise<DeckyDiagnostics> {
  if (isTauriRuntime()) return invoke<DeckyDiagnostics>("inspect_decky_diagnostics");
  const supported = deckySupportsModules(mockDeckyState.installed_loader_version);
  return {
    webpack_failure: !supported,
    module_ui: true,
    menu_ready: supported && mockDeckyState.service_active,
    failing_plugins: [],
    isolated_plugins: [],
    backup: null,
    note: "预览模式使用示例数据，未读取设备日志。",
  };
}

export async function setDeckyIsolated(isolate: boolean, expected: string[]): Promise<DeckyDiagnostics> {
  if (!isTauriRuntime()) throw new Error("浏览器预览无法修改设备上的插件。");
  return invoke<DeckyDiagnostics>("set_decky_isolated", { isolate, expected });
}

export async function repairDeckyServiceAndCef(): Promise<DeckyRecoveryActionResult> {
  if (isTauriRuntime()) {
    return invoke<DeckyRecoveryActionResult>("repair_decky_service_and_cef");
  }
  await delay(260);
  mockDeckyState.unit_exists = true;
  mockDeckyState.service_active = true;
  mockDeckyState.service_enabled = true;
  mockDeckyState.cef_enabled = true;
  mockDeckyState.atomic_keep_exists = true;
  mockDeckyState.permissions_ok = true;
  mockDeckyState.permission_issues = [];
  return {
    ok: true,
    action: "repair_service_and_cef",
    backup_path: null,
    backend_listening: true,
    channel: mockDeckyState.loader_branch,
    version: mockDeckyState.installed_loader_version,
    source_used: null,
    sha256_hex: null,
    service_active: true,
    service_enabled: true,
    atomic_keep_written: true,
    cef_enabled: true,
    message:
      "已无损修复 plugin_loader.service、重建 CEF 注入标记并写入 SteamOS 更新防丢失保护清单（全部插件与配置完好）",
  };
}

export async function installOrSwitchDeckyLoader(
  channel: "stable" | "prerelease",
  expectedVersion?: string,
): Promise<DeckyRecoveryActionResult> {
  if (isTauriRuntime()) {
    return invoke<DeckyRecoveryActionResult>("install_or_switch_decky_loader", { channel, expectedVersion });
  }
  await delay(420);
  const rel =
    channel === "prerelease"
      ? MOCK_DECKY_LOADER_MIRRORS.prerelease!
      : MOCK_DECKY_LOADER_MIRRORS.stable!;
  mockDeckyState.decky_installed = true;
  mockDeckyState.unit_exists = true;
  mockDeckyState.service_active = true;
  mockDeckyState.service_enabled = true;
  mockDeckyState.cef_enabled = true;
  mockDeckyState.atomic_keep_exists = true;
  mockDeckyState.loader_branch = channel;
  mockDeckyState.installed_loader_version = rel.version;
  mockDeckyState.crash_loop_detected = false;
  return {
    ok: true,
    action: "install_or_switch_loader",
    backup_path: null,
    backend_listening: true,
    channel,
    version: rel.version,
    source_used: "GitCode 国内源",
    sha256_hex: rel.sha256,
    service_active: true,
    service_enabled: true,
    atomic_keep_written: true,
    cef_enabled: true,
    message:
      channel === "prerelease"
        ? `已通过 GitCode 国内镜像校验并切换至 Decky 抢先测试版 ${rel.version}（保留全部插件与配置，已写入 SteamOS 防丢失清单）`
        : `已通过 GitCode 国内镜像完成 ELF64 + SHA-256 校验并无损修复 Decky 正式版 ${rel.version}（保留全部插件与配置）`,
  };
}

export async function batchUpdateInstalledPlugins(
  pluginIds: string[],
  autoLocalize = true,
): Promise<BatchPluginUpdateResult> {
  if (isTauriRuntime()) {
    return invoke<BatchPluginUpdateResult>("batch_update_installed_plugins", {
      pluginIds,
      autoLocalize,
    });
  }
  await delay(460);
  const items: BatchPluginUpdateItem[] = [];
  let updated_count = 0;
  let localized_count = 0;

  for (const id of pluginIds) {
    const seed = MOCK_CATALOG_SEEDS.find((s) => s.id === id);
    if (!seed) continue;
    const existing = mockInstalledPlugins.find(
      (p) => p.dir_name.toLowerCase() === seed.plugin_dir.toLowerCase(),
    );
    const fromVer = existing?.version ?? null;
    const i18nFields = resolveMockI18nFieldsForSeed(seed, autoLocalize);
    const localized = i18nFields.i18n_status === "lindeck_patched";
    if (localized) localized_count += 1;
    updated_count += 1;

    const nextEntry: InstalledDeckyPlugin = {
      dir_name: seed.plugin_dir,
      name: seed.name,
      author: seed.author,
      version: seed.version,
      description: seed.summary,
      enabled: existing?.enabled ?? true,
      requires_root: seed.requires_root,
      flags: seed.requires_root ? ["root"] : [],
      size_bytes: seed.size_bytes,
      settings_bytes: existing?.settings_bytes ?? 64_000,
      path: `/home/deck/homebrew/plugins/${seed.plugin_dir}`,
      ...i18nFields,
    };

    if (existing) {
      mockInstalledPlugins = mockInstalledPlugins.map((p) =>
        p.dir_name.toLowerCase() === seed.plugin_dir.toLowerCase() ? nextEntry : p,
      );
    } else {
      mockInstalledPlugins = [nextEntry, ...mockInstalledPlugins];
    }

    items.push({
      plugin_id: seed.id,
      plugin_name: seed.name,
      plugin_dir: seed.plugin_dir,
      from_version: fromVer,
      to_version: seed.version,
      ok: true,
      localized,
      message: `已更新至 v${seed.version}${localized ? " 并自动汉化" : ""}`,
    });
  }

  return {
    total: pluginIds.length,
    updated_count,
    failed_count: 0,
    localized_count,
    restarted_decky: updated_count > 0,
    items,
    message:
      updated_count > 0
        ? `已一键更新 ${updated_count} 款插件${localized_count > 0 ? `（同步自动汉化 ${localized_count} 款）` : ""}，全程仅重启一次 Decky Loader`
        : "当前所有已装插件均为最新版本",
  };
}

export async function setDeckySafeMode(
  enable: boolean,
  targetDirs?: string[] | null,
): Promise<DeckySafeModeResult> {
  if (isTauriRuntime()) {
    return invoke<DeckySafeModeResult>("set_decky_safe_mode", {
      enable,
      targetDirs: targetDirs ?? null,
    });
  }
  await delay(280);
  if (enable) {
    const targeted = Array.isArray(targetDirs) && targetDirs.length > 0;
    const dirsToDisable = targeted
      ? targetDirs!
      : mockInstalledPlugins.filter((p) => p.enabled).map((p) => p.dir_name);
    const disableSet = new Set(dirsToDisable.map((d) => d.toLowerCase()));

    mockInstalledPlugins = mockInstalledPlugins.map((p) =>
      disableSet.has(p.dir_name.toLowerCase())
        ? {
            ...p,
            enabled: false,
            path: `/home/deck/homebrew/plugins_disabled/${p.dir_name}`,
          }
        : p,
    );

    if (!targeted) {
      mockDeckyState.safe_mode_active = true;
      mockDeckyState.safe_mode_saved_dirs = [...dirsToDisable];
    }
    mockDeckyState.crash_loop_detected = false;

    return {
      safe_mode_active: mockDeckyState.safe_mode_active,
      affected_dirs: dirsToDisable,
      restarted_decky: true,
      message: targeted
        ? `已临时停用 ${dirsToDisable.length} 款疑似故障插件（配置已完整保留），并重启 Decky Loader`
        : `已进入安全模式：临时停用全部 ${dirsToDisable.length} 款插件（配置完整保留），排查完成后可一键恢复`,
    };
  }

  const dirsToRestore =
    mockDeckyState.safe_mode_saved_dirs.length > 0
      ? [...mockDeckyState.safe_mode_saved_dirs]
      : mockInstalledPlugins.filter((p) => !p.enabled).map((p) => p.dir_name);
  const restoreSet = new Set(dirsToRestore.map((d) => d.toLowerCase()));
  mockInstalledPlugins = mockInstalledPlugins.map((p) =>
    restoreSet.has(p.dir_name.toLowerCase())
      ? {
          ...p,
          enabled: true,
          path: `/home/deck/homebrew/plugins/${p.dir_name}`,
        }
      : p,
  );
  mockDeckyState.safe_mode_active = false;
  mockDeckyState.safe_mode_saved_dirs = [];

  return {
    safe_mode_active: false,
    affected_dirs: dirsToRestore,
    restarted_decky: true,
    message: `已退出安全模式，精确恢复 ${dirsToRestore.length} 款插件并重启 Decky Loader`,
  };
}
