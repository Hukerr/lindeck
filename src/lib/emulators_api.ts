import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";

// ==================== Exact Tauri IPC Types (1:1 with core/lan_drop.rs & core/emulators.rs) ====================

export type PspFolderKind = "roms" | "saves" | "states" | "root";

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

export interface PspGameEntry {
  file_name: string;
  path: string;
  format: "ISO" | "CSO" | "CHD" | "PBP" | string;
  size_bytes: number;
  title: string;
  disc_id: string | null;
  steam_shortcut_appid: number | null;
  steam_uri: string | null;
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
  runtime_version: string | null;
  runtime_source: string | null;
  appimage_path: string;
  wrapper_path: string;
  root_dir: string;
  roms_dir: string;
  memstick_dir: string;
  savedata_dir: string;
  states_dir: string;
  free_bytes: number;
  total_bytes: number;
  requires_bios: boolean;
  preset: PspPresetState;
  console_shortcut: PspShortcutSummary | null;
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
let mockRuntimeVersion: string | null = "v2.0";
let mockRuntimeSource: string | null = "GitCode 国内镜像";

let mockPreset: PspPresetState = {
  config_exists: true,
  controls_exists: true,
  golden_preset_applied: true,
  language: "zh_CN",
  graphics_backend: "3 (VULKAN)",
  internal_resolution: 4,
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
  },
  {
    file_name: "Monster_Hunter_Portable_3rd_CN.cso",
    path: `${MOCK_PSP_ROMS}/Monster_Hunter_Portable_3rd_CN.cso`,
    format: "CSO",
    size_bytes: 1_195_376_640,
    title: "Monster Hunter Portable 3rd",
    disc_id: "NPJH50398",
    steam_shortcut_appid: null,
    steam_uri: null,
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

function buildMockOverview(accountId?: string | null): PspHubOverview {
  return {
    emulator_id: "psp",
    runtime_installed: mockRuntimeInstalled,
    runtime_version: mockRuntimeVersion,
    runtime_source: mockRuntimeSource,
    appimage_path: MOCK_PSP_APPIMAGE,
    wrapper_path: MOCK_PSP_WRAPPER,
    root_dir: MOCK_PSP_ROOT,
    roms_dir: MOCK_PSP_ROMS,
    memstick_dir: MOCK_PSP_MEMSTICK,
    savedata_dir: MOCK_PSP_SAVEDATA,
    states_dir: MOCK_PSP_STATES,
    free_bytes: 164_926_744_166,
    total_bytes: 472_000_000_000,
    requires_bios: false,
    preset: { ...mockPreset },
    console_shortcut: mockConsoleShortcut ? { ...mockConsoleShortcut } : null,
    games: mockGames.map((g) => ({ ...g })),
    active_account_id: accountId || "102938475",
    warnings: [],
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

export async function applyPspGoldenPreset(
  req: ApplyPspPresetRequest,
): Promise<ApplyPspPresetResult> {
  if (isTauriRuntime()) {
    return invoke<ApplyPspPresetResult>("apply_psp_golden_preset", { req });
  }
  await delay(160);
  const nextRes = req.internal_resolution ?? mockPreset.internal_resolution ?? 4;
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

export async function pickPspGameFiles(): Promise<string[]> {
  if (isTauriRuntime()) {
    return invoke<string[]>("pick_psp_game_files");
  }
  await delay(120);
  return ["/home/deck/Downloads/God_of_War_Ghost_of_Sparta_USA.iso"];
}

export async function importPspGameFiles(paths: string[]): Promise<PspImportResult> {
  if (isTauriRuntime()) {
    return invoke<PspImportResult>("import_psp_game_files", { paths });
  }
  await delay(220);
  const imported: string[] = [];
  for (const raw of paths) {
    const fileName = raw.split("/").pop() || "PSP_Game.iso";
    const ext = fileName.includes(".") ? fileName.split(".").pop()!.toUpperCase() : "ISO";
    const format = ["ISO", "CSO", "CHD", "PBP"].includes(ext) ? ext : "ISO";
    const cleanStem = fileName.replace(/\.[^.]+$/, "").replace(/_/g, " ");
    const targetPath = `${MOCK_PSP_ROMS}/${fileName}`;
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
    message: `已导入 ${imported.length} 个自备 PSP 游戏镜像到 ~/Games/PSP/roms/`,
  };
}

export async function openPspFolder(kind: PspFolderKind): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("open_psp_folder", { kind });
  }
  await delay(90);
  const map: Record<PspFolderKind, string> = {
    roms: MOCK_PSP_ROMS,
    saves: MOCK_PSP_SAVEDATA,
    states: MOCK_PSP_STATES,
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

  const consoleName = req.custom_name?.trim() || "PPSSPP · PSP 掌机模式";
  const appid = mockConsoleShortcut?.appid_u32 ?? 3182941021;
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
    cleared_stale_proton: false,
    message: `已同步「${consoleName}」到 Steam 游戏模式（原生 Linux）`,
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
    message: `已将 ${found?.file_name ?? gamePath} 移入系统回收站`,
  };
}

export async function startPspLanDrop(preferredIp?: string | null): Promise<LanDropStatus> {
  if (isTauriRuntime()) {
    return invoke<LanDropStatus>("start_psp_lan_drop", {
      preferredIp: preferredIp ?? null,
    });
  }
  await delay(130);
  const chosen =
    MOCK_LAN_IPS.find((c) => c.ip === preferredIp)?.ip ?? MOCK_LAN_IPS[0].ip;
  const port = 47821;
  const url = `http://${chosen}:${port}/?t=${mockLanToken}`;
  const { qr_size, qr_svg_path } = buildPreviewQrPath(url);
  mockLanDrop = {
    running: true,
    target_dir: MOCK_PSP_ROMS,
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
