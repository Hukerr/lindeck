import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import type { ProtonToolOption } from "./games_api";

export type { ProtonToolOption };

// ==================== Exact Tauri IPC Types (1:1 with core/software.rs) ====================

export type SoftwareKind =
  | "windows_exe"
  | "windows_msi"
  | "linux_appimage"
  | "linux_flatpak"
  | "web_app"
  | "native_executable";

export type RuntimeKind =
  | "steam_proton"
  | "umu_proton"
  | "system_wine"
  | "flatpak"
  | "chromium_app"
  | "native";

export type RenderMode = "auto" | "disable_video_decode" | "disable_gpu" | "wine_d3d";

export type SoftwareMode = "windows" | "webapp";
export type SoftwareCacheTarget = "installer" | "webapp";
export type SoftwareFolderKind = "root" | "prefix" | "downloads" | "logs" | "backups" | "webapp";

export interface SoftwareBrowserOption {
  id: string;
  label: string;
  kind: "flatpak" | "native" | string;
  installed: boolean;
  recommended: boolean;
  exec_hint: string;
  profile_dir: string;
}

export interface SoftwareDownloadProgress {
  active: boolean;
  app_id: string;
  stage:
    | "idle"
    | "checking_version"
    | "downloading"
    | "verifying"
    | "done"
    | "error"
    | string;
  version: string | null;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
}

export interface SoftwareHostDiagnostics {
  session_type: "wayland" | "x11" | "unknown" | string;
  fcitx5_running: boolean;
  fcitx5_status: string;
  available_zh_locale: string | null;
  effective_utf8_locale: string;
  cjk_sans_font: string | null;
  cjk_serif_font: string | null;
  cjk_font_files: string[];
  steamos_immutable: boolean;
  notes: string[];
}

export interface SoftwareStorageSummary {
  installer_cache_bytes: number;
  windows_prefix_bytes: number;
  windows_logs_bytes: number;
  windows_backups_bytes: number;
  webapp_profile_bytes: number;
  webapp_cache_bytes: number;
  free_bytes: number;
  total_bytes: number;
}

export interface WindowsDisplaySettings {
  hide_title_bar: boolean;
  fit_work_area: boolean;
  scale_percent: 80 | 90 | 100 | null;
}

export const DEFAULT_WINDOWS_DISPLAY: WindowsDisplaySettings = {
  hide_title_bar: false,
  fit_work_area: false,
  scale_percent: null,
};

export interface SoftwareProfile {
  app_id: string;
  default_mode: "windows" | "webapp" | string;
  proton_tool_id: string | null;
  windows_display: WindowsDisplaySettings;
  render_mode: RenderMode;
  enable_in_process_gpu: boolean;
  enable_proton_log: boolean;
  enable_fcitx_xim: boolean;
  preferred_browser_id: string | null;
  webapp_experimental_vaapi: boolean;
  detected_exe_path: string | null;
  installer_version: string | null;
  installer_sha256: string | null;
  installer_path: string | null;
  last_launch_status: string | null;
  last_launch_at: string | null;
  playback_verified: boolean;
}

export interface SoftwareWindowsCandidate {
  path: string;
  file_name: string;
  source: "registry_uninstall" | "shortcut_lnk" | "standard_dir" | "manual" | string;
  size_bytes: number;
}

export interface SoftwareShortcutInfo {
  desktop_path: string;
  menu_path: string;
  desktop_exists: boolean;
  menu_exists: boolean;
  wm_class: string;
}

export interface SoftwareWindowsModeState {
  installer_downloaded: boolean;
  installer_path: string;
  installer_version: string | null;
  installer_sha256: string | null;
  installer_size_bytes: number;
  prefix_exists: boolean;
  prefix_initialized: boolean;
  prefix_dir: string;
  fonts_configured: boolean;
  installed: boolean;
  installed_version: string | null;
  exe_path: string | null;
  candidates: SoftwareWindowsCandidate[];
  selected_proton_id: string | null;
  selected_proton_name: string | null;
  matched_runtime_name: string | null;
  matched_runtime_installed: boolean;
  wrapper_path: string;
  wrapper_exists: boolean;
  shortcut: SoftwareShortcutInfo;
  logs_dir: string;
  latest_log_path: string | null;
  running_now: boolean;
}

export interface SoftwareWebAppModeState {
  available: boolean;
  selected_browser_id: string | null;
  selected_browser_label: string | null;
  browser_kind: string;
  profile_dir: string;
  profile_exists: boolean;
  target_url: string;
  diagnostics_url: string;
  shortcut: SoftwareShortcutInfo;
  running_now: boolean;
}

export interface SoftwareAppOverview {
  id: string;
  name: string;
  english_name: string;
  category: string;
  official_homepage: string;
  summary: string;
  official_source_label: string;
  roadmap_only: boolean;
  planned_modes: string[];
  profile: SoftwareProfile;
  windows: SoftwareWindowsModeState;
  webapp: SoftwareWebAppModeState;
  storage: SoftwareStorageSummary;
  warnings: string[];
}

export interface SoftwareHubOverview {
  apps: SoftwareAppOverview[];
  proton_tools: ProtonToolOption[];
  browsers: SoftwareBrowserOption[];
  diagnostics: SoftwareHostDiagnostics;
  software_root_dir: string;
  free_bytes: number;
  total_bytes: number;
}

export interface SoftwareDownloadResult {
  app_id: string;
  version: string | null;
  url: string;
  file_path: string;
  sha256: string;
  size_bytes: number;
  reused_cached: boolean;
  message: string;
}

export interface SoftwareProfileUpdateReq {
  app_id: string;
  default_mode?: "windows" | "webapp" | null;
  proton_tool_id?: string | null;
  windows_display?: WindowsDisplaySettings;
  render_mode?: RenderMode | null;
  enable_in_process_gpu?: boolean | null;
  enable_proton_log?: boolean | null;
  enable_fcitx_xim?: boolean | null;
  preferred_browser_id?: string | null;
  webapp_experimental_vaapi?: boolean | null;
  detected_exe_path?: string | null;
  playback_verified?: boolean | null;
}

export interface SoftwareLaunchResult {
  app_id: string;
  mode: string;
  command_summary: string;
  fallback_suggested: boolean;
  message: string;
}

export interface SoftwareActionResult {
  app_id: string;
  freed_bytes: number;
  affected_path: string;
  message: string;
}

// ==================== Stateful Preview-Mode Fixtures (!isTauriRuntime) ====================

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

const MOCK_SOFTWARE_ROOT = "/home/deck/.local/share/lindeck/software";
const MOCK_BILI_ROOT = `${MOCK_SOFTWARE_ROOT}/bilibili`;
const MOCK_BILI_PREFIX = `${MOCK_BILI_ROOT}/prefix`;
const MOCK_BILI_INSTALLER = `${MOCK_BILI_ROOT}/downloads/bilibili-setup-v1.21.1.exe`;
const MOCK_BILI_EXE = `${MOCK_BILI_PREFIX}/pfx/drive_c/Program Files/bilibili/哔哩哔哩.exe`;
const MOCK_BILI_WRAPPER = `${MOCK_BILI_ROOT}/launch-windows.sh`;
const MOCK_BILI_LOGS = `${MOCK_BILI_ROOT}/logs`;
const MOCK_BILI_SHA256 =
  "9f4e2a8c61b70d3e4f9a1c82b5e71d04c8a2f6e13b7d94a0c5e28f4b1a6c3d72";
const MOCK_FREE_BYTES = 164_926_744_166;
const MOCK_TOTAL_BYTES = 472_000_000_000;

const MOCK_PROTON_TOOLS: ProtonToolOption[] = [
  {
    tool_id: "proton_9",
    display_name: "Proton 9.0",
    source: "valve_builtin",
    installed: true,
    recommended: true,
    install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton 9.0",
    steam_appid: 2805730,
    notes: "Valve 官方长期稳定分支，对 Electron / CEF Windows 桌面客户端兼容性稳健（匹配 Sniper）",
  },
  {
    tool_id: "proton_experimental",
    display_name: "Proton Experimental",
    source: "valve_builtin",
    installed: true,
    recommended: false,
    install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton - Experimental",
    steam_appid: 1493710,
    notes: "Valve 官方滚动测试分支，含较新媒体解码与图形层修复（匹配 Sniper）",
  },
  {
    tool_id: "proton_10",
    display_name: "Proton 10.0",
    source: "valve_builtin",
    installed: true,
    recommended: false,
    install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton 10.0",
    steam_appid: 3658110,
    notes: "Valve 官方新一代稳定分支（匹配 Sniper）",
  },
  {
    tool_id: "GE-Proton9-27",
    display_name: "GE-Proton9-27",
    source: "custom_compat_tool",
    installed: true,
    recommended: false,
    install_path: "/home/deck/.local/share/Steam/compatibilitytools.d/GE-Proton9-27",
    steam_appid: null,
    notes: "社区维护 GE-Proton，内置丰富 H.264/AAC 编解码补丁（匹配 Sniper）",
  },
];

const MOCK_BROWSERS: SoftwareBrowserOption[] = [
  {
    id: "com.microsoft.Edge",
    label: "Microsoft Edge (Flatpak)",
    kind: "flatpak",
    installed: true,
    recommended: true,
    exec_hint: "flatpak run com.microsoft.Edge",
    profile_dir: "/home/deck/.var/app/com.microsoft.Edge/config/lindeck-bilibili",
  },
  {
    id: "com.google.Chrome",
    label: "Google Chrome (Flatpak)",
    kind: "flatpak",
    installed: true,
    recommended: false,
    exec_hint: "flatpak run com.google.Chrome",
    profile_dir: "/home/deck/.var/app/com.google.Chrome/config/lindeck-bilibili",
  },
  {
    id: "org.chromium.Chromium",
    label: "Chromium (Flatpak)",
    kind: "flatpak",
    installed: false,
    recommended: false,
    exec_hint: "flatpak run org.chromium.Chromium",
    profile_dir: "/home/deck/.var/app/org.chromium.Chromium/config/lindeck-bilibili",
  },
];

const MOCK_DIAGNOSTICS: SoftwareHostDiagnostics = {
  session_type: "x11",
  fcitx5_running: true,
  fcitx5_status: "运行中（Fcitx5 中文输入法就绪）",
  available_zh_locale: "zh_CN.UTF-8",
  effective_utf8_locale: "zh_CN.UTF-8",
  cjk_sans_font: "Noto Sans CJK SC",
  cjk_serif_font: "Noto Serif CJK SC",
  cjk_font_files: [
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSerifCJK-Regular.ttc",
  ],
  steamos_immutable: true,
  notes: [
    "SteamOS 3.6 OLED 只读系统分区完整保留，全部容器与配置均位于用户目录 ~/.local/share/lindeck/software。",
  ],
};

let mockBiliProfile: SoftwareProfile = {
  app_id: "bilibili",
  default_mode: "windows",
  proton_tool_id: "proton_9",
  windows_display: { ...DEFAULT_WINDOWS_DISPLAY },
  render_mode: "auto",
  enable_in_process_gpu: false,
  enable_proton_log: false,
  enable_fcitx_xim: true,
  preferred_browser_id: "com.microsoft.Edge",
  webapp_experimental_vaapi: false,
  detected_exe_path: MOCK_BILI_EXE,
  installer_version: "v1.21.1",
  installer_sha256: MOCK_BILI_SHA256,
  installer_path: MOCK_BILI_INSTALLER,
  last_launch_status: "ok",
  last_launch_at: new Date(Date.now() - 16 * 60 * 1000).toISOString(),
  playback_verified: true,
};

let mockBiliWindows: SoftwareWindowsModeState = {
  installer_downloaded: true,
  installer_path: MOCK_BILI_INSTALLER,
  installer_version: "v1.21.1",
  installer_sha256: MOCK_BILI_SHA256,
  installer_size_bytes: 148_291_584,
  prefix_exists: true,
  prefix_initialized: true,
  prefix_dir: MOCK_BILI_PREFIX,
  fonts_configured: true,
  installed: true,
  installed_version: "1.20.0",
  exe_path: MOCK_BILI_EXE,
  candidates: [
    {
      path: MOCK_BILI_EXE,
      file_name: "哔哩哔哩.exe",
      source: "registry_uninstall",
      size_bytes: 162_418_688,
    },
  ],
  selected_proton_id: "proton_9",
  selected_proton_name: "Proton 9.0",
  matched_runtime_name: "Steam Linux Runtime 3.0 (sniper)",
  matched_runtime_installed: true,
  wrapper_path: MOCK_BILI_WRAPPER,
  wrapper_exists: true,
  shortcut: {
    desktop_path: "/home/deck/Desktop/哔哩哔哩 (Windows).desktop",
    menu_path: "/home/deck/.local/share/applications/lindeck-software-bilibili-windows.desktop",
    desktop_exists: true,
    menu_exists: true,
    wm_class: "bilibili.exe",
  },
  logs_dir: MOCK_BILI_LOGS,
  latest_log_path: `${MOCK_BILI_LOGS}/proton-bilibili-latest.log`,
  running_now: false,
};

let mockBiliWebapp: SoftwareWebAppModeState = {
  available: true,
  selected_browser_id: "com.microsoft.Edge",
  selected_browser_label: "Microsoft Edge (Flatpak)",
  browser_kind: "flatpak",
  profile_dir: "/home/deck/.var/app/com.microsoft.Edge/config/lindeck-bilibili",
  profile_exists: true,
  target_url: "https://www.bilibili.com",
  diagnostics_url: "edge://media-internals",
  shortcut: {
    desktop_path: "/home/deck/Desktop/哔哩哔哩 (独立窗口).desktop",
    menu_path: "/home/deck/.local/share/applications/lindeck-software-bilibili-webapp.desktop",
    desktop_exists: false,
    menu_exists: true,
    wm_class: "bilibili-webapp",
  },
  running_now: false,
};

let mockBiliStorage: SoftwareStorageSummary = {
  installer_cache_bytes: 148_291_584,
  windows_prefix_bytes: 912_680_550,
  windows_logs_bytes: 14_820_000,
  windows_backups_bytes: 42_180_000,
  webapp_profile_bytes: 186_420_000,
  webapp_cache_bytes: 78_640_000,
  free_bytes: MOCK_FREE_BYTES,
  total_bytes: MOCK_TOTAL_BYTES,
};

let mockDownloadProgress: SoftwareDownloadProgress = {
  active: false,
  app_id: "bilibili",
  stage: "idle",
  version: "v1.21.1",
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  message: "",
};

function mockMatchedRuntimeForProton(protonId: string | null): string {
  const lower = (protonId ?? "").toLowerCase();
  if (lower.includes("proton_7") || lower.includes("soldier")) {
    return "Steam Linux Runtime 2.0 (soldier)";
  }
  if (lower.includes("proton_11")) {
    return "Steam Linux Runtime 4.0 (slr4)";
  }
  return "Steam Linux Runtime 3.0 (sniper)";
}

function makeEmptyRoadmapApp(spec: {
  id: string;
  name: string;
  english_name: string;
  category: string;
  official_homepage: string;
  summary: string;
  official_source_label: string;
  planned_modes: string[];
}): SoftwareAppOverview {
  return {
    id: spec.id,
    name: spec.name,
    english_name: spec.english_name,
    category: spec.category,
    official_homepage: spec.official_homepage,
    summary: spec.summary,
    official_source_label: spec.official_source_label,
    roadmap_only: true,
    planned_modes: spec.planned_modes,
    profile: {
      app_id: spec.id,
      default_mode: "webapp",
      proton_tool_id: null,
      windows_display: { ...DEFAULT_WINDOWS_DISPLAY },
      render_mode: "auto",
      enable_in_process_gpu: false,
      enable_proton_log: false,
      enable_fcitx_xim: true,
      preferred_browser_id: null,
      webapp_experimental_vaapi: false,
      detected_exe_path: null,
      installer_version: null,
      installer_sha256: null,
      installer_path: null,
      last_launch_status: null,
      last_launch_at: null,
      playback_verified: false,
    },
    windows: {
      installer_downloaded: false,
      installer_path: "",
      installer_version: null,
      installer_sha256: null,
      installer_size_bytes: 0,
      prefix_exists: false,
      prefix_initialized: false,
      prefix_dir: "",
      fonts_configured: false,
      installed: false,
      installed_version: null,
      exe_path: null,
      candidates: [],
      selected_proton_id: null,
      selected_proton_name: null,
      matched_runtime_name: null,
      matched_runtime_installed: false,
      wrapper_path: "",
      wrapper_exists: false,
      shortcut: {
        desktop_path: "",
        menu_path: "",
        desktop_exists: false,
        menu_exists: false,
        wm_class: spec.id,
      },
      logs_dir: "",
      latest_log_path: null,
      running_now: false,
    },
    webapp: {
      available: false,
      selected_browser_id: null,
      selected_browser_label: null,
      browser_kind: "",
      profile_dir: "",
      profile_exists: false,
      target_url: spec.official_homepage,
      diagnostics_url: "",
      shortcut: {
        desktop_path: "",
        menu_path: "",
        desktop_exists: false,
        menu_exists: false,
        wm_class: spec.id,
      },
      running_now: false,
    },
    storage: {
      installer_cache_bytes: 0,
      windows_prefix_bytes: 0,
      windows_logs_bytes: 0,
      windows_backups_bytes: 0,
      webapp_profile_bytes: 0,
      webapp_cache_bytes: 0,
      free_bytes: MOCK_FREE_BYTES,
      total_bytes: MOCK_TOTAL_BYTES,
    },
    warnings: [],
  };
}

const MOCK_ROADMAP_APPS: SoftwareAppOverview[] = [
  makeEmptyRoadmapApp({
    id: "qq",
    name: "QQ",
    english_name: "Tencent QQ",
    category: "即时通讯",
    official_homepage: "https://im.qq.com/linuxqq/index.shtml",
    summary: "官方 Linux 原生客户端托管、Fcitx5 中文输入法与桌面托盘适配规划中。",
    official_source_label: "腾讯官方 Linux 发行源",
    planned_modes: ["Linux 原生 AppImage", "Flatpak 沙盒"],
  }),
  makeEmptyRoadmapApp({
    id: "wechat",
    name: "微信",
    english_name: "WeChat",
    category: "即时通讯",
    official_homepage: "https://linux.weixin.qq.com/",
    summary: "官方原生 Linux 微信便携目录托管、高分屏缩放与文件传输目录映射规划中。",
    official_source_label: "微信官方 Linux 源",
    planned_modes: ["Linux 原生包", "独立配置隔离"],
  }),
  makeEmptyRoadmapApp({
    id: "netease-cloud-music",
    name: "网易云音乐",
    english_name: "NetEase Cloud Music",
    category: "影音娱乐",
    official_homepage: "https://music.163.com/",
    summary: "支持 Windows 官方客户端（独立 Proton 容器）与网页独立窗口双模式托管规划中。",
    official_source_label: "网易云音乐官方源",
    planned_modes: ["Windows 客户端", "网页独立窗口"],
  }),
  makeEmptyRoadmapApp({
    id: "wps-office",
    name: "WPS Office",
    english_name: "WPS Office",
    category: "文档办公",
    official_homepage: "https://linux.wps.cn/",
    summary: "官方 Linux 办公套件便携配置、Noto CJK 字体映射与 PDF/文档关联规划中。",
    official_source_label: "金山 WPS 官方源",
    planned_modes: ["Flatpak 办公套件", "中文排版字体"],
  }),
];

function buildMockOverview(): SoftwareHubOverview {
  const bilibiliApp: SoftwareAppOverview = {
    id: "bilibili",
    name: "哔哩哔哩",
    english_name: "Bilibili",
    category: "影音娱乐",
    official_homepage: "https://app.bilibili.com/",
    summary:
      "支持 Windows 官方客户端（Proton 独立容器 · 本地缓存）与原生 Linux 网页独立窗口双模式运行，互不干扰、随时一键切换。",
    official_source_label: "官方直连 (api.bilibili.com / dl.hdslb.com)",
    roadmap_only: false,
    planned_modes: ["Windows 官方客户端", "网页独立窗口"],
    profile: { ...mockBiliProfile },
    windows: {
      ...mockBiliWindows,
      candidates: mockBiliWindows.candidates.map((c) => ({ ...c })),
      shortcut: { ...mockBiliWindows.shortcut },
    },
    webapp: {
      ...mockBiliWebapp,
      shortcut: { ...mockBiliWebapp.shortcut },
    },
    storage: { ...mockBiliStorage },
    warnings: [],
  };

  return {
    apps: [bilibiliApp, ...MOCK_ROADMAP_APPS.map((a) => ({ ...a }))],
    proton_tools: MOCK_PROTON_TOOLS.map((p) => ({ ...p })),
    browsers: MOCK_BROWSERS.map((b) => ({ ...b })),
    diagnostics: {
      ...MOCK_DIAGNOSTICS,
      cjk_font_files: [...MOCK_DIAGNOSTICS.cjk_font_files],
      notes: [...MOCK_DIAGNOSTICS.notes],
    },
    software_root_dir: MOCK_SOFTWARE_ROOT,
    free_bytes: MOCK_FREE_BYTES,
    total_bytes: MOCK_TOTAL_BYTES,
  };
}

// ==================== Public IPC Wrappers ====================

export async function inspectSoftwareHub(): Promise<SoftwareHubOverview> {
  if (isTauriRuntime()) {
    return invoke<SoftwareHubOverview>("inspect_software_hub");
  }
  await delay(110);
  return buildMockOverview();
}

// The Windows product version may append a fourth, internal build number.
export function compareClientVersions(installed: string | null, latest: string | null): number | null {
  const parts = (value: string | null) => {
    if (!value || !/^v?\d+\.\d+\.\d+(?:\.\d+)?$/i.test(value)) return null;
    const numbers = value.replace(/^v/i, "").split(".").map(Number);
    if (numbers.some((n) => n > 65535) || numbers.slice(0, 3).every((n) => n === 0)) return null;
    return numbers;
  };
  const local = parts(installed);
  const remote = parts(latest);
  if (!local || !remote) return null;
  return local[0] - remote[0] || local[1] - remote[1] || local[2] - remote[2];
}

export async function checkSoftwareUpdate(appId: string): Promise<string> {
  if (isTauriRuntime()) return invoke<string>("check_software_update", { appId });
  await delay(300);
  return "v1.21.1";
}

export async function getSoftwareDownloadProgress(): Promise<SoftwareDownloadProgress> {
  if (isTauriRuntime()) {
    return invoke<SoftwareDownloadProgress>("get_software_download_progress");
  }
  return { ...mockDownloadProgress };
}

export async function downloadSoftwareInstaller(
  appId: string,
  forceRedownload = false,
  updateTarget: string | null = null,
): Promise<SoftwareDownloadResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareDownloadResult>("download_software_installer", {
      appId,
      forceRedownload,
      updateTarget,
    });
  }

  const totalBytes = 148_291_584;
  if (!forceRedownload && mockBiliWindows.installer_downloaded) {
    mockDownloadProgress = {
      active: false,
      app_id: appId,
      stage: "done",
      version: "v1.21.1",
      downloaded_bytes: totalBytes,
      total_bytes: totalBytes,
      percent: 100,
      message: "已复用安装包 v1.21.1（SHA-256 与本地下载记录一致）",
    };
    await delay(180);
    return {
      app_id: appId,
      version: "v1.21.1",
      url: "https://dl.hdslb.com/mobile/pack/bili_win/bilibili-setup-v1.21.1.exe",
      file_path: MOCK_BILI_INSTALLER,
      sha256: MOCK_BILI_SHA256,
      size_bytes: totalBytes,
      reused_cached: true,
      message: "已复用本地官方安装包 v1.21.1（校验完整，预览模式）",
    };
  }

  mockDownloadProgress = {
    active: true,
    app_id: appId,
    stage: "checking_version",
    version: null,
    downloaded_bytes: 0,
    total_bytes: totalBytes,
    percent: 8,
    message: "正在向 api.bilibili.com 查询官方最新 Windows 安装包版本…",
  };
  await delay(320);

  mockDownloadProgress = {
    active: true,
    app_id: appId,
    stage: "downloading",
    version: "v1.21.1",
    downloaded_bytes: Math.round(totalBytes * 0.48),
    total_bytes: totalBytes,
    percent: 48,
    message: "正在从官方 CDN (dl.hdslb.com) 下载 bilibili-setup-v1.21.1.exe…",
  };
  await delay(520);

  mockDownloadProgress = {
    active: true,
    app_id: appId,
    stage: "verifying",
    version: "v1.21.1",
    downloaded_bytes: totalBytes,
    total_bytes: totalBytes,
    percent: 92,
    message: "正在检查安装器 PE 文件头并记录 SHA-256…",
  };
  await delay(300);

  mockBiliWindows = {
    ...mockBiliWindows,
    installer_downloaded: true,
    installer_path: MOCK_BILI_INSTALLER,
    installer_version: "v1.21.1",
    installer_sha256: MOCK_BILI_SHA256,
    installer_size_bytes: totalBytes,
  };
  mockBiliProfile = {
    ...mockBiliProfile,
    installer_version: "v1.21.1",
    installer_sha256: MOCK_BILI_SHA256,
    installer_path: MOCK_BILI_INSTALLER,
  };
  mockBiliStorage = {
    ...mockBiliStorage,
    installer_cache_bytes: totalBytes,
  };
  mockDownloadProgress = {
    active: false,
    app_id: appId,
    stage: "done",
    version: "v1.21.1",
    downloaded_bytes: totalBytes,
    total_bytes: totalBytes,
    percent: 100,
    message: "官方安装包 v1.21.1 下载完成，已记录本地 SHA-256",
  };

  return {
    app_id: appId,
    version: "v1.21.1",
    url: "https://dl.hdslb.com/mobile/pack/bili_win/bilibili-setup-v1.21.1.exe",
    file_path: MOCK_BILI_INSTALLER,
    sha256: MOCK_BILI_SHA256,
    size_bytes: totalBytes,
    reused_cached: false,
    message: "已从官方 CDN 下载安装器并记录本地 SHA-256（预览模式）",
  };
}

export async function updateSoftwareProfile(
  req: SoftwareProfileUpdateReq,
): Promise<SoftwareProfile> {
  if (isTauriRuntime()) {
    return invoke<SoftwareProfile>("update_software_profile", { req });
  }
  await delay(110);

  if (req.default_mode) {
    mockBiliProfile.default_mode = req.default_mode;
  }
  if (req.proton_tool_id !== undefined && req.proton_tool_id !== null) {
    const toolId = req.proton_tool_id || "proton_9";
    const tool = MOCK_PROTON_TOOLS.find((p) => p.tool_id === toolId);
    mockBiliProfile.proton_tool_id = req.proton_tool_id || null;
    mockBiliWindows.selected_proton_id = toolId;
    mockBiliWindows.selected_proton_name = tool?.display_name ?? toolId;
    mockBiliWindows.matched_runtime_name = mockMatchedRuntimeForProton(toolId);
    mockBiliWindows.matched_runtime_installed = true;
  }
  if (req.windows_display) {
    mockBiliProfile.windows_display = { ...req.windows_display };
  }
  if (req.render_mode) {
    mockBiliProfile.render_mode = req.render_mode;
  }
  if (typeof req.enable_in_process_gpu === "boolean") {
    mockBiliProfile.enable_in_process_gpu = req.enable_in_process_gpu;
  }
  if (typeof req.enable_proton_log === "boolean") {
    mockBiliProfile.enable_proton_log = req.enable_proton_log;
  }
  if (typeof req.enable_fcitx_xim === "boolean") {
    mockBiliProfile.enable_fcitx_xim = req.enable_fcitx_xim;
  }
  if (req.preferred_browser_id !== undefined && req.preferred_browser_id !== null) {
    const browser = MOCK_BROWSERS.find((b) => b.id === req.preferred_browser_id);
    mockBiliProfile.preferred_browser_id = req.preferred_browser_id;
    if (browser) {
      mockBiliWebapp.selected_browser_id = browser.id;
      mockBiliWebapp.selected_browser_label = browser.label;
      mockBiliWebapp.browser_kind = browser.kind;
      mockBiliWebapp.profile_dir = browser.profile_dir;
      mockBiliWebapp.diagnostics_url = browser.id.includes("Edge")
        ? "edge://media-internals"
        : "chrome://media-internals";
    }
  }
  if (typeof req.webapp_experimental_vaapi === "boolean") {
    mockBiliProfile.webapp_experimental_vaapi = req.webapp_experimental_vaapi;
  }
  if (req.detected_exe_path !== undefined && req.detected_exe_path !== null) {
    mockBiliProfile.detected_exe_path = req.detected_exe_path;
    mockBiliWindows.exe_path = req.detected_exe_path;
    mockBiliWindows.installed = Boolean(req.detected_exe_path);
    mockBiliWindows.prefix_exists = true;
    mockBiliWindows.prefix_initialized = true;
  }
  if (typeof req.playback_verified === "boolean") {
    mockBiliProfile.playback_verified = req.playback_verified;
  }

  return { ...mockBiliProfile };
}

export async function applySoftwareCjkFonts(appId: string): Promise<SoftwareActionResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareActionResult>("apply_software_cjk_fonts", { appId });
  }
  await delay(180);
  mockBiliWindows.fonts_configured = true;
  mockBiliWindows.prefix_exists = true;
  mockBiliWindows.prefix_initialized = true;
  return {
    app_id: appId,
    freed_bytes: 0,
    affected_path: `${MOCK_BILI_PREFIX}/pfx/drive_c/windows/Fonts`,
    message: "已将宿主机 Noto Sans / Serif CJK SC 字体映射至 Windows 容器并写入注册表替换规则（预览模式）",
  };
}

let mockPendingInstall: string | null = null;

export async function launchSoftwareInstaller(
  appId: string,
  updateTarget: string | null = null,
): Promise<SoftwareLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareLaunchResult>("launch_software_installer", { appId, updateTarget });
  }
  await delay(180);
  mockPendingInstall = mockBiliWindows.installer_version;
  mockBiliWindows.prefix_exists = true;
  mockBiliWindows.prefix_initialized = true;
  return {
    app_id: appId,
    mode: "windows_installer",
    command_summary: `${mockBiliWindows.selected_proton_name ?? "Proton 9.0"} · ${MOCK_BILI_INSTALLER}`,
    fallback_suggested: false,
    message: updateTarget
      ? "已启动官方升级向导，完成后请重新检测版本（预览模式）"
      : "已在独立 Proton 容器中拉起哔哩哔哩官方安装向导，安装完成后请点击「重新扫描主程序」（预览模式）",
  };
}

export async function rescanSoftwareWindowsExe(
  appId: string,
): Promise<SoftwareWindowsCandidate[]> {
  if (isTauriRuntime()) {
    return invoke<SoftwareWindowsCandidate[]>("rescan_software_windows_exe", { appId });
  }
  await delay(160);
  const candidates: SoftwareWindowsCandidate[] = [
    {
      path: MOCK_BILI_EXE,
      file_name: "哔哩哔哩.exe",
      source: "registry_uninstall",
      size_bytes: 162_418_688,
    },
    {
      path: `${MOCK_BILI_PREFIX}/pfx/drive_c/users/steamuser/AppData/Local/Programs/bilibili/哔哩哔哩.exe`,
      file_name: "哔哩哔哩.exe",
      source: "standard_dir",
      size_bytes: 162_418_688,
    },
  ];
  mockBiliWindows.candidates = candidates;
  mockBiliWindows.installed = true;
  if (mockPendingInstall) {
    mockBiliWindows.installed_version = mockPendingInstall.replace(/^v/i, "");
    mockPendingInstall = null;
  }
  mockBiliWindows.prefix_exists = true;
  mockBiliWindows.prefix_initialized = true;
  mockBiliWindows.exe_path = candidates[0].path;
  mockBiliProfile.detected_exe_path = candidates[0].path;
  return candidates.map((c) => ({ ...c }));
}

export async function pickSoftwareExePath(appId: string): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("pick_software_exe_path", { appId });
  }
  await updateSoftwareProfile({ app_id: appId, detected_exe_path: MOCK_BILI_EXE });
  return MOCK_BILI_EXE;
}

export async function launchSoftwareWindows(
  appId: string,
  diagnosticNoSandbox = false,
): Promise<SoftwareLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareLaunchResult>("launch_software_windows", { appId, diagnosticNoSandbox });
  }
  await delay(180);
  if (!mockBiliWindows.installed || !mockBiliWindows.exe_path) {
    return {
      app_id: appId,
      mode: "windows",
      command_summary: "未定位到 Bilibili.exe",
      fallback_suggested: true,
      message: "尚未在独立容器内找到哔哩哔哩主程序，可先完成安装或改用网页独立窗口打开。",
    };
  }
  mockBiliProfile.last_launch_status = "ok";
  mockBiliProfile.last_launch_at = new Date().toISOString();
  return {
    app_id: appId,
    mode: "windows",
    command_summary: `${mockBiliWindows.selected_proton_name ?? "Proton 9.0"} (${mockBiliProfile.render_mode})`,
    fallback_suggested: false,
    message: `已请求启动 Windows 客户端${diagnosticNoSandbox ? "（仅本次关闭沙盒）" : ""}（预览模式）`,
  };
}

export async function launchSoftwareWebapp(appId: string): Promise<SoftwareLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareLaunchResult>("launch_software_webapp", { appId });
  }
  await delay(140);
  mockBiliWebapp.profile_exists = true;
  mockBiliProfile.last_launch_status = "ok";
  mockBiliProfile.last_launch_at = new Date().toISOString();
  return {
    app_id: appId,
    mode: "webapp",
    command_summary: `${mockBiliWebapp.selected_browser_label ?? "Microsoft Edge"} --app=https://www.bilibili.com`,
    fallback_suggested: false,
    message: `已使用 ${mockBiliWebapp.selected_browser_label ?? "Microsoft Edge"} 打开哔哩哔哩网页独立窗口（独立隔离配置目录，预览模式）`,
  };
}

export async function launchSoftwareWebappDiagnostics(
  appId: string,
): Promise<SoftwareLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareLaunchResult>("launch_software_webapp_diagnostics", { appId });
  }
  await delay(130);
  return {
    app_id: appId,
    mode: "webapp_diagnostics",
    command_summary: `${mockBiliWebapp.selected_browser_label ?? "Microsoft Edge"} ${mockBiliWebapp.diagnostics_url}`,
    fallback_suggested: false,
    message: `已打开 ${mockBiliWebapp.diagnostics_url}，播放任意视频后查看 kVideoDecoderName 即可确认硬件解码状态（预览模式）`,
  };
}

export async function syncSoftwareShortcut(
  appId: string,
  mode: SoftwareMode,
  createDesktop = true,
): Promise<SoftwareShortcutInfo> {
  if (isTauriRuntime()) {
    return invoke<SoftwareShortcutInfo>("sync_software_shortcut", {
      appId,
      mode,
      createDesktop,
    });
  }
  await delay(140);
  if (mode === "windows") {
    mockBiliWindows.shortcut.menu_exists = true;
    mockBiliWindows.shortcut.desktop_exists = createDesktop;
    return { ...mockBiliWindows.shortcut };
  }
  mockBiliWebapp.shortcut.menu_exists = true;
  mockBiliWebapp.shortcut.desktop_exists = createDesktop;
  return { ...mockBiliWebapp.shortcut };
}

export async function removeSoftwareShortcut(
  appId: string,
  mode: SoftwareMode,
): Promise<SoftwareActionResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareActionResult>("remove_software_shortcut", { appId, mode });
  }
  await delay(120);
  if (mode === "windows") {
    mockBiliWindows.shortcut.desktop_exists = false;
    mockBiliWindows.shortcut.menu_exists = false;
    return {
      app_id: appId,
      freed_bytes: 0,
      affected_path: mockBiliWindows.shortcut.desktop_path,
      message: "已移除哔哩哔哩（Windows 客户端）桌面与应用菜单快捷方式（容器数据完好保留）",
    };
  }
  mockBiliWebapp.shortcut.desktop_exists = false;
  mockBiliWebapp.shortcut.menu_exists = false;
  return {
    app_id: appId,
    freed_bytes: 0,
    affected_path: mockBiliWebapp.shortcut.desktop_path,
    message: "已移除哔哩哔哩（网页独立窗口）桌面与应用菜单快捷方式（登录配置完好保留）",
  };
}

export async function clearSoftwareCache(
  appId: string,
  target: SoftwareCacheTarget,
  expectedProfileDir?: string,
): Promise<SoftwareActionResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareActionResult>("clear_software_cache", { appId, target, expectedProfileDir });
  }
  await delay(180);
  if (target === "installer") {
    const freed = mockBiliStorage.installer_cache_bytes;
    mockBiliStorage.installer_cache_bytes = 0;
    mockBiliWindows.installer_version = mockBiliProfile.installer_version = null;
    mockBiliWindows.installer_sha256 = mockBiliProfile.installer_sha256 = null;
    mockBiliWindows.installer_downloaded = false;
    mockBiliWindows.installer_size_bytes = 0;
    return {
      app_id: appId,
      freed_bytes: freed,
      affected_path: `${MOCK_BILI_ROOT}/downloads`,
      message: `已清理官方安装包缓存（已装客户端与容器完好保留）`,
    };
  }
  if (!expectedProfileDir || expectedProfileDir !== mockBiliWebapp.profile_dir) {
    throw new Error("浏览器配置目录已变化，请刷新页面后重试");
  }
  const freed = mockBiliStorage.webapp_cache_bytes;
  mockBiliStorage.webapp_profile_bytes = Math.max(0, mockBiliStorage.webapp_profile_bytes - freed);
  mockBiliStorage.webapp_cache_bytes = 0;
  return {
    app_id: appId,
    freed_bytes: freed,
    affected_path: `${mockBiliWebapp.profile_dir}/Default/Cache`,
    message: "已清理网页独立窗口磁盘缓存（Cookies 与登录状态已安全保留）",
  };
}

export async function backupSoftwarePrefix(appId: string): Promise<SoftwareActionResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareActionResult>("backup_software_prefix", { appId });
  }
  await delay(200);
  mockBiliStorage.windows_backups_bytes += 8_420_000;
  return {
    app_id: appId,
    freed_bytes: 0,
    affected_path: `${MOCK_BILI_ROOT}/backups/registry-snapshot.tar.gz`,
    message: "已备份 Windows 容器注册表与配置快照到 backups 目录（预览模式）",
  };
}

export async function resetSoftwareWindowsPrefix(
  appId: string,
  confirmed: boolean,
): Promise<SoftwareActionResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareActionResult>("reset_software_windows_prefix", {
      appId,
      confirmed,
    });
  }
  if (!confirmed) {
    throw new Error("需要二次确认后才能重置 Windows 容器");
  }
  await delay(240);
  const freed = mockBiliStorage.windows_prefix_bytes;
  mockBiliStorage.windows_prefix_bytes = 0;
  mockBiliWindows.shortcut.desktop_exists = false;
  mockBiliWindows.shortcut.menu_exists = false;
  mockBiliWindows.wrapper_exists = false;
  mockBiliWindows.prefix_exists = false;
  mockBiliWindows.prefix_initialized = false;
  mockBiliWindows.fonts_configured = false;
  mockBiliWindows.installed = false;
  mockBiliWindows.installed_version = mockPendingInstall = null;
  mockBiliWindows.exe_path = null;
  mockBiliWindows.candidates = [];
  mockBiliProfile.detected_exe_path = null;
  mockBiliProfile.playback_verified = false;
  return {
    app_id: appId,
    freed_bytes: freed,
    affected_path: MOCK_BILI_PREFIX,
    message: "已重置 Windows 独立容器（已保留官方安装包与网页独立窗口数据）",
  };
}

export async function uninstallSoftwareMode(
  appId: string,
  mode: SoftwareMode,
  confirmed: boolean,
  expectedProfileDir?: string,
): Promise<SoftwareActionResult> {
  if (isTauriRuntime()) {
    return invoke<SoftwareActionResult>("uninstall_software_mode", {
      appId,
      mode,
      confirmed,
      expectedProfileDir,
    });
  }
  if (!confirmed) {
    throw new Error("需要二次确认后才能执行卸载");
  }
  await delay(240);
  if (mode === "windows") {
    const freed =
      mockBiliStorage.windows_prefix_bytes +
      mockBiliStorage.installer_cache_bytes +
      mockBiliStorage.windows_logs_bytes;
    mockBiliStorage.windows_prefix_bytes = 0;
    mockBiliStorage.installer_cache_bytes = 0;
    mockBiliStorage.windows_logs_bytes = 0;
    mockBiliWindows.installer_downloaded = false;
    mockBiliWindows.installer_size_bytes = 0;
    mockBiliWindows.prefix_exists = false;
    mockBiliWindows.prefix_initialized = false;
    mockBiliWindows.fonts_configured = false;
    mockBiliWindows.installed = false;
    mockBiliWindows.installed_version = mockPendingInstall = null;
    mockBiliWindows.installer_version = mockBiliProfile.installer_version = null;
    mockBiliWindows.installer_sha256 = mockBiliProfile.installer_sha256 = null;
    mockBiliWindows.exe_path = null;
    mockBiliWindows.candidates = [];
    mockBiliWindows.wrapper_exists = false;
    mockBiliWindows.shortcut.desktop_exists = false;
    mockBiliWindows.shortcut.menu_exists = false;
    mockBiliProfile.detected_exe_path = null;
    mockBiliProfile.playback_verified = false;
    if (mockBiliProfile.default_mode === "windows") {
      mockBiliProfile.default_mode = "webapp";
    }
    return {
      app_id: appId,
      freed_bytes: freed,
      affected_path: MOCK_BILI_PREFIX,
      message: "已独立卸载 Windows 官方客户端及快捷方式（网页独立窗口完好保留）",
    };
  }

  if (!expectedProfileDir || expectedProfileDir !== mockBiliWebapp.profile_dir) {
    throw new Error("浏览器配置目录已变化，请刷新后重新确认");
  }
  const freed = mockBiliStorage.webapp_profile_bytes;
  mockBiliStorage.webapp_profile_bytes = 0;
  mockBiliStorage.webapp_cache_bytes = 0;
  mockBiliWebapp.profile_exists = false;
  mockBiliWebapp.shortcut.desktop_exists = false;
  mockBiliWebapp.shortcut.menu_exists = false;
  return {
    app_id: appId,
    freed_bytes: freed,
    affected_path: mockBiliWebapp.profile_dir,
    message: "已独立移除网页独立窗口配置目录与快捷方式（Windows 客户端完好保留）",
  };
}

export async function openSoftwareFolder(
  appId: string,
  kind: SoftwareFolderKind,
): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("open_software_folder", { appId, kind });
  }
  await delay(90);
  const pathMap: Record<SoftwareFolderKind, string> = {
    root: MOCK_BILI_ROOT,
    prefix: MOCK_BILI_PREFIX,
    downloads: `${MOCK_BILI_ROOT}/downloads`,
    logs: MOCK_BILI_LOGS,
    backups: `${MOCK_BILI_ROOT}/backups`,
    webapp: mockBiliWebapp.profile_dir,
  };
  return `预览模式：已模拟打开目录 ${pathMap[kind]}`;
}
