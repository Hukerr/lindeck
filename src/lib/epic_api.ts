import { Channel, invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import type { ProtonToolOption, SteamAccountInfo } from "./games_api";

// ==================== Exact Tauri IPC Types (1:1 with core/epic.rs) ====================

export type EpicRuntimeHealth =
  | "not_installed"
  | "ready"
  | "missing_exec_perm"
  | "missing_wrapper"
  | "corrupted";

export interface EpicAccountStatus {
  logged_in: boolean;
  display_name: string | null;
  account_id: string | null;
  has_heroic_importable_session: boolean;
  heroic_session_source: string | null;
}

export interface EpicStorageOption {
  id: string;
  label: string;
  mount_path: string;
  install_base_dir: string;
  kind: "ssd" | "microsd" | "usb" | "custom" | string;
  is_removable: boolean;
  free_bytes: number;
  total_bytes: number;
  active: boolean;
}

export interface EpicGameEntry {
  app_name: string;
  app_title: string;
  zh_title: string | null;
  namespace: string;
  catalog_item_id: string;
  developer: string;
  description: string;
  build_version: string;
  installed_version: string | null;
  update_available: boolean;
  installed: boolean;
  install_path: string | null;
  install_size_bytes: number;
  executable_rel: string | null;
  executable_abs: string | null;
  executable_exists: boolean;
  can_run_offline: boolean;
  cloud_save_supported: boolean;
  cover_tall_url: string | null;
  cover_wide_url: string | null;
  cover_logo_url: string | null;
  has_local_cover: boolean;
  in_steam: boolean;
  steam_appid_u32: number | null;
  steam_rungameid: number | null;
  steam_uri: string | null;
  steam_proton_tool: string | null;
  steam_artwork_synced: boolean;
  steam_shortcut_healthy: boolean;
  steam_issues: string[];
}

export interface EpicHubOverview {
  checked_at: string;
  runtime_health: EpicRuntimeHealth | string;
  runtime_health_detail: string | null;
  runtime_installed: boolean;
  runtime_version: string | null;
  runtime_source: string | null;
  runtime_path: string;
  wrapper_path: string;
  runtime_size_bytes: number;
  system_legendary_path: string | null;

  account: EpicAccountStatus;
  epic_login_url: string;
  epic_login_qr_size: number;
  epic_login_qr_svg_path: string;

  install_base_dir: string;
  storage_options: EpicStorageOption[];
  auto_add_to_steam: boolean;
  preferred_proton_tool: string;

  steam_root: string | null;
  steam_running: boolean;
  steam_accounts: SteamAccountInfo[];
  active_steam_account_id: string | null;
  proton_tools: ProtonToolOption[];
  recommended_proton_tool: string;

  library_cached_at: string | null;
  library_total_count: number;
  installed_count: number;
  in_steam_count: number;
  games: EpicGameEntry[];
}

export interface EpicRuntimeInstallProgress {
  active: boolean;
  stage:
    | "idle"
    | "fetching_manifest"
    | "downloading"
    | "verifying"
    | "installing"
    | "done"
    | "cancelled"
    | "error"
    | string;
  source: string;
  version: string | null;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
  error: string | null;
}

export interface EpicGameTaskProgress {
  active: boolean;
  app_name: string;
  app_title: string;
  operation: "idle" | "install" | "update" | "verify" | "uninstall" | "sync_saves" | string;
  stage:
    | "idle"
    | "preparing"
    | "downloading"
    | "verifying"
    | "syncing_steam"
    | "done"
    | "cancelled"
    | "error"
    | string;
  percent: number;
  downloaded_mib: number;
  written_mib: number;
  download_size_bytes: number;
  install_size_bytes: number;
  download_speed: string;
  eta: string;
  running_for: string;
  current_item: number;
  total_items: number;
  message: string;
  error: string | null;
  completed_steam_sync: boolean;
}

export interface EpicLoginResult {
  display_name: string;
  account_id: string | null;
  library_count: number;
  installed_count: number;
  message: string;
}

export interface EpicAutoLoginStatus {
  stage: "idle" | "waiting" | "logging_in" | "success" | "error" | "closed" | string;
  message: string;
  display_name: string | null;
  library_count: number;
  installed_count: number;
  error: string | null;
}

export interface EpicLibraryRefreshResult {
  library_total_count: number;
  installed_count: number;
  in_steam_count: number;
  refreshed_at: string;
  message: string;
}

export interface EpicGameSizeInfo {
  app_name: string;
  app_title: string;
  download_size_bytes: number;
  install_size_bytes: number;
  target_dir: string;
  target_free_bytes: number;
  space_sufficient: boolean;
  message: string;
}

export interface EpicSteamSyncRequest {
  app_name: string;
  account_id: string | null;
  proton_tool: string | null;
  restart_steam: boolean;
  sync_artwork: boolean;
}

export interface EpicSteamSyncResult {
  app_name: string;
  app_title: string;
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  proton_tool: string;
  artwork_files_written: number;
  steam_restarted: boolean;
  message: string;
}

export interface EpicBatchSteamSyncResult {
  synced_count: number;
  failed_games: string[];
  artwork_files_written: number;
  steam_restarted: boolean;
  message: string;
}

export interface EpicDeckRating {
  status: "verified" | "playable" | "unsupported" | "unknown" | "unmatched" | "unavailable";
  appid: number | null;
  name: string | null;
  checked_at: string;
}

type EpicCardEvent =
  | { kind: "cover"; app_name: string; data_url: string | null }
  | { kind: "deck"; app_name: string; rating: EpicDeckRating }
  | { kind: "title"; app_name: string; zh_title: string };

export interface EpicActionResult {
  ok: boolean;
  message: string;
}

export interface EpicPersistedConfig {
  install_base_dir: string | null;
  auto_add_to_steam: boolean;
  preferred_proton_tool: string | null;
  managed_steam_account_id: string | null;
}

export interface EpicSettingsUpdateReq {
  install_base_dir?: string | null;
  auto_add_to_steam?: boolean | null;
  preferred_proton_tool?: string | null;
}

export interface EpicInstallGameReq {
  app_name: string;
  install_base_dir: string | null;
  with_dlcs: boolean;
  auto_add_to_steam: boolean;
  steam_account_id: string | null;
  proton_tool: string | null;
  restart_steam_after_sync: boolean;
}

// ==================== Browser Preview Mode Realistic State ====================

const MOCK_EPIC_LOGIN_URL =
  "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode";

const MOCK_EPIC_LOGIN_QR_SIZE = 29;
const MOCK_EPIC_LOGIN_QR_SVG_PATH =
  "M3,3h7v7h-7zM4,4v5h5v-5zM5,5h3v3h-3zM19,3h7v7h-7zM20,4v5h5v-5zM21,5h3v3h-3zM3,19h7v7h-7zM4,20v5h5v-5zM5,21h3v3h-3zM12,4h2v2h-2zM15,5h2v3h-2zM12,9h4v2h-4zM4,12h3v2h-3zM9,12h4v3h-4zM15,12h3v2h-3zM20,12h5v2h-5zM13,16h3v3h-3zM18,16h3v4h-3zM23,16h3v3h-3zM12,21h3v4h-3zM17,22h4v3h-4zM23,21h3v5h-3z";

function makeMockCoverDataUrl(c1: string, c2: string, accent: string, monogram: string): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 900"><defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="${c1}"/><stop offset="100%" stop-color="${c2}"/></linearGradient><radialGradient id="gl" cx="75%" cy="22%" r="58%"><stop offset="0%" stop-color="${accent}" stop-opacity="0.52"/><stop offset="100%" stop-color="${accent}" stop-opacity="0"/></radialGradient></defs><rect width="600" height="900" fill="url(#bg)"/><rect width="600" height="900" fill="url(#gl)"/><circle cx="450" cy="210" r="150" fill="none" stroke="${accent}" stroke-opacity="0.28" stroke-width="2"/><path d="M0 610 L600 470 L600 900 L0 900 Z" fill="#050811" fill-opacity="0.32"/><text x="300" y="390" text-anchor="middle" font-family="system-ui,sans-serif" font-size="112" font-weight="800" letter-spacing="10" fill="#ffffff" fill-opacity="0.16">${monogram}</text></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

const MOCK_COVER_DATA_URLS: Record<string, string> = {
  Catnip: makeMockCoverDataUrl("#7f1d1d", "#0f172a", "#f87171", "CTRL"),
  Min: makeMockCoverDataUrl("#581c87", "#0f172a", "#fb923c", "HADES"),
  Cyber2077: makeMockCoverDataUrl("#713f12", "#090d16", "#facc15", "2077"),
  "9d2d0eb64d5c44529cece33fe2a46482": makeMockCoverDataUrl("#14532d", "#0b1320", "#4ade80", "GTA V"),
  f698d5d792654ac99f47d67e93916bef: makeMockCoverDataUrl("#1e3a5f", "#0b1120", "#38bdf8", "DS:DC"),
};

let mockRuntimeInstalled = true;
let mockLoggedIn = true;
let mockDisplayName = "SteamDeckPlayer";
let mockInstallBaseDir = "/home/deck/Games/Epic";
let mockAutoAddToSteam = true;
let mockPreferredProton = "proton_experimental";
let mockRuntimeProgress: EpicRuntimeInstallProgress = {
  active: false,
  stage: "idle",
  source: "",
  version: null,
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  message: "",
  error: null,
};
let mockGameProgress: EpicGameTaskProgress = {
  active: false,
  app_name: "",
  app_title: "",
  operation: "idle",
  stage: "idle",
  percent: 0,
  downloaded_mib: 0,
  written_mib: 0,
  download_size_bytes: 0,
  install_size_bytes: 0,
  download_speed: "",
  eta: "",
  running_for: "",
  current_item: 0,
  total_items: 0,
  message: "",
  error: null,
  completed_steam_sync: false,
};

let mockGames: EpicGameEntry[] = [
  {
    app_name: "Catnip",
    app_title: "Control Ultimate Edition",
    zh_title: "控制：终极合辑",
    namespace: "calluna",
    catalog_item_id: "catnip-001",
    developer: "Remedy Entertainment",
    description: "超自然动作冒险大作 · 掌机 40/60 帧表现优秀，支持完整 Steam Input 手柄布局。",
    build_version: "1.30.0",
    installed_version: "1.30.0",
    update_available: false,
    installed: true,
    install_path: "/home/deck/Games/Epic/Control",
    install_size_bytes: 42_500_000_000,
    executable_rel: "Control_DX12.exe",
    executable_abs: "/home/deck/Games/Epic/Control/Control_DX12.exe",
    executable_exists: true,
    can_run_offline: true,
    cloud_save_supported: true,
    cover_tall_url: null,
    cover_wide_url: null,
    cover_logo_url: null,
    has_local_cover: false,
    in_steam: true,
    steam_appid_u32: 2948102311,
    steam_rungameid: 12662004229592252416,
    steam_uri: "steam://rungameid/12662004229592252416",
    steam_proton_tool: "proton_experimental",
    steam_artwork_synced: true,
    steam_shortcut_healthy: true,
    steam_issues: [],
  },
  {
    app_name: "Min",
    app_title: "Hades",
    zh_title: "黑帝斯",
    namespace: "min",
    catalog_item_id: "min-002",
    developer: "Supergiant Games",
    description: "高口碑 Roguelike 动作游戏 · 原生 16:10 完美适配 Steam Deck。",
    build_version: "1.38290",
    installed_version: "1.38200",
    update_available: true,
    installed: true,
    install_path: "/home/deck/Games/Epic/Hades",
    install_size_bytes: 11_400_000_000,
    executable_rel: "x64/Hades.exe",
    executable_abs: "/home/deck/Games/Epic/Hades/x64/Hades.exe",
    executable_exists: true,
    can_run_offline: true,
    cloud_save_supported: true,
    cover_tall_url: null,
    cover_wide_url: null,
    cover_logo_url: null,
    has_local_cover: false,
    in_steam: false,
    steam_appid_u32: null,
    steam_rungameid: null,
    steam_uri: null,
    steam_proton_tool: null,
    steam_artwork_synced: false,
    steam_shortcut_healthy: false,
    steam_issues: [],
  },
  {
    app_name: "Cyber2077",
    app_title: "Cyberpunk 2077",
    zh_title: "赛博朋克 2077",
    namespace: "77f2b98e2cef40c8a7437518bfac20e4",
    catalog_item_id: "cp2077-003",
    developer: "CD PROJEKT RED",
    description: "夜之城开放世界 RPG · 支持 Steam Deck 预设与云存档。",
    build_version: "2.21",
    installed_version: "2.21",
    update_available: false,
    installed: true,
    install_path: "/run/media/mmcblk0p1/Games/Epic/Cyberpunk2077",
    install_size_bytes: 68_200_000_000,
    executable_rel: "bin/x64/Cyberpunk2077.exe",
    executable_abs: "/run/media/mmcblk0p1/Games/Epic/Cyberpunk2077/bin/x64/Cyberpunk2077.exe",
    executable_exists: true,
    can_run_offline: true,
    cloud_save_supported: true,
    cover_tall_url: null,
    cover_wide_url: null,
    cover_logo_url: null,
    has_local_cover: true,
    in_steam: true,
    steam_appid_u32: 2999412008,
    steam_rungameid: 12882371804017983488,
    steam_uri: "steam://rungameid/12882371804017983488",
    steam_proton_tool: "GE-Proton8-32",
    steam_artwork_synced: false,
    steam_shortcut_healthy: false,
    steam_issues: ["绑定的 Proton (GE-Proton8-32) 当前未安装"],
  },
  {
    app_name: "9d2d0eb64d5c44529cece33fe2a46482",
    app_title: "Grand Theft Auto V",
    zh_title: "侠盗猎车手 V（GTA 5）",
    namespace: "9d2d0eb64d5c44529cece33fe2a46482",
    catalog_item_id: "gtav-003",
    developer: "Rockstar Games",
    description: "开放世界动作冒险经典 · 建议安装至 512GB+ microSD 卡或大空间 SSD。",
    build_version: "1.0.3351.0",
    installed_version: null,
    update_available: false,
    installed: false,
    install_path: null,
    install_size_bytes: 0,
    executable_rel: null,
    executable_abs: null,
    executable_exists: false,
    can_run_offline: false,
    cloud_save_supported: false,
    cover_tall_url: null,
    cover_wide_url: null,
    cover_logo_url: null,
    has_local_cover: false,
    in_steam: false,
    steam_appid_u32: null,
    steam_rungameid: null,
    steam_uri: null,
    steam_proton_tool: null,
    steam_artwork_synced: false,
    steam_shortcut_healthy: false,
    steam_issues: [],
  },
  {
    app_name: "f698d5d792654ac99f47d67e93916bef",
    app_title: "Death Stranding Director's Cut",
    zh_title: "死亡搁浅：导演剪辑版",
    namespace: "dsdc",
    catalog_item_id: "ds-004",
    developer: "KOJIMA PRODUCTIONS",
    description: "小岛工作室送货科幻史诗 · 支持 Epic 云存档与 Steam Deck 原生手柄。",
    build_version: "1.005",
    installed_version: null,
    update_available: false,
    installed: false,
    install_path: null,
    install_size_bytes: 0,
    executable_rel: null,
    executable_abs: null,
    executable_exists: false,
    can_run_offline: true,
    cloud_save_supported: true,
    cover_tall_url: null,
    cover_wide_url: null,
    cover_logo_url: null,
    has_local_cover: false,
    in_steam: false,
    steam_appid_u32: null,
    steam_rungameid: null,
    steam_uri: null,
    steam_proton_tool: null,
    steam_artwork_synced: false,
    steam_shortcut_healthy: false,
    steam_issues: [],
  },
  {
    app_name: "aw2_alanwake2",
    app_title: "Alan Wake 2",
    zh_title: "心灵杀手 2",
    namespace: "dc9d2e595d0e4650b35d659f90d41059",
    catalog_item_id: "aw2-006",
    developer: "Remedy Entertainment",
    description: "心理惊悚生存恐怖新作 · 支持 Epic 云存档。",
    build_version: "1.2.4",
    installed_version: null,
    update_available: false,
    installed: false,
    install_path: null,
    install_size_bytes: 0,
    executable_rel: null,
    executable_abs: null,
    executable_exists: false,
    can_run_offline: true,
    cloud_save_supported: true,
    cover_tall_url: null,
    cover_wide_url: null,
    cover_logo_url: null,
    has_local_cover: false,
    in_steam: false,
    steam_appid_u32: null,
    steam_rungameid: null,
    steam_uri: null,
    steam_proton_tool: null,
    steam_artwork_synced: false,
    steam_shortcut_healthy: false,
    steam_issues: [],
  },
];

function buildMockOverview(): EpicHubOverview {
  const games = mockLoggedIn ? mockGames.map((g) => ({ ...g })) : [];
  const installed_count = games.filter((g) => g.installed).length;
  const in_steam_count = games.filter((g) => g.in_steam).length;
  return {
    checked_at: new Date().toISOString(),
    runtime_health: mockRuntimeInstalled ? "ready" : "not_installed",
    runtime_health_detail: null,
    runtime_installed: mockRuntimeInstalled,
    runtime_version: mockRuntimeInstalled ? "0.20.43" : null,
    runtime_source: mockRuntimeInstalled ? "GitCode 国内镜像" : null,
    runtime_path: "/home/deck/.local/share/lindeck/runtimes/epic/legendary",
    wrapper_path: "/home/deck/.local/share/lindeck/runtimes/epic/launch-epic-game.sh",
    runtime_size_bytes: mockRuntimeInstalled ? 28_600_000 : 0,
    system_legendary_path: null,
    account: {
      logged_in: mockLoggedIn,
      display_name: mockLoggedIn ? mockDisplayName : null,
      account_id: mockLoggedIn ? "e4a9c01b8f2341098a77d5c2" : null,
      has_heroic_importable_session: !mockLoggedIn,
      heroic_session_source: !mockLoggedIn ? "Heroic Games Launcher (Flatpak)" : null,
    },
    epic_login_url: MOCK_EPIC_LOGIN_URL,
    epic_login_qr_size: MOCK_EPIC_LOGIN_QR_SIZE,
    epic_login_qr_svg_path: MOCK_EPIC_LOGIN_QR_SVG_PATH,
    install_base_dir: mockInstallBaseDir,
    storage_options: [
      {
        id: "drive-c",
        label: "内置 SSD · 用户主盘",
        mount_path: "/home/deck",
        install_base_dir: "/home/deck/Games/Epic",
        kind: "ssd",
        is_removable: false,
        free_bytes: 215 * 1024 * 1024 * 1024,
        total_bytes: 512 * 1024 * 1024 * 1024,
        active: mockInstallBaseDir === "/home/deck/Games/Epic",
      },
      {
        id: "drive-d",
        label: "microSD 卡 (D:)",
        mount_path: "/run/media/mmcblk0p1",
        install_base_dir: "/run/media/mmcblk0p1/Games/Epic",
        kind: "microsd",
        is_removable: true,
        free_bytes: 348 * 1024 * 1024 * 1024,
        total_bytes: 512 * 1024 * 1024 * 1024,
        active: mockInstallBaseDir === "/run/media/mmcblk0p1/Games/Epic",
      },
    ],
    auto_add_to_steam: mockAutoAddToSteam,
    preferred_proton_tool: mockPreferredProton,
    steam_root: "/home/deck/.local/share/Steam",
    steam_running: true,
    steam_accounts: [
      {
        account_id: "123456789",
        persona_name: "DeckPlayer",
        most_recent: true,
        timestamp: Math.floor(Date.now() / 1000),
        shortcuts_vdf_path: "/home/deck/.local/share/Steam/userdata/123456789/config/shortcuts.vdf",
        shortcuts_exists: true,
      },
    ],
    active_steam_account_id: "123456789",
    proton_tools: [
      {
        tool_id: "proton_experimental",
        display_name: "Proton Experimental",
        source: "valve_builtin",
        installed: true,
        recommended: true,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton - Experimental",
        steam_appid: 1493710,
        notes: "Valve 官方滚动分支，Epic 游戏兼容性首选",
      },
      {
        tool_id: "proton_10",
        display_name: "Proton 10.0",
        source: "valve_builtin",
        installed: true,
        recommended: false,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton 10.0",
        steam_appid: 3658110,
        notes: "Valve 官方 Proton 10 稳定分支",
      },
      {
        tool_id: "GE-Proton9-27",
        display_name: "GE-Proton9-27",
        source: "custom_compat_tool",
        installed: true,
        recommended: false,
        install_path: "/home/deck/.local/share/Steam/compatibilitytools.d/GE-Proton9-27",
        steam_appid: null,
        notes: "社区 GE-Proton，视频过场动画兼容好",
      },
    ],
    recommended_proton_tool: "proton_experimental",
    library_cached_at: mockLoggedIn ? new Date().toISOString() : null,
    library_total_count: games.length,
    installed_count,
    in_steam_count,
    games,
  };
}

// ==================== Public Typed API Wrappers ====================

export async function inspectEpicHub(accountId?: string | null): Promise<EpicHubOverview> {
  if (isTauriRuntime()) {
    return invoke<EpicHubOverview>("inspect_epic_hub", {
      accountId: accountId ?? null,
    });
  }
  return buildMockOverview();
}

export async function startEpicRuntimeInstall(): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("start_epic_runtime_install");
  }
  mockRuntimeInstalled = true;
  mockRuntimeProgress = {
    active: false,
    stage: "done",
    source: "GitCode 国内镜像",
    version: "0.20.43",
    downloaded_bytes: 28_600_000,
    total_bytes: 28_600_000,
    percent: 100,
    message: "Legendary 0.20.43 已安装并就绪（预览模式）",
    error: null,
  };
  return { ok: true, message: "Legendary 引擎已安装就绪（预览模式）" };
}

export async function getEpicRuntimeInstallProgress(): Promise<EpicRuntimeInstallProgress> {
  if (isTauriRuntime()) {
    return invoke<EpicRuntimeInstallProgress>("get_epic_runtime_install_progress");
  }
  return { ...mockRuntimeProgress };
}

export async function cancelEpicRuntimeInstall(): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("cancel_epic_runtime_install");
  }
  mockRuntimeProgress.active = false;
  mockRuntimeProgress.stage = "cancelled";
  return { ok: true, message: "已取消安装" };
}

export async function repairEpicRuntime(): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("repair_epic_runtime");
  }
  return { ok: true, message: "已修复 Epic 引擎可执行权限与 Steam 启动脚本（预览模式）" };
}

export async function openEpicLoginInBrowser(): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("open_epic_login_in_browser");
  }
  window.open(MOCK_EPIC_LOGIN_URL, "_blank", "noopener,noreferrer");
  return { ok: true, message: "已在新标签页打开 Epic 官方登录页（预览模式）" };
}

export async function openEpicLoginWindow(forceLogout = false): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("open_epic_login_window", {
      forceLogout,
    });
  }
  mockLoggedIn = true;
  return {
    ok: true,
    message: `已自动完成 Epic 登录「${mockDisplayName}」（预览模式）`,
  };
}

export async function getEpicAutoLoginStatus(): Promise<EpicAutoLoginStatus> {
  if (isTauriRuntime()) {
    return invoke<EpicAutoLoginStatus>("get_epic_auto_login_status");
  }
  return {
    stage: mockLoggedIn ? "success" : "idle",
    message: mockLoggedIn ? `已登录 Epic 账号「${mockDisplayName}」` : "",
    display_name: mockLoggedIn ? mockDisplayName : null,
    library_count: mockGames.length,
    installed_count: mockGames.filter((g) => g.installed).length,
    error: null,
  };
}

export async function loginEpicWithCode(rawInput: string): Promise<EpicLoginResult> {
  if (isTauriRuntime()) {
    return invoke<EpicLoginResult>("login_epic_with_code", { rawInput });
  }
  if (!rawInput.trim()) {
    throw new Error("请粘贴 Epic 登录页返回的 authorizationCode 或整段 JSON");
  }
  mockLoggedIn = true;
  return {
    display_name: mockDisplayName,
    account_id: "e4a9c01b8f2341098a77d5c2",
    library_count: mockGames.length,
    installed_count: mockGames.filter((g) => g.installed).length,
    message: `已登录 Epic 账号「${mockDisplayName}」，获取到 ${mockGames.length} 款游戏（预览模式）`,
  };
}

export async function importExistingEpicSession(): Promise<EpicLoginResult> {
  if (isTauriRuntime()) {
    return invoke<EpicLoginResult>("import_existing_epic_session");
  }
  mockLoggedIn = true;
  return {
    display_name: mockDisplayName,
    account_id: "e4a9c01b8f2341098a77d5c2",
    library_count: mockGames.length,
    installed_count: mockGames.filter((g) => g.installed).length,
    message: `已复用 Heroic 会话登录「${mockDisplayName}」（预览模式）`,
  };
}

export async function logoutEpicAccount(): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("logout_epic_account");
  }
  mockLoggedIn = false;
  return { ok: true, message: "已安全退出当前 Epic 账号（预览模式）" };
}

export async function refreshEpicLibrary(
  accountId?: string | null,
  forceRefresh = true,
): Promise<EpicLibraryRefreshResult> {
  if (isTauriRuntime()) {
    return invoke<EpicLibraryRefreshResult>("refresh_epic_library", {
      accountId: accountId ?? null,
      forceRefresh,
    });
  }
  return {
    library_total_count: mockGames.length,
    installed_count: mockGames.filter((g) => g.installed).length,
    in_steam_count: mockGames.filter((g) => g.in_steam).length,
    refreshed_at: new Date().toISOString(),
    message: `已刷新 Epic 游戏库，共 ${mockGames.length} 款游戏（预览模式）`,
  };
}

// Preserve recently seen images across section unmounts without retaining an entire
// library of base64 strings. The disk cache remains authoritative after eviction.
const recentCovers = new Map<string, string>();
const COVER_CHAR_LIMIT = 16 * 1024 * 1024;
let coverChars = 0;

function rememberCover(app: string, url: string) {
  coverChars -= recentCovers.get(app)?.length ?? 0;
  recentCovers.delete(app);
  recentCovers.set(app, url);
  coverChars += url.length;
  while (coverChars > COVER_CHAR_LIMIT || recentCovers.size > 72) {
    const oldest = recentCovers.keys().next().value;
    if (oldest === undefined) break;
    coverChars -= recentCovers.get(oldest)!.length;
    recentCovers.delete(oldest);
  }
}

export function clearRecentEpicCovers() {
  recentCovers.clear();
  coverChars = 0;
}

export function streamEpicCards(
  appNames: string[],
  force: boolean,
  receive: (event: EpicCardEvent) => void,
  onError: () => void,
): () => void {
  let live = true;
  const send = (event: EpicCardEvent) => {
    if (!live) return;
    if (event.kind === "cover" && event.data_url) rememberCover(event.app_name, event.data_url);
    receive(event);
  };
  const cachedCovers: string[] = [];
  if (!force) {
    for (const app_name of appNames) {
      const data_url = recentCovers.get(app_name);
      if (data_url) {
        cachedCovers.push(app_name);
        send({ kind: "cover", app_name, data_url });
      }
    }
  }
  if (!isTauriRuntime()) {
    const preview: Record<string, EpicDeckRating["status"]> = {
      Catnip: "verified", Min: "verified", Cyber2077: "verified",
      "9d2d0eb64d5c44529cece33fe2a46482": "unsupported",
      aw2_alanwake2: "unmatched",
    };
    for (const app_name of appNames) {
      if (!cachedCovers.includes(app_name)) {
        send({ kind: "cover", app_name, data_url: MOCK_COVER_DATA_URLS[app_name] ?? null });
      }
      const rating = { status: preview[app_name] ?? "unknown", appid: null, name: null, checked_at: "" };
      send({ kind: "deck", app_name, rating });
    }
    return () => { live = false; };
  }
  const onEvent = new Channel<EpicCardEvent>(send);
  void invoke("stream_epic_cards", { appNames, cachedCovers, force, onEvent }).catch(() => {
    if (live) onError();
  });
  return () => {
    live = false;
    void invoke("cancel_epic_cards", { channelId: onEvent.id }).catch(() => {});
  };
}

export async function inspectEpicGameSize(
  appName: string,
  installBaseDir?: string | null,
  withDlcs = false,
): Promise<EpicGameSizeInfo> {
  if (isTauriRuntime()) {
    return invoke<EpicGameSizeInfo>("inspect_epic_game_size", {
      appName,
      installBaseDir: installBaseDir ?? null,
      withDlcs,
    });
  }
  const g = mockGames.find((x) => x.app_name === appName);
  const targetDir = installBaseDir ?? mockInstallBaseDir;
  const dlcExtra = withDlcs ? 18 * 1024 * 1024 * 1024 : 0;
  const dlBytes = 32 * 1024 * 1024 * 1024 + Math.round(dlcExtra * 0.7);
  const instBytes = 58 * 1024 * 1024 * 1024 + dlcExtra;
  const freeBytes = targetDir.includes("mmcblk0p1")
    ? 348 * 1024 * 1024 * 1024
    : 215 * 1024 * 1024 * 1024;
  return {
    app_name: appName,
    app_title: g?.zh_title || g?.app_title || appName,
    download_size_bytes: dlBytes,
    install_size_bytes: instBytes,
    target_dir: targetDir,
    target_free_bytes: freeBytes,
    space_sufficient: freeBytes >= instBytes + 512 * 1024 * 1024,
    message: "目标磁盘剩余空间充足，可以开始下载安装（预览模式）",
  };
}

export async function startEpicGameInstall(req: EpicInstallGameReq): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("start_epic_game_install", { req });
  }
  const target = mockGames.find((g) => g.app_name === req.app_name);
  if (target) {
    target.installed = true;
    target.install_path = `${req.install_base_dir ?? mockInstallBaseDir}/${target.app_name}`;
    target.install_size_bytes = 58 * 1024 * 1024 * 1024;
    target.executable_rel = `${target.app_name}.exe`;
    target.executable_abs = `${target.install_path}/${target.executable_rel}`;
    target.executable_exists = true;
    target.installed_version = target.build_version;
    if (req.auto_add_to_steam) {
      target.in_steam = true;
      target.steam_appid_u32 = 3012345678;
      target.steam_rungameid = 12937927762467946496;
      target.steam_uri = "steam://rungameid/12937927762467946496";
      target.steam_proton_tool = req.proton_tool ?? mockPreferredProton;
      target.steam_artwork_synced = true;
      target.steam_shortcut_healthy = true;
    }
  }
  mockGameProgress = {
    active: false,
    app_name: req.app_name,
    app_title: target?.app_title ?? req.app_name,
    operation: "install",
    stage: "done",
    percent: 100,
    downloaded_mib: 32768,
    written_mib: 59392,
    download_size_bytes: 32 * 1024 * 1024 * 1024,
    install_size_bytes: 58 * 1024 * 1024 * 1024,
    download_speed: "48.2 MiB/s",
    eta: "00:00:00",
    running_for: "00:01:12",
    current_item: 512,
    total_items: 512,
    message: `《${target?.app_title ?? req.app_name}》已下载并添加到 Steam 游戏库（预览模式）`,
    error: null,
    completed_steam_sync: req.auto_add_to_steam,
  };
  return { ok: true, message: mockGameProgress.message };
}

export async function getEpicGameTaskProgress(): Promise<EpicGameTaskProgress> {
  if (isTauriRuntime()) {
    return invoke<EpicGameTaskProgress>("get_epic_game_task_progress");
  }
  return { ...mockGameProgress };
}

export async function cancelEpicGameTask(): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("cancel_epic_game_task");
  }
  mockGameProgress.active = false;
  mockGameProgress.stage = "cancelled";
  return { ok: true, message: "已暂停下载（断点续传数据已保留）" };
}

export async function startEpicGameMaintenance(
  appName: string,
  mode: "update" | "verify",
): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("start_epic_game_maintenance", { appName, mode });
  }
  const target = mockGames.find((g) => g.app_name === appName);
  if (target && mode === "update") {
    target.update_available = false;
    target.installed_version = target.build_version;
  }
  return {
    ok: true,
    message: `已完成《${target?.app_title ?? appName}》${mode === "update" ? "更新" : "校验修复"}（预览模式）`,
  };
}

export async function syncEpicGameSaves(
  appName: string,
  accountId?: string | null,
): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("sync_epic_game_saves", {
      appName,
      accountId: accountId ?? null,
    });
  }
  return { ok: true, message: `已完成云存档同步（预览模式）` };
}

export async function uninstallEpicGame(params: {
  appName: string;
  removeSteamShortcut: boolean;
  accountId?: string | null;
  restartSteam: boolean;
}): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("uninstall_epic_game", {
      appName: params.appName,
      removeSteamShortcut: params.removeSteamShortcut,
      accountId: params.accountId ?? null,
      restartSteam: params.restartSteam,
    });
  }
  const target = mockGames.find((g) => g.app_name === params.appName);
  if (target) {
    target.installed = false;
    target.install_path = null;
    target.install_size_bytes = 0;
    target.executable_abs = null;
    target.executable_exists = false;
    if (params.removeSteamShortcut) {
      target.in_steam = false;
      target.steam_appid_u32 = null;
      target.steam_rungameid = null;
      target.steam_uri = null;
      target.steam_artwork_synced = false;
    }
  }
  return { ok: true, message: "已卸载游戏（预览模式）" };
}

export async function syncEpicGameToSteam(
  req: EpicSteamSyncRequest,
): Promise<EpicSteamSyncResult> {
  if (isTauriRuntime()) {
    return invoke<EpicSteamSyncResult>("sync_epic_game_to_steam", { req });
  }
  const target = mockGames.find((g) => g.app_name === req.app_name);
  if (target) {
    target.in_steam = true;
    target.steam_appid_u32 = target.steam_appid_u32 ?? 3098765432;
    target.steam_rungameid = target.steam_rungameid ?? 13309096444606939136;
    target.steam_uri = target.steam_uri ?? "steam://rungameid/13309096444606939136";
    target.steam_proton_tool = req.proton_tool ?? mockPreferredProton;
    target.steam_artwork_synced = req.sync_artwork;
    target.steam_shortcut_healthy = true;
    target.steam_issues = [];
  }
  return {
    app_name: req.app_name,
    app_title: target?.app_title ?? req.app_name,
    appid_u32: 3098765432,
    rungameid: 13309096444606939136,
    steam_uri: "steam://rungameid/13309096444606939136",
    proton_tool: req.proton_tool ?? mockPreferredProton,
    artwork_files_written: req.sync_artwork ? 4 : 0,
    steam_restarted: req.restart_steam,
    message: `已将《${target?.app_title ?? req.app_name}》添加到 Steam 游戏库，切换游戏模式即可游玩（预览模式）`,
  };
}

export async function syncAllInstalledEpicToSteam(params: {
  accountId?: string | null;
  protonTool?: string | null;
  restartSteam: boolean;
}): Promise<EpicBatchSteamSyncResult> {
  if (isTauriRuntime()) {
    return invoke<EpicBatchSteamSyncResult>("sync_all_installed_epic_to_steam", {
      accountId: params.accountId ?? null,
      protonTool: params.protonTool ?? null,
      restartSteam: params.restartSteam,
    });
  }
  let count = 0;
  for (const g of mockGames) {
    if (g.installed) {
      g.in_steam = true;
      g.steam_proton_tool = params.protonTool ?? mockPreferredProton;
      g.steam_artwork_synced = true;
      g.steam_shortcut_healthy = true;
      g.steam_issues = [];
      count++;
    }
  }
  return {
    synced_count: count,
    failed_games: [],
    artwork_files_written: count * 4,
    steam_restarted: params.restartSteam,
    message: `已一键将全部 ${count} 款已装 Epic 游戏同步至 Steam 游戏库（预览模式）`,
  };
}

export async function removeEpicGameFromSteam(params: {
  appName: string;
  accountId?: string | null;
  restartSteam: boolean;
}): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("remove_epic_game_from_steam", {
      appName: params.appName,
      accountId: params.accountId ?? null,
      restartSteam: params.restartSteam,
    });
  }
  const target = mockGames.find((g) => g.app_name === params.appName);
  if (target) {
    target.in_steam = false;
    target.steam_appid_u32 = null;
    target.steam_rungameid = null;
    target.steam_uri = null;
    target.steam_artwork_synced = false;
  }
  return { ok: true, message: "已从 Steam 游戏库移除快捷方式与封面素材（预览模式）" };
}

export async function launchEpicGameViaSteam(
  appName: string,
  accountId?: string | null,
): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("launch_epic_game_via_steam", {
      appName,
      accountId: accountId ?? null,
    });
  }
  const target = mockGames.find((g) => g.app_name === appName);
  return {
    ok: true,
    message: `已通过 Steam 启动《${target?.app_title ?? appName}》（预览模式）`,
  };
}

export async function updateEpicSettings(
  req: EpicSettingsUpdateReq,
): Promise<EpicPersistedConfig> {
  if (isTauriRuntime()) {
    return invoke<EpicPersistedConfig>("update_epic_settings", { req });
  }
  if (req.install_base_dir) mockInstallBaseDir = req.install_base_dir;
  if (typeof req.auto_add_to_steam === "boolean") mockAutoAddToSteam = req.auto_add_to_steam;
  if (req.preferred_proton_tool) mockPreferredProton = req.preferred_proton_tool;
  return {
    install_base_dir: mockInstallBaseDir,
    auto_add_to_steam: mockAutoAddToSteam,
    preferred_proton_tool: mockPreferredProton,
    managed_steam_account_id: "123456789",
  };
}

export async function pickEpicInstallDir(currentDir?: string | null): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("pick_epic_install_dir", {
      currentDir: currentDir ?? null,
    });
  }
  return "/run/media/mmcblk0p1/Games/Epic";
}

export async function openEpicFolder(
  target: "install_base" | "runtime" | "game",
  appName?: string | null,
): Promise<EpicActionResult> {
  if (isTauriRuntime()) {
    return invoke<EpicActionResult>("open_epic_folder", {
      target,
      appName: appName ?? null,
    });
  }
  return { ok: true, message: `已在文件管理器打开目录（预览模式）` };
}
