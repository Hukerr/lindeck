import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import type { SteamAccountInfo } from "./games_api";

// ==================== Exact Tauri IPC Types (1:1 with core/bloodborne.rs) ====================

export type BloodborneRuntimeHealth =
  | "not_installed"
  | "ready"
  | "corrupted"
  | "missing_exec_perm"
  | "missing_wrapper";

export type BloodborneVerificationTier =
  | "verified"
  | "supported_unverified"
  | "unsupported";

export type BloodborneStorageLocation = "ssd" | "microsd" | "custom" | "unset";

export type BloodborneFolderPickKind =
  | "game"
  | "dlc"
  | "backup_export"
  | "backup_zip";

export type BloodborneOpenFolderKind =
  | "game"
  | "saves"
  | "backups"
  | "logs"
  | "runtime";

export type BloodborneLaunchMode = "play" | "launcher";

export type BloodborneBackupFormat = "lindeck_snapshot" | "upstream_compat";

export type BloodborneInstallStage =
  | "idle"
  | "fetching_manifest"
  | "downloading"
  | "verifying"
  | "rotating"
  | "installing"
  | "done"
  | "cancelled"
  | "error";

export interface BloodborneStorageMount {
  label: string;
  mount_path: string;
  free_bytes: number;
  total_bytes: number;
  recommended_backup_dir: string;
}

export interface BloodborneCheckItem {
  id: string;
  label: string;
  status: "pass" | "warn" | "fail" | string;
  detail: string;
}

export interface BloodborneGameDirCheck {
  game_dir: string;
  dlc_dir: string | null;
  ready_to_play: boolean;
  is_v109: boolean;
  title_id: string | null;
  edition_label: string;
  region_label: string;
  verification_tier: BloodborneVerificationTier | string;
  app_version: string | null;
  install_dir_savedata: string | null;
  includes_old_hunters_dlc: boolean;
  dlc_entitlement_count: number;
  dlc_warnings: string[];
  checks: BloodborneCheckItem[];
  blocking_issues: string[];
  warnings: string[];
}

export interface BloodborneHubOverview {
  // Environment
  vulkan_1_3_supported: boolean | null;
  vulkan_gpu_name: string | null;
  vulkan_detail: string;
  free_memory_mb: number;
  total_memory_mb: number;
  memory_ok: boolean;
  cjk_font_detected: boolean;
  cjk_font_path: string | null;
  internal_free_bytes: number | null;
  microsd_mounts: BloodborneStorageMount[];

  // Runtime & Rollback
  runtime_health: BloodborneRuntimeHealth | string;
  runtime_health_detail: string | null;
  runtime_installed: boolean;
  runtime_version: string | null;
  upstream_tag: string | null;
  provider: string;
  runtime_path: string;
  wrapper_path: string;
  runtime_size_bytes: number;
  use_extract_and_run: boolean;
  rollback_available: boolean;
  previous_version: string | null;
  previous_installed_at: string | null;
  latest_remote_version: string | null;
  latest_remote_sequence: number | null;
  latest_remote_size_bytes?: number | null;
  update_available: boolean;
  skipped_version: string | null;
  remote_check_error: string | null;
  is_game_running: boolean;
  is_launcher_running: boolean;

  // Live Upstream Config & Dynamic Save Location
  game_dir: string | null;
  game_dir_storage: BloodborneStorageLocation | string;
  game_dir_mounted: boolean;
  dlc_dir: string | null;
  game_check: BloodborneGameDirCheck | null;
  effective_user_dir: string;
  effective_savedata_dir: string | null;
  save_id: string | null;
  saves_storage_location: "ssd" | "microsd" | "custom" | string;
  saves_on_removable_warning: boolean;
  user_dir_warning?: string | null;
  saves_total_bytes: number;
  save_file_count: number;
  trophy_count: number;
  latest_backup_at: string | null;
  backup_count: number;

  // Preset State
  preset_applied: boolean;
  preset_can_revert: boolean;
  current_output_res: string;
  current_upscaler: string;
  current_preset: string;
  current_fps_mode: string;
  current_fps_limit: number;
  current_frame_gen: string;
  current_ui_language: string;

  // Steam Shortcut State
  steam_accounts: SteamAccountInfo[];
  managed_shortcut_present: boolean;
  managed_shortcut_appid: number | null;
  managed_shortcut_name: string | null;
  managed_shortcut_has_stale_proton: boolean;
  external_bloodborne_shortcuts: string[];
}

export interface BloodborneInstallProgress {
  active: boolean;
  stage: BloodborneInstallStage | string;
  source: string;
  build_version: string | null;
  current_chunk: number;
  total_chunks: number;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
  error: string | null;
  pre_upgrade_backup_path: string | null;
}

export interface BloodborneGamePathsResult {
  game_dir: string;
  dlc_dir: string | null;
  settings_path: string;
  game_check: BloodborneGameDirCheck;
  message: string;
}

export interface BloodbornePresetDiffItem {
  file: string;
  key: string;
  label: string;
  current_value: string;
  target_value: string;
  will_change: boolean;
}

export interface BloodbornePresetDiff {
  items: BloodbornePresetDiffItem[];
  has_changes: boolean;
  preset_already_applied: boolean;
  can_revert: boolean;
  summary: string;
}

export interface BloodbornePresetApplyResult {
  settings_path: string;
  ini_path: string;
  snapshot_saved: boolean;
  changed_count: number;
  can_revert: boolean;
  message: string;
}

export interface BloodborneRollbackResult {
  active_version: string;
  previous_version: string | null;
  release_sequence: number;
  max_seen_release_sequence: number;
  message: string;
}

export interface BloodborneRepairResult {
  runtime_health: string;
  use_extract_and_run: boolean;
  wrapper_path: string;
  message: string;
}

export interface BloodborneLaunchResult {
  mode: string;
  launched: boolean;
  message: string;
}

export interface BloodborneShortcutSyncResult {
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  app_name: string;
  account_id: string;
  steam_restarted: boolean;
  cleared_stale_proton: boolean;
  message: string;
}

export interface BloodborneSaveFileEntry {
  file_name: string;
  save_id: string;
  path: string;
  size_bytes: number;
  modified_at: string;
  is_backup_file: boolean;
}

export interface BloodborneTrophyEntry {
  name: string;
  path: string;
  file_count: number;
  size_bytes: number;
  modified_at: string;
}

export interface BloodborneSaveBackupEntry {
  file_name: string;
  path: string;
  format: BloodborneBackupFormat | string;
  has_bbport_ini: boolean;
  save_id: string | null;
  size_bytes: number;
  created_at: string;
  location_label: string;
}

export interface BloodborneSavesOverview {
  effective_user_dir: string;
  default_ssd_user_dir: string;
  saves_storage_location: string;
  saves_on_removable_warning: boolean;
  user_dir_warning?: string | null;
  save_id: string | null;
  savedata_total_bytes: number;
  trophies_total_bytes: number;
  backups_dir: string;
  save_slots: BloodborneSaveFileEntry[];
  trophies: BloodborneTrophyEntry[];
  backups: BloodborneSaveBackupEntry[];
  export_targets: BloodborneStorageMount[];
}

export interface BloodborneSaveBackupResult {
  backup_path: string;
  file_name: string;
  format: string;
  included_entries: number;
  included_bbport_ini: boolean;
  size_bytes: number;
  message: string;
}

export interface BloodborneBackupInspectResult {
  zip_path: string;
  file_name: string;
  detected_format: BloodborneBackupFormat | string;
  has_bbport_ini: boolean;
  entry_count: number;
  total_uncompressed_bytes: number;
  source_save_ids: string[];
  has_bare_sprj0005: boolean;
  current_game_save_id: string | null;
  recommended_target_save_id: string | null;
  is_cross_region: boolean;
  requires_source_selection: boolean;
  notice: string | null;
}

export interface BloodborneSaveRestoreResult {
  restored_entries: number;
  restored_bbport_ini: boolean;
  detected_format: string;
  pre_restore_backup_path: string | null;
  target_user_dir: string;
  source_save_id?: string | null;
  target_save_id?: string | null;
  restored_save_ids?: string[];
  cross_region_mapped?: boolean;
  message: string;
}

export interface BloodborneMigrateSavesResult {
  source_user_dir: string;
  target_user_dir: string;
  migrated_files: number;
  migrated_bytes: number;
  message: string;
}

export interface BloodborneRecentLog {
  log_path: string | null;
  file_name: string | null;
  modified_at: string | null;
  line_count: number;
  truncated: boolean;
  content: string;
  diagnosis: string | null;
}

// ==================== Stateful Preview-Mode Fixtures (!isTauriRuntime) ====================

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function mockSteamUri(appidU32: number): string {
  const id64 = (BigInt(appidU32 >>> 0) << 32n) | 0x02000000n;
  return `steam://rungameid/${id64.toString()}`;
}

function mockRungameIdNumber(appidU32: number): number {
  return (appidU32 >>> 0) * 4294967296 + 33554432;
}

const MOCK_HOME = "/home/deck";
const MOCK_RUNTIME_DIR = `${MOCK_HOME}/.local/share/lindeck/runtimes/bloodborne`;
const MOCK_APPIMAGE = `${MOCK_RUNTIME_DIR}/Bloodborne-bbport.AppImage`;
const MOCK_WRAPPER = `${MOCK_RUNTIME_DIR}/launch-bloodborne.sh`;
const MOCK_SETTINGS_PATH = `${MOCK_HOME}/.config/bbport-launcher/settings.json`;
const MOCK_INI_PATH = `${MOCK_HOME}/.local/share/bbport/bbport.ini`;
const MOCK_SSD_USER_DIR = `${MOCK_HOME}/.local/share/bbport/user`;
const MOCK_BACKUPS_DIR = `${MOCK_HOME}/Games/Bloodborne/backups`;
const MOCK_LOGS_DIR = `${MOCK_HOME}/.local/share/bbport/logs`;
const MOCK_SD_MOUNT = "/run/media/deck/SD512G";
const MOCK_SD_GAME_DIR = `${MOCK_SD_MOUNT}/Games/Bloodborne/CUSA03023`;

const MOCK_MICROSD_MOUNTS: BloodborneStorageMount[] = [
  {
    label: "microSD · SD512G",
    mount_path: MOCK_SD_MOUNT,
    free_bytes: 137_438_953_472,
    total_bytes: 512_110_190_592,
    recommended_backup_dir: `${MOCK_SD_MOUNT}/Games/Bloodborne/backups`,
  },
];

const MOCK_STEAM_ACCOUNTS: SteamAccountInfo[] = [
  {
    account_id: "102938475",
    persona_name: "DeckHunter",
    most_recent: true,
    timestamp: 1776100000,
    shortcuts_vdf_path: `${MOCK_HOME}/.local/share/Steam/userdata/102938475/config/shortcuts.vdf`,
    shortcuts_exists: true,
  },
];

interface MockPresetValues {
  ui_language: string;
  fullscreen: boolean;
  fps_mode: string;
  fps_limit: number;
  output_res: string;
  aspect_ratio: string;
  upscaler: string;
  preset: string;
  frame_generation: string;
  frame_generation_multiplier: string | null;
}

const TARGET_PRESET: MockPresetValues = {
  ui_language: "zh_CN",
  fullscreen: true,
  fps_mode: "uncap",
  fps_limit: 40,
  output_res: "auto",
  aspect_ratio: "auto",
  upscaler: "fsr3",
  preset: "1",
  frame_generation: "off",
  frame_generation_multiplier: null,
};

let mockRuntimeHealth: BloodborneRuntimeHealth = "ready";
let mockRuntimeHealthDetail: string | null = null;
let mockRuntimeInstalled = true;
let mockRuntimeVersion: string | null = "0.70-linux.12-lindeck.1";
let mockUpstreamTag: string | null = "0.70-linux.12";
let mockRuntimeSequence = 12;
let mockMaxSeenSequence = 12;
let mockRuntimeSizeBytes = 187_285_504; // 178.61 MiB (actual signed 0.70-linux.12-lindeck.1)
let mockUseExtractAndRun = false;

let mockRollbackAvailable = true;
let mockPreviousVersion: string | null = "0.70-linux.11-lindeck.1";
let mockPreviousSequence = 11;
let mockPreviousInstalledAt: string | null = "2026-04-10T11:30:00Z";

let mockLatestRemoteVersion: string | null = null;
let mockLatestRemoteSequence: number | null = null;
let mockLatestRemoteSizeBytes: number | null = 187_285_504;
let mockSkippedVersion: string | null = null;
let mockRemoteCheckError: string | null = null;

let mockGameDir: string | null = MOCK_SD_GAME_DIR;
let mockDlcDir: string | null = null;
let mockEffectiveUserDir = MOCK_SSD_USER_DIR;
let mockSavesStorageLocation: "ssd" | "microsd" | "custom" = "ssd";

let mockCurrentPreset: MockPresetValues = {
  ui_language: "en_US",
  fullscreen: true,
  fps_mode: "30",
  fps_limit: 30,
  output_res: "1080p",
  aspect_ratio: "16:9",
  upscaler: "off",
  preset: "2",
  frame_generation: "off",
  frame_generation_multiplier: null,
};
let mockSavedPresetSnapshot: MockPresetValues | null = null;

let mockManagedShortcutPresent = true;
let mockManagedShortcutAppId: number | null = 3741298511;
let mockManagedShortcutName: string | null = "血源诅咒 · LinDeck";
let mockManagedShortcutHasStaleProton = false;
let mockExternalShortcuts: string[] = [];

let mockSaveSlots: BloodborneSaveFileEntry[] = [
  {
    file_name: "userdata0000",
    save_id: "1",
    path: `${MOCK_SSD_USER_DIR}/savedata/1/SPRJ0005/userdata0000`,
    size_bytes: 7_340_032,
    modified_at: "2026-04-16T18:42:15Z",
    is_backup_file: false,
  },
  {
    file_name: "userdata0000.bak",
    save_id: "1",
    path: `${MOCK_SSD_USER_DIR}/savedata/1/SPRJ0005/userdata0000.bak`,
    size_bytes: 7_340_032,
    modified_at: "2026-04-16T18:10:02Z",
    is_backup_file: true,
  },
];

let mockTrophies: BloodborneTrophyEntry[] = [
  {
    name: "NPWR07479_00",
    path: `${MOCK_SSD_USER_DIR}/trophy/NPWR07479_00`,
    file_count: 12,
    size_bytes: 209_715,
    modified_at: "2026-04-16T18:35:00Z",
  },
];

let mockBackups: BloodborneSaveBackupEntry[] = [
  {
    file_name: "bb-snapshot-20260416-184500.zip",
    path: `${MOCK_BACKUPS_DIR}/bb-snapshot-20260416-184500.zip`,
    format: "lindeck_snapshot",
    has_bbport_ini: true,
    save_id: "1",
    size_bytes: 14_892_416,
    created_at: "2026-04-16T18:45:00Z",
    location_label: "内置 SSD",
  },
  {
    file_name: "bb-upstream-compat-1_SPRJ0005-20260415-213012.zip",
    path: `${MOCK_SD_MOUNT}/Games/Bloodborne/backups/bb-upstream-compat-1_SPRJ0005-20260415-213012.zip`,
    format: "upstream_compat",
    has_bbport_ini: false,
    save_id: "1",
    size_bytes: 14_680_064,
    created_at: "2026-04-15T21:30:12Z",
    location_label: "microSD · SD512G",
  },
];

let mockInstallProgress: BloodborneInstallProgress = {
  active: false,
  stage: "idle",
  source: "",
  build_version: null,
  current_chunk: 0,
  total_chunks: 0,
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  message: "",
  error: null,
  pre_upgrade_backup_path: null,
};
let mockInstallCancelled = false;

function buildMockGameCheck(
  gameDir: string,
  dlcDir: string | null,
): BloodborneGameDirCheck {
  const trimmed = gameDir.trim();
  const lower = trimmed.toLowerCase();

  if (!trimmed) {
    return {
      game_dir: trimmed,
      dlc_dir: dlcDir,
      ready_to_play: false,
      is_v109: false,
      title_id: null,
      edition_label: "未指定目录",
      region_label: "未知",
      verification_tier: "unsupported",
      app_version: null,
      install_dir_savedata: null,
      includes_old_hunters_dlc: false,
      dlc_entitlement_count: 0,
      dlc_warnings: [],
      checks: [
        {
          id: "game_dir",
          label: "游戏根目录存在性",
          status: "fail",
          detail: "请先指定已解包的《血源诅咒》v1.09 游戏目录",
        },
      ],
      blocking_issues: ["游戏目录为空，请选择已解包的 PS4 游戏目录。"],
      warnings: [],
    };
  }

  if (lower.endsWith(".pkg")) {
    return {
      game_dir: trimmed,
      dlc_dir: dlcDir,
      ready_to_play: false,
      is_v109: false,
      title_id: null,
      edition_label: "未解包 PKG 文件（不可直接使用）",
      region_label: "未知",
      verification_tier: "unsupported",
      app_version: null,
      install_dir_savedata: null,
      includes_old_hunters_dlc: false,
      dlc_entitlement_count: 0,
      dlc_warnings: [],
      checks: [
        {
          id: "pkg_reject",
          label: "已解包目录检查",
          status: "fail",
          detail: "所选路径为 .pkg 封包文件，请先解包得到含 eboot.bin 的游戏目录",
        },
      ],
      blocking_issues: [
        "不能直接选择 .pkg 文件，请先解包并合并 v1.09 补丁后再指定目录。",
      ],
      warnings: [],
    };
  }

  const upper = trimmed.toUpperCase();
  let titleId = "CUSA03023";
  let editionLabel = "亚/港版老猎人版 · 含官中 (CUSA03023)";
  let regionLabel = "亚/港版 (AS/HK)";
  let tier: BloodborneVerificationTier = "supported_unverified";
  let includesDlc = true;

  if (upper.includes("CUSA03173")) {
    titleId = "CUSA03173";
    editionLabel = "欧版年度版 GOTY · 上游开发基准 (CUSA03173)";
    regionLabel = "欧版 (EU)";
    tier = "verified";
    includesDlc = true;
  } else if (upper.includes("CUSA00900")) {
    titleId = "CUSA00900";
    editionLabel = "美版本体 (CUSA00900)";
    regionLabel = "美版 (US)";
    tier = "verified";
    includesDlc = false;
  } else if (upper.includes("CUSA03014")) {
    titleId = "CUSA03014";
    editionLabel = "日版老猎人版 (CUSA03014)";
    regionLabel = "日版 (JP)";
    tier = "supported_unverified";
    includesDlc = true;
  } else if (upper.includes("CUSA01363")) {
    titleId = "CUSA01363";
    editionLabel = "亚/港版本体 (CUSA01363)";
    regionLabel = "亚/港版 (AS/HK)";
    tier = "supported_unverified";
    includesDlc = false;
  }

  const warnings: string[] = [];
  if (tier === "supported_unverified") {
    warnings.push(
      `当前为支持的零售版 ${titleId}（尚未完成上游全流程实机回归校验，对比基准 CUSA03173 / CUSA00900 建议进游戏后实机确认过场与界面显示）。`,
    );
  }
  const dlcWarnings: string[] = [];
  if (!includesDlc && !dlcDir) {
    dlcWarnings.push(
      "当前识别为本体版且未配置 DLC 目录；如需游玩《老猎人》扩展包，请补充指定 DLC 授权目录。",
    );
  }

  return {
    game_dir: trimmed,
    dlc_dir: dlcDir,
    ready_to_play: true,
    is_v109: true,
    title_id: titleId,
    edition_label: editionLabel,
    region_label: regionLabel,
    verification_tier: tier,
    app_version: "01.09",
    install_dir_savedata: "SPRJ0005",
    includes_old_hunters_dlc: includesDlc,
    dlc_entitlement_count: dlcDir ? 1 : 0,
    dlc_warnings: dlcWarnings,
    checks: [
      {
        id: "eboot",
        label: "主程序 eboot.bin",
        status: "pass",
        detail: "已检出干净 PS4 ELF64 主程序，未见旧版 60 FPS 硬改特征",
      },
      {
        id: "param_sfo",
        label: "版本元数据 sce_sys/param.sfo",
        status: "pass",
        detail: `${titleId} · APP_VER 01.09 · SAVEDATA SPRJ0005`,
      },
      {
        id: "sce_modules",
        label: "关键运行库 sce_module/*.prx",
        status: "pass",
        detail: "libc.prx 与 libSceFios2.prx 均完整存在",
      },
      {
        id: "shaders",
        label: "着色器目录 dvdroot_ps4/shader/",
        status: "pass",
        detail: "目录可读且 .dcx 文件头抽样正常",
      },
      {
        id: "verification_tier",
        label: "上游版本验证层级",
        status: tier === "verified" ? "pass" : "warn",
        detail:
          tier === "verified"
            ? `已验证 1.09 基准版本 (${titleId})`
            : `支持的零售版 (${titleId})，尚未完成上游全流程实机回归校验`,
      },
      {
        id: "dlc",
        label: "《老猎人》DLC 状态",
        status: includesDlc || dlcDir ? "pass" : "warn",
        detail: includesDlc
          ? "当前版本已内置《老猎人》DLC，无需额外目录"
          : dlcDir
            ? `已挂载外部 DLC 授权目录 (${dlcDir})`
            : "本体版未指定 DLC 目录（可正常游玩本体）",
      },
    ],
    blocking_issues: [],
    warnings,
  };
}

function buildMockPresetDiff(): BloodbornePresetDiff {
  const cur = mockCurrentPreset;
  const items: BloodbornePresetDiffItem[] = [
    {
      file: "settings.json",
      key: "ui_language",
      label: "启动器界面语言",
      current_value: cur.ui_language,
      target_value: TARGET_PRESET.ui_language,
      will_change: cur.ui_language !== TARGET_PRESET.ui_language,
    },
    {
      file: "settings.json",
      key: "fullscreen",
      label: "全屏启动",
      current_value: String(cur.fullscreen),
      target_value: String(TARGET_PRESET.fullscreen),
      will_change: cur.fullscreen !== TARGET_PRESET.fullscreen,
    },
    {
      file: "settings.json",
      key: "fps_mode",
      label: "帧率模式",
      current_value: cur.fps_mode,
      target_value: TARGET_PRESET.fps_mode,
      will_change: cur.fps_mode !== TARGET_PRESET.fps_mode,
    },
    {
      file: "settings.json",
      key: "fps_limit",
      label: "目标帧率上限",
      current_value: `${cur.fps_limit} FPS`,
      target_value: `${TARGET_PRESET.fps_limit} FPS`,
      will_change: cur.fps_limit !== TARGET_PRESET.fps_limit,
    },
    {
      file: "bbport.ini",
      key: "output_res",
      label: "输出分辨率",
      current_value: cur.output_res,
      target_value: TARGET_PRESET.output_res,
      will_change: cur.output_res !== TARGET_PRESET.output_res,
    },
    {
      file: "bbport.ini",
      key: "aspect_ratio",
      label: "画面比例",
      current_value: cur.aspect_ratio,
      target_value: TARGET_PRESET.aspect_ratio,
      will_change: cur.aspect_ratio !== TARGET_PRESET.aspect_ratio,
    },
    {
      file: "bbport.ini",
      key: "upscaler",
      label: "超分引擎",
      current_value: cur.upscaler,
      target_value: TARGET_PRESET.upscaler,
      will_change: cur.upscaler !== TARGET_PRESET.upscaler,
    },
    {
      file: "bbport.ini",
      key: "preset",
      label: "画质预设档位",
      current_value: cur.preset,
      target_value: TARGET_PRESET.preset,
      will_change: cur.preset !== TARGET_PRESET.preset,
    },
    {
      file: "bbport.ini",
      key: "frame_generation",
      label: "帧生成",
      current_value: cur.frame_generation,
      target_value: TARGET_PRESET.frame_generation,
      will_change: cur.frame_generation !== TARGET_PRESET.frame_generation,
    },
    {
      file: "bbport.ini",
      key: "frame_generation_multiplier",
      label: "残留帧生成倍率键",
      current_value: cur.frame_generation_multiplier ?? "无（已清洁）",
      target_value: "移除",
      will_change: cur.frame_generation_multiplier !== null,
    },
  ];
  const changed = items.filter((i) => i.will_change).length;
  return {
    items,
    has_changes: changed > 0,
    preset_already_applied: changed === 0,
    can_revert: mockSavedPresetSnapshot !== null,
    summary:
      changed === 0
        ? "当前配置已符合 Steam Deck OLED 40Hz 均衡预设（FSR 3 + 均衡画质 + 40 FPS + 简中）"
        : `将精准合并更新 ${changed} 项参数（不改动在线账号、密码、令牌与其余自定义项）`,
  };
}

function classifyMockGameStorage(dir: string | null): BloodborneStorageLocation {
  if (!dir || !dir.trim()) return "unset";
  if (dir.startsWith("/run/media/")) return "microsd";
  if (dir.startsWith(MOCK_HOME)) return "ssd";
  return "custom";
}

function buildMockOverview(): BloodborneHubOverview {
  const diff = buildMockPresetDiff();
  const gameCheck = mockGameDir ? buildMockGameCheck(mockGameDir, mockDlcDir) : null;
  const savedataBytes = mockSaveSlots.reduce((acc, s) => acc + s.size_bytes, 0);
  const trophiesBytes = mockTrophies.reduce((acc, t) => acc + t.size_bytes, 0);
  const updateAvail =
    mockLatestRemoteVersion !== null &&
    mockLatestRemoteSequence !== null &&
    mockLatestRemoteSequence > mockRuntimeSequence &&
    mockLatestRemoteVersion !== mockRuntimeVersion;

  return {
    vulkan_1_3_supported: true,
    vulkan_gpu_name: "AMD Custom GPU 0932 (RADV VANGOGH)",
    vulkan_detail: "Mesa RADV Vulkan 1.3.296 · 支持游戏内存直访与 AMD FSR 3.1",
    free_memory_mb: 11059,
    total_memory_mb: 15155,
    memory_ok: true,
    cjk_font_detected: true,
    cjk_font_path: "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    internal_free_bytes: 164_926_744_166,
    microsd_mounts: MOCK_MICROSD_MOUNTS.map((m) => ({ ...m })),

    runtime_health: mockRuntimeHealth,
    runtime_health_detail: mockRuntimeHealthDetail,
    runtime_installed: mockRuntimeInstalled,
    runtime_version: mockRuntimeVersion,
    upstream_tag: mockUpstreamTag,
    provider: "lindeck-nodlss",
    runtime_path: MOCK_APPIMAGE,
    wrapper_path: MOCK_WRAPPER,
    runtime_size_bytes: mockRuntimeInstalled ? mockRuntimeSizeBytes : 0,
    use_extract_and_run: mockUseExtractAndRun,
    rollback_available: mockRollbackAvailable,
    previous_version: mockPreviousVersion,
    previous_installed_at: mockPreviousInstalledAt,
    latest_remote_version: mockLatestRemoteVersion,
    latest_remote_sequence: mockLatestRemoteSequence,
    latest_remote_size_bytes: mockLatestRemoteSizeBytes,
    update_available: updateAvail,
    skipped_version: mockSkippedVersion,
    remote_check_error: mockRemoteCheckError,
    is_game_running: false,
    is_launcher_running: false,

    game_dir: mockGameDir,
    game_dir_storage: classifyMockGameStorage(mockGameDir),
    game_dir_mounted: Boolean(mockGameDir),
    dlc_dir: mockDlcDir,
    game_check: gameCheck,
    effective_user_dir: mockEffectiveUserDir,
    effective_savedata_dir: `${mockEffectiveUserDir}/savedata/1/SPRJ0005`,
    save_id: "1",
    saves_storage_location: mockSavesStorageLocation,
    saves_on_removable_warning: mockSavesStorageLocation === "microsd",
    saves_total_bytes: savedataBytes + trophiesBytes,
    save_file_count: mockSaveSlots.length,
    trophy_count: mockTrophies.length,
    latest_backup_at: mockBackups[0]?.created_at ?? null,
    backup_count: mockBackups.length,

    preset_applied: diff.preset_already_applied,
    preset_can_revert: diff.can_revert,
    current_output_res: mockCurrentPreset.output_res,
    current_upscaler: mockCurrentPreset.upscaler,
    current_preset: mockCurrentPreset.preset,
    current_fps_mode: mockCurrentPreset.fps_mode,
    current_fps_limit: mockCurrentPreset.fps_limit,
    current_frame_gen: mockCurrentPreset.frame_generation,
    current_ui_language: mockCurrentPreset.ui_language,

    steam_accounts: MOCK_STEAM_ACCOUNTS.map((a) => ({ ...a })),
    managed_shortcut_present: mockManagedShortcutPresent,
    managed_shortcut_appid: mockManagedShortcutAppId,
    managed_shortcut_name: mockManagedShortcutName,
    managed_shortcut_has_stale_proton: mockManagedShortcutHasStaleProton,
    external_bloodborne_shortcuts: [...mockExternalShortcuts],
  };
}

function buildMockSavesOverview(): BloodborneSavesOverview {
  return {
    effective_user_dir: mockEffectiveUserDir,
    default_ssd_user_dir: MOCK_SSD_USER_DIR,
    saves_storage_location: mockSavesStorageLocation,
    saves_on_removable_warning: mockSavesStorageLocation === "microsd",
    save_id: "1",
    savedata_total_bytes: mockSaveSlots.reduce((acc, s) => acc + s.size_bytes, 0),
    trophies_total_bytes: mockTrophies.reduce((acc, t) => acc + t.size_bytes, 0),
    backups_dir: MOCK_BACKUPS_DIR,
    save_slots: mockSaveSlots.map((s) => ({ ...s })),
    trophies: mockTrophies.map((t) => ({ ...t })),
    backups: mockBackups.map((b) => ({ ...b })),
    export_targets: MOCK_MICROSD_MOUNTS.map((m) => ({ ...m })),
  };
}

// ==================== 22 Public Tauri IPC Wrappers ====================

export async function inspectBloodborneHub(opts?: {
  checkRemote?: boolean;
}): Promise<BloodborneHubOverview> {
  if (isTauriRuntime()) {
    return invoke<BloodborneHubOverview>("inspect_bloodborne_hub", {
      checkRemote: opts?.checkRemote ?? false,
    });
  }
  await delay(opts?.checkRemote ? 280 : 100);
  if (opts?.checkRemote) {
    mockRemoteCheckError = null;
    const remoteSeq = Math.max(13, mockMaxSeenSequence);
    const remoteVer = `0.70-linux.${remoteSeq}-lindeck.1`;
    mockLatestRemoteVersion = remoteVer;
    mockLatestRemoteSequence = remoteSeq;
    mockLatestRemoteSizeBytes = 187_285_504;
  }
  return buildMockOverview();
}

export async function inspectBloodborneGameDir(args: {
  gameDir: string;
  dlcDir?: string | null;
}): Promise<BloodborneGameDirCheck> {
  if (isTauriRuntime()) {
    return invoke<BloodborneGameDirCheck>("inspect_bloodborne_game_dir", {
      gameDir: args.gameDir,
      dlcDir: args.dlcDir ?? null,
    });
  }
  await delay(140);
  return buildMockGameCheck(args.gameDir, args.dlcDir ?? null);
}

export async function pickBloodborneFolder(args: {
  kind: BloodborneFolderPickKind;
}): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("pick_bloodborne_folder", {
      kind: args.kind,
    });
  }
  await delay(120);
  switch (args.kind) {
    case "game":
      return MOCK_SD_GAME_DIR;
    case "dlc":
      return `${MOCK_SD_MOUNT}/Games/Bloodborne/DLC_OldHunters`;
    case "backup_export":
      return `${MOCK_SD_MOUNT}/Games/Bloodborne/backups`;
    case "backup_zip":
      return mockBackups[0]?.path ?? `${MOCK_BACKUPS_DIR}/bb-snapshot-20260416-184500.zip`;
  }
}

export async function setBloodborneGamePaths(args: {
  gameDir: string;
  dlcDir?: string | null;
}): Promise<BloodborneGamePathsResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneGamePathsResult>("set_bloodborne_game_paths", {
      gameDir: args.gameDir,
      dlcDir: args.dlcDir ?? null,
    });
  }
  await delay(160);
  const check = buildMockGameCheck(args.gameDir, args.dlcDir ?? null);
  mockGameDir = args.gameDir.trim() || null;
  mockDlcDir = args.dlcDir?.trim() || null;
  return {
    game_dir: args.gameDir.trim(),
    dlc_dir: mockDlcDir,
    settings_path: MOCK_SETTINGS_PATH,
    game_check: check,
    message: check.ready_to_play
      ? `已写入游戏目录并通过 Layer-1 体检（${check.edition_label}）`
      : "已保存目录路径，但体检发现阻塞项，请按提示排查。",
  };
}

export async function startBloodborneRuntimeInstall(): Promise<BloodborneInstallProgress> {
  if (isTauriRuntime()) {
    return invoke<BloodborneInstallProgress>("start_bloodborne_runtime_install", {});
  }
  if (mockInstallProgress.active) {
    return { ...mockInstallProgress };
  }

  const targetSeq = Math.max(mockRuntimeSequence + 1, mockLatestRemoteSequence ?? 13);
  const targetVer = `0.70-linux.${targetSeq}-lindeck.1`;
  const totalBytes = 154_140_672;
  const totalChunks = 3;

  mockInstallCancelled = false;
  mockInstallProgress = {
    active: true,
    stage: "fetching_manifest",
    source: "GitCode 国内镜像",
    build_version: targetVer,
    current_chunk: 0,
    total_chunks: totalChunks,
    downloaded_bytes: 0,
    total_bytes: totalBytes,
    percent: 4,
    message: "正在校验 Ed25519 签名清单（GitCode 国内镜像）…",
    error: null,
    pre_upgrade_backup_path: mockRuntimeInstalled
      ? `${MOCK_BACKUPS_DIR}/bb-pre-upgrade-auto.zip`
      : null,
  };

  void (async () => {
    for (let c = 1; c <= totalChunks; c += 1) {
      await delay(380);
      if (mockInstallCancelled) {
        mockInstallProgress = {
          ...mockInstallProgress,
          active: false,
          stage: "cancelled",
          message: "已取消下载（已完成分片保留，下次可断点续传）",
        };
        return;
      }
      const downloaded = Math.round((totalBytes * c) / totalChunks);
      mockInstallProgress = {
        ...mockInstallProgress,
        stage: "downloading",
        current_chunk: c,
        downloaded_bytes: downloaded,
        percent: Math.round((c / totalChunks) * 76) + 8,
        message: `正在分片下载 LinDeck 无 DLSS 运行器（分片 ${c}/${totalChunks}）…`,
      };
    }

    await delay(280);
    if (mockInstallCancelled) {
      mockInstallProgress = {
        ...mockInstallProgress,
        active: false,
        stage: "cancelled",
        message: "已取消下载（已完成分片保留，下次可断点续传）",
      };
      return;
    }

    mockInstallProgress = {
      ...mockInstallProgress,
      stage: "verifying",
      percent: 90,
      message: "正在校验整包 SHA-256 与 ELF64 x86_64 可执行头…",
    };
    await delay(240);

    if (mockRuntimeInstalled && mockRuntimeVersion) {
      mockPreviousVersion = mockRuntimeVersion;
      mockPreviousSequence = mockRuntimeSequence;
      mockPreviousInstalledAt = new Date().toISOString();
      mockRollbackAvailable = true;
    }

    mockRuntimeInstalled = true;
    mockRuntimeHealth = "ready";
    mockRuntimeHealthDetail = null;
    mockRuntimeVersion = targetVer;
    mockUpstreamTag = `0.70-linux.${targetSeq}`;
    mockRuntimeSequence = targetSeq;
    mockMaxSeenSequence = Math.max(mockMaxSeenSequence, targetSeq);
    mockRuntimeSizeBytes = totalBytes;
    mockLatestRemoteVersion = targetVer;
    mockLatestRemoteSequence = targetSeq;

    mockInstallProgress = {
      ...mockInstallProgress,
      active: false,
      stage: "done",
      percent: 100,
      message: `《血源诅咒》运行器 ${targetVer} 已通过 Ed25519 验签并安装就绪（已保留上一版本供离线回滚）`,
    };
  })();

  return { ...mockInstallProgress };
}

export async function getBloodborneInstallProgress(): Promise<BloodborneInstallProgress> {
  if (isTauriRuntime()) {
    return invoke<BloodborneInstallProgress>("get_bloodborne_install_progress", {});
  }
  return { ...mockInstallProgress };
}

export async function cancelBloodborneRuntimeInstall(): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("cancel_bloodborne_runtime_install", {});
  }
  const wasActive = mockInstallProgress.active;
  mockInstallCancelled = true;
  if (wasActive) {
    mockInstallProgress = {
      ...mockInstallProgress,
      message: "正在取消下载（已完成分片将保留以便下次断点续传）…",
    };
  }
  return wasActive;
}

export async function rollbackBloodborneRuntime(): Promise<BloodborneRollbackResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneRollbackResult>("rollback_bloodborne_runtime", {});
  }
  await delay(220);
  if (!mockRollbackAvailable || !mockPreviousVersion) {
    throw new Error("未找到可离线回滚的上一版本运行器");
  }
  const nextActive = mockPreviousVersion;
  const nextActiveSeq = mockPreviousSequence;
  const oldActive = mockRuntimeVersion;
  const oldActiveSeq = mockRuntimeSequence;

  mockRuntimeVersion = nextActive;
  mockRuntimeSequence = nextActiveSeq;
  mockPreviousVersion = oldActive;
  mockPreviousSequence = oldActiveSeq;
  mockPreviousInstalledAt = new Date().toISOString();
  mockRuntimeHealth = "ready";
  mockRuntimeHealthDetail = null;

  return {
    active_version: nextActive,
    previous_version: oldActive,
    release_sequence: nextActiveSeq,
    max_seen_release_sequence: mockMaxSeenSequence,
    message: `已离线回滚运行器至 ${nextActive}（游戏存档与配置未受任何影响）`,
  };
}

export async function repairBloodborneRuntimePermissions(opts?: {
  useExtractAndRun?: boolean | null;
}): Promise<BloodborneRepairResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneRepairResult>("repair_bloodborne_runtime_permissions", {
      useExtractAndRun: opts?.useExtractAndRun ?? null,
    });
  }
  await delay(160);
  if (typeof opts?.useExtractAndRun === "boolean") {
    mockUseExtractAndRun = opts.useExtractAndRun;
  }
  if (mockRuntimeInstalled) {
    mockRuntimeHealth = "ready";
    mockRuntimeHealthDetail = null;
  }
  return {
    runtime_health: mockRuntimeHealth,
    use_extract_and_run: mockUseExtractAndRun,
    wrapper_path: MOCK_WRAPPER,
    message: mockUseExtractAndRun
      ? "已修复执行权限并重建 launch-bloodborne.sh（已开启 APPIMAGE_EXTRACT_AND_RUN=1 FUSE 兜底）"
      : "已修复执行权限并重建 launch-bloodborne.sh（标准 FUSE 启动模式）",
  };
}

export async function skipBloodborneRemoteVersion(opts?: {
  version?: string | null;
}): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("skip_bloodborne_remote_version", {
      version: opts?.version ?? null,
    });
  }
  await delay(100);
  mockSkippedVersion = opts?.version?.trim() || null;
  return mockSkippedVersion;
}

export async function previewBloodbornePresetDiff(): Promise<BloodbornePresetDiff> {
  if (isTauriRuntime()) {
    return invoke<BloodbornePresetDiff>("preview_bloodborne_preset_diff", {});
  }
  await delay(110);
  return buildMockPresetDiff();
}

export async function applyBloodborneSteamdeckPreset(): Promise<BloodbornePresetApplyResult> {
  if (isTauriRuntime()) {
    return invoke<BloodbornePresetApplyResult>("apply_bloodborne_steamdeck_preset", {});
  }
  await delay(180);
  const diff = buildMockPresetDiff();
  const changedCount = diff.items.filter((i) => i.will_change).length;
  let snapshotSaved = false;
  if (!mockSavedPresetSnapshot) {
    mockSavedPresetSnapshot = { ...mockCurrentPreset };
    snapshotSaved = true;
  }
  mockCurrentPreset = { ...TARGET_PRESET };
  return {
    settings_path: MOCK_SETTINGS_PATH,
    ini_path: MOCK_INI_PATH,
    snapshot_saved: snapshotSaved,
    changed_count: changedCount,
    can_revert: true,
    message: `已写入 Steam Deck OLED 均衡预设（更新 ${changedCount} 项：output_res=auto · FSR 3.1 Quality · 40 FPS · 简体中文）`,
  };
}

export async function revertBloodbornePreset(): Promise<BloodbornePresetApplyResult> {
  if (isTauriRuntime()) {
    return invoke<BloodbornePresetApplyResult>("revert_bloodborne_preset", {});
  }
  await delay(160);
  if (!mockSavedPresetSnapshot) {
    throw new Error("未找到可恢复的原配置快照");
  }
  mockCurrentPreset = { ...mockSavedPresetSnapshot };
  mockSavedPresetSnapshot = null;
  return {
    settings_path: MOCK_SETTINGS_PATH,
    ini_path: MOCK_INI_PATH,
    snapshot_saved: false,
    changed_count: 6,
    can_revert: false,
    message: "已恢复应用预设前的原始画质与语言配置（敏感联机字段全程未改动）",
  };
}

export async function launchBloodborne(args: {
  mode: BloodborneLaunchMode;
}): Promise<BloodborneLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneLaunchResult>("launch_bloodborne", {
      mode: args.mode,
    });
  }
  await delay(260);
  return {
    mode: args.mode,
    launched: true,
    message:
      args.mode === "play"
        ? "已直启《血源诅咒》（--play 原生 Linux 模式 · 游戏中长按 L3+R3 呼出中文菜单）"
        : "已打开《血源诅咒》中文设置启动器（可微调画质 / 联机 / Mod，关闭后生效）",
  };
}

export async function syncBloodborneSteamShortcut(opts?: {
  accountId?: string | null;
  restartSteam?: boolean | null;
}): Promise<BloodborneShortcutSyncResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneShortcutSyncResult>("sync_bloodborne_steam_shortcut", {
      accountId: opts?.accountId ?? null,
      restartSteam: opts?.restartSteam ?? null,
    });
  }
  await delay(200);
  const appid = mockManagedShortcutAppId ?? 3741298511;
  const acct = opts?.accountId || MOCK_STEAM_ACCOUNTS[0].account_id;
  const clearedProton = mockManagedShortcutHasStaleProton;
  mockManagedShortcutPresent = true;
  mockManagedShortcutAppId = appid;
  mockManagedShortcutName = "血源诅咒 · LinDeck";
  mockManagedShortcutHasStaleProton = false;
  return {
    appid_u32: appid,
    rungameid: mockRungameIdNumber(appid),
    steam_uri: mockSteamUri(appid),
    app_name: "血源诅咒 · LinDeck",
    account_id: acct,
    steam_restarted: opts?.restartSteam ?? true,
    cleared_stale_proton: clearedProton,
    message: "已将「血源诅咒 · LinDeck」同步至 Steam 游戏模式（--play 直启 · 原生 Linux 零 Proton）",
  };
}

export async function removeBloodborneSteamShortcut(opts?: {
  accountId?: string | null;
  restartSteam?: boolean | null;
}): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("remove_bloodborne_steam_shortcut", {
      accountId: opts?.accountId ?? null,
      restartSteam: opts?.restartSteam ?? null,
    });
  }
  await delay(160);
  const had = mockManagedShortcutPresent;
  mockManagedShortcutPresent = false;
  mockManagedShortcutAppId = null;
  mockManagedShortcutHasStaleProton = false;
  return had;
}

export async function inspectBloodborneSaves(): Promise<BloodborneSavesOverview> {
  if (isTauriRuntime()) {
    return invoke<BloodborneSavesOverview>("inspect_bloodborne_saves", {});
  }
  await delay(110);
  return buildMockSavesOverview();
}

export async function backupBloodborneSaves(args: {
  format: BloodborneBackupFormat;
  includeBbportIni: boolean;
  exportDir?: string | null;
}): Promise<BloodborneSaveBackupResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneSaveBackupResult>("backup_bloodborne_saves", {
      format: args.format,
      includeBbportIni: args.includeBbportIni,
      exportDir: args.exportDir ?? null,
    });
  }
  await delay(240);
  const now = new Date();
  const stamp = now
    .toISOString()
    .replace(/[-:]/g, "")
    .replace("T", "-")
    .slice(0, 15);
  const fileName =
    args.format === "upstream_compat"
      ? `bb-upstream-compat-1_SPRJ0005-${stamp}.zip`
      : `bb-snapshot-${stamp}.zip`;
  const targetDir = args.exportDir?.trim() || MOCK_BACKUPS_DIR;
  const fullPath = `${targetDir.replace(/\/+$/, "")}/${fileName}`;
  const isSd = targetDir.startsWith("/run/media/");
  const includeIni = args.format === "lindeck_snapshot" && args.includeBbportIni;
  const sizeBytes = includeIni ? 14_896_128 : 14_680_064;

  const entry: BloodborneSaveBackupEntry = {
    file_name: fileName,
    path: fullPath,
    format: args.format,
    has_bbport_ini: includeIni,
    save_id: "1",
    size_bytes: sizeBytes,
    created_at: now.toISOString(),
    location_label: isSd ? "microSD · SD512G" : targetDir === MOCK_BACKUPS_DIR ? "内置 SSD" : "自定义目录",
  };
  mockBackups = [entry, ...mockBackups];

  return {
    backup_path: fullPath,
    file_name: fileName,
    format: args.format,
    included_entries: args.format === "upstream_compat" ? 2 : includeIni ? 15 : 14,
    included_bbport_ini: includeIni,
    size_bytes: sizeBytes,
    message: `已创建安全存档备份 ${fileName}（严格排除联机密码与 Token）`,
  };
}

export async function inspectBloodborneBackupZip(args: {
  zipPath: string;
}): Promise<BloodborneBackupInspectResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneBackupInspectResult>("inspect_bloodborne_backup_zip", {
      zipPath: args.zipPath,
    });
  }
  await delay(100);
  const found = mockBackups.find((b) => b.path === args.zipPath);
  const fileName = args.zipPath.split("/").pop() ?? args.zipPath;
  const detectedFormat =
    found?.format ??
    (fileName.toLowerCase().includes("upstream") || fileName.includes("SPRJ0005")
      ? "upstream_compat"
      : "lindeck_snapshot");
  const currentSid = "CUSA03023";
  const sourceSid =
    detectedFormat === "upstream_compat" && fileName.toUpperCase().includes("CUSA03173")
      ? "CUSA03173"
      : currentSid;
  const isCrossRegion = detectedFormat === "upstream_compat" && sourceSid !== currentSid;
  return {
    zip_path: args.zipPath,
    file_name: fileName,
    detected_format: detectedFormat,
    has_bbport_ini: found?.has_bbport_ini ?? detectedFormat === "lindeck_snapshot",
    entry_count: detectedFormat === "upstream_compat" ? 2 : 14,
    total_uncompressed_bytes: found?.size_bytes ?? 14_680_064,
    source_save_ids: [sourceSid],
    has_bare_sprj0005: false,
    current_game_save_id: currentSid,
    recommended_target_save_id: currentSid,
    is_cross_region: isCrossRegion,
    requires_source_selection: false,
    notice: isCrossRegion
      ? `检测到跨地区导入：备份包源存档 ID 为 ${sourceSid}，当前游戏有效存档 ID 为 ${currentSid}。确认后将自动写入当前游戏目录 ${currentSid} 以便直接读档。`
      : null,
  };
}

export async function restoreBloodborneSavesBackup(args: {
  zipPath: string;
  restoreBbportIni: boolean;
  sourceSaveId?: string | null;
  targetSaveId?: string | null;
  confirmCrossRegion?: boolean;
}): Promise<BloodborneSaveRestoreResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneSaveRestoreResult>("restore_bloodborne_saves_backup", {
      zipPath: args.zipPath,
      restoreBbportIni: args.restoreBbportIni,
      sourceSaveId: args.sourceSaveId ?? null,
      targetSaveId: args.targetSaveId ?? null,
      confirmCrossRegion: args.confirmCrossRegion ?? false,
    });
  }
  await delay(260);
  const found = mockBackups.find((b) => b.path === args.zipPath);
  const detectedFormat = found?.format ?? "lindeck_snapshot";
  const prePath = `${MOCK_BACKUPS_DIR}/bb-pre-restore-safety.zip`;
  return {
    restored_entries: detectedFormat === "upstream_compat" ? 2 : 14,
    restored_bbport_ini: args.restoreBbportIni && detectedFormat === "lindeck_snapshot",
    detected_format: detectedFormat,
    pre_restore_backup_path: prePath,
    target_user_dir: mockEffectiveUserDir,
    source_save_id: args.sourceSaveId ?? null,
    target_save_id: args.targetSaveId ?? "CUSA03023",
    restored_save_ids: [args.targetSaveId ?? "CUSA03023"],
    cross_region_mapped: Boolean(args.confirmCrossRegion),
    message: `已按目录级事务安全恢复 ${args.zipPath.split("/").pop() ?? "备份包"}（覆盖前已自动留存安全快照）`,
  };
}

export async function migrateBloodborneSavesToSsd(): Promise<BloodborneMigrateSavesResult> {
  if (isTauriRuntime()) {
    return invoke<BloodborneMigrateSavesResult>("migrate_bloodborne_saves_to_ssd", {});
  }
  await delay(240);
  const src = mockEffectiveUserDir;
  mockEffectiveUserDir = MOCK_SSD_USER_DIR;
  mockSavesStorageLocation = "ssd";
  return {
    source_user_dir: src,
    target_user_dir: MOCK_SSD_USER_DIR,
    migrated_files: 14,
    migrated_bytes: 14_889_779,
    message: `已将存档与奖杯安全迁回内置 SSD（${MOCK_SSD_USER_DIR}），后续拔插 TF 卡不再影响进度`,
  };
}

export async function readBloodborneRecentLog(): Promise<BloodborneRecentLog> {
  if (isTauriRuntime()) {
    return invoke<BloodborneRecentLog>("read_bloodborne_recent_log", {});
  }
  await delay(140);
  const lines = [
    "[2026-04-16 18:30:02.114] [INFO] bbport 0.70-linux.12-lindeck.1 (No-DLSS Handheld Build) starting...",
    "[2026-04-16 18:30:02.190] [INFO] Vulkan 1.3.296 device: AMD Custom GPU 0932 (RADV VANGOGH)",
    "[2026-04-16 18:30:02.312] [INFO] Mounted game root: /run/media/deck/SD512G/Games/Bloodborne/CUSA03023 (01.09)",
    "[2026-04-16 18:30:02.418] [INFO] User data dir (SSD): /home/deck/.local/share/bbport/user",
    "[2026-04-16 18:30:02.502] [INFO] Display preset: output_res=auto (1280x800 16:10), upscaler=fsr3 (quality=1), fps_limit=40, frame_gen=off",
    "[2026-04-16 18:30:02.615] [INFO] CJK font loaded: /usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "[2026-04-16 18:30:03.920] [INFO] Shader pipeline warm-up complete (0 corrupted .dcx); entering Hunter's Dream.",
  ];
  return {
    log_path: `${MOCK_LOGS_DIR}/bbport-20260416-183002.log`,
    file_name: "bbport-20260416-183002.log",
    modified_at: "2026-04-16T18:42:20Z",
    line_count: lines.length,
    truncated: false,
    content: lines.join("\n"),
    diagnosis: null,
  };
}

export async function openBloodborneFolder(args: {
  kind: BloodborneOpenFolderKind;
}): Promise<string> {
  if (isTauriRuntime()) {
    return invoke<string>("open_bloodborne_folder", {
      kind: args.kind,
    });
  }
  await delay(100);
  const map: Record<BloodborneOpenFolderKind, string> = {
    game: mockGameDir ?? MOCK_SD_GAME_DIR,
    saves: mockEffectiveUserDir,
    backups: MOCK_BACKUPS_DIR,
    logs: MOCK_LOGS_DIR,
    runtime: MOCK_RUNTIME_DIR,
  };
  return `已打开目录：${map[args.kind]}`;
}
