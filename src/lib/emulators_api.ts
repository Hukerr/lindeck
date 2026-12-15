import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";

// ==================== Exact Tauri IPC Types (1:1 with core/lan_drop.rs & core/emulators.rs) ====================

export type PspFolderKind = "roms" | "active_roms" | "saves" | "states" | "backups" | "root";

export type PspRuntimeHealth =
  | "not_installed"
  | "ready"
  | "corrupted"
  | "missing_exec_perm"
  | "missing_wrapper";

export interface LanIpCandidate {
  iface: string;
  ip: string;
  kind: "wifi" | "ethernet" | "other" | string;
  label: string;
}

export interface LanDropActiveTransfer {
  file_name: string;
  received_bytes: number;
  total_bytes: number;
  speed_bps: number;
}

export interface LanDropUploadedItem {
  file_name: string;
  saved_files: string[];
  size_bytes: number;
  extracted: boolean;
  completed_at: string;
}

export interface LanDropStatus {
  running: boolean;
  target_dir: string;
  port: number;
  selected_ip: string | null;
  url: string | null;
  qr_size: number;
  qr_svg_path: string;
  available_ips: LanIpCandidate[];
  active_transfer: LanDropActiveTransfer | null;
  uploaded_count: number;
  recent_uploads: LanDropUploadedItem[];
  last_error: string | null;
}

export interface EmulatorInstallProgress {
  active: boolean;
  emulator_id: string;
  stage:
    | "idle"
    | "fetching_manifest"
    | "downloading"
    | "verifying"
    | "installing"
    | "done"
    | "error"
    | string;
  source_label: string;
  current_part: number;
  total_parts: number;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
}

export interface PspRomLibraryDir {
  id: string;
  label: string;
  path: string;
  kind: "internal" | "microsd" | "custom" | string;
  mounted: boolean;
  exists: boolean;
  is_active_import: boolean;
  free_bytes: number;
  total_bytes: number;
  game_count: number;
}

export interface PspGameEntry {
  file_name: string;
  path: string;
  format: "ISO" | "CSO" | "CHD" | "PBP" | string;
  size_bytes: number;
  title: string;
  disc_id: string | null;
  steam_shortcut_appid: number | null;
  steam_uri: string | null;
  library_id: string;
  library_label: string;
  library_kind: "internal" | "microsd" | "custom" | string;
}

export interface PspPresetState {
  config_exists: boolean;
  controls_exists: boolean;
  golden_preset_applied: boolean;
  language: string;
  graphics_backend: string;
  internal_resolution: number;
  skip_buffer_effects: boolean;
  gamepad_l1_r1_fixed: boolean;
  pause_hotkey_configured: boolean;
}

export interface PspShortcutSummary {
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  app_name: string;
  exe_path: string;
  launch_options: string;
  has_stale_proton_mapping: boolean;
  exe_exists: boolean;
}

export interface PspHubOverview {
  emulator_id: string;
  runtime_installed: boolean;
  runtime_health: PspRuntimeHealth | string;
  runtime_health_detail: string | null;
  runtime_version: string | null;
  runtime_source: string | null;
  appimage_path: string;
  wrapper_path: string;
  root_dir: string;
  roms_dir: string;
  active_roms_dir: string;
  memstick_dir: string;
  savedata_dir: string;
  states_dir: string;
  backups_dir: string;
  free_bytes: number;
  total_bytes: number;
  requires_bios: boolean;
  preset: PspPresetState;
  console_shortcut: PspShortcutSummary | null;
  external_shortcuts: PspShortcutSummary[];
  rom_libraries: PspRomLibraryDir[];
  games: PspGameEntry[];
  active_account_id: string | null;
  warnings: string[];
}

export interface InstallEmulatorRuntimeResult {
  emulator_id: string;
  version: string;
  source: string;
  appimage_path: string;
  wrapper_path: string;
  sha256: string;
  size_bytes: number;
  message: string;
}

export interface ApplyPspPresetRequest {
  internal_resolution?: number | null;
  graphics_backend?: string | null;
  button_confirm_cross?: boolean | null;
  apply_controls?: boolean | null;
}

export interface ApplyPspPresetResult {
  config_path: string;
  controls_path: string;
  internal_resolution: number;
  graphics_backend: string;
  message: string;
}

export interface PspImportResult {
  imported_games: string[];
  skipped_files: string[];
  extracted_archives: number;
  warnings: string[];
  message: string;
}

export interface SyncPspShortcutRequest {
  account_id?: string | null;
  game_path?: string | null;
  custom_name?: string | null;
  restart_steam: boolean;
  adopt_external_appid?: number | null;
}

export interface SyncPspShortcutResult {
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  app_name: string;
  is_per_game: boolean;
  steam_restarted: boolean;
  cleared_stale_proton: boolean;
  message: string;
}

export interface DeletePspGameResult {
  trashed_path: string;
  shortcut_removed: boolean;
  shortcut_cleanup_warning: string | null;
  orphaned_shortcut_appid: number | null;
  message: string;
}

export interface PspMigrateGameResult {
  old_path: string;
  new_path: string;
  steam_shortcut_updated: boolean;
  steam_restarted: boolean;
  shortcut_warning: string | null;
  message: string;
}

export interface PspSaveSlotEntry {
  dir_name: string;
  disc_id: string | null;
  title: string;
  subtitle: string;
  path: string;
  size_bytes: number;
  modified_at: string;
  file_count: number;
}

export interface PspSaveStateEntry {
  file_name: string;
  path: string;
  disc_id: string | null;
  slot: number | null;
  size_bytes: number;
  modified_at: string;
}

export interface PspSaveBackupEntry {
  file_name: string;
  path: string;
  scope: string;
  size_bytes: number;
  created_at: string;
  location_label: string;
}

export interface PspSavesOverview {
  savedata_bytes: number;
  states_bytes: number;
  backups_dir: string;
  saves: PspSaveSlotEntry[];
  savestates: PspSaveStateEntry[];
  backups: PspSaveBackupEntry[];
}

export interface PspSaveBackupResult {
  backup_path: string;
  file_name: string;
  scope: string;
  included_entries: number;
  size_bytes: number;
  message: string;
}

export interface PspSaveRestoreResult {
  restored_entries: number;
  pre_restore_backup_path: string | null;
  message: string;
}

// ==================== Stateful Preview-Mode Fixtures (!isTauriRuntime) ====================

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function mockHashAppId(seed: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return ((h >>> 0) | 0x80000000) >>> 0;
}

function mockSteamUri(appidU32: number): string {
  const id64 = (BigInt(appidU32 >>> 0) << 32n) | 0x02000000n;
  return `steam://rungameid/${id64.toString()}`;
}

function mockRungameIdNumber(appidU32: number): number {
  return (appidU32 >>> 0) * 4294967296 + 33554432;
}

/**
 * Generates a crisp, valid geometric 29x29 SVG QR path (21x21 Version-1 QR matrix +
 * 4-module quiet zone on each side) for browser preview without external services.
 */
function buildPreviewQrPath(seed: string): { qr_size: number; qr_svg_path: string } {
  const matrixSize = 21;
  const quiet = 4;
  const totalSize = matrixSize + quiet * 2; // 29x29
  const grid: boolean[][] = Array.from({ length: matrixSize }, () =>
    Array.from({ length: matrixSize }, () => false),
  );
  const reserved: boolean[][] = Array.from({ length: matrixSize }, () =>
    Array.from({ length: matrixSize }, () => false),
  );

  const stampFinder = (ox: number, oy: number) => {
    for (let dy = -1; dy <= 7; dy++) {
      for (let dx = -1; dx <= 7; dx++) {
        const x = ox + dx;
        const y = oy + dy;
        if (x < 0 || y < 0 || x >= matrixSize || y >= matrixSize) continue;
        reserved[y][x] = true;
        if (dx === -1 || dx === 7 || dy === -1 || dy === 7) {
          grid[y][x] = false;
        } else if (
          dx === 0 ||
          dx === 6 ||
          dy === 0 ||
          dy === 6 ||
          (dx >= 2 && dx <= 4 && dy >= 2 && dy <= 4)
        ) {
          grid[y][x] = true;
        } else {
          grid[y][x] = false;
        }
      }
    }
  };

  stampFinder(0, 0);
  stampFinder(matrixSize - 7, 0);
  stampFinder(0, matrixSize - 7);

  // Timing patterns
  for (let i = 8; i < matrixSize - 8; i++) {
    reserved[6][i] = true;
    grid[6][i] = i % 2 === 0;
    reserved[i][6] = true;
    grid[i][6] = i % 2 === 0;
  }

  // Dark module
  reserved[matrixSize - 8][8] = true;
  grid[matrixSize - 8][8] = true;

  // Deterministic pseudo-random data fill seeded from the preview URL
  let state = 0x9e3779b9;
  for (let i = 0; i < seed.length; i++) {
    state = Math.imul(state ^ seed.charCodeAt(i), 0x85ebca6b) >>> 0;
  }
  for (let y = 0; y < matrixSize; y++) {
    for (let x = 0; x < matrixSize; x++) {
      if (reserved[y][x]) continue;
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      const mask = (x + y) % 2 === 0 ? 1 : 0;
      grid[y][x] = (((state >>> 24) & 1) ^ mask) === 1;
    }
  }

  const chunks: string[] = [];
  for (let y = 0; y < matrixSize; y++) {
    for (let x = 0; x < matrixSize; x++) {
      if (grid[y][x]) {
        chunks.push(`M${x + quiet},${y + quiet}h1v1h-1z`);
      }
    }
  }

  return { qr_size: totalSize, qr_svg_path: chunks.join("") };
}

const MOCK_PSP_ROOT = "/home/deck/Games/PSP";
const MOCK_PSP_ROMS = "/home/deck/Games/PSP/roms";
const MOCK_PSP_MEMSTICK = "/home/deck/Games/PSP/memstick";
const MOCK_PSP_SAVEDATA = "/home/deck/Games/PSP/memstick/PSP/SAVEDATA";
const MOCK_PSP_STATES = "/home/deck/Games/PSP/memstick/PSP/PPSSPP_STATE";
const MOCK_PSP_BACKUPS = "/home/deck/Games/PSP/backups";
const MOCK_PSP_SD_ROMS = "/run/media/deck/SDCard/Games/PSP/roms";
const MOCK_PSP_APPIMAGE = "/home/deck/.local/share/lindeck/emulators/ppsspp/PPSSPP.AppImage";
const MOCK_PSP_WRAPPER = "/home/deck/.local/share/lindeck/emulators/ppsspp/launch-ppsspp.sh";

const MOCK_LAN_IPS: LanIpCandidate[] = [
  {
    iface: "wlan0",
    ip: "192.168.31.128",
    kind: "wifi",
    label: "Wi-Fi (wlan0 · 192.168.31.128)",
  },
  {
    iface: "eth0",
    ip: "192.168.31.142",
    kind: "ethernet",
    label: "有线底座 (eth0 · 192.168.31.142)",
  },
];

let mockRuntimeInstalled = true;
let mockRuntimeHealth: PspRuntimeHealth = "ready";
let mockRuntimeHealthDetail: string | null = null;
let mockRuntimeVersion: string | null = "v2.0";
let mockRuntimeSource: string | null = "GitCode 国内镜像";

let mockPreset: PspPresetState = {
  config_exists: true,
  controls_exists: true,
  golden_preset_applied: true,
  language: "zh_CN",
  graphics_backend: "3 (VULKAN)",
  internal_resolution: 3,
  skip_buffer_effects: false,
  gamepad_l1_r1_fixed: true,
  pause_hotkey_configured: true,
};

let mockConsoleShortcut: PspShortcutSummary | null = {
  appid_u32: 3182941021,
  rungameid: mockRungameIdNumber(3182941021),
  steam_uri: mockSteamUri(3182941021),
  app_name: "PPSSPP · PSP 掌机模式",
  exe_path: MOCK_PSP_WRAPPER,
  launch_options: "--fullscreen",
  has_stale_proton_mapping: false,
  exe_exists: true,
};

let mockExternalShortcuts: PspShortcutSummary[] = [];

let mockRomLibraries: PspRomLibraryDir[] = [
  {
    id: "internal",
    label: "内置 SSD",
    path: MOCK_PSP_ROMS,
    kind: "internal",
    mounted: true,
    exists: true,
    is_active_import: true,
    free_bytes: 164_926_744_166,
    total_bytes: 472_000_000_000,
    game_count: 1,
  },
  {
    id: "microsd-sdcard",
    label: "microSD · SDCard",
    path: MOCK_PSP_SD_ROMS,
    kind: "microsd",
    mounted: true,
    exists: true,
    is_active_import: false,
    free_bytes: 137_438_953_472, // 128 GB free
    total_bytes: 512_110_190_592,
    game_count: 1,
  },
];

let mockActiveRomsDir = MOCK_PSP_ROMS;

let mockGames: PspGameEntry[] = [
  {
    file_name: "Silent_Hill_Origins_USA.iso",
    path: `${MOCK_PSP_ROMS}/Silent_Hill_Origins_USA.iso`,
    format: "ISO",
    size_bytes: 824_180_736,
    title: "Silent Hill: Origins",
    disc_id: "ULUS10285",
    steam_shortcut_appid: 3421889012,
    steam_uri: mockSteamUri(3421889012),
    library_id: "internal",
    library_label: "内置 SSD",
    library_kind: "internal",
  },
  {
    file_name: "Monster_Hunter_Portable_3rd_CN.cso",
    path: `${MOCK_PSP_SD_ROMS}/Monster_Hunter_Portable_3rd_CN.cso`,
    format: "CSO",
    size_bytes: 1_195_376_640,
    title: "Monster Hunter Portable 3rd",
    disc_id: "NPJH50398",
    steam_shortcut_appid: null,
    steam_uri: null,
    library_id: "microsd-sdcard",
    library_label: "microSD · SDCard",
    library_kind: "microsd",
  },
];

let mockSaves: PspSaveSlotEntry[] = [
  {
    dir_name: "ULUS102850000",
    disc_id: "ULUS10285",
    title: "Silent Hill: Origins",
    subtitle: "Alchemilla Hospital · 02:18",
    path: `${MOCK_PSP_SAVEDATA}/ULUS102850000`,
    size_bytes: 294_912,
    modified_at: "2026-04-12T14:22:08Z",
    file_count: 4,
  },
  {
    dir_name: "NPJH503980000",
    disc_id: "NPJH50398",
    title: "Monster Hunter Portable 3rd",
    subtitle: "结云村 · 上位集会所 HR6",
    path: `${MOCK_PSP_SAVEDATA}/NPJH503980000`,
    size_bytes: 1_638_400,
    modified_at: "2026-04-15T19:45:31Z",
    file_count: 5,
  },
];

let mockSavestates: PspSaveStateEntry[] = [
  {
    file_name: "ULUS10285_1.00_0.ppst",
    path: `${MOCK_PSP_STATES}/ULUS10285_1.00_0.ppst`,
    disc_id: "ULUS10285",
    slot: 0,
    size_bytes: 18_454_937,
    modified_at: "2026-04-12T14:25:10Z",
  },
  {
    file_name: "NPJH50398_1.00_1.ppst",
    path: `${MOCK_PSP_STATES}/NPJH50398_1.00_1.ppst`,
    disc_id: "NPJH50398",
    slot: 1,
    size_bytes: 21_757_952,
    modified_at: "2026-04-15T20:03:19Z",
  },
];

let mockBackups: PspSaveBackupEntry[] = [
  {
    file_name: "psp-saves-all-20260415-201000.zip",
    path: `${MOCK_PSP_BACKUPS}/psp-saves-all-20260415-201000.zip`,
    scope: "all",
    size_bytes: 14_820_352,
    created_at: "2026-04-15T20:10:00Z",
    location_label: "内置 SSD",
  },
];

let mockInstallProgress: EmulatorInstallProgress = {
  active: false,
  emulator_id: "psp",
  stage: "idle",
  source_label: "",
  current_part: 0,
  total_parts: 0,
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  message: "",
};

let mockLanDrop: LanDropStatus = {
  running: false,
  target_dir: MOCK_PSP_ROMS,
  port: 0,
  selected_ip: null,
  url: null,
  qr_size: 0,
  qr_svg_path: "",
  available_ips: [],
  active_transfer: null,
  uploaded_count: 0,
  recent_uploads: [],
  last_error: null,
};

let mockLanToken = "a94f21c8e7b043d18f5c6a12e04b9d31";

function cloneLanDropStatus(): LanDropStatus {
  return {
    ...mockLanDrop,
    available_ips: mockLanDrop.available_ips.map((item) => ({ ...item })),
    active_transfer: mockLanDrop.active_transfer ? { ...mockLanDrop.active_transfer } : null,
    recent_uploads: mockLanDrop.recent_uploads.map((item) => ({
      ...item,
      saved_files: [...item.saved_files],
    })),
  };
}

function syncMockLibraries(): PspRomLibraryDir[] {
  return mockRomLibraries.map((lib) => ({
    ...lib,
    is_active_import: lib.path === mockActiveRomsDir,
    game_count: mockGames.filter((g) => g.library_id === lib.id).length,
  }));
}

function findMockLibraryByPath(dirPath?: string | null): PspRomLibraryDir {
  const normalized = (dirPath ?? "").replace(/\/+$/, "");
  const found = mockRomLibraries.find(
    (lib) => lib.path.replace(/\/+$/, "") === normalized,
  );
  if (found) return found;
  const active = mockRomLibraries.find((lib) => lib.path === mockActiveRomsDir);
  return active ?? mockRomLibraries[0];
}

function buildMockOverview(accountId?: string | null): PspHubOverview {
  const libs = syncMockLibraries();
  const activeLib = libs.find((l) => l.is_active_import) ?? libs[0];
  return {
    emulator_id: "psp",
    runtime_installed: mockRuntimeInstalled,
    runtime_health: mockRuntimeHealth,
    runtime_health_detail: mockRuntimeHealthDetail,
    runtime_version: mockRuntimeVersion,
    runtime_source: mockRuntimeSource,
    appimage_path: MOCK_PSP_APPIMAGE,
    wrapper_path: MOCK_PSP_WRAPPER,
    root_dir: MOCK_PSP_ROOT,
    roms_dir: MOCK_PSP_ROMS,
    active_roms_dir: activeLib?.path ?? MOCK_PSP_ROMS,
    memstick_dir: MOCK_PSP_MEMSTICK,
    savedata_dir: MOCK_PSP_SAVEDATA,
    states_dir: MOCK_PSP_STATES,
    backups_dir: MOCK_PSP_BACKUPS,
    free_bytes: activeLib?.free_bytes ?? 164_926_744_166,
    total_bytes: activeLib?.total_bytes ?? 472_000_000_000,
    requires_bios: false,
    preset: { ...mockPreset },
    console_shortcut: mockConsoleShortcut ? { ...mockConsoleShortcut } : null,
    external_shortcuts: mockExternalShortcuts.map((s) => ({ ...s })),
    rom_libraries: libs,
    games: mockGames.map((g) => ({ ...g })),
    active_account_id: accountId || "102938475",
    warnings: [],
  };
}

function buildMockSavesOverview(): PspSavesOverview {
  return {
    savedata_bytes: mockSaves.reduce((acc, s) => acc + s.size_bytes, 0),
    states_bytes: mockSavestates.reduce((acc, s) => acc + s.size_bytes, 0),
    backups_dir: MOCK_PSP_BACKUPS,
    saves: mockSaves.map((s) => ({ ...s })),
    savestates: mockSavestates.map((s) => ({ ...s })),
    backups: mockBackups.map((b) => ({ ...b })),
  };
}

// ==================== Public IPC Wrappers ====================

export async function inspectPspHub(accountId?: string | null): Promise<PspHubOverview> {
  if (isTauriRuntime()) {
    return invoke<PspHubOverview>("inspect_psp_hub", {
      accountId: accountId ?? null,
    });
  }
  await delay(110);
  return buildMockOverview(accountId);
}

export async function getEmulatorInstallProgress(): Promise<EmulatorInstallProgress> {
  if (isTauriRuntime()) {
    return invoke<EmulatorInstallProgress>("get_emulator_install_progress");
  }
  return { ...mockInstallProgress };
}

export async function installPspRuntime(): Promise<InstallEmulatorRuntimeResult> {
  if (isTauriRuntime()) {
    return invoke<InstallEmulatorRuntimeResult>("install_psp_runtime");
  }

  const totalBytes = 60_940_026;
  mockInstallProgress = {
    active: true,
    emulator_id: "psp",
    stage: "fetching_manifest",
    source_label: "GitCode 国内镜像",
    current_part: 1,
    total_parts: 1,
    downloaded_bytes: 0,
    total_bytes: totalBytes,
    percent: 8,
    message: "正在从 GitCode 国内镜像获取 PPSSPP 开源清单…",
  };
  await delay(280);

  mockInstallProgress = {
    ...mockInstallProgress,
    stage: "downloading",
    downloaded_bytes: Math.round(totalBytes * 0.56),
    percent: 56,
    message: "正在下载 PPSSPP-v2.0-anylinux-x86_64.AppImage…",
  };
  await delay(360);

  mockInstallProgress = {
    ...mockInstallProgress,
    stage: "verifying",
    downloaded_bytes: totalBytes,
    percent: 88,
    message: "正在校验 SHA-256 哈希与 ELF64 文件头…",
  };
  await delay(260);

  mockRuntimeInstalled = true;
  mockRuntimeHealth = "ready";
  mockRuntimeHealthDetail = null;
  mockRuntimeVersion = "v2.0";
  mockRuntimeSource = "GitCode 国内镜像";

  mockInstallProgress = {
    active: false,
    emulator_id: "psp",
    stage: "done",
    source_label: "GitCode 国内镜像",
    current_part: 1,
    total_parts: 1,
    downloaded_bytes: totalBytes,
    total_bytes: totalBytes,
    percent: 100,
    message: "PPSSPP v2.0 已安装就绪（便携目录已指向 ~/Games/PSP/memstick）",
  };

  return {
    emulator_id: "psp",
    version: "v2.0",
    source: "GitCode 国内镜像",
    appimage_path: MOCK_PSP_APPIMAGE,
    wrapper_path: MOCK_PSP_WRAPPER,
    sha256: "3246e24f7eac5f53f19022bda9e75f59acce7e8c2f71ef1bf3718a20e3668ef7",
    size_bytes: totalBytes,
    message: "PPSSPP v2.0 安装完成并校验通过（预览模式）",
  };
}

export async function repairPspRuntimePermissions(): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("repair_psp_runtime_permissions");
  }
  await delay(150);
  mockRuntimeInstalled = true;
  mockRuntimeHealth = "ready";
  mockRuntimeHealthDetail = null;
  return "已修复 PPSSPP AppImage 执行权限并重建 launch-ppsspp.sh 启动脚本";
}

export async function applyPspGoldenPreset(
  req: ApplyPspPresetRequest,
): Promise<ApplyPspPresetResult> {
  if (isTauriRuntime()) {
    return invoke<ApplyPspPresetResult>("apply_psp_golden_preset", { req });
  }
  await delay(160);
  const nextRes = req.internal_resolution ?? mockPreset.internal_resolution ?? 3;
  const nextBackendRaw = (req.graphics_backend ?? "vulkan").toLowerCase();
  const nextBackend = nextBackendRaw.includes("opengl") ? "0 (OPENGL)" : "3 (VULKAN)";
  const applyControls = req.apply_controls ?? true;

  mockPreset = {
    ...mockPreset,
    config_exists: true,
    controls_exists: applyControls ? true : mockPreset.controls_exists,
    golden_preset_applied: true,
    language: "zh_CN",
    graphics_backend: nextBackend,
    internal_resolution: nextRes,
    skip_buffer_effects: false,
    gamepad_l1_r1_fixed: applyControls ? true : mockPreset.gamepad_l1_r1_fixed,
    pause_hotkey_configured: applyControls ? true : mockPreset.pause_hotkey_configured,
  };

  return {
    config_path: `${MOCK_PSP_MEMSTICK}/PSP/SYSTEM/ppsspp.ini`,
    controls_path: `${MOCK_PSP_MEMSTICK}/PSP/SYSTEM/controls.ini`,
    internal_resolution: nextRes,
    graphics_backend: nextBackend,
    message: `已写入 Steam Deck 黄金预设（${nextBackend.includes("OPENGL") ? "OpenGL" : "Vulkan"} · ${nextRes}× 渲染 · 简体中文 · L1/R1 与暂停菜单已修）`,
  };
}

export async function setPspInternalResolution(
  resolution: number,
): Promise<ApplyPspPresetResult> {
  if (isTauriRuntime()) {
    return invoke<ApplyPspPresetResult>("set_psp_internal_resolution", { resolution });
  }
  await delay(120);
  const clamped = [1, 2, 3, 4].includes(resolution) ? resolution : 3;
  mockPreset = {
    ...mockPreset,
    config_exists: true,
    internal_resolution: clamped,
  };
  return {
    config_path: `${MOCK_PSP_MEMSTICK}/PSP/SYSTEM/ppsspp.ini`,
    controls_path: `${MOCK_PSP_MEMSTICK}/PSP/SYSTEM/controls.ini`,
    internal_resolution: clamped,
    graphics_backend: mockPreset.graphics_backend,
    message: `已将内部分辨率切换为 ${clamped}×（其余语言、垂直同步与手柄设置保持不变）`,
  };
}

export async function pickPspGameFiles(): Promise<string[]> {
  if (isTauriRuntime()) {
    return invoke<string[]>("pick_psp_game_files");
  }
  await delay(120);
  return ["/home/deck/Downloads/God_of_War_Ghost_of_Sparta_USA.iso"];
}

export async function importPspGameFiles(
  paths: string[],
  targetDir?: string | null,
): Promise<PspImportResult> {
  if (isTauriRuntime()) {
    return invoke<PspImportResult>("import_psp_game_files", {
      paths,
      targetDir: targetDir ?? null,
    });
  }
  await delay(220);
  const lib = findMockLibraryByPath(targetDir);
  const imported: string[] = [];
  for (const raw of paths) {
    const fileName = raw.split("/").pop() || "PSP_Game.iso";
    const ext = fileName.includes(".") ? fileName.split(".").pop()!.toUpperCase() : "ISO";
    const format = ["ISO", "CSO", "CHD", "PBP"].includes(ext) ? ext : "ISO";
    const cleanStem = fileName.replace(/\.[^.]+$/, "").replace(/_/g, " ");
    const targetPath = `${lib.path}/${fileName}`;
    if (!mockGames.some((g) => g.path === targetPath)) {
      mockGames = [
        {
          file_name: fileName,
          path: targetPath,
          format,
          size_bytes: 1_184_890_880,
          title: cleanStem.includes("God of War")
            ? "God of War: Ghost of Sparta"
            : cleanStem,
          disc_id: cleanStem.includes("God of War") ? "UCUS98737" : null,
          steam_shortcut_appid: null,
          steam_uri: null,
          library_id: lib.id,
          library_label: lib.label,
          library_kind: lib.kind,
        },
        ...mockGames,
      ];
    }
    imported.push(fileName);
  }
  return {
    imported_games: imported,
    skipped_files: [],
    extracted_archives: 0,
    warnings: [],
    message: `已导入 ${imported.length} 个自备 PSP 游戏镜像到「${lib.label}」`,
  };
}

export async function openPspFolder(kind: PspFolderKind): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("open_psp_folder", { kind });
  }
  await delay(90);
  const map: Record<PspFolderKind, string> = {
    roms: MOCK_PSP_ROMS,
    active_roms: mockActiveRomsDir,
    saves: MOCK_PSP_SAVEDATA,
    states: MOCK_PSP_STATES,
    backups: MOCK_PSP_BACKUPS,
    root: MOCK_PSP_ROOT,
  };
  return `预览模式：已模拟打开目录 ${map[kind]}`;
}

export async function launchPspDesktop(gamePath?: string | null): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("launch_psp_desktop", { gamePath: gamePath ?? null });
  }
  await delay(140);
  if (gamePath) {
    const fileName = gamePath.split("/").pop() ?? gamePath;
    return `预览模式：已模拟通过 PPSSPP 启动 ${fileName}`;
  }
  return "预览模式：已模拟启动 PPSSPP 掌机界面";
}

export async function syncPspSteamShortcut(
  req: SyncPspShortcutRequest,
): Promise<SyncPspShortcutResult> {
  if (isTauriRuntime()) {
    return invoke<SyncPspShortcutResult>("sync_psp_steam_shortcut", { req });
  }
  await delay(200);
  const isPerGame = Boolean(req.game_path);

  if (isPerGame && req.game_path) {
    const game = mockGames.find((g) => g.path === req.game_path);
    const appName = req.custom_name?.trim() || `${game?.title ?? "PSP Game"} (PSP)`;
    const appid = mockHashAppId(`psp:${req.game_path}`);
    const uri = mockSteamUri(appid);
    mockGames = mockGames.map((g) =>
      g.path === req.game_path
        ? { ...g, steam_shortcut_appid: appid, steam_uri: uri }
        : g,
    );
    return {
      appid_u32: appid,
      rungameid: mockRungameIdNumber(appid),
      steam_uri: uri,
      app_name: appName,
      is_per_game: true,
      steam_restarted: req.restart_steam,
      cleared_stale_proton: false,
      message: `已将「${appName}」加入 Steam 游戏模式（原生 Linux，零 Proton 开销）`,
    };
  }

  const adopted = req.adopt_external_appid
    ? mockExternalShortcuts.find((s) => s.appid_u32 === req.adopt_external_appid)
    : undefined;
  if (adopted) {
    mockExternalShortcuts = mockExternalShortcuts.filter(
      (s) => s.appid_u32 !== adopted.appid_u32,
    );
  }

  const consoleName =
    req.custom_name?.trim() || adopted?.app_name || "PPSSPP · PSP 掌机模式";
  const appid = adopted?.appid_u32 ?? mockConsoleShortcut?.appid_u32 ?? 3182941021;
  const uri = mockSteamUri(appid);
  mockConsoleShortcut = {
    appid_u32: appid,
    rungameid: mockRungameIdNumber(appid),
    steam_uri: uri,
    app_name: consoleName,
    exe_path: MOCK_PSP_WRAPPER,
    launch_options: "--fullscreen",
    has_stale_proton_mapping: false,
    exe_exists: true,
  };

  return {
    appid_u32: appid,
    rungameid: mockConsoleShortcut.rungameid,
    steam_uri: uri,
    app_name: consoleName,
    is_per_game: false,
    steam_restarted: req.restart_steam,
    cleared_stale_proton: Boolean(adopted?.has_stale_proton_mapping),
    message: adopted
      ? `已将原有入口「${consoleName}」接管为 LinDeck 原生 Linux 入口`
      : `已同步「${consoleName}」到 Steam 游戏模式（原生 Linux）`,
  };
}

export async function removePspSteamShortcut(
  appidU32: number,
  accountId?: string | null,
  restartSteam = true,
): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("remove_psp_steam_shortcut", {
      appidU32,
      accountId: accountId ?? null,
      restartSteam,
    });
  }
  await delay(150);
  if (mockConsoleShortcut?.appid_u32 === appidU32) {
    mockConsoleShortcut = null;
    return true;
  }
  let removed = false;
  mockGames = mockGames.map((g) => {
    if (g.steam_shortcut_appid === appidU32) {
      removed = true;
      return { ...g, steam_shortcut_appid: null, steam_uri: null };
    }
    return g;
  });
  return removed;
}

export async function deletePspGameFile(
  gamePath: string,
  removeShortcut: boolean,
  accountId?: string | null,
  restartSteam = true,
): Promise<DeletePspGameResult> {
  if (isTauriRuntime()) {
    return invoke<DeletePspGameResult>("delete_psp_game_file", {
      gamePath,
      removeShortcut,
      accountId: accountId ?? null,
      restartSteam,
    });
  }
  await delay(170);
  const found = mockGames.find((g) => g.path === gamePath);
  const shortcutRemoved = Boolean(removeShortcut && found?.steam_shortcut_appid);
  mockGames = mockGames.filter((g) => g.path !== gamePath);
  return {
    trashed_path: gamePath,
    shortcut_removed: shortcutRemoved,
    shortcut_cleanup_warning: null,
    orphaned_shortcut_appid: null,
    message: `已将 ${found?.file_name ?? gamePath} 移入系统回收站`,
  };
}

export async function startPspLanDrop(
  preferredIp?: string | null,
  targetDir?: string | null,
): Promise<LanDropStatus> {
  if (isTauriRuntime()) {
    return invoke<LanDropStatus>("start_psp_lan_drop", {
      preferredIp: preferredIp ?? null,
      targetDir: targetDir ?? null,
    });
  }
  await delay(130);
  const lib = findMockLibraryByPath(targetDir);
  const chosen =
    MOCK_LAN_IPS.find((c) => c.ip === preferredIp)?.ip ?? MOCK_LAN_IPS[0].ip;
  const port = 47821;
  const url = `http://${chosen}:${port}/?t=${mockLanToken}`;
  const { qr_size, qr_svg_path } = buildPreviewQrPath(url);
  mockLanDrop = {
    running: true,
    target_dir: lib.path,
    port,
    selected_ip: chosen,
    url,
    qr_size,
    qr_svg_path,
    available_ips: MOCK_LAN_IPS.map((c) => ({ ...c })),
    active_transfer: null,
    uploaded_count: mockLanDrop.uploaded_count,
    recent_uploads: [...mockLanDrop.recent_uploads],
    last_error: null,
  };
  return cloneLanDropStatus();
}

export async function getPspLanDropStatus(): Promise<LanDropStatus> {
  if (isTauriRuntime()) {
    return invoke<LanDropStatus>("get_psp_lan_drop_status");
  }
  return cloneLanDropStatus();
}

export async function switchPspLanDropIp(ip: string): Promise<LanDropStatus> {
  if (isTauriRuntime()) {
    return invoke<LanDropStatus>("switch_psp_lan_drop_ip", { ip });
  }
  await delay(90);
  if (!mockLanDrop.running) {
    return startPspLanDrop(ip);
  }
  const chosen = MOCK_LAN_IPS.find((c) => c.ip === ip)?.ip ?? ip;
  const port = mockLanDrop.port || 47821;
  const url = `http://${chosen}:${port}/?t=${mockLanToken}`;
  const { qr_size, qr_svg_path } = buildPreviewQrPath(url);
  mockLanDrop = {
    ...mockLanDrop,
    selected_ip: chosen,
    url,
    qr_size,
    qr_svg_path,
  };
  return cloneLanDropStatus();
}

export async function stopPspLanDrop(): Promise<LanDropStatus> {
  if (isTauriRuntime()) {
    return invoke<LanDropStatus>("stop_psp_lan_drop");
  }
  await delay(100);
  mockLanDrop = {
    ...mockLanDrop,
    running: false,
    port: 0,
    selected_ip: null,
    url: null,
    qr_size: 0,
    qr_svg_path: "",
    active_transfer: null,
  };
  return cloneLanDropStatus();
}

// ==================== PSP Save Data & Savestate Backup/Restore ====================

export async function inspectPspSaves(): Promise<PspSavesOverview> {
  if (isTauriRuntime()) {
    return invoke<PspSavesOverview>("inspect_psp_saves");
  }
  await delay(90);
  return buildMockSavesOverview();
}

export async function backupPspSaves(
  scope: string,
  targetDir?: string | null,
): Promise<PspSaveBackupResult> {
  if (isTauriRuntime()) {
    return invoke<PspSaveBackupResult>("backup_psp_saves", {
      scope,
      targetDir: targetDir ?? null,
    });
  }
  await delay(220);
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const cleanScope = scope.startsWith("slot:") ? scope.slice(5) : scope;
  const fileName = `psp-saves-${cleanScope}-${stamp}.zip`;
  const destDir = targetDir?.trim() || MOCK_PSP_BACKUPS;
  const backupPath = `${destDir.replace(/\/+$/, "")}/${fileName}`;
  const isMicroSd = destDir.startsWith("/run/media/");
  const locationLabel = isMicroSd ? "microSD · SDCard" : "内置 SSD";

  let includedEntries = mockSaves.length + mockSavestates.length;
  let sizeBytes = 15_204_352;
  if (scope.startsWith("slot:")) {
    const slotDir = scope.slice(5);
    const slot = mockSaves.find((s) => s.dir_name === slotDir);
    includedEntries = slot?.file_count ?? 4;
    sizeBytes = Math.max(65_536, Math.round((slot?.size_bytes ?? 524_288) * 0.72));
  }

  mockBackups = [
    {
      file_name: fileName,
      path: backupPath,
      scope,
      size_bytes: sizeBytes,
      created_at: now.toISOString(),
      location_label: locationLabel,
    },
    ...mockBackups,
  ];

  return {
    backup_path: backupPath,
    file_name: fileName,
    scope,
    included_entries: includedEntries,
    size_bytes: sizeBytes,
    message: isMicroSd
      ? `已将 PSP 存档备份导出至 TF 卡（${fileName}）`
      : `已创建 PSP 存档备份：${fileName}`,
  };
}

export async function restorePspSavesBackup(
  backupPath: string,
  confirmed: boolean,
): Promise<PspSaveRestoreResult> {
  if (isTauriRuntime()) {
    return invoke<PspSaveRestoreResult>("restore_psp_saves_backup", {
      backupPath,
      confirmed,
    });
  }
  await delay(260);
  if (!confirmed) {
    throw new Error("请先确认恢复操作");
  }
  const fileName = backupPath.split("/").pop() || backupPath;
  const safetyName = `psp-pre-restore-safety-${Date.now()}.zip`;
  const safetyPath = `${MOCK_PSP_BACKUPS}/${safetyName}`;
  mockBackups = [
    {
      file_name: safetyName,
      path: safetyPath,
      scope: "all",
      size_bytes: 14_900_000,
      created_at: new Date().toISOString(),
      location_label: "内置 SSD · 恢复前安全快照",
    },
    ...mockBackups,
  ];
  return {
    restored_entries: mockSaves.length + mockSavestates.length,
    pre_restore_backup_path: safetyPath,
    message: `已从 ${fileName} 恢复存档（恢复前已自动生成安全快照 ${safetyName}）`,
  };
}

export async function deletePspSavestate(statePath: string): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("delete_psp_savestate", { statePath });
  }
  await delay(140);
  const target = mockSavestates.find((s) => s.path === statePath);
  mockSavestates = mockSavestates.filter((s) => s.path !== statePath);
  return `已将即时存档 ${target?.file_name ?? statePath} 移入系统回收站`;
}

export async function pickPspBackupZip(): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("pick_psp_backup_zip");
  }
  await delay(110);
  return mockBackups[0]?.path ?? `${MOCK_PSP_BACKUPS}/psp-saves-all-20260415-201000.zip`;
}

// ==================== Multi-Library / MicroSD ROM Management & Migration ====================

export async function setPspActiveRomDir(path: string): Promise<PspRomLibraryDir> {
  if (isTauriRuntime()) {
    return invoke<PspRomLibraryDir>("set_psp_active_rom_dir", { path });
  }
  await delay(100);
  const target = findMockLibraryByPath(path);
  mockActiveRomsDir = target.path;
  const synced = syncMockLibraries();
  return synced.find((l) => l.path === target.path) ?? synced[0];
}

export async function pickPspRomDir(): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("pick_psp_rom_dir");
  }
  await delay(120);
  return "/home/deck/Documents/PSP_Collection";
}

export async function addPspCustomRomDir(path: string): Promise<PspRomLibraryDir[]> {
  if (isTauriRuntime()) {
    return invoke<PspRomLibraryDir[]>("add_psp_custom_rom_dir", { path });
  }
  await delay(130);
  const clean = path.replace(/\/+$/, "");
  if (!mockRomLibraries.some((l) => l.path.replace(/\/+$/, "") === clean)) {
    const leaf = clean.split("/").pop() || "自定义目录";
    mockRomLibraries = [
      ...mockRomLibraries,
      {
        id: `custom-${mockHashAppId(clean).toString(16)}`,
        label: `自定义 · ${leaf}`,
        path: clean,
        kind: "custom",
        mounted: true,
        exists: true,
        is_active_import: false,
        free_bytes: 164_926_744_166,
        total_bytes: 472_000_000_000,
        game_count: 0,
      },
    ];
  }
  return syncMockLibraries();
}

export async function removePspCustomRomDir(path: string): Promise<PspRomLibraryDir[]> {
  if (isTauriRuntime()) {
    return invoke<PspRomLibraryDir[]>("remove_psp_custom_rom_dir", { path });
  }
  await delay(110);
  const clean = path.replace(/\/+$/, "");
  mockRomLibraries = mockRomLibraries.filter(
    (l) => !(l.kind === "custom" && l.path.replace(/\/+$/, "") === clean),
  );
  if (mockActiveRomsDir.replace(/\/+$/, "") === clean) {
    mockActiveRomsDir = MOCK_PSP_ROMS;
  }
  return syncMockLibraries();
}

export async function migratePspGameToLibrary(
  gamePath: string,
  targetDir: string,
  accountId?: string | null,
  restartSteam = true,
): Promise<PspMigrateGameResult> {
  if (isTauriRuntime()) {
    return invoke<PspMigrateGameResult>("migrate_psp_game_to_library", {
      gamePath,
      targetDir,
      accountId: accountId ?? null,
      restartSteam,
    });
  }
  await delay(280);
  const game = mockGames.find((g) => g.path === gamePath);
  const targetLib = findMockLibraryByPath(targetDir);
  if (!game) {
    throw new Error("未找到待迁移的 PSP 游戏镜像");
  }
  const newPath = `${targetLib.path}/${game.file_name}`;
  const hadShortcut = game.steam_shortcut_appid !== null;
  mockGames = mockGames.map((g) =>
    g.path === gamePath
      ? {
          ...g,
          path: newPath,
          library_id: targetLib.id,
          library_label: targetLib.label,
          library_kind: targetLib.kind,
        }
      : g,
  );
  return {
    old_path: gamePath,
    new_path: newPath,
    steam_shortcut_updated: hadShortcut,
    steam_restarted: Boolean(hadShortcut && restartSteam),
    shortcut_warning: null,
    message: hadShortcut
      ? `已将「${game.title}」迁移至「${targetLib.label}」，并自动更新了 Steam 快捷方式路径`
      : `已将「${game.title}」迁移至「${targetLib.label}」（游戏存档仍保留在内置 SSD，进度无损）`,
  };
}
