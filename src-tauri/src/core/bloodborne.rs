//! Pure-Rust Core Engine for Bloodborne (`ayozetr/bloodborne_linux` LinDeck Handheld No-DLSS Edition).
//!
//! Architecture & Compliance:
//! - Strictly open-source self-built LinDeck No-DLSS runtime (`GPL-3.0-or-later`); ZERO PS4
//!   game files, firmware, decryption keys, proprietary DLSS binaries, or non-commercial prompt
//!   assets are ever bundled or downloaded.
//! - Modified Plan A layout:
//!   - LinDeck managed runtime dir: `<data_dir>/runtimes/bloodborne/` (`Bloodborne-bbport.AppImage`,
//!     `Bloodborne-bbport.previous.AppImage`, `launch-bloodborne.sh`, `runtime-meta.json`,
//!     `previous-meta.json`).
//!   - Upstream shared data dir: `$BB_DATA_DIR` -> `$XDG_DATA_HOME/bbport` -> `~/.local/share/bbport`.
//!   - Upstream shared launcher config: `$BB_LAUNCHER_CONFIG` -> `$XDG_CONFIG_HOME/bbport-launcher`
//!     -> `~/.config/bbport-launcher/settings.json` (strictly `0o600` on Unix; sensitive keys
//!     `online_password`, `online_accounts`, `thd_token`, `trophy_key`, `extra_env` are NEVER
//!     returned over IPC, NEVER persisted in SQLite, NEVER logged in audit, and NEVER included in
//!     save backups).
//!   - LinDeck backups dir: `~/Games/Bloodborne/backups/` (+ optional export to mounted microSD).
//! - Ed25519 signed chunked runtime updates via `crate::core::runtime_download` with monotonic
//!   anti-replay high-water mark (`max_seen_release_sequence`) and 1-click offline rollback.
//! - Strictly pure Rust: ZERO UI runtime framework imports; all external binaries run via
//!   `crate::core::host_cmd::host_command`; all serde structs carry `#[serde(default)]`.

use crate::core::db::Database;
use crate::core::emulators::discover_psp_microsd_mounts_linux;
use crate::core::env::{resolve_data_dir, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::param_sfo::ParamSfoData;
use crate::core::runtime_download::{
    compute_file_sha256_hex, ct_eq_sha256, validate_elf64_x86_64_file, SignedRuntimeManifest,
};
#[cfg(target_os = "linux")]
use crate::core::runtime_download::{
    download_chunked_runtime_single_part, fetch_verified_signed_manifest_dual_source,
};
use crate::core::save_archive::{
    collect_regular_files_non_symlink, ensure_not_symlink, normalize_and_validate_zip_rel_path,
    parse_zip_central_directory_with_limit, read_stored_zip_entry_bytes, safe_install_staged_file,
    stream_extract_stored_zip_entry, validate_zip_cd_entry_security,
    write_stored_zip_archive_with_policy, StagingDirGuard, ZipCdEntry, ZipCompressionPolicy,
    ZipSecurityPolicy,
};
#[cfg(target_os = "linux")]
use crate::core::save_archive::extract_deflate_zip_to_staging_linux;
#[cfg(target_os = "linux")]
use crate::core::steam_vdf::reap_child_process;
use crate::core::steam_vdf::{
    discover_steam_accounts, find_primary_steam_root, is_steam_running,
    read_compat_tool_mapping_file, read_shortcuts_file, relaunch_steam_silent,
    remove_compat_tool_mapping_file, remove_shortcut_in_file, shutdown_steam_gracefully,
    upsert_shortcut_file, SteamAccountInfo, SteamShortcutEntry, UpsertShortcutParams,
};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

// ==================== Architecture & Security Constants ====================

pub const BLOODBORNE_RUNTIME_TAG: &str = "bloodborne-runtime";
pub const BLOODBORNE_MANIFEST_FILE: &str = "bloodborne-runtime.json";
pub const BLOODBORNE_RUNTIME_ID: &str = "bloodborne";
pub const BLOODBORNE_PROVIDER: &str = "lindeck-nodlss";
pub const BLOODBORNE_MIRROR_GITCODE_REPO: &str = "alltogether/lindeck";
pub const BLOODBORNE_MIRROR_GITHUB_REPO: &str = "Hukerr/lindeck";

pub const MIN_BLOODBORNE_APPIMAGE_BYTES: u64 = 40 * 1024 * 1024;
pub const MAX_BLOODBORNE_APPIMAGE_BYTES: u64 = 350 * 1024 * 1024;

pub const BLOODBORNE_KV_KEY: &str = "bloodborne_config_v1";
pub const BLOODBORNE_SHORTCUT_NAME: &str = "血源诅咒 · LinDeck";

pub const BLOODBORNE_APPIMAGE_FILENAME: &str = "Bloodborne-bbport.AppImage";
pub const BLOODBORNE_PREVIOUS_APPIMAGE_FILENAME: &str = "Bloodborne-bbport.previous.AppImage";
pub const BLOODBORNE_WRAPPER_FILENAME: &str = "launch-bloodborne.sh";
pub const BLOODBORNE_RUNTIME_META_FILENAME: &str = "runtime-meta.json";
pub const BLOODBORNE_PREVIOUS_META_FILENAME: &str = "previous-meta.json";

const BLOODBORNE_BACKUP_MANIFEST_FILE: &str = "lindeck-bb-backup.json";
const MAX_BB_BACKUP_ENTRIES: usize = 2_000;
const MAX_BB_BACKUP_SINGLE_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BB_BACKUP_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const RUNTIME_DISK_HEADROOM_BYTES: u64 = 64 * 1024 * 1024;

const MAX_RECENT_LOG_BYTES: u64 = 32 * 1024;
const MAX_RECENT_LOG_LINES: usize = 120;

#[cfg(target_os = "linux")]
const MAX_LAUNCH_STDERR_BYTES: usize = 16 * 1024;
#[cfg(target_os = "linux")]
const BB_LAUNCH_OBSERVE_TIMEOUT: Duration = Duration::from_secs(2);

const BB_ZIP_SECURITY_POLICY: ZipSecurityPolicy = ZipSecurityPolicy {
    max_entries: MAX_BB_BACKUP_ENTRIES,
    max_total_uncompressed_bytes: MAX_BB_BACKUP_TOTAL_BYTES,
    max_single_file_bytes: MAX_BB_BACKUP_SINGLE_FILE_BYTES,
    compression: ZipCompressionPolicy::StoredOrDeflate,
};

/// Steam Deck OLED Balanced Preset constants (`settings.json` + `bbport.ini`).
const PRESET_UI_LANGUAGE: &str = "zh_CN";
const PRESET_FULLSCREEN: bool = true;
const PRESET_FPS_MODE: &str = "uncap";
const PRESET_FPS_LIMIT: u32 = 40;
const PRESET_OUTPUT_RES: &str = "auto";
const PRESET_ASPECT_RATIO: &str = "auto";
const PRESET_UPSCALER: &str = "fsr3";
const PRESET_QUALITY_PRESET: &str = "1";
const PRESET_FRAME_GEN: &str = "off";

/// Forbidden path segments that must NEVER be backed up, restored, or leaked.
const FORBIDDEN_BACKUP_SEGMENTS: &[&str] = &[
    "settings.json",
    "recompachievements",
    "logs",
    "mods",
    "out",
    "shader_cache",
    "cache",
];

// ==================== Public IPC & Persisted Data Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BloodborneRuntimeMeta {
    pub build_version: String,
    pub upstream_tag: String,
    pub upstream_commit: String,
    pub provider: String,
    pub source: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub release_sequence: u64,
    pub installed_at: String,
    pub cached_mtime_secs: Option<u64>,
    pub cached_size_bytes: Option<u64>,
    pub cached_verified_sha256: Option<String>,
}

/// Non-sensitive whitelisted keys captured prior to applying LinDeck's Steam Deck preset.
/// NEVER stores `online_password`, `online_accounts`, `thd_token`, `trophy_key`, or `extra_env`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BloodbornePresetSnapshot {
    pub captured_at: String,
    pub settings_existed: bool,
    pub ini_existed: bool,
    pub ui_language: Option<String>,
    pub fullscreen: Option<bool>,
    pub fps_mode: Option<String>,
    pub fps_limit: Option<u32>,
    pub output_res: Option<String>,
    pub aspect_ratio: Option<String>,
    pub upscaler: Option<String>,
    pub preset: Option<String>,
    pub frame_generation: Option<String>,
    pub frame_generation_multiplier: Option<String>,
}

/// Persisted under SQLite `kv_store` key `"bloodborne_config_v1"`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BloodbornePersistedConfig {
    /// Monotonically persisted anti-replay high-water mark (NEVER lowered on offline rollback).
    pub max_seen_release_sequence: u64,
    pub skipped_build_version: Option<String>,
    pub managed_steam_account_id: Option<String>,
    pub managed_steam_appid: Option<u32>,
    pub use_extract_and_run: bool,
    pub preset_snapshot: Option<BloodbornePresetSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneStorageMount {
    pub label: String,
    pub mount_path: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub recommended_backup_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneCheckItem {
    pub id: String,
    pub label: String,
    /// "pass" | "warn" | "fail"
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneGameDirCheck {
    pub game_dir: String,
    pub dlc_dir: Option<String>,
    pub ready_to_play: bool,
    pub is_v109: bool,
    pub title_id: Option<String>,
    pub edition_label: String,
    pub region_label: String,
    /// "verified" | "supported_unverified" | "unsupported"
    pub verification_tier: String,
    pub app_version: Option<String>,
    pub install_dir_savedata: Option<String>,
    pub includes_old_hunters_dlc: bool,
    pub dlc_entitlement_count: usize,
    pub dlc_warnings: Vec<String>,
    pub checks: Vec<BloodborneCheckItem>,
    pub blocking_issues: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneHubOverview {
    // Environment
    pub vulkan_1_3_supported: Option<bool>,
    pub vulkan_gpu_name: Option<String>,
    pub vulkan_detail: String,
    pub free_memory_mb: u64,
    pub total_memory_mb: u64,
    pub memory_ok: bool,
    pub cjk_font_detected: bool,
    pub cjk_font_path: Option<String>,
    pub internal_free_bytes: Option<u64>,
    pub microsd_mounts: Vec<BloodborneStorageMount>,

    // Runtime & Rollback
    /// "not_installed" | "ready" | "corrupted" | "missing_exec_perm" | "missing_wrapper"
    pub runtime_health: String,
    pub runtime_health_detail: Option<String>,
    pub runtime_installed: bool,
    pub runtime_version: Option<String>,
    pub upstream_tag: Option<String>,
    pub provider: String,
    pub runtime_path: String,
    pub wrapper_path: String,
    pub runtime_size_bytes: u64,
    pub use_extract_and_run: bool,
    pub rollback_available: bool,
    pub previous_version: Option<String>,
    pub previous_installed_at: Option<String>,
    pub latest_remote_version: Option<String>,
    pub latest_remote_sequence: Option<u64>,
    pub latest_remote_size_bytes: Option<u64>,
    pub update_available: bool,
    pub skipped_version: Option<String>,
    pub remote_check_error: Option<String>,
    pub is_game_running: bool,
    pub is_launcher_running: bool,

    // Live Upstream Config & Dynamic Save Location
    pub game_dir: Option<String>,
    /// "ssd" | "microsd" | "custom" | "unset"
    pub game_dir_storage: String,
    pub game_dir_mounted: bool,
    pub dlc_dir: Option<String>,
    pub game_check: Option<BloodborneGameDirCheck>,
    pub effective_user_dir: String,
    pub effective_savedata_dir: Option<String>,
    pub save_id: Option<String>,
    /// "ssd" | "microsd" | "custom"
    pub saves_storage_location: String,
    pub saves_on_removable_warning: bool,
    pub user_dir_warning: Option<String>,
    pub saves_total_bytes: u64,
    pub save_file_count: usize,
    pub trophy_count: usize,
    pub latest_backup_at: Option<String>,
    pub backup_count: usize,

    // Preset State
    pub preset_applied: bool,
    pub preset_can_revert: bool,
    pub current_output_res: String,
    pub current_upscaler: String,
    pub current_preset: String,
    pub current_fps_mode: String,
    pub current_fps_limit: u32,
    pub current_frame_gen: String,
    pub current_ui_language: String,

    // Steam Shortcut State
    pub steam_accounts: Vec<SteamAccountInfo>,
    pub managed_shortcut_present: bool,
    pub managed_shortcut_appid: Option<u32>,
    pub managed_shortcut_name: Option<String>,
    pub managed_shortcut_has_stale_proton: bool,
    pub external_bloodborne_shortcuts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BloodborneInstallProgress {
    pub active: bool,
    /// "idle" | "fetching_manifest" | "downloading" | "verifying" | "rotating" | "installing" | "done" | "cancelled" | "error"
    pub stage: String,
    pub source: String,
    pub build_version: Option<String>,
    pub current_chunk: usize,
    pub total_chunks: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
    pub error: Option<String>,
    pub pre_upgrade_backup_path: Option<String>,
}

impl Default for BloodborneInstallProgress {
    fn default() -> Self {
        Self {
            active: false,
            stage: "idle".into(),
            source: String::new(),
            build_version: None,
            current_chunk: 0,
            total_chunks: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: String::new(),
            error: None,
            pre_upgrade_backup_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneGamePathsResult {
    pub game_dir: String,
    pub dlc_dir: Option<String>,
    pub settings_path: String,
    pub game_check: BloodborneGameDirCheck,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodbornePresetDiffItem {
    pub file: String,
    pub key: String,
    pub label: String,
    pub current_value: String,
    pub target_value: String,
    pub will_change: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodbornePresetDiff {
    pub items: Vec<BloodbornePresetDiffItem>,
    pub has_changes: bool,
    pub preset_already_applied: bool,
    pub can_revert: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodbornePresetApplyResult {
    pub settings_path: String,
    pub ini_path: String,
    pub snapshot_saved: bool,
    pub changed_count: usize,
    pub can_revert: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneRollbackResult {
    pub active_version: String,
    pub previous_version: Option<String>,
    pub release_sequence: u64,
    pub max_seen_release_sequence: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneRepairResult {
    pub runtime_health: String,
    pub use_extract_and_run: bool,
    pub wrapper_path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneLaunchResult {
    pub mode: String,
    pub launched: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneShortcutSyncResult {
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub app_name: String,
    pub account_id: String,
    pub steam_restarted: bool,
    pub cleared_stale_proton: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneSaveFileEntry {
    pub file_name: String,
    pub save_id: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub is_backup_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneTrophyEntry {
    pub name: String,
    pub path: String,
    pub file_count: usize,
    pub size_bytes: u64,
    pub modified_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneSaveBackupEntry {
    pub file_name: String,
    pub path: String,
    pub format: String,
    pub has_bbport_ini: bool,
    pub save_id: Option<String>,
    pub size_bytes: u64,
    pub created_at: String,
    pub location_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneSavesOverview {
    pub effective_user_dir: String,
    pub default_ssd_user_dir: String,
    pub saves_storage_location: String,
    pub saves_on_removable_warning: bool,
    pub user_dir_warning: Option<String>,
    pub save_id: Option<String>,
    pub savedata_total_bytes: u64,
    pub trophies_total_bytes: u64,
    pub backups_dir: String,
    pub save_slots: Vec<BloodborneSaveFileEntry>,
    pub trophies: Vec<BloodborneTrophyEntry>,
    pub backups: Vec<BloodborneSaveBackupEntry>,
    pub export_targets: Vec<BloodborneStorageMount>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneSaveBackupResult {
    pub backup_path: String,
    pub file_name: String,
    pub format: String,
    pub included_entries: usize,
    pub included_bbport_ini: bool,
    pub size_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneBackupInspectResult {
    pub zip_path: String,
    pub file_name: String,
    /// "lindeck_snapshot" | "upstream_compat"
    pub detected_format: String,
    pub has_bbport_ini: bool,
    pub entry_count: usize,
    pub total_uncompressed_bytes: u64,
    /// Distinct save IDs found in the backup (sorted). Empty when bare `SPRJ0005/` only.
    pub source_save_ids: Vec<String>,
    pub has_bare_sprj0005: bool,
    /// Active game's effective save ID (`INSTALL_DIR_SAVEDATA` -> `TITLE_ID` -> existing SSD save ID).
    pub current_game_save_id: Option<String>,
    /// Recommended target save ID when importing `upstream_compat`.
    pub recommended_target_save_id: Option<String>,
    /// True when importing `upstream_compat` into `recommended_target_save_id` crosses region IDs.
    pub is_cross_region: bool,
    /// True when `upstream_compat` contains multiple save IDs and user must choose one.
    pub requires_source_selection: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneSaveRestoreResult {
    pub restored_entries: usize,
    pub restored_bbport_ini: bool,
    pub detected_format: String,
    pub pre_restore_backup_path: Option<String>,
    pub target_user_dir: String,
    pub source_save_id: Option<String>,
    pub target_save_id: Option<String>,
    pub restored_save_ids: Vec<String>,
    pub cross_region_mapped: bool,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct BloodborneRestoreOptions {
    pub source_save_id: Option<String>,
    pub target_save_id: Option<String>,
    pub confirm_cross_region: bool,
}

#[derive(Debug, Clone)]
pub enum PreUpgradeSaveBackupOutcome {
    Created(BloodborneSaveBackupResult),
    NoSavesPresent,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneMigrateSavesResult {
    pub source_user_dir: String,
    pub target_user_dir: String,
    pub migrated_files: usize,
    pub migrated_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BloodborneRecentLog {
    pub log_path: Option<String>,
    pub file_name: Option<String>,
    pub modified_at: Option<String>,
    pub line_count: usize,
    pub truncated: bool,
    pub content: String,
    pub diagnosis: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct BloodborneBackupManifest {
    schema_version: u32,
    format: String,
    save_id: Option<String>,
    includes_bbport_ini: bool,
    created_at: String,
    entry_count: usize,
}

// ==================== Explicit Environment Roots (Lock-Free Testability) ====================

#[derive(Debug, Clone)]
pub struct BloodborneRoots {
    pub home_dir: PathBuf,
    pub data_dir: PathBuf,
    pub bb_data_dir: PathBuf,
    pub bb_launcher_settings_path: PathBuf,
    pub bb_user_dir_env: Option<PathBuf>,
    pub media_roots: Vec<PathBuf>,
}

impl BloodborneRoots {
    pub fn resolve_system() -> Self {
        let home_dir = resolve_home_dir();
        let data_dir = resolve_data_dir();

        let bb_data_dir = std::env::var("BB_DATA_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var("XDG_DATA_HOME")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .map(|xdg| Path::new(&xdg).join("bbport"))
                    .unwrap_or_else(|| home_dir.join(".local").join("share").join("bbport"))
            });

        let bb_launcher_settings_path = match std::env::var("BB_LAUNCHER_CONFIG")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let p = PathBuf::from(&raw);
                if raw.to_ascii_lowercase().ends_with(".json") || p.is_file() {
                    p
                } else {
                    p.join("settings.json")
                }
            }
            None => std::env::var("XDG_CONFIG_HOME")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(|xdg| Path::new(&xdg).join("bbport-launcher").join("settings.json"))
                .unwrap_or_else(|| {
                    home_dir
                        .join(".config")
                        .join("bbport-launcher")
                        .join("settings.json")
                }),
        };

        let bb_user_dir_env = std::env::var("BB_USER_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        let media_roots = discover_psp_microsd_mounts_linux();

        Self {
            home_dir,
            data_dir,
            bb_data_dir,
            bb_launcher_settings_path,
            bb_user_dir_env,
            media_roots,
        }
    }

    pub fn runtime_dir(&self) -> PathBuf {
        self.data_dir.join("runtimes").join("bloodborne")
    }

    pub fn appimage_path(&self) -> PathBuf {
        self.runtime_dir().join(BLOODBORNE_APPIMAGE_FILENAME)
    }

    pub fn previous_appimage_path(&self) -> PathBuf {
        self.runtime_dir()
            .join(BLOODBORNE_PREVIOUS_APPIMAGE_FILENAME)
    }

    pub fn wrapper_path(&self) -> PathBuf {
        self.runtime_dir().join(BLOODBORNE_WRAPPER_FILENAME)
    }

    pub fn runtime_meta_path(&self) -> PathBuf {
        self.runtime_dir().join(BLOODBORNE_RUNTIME_META_FILENAME)
    }

    pub fn previous_meta_path(&self) -> PathBuf {
        self.runtime_dir().join(BLOODBORNE_PREVIOUS_META_FILENAME)
    }

    pub fn bbport_ini_path(&self) -> PathBuf {
        self.bb_data_dir.join("bbport.ini")
    }

    pub fn default_ssd_user_dir(&self) -> PathBuf {
        self.bb_data_dir.join("user")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.bb_data_dir.join("logs")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.home_dir
            .join("Games")
            .join("Bloodborne")
            .join("backups")
    }
}

// ==================== Global Runtime Install State & Caches ====================

#[derive(Debug, Clone)]
struct CachedRemoteCheck {
    manifest: Option<SignedRuntimeManifest>,
    error: Option<String>,
}

static BB_INSTALL_PROGRESS: OnceLock<Mutex<BloodborneInstallProgress>> = OnceLock::new();
static BB_INSTALL_CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static BB_SHA256_CACHE: OnceLock<Mutex<HashMap<PathBuf, (u64, u64, u64, String)>>> =
    OnceLock::new();
static BB_REMOTE_CACHE: OnceLock<Mutex<Option<CachedRemoteCheck>>> = OnceLock::new();

fn install_progress_lock() -> &'static Mutex<BloodborneInstallProgress> {
    BB_INSTALL_PROGRESS.get_or_init(|| Mutex::new(BloodborneInstallProgress::default()))
}

fn install_cancel_flag() -> &'static Arc<AtomicBool> {
    BB_INSTALL_CANCEL.get_or_init(|| Arc::new(AtomicBool::new(false)))
}

fn sha256_cache() -> &'static Mutex<HashMap<PathBuf, (u64, u64, u64, String)>> {
    BB_SHA256_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remote_check_cache() -> &'static Mutex<Option<CachedRemoteCheck>> {
    BB_REMOTE_CACHE.get_or_init(|| Mutex::new(None))
}

fn invalidate_sha256_cache(path: &Path) {
    let mut cache = sha256_cache().lock();
    cache.remove(path);
    if let Ok(canon) = std::fs::canonicalize(path) {
        cache.remove(&canon);
    }
}

/// Read current in-flight Bloodborne runtime install/upgrade progress.
pub fn get_bloodborne_install_progress() -> BloodborneInstallProgress {
    install_progress_lock().lock().clone()
}

/// Signal any in-flight Bloodborne runtime download to cancel cleanly (retaining completed chunks).
pub fn cancel_bloodborne_runtime_install() -> bool {
    let was_active = install_progress_lock().lock().active;
    install_cancel_flag().store(true, Ordering::Release);
    if was_active {
        let mut p = install_progress_lock().lock();
        if p.active {
            p.message = "正在取消下载（已完成分片将保留以便下次断点续传）…".into();
        }
    }
    was_active
}

#[cfg(target_os = "linux")]
struct InstallActiveGuard {
    finished: bool,
}

#[cfg(target_os = "linux")]
impl InstallActiveGuard {
    fn new() -> Self {
        Self { finished: false }
    }

    fn mark_finished(&mut self) {
        self.finished = true;
    }
}

#[cfg(target_os = "linux")]
impl Drop for InstallActiveGuard {
    fn drop(&mut self) {
        if !self.finished {
            let mut p = install_progress_lock().lock();
            p.active = false;
            if p.stage != "done" && p.stage != "cancelled" && p.stage != "error" {
                p.stage = "error".into();
                if p.message.is_empty() {
                    p.message = "《血源诅咒》运行器安装过程意外中断".into();
                }
            }
        }
    }
}

// ==================== Static Wrapper Script (`launch-bloodborne.sh`) ====================

/// Build the static LF-only `launch-bloodborne.sh` wrapper script (zero untrusted interpolation).
///
/// - Preserves Steam Overlay & Steam Input environment variables when invoked by Steam.
/// - Exports `RECOMPLAUNCHER=1` so upstream's GitHub self-updater stays hidden without overriding `BB_DATA_DIR`.
/// - Optionally exports `APPIMAGE_EXTRACT_AND_RUN=1` for FUSE fallback when `use_extract_and_run` is enabled.
/// - Sets fallback `BB_CJK_FONT` only when unset and `fc-match :lang=zh-cn` fails to resolve a font file.
pub fn build_bloodborne_wrapper_script(use_extract_and_run: bool) -> String {
    let mut script = String::with_capacity(900);
    script.push_str("#!/usr/bin/env bash\n");
    script.push_str("set -euo pipefail\n");
    script.push_str("export RECOMPLAUNCHER=1\n");
    if use_extract_and_run {
        script.push_str("export APPIMAGE_EXTRACT_AND_RUN=1\n");
    }
    script.push_str(
        "if [ -z \"${BB_CJK_FONT:-}\" ]; then\n\
         \x20\x20_bb_fc=\"\"\n\
         \x20\x20if command -v fc-match >/dev/null 2>&1; then\n\
         \x20\x20\x20\x20_bb_fc=\"$(fc-match -f '%{file}' :lang=zh-cn 2>/dev/null || true)\"\n\
         \x20\x20fi\n\
         \x20\x20if [ -z \"$_bb_fc\" ] || [ ! -f \"$_bb_fc\" ]; then\n\
         \x20\x20\x20\x20for _bb_cand in \\\n\
         \x20\x20\x20\x20\x20\x20/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc \\\n\
         \x20\x20\x20\x20\x20\x20/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc \\\n\
         \x20\x20\x20\x20\x20\x20/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc \\\n\
         \x20\x20\x20\x20\x20\x20/usr/share/fonts/noto/NotoSansCJKsc-Regular.otf \\\n\
         \x20\x20\x20\x20\x20\x20/usr/share/fonts/TTF/NotoSansCJK-Regular.ttc \\\n\
         \x20\x20\x20\x20\x20\x20\"$HOME/.local/share/fonts/NotoSansCJK-Regular.ttc\"; do\n\
         \x20\x20\x20\x20\x20\x20if [ -f \"$_bb_cand\" ]; then\n\
         \x20\x20\x20\x20\x20\x20\x20\x20export BB_CJK_FONT=\"$_bb_cand\"\n\
         \x20\x20\x20\x20\x20\x20\x20\x20break\n\
         \x20\x20\x20\x20\x20\x20fi\n\
         \x20\x20\x20\x20done\n\
         \x20\x20fi\n\
         fi\n\
         APPIMAGE=\"$(dirname \"$(readlink -f \"$0\")\")/Bloodborne-bbport.AppImage\"\n\
         exec \"$APPIMAGE\" \"$@\"\n",
    );
    script
}

/// Atomically write `launch-bloodborne.sh` (`0755`, LF-only, non-symlink verified).
pub fn write_bloodborne_wrapper_script(
    runtime_dir: &Path,
    use_extract_and_run: bool,
) -> CoreResult<PathBuf> {
    let wrapper_path = runtime_dir.join(BLOODBORNE_WRAPPER_FILENAME);
    let content = build_bloodborne_wrapper_script(use_extract_and_run);
    atomic_write_file(&wrapper_path, content.as_bytes(), FileWriteMode::Executable)?;
    Ok(wrapper_path)
}

// ==================== Atomic File, Permissions & Disk Space Helpers ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileWriteMode {
    Default,
    Executable, // 0o755
    Secret0600, // 0o600
}

fn atomic_write_file(target: &Path, bytes: &[u8], mode: FileWriteMode) -> CoreResult<()> {
    ensure_not_symlink(target)?;
    let parent = target.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的目标文件路径：{}", target.display()))
    })?;
    if !parent.exists() {
        std::fs::create_dir_all(parent)?;
    }
    ensure_not_symlink(parent)?;
    #[cfg(unix)]
    if mode == FileWriteMode::Secret0600 {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }

    let leaf = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("bb.tmp");
    let tmp_path = parent.join(format!(".{}.{}.tmp", leaf, uuid::Uuid::new_v4()));

    let write_res = (|| -> CoreResult<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let perm_bits = match mode {
                FileWriteMode::Secret0600 => 0o600,
                FileWriteMode::Executable => 0o755,
                FileWriteMode::Default => 0o644,
            };
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true).mode(perm_bits);
            let mut f = opts.open(&tmp_path)?;
            // Enforce exact permissions on the open fd BEFORE writing secret bytes (defeats umask & path races).
            f.set_permissions(std::fs::Permissions::from_mode(perm_bits))?;
            f.write_all(bytes)?;
            f.flush()?;
            let _ = f.sync_all();
            drop(f);
        }
        #[cfg(not(unix))]
        {
            let _ = mode;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            f.write_all(bytes)?;
            f.flush()?;
            let _ = f.sync_all();
            drop(f);
        }

        ensure_not_symlink(target)?;
        std::fs::rename(&tmp_path, target)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
}

fn canonical_or_self(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn format_system_time_rfc3339(st: SystemTime) -> String {
    DateTime::<Utc>::from(st).to_rfc3339()
}

#[cfg(target_os = "linux")]
fn statvfs_nearest_existing_bytes(path: &Path) -> (u64, u64) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let mut cursor = path;
    while !cursor.exists() {
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent;
    }

    let Ok(cpath) = CString::new(cursor.as_os_str().as_bytes()) else {
        return (0, 0);
    };
    let mut buf: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut buf) };
    if rc != 0 {
        return (0, 0);
    }
    let frsize = if buf.f_frsize > 0 {
        buf.f_frsize as u64
    } else {
        buf.f_bsize as u64
    };
    let total = (buf.f_blocks as u64).saturating_mul(frsize);
    let free = (buf.f_bavail as u64).saturating_mul(frsize);
    (total, free)
}

#[cfg(not(target_os = "linux"))]
fn statvfs_nearest_existing_bytes(_path: &Path) -> (u64, u64) {
    (0, 0)
}

fn check_disk_headroom(free_bytes: u64, needed_bytes: u64, context_label: &str) -> CoreResult<()> {
    let required = needed_bytes.saturating_add(RUNTIME_DISK_HEADROOM_BYTES);
    if free_bytes > 0 && free_bytes < required {
        return Err(CoreError::InvalidInput(format!(
            "{}目标磁盘剩余空间不足（当前可用约 {} MB，至少需要约 {} MB + 64 MB 安全余量）",
            context_label,
            free_bytes / (1024 * 1024),
            needed_bytes / (1024 * 1024)
        )));
    }
    Ok(())
}

// ==================== Path Containment & Security Guards ====================

fn is_forbidden_system_path(path: &Path) -> bool {
    let s = path.to_string_lossy().replace('\\', "/");
    let norm = s.trim_end_matches('/');
    if norm.is_empty() || norm == "/" || norm == "/var" {
        return true;
    }
    // Intentionally enumerate explicit `/var/*` system subdirs (NOT `/var`) so Bazzite / Fedora
    // Silverblue / Kinoite where `$HOME` resolves to `/var/home/<user>` are never blocked.
    const FORBIDDEN_PREFIXES: &[&str] = &[
        "/etc",
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/boot",
        "/proc",
        "/sys",
        "/dev",
        "/var/lib",
        "/var/log",
        "/var/spool",
        "/var/cache",
        "/var/run",
        "/var/db",
        "/root",
    ];
    for p in FORBIDDEN_PREFIXES {
        if norm == *p || norm.starts_with(&format!("{}/", p)) {
            return true;
        }
    }
    false
}

/// Strictly validate that a user-provided directory path is non-symlink, free of `..`/control
/// chars, not a forbidden system dir, and lives inside `$HOME` (excluding `$HOME` itself) or an
/// existing mounted removable media root.
///
/// When `must_exist == true`, the directory itself must already exist on disk.
pub fn resolve_non_symlink_dir_under_roots(
    raw: &str,
    home_dir: &Path,
    media_roots: &[PathBuf],
    must_exist: bool,
) -> CoreResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("目录路径不能为空".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "目录路径包含非法控制字符".into(),
        ));
    }

    let expanded = if trimmed == "~" {
        home_dir.to_path_buf()
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        home_dir.join(rest)
    } else {
        PathBuf::from(trimmed)
    };

    if !expanded.is_absolute() {
        return Err(CoreError::InvalidInput(format!(
            "请提供绝对路径（或以 ~/ 开头的路径）：{}",
            trimmed
        )));
    }
    for comp in expanded.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(CoreError::SecurityViolation(format!(
                "目录路径不允许包含相对穿越 '..'：{}",
                trimmed
            )));
        }
    }
    if is_forbidden_system_path(&expanded) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝使用受保护系统目录 '{}'",
            expanded.display()
        )));
    }

    let mut existing_prefix = expanded.clone();
    let mut tail_segments: Vec<std::ffi::OsString> = Vec::new();
    loop {
        match std::fs::symlink_metadata(&existing_prefix) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：拒绝操作符号链接目录 '{}'",
                        existing_prefix.display()
                    )));
                }
                if !meta.is_dir() {
                    return Err(CoreError::InvalidInput(format!(
                        "目标路径不是目录：{}",
                        existing_prefix.display()
                    )));
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if must_exist {
                    return Err(CoreError::NotFound(format!(
                        "目标目录不存在或外置存储未挂载：{}",
                        expanded.display()
                    )));
                }
                let Some(leaf) = existing_prefix.file_name().map(|s| s.to_os_string()) else {
                    return Err(CoreError::NotFound(format!(
                        "目标目录所在的存储根路径不存在：{}",
                        expanded.display()
                    )));
                };
                tail_segments.push(leaf);
                if !existing_prefix.pop() {
                    return Err(CoreError::NotFound(format!(
                        "目标目录所在的存储根路径不存在：{}",
                        expanded.display()
                    )));
                }
            }
            Err(e) => return Err(CoreError::Io(e)),
        }
    }
    tail_segments.reverse();

    let canon_existing = std::fs::canonicalize(&existing_prefix)?;
    let mut resolved = canon_existing.clone();
    for seg in &tail_segments {
        resolved.push(seg);
    }

    if is_forbidden_system_path(&resolved) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：解析后的目录位于受保护系统路径 '{}'",
            resolved.display()
        )));
    }

    let canon_home = canonical_or_self(home_dir);
    let inside_home = resolved.starts_with(&canon_home) && resolved != canon_home;

    let matched_media_root: Option<(PathBuf, PathBuf)> = media_roots.iter().find_map(|m| {
        if !m.is_dir() {
            return None;
        }
        let cm = canonical_or_self(m);
        if canon_existing.starts_with(&cm) && resolved.starts_with(&cm) {
            Some((m.clone(), cm))
        } else {
            None
        }
    });

    let (matched_raw_base, matched_canon_base) = if inside_home {
        (home_dir.to_path_buf(), canon_home)
    } else if let Some((raw_m, canon_m)) = matched_media_root {
        (raw_m, canon_m)
    } else {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：目录 '{}' 必须位于用户主目录 ($HOME) 子目录或已挂载的外置存储 (/run/media) 内",
            expanded.display()
        )));
    };

    // Walk intermediate path components BEFORE canonicalization hides symlinks inside allowed roots.
    let raw_rel_opt = existing_prefix
        .strip_prefix(&matched_raw_base)
        .ok()
        .map(|rel| (matched_raw_base.clone(), rel.to_path_buf()))
        .or_else(|| {
            existing_prefix
                .strip_prefix(&matched_canon_base)
                .ok()
                .map(|rel| (matched_canon_base.clone(), rel.to_path_buf()))
        })
        .or_else(|| {
            // Support OS-level base alias symlinks such as Bazzite / Fedora Silverblue
            // `/home -> var/home` (where `home_dir` is `/var/home/<user>` while the user supplies
            // `/home/<user>/...`). Pick the SHALLOWEST non-symlink-leaf ancestor whose canonical
            // path equals `matched_canon_base`, then strictly inspect every component below it
            // with `symlink_metadata` so user symlinks inside `$HOME` remain 100% blocked.
            if inside_home || matched_raw_base != matched_canon_base {
                let ancestors: Vec<&Path> = existing_prefix.ancestors().collect();
                ancestors.into_iter().rev().find_map(|anc| {
                    let is_real_dir = std::fs::symlink_metadata(anc)
                        .map(|m| !m.file_type().is_symlink() && m.is_dir())
                        .unwrap_or(false);
                    if !is_real_dir {
                        return None;
                    }
                    if std::fs::canonicalize(anc).ok().as_deref()
                        == Some(matched_canon_base.as_path())
                    {
                        existing_prefix
                            .strip_prefix(anc)
                            .ok()
                            .map(|rel| (anc.to_path_buf(), rel.to_path_buf()))
                    } else {
                        None
                    }
                })
            } else {
                None
            }
        });

    if let Some((walk_base, rel_existing)) = raw_rel_opt {
        let mut cursor = walk_base;
        for comp in rel_existing.components() {
            cursor.push(comp.as_os_str());
            if let Ok(meta) = std::fs::symlink_metadata(&cursor) {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：目录路径包含符号链接 '{}'",
                        cursor.display()
                    )));
                }
            }
        }
    } else {
        let mut probe = existing_prefix.clone();
        while probe.parent().is_some() {
            if let Ok(meta) = std::fs::symlink_metadata(&probe) {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：目录路径包含符号链接 '{}'",
                        probe.display()
                    )));
                }
            }
            if !probe.pop() {
                break;
            }
        }
    }

    Ok(resolved)
}

/// Verify that `target_path` has no intermediate symlinks strictly below any trusted OS root
/// (such as `$HOME`, mounted media roots, or `std::env::temp_dir()`), supporting OS-level base
/// aliases like Bazzite `/home -> var/home` while rejecting all user-controlled intermediate symlinks.
fn check_no_intermediate_symlinks_under_bases(
    target_path: &Path,
    bases: &[PathBuf],
) -> CoreResult<()> {
    let ancestors: Vec<&Path> = target_path.ancestors().collect();
    let matched_rel: Option<(PathBuf, PathBuf)> = bases.iter().find_map(|base| {
        let canon_base = canonical_or_self(base);
        if let Ok(rel) = target_path.strip_prefix(base) {
            return Some((base.clone(), rel.to_path_buf()));
        }
        if let Ok(rel) = target_path.strip_prefix(&canon_base) {
            return Some((canon_base, rel.to_path_buf()));
        }
        ancestors.iter().rev().find_map(|anc| {
            let is_real_dir = std::fs::symlink_metadata(anc)
                .map(|m| !m.file_type().is_symlink() && m.is_dir())
                .unwrap_or(false);
            if !is_real_dir {
                return None;
            }
            if std::fs::canonicalize(anc).ok().as_deref() == Some(canon_base.as_path()) {
                target_path
                    .strip_prefix(anc)
                    .ok()
                    .map(|rel| (anc.to_path_buf(), rel.to_path_buf()))
            } else {
                None
            }
        })
    });

    if let Some((walk_base, rel_path)) = matched_rel {
        let mut cursor = walk_base;
        for comp in rel_path.components() {
            cursor.push(comp.as_os_str());
            if let Ok(meta) = std::fs::symlink_metadata(&cursor) {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：文件路径包含中间符号链接 '{}'",
                        cursor.display()
                    )));
                }
            }
        }
    } else {
        let mut probe = target_path.to_path_buf();
        while probe.parent().is_some() {
            if let Ok(meta) = std::fs::symlink_metadata(&probe) {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：文件路径包含中间符号链接 '{}'",
                        probe.display()
                    )));
                }
            }
            if !probe.pop() {
                break;
            }
        }
    }

    Ok(())
}

fn classify_storage_location(path: &Path, roots: &BloodborneRoots) -> (String, bool) {
    let norm = path.to_string_lossy().replace('\\', "/");
    let canon = canonical_or_self(path);
    for m in &roots.media_roots {
        let cm = canonical_or_self(m);
        if path.starts_with(m) || canon.starts_with(&cm) {
            return ("microsd".into(), true);
        }
    }
    if norm.starts_with("/run/media/") || norm.starts_with("/media/") {
        return ("microsd".into(), true);
    }
    let canon_home = canonical_or_self(&roots.home_dir);
    if path.starts_with(&roots.home_dir) || canon.starts_with(&canon_home) {
        return ("ssd".into(), false);
    }
    ("custom".into(), false)
}

fn build_storage_mounts(media_roots: &[PathBuf]) -> Vec<BloodborneStorageMount> {
    let mut out = Vec::new();
    for mount in media_roots {
        if !mount.is_dir() {
            continue;
        }
        let mount_name = mount
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "microSD".into());
        let (total_bytes, free_bytes) = statvfs_nearest_existing_bytes(mount);
        let rec_backup = mount.join("Games").join("Bloodborne").join("backups");
        out.push(BloodborneStorageMount {
            label: format!("microSD · {}", mount_name),
            mount_path: mount.to_string_lossy().into_owned(),
            free_bytes,
            total_bytes,
            recommended_backup_dir: rec_backup.to_string_lossy().into_owned(),
        });
    }
    out
}

// ==================== Environment Probes (Vulkan, RAM, CJK Font, /proc) ====================

/// Parse `vulkaninfo --summary` stdout into `(vulkan_1_3_supported, gpu_name, detail)`.
pub fn parse_vulkaninfo_summary(stdout: &str) -> (Option<bool>, Option<String>, String) {
    struct GpuCandidate {
        name: String,
        api_ver: String,
        supports_1_3: bool,
        is_cpu: bool,
    }

    let mut candidates: Vec<GpuCandidate> = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_api: Option<String> = None;
    let mut cur_is_cpu = false;

    let flush = |name: &mut Option<String>,
                 api: &mut Option<String>,
                 is_cpu: &mut bool,
                 out: &mut Vec<GpuCandidate>| {
        if let (Some(n), Some(a)) = (name.take(), api.take()) {
            let supports = parse_vulkan_api_ge_1_3(&a);
            out.push(GpuCandidate {
                name: n,
                api_ver: a,
                supports_1_3: supports,
                is_cpu: *is_cpu,
            });
        }
        *name = None;
        *api = None;
        *is_cpu = false;
    };

    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.starts_with("GPU") && line.ends_with(':') {
            flush(&mut cur_name, &mut cur_api, &mut cur_is_cpu, &mut candidates);
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "apiVersion" => {
                    cur_api = Some(val.to_string());
                }
                "deviceName" => {
                    let lower = val.to_ascii_lowercase();
                    if lower.contains("llvmpipe") || lower.contains("lavapipe") {
                        cur_is_cpu = true;
                    }
                    cur_name = Some(val.to_string());
                }
                "deviceType" => {
                    if val.to_ascii_uppercase().contains("CPU") {
                        cur_is_cpu = true;
                    }
                }
                _ => {}
            }
        }
    }
    flush(&mut cur_name, &mut cur_api, &mut cur_is_cpu, &mut candidates);

    let chosen = candidates
        .iter()
        .find(|c| !c.is_cpu && c.supports_1_3)
        .or_else(|| candidates.iter().find(|c| !c.is_cpu))
        .or_else(|| candidates.first());

    match chosen {
        Some(gpu) => {
            if gpu.is_cpu {
                (
                    Some(false),
                    Some(gpu.name.clone()),
                    format!(
                        "仅检测到软件渲染设备 {} (Vulkan {})，缺少硬件 Vulkan 1.3 GPU 驱动",
                        gpu.name, gpu.api_ver
                    ),
                )
            } else if gpu.supports_1_3 {
                (
                    Some(true),
                    Some(gpu.name.clone()),
                    format!("{} · Vulkan {}", gpu.name, gpu.api_ver),
                )
            } else {
                (
                    Some(false),
                    Some(gpu.name.clone()),
                    format!(
                        "检测到 {} 但 Vulkan 版本为 {}（低于运行器要求的 Vulkan 1.3）",
                        gpu.name, gpu.api_ver
                    ),
                )
            }
        }
        None => (
            None,
            None,
            "未能从 vulkaninfo 输出解析 GPU 信息".into(),
        ),
    }
}

fn parse_vulkan_api_ge_1_3(raw: &str) -> bool {
    // Matches e.g. "1.3.274" or "4206866 (1.3.274)" or "1.4.303"
    let token = if let Some(start) = raw.find('(') {
        let rest = &raw[start + 1..];
        rest.split(')').next().unwrap_or(raw).trim()
    } else {
        raw.trim()
    };
    let mut parts = token.split('.');
    let major = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    let minor = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    match (major, minor) {
        (Some(maj), Some(min)) => maj > 1 || (maj == 1 && min >= 3),
        _ => false,
    }
}

fn probe_vulkan_1_3() -> (Option<bool>, Option<String>, String) {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = host_command("vulkaninfo");
        cmd.arg("--summary");
        match run_command_with_timeout(cmd, Duration::from_secs(3)) {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                parse_vulkaninfo_summary(&text)
            }
            Ok(out) => {
                let err = sanitize_snippet(&String::from_utf8_lossy(&out.stderr), 160);
                (
                    None,
                    None,
                    if err.is_empty() {
                        "vulkaninfo 执行失败，无法自动确认 Vulkan 1.3 版本".into()
                    } else {
                        format!("vulkaninfo 检测失败：{}", err)
                    },
                )
            }
            Err(_) => (
                None,
                None,
                "未检测到 vulkaninfo 工具（SteamOS 默认已内置 Mesa RADV Vulkan 1.3+）".into(),
            ),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        (
            None,
            None,
            "Vulkan 1.3 环境检测仅在 SteamOS / Linux 设备上运行".into(),
        )
    }
}

/// Parse `/proc/meminfo` into `(available_mb, total_mb)`.
pub fn parse_proc_meminfo_mb(content: &str) -> (u64, u64) {
    let mut total_kb: u64 = 0;
    let mut avail_kb: Option<u64> = None;
    let mut free_kb: u64 = 0;

    for line in content.lines() {
        let trimmed = line.trim();
        let Some((k, rest)) = trimmed.split_once(':') else {
            continue;
        };
        let val_kb = rest
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0);
        match k.trim() {
            "MemTotal" => total_kb = val_kb,
            "MemAvailable" => avail_kb = Some(val_kb),
            "MemFree" => free_kb = val_kb,
            _ => {}
        }
    }

    let eff_avail_kb = avail_kb.unwrap_or(free_kb);
    (eff_avail_kb / 1024, total_kb / 1024)
}

fn probe_memory_mb() -> (u64, u64) {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/meminfo")
            .map(|c| parse_proc_meminfo_mb(&c))
            .unwrap_or((0, 0))
    }
    #[cfg(not(target_os = "linux"))]
    {
        (0, 0)
    }
}

fn probe_cjk_font(home_dir: &Path) -> (bool, Option<String>) {
    if let Ok(env_font) = std::env::var("BB_CJK_FONT") {
        let p = PathBuf::from(env_font.trim());
        if !env_font.trim().is_empty() && p.is_file() {
            return (true, Some(p.to_string_lossy().into_owned()));
        }
    }

    #[cfg(target_os = "linux")]
    {
        let mut cmd = host_command("fc-match");
        cmd.args(["-f", "%{file}", ":lang=zh-cn"]);
        if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(2)) {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() && Path::new(&s).is_file() {
                    return (true, Some(s));
                }
            }
        }
        let fallbacks = [
            PathBuf::from("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/noto/NotoSansCJKsc-Regular.otf"),
            PathBuf::from("/usr/share/fonts/TTF/NotoSansCJK-Regular.ttc"),
            home_dir
                .join(".local")
                .join("share")
                .join("fonts")
                .join("NotoSansCJK-Regular.ttc"),
        ];
        for cand in fallbacks {
            if cand.is_file() {
                return (true, Some(cand.to_string_lossy().into_owned()));
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = home_dir;

    (false, None)
}

fn is_proc_stat_zombie(stat_content: &str) -> bool {
    let Some(rparen) = stat_content.rfind(')') else {
        return false;
    };
    let after = stat_content[rparen + 1..].trim_start();
    matches!(after.chars().next(), Some('Z' | 'X' | 'x'))
}

/// Detect whether Bloodborne game (`bb-probe`) or upstream launcher (`bbport_launcher.py`)
/// is currently running by scanning `<proc_root>/<pid>/{comm,cmdline,stat}`.
pub fn detect_bloodborne_running_processes_in_proc(proc_root: &Path) -> (bool, bool) {
    let mut game_running = false;
    let mut launcher_running = false;
    let self_pid = std::process::id();

    let Ok(rd) = std::fs::read_dir(proc_root) else {
        return (false, false);
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };
        if pid == 0 || pid == self_pid {
            continue;
        }
        let pid_dir = entry.path();
        if let Ok(stat) = std::fs::read_to_string(pid_dir.join("stat")) {
            if is_proc_stat_zombie(&stat) {
                continue;
            }
        }
        if !game_running {
            if let Ok(comm) = std::fs::read_to_string(pid_dir.join("comm")) {
                if comm.trim() == "bb-probe" {
                    game_running = true;
                }
            }
        }
        if !launcher_running {
            if let Ok(raw_cmd) = std::fs::read(pid_dir.join("cmdline")) {
                let cmd_str = String::from_utf8_lossy(&raw_cmd);
                if cmd_str.contains("bbport_launcher.py") {
                    launcher_running = true;
                }
            }
        }
        if game_running && launcher_running {
            break;
        }
    }

    (game_running, launcher_running)
}

fn detect_bloodborne_running_processes() -> (bool, bool) {
    #[cfg(target_os = "linux")]
    {
        detect_bloodborne_running_processes_in_proc(Path::new("/proc"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        (false, false)
    }
}

// ==================== Upstream `settings.json` (`0o600`) & Flat `bbport.ini` ====================

fn read_settings_json_map(path: &Path) -> CoreResult<(Map<String, Value>, bool)> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：拒绝读取符号链接或非普通 settings.json 文件 '{}'",
                    path.display()
                )));
            }
            if meta.len() > 2 * 1024 * 1024 {
                return Err(CoreError::InvalidInput(
                    "bbport-launcher settings.json 体积超过安全上限 (2 MiB)".into(),
                ));
            }
            let raw = std::fs::read_to_string(path)?;
            let stripped = raw.strip_prefix('\u{feff}').unwrap_or(&raw).trim();
            if stripped.is_empty() {
                return Ok((Map::new(), true));
            }
            let val: Value = serde_json::from_str(stripped).map_err(|e| {
                CoreError::InvalidInput(format!(
                    "解析 bbport-launcher settings.json 失败（为防止数据丢失已拒绝覆盖）：{}",
                    e
                ))
            })?;
            match val {
                Value::Object(map) => Ok((map, true)),
                _ => Err(CoreError::InvalidInput(
                    "bbport-launcher settings.json 根节点必须为 JSON 对象".into(),
                )),
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Map::new(), false)),
        Err(e) => Err(CoreError::Io(e)),
    }
}

fn write_settings_json_map(path: &Path, map: &Map<String, Value>) -> CoreResult<()> {
    let mut encoded = serde_json::to_string_pretty(&Value::Object(map.clone()))?;
    encoded.push('\n');
    atomic_write_file(path, encoded.as_bytes(), FileWriteMode::Secret0600)
}

fn json_str_opt(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn json_bool_opt(map: &Map<String, Value>, key: &str) -> Option<bool> {
    map.get(key).and_then(|v| match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    })
}

fn json_u32_opt(map: &Map<String, Value>, key: &str) -> Option<u32> {
    map.get(key).and_then(|v| match v {
        Value::Number(n) => n
            .as_u64()
            .and_then(|u| u32::try_from(u).ok())
            .or_else(|| n.as_f64().map(|f| f.round() as u32)),
        Value::String(s) => s.trim().parse::<u32>().ok(),
        _ => None,
    })
}

/// Parse flat `key=value` `bbport.ini` (ignoring comments `#`/`;` and blank lines) into lowercase-keyed map.
pub fn parse_flat_ini(content: &str) -> HashMap<String, String> {
    let clean = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut out = HashMap::new();
    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        if !key.is_empty() {
            out.insert(key, v.trim().to_string());
        }
    }
    out
}

/// Field-level surgical merge for flat `key=value` `bbport.ini`, preserving comments, blank lines,
/// and untouched keys while replacing updated keys in-place and stripping `None` keys.
pub fn patch_flat_ini(content: &str, updates: &[(&str, Option<&str>)]) -> String {
    let clean = content
        .strip_prefix('\u{feff}')
        .unwrap_or(content)
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut update_map: HashMap<String, (&str, Option<&str>)> = HashMap::new();
    for &(k, v) in updates {
        update_map.insert(k.to_ascii_lowercase(), (k, v));
    }

    let mut written_keys: HashSet<String> = HashSet::new();
    let mut lines_out: Vec<String> = Vec::new();

    for raw_line in clean.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            lines_out.push(raw_line.to_string());
            continue;
        }
        if let Some((k, _)) = trimmed.split_once('=') {
            let k_lower = k.trim().to_ascii_lowercase();
            if let Some(&(canon_k, opt_val)) = update_map.get(&k_lower) {
                if let Some(new_val) = opt_val {
                    if written_keys.insert(k_lower) {
                        lines_out.push(format!("{}={}", canon_k, new_val));
                    }
                }
                // If opt_val is None, drop the line (removal).
                continue;
            }
        }
        lines_out.push(raw_line.to_string());
    }

    for &(k, opt_val) in updates {
        let k_lower = k.to_ascii_lowercase();
        if let Some(new_val) = opt_val {
            if written_keys.insert(k_lower) {
                lines_out.push(format!("{}={}", k, new_val));
            }
        }
    }

    let mut out = lines_out.join("\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn read_bbport_ini_text(path: &Path) -> CoreResult<(String, bool)> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：拒绝读取符号链接或非普通 bbport.ini 文件 '{}'",
                    path.display()
                )));
            }
            if meta.len() > 1024 * 1024 {
                return Err(CoreError::InvalidInput(
                    "bbport.ini 体积超过安全上限 (1 MiB)".into(),
                ));
            }
            Ok((std::fs::read_to_string(path)?, true))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((String::new(), false)),
        Err(e) => Err(CoreError::Io(e)),
    }
}

// ==================== Layer-1 Game Directory Preflight ====================

struct BloodborneTitleClassification {
    edition_label: &'static str,
    region_label: &'static str,
    verification_tier: &'static str,
    includes_old_hunters_dlc: bool,
    is_alpha: bool,
}

fn classify_bloodborne_title_id(title_id: &str) -> Option<BloodborneTitleClassification> {
    match title_id.trim().to_ascii_uppercase().as_str() {
        // Verified 1.09 executables
        "CUSA00900" => Some(BloodborneTitleClassification {
            edition_label: "美版本体 (CUSA00900)",
            region_label: "美版 (US)",
            verification_tier: "verified",
            includes_old_hunters_dlc: false,
            is_alpha: false,
        }),
        "CUSA03173" => Some(BloodborneTitleClassification {
            edition_label: "欧版年度版 GOTY · 上游开发基准 (CUSA03173)",
            region_label: "欧版 (EU)",
            verification_tier: "verified",
            includes_old_hunters_dlc: true,
            is_alpha: false,
        }),
        // Supported retail editions pending full upstream verification
        "CUSA00207" => Some(BloodborneTitleClassification {
            edition_label: "欧版本体 (CUSA00207)",
            region_label: "欧版 (EU)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: false,
            is_alpha: false,
        }),
        "CUSA00208" => Some(BloodborneTitleClassification {
            edition_label: "英版本体 (CUSA00208)",
            region_label: "英版 (UK)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: false,
            is_alpha: false,
        }),
        "CUSA00299" => Some(BloodborneTitleClassification {
            edition_label: "日版本体 (CUSA00299)",
            region_label: "日版 (JP)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: false,
            is_alpha: false,
        }),
        "CUSA01363" => Some(BloodborneTitleClassification {
            edition_label: "亚/港版本体 (CUSA01363)",
            region_label: "亚/港版 (AS/HK)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: false,
            is_alpha: false,
        }),
        "CUSA03179" => Some(BloodborneTitleClassification {
            edition_label: "美版老猎人版 (CUSA03179)",
            region_label: "美版 (US)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: true,
            is_alpha: false,
        }),
        "CUSA03014" => Some(BloodborneTitleClassification {
            edition_label: "日版老猎人版 (CUSA03014)",
            region_label: "日版 (JP)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: true,
            is_alpha: false,
        }),
        "CUSA03023" => Some(BloodborneTitleClassification {
            edition_label: "亚/港版老猎人版 · 含官中 (CUSA03023)",
            region_label: "亚/港版 (AS/HK)",
            verification_tier: "supported_unverified",
            includes_old_hunters_dlc: true,
            is_alpha: false,
        }),
        // Alpha / Network Test builds (unsupported)
        "CUSA01318" | "CUSA01322" | "CUSA01333" | "CUSA01335" => {
            Some(BloodborneTitleClassification {
                edition_label: "Alpha 网络测试版（不支持）",
                region_label: "测试版",
                verification_tier: "unsupported",
                includes_old_hunters_dlc: false,
                is_alpha: true,
            })
        }
        _ => None,
    }
}

fn dir_contains_pkg_files(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in rd.flatten().take(200) {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            let is_pkg = p
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pkg"));
            if is_pkg {
                return true;
            }
        }
    }
    false
}

fn check_regular_non_empty_file(path: &Path) -> Result<u64, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                Err("拒绝使用符号链接文件".into())
            } else if !meta.is_file() {
                Err("目标存在但不是普通文件".into())
            } else if meta.len() == 0 {
                Err("文件大小为 0 字节（文件损坏或未解包完整）".into())
            } else {
                Ok(meta.len())
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err("文件缺失".into()),
        Err(e) => Err(format!("无法读取文件状态：{}", e)),
    }
}

fn check_dir_has_regular_files(dir: &Path) -> Result<usize, String> {
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("目录缺失".into()),
        Err(e) => return Err(format!("无法读取目录状态：{}", e)),
    };
    if meta.file_type().is_symlink() {
        return Err("拒绝使用符号链接目录".into());
    }
    if !meta.is_dir() {
        return Err("目标路径不是目录".into());
    }
    let mut count = 0usize;
    let rd = std::fs::read_dir(dir).map_err(|e| format!("读取目录失败：{}", e))?;
    for entry in rd.flatten() {
        let p = entry.path();
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            if !m.file_type().is_symlink() && m.is_file() && m.len() > 0 {
                count += 1;
            }
        }
    }
    if count == 0 {
        return Err("目录存在但未包含任何有效着色器文件".into());
    }
    Ok(count)
}

/// Layer-1 Game Directory & Optional DLC Preflight Checker with explicit `BloodborneRoots`.
pub fn inspect_bloodborne_game_dir_with_roots(
    raw_game_dir: &str,
    raw_dlc_dir: Option<&str>,
    roots: &BloodborneRoots,
) -> CoreResult<BloodborneGameDirCheck> {
    let game_dir =
        resolve_non_symlink_dir_under_roots(raw_game_dir, &roots.home_dir, &roots.media_roots, true)?;
    let game_dir_str = game_dir.to_string_lossy().into_owned();

    let mut checks: Vec<BloodborneCheckItem> = Vec::new();
    let mut blocking_issues: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // 1. eboot.bin (+ raw .pkg hint)
    let eboot_path = game_dir.join("eboot.bin");
    match check_regular_non_empty_file(&eboot_path) {
        Ok(sz) => {
            checks.push(BloodborneCheckItem {
                id: "eboot".into(),
                label: "eboot.bin 主程序".into(),
                status: "pass".into(),
                detail: format!("已就绪（{:.1} MB）", (sz as f64) / (1024.0 * 1024.0)),
            });
        }
        Err(reason) => {
            let pkg_hint = dir_contains_pkg_files(&game_dir);
            let msg = if pkg_hint {
                "检测到目录内包含未解包的 .pkg 文件且缺少 eboot.bin：请先将游戏本体与 v1.09 升级补丁的 .pkg 解包合并为包含 eboot.bin 的普通文件夹后再选择".to_string()
            } else {
                format!("缺少有效的主程序 eboot.bin（{}）", reason)
            };
            checks.push(BloodborneCheckItem {
                id: "eboot".into(),
                label: "eboot.bin 主程序".into(),
                status: "fail".into(),
                detail: msg.clone(),
            });
            blocking_issues.push(msg);
        }
    }

    // 2. sce_module/libc.prx & sce_module/libSceFios2.prx (CRITICAL runtime prerequisites)
    let sce_module_dir = game_dir.join("sce_module");
    let sce_module_is_symlink = std::fs::symlink_metadata(&sce_module_dir)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);

    let libc_path = sce_module_dir.join("libc.prx");
    let fios_path = sce_module_dir.join("libSceFios2.prx");

    if sce_module_is_symlink {
        let msg = "安全策略已拦截：sce_module 目录为符号链接，请提供真实的解包目录".to_string();
        checks.push(BloodborneCheckItem {
            id: "sce_module_libc".into(),
            label: "sce_module/libc.prx".into(),
            status: "fail".into(),
            detail: msg.clone(),
        });
        checks.push(BloodborneCheckItem {
            id: "sce_module_fios2".into(),
            label: "sce_module/libSceFios2.prx".into(),
            status: "fail".into(),
            detail: msg.clone(),
        });
        blocking_issues.push(msg);
    } else {
        match check_regular_non_empty_file(&libc_path) {
            Ok(_) => checks.push(BloodborneCheckItem {
                id: "sce_module_libc".into(),
                label: "sce_module/libc.prx".into(),
                status: "pass".into(),
                detail: "运行库模块完整".into(),
            }),
            Err(reason) => {
                let msg = format!(
                    "缺少 sce_module/libc.prx（{}），运行器启动必需该系统模块，请完整解包游戏目录",
                    reason
                );
                checks.push(BloodborneCheckItem {
                    id: "sce_module_libc".into(),
                    label: "sce_module/libc.prx".into(),
                    status: "fail".into(),
                    detail: msg.clone(),
                });
                blocking_issues.push(msg);
            }
        }

        match check_regular_non_empty_file(&fios_path) {
            Ok(_) => checks.push(BloodborneCheckItem {
                id: "sce_module_fios2".into(),
                label: "sce_module/libSceFios2.prx".into(),
                status: "pass".into(),
                detail: "FIOS2 文件 I/O 模块完整".into(),
            }),
            Err(reason) => {
                let msg = format!(
                    "缺少 sce_module/libSceFios2.prx（{}），运行器启动必需该 I/O 模块，请完整解包游戏目录",
                    reason
                );
                checks.push(BloodborneCheckItem {
                    id: "sce_module_fios2".into(),
                    label: "sce_module/libSceFios2.prx".into(),
                    status: "fail".into(),
                    detail: msg.clone(),
                });
                blocking_issues.push(msg);
            }
        }
    }

    // 3. sce_sys/param.sfo
    let sce_sys_dir = game_dir.join("sce_sys");
    let sce_sys_is_symlink = std::fs::symlink_metadata(&sce_sys_dir)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let param_sfo_path = sce_sys_dir.join("param.sfo");

    let mut title_id: Option<String> = None;
    let mut app_version: Option<String> = None;
    let mut install_dir_savedata: Option<String> = None;
    let mut edition_label = "未识别版本".to_string();
    let mut region_label = "未知区域".to_string();
    let mut verification_tier = "unsupported".to_string();
    let mut includes_old_hunters_dlc = false;
    let mut is_v109 = false;

    if sce_sys_is_symlink {
        let msg = "安全策略已拦截：sce_sys 目录为符号链接".to_string();
        checks.push(BloodborneCheckItem {
            id: "param_sfo".into(),
            label: "sce_sys/param.sfo 元数据".into(),
            status: "fail".into(),
            detail: msg.clone(),
        });
        blocking_issues.push(msg);
    } else {
        match ParamSfoData::parse_file(&param_sfo_path) {
            Ok(sfo) => {
                title_id = sfo.title_id().map(|s| s.trim().to_ascii_uppercase());
                app_version = sfo.app_version().map(|s| s.trim().to_string());
                install_dir_savedata = sfo
                    .install_dir_savedata()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                // Classify Title ID
                match title_id.as_deref() {
                    Some(tid) => match classify_bloodborne_title_id(tid) {
                        Some(info) if !info.is_alpha => {
                            edition_label = info.edition_label.into();
                            region_label = info.region_label.into();
                            verification_tier = info.verification_tier.into();
                            includes_old_hunters_dlc = info.includes_old_hunters_dlc;

                            if info.verification_tier == "verified" {
                                checks.push(BloodborneCheckItem {
                                    id: "title_id".into(),
                                    label: "游戏版本与区域".into(),
                                    status: "pass".into(),
                                    detail: format!("已验证支持：{}", edition_label),
                                });
                            } else {
                                let warn_msg = format!(
                                    "识别到受支持的正式零售版「{}」（上游主要基线为 CUSA03173 / CUSA00900，若遇兼容性差异请确认已干净合并 v1.09）",
                                    edition_label
                                );
                                checks.push(BloodborneCheckItem {
                                    id: "title_id".into(),
                                    label: "游戏版本与区域".into(),
                                    status: "warn".into(),
                                    detail: warn_msg.clone(),
                                });
                                warnings.push(warn_msg);
                            }
                        }
                        Some(info) => {
                            edition_label = info.edition_label.into();
                            region_label = info.region_label.into();
                            verification_tier = "unsupported".into();
                            let msg = format!(
                                "检测到 Alpha 网络测试版 ({})，运行器不支持测试版，请更换正式零售版 v1.09",
                                tid
                            );
                            checks.push(BloodborneCheckItem {
                                id: "title_id".into(),
                                label: "游戏版本与区域".into(),
                                status: "fail".into(),
                                detail: msg.clone(),
                            });
                            blocking_issues.push(msg);
                        }
                        None => {
                            verification_tier = "unsupported".into();
                            let msg = format!(
                                "未识别的《血源诅咒》Title ID ({})，请确认选择的是 PS4《血源诅咒》正式版目录",
                                tid
                            );
                            checks.push(BloodborneCheckItem {
                                id: "title_id".into(),
                                label: "游戏版本与区域".into(),
                                status: "fail".into(),
                                detail: msg.clone(),
                            });
                            blocking_issues.push(msg);
                        }
                    },
                    None => {
                        let msg = "sce_sys/param.sfo 中缺少 TITLE_ID 字段，无法确认游戏版本".to_string();
                        checks.push(BloodborneCheckItem {
                            id: "title_id".into(),
                            label: "游戏版本与区域".into(),
                            status: "fail".into(),
                            detail: msg.clone(),
                        });
                        blocking_issues.push(msg);
                    }
                }

                // Check v1.09 update version
                is_v109 = app_version.as_deref() == Some("01.09");
                if is_v109 {
                    checks.push(BloodborneCheckItem {
                        id: "app_version".into(),
                        label: "v1.09 升级补丁版本".into(),
                        status: "pass".into(),
                        detail: "已合并 v1.09 (APP_VER = 01.09)".into(),
                    });
                } else {
                    let ver_display = app_version.as_deref().unwrap_or("缺失");
                    let msg = if ver_display == "01.00" {
                        "检测到当前游戏为初版 01.00（未合并 v1.09 补丁），运行器严格要求合并官方 v1.09 升级补丁后才能运行".to_string()
                    } else {
                        format!(
                            "检测到版本号为 {}（运行器严格要求 01.09），请先干净合并官方 v1.09 升级补丁",
                            ver_display
                        )
                    };
                    checks.push(BloodborneCheckItem {
                        id: "app_version".into(),
                        label: "v1.09 升级补丁版本".into(),
                        status: "fail".into(),
                        detail: msg.clone(),
                    });
                    blocking_issues.push(msg);
                }
            }
            Err(e) => {
                let msg = format!("无法读取或解析 sce_sys/param.sfo：{}", e);
                checks.push(BloodborneCheckItem {
                    id: "param_sfo".into(),
                    label: "sce_sys/param.sfo 元数据".into(),
                    status: "fail".into(),
                    detail: msg.clone(),
                });
                blocking_issues.push(msg);
            }
        }
    }

    // 4. dvdroot_ps4/shader
    let dvdroot_dir = game_dir.join("dvdroot_ps4");
    let shader_dir = dvdroot_dir.join("shader");
    let dvdroot_is_symlink = std::fs::symlink_metadata(&dvdroot_dir)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);

    if dvdroot_is_symlink {
        let msg = "安全策略已拦截：dvdroot_ps4 目录为符号链接".to_string();
        checks.push(BloodborneCheckItem {
            id: "shaders".into(),
            label: "dvdroot_ps4/shader 着色器资源".into(),
            status: "fail".into(),
            detail: msg.clone(),
        });
        blocking_issues.push(msg);
    } else {
        match check_dir_has_regular_files(&shader_dir) {
            Ok(count) => checks.push(BloodborneCheckItem {
                id: "shaders".into(),
                label: "dvdroot_ps4/shader 着色器资源".into(),
                status: "pass".into(),
                detail: format!("已检测到 {} 个着色器文件", count),
            }),
            Err(reason) => {
                let msg = format!(
                    "dvdroot_ps4/shader 资源目录检查失败（{}），请确认完整解包游戏资源",
                    reason
                );
                checks.push(BloodborneCheckItem {
                    id: "shaders".into(),
                    label: "dvdroot_ps4/shader 着色器资源".into(),
                    status: "fail".into(),
                    detail: msg.clone(),
                });
                blocking_issues.push(msg);
            }
        }
    }

    // 5. Optional DLC directory validation
    let mut normalized_dlc_dir: Option<String> = None;
    let mut dlc_entitlement_count: usize = 0;
    let mut dlc_warnings: Vec<String> = Vec::new();

    if let Some(raw_dlc) = raw_dlc_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let dlc_path =
            resolve_non_symlink_dir_under_roots(raw_dlc, &roots.home_dir, &roots.media_roots, true)?;
        let dlc_str = dlc_path.to_string_lossy().into_owned();
        normalized_dlc_dir = Some(dlc_str);

        if includes_old_hunters_dlc {
            let note = "当前主游戏版本已自带《老猎人》DLC（年度版/老猎人版），通常无需额外配置独立 DLC 目录".to_string();
            dlc_warnings.push(note.clone());
            warnings.push(note);
        }

        // Check entitlement directories (either direct `dlc_path/sce_sys` or child subdirs `<entitlement>/sce_sys`)
        let mut entitlement_dirs: Vec<(String, PathBuf)> = Vec::new();
        let direct_sys = dlc_path.join("sce_sys");
        if std::fs::symlink_metadata(&direct_sys)
            .map(|m| !m.file_type().is_symlink() && m.is_dir())
            .unwrap_or(false)
        {
            let name = dlc_path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "DLC".into());
            entitlement_dirs.push((name, dlc_path.clone()));
        }
        if let Ok(rd) = std::fs::read_dir(&dlc_path) {
            for entry in rd.flatten() {
                let p = entry.path();
                let Ok(m) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if m.file_type().is_symlink() || !m.is_dir() {
                    continue;
                }
                let child_sys = p.join("sce_sys");
                if std::fs::symlink_metadata(&child_sys)
                    .map(|cm| !cm.file_type().is_symlink() && cm.is_dir())
                    .unwrap_or(false)
                {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    entitlement_dirs.push((name, p));
                }
            }
        }

        dlc_entitlement_count = entitlement_dirs.len();
        if dlc_entitlement_count == 0 {
            let warn_msg = "所选 DLC 目录内未找到包含 sce_sys 的授权子目录（如 SPEXPANSIONDLC03），请确认 DLC 已正确解包".to_string();
            dlc_warnings.push(warn_msg.clone());
            warnings.push(warn_msg);
        } else {
            for (ent_name, ent_dir) in &entitlement_dirs {
                let ent_sfo = ent_dir.join("sce_sys").join("param.sfo");
                if ent_sfo.exists() {
                    if let Ok(sfo) = ParamSfoData::parse_file(&ent_sfo) {
                        let dlc_tid = sfo.title_id().map(|s| s.trim().to_ascii_uppercase());
                        let dlc_cid = sfo
                            .get_str("CONTENT_ID")
                            .map(|s| s.trim().to_ascii_uppercase());
                        if let Some(ref main_tid) = title_id {
                            let matches_tid = dlc_tid.as_deref() == Some(main_tid.as_str());
                            let matches_cid = dlc_cid
                                .as_deref()
                                .is_some_and(|cid| cid.contains(main_tid.as_str()));
                            if (dlc_tid.is_some() || dlc_cid.is_some())
                                && !matches_tid
                                && !matches_cid
                            {
                                let shown = dlc_tid
                                    .as_deref()
                                    .or(dlc_cid.as_deref())
                                    .unwrap_or("未知");
                                let warn_msg = format!(
                                    "DLC 授权「{}」的版本标识 ({}) 与主游戏 ({}) 不匹配，跨区 DLC 可能无法在游戏中解锁《老猎人》",
                                    ent_name, shown, main_tid
                                );
                                dlc_warnings.push(warn_msg.clone());
                                warnings.push(warn_msg);
                            }
                        }
                    }
                }
            }
        }

        checks.push(BloodborneCheckItem {
            id: "dlc_dir".into(),
            label: "DLC 授权目录（可选）".into(),
            status: if dlc_warnings.is_empty() {
                "pass".into()
            } else {
                "warn".into()
            },
            detail: if dlc_entitlement_count > 0 && dlc_warnings.is_empty() {
                format!("已检测到 {} 个有效 DLC 授权目录", dlc_entitlement_count)
            } else if !dlc_warnings.is_empty() {
                dlc_warnings[0].clone()
            } else {
                "未发现 DLC 授权目录".into()
            },
        });
    } else if !includes_old_hunters_dlc && verification_tier != "unsupported" {
        warnings.push(
            "当前为本体版本（不含内置《老猎人》DLC），如已解包独立 DLC，可在下方可选指定 DLC 目录".into(),
        );
    }

    let ready_to_play = blocking_issues.is_empty();

    Ok(BloodborneGameDirCheck {
        game_dir: game_dir_str,
        dlc_dir: normalized_dlc_dir,
        ready_to_play,
        is_v109,
        title_id,
        edition_label,
        region_label,
        verification_tier,
        app_version,
        install_dir_savedata,
        includes_old_hunters_dlc,
        dlc_entitlement_count,
        dlc_warnings,
        checks,
        blocking_issues,
        warnings,
    })
}

/// Public Layer-1 preflight checker using system environment roots.
pub fn inspect_bloodborne_game_dir(
    game_dir: &str,
    dlc_dir: Option<&str>,
) -> CoreResult<BloodborneGameDirCheck> {
    let roots = BloodborneRoots::resolve_system();
    inspect_bloodborne_game_dir_with_roots(game_dir, dlc_dir, &roots)
}

// ==================== Explicit Game Path Sync & Steam Deck Preset ====================

fn ensure_bloodborne_not_running(proc_root: Option<&Path>, action_label: &str) -> CoreResult<()> {
    let (gr, lr) = match proc_root {
        Some(pr) => detect_bloodborne_running_processes_in_proc(pr),
        None => detect_bloodborne_running_processes(),
    };
    if gr || lr {
        return Err(CoreError::InvalidInput(format!(
            "检测到《血源诅咒》游戏或上游配置启动器正在运行，此时{}可能在启动器退出时被旧配置覆盖。请先完全退出游戏与上游启动器后再重试。",
            action_label
        )));
    }
    Ok(())
}

/// Explicitly save validated `game_dir` and optional `dlc_dir` into upstream `settings.json` (`0o600`),
/// preserving ALL other fields & secrets. When `dlc_dir` is `None` or empty, explicitly writes `"dlc_dir": ""`.
/// Refuses to write while `bb-probe` or `bbport_launcher.py` is running so exiting the upstream
/// launcher cannot clobber LinDeck's changes.
pub fn set_bloodborne_game_paths_with_roots_and_proc(
    _db: &Database,
    raw_game_dir: &str,
    raw_dlc_dir: Option<&str>,
    roots: &BloodborneRoots,
    proc_root: Option<&Path>,
) -> CoreResult<BloodborneGamePathsResult> {
    ensure_bloodborne_not_running(proc_root, "保存游戏或 DLC 目录")?;
    let check = inspect_bloodborne_game_dir_with_roots(raw_game_dir, raw_dlc_dir, roots)?;

    let (mut map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    map.insert("game_dir".into(), Value::String(check.game_dir.clone()));
    map.insert(
        "dlc_dir".into(),
        Value::String(check.dlc_dir.clone().unwrap_or_default()),
    );
    write_settings_json_map(&roots.bb_launcher_settings_path, &map)?;

    let message = if check.ready_to_play {
        format!(
            "已保存《血源诅咒》游戏目录（{}），Layer-1 完整性检查全部通过",
            check.edition_label
        )
    } else {
        format!(
            "已保存游戏目录，但存在 {} 项阻塞问题需处理后才能启动",
            check.blocking_issues.len()
        )
    };

    Ok(BloodborneGamePathsResult {
        game_dir: check.game_dir.clone(),
        dlc_dir: check.dlc_dir.clone(),
        settings_path: roots.bb_launcher_settings_path.to_string_lossy().into_owned(),
        game_check: check,
        message,
    })
}

pub fn set_bloodborne_game_paths_with_roots(
    db: &Database,
    raw_game_dir: &str,
    raw_dlc_dir: Option<&str>,
    roots: &BloodborneRoots,
) -> CoreResult<BloodborneGamePathsResult> {
    set_bloodborne_game_paths_with_roots_and_proc(db, raw_game_dir, raw_dlc_dir, roots, None)
}

pub fn set_bloodborne_game_paths(
    db: &Database,
    game_dir: &str,
    dlc_dir: Option<&str>,
) -> CoreResult<BloodborneGamePathsResult> {
    let roots = BloodborneRoots::resolve_system();
    set_bloodborne_game_paths_with_roots(db, game_dir, dlc_dir, &roots)
}

fn evaluate_preset_diff(
    settings_map: &Map<String, Value>,
    ini_map: &HashMap<String, String>,
    can_revert: bool,
) -> BloodbornePresetDiff {
    let cur_lang = json_str_opt(settings_map, "ui_language");
    let cur_fs = json_bool_opt(settings_map, "fullscreen");
    let cur_fps_mode = json_str_opt(settings_map, "fps_mode");
    let cur_fps_limit = json_u32_opt(settings_map, "fps_limit");

    let cur_res = ini_map.get("output_res").cloned();
    let cur_ar = ini_map.get("aspect_ratio").cloned();
    let cur_up = ini_map.get("upscaler").cloned();
    let cur_preset = ini_map.get("preset").cloned();
    let cur_fg = ini_map.get("frame_generation").cloned();
    let cur_fg_mul = ini_map.get("frame_generation_multiplier").cloned();

    let fmt_opt = |o: &Option<String>| o.clone().unwrap_or_else(|| "未设置".into());

    let items = vec![
        BloodbornePresetDiffItem {
            file: "settings.json".into(),
            key: "ui_language".into(),
            label: "启动器界面语言".into(),
            current_value: fmt_opt(&cur_lang),
            target_value: PRESET_UI_LANGUAGE.into(),
            will_change: cur_lang.as_deref() != Some(PRESET_UI_LANGUAGE),
        },
        BloodbornePresetDiffItem {
            file: "settings.json".into(),
            key: "fullscreen".into(),
            label: "全屏启动".into(),
            current_value: cur_fs
                .map(|b| b.to_string())
                .unwrap_or_else(|| "未设置".into()),
            target_value: PRESET_FULLSCREEN.to_string(),
            will_change: cur_fs != Some(PRESET_FULLSCREEN),
        },
        BloodbornePresetDiffItem {
            file: "settings.json".into(),
            key: "fps_mode".into(),
            label: "帧率模式".into(),
            current_value: fmt_opt(&cur_fps_mode),
            target_value: PRESET_FPS_MODE.into(),
            will_change: cur_fps_mode.as_deref() != Some(PRESET_FPS_MODE),
        },
        BloodbornePresetDiffItem {
            file: "settings.json".into(),
            key: "fps_limit".into(),
            label: "目标帧率上限".into(),
            current_value: cur_fps_limit
                .map(|n| format!("{} FPS", n))
                .unwrap_or_else(|| "未设置".into()),
            target_value: format!("{} FPS", PRESET_FPS_LIMIT),
            will_change: cur_fps_limit != Some(PRESET_FPS_LIMIT),
        },
        BloodbornePresetDiffItem {
            file: "bbport.ini".into(),
            key: "output_res".into(),
            label: "输出分辨率".into(),
            current_value: fmt_opt(&cur_res),
            target_value: PRESET_OUTPUT_RES.into(),
            will_change: cur_res
                .as_deref()
                .map(|s| !s.eq_ignore_ascii_case(PRESET_OUTPUT_RES))
                .unwrap_or(true),
        },
        BloodbornePresetDiffItem {
            file: "bbport.ini".into(),
            key: "aspect_ratio".into(),
            label: "画面比例".into(),
            current_value: fmt_opt(&cur_ar),
            target_value: PRESET_ASPECT_RATIO.into(),
            will_change: cur_ar
                .as_deref()
                .map(|s| !s.eq_ignore_ascii_case(PRESET_ASPECT_RATIO))
                .unwrap_or(true),
        },
        BloodbornePresetDiffItem {
            file: "bbport.ini".into(),
            key: "upscaler".into(),
            label: "超分引擎".into(),
            current_value: fmt_opt(&cur_up),
            target_value: PRESET_UPSCALER.into(),
            will_change: cur_up
                .as_deref()
                .map(|s| !s.eq_ignore_ascii_case(PRESET_UPSCALER))
                .unwrap_or(true),
        },
        BloodbornePresetDiffItem {
            file: "bbport.ini".into(),
            key: "preset".into(),
            label: "画质预设档位".into(),
            current_value: fmt_opt(&cur_preset),
            target_value: PRESET_QUALITY_PRESET.into(),
            will_change: cur_preset.as_deref() != Some(PRESET_QUALITY_PRESET),
        },
        BloodbornePresetDiffItem {
            file: "bbport.ini".into(),
            key: "frame_generation".into(),
            label: "帧生成".into(),
            current_value: fmt_opt(&cur_fg),
            target_value: PRESET_FRAME_GEN.into(),
            will_change: cur_fg
                .as_deref()
                .map(|s| !s.eq_ignore_ascii_case(PRESET_FRAME_GEN))
                .unwrap_or(true),
        },
        BloodbornePresetDiffItem {
            file: "bbport.ini".into(),
            key: "frame_generation_multiplier".into(),
            label: "残留帧生成倍率键".into(),
            current_value: cur_fg_mul
                .clone()
                .unwrap_or_else(|| "无（已清洁）".into()),
            target_value: "移除".into(),
            will_change: cur_fg_mul.is_some(),
        },
    ];

    let changed = items.iter().filter(|i| i.will_change).count();
    let has_changes = changed > 0;
    let summary = if !has_changes {
        "当前配置已符合 Steam Deck OLED 40Hz 均衡预设（FSR 3 + 均衡画质 + 40 FPS + 简中）".into()
    } else {
        format!(
            "将精准合并更新 {} 项参数（不改动在线账号、密码、令牌与其余自定义项）",
            changed
        )
    };

    BloodbornePresetDiff {
        items,
        has_changes,
        preset_already_applied: !has_changes,
        can_revert,
        summary,
    }
}

pub fn preview_bloodborne_preset_diff_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
) -> CoreResult<BloodbornePresetDiff> {
    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let (ini_text, _) = read_bbport_ini_text(&roots.bbport_ini_path())?;
    let ini_map = parse_flat_ini(&ini_text);
    Ok(evaluate_preset_diff(
        &settings_map,
        &ini_map,
        cfg.preset_snapshot.is_some(),
    ))
}

pub fn preview_bloodborne_preset_diff(db: &Database) -> CoreResult<BloodbornePresetDiff> {
    let roots = BloodborneRoots::resolve_system();
    preview_bloodborne_preset_diff_with_roots(db, &roots)
}

/// Apply Steam Deck OLED Balanced Preset via field-level merge to `settings.json` (`0o600`)
/// and `bbport.ini`, capturing ONLY non-sensitive whitelisted prior values into SQLite for 1-click revert.
/// Refuses to write while `bb-probe` or `bbport_launcher.py` is running.
pub fn apply_bloodborne_steamdeck_preset_with_roots_and_proc(
    db: &Database,
    roots: &BloodborneRoots,
    proc_root: Option<&Path>,
) -> CoreResult<BloodbornePresetApplyResult> {
    ensure_bloodborne_not_running(proc_root, "应用 Steam Deck 均衡预设")?;
    let (mut settings_map, settings_existed) =
        read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let (ini_text, ini_existed) = read_bbport_ini_text(&roots.bbport_ini_path())?;
    let ini_map = parse_flat_ini(&ini_text);

    let diff_before = evaluate_preset_diff(&settings_map, &ini_map, false);
    let changed_count = diff_before.items.iter().filter(|i| i.will_change).count();

    // Capture ONLY whitelisted non-sensitive keys if no snapshot exists yet.
    let snapshot_candidate = BloodbornePresetSnapshot {
        captured_at: Utc::now().to_rfc3339(),
        settings_existed,
        ini_existed,
        ui_language: json_str_opt(&settings_map, "ui_language"),
        fullscreen: json_bool_opt(&settings_map, "fullscreen"),
        fps_mode: json_str_opt(&settings_map, "fps_mode"),
        fps_limit: json_u32_opt(&settings_map, "fps_limit"),
        output_res: ini_map.get("output_res").cloned(),
        aspect_ratio: ini_map.get("aspect_ratio").cloned(),
        upscaler: ini_map.get("upscaler").cloned(),
        preset: ini_map.get("preset").cloned(),
        frame_generation: ini_map.get("frame_generation").cloned(),
        frame_generation_multiplier: ini_map.get("frame_generation_multiplier").cloned(),
    };

    let snapshot_saved = db.update_kv::<BloodbornePersistedConfig, bool>(BLOODBORNE_KV_KEY, |cfg| {
        if cfg.preset_snapshot.is_none() {
            cfg.preset_snapshot = Some(snapshot_candidate);
            Ok(true)
        } else {
            Ok(false)
        }
    })?;

    // Field-level update of `settings.json` (preserves 0o600 + all secrets & other fields)
    settings_map.insert("ui_language".into(), Value::String(PRESET_UI_LANGUAGE.into()));
    settings_map.insert("fullscreen".into(), Value::Bool(PRESET_FULLSCREEN));
    settings_map.insert("fps_mode".into(), Value::String(PRESET_FPS_MODE.into()));
    settings_map.insert("fps_limit".into(), Value::from(PRESET_FPS_LIMIT));
    write_settings_json_map(&roots.bb_launcher_settings_path, &settings_map)?;

    // Field-level update of `bbport.ini` (preserves comments & untouched keys, removes stale multiplier)
    let patched_ini = patch_flat_ini(
        &ini_text,
        &[
            ("output_res", Some(PRESET_OUTPUT_RES)),
            ("aspect_ratio", Some(PRESET_ASPECT_RATIO)),
            ("upscaler", Some(PRESET_UPSCALER)),
            ("preset", Some(PRESET_QUALITY_PRESET)),
            ("frame_generation", Some(PRESET_FRAME_GEN)),
            ("frame_generation_multiplier", None),
        ],
    );
    atomic_write_file(
        &roots.bbport_ini_path(),
        patched_ini.as_bytes(),
        FileWriteMode::Default,
    )?;

    Ok(BloodbornePresetApplyResult {
        settings_path: roots.bb_launcher_settings_path.to_string_lossy().into_owned(),
        ini_path: roots.bbport_ini_path().to_string_lossy().into_owned(),
        snapshot_saved,
        changed_count,
        can_revert: true,
        message: "已应用 Steam Deck 掌机均衡预设（FSR 3 / 均衡画质 / 40 FPS / 全屏 / 简体中文，可随时一键还原）".into(),
    })
}

pub fn apply_bloodborne_steamdeck_preset_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
) -> CoreResult<BloodbornePresetApplyResult> {
    apply_bloodborne_steamdeck_preset_with_roots_and_proc(db, roots, None)
}

pub fn apply_bloodborne_steamdeck_preset(db: &Database) -> CoreResult<BloodbornePresetApplyResult> {
    let roots = BloodborneRoots::resolve_system();
    apply_bloodborne_steamdeck_preset_with_roots(db, &roots)
}

/// Revert the 9 whitelisted preset keys in `settings.json` (`0o600`) & `bbport.ini` back to their
/// exact pre-preset snapshot values without touching any secrets or unrelated settings.
/// Refuses to write while `bb-probe` or `bbport_launcher.py` is running.
pub fn revert_bloodborne_preset_with_roots_and_proc(
    db: &Database,
    roots: &BloodborneRoots,
    proc_root: Option<&Path>,
) -> CoreResult<BloodbornePresetApplyResult> {
    ensure_bloodborne_not_running(proc_root, "还原 Steam Deck 预设")?;
    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let Some(snap) = cfg.preset_snapshot else {
        return Err(CoreError::NotFound(
            "没有可还原的预设快照（尚未应用过 Steam Deck 预设或已还原）".into(),
        ));
    };

    let (mut settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    match snap.ui_language {
        Some(v) => {
            settings_map.insert("ui_language".into(), Value::String(v));
        }
        None => {
            settings_map.remove("ui_language");
        }
    }
    match snap.fullscreen {
        Some(v) => {
            settings_map.insert("fullscreen".into(), Value::Bool(v));
        }
        None => {
            settings_map.remove("fullscreen");
        }
    }
    match snap.fps_mode {
        Some(v) => {
            settings_map.insert("fps_mode".into(), Value::String(v));
        }
        None => {
            settings_map.remove("fps_mode");
        }
    }
    match snap.fps_limit {
        Some(v) => {
            settings_map.insert("fps_limit".into(), Value::from(v));
        }
        None => {
            settings_map.remove("fps_limit");
        }
    }
    write_settings_json_map(&roots.bb_launcher_settings_path, &settings_map)?;

    let (ini_text, _) = read_bbport_ini_text(&roots.bbport_ini_path())?;
    let patched_ini = patch_flat_ini(
        &ini_text,
        &[
            ("output_res", snap.output_res.as_deref()),
            ("aspect_ratio", snap.aspect_ratio.as_deref()),
            ("upscaler", snap.upscaler.as_deref()),
            ("preset", snap.preset.as_deref()),
            ("frame_generation", snap.frame_generation.as_deref()),
            (
                "frame_generation_multiplier",
                snap.frame_generation_multiplier.as_deref(),
            ),
        ],
    );
    atomic_write_file(
        &roots.bbport_ini_path(),
        patched_ini.as_bytes(),
        FileWriteMode::Default,
    )?;

    db.update_kv::<BloodbornePersistedConfig, ()>(BLOODBORNE_KV_KEY, |c| {
        c.preset_snapshot = None;
        Ok(())
    })?;

    Ok(BloodbornePresetApplyResult {
        settings_path: roots.bb_launcher_settings_path.to_string_lossy().into_owned(),
        ini_path: roots.bbport_ini_path().to_string_lossy().into_owned(),
        snapshot_saved: false,
        changed_count: 10,
        can_revert: false,
        message: "已将 Steam Deck 预设修改的参数一键还原至应用前状态（账号与敏感配置保持不变）".into(),
    })
}

pub fn revert_bloodborne_preset_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
) -> CoreResult<BloodbornePresetApplyResult> {
    revert_bloodborne_preset_with_roots_and_proc(db, roots, None)
}

pub fn revert_bloodborne_preset(db: &Database) -> CoreResult<BloodbornePresetApplyResult> {
    let roots = BloodborneRoots::resolve_system();
    revert_bloodborne_preset_with_roots(db, &roots)
}

// ==================== Runtime Health Verification, Install, Rollback & Repair ====================

fn metadata_mtime_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file_cache_fingerprint(meta: &std::fs::Metadata) -> (u64, u64, u64) {
    let len = meta.len();
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| {
            d.as_secs()
                .saturating_mul(1_000_000_000)
                .saturating_add(d.subsec_nanos() as u64)
        })
        .unwrap_or(0);
    #[cfg(unix)]
    let ino = {
        use std::os::unix::fs::MetadataExt;
        meta.ino()
    };
    #[cfg(not(unix))]
    let ino = 0u64;
    (len, mtime_nanos, ino)
}

fn cached_file_sha256(
    path: &Path,
    meta: &std::fs::Metadata,
    rt_meta: Option<&BloodborneRuntimeMeta>,
    force_rehash: bool,
) -> CoreResult<String> {
    let mtime_secs = metadata_mtime_secs(meta);
    let len = meta.len();

    if !force_rehash {
        // Fast path 1: persisted mtime+size+sha256 cache inside `runtime-meta.json`
        if let Some(rm) = rt_meta {
            if rm.cached_mtime_secs == Some(mtime_secs) && rm.cached_size_bytes == Some(len) {
                if let Some(ref cached_sha) = rm.cached_verified_sha256 {
                    if cached_sha.len() == 64 {
                        return Ok(cached_sha.clone());
                    }
                }
            }
        }
        // Fast path 2: process-local `(len, mtime_nanos, ino)` cache
        let key = canonical_or_self(path);
        let fp = file_cache_fingerprint(meta);
        if let Some((cl, cm, ci, hex)) = sha256_cache().lock().get(&key) {
            if (*cl, *cm, *ci) == fp {
                return Ok(hex.clone());
            }
        }
    }

    let hex = compute_file_sha256_hex(path)?;
    let key = canonical_or_self(path);
    let fp = file_cache_fingerprint(meta);
    sha256_cache()
        .lock()
        .insert(key, (fp.0, fp.1, fp.2, hex.clone()));
    Ok(hex)
}

fn read_runtime_meta_file(path: &Path) -> Option<BloodborneRuntimeMeta> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 256 * 1024 {
        return None;
    }
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_runtime_meta_file(path: &Path, meta: &BloodborneRuntimeMeta) -> CoreResult<()> {
    let mut json = serde_json::to_string_pretty(meta)?;
    json.push('\n');
    atomic_write_file(path, json.as_bytes(), FileWriteMode::Default)
}

/// Strictly inspect Bloodborne runtime directory health with configurable size bounds for testing.
pub fn check_bloodborne_runtime_health_bounds(
    runtime_dir: &Path,
    min_bytes: u64,
    max_bytes: u64,
    force_rehash: bool,
) -> (String, Option<String>, Option<BloodborneRuntimeMeta>, u64) {
    let appimage_path = runtime_dir.join(BLOODBORNE_APPIMAGE_FILENAME);
    let wrapper_path = runtime_dir.join(BLOODBORNE_WRAPPER_FILENAME);
    let meta_path = runtime_dir.join(BLOODBORNE_RUNTIME_META_FILENAME);

    let meta_exists = std::fs::symlink_metadata(&meta_path).is_ok();
    let parsed_meta = if meta_exists {
        read_runtime_meta_file(&meta_path)
    } else {
        None
    };

    let app_meta = match std::fs::symlink_metadata(&appimage_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return ("not_installed".into(), None, None, 0);
        }
        Err(e) => {
            return (
                "corrupted".into(),
                Some(format!("无法读取 Bloodborne-bbport.AppImage 状态：{}", e)),
                parsed_meta,
                0,
            );
        }
    };

    let size_bytes = app_meta.len();
    if app_meta.file_type().is_symlink() || !app_meta.is_file() {
        return (
            "corrupted".into(),
            Some("Bloodborne-bbport.AppImage 为符号链接或非普通文件，请重新安装运行器".into()),
            parsed_meta,
            size_bytes,
        );
    }

    if let Err(e) = validate_elf64_x86_64_file(&appimage_path, min_bytes, max_bytes) {
        return (
            "corrupted".into(),
            Some(format!("Bloodborne-bbport.AppImage 二进制头校验失败：{}", e)),
            parsed_meta,
            size_bytes,
        );
    }

    // Fail closed: an existing AppImage MUST have a valid `runtime-meta.json` with a 64-hex SHA-256
    // integrity record; never report `"ready"` for an unverified or tampered binary.
    let Some(ref rt_meta) = parsed_meta else {
        return (
            "corrupted".into(),
            Some("缺少有效的 runtime-meta.json 或 SHA-256 完整性校验记录，请重新安装或回滚".into()),
            None,
            size_bytes,
        );
    };
    if rt_meta.sha256.trim().len() != 64 {
        return (
            "corrupted".into(),
            Some("缺少有效的 runtime-meta.json 或 SHA-256 完整性校验记录，请重新安装或回滚".into()),
            parsed_meta,
            size_bytes,
        );
    }
    match cached_file_sha256(&appimage_path, &app_meta, Some(rt_meta), force_rehash) {
        Ok(actual_sha) => {
            if !ct_eq_sha256(&actual_sha, &rt_meta.sha256) {
                return (
                    "corrupted".into(),
                    Some(format!(
                        "Bloodborne-bbport.AppImage SHA-256 校验不匹配（实际 {}…，预期 {}…），请重新安装或回滚",
                        &actual_sha[..16.min(actual_sha.len())],
                        &rt_meta.sha256[..16.min(rt_meta.sha256.len())]
                    )),
                    parsed_meta,
                    size_bytes,
                );
            }
        }
        Err(e) => {
            return (
                "corrupted".into(),
                Some(format!("校验 Bloodborne-bbport.AppImage SHA-256 失败：{}", e)),
                parsed_meta,
                size_bytes,
            );
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (app_meta.permissions().mode() & 0o100) == 0 {
            return (
                "missing_exec_perm".into(),
                Some("Bloodborne-bbport.AppImage 缺少可执行权限 (u+x)，请点击「修复运行权限」".into()),
                parsed_meta,
                size_bytes,
            );
        }
    }

    let wrapper_ok = match std::fs::symlink_metadata(&wrapper_path) {
        Ok(wm) if !wm.file_type().is_symlink() && wm.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                (wm.permissions().mode() & 0o100) != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        _ => false,
    };

    if !wrapper_ok {
        return (
            "missing_wrapper".into(),
            Some("启动脚本 launch-bloodborne.sh 缺失或缺少可执行权限，点击「修复运行权限」可自动重建".into()),
            parsed_meta,
            size_bytes,
        );
    }

    ("ready".into(), None, parsed_meta, size_bytes)
}

pub fn check_bloodborne_runtime_health(
    runtime_dir: &Path,
) -> (String, Option<String>, Option<BloodborneRuntimeMeta>, u64) {
    check_bloodborne_runtime_health_bounds(
        runtime_dir,
        MIN_BLOODBORNE_APPIMAGE_BYTES,
        MAX_BLOODBORNE_APPIMAGE_BYTES,
        false,
    )
}

fn check_rollback_candidate_bounds(
    runtime_dir: &Path,
    min_bytes: u64,
    max_bytes: u64,
    verify_sha256: bool,
) -> Option<BloodborneRuntimeMeta> {
    let prev_app = runtime_dir.join(BLOODBORNE_PREVIOUS_APPIMAGE_FILENAME);
    let prev_meta_path = runtime_dir.join(BLOODBORNE_PREVIOUS_META_FILENAME);

    let prev_meta = read_runtime_meta_file(&prev_meta_path)?;
    if prev_meta.sha256.trim().len() != 64 || prev_meta.build_version.trim().is_empty() {
        return None;
    }
    if validate_elf64_x86_64_file(&prev_app, min_bytes, max_bytes).is_err() {
        return None;
    }
    if verify_sha256 {
        let actual = compute_file_sha256_hex(&prev_app).ok()?;
        if !ct_eq_sha256(&actual, &prev_meta.sha256) {
            return None;
        }
    }
    Some(prev_meta)
}

fn write_staged_tmp_file(path: &Path, bytes: &[u8], mode: FileWriteMode) -> CoreResult<()> {
    ensure_not_symlink(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let perm_bits = match mode {
            FileWriteMode::Secret0600 => 0o600,
            FileWriteMode::Executable => 0o755,
            FileWriteMode::Default => 0o644,
        };
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(perm_bits)
            .open(path)?;
        f.set_permissions(std::fs::Permissions::from_mode(perm_bits))?;
        f.write_all(bytes)?;
        f.flush()?;
        let _ = f.sync_all();
    }
    #[cfg(not(unix))]
    {
        let _ = mode;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        f.write_all(bytes)?;
        f.flush()?;
        let _ = f.sync_all();
    }
    Ok(())
}

/// Internal transactional runtime commit with optional deterministic failure-injection hook
/// (`fail_stage`: `"after_rotate"` | `"before_meta"` | `"before_wrapper"`) for rollback testing.
#[allow(clippy::too_many_arguments)]
fn commit_verified_bloodborne_runtime_with_hook(
    db: &Database,
    roots: &BloodborneRoots,
    staged_new_appimage: &Path,
    manifest: &SignedRuntimeManifest,
    source: &str,
    min_bytes: u64,
    max_bytes: u64,
    fail_stage: Option<&str>,
) -> CoreResult<(BloodborneRuntimeMeta, Option<String>)> {
    let runtime_dir = roots.runtime_dir();
    std::fs::create_dir_all(&runtime_dir)?;

    // 1. Re-verify ELF64 x86_64 + size + full constant-time SHA-256 on the staged candidate
    let staged_size = validate_elf64_x86_64_file(staged_new_appimage, min_bytes, max_bytes)?;
    if staged_size != manifest.size {
        return Err(CoreError::SecurityViolation(format!(
            "待安装运行器体积 ({}) 与签名清单声明 ({}) 不一致",
            staged_size, manifest.size
        )));
    }
    let actual_sha = compute_file_sha256_hex(staged_new_appimage)?;
    if !ct_eq_sha256(&actual_sha, &manifest.sha256) {
        return Err(CoreError::SecurityViolation(
            "待安装运行器全量 SHA-256 与签名清单不一致，已中止替换".into(),
        ));
    }

    let active_app = roots.appimage_path();
    let prev_app = roots.previous_appimage_path();
    let active_meta_path = roots.runtime_meta_path();
    let prev_meta_path = roots.previous_meta_path();
    let wrapper_path = roots.wrapper_path();

    ensure_not_symlink(&active_app)?;
    ensure_not_symlink(&prev_app)?;
    ensure_not_symlink(&active_meta_path)?;
    ensure_not_symlink(&prev_meta_path)?;
    ensure_not_symlink(&wrapper_path)?;

    // 2. Inspect existing active runtime health with `force_rehash = true` so we NEVER trust
    //    stale caches when deciding whether to short-circuit or rotate to `.previous`.
    let (active_health, _, active_meta_opt, _) =
        check_bloodborne_runtime_health_bounds(&runtime_dir, min_bytes, max_bytes, true);
    let active_binary_healthy = matches!(
        active_health.as_str(),
        "ready" | "missing_exec_perm" | "missing_wrapper"
    );
    let same_version_and_sha = active_binary_healthy
        && active_meta_opt.as_ref().is_some_and(|m| {
            m.build_version == manifest.build_version && ct_eq_sha256(&m.sha256, &manifest.sha256)
        });

    // Case A: Same version, same SHA-256, active binary healthy -> DO NOT touch `.previous` rollback!
    if same_version_and_sha {
        let _ = std::fs::remove_file(staged_new_appimage);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&active_app, std::fs::Permissions::from_mode(0o755))?;
        }
        let active_fs_meta = std::fs::symlink_metadata(&active_app)?;
        let mut refreshed = active_meta_opt.unwrap_or_default();
        refreshed.release_sequence = refreshed.release_sequence.max(manifest.release_sequence);
        refreshed.source = source.to_string();
        refreshed.cached_mtime_secs = Some(metadata_mtime_secs(&active_fs_meta));
        refreshed.cached_size_bytes = Some(staged_size);
        refreshed.cached_verified_sha256 = Some(actual_sha);
        write_runtime_meta_file(&active_meta_path, &refreshed)?;
        let use_extract = db.update_kv::<BloodbornePersistedConfig, bool>(BLOODBORNE_KV_KEY, |cfg| {
            cfg.max_seen_release_sequence = cfg.max_seen_release_sequence.max(manifest.release_sequence);
            cfg.skipped_build_version = None;
            Ok(cfg.use_extract_and_run)
        })?;
        write_bloodborne_wrapper_script(&runtime_dir, use_extract)?;
        invalidate_sha256_cache(&active_app);
        return Ok((refreshed, None));
    }

    // Only rotate current active -> `.previous` when:
    //  - current active exists AND is binary-healthy (ELF64 + valid meta + matching SHA-256)
    //  - AND it is a genuinely different version or SHA from the incoming build.
    // If current active is corrupted (same OR different version), NEVER overwrite an existing
    // healthy `.previous` rollback version with the corrupted binary!
    let should_rotate_to_previous = active_app.is_file()
        && active_binary_healthy
        && active_meta_opt.as_ref().is_some_and(|m| {
            m.build_version != manifest.build_version || !ct_eq_sha256(&m.sha256, &manifest.sha256)
        });

    // 3. Pre-upgrade save backup (P1-2: fail-closed on ALL real errors; ONLY skip when genuinely no saves exist)
    let pre_upgrade_backup_path = if active_app.is_file() {
        match backup_bloodborne_saves_if_present_for_upgrade(roots, "pre-upgrade", false)? {
            PreUpgradeSaveBackupOutcome::Created(backup_res) => Some(backup_res.backup_path),
            PreUpgradeSaveBackupOutcome::NoSavesPresent => None,
        }
    } else {
        None
    };

    // 4. Prepare staged auxiliary files BEFORE mutating any live runtime file
    let persisted_before = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let use_extract = persisted_before.use_extract_and_run;
    let wrapper_bytes = build_bloodborne_wrapper_script(use_extract).into_bytes();

    let prev_meta_bytes: Option<Vec<u8>> = if should_rotate_to_previous {
        let mut old_m = active_meta_opt.ok_or_else(|| {
            CoreError::CommandFailed("缺少当前运行器元数据，无法保留上一回滚版本".into())
        })?;
        old_m.cached_mtime_secs = None;
        old_m.cached_size_bytes = None;
        old_m.cached_verified_sha256 = None;
        let mut s = serde_json::to_string_pretty(&old_m)?;
        s.push('\n');
        Some(s.into_bytes())
    } else {
        None
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged_new_appimage, std::fs::Permissions::from_mode(0o755))?;
    }

    let tx = uuid::Uuid::new_v4().simple().to_string();
    let staged_wrapper_tmp = runtime_dir.join(format!(".tx-{}.new-launch.sh", tx));
    let staged_new_meta_tmp = runtime_dir.join(format!(".tx-{}.new-runtime-meta.json", tx));
    let staged_prev_meta_tmp = runtime_dir.join(format!(".tx-{}.new-prev-meta.json", tx));

    let bak_active_app = runtime_dir.join(format!(".tx-{}.bak-active.AppImage", tx));
    let bak_prev_app = runtime_dir.join(format!(".tx-{}.bak-prev.AppImage", tx));
    let bak_active_meta = runtime_dir.join(format!(".tx-{}.bak-active-meta.json", tx));
    let bak_prev_meta = runtime_dir.join(format!(".tx-{}.bak-prev-meta.json", tx));
    let bak_wrapper = runtime_dir.join(format!(".tx-{}.bak-launch.sh", tx));

    let prep_res: CoreResult<()> = (|| {
        write_staged_tmp_file(&staged_wrapper_tmp, &wrapper_bytes, FileWriteMode::Executable)?;
        if let Some(ref pbytes) = prev_meta_bytes {
            write_staged_tmp_file(&staged_prev_meta_tmp, pbytes, FileWriteMode::Default)?;
        }
        Ok(())
    })();
    if let Err(e) = prep_res {
        let _ = std::fs::remove_file(&staged_wrapper_tmp);
        let _ = std::fs::remove_file(&staged_prev_meta_tmp);
        return Err(e);
    }

    // 5. Transactional swap with deterministic rollback of AppImage, previous AppImage, metadata & wrapper
    let mut backed_up_active_app = false;
    let mut moved_active_to_prev = false;
    let mut backed_up_prev_app = false;
    let mut installed_new_active_app = false;
    let mut backed_up_active_meta = false;
    let mut installed_new_active_meta = false;
    let mut backed_up_prev_meta = false;
    let mut installed_new_prev_meta = false;
    let mut backed_up_wrapper = false;
    let mut installed_new_wrapper = false;

    let tx_res: CoreResult<BloodborneRuntimeMeta> = (|| {
        if active_app.exists() {
            std::fs::rename(&active_app, &bak_active_app)?;
            backed_up_active_app = true;
        }
        if active_meta_path.exists() {
            std::fs::rename(&active_meta_path, &bak_active_meta)?;
            backed_up_active_meta = true;
        }
        if wrapper_path.exists() {
            std::fs::rename(&wrapper_path, &bak_wrapper)?;
            backed_up_wrapper = true;
        }

        if should_rotate_to_previous {
            if prev_app.exists() {
                std::fs::rename(&prev_app, &bak_prev_app)?;
                backed_up_prev_app = true;
            }
            if prev_meta_path.exists() {
                std::fs::rename(&prev_meta_path, &bak_prev_meta)?;
                backed_up_prev_meta = true;
            }
            std::fs::rename(&bak_active_app, &prev_app)?;
            moved_active_to_prev = true;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&prev_app, std::fs::Permissions::from_mode(0o755));
            }
        }

        if fail_stage == Some("after_rotate") {
            return Err(CoreError::CommandFailed(
                "injected transactional failure: after_rotate".into(),
            ));
        }

        std::fs::rename(staged_new_appimage, &active_app)?;
        installed_new_active_app = true;

        let final_fs_meta = std::fs::symlink_metadata(&active_app)?;
        let new_rt_meta = BloodborneRuntimeMeta {
            build_version: manifest.build_version.clone(),
            upstream_tag: manifest.upstream.tag.clone(),
            upstream_commit: manifest.upstream.commit.clone(),
            provider: manifest.provider.clone(),
            source: source.to_string(),
            sha256: actual_sha.clone(),
            size_bytes: staged_size,
            release_sequence: manifest.release_sequence,
            installed_at: Utc::now().to_rfc3339(),
            cached_mtime_secs: Some(metadata_mtime_secs(&final_fs_meta)),
            cached_size_bytes: Some(staged_size),
            cached_verified_sha256: Some(actual_sha),
        };
        let mut meta_json = serde_json::to_string_pretty(&new_rt_meta)?;
        meta_json.push('\n');
        write_staged_tmp_file(&staged_new_meta_tmp, meta_json.as_bytes(), FileWriteMode::Default)?;

        if fail_stage == Some("before_meta") {
            return Err(CoreError::CommandFailed(
                "injected transactional failure: before_meta".into(),
            ));
        }

        std::fs::rename(&staged_new_meta_tmp, &active_meta_path)?;
        installed_new_active_meta = true;

        if should_rotate_to_previous {
            std::fs::rename(&staged_prev_meta_tmp, &prev_meta_path)?;
            installed_new_prev_meta = true;
        }

        if fail_stage == Some("before_wrapper") {
            return Err(CoreError::CommandFailed(
                "injected transactional failure: before_wrapper".into(),
            ));
        }

        std::fs::rename(&staged_wrapper_tmp, &wrapper_path)?;
        installed_new_wrapper = true;

        db.update_kv::<BloodbornePersistedConfig, ()>(BLOODBORNE_KV_KEY, |cfg| {
            cfg.max_seen_release_sequence =
                cfg.max_seen_release_sequence.max(manifest.release_sequence);
            cfg.skipped_build_version = None;
            Ok(())
        })?;

        Ok(new_rt_meta)
    })();

    match tx_res {
        Ok(new_rt_meta) => {
            // Transaction succeeded: remove temporary backup files
            let _ = std::fs::remove_file(&bak_active_app);
            let _ = std::fs::remove_file(&bak_prev_app);
            let _ = std::fs::remove_file(&bak_active_meta);
            let _ = std::fs::remove_file(&bak_prev_meta);
            let _ = std::fs::remove_file(&bak_wrapper);
            let _ = std::fs::remove_file(&staged_new_meta_tmp);
            let _ = std::fs::remove_file(&staged_prev_meta_tmp);
            let _ = std::fs::remove_file(&staged_wrapper_tmp);
            invalidate_sha256_cache(&active_app);
            invalidate_sha256_cache(&prev_app);
            Ok((new_rt_meta, pre_upgrade_backup_path))
        }
        Err(err) => {
            // Roll back EVERY mutated file in exact reverse order so prior runtime stays 100% intact!
            if installed_new_wrapper {
                let _ = std::fs::remove_file(&wrapper_path);
            }
            if backed_up_wrapper && bak_wrapper.exists() {
                let _ = std::fs::rename(&bak_wrapper, &wrapper_path);
            }

            if installed_new_prev_meta {
                let _ = std::fs::remove_file(&prev_meta_path);
            }
            if backed_up_prev_meta && bak_prev_meta.exists() {
                let _ = std::fs::rename(&bak_prev_meta, &prev_meta_path);
            }

            if installed_new_active_meta {
                let _ = std::fs::remove_file(&active_meta_path);
            }
            if backed_up_active_meta && bak_active_meta.exists() {
                let _ = std::fs::rename(&bak_active_meta, &active_meta_path);
            }

            if installed_new_active_app {
                // Move incoming binary back to staged path (or remove) so active slot can be restored
                if std::fs::rename(&active_app, staged_new_appimage).is_err() {
                    let _ = std::fs::remove_file(&active_app);
                }
            }
            if moved_active_to_prev && prev_app.exists() {
                let _ = std::fs::rename(&prev_app, &active_app);
            } else if backed_up_active_app && bak_active_app.exists() {
                let _ = std::fs::rename(&bak_active_app, &active_app);
            }
            if backed_up_prev_app && bak_prev_app.exists() {
                let _ = std::fs::rename(&bak_prev_app, &prev_app);
            }

            let _ = std::fs::remove_file(&staged_new_meta_tmp);
            let _ = std::fs::remove_file(&staged_prev_meta_tmp);
            let _ = std::fs::remove_file(&staged_wrapper_tmp);
            let _ = std::fs::remove_file(&bak_active_app);
            let _ = std::fs::remove_file(&bak_prev_app);
            let _ = std::fs::remove_file(&bak_active_meta);
            let _ = std::fs::remove_file(&bak_prev_meta);
            let _ = std::fs::remove_file(&bak_wrapper);
            invalidate_sha256_cache(&active_app);
            invalidate_sha256_cache(&prev_app);
            Err(err)
        }
    }
}

/// Atomically commit a newly downloaded & verified Bloodborne AppImage into `<runtime_dir>`,
/// creating a fail-closed `pre-upgrade` save backup if saves exist, preserving any healthy
/// `.previous` rollback binary on reinstall/repair, regenerating the wrapper, rolling back all
/// files cleanly on mid-swap failure, and advancing `max_seen_release_sequence` monotonically.
#[allow(clippy::too_many_arguments)]
pub fn commit_verified_bloodborne_runtime_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
    staged_new_appimage: &Path,
    manifest: &SignedRuntimeManifest,
    source: &str,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<(BloodborneRuntimeMeta, Option<String>)> {
    commit_verified_bloodborne_runtime_with_hook(
        db,
        roots,
        staged_new_appimage,
        manifest,
        source,
        min_bytes,
        max_bytes,
        None,
    )
}

/// Start a background Ed25519-verified Bloodborne runtime install/upgrade task.
/// Returns the live progress snapshot immediately so UI tabs can switch freely and poll progress.
pub fn start_bloodborne_runtime_install(db: Arc<Database>) -> CoreResult<BloodborneInstallProgress> {
    // If an install is already running, return live state immediately (idempotent).
    {
        let cur = install_progress_lock().lock();
        if cur.active {
            return Ok(cur.clone());
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = db;
        Err(CoreError::UnsupportedPlatform(
            "下载并安装《血源诅咒》Linux 运行器仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }

    #[cfg(target_os = "linux")]
    {
        let (game_running, launcher_running) = detect_bloodborne_running_processes();
        if game_running || launcher_running {
            return Err(CoreError::InvalidInput(
                "检测到《血源诅咒》或启动器正在运行，请先完全退出后再安装或更新运行器".into(),
            ));
        }

        let initial = BloodborneInstallProgress {
            active: true,
            stage: "fetching_manifest".into(),
            source: String::new(),
            build_version: None,
            current_chunk: 0,
            total_chunks: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: "正在获取并执行 Ed25519 签名校验（GitCode 国内镜像优先）…".into(),
            error: None,
            pre_upgrade_backup_path: None,
        };
        {
            let mut p = install_progress_lock().lock();
            if p.active {
                return Ok(p.clone());
            }
            install_cancel_flag().store(false, Ordering::Release);
            *p = initial.clone();
        }

        let cancel_flag = Arc::clone(install_cancel_flag());
        if let Err(e) = std::thread::Builder::new()
            .name("lindeck-bb-install".into())
            .spawn(move || {
                let mut guard = InstallActiveGuard::new();
                let roots = BloodborneRoots::resolve_system();

                let run_res: CoreResult<(BloodborneRuntimeMeta, Option<String>, bool)> = (|| {
                    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
                    let fetched = fetch_verified_signed_manifest_dual_source(
                        BLOODBORNE_MIRROR_GITCODE_REPO,
                        BLOODBORNE_MIRROR_GITHUB_REPO,
                        BLOODBORNE_RUNTIME_TAG,
                        BLOODBORNE_MANIFEST_FILE,
                        BLOODBORNE_RUNTIME_ID,
                        BLOODBORNE_PROVIDER,
                        cfg.max_seen_release_sequence,
                    )?;

                    // Refresh remote cache with verified manifest
                    *remote_check_cache().lock() = Some(CachedRemoteCheck {
                        manifest: Some(fetched.manifest.clone()),
                        error: None,
                    });

                    // P1-3: If the exact same version + SHA-256 is already installed & healthy on disk,
                    // short-circuit immediately without downloading or touching the `.previous` rollback copy!
                    let runtime_dir = roots.runtime_dir();
                    let (cur_health, _, cur_meta_opt, _) = check_bloodborne_runtime_health_bounds(
                        &runtime_dir,
                        MIN_BLOODBORNE_APPIMAGE_BYTES,
                        MAX_BLOODBORNE_APPIMAGE_BYTES,
                        true,
                    );
                    if cur_health == "ready" {
                        if let Some(mut cur_meta) = cur_meta_opt {
                            if cur_meta.build_version == fetched.manifest.build_version
                                && ct_eq_sha256(&cur_meta.sha256, &fetched.manifest.sha256)
                            {
                                cur_meta.release_sequence =
                                    cur_meta.release_sequence.max(fetched.manifest.release_sequence);
                                let _ = write_runtime_meta_file(&roots.runtime_meta_path(), &cur_meta);
                                db.update_kv::<BloodbornePersistedConfig, ()>(
                                    BLOODBORNE_KV_KEY,
                                    |c| {
                                        c.max_seen_release_sequence = c
                                            .max_seen_release_sequence
                                            .max(fetched.manifest.release_sequence);
                                        c.skipped_build_version = None;
                                        Ok(())
                                    },
                                )?;
                                return Ok((cur_meta, None, true));
                            }
                        }
                    }

                    // Re-check running processes right before download
                    let (gr, lr) = detect_bloodborne_running_processes();
                    if gr || lr {
                        return Err(CoreError::InvalidInput(
                            "检测到《血源诅咒》或启动器正在运行，请先完全退出后再安装或更新运行器".into(),
                        ));
                    }

                    // Validate size bounds & free disk space (`manifest.size + 64 MiB`)
                    if fetched.manifest.size < MIN_BLOODBORNE_APPIMAGE_BYTES
                        || fetched.manifest.size > MAX_BLOODBORNE_APPIMAGE_BYTES
                    {
                        return Err(CoreError::SecurityViolation(format!(
                            "签名清单声明运行器体积异常（{} 字节）",
                            fetched.manifest.size
                        )));
                    }

                    std::fs::create_dir_all(&runtime_dir)?;
                    let (_total, free) = statvfs_nearest_existing_bytes(&runtime_dir);
                    check_disk_headroom(free, fetched.manifest.size, "安装运行器")?;

                    let staged_target = runtime_dir.join("Bloodborne-bbport.incoming.AppImage");
                    ensure_not_symlink(&staged_target)?;
                    let _ = std::fs::remove_file(&staged_target);

                    {
                        let mut p = install_progress_lock().lock();
                        p.stage = "downloading".into();
                        p.source = fetched.source.clone();
                        p.build_version = Some(fetched.manifest.build_version.clone());
                        p.total_chunks = fetched.manifest.chunks.len();
                        p.total_bytes = fetched.manifest.size;
                        p.message = format!(
                            "验签通过（{}），开始分片下载 {}…",
                            fetched.source, fetched.manifest.build_version
                        );
                    }

                    let dl = download_chunked_runtime_single_part(
                        &fetched.manifest,
                        &fetched.source,
                        BLOODBORNE_MIRROR_GITCODE_REPO,
                        BLOODBORNE_MIRROR_GITHUB_REPO,
                        BLOODBORNE_RUNTIME_TAG,
                        &staged_target,
                        true,
                        true,
                        &cancel_flag,
                        |prog| {
                            let mut p = install_progress_lock().lock();
                            p.stage = prog.stage;
                            p.source = prog.source;
                            p.current_chunk = prog.current_chunk;
                            p.total_chunks = prog.total_chunks;
                            p.downloaded_bytes = prog.downloaded_bytes;
                            p.total_bytes = prog.total_bytes;
                            p.percent = if prog.total_bytes > 0 {
                                ((prog.downloaded_bytes as f64 / prog.total_bytes as f64) * 100.0)
                                    .clamp(0.0, 100.0)
                            } else {
                                0.0
                            };
                            p.message = prog.message;
                        },
                    )?;

                    // Re-check running processes right before atomic swap
                    let (gr2, lr2) = detect_bloodborne_running_processes();
                    if gr2 || lr2 {
                        let _ = std::fs::remove_file(&staged_target);
                        return Err(CoreError::InvalidInput(
                            "安装替换前检测到《血源诅咒》或启动器启动，已中止替换以保护运行中进程".into(),
                        ));
                    }

                    {
                        let mut p = install_progress_lock().lock();
                        p.stage = "rotating".into();
                        p.percent = 99.0;
                        p.message = "正在备份存档、保留上一版本并原子写入新运行器…".into();
                    }

                    let (meta, pre_backup) = commit_verified_bloodborne_runtime_with_roots(
                        &db,
                        &roots,
                        &staged_target,
                        &fetched.manifest,
                        &dl.source,
                        MIN_BLOODBORNE_APPIMAGE_BYTES,
                        MAX_BLOODBORNE_APPIMAGE_BYTES,
                    )?;
                    Ok((meta, pre_backup, false))
                })();

                match run_res {
                    Ok((meta, pre_backup, already_installed)) => {
                        let _ = db.record_audit(
                            "games",
                            if already_installed {
                                "bloodborne_runtime_verify"
                            } else {
                                "bloodborne_runtime_install"
                            },
                            &meta.build_version,
                            &format!(
                                "source={} seq={} sha256={} bytes={} pre_backup={} already_installed={}",
                                meta.source,
                                meta.release_sequence,
                                meta.sha256,
                                meta.size_bytes,
                                pre_backup.as_deref().unwrap_or("none"),
                                already_installed
                            ),
                            0,
                            "ok",
                        );
                        let mut p = install_progress_lock().lock();
                        p.active = false;
                        p.stage = "done".into();
                        p.build_version = Some(meta.build_version.clone());
                        p.downloaded_bytes = meta.size_bytes;
                        p.total_bytes = meta.size_bytes;
                        p.percent = 100.0;
                        p.pre_upgrade_backup_path = pre_backup;
                        p.error = None;
                        p.message = if already_installed {
                            format!(
                                "当前已安装最新版本 {} 且全量 SHA-256 校验完整，无需重复安装（上一可用回滚版本保持不变）",
                                meta.build_version
                            )
                        } else {
                            format!(
                                "已成功安装《血源诅咒》运行器 {}（已通过 Ed25519 签名与全量 SHA-256 校验）",
                                meta.build_version
                            )
                        };
                        guard.mark_finished();
                    }
                    Err(e) => {
                        let cancelled = cancel_flag.load(Ordering::Acquire);
                        let err_str = e.to_string();
                        let _ = db.record_audit(
                            "games",
                            if cancelled {
                                "bloodborne_runtime_install_cancel"
                            } else {
                                "bloodborne_runtime_install"
                            },
                            "Bloodborne-bbport.AppImage",
                            &err_str,
                            0,
                            if cancelled { "cancelled" } else { "error" },
                        );
                        let mut p = install_progress_lock().lock();
                        p.active = false;
                        p.stage = if cancelled {
                            "cancelled".into()
                        } else {
                            "error".into()
                        };
                        p.error = Some(err_str.clone());
                        p.message = err_str;
                        guard.mark_finished();
                    }
                }
            })
        {
            let mut p = install_progress_lock().lock();
            p.active = false;
            p.stage = "error".into();
            let err_msg = format!("启动后台安装线程失败：{}", e);
            p.error = Some(err_msg.clone());
            p.message = err_msg.clone();
            return Err(CoreError::CommandFailed(err_msg));
        }

        Ok(initial)
    }
}

/// Offline 1-click rollback swapping `Bloodborne-bbport.previous.AppImage` <-> active AppImage.
/// NEVER touches saves and NEVER lowers `max_seen_release_sequence`!
pub fn rollback_bloodborne_runtime_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
    proc_root: Option<&Path>,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<BloodborneRollbackResult> {
    if install_progress_lock().lock().active {
        return Err(CoreError::InvalidInput(
            "当前正在下载或安装《血源诅咒》运行器，请等待完成或取消后再执行离线回滚".into(),
        ));
    }

    let (gr, lr) = match proc_root {
        Some(pr) => detect_bloodborne_running_processes_in_proc(pr),
        None => detect_bloodborne_running_processes(),
    };
    if gr || lr {
        return Err(CoreError::InvalidInput(
            "检测到《血源诅咒》或启动器正在运行，请先完全退出后再执行离线回滚".into(),
        ));
    }

    let runtime_dir = roots.runtime_dir();
    let active_app = roots.appimage_path();
    let prev_app = roots.previous_appimage_path();
    let active_meta_path = roots.runtime_meta_path();
    let prev_meta_path = roots.previous_meta_path();

    ensure_not_symlink(&active_app)?;
    ensure_not_symlink(&prev_app)?;
    ensure_not_symlink(&active_meta_path)?;
    ensure_not_symlink(&prev_meta_path)?;

    let mut prev_meta = read_runtime_meta_file(&prev_meta_path).ok_or_else(|| {
        CoreError::NotFound(
            "未找到可用的上一版本元数据 (previous-meta.json)，无法执行离线回滚".into(),
        )
    })?;
    if prev_meta.sha256.trim().len() != 64 {
        return Err(CoreError::SecurityViolation(
            "上一版本元数据缺少有效的 SHA-256 校验值，已拒绝回滚".into(),
        ));
    }

    // Verify previous AppImage integrity (ELF64 x86_64 + exact SHA-256) BEFORE swapping!
    let prev_size = validate_elf64_x86_64_file(&prev_app, min_bytes, max_bytes)?;
    let prev_actual_sha = compute_file_sha256_hex(&prev_app)?;
    if !ct_eq_sha256(&prev_actual_sha, &prev_meta.sha256) {
        return Err(CoreError::SecurityViolation(
            "上一版本备份文件 Bloodborne-bbport.previous.AppImage SHA-256 校验失败，已拒绝回滚".into(),
        ));
    }

    let old_active_meta = read_runtime_meta_file(&active_meta_path);

    // Atomic swap: active -> tmp, previous -> active, tmp -> previous
    let swap_tmp = runtime_dir.join(format!(".swap-{}.AppImage", uuid::Uuid::new_v4()));
    let active_existed = active_app.is_file();
    if active_existed {
        std::fs::rename(&active_app, &swap_tmp)?;
    }
    if let Err(e) = std::fs::rename(&prev_app, &active_app) {
        if active_existed {
            let _ = std::fs::rename(&swap_tmp, &active_app);
        }
        return Err(CoreError::Io(e));
    }
    if active_existed {
        if let Err(e) = std::fs::rename(&swap_tmp, &prev_app) {
            // Roll back swap cleanly if restoring previous fails
            let _ = std::fs::rename(&active_app, &prev_app);
            let _ = std::fs::rename(&swap_tmp, &active_app);
            return Err(CoreError::Io(e));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&active_app, std::fs::Permissions::from_mode(0o755))?;
        if prev_app.is_file() {
            let _ = std::fs::set_permissions(&prev_app, std::fs::Permissions::from_mode(0o755));
        }
    }

    let active_fs_meta = std::fs::symlink_metadata(&active_app)?;
    prev_meta.cached_mtime_secs = Some(metadata_mtime_secs(&active_fs_meta));
    prev_meta.cached_size_bytes = Some(prev_size);
    prev_meta.cached_verified_sha256 = Some(prev_actual_sha);
    write_runtime_meta_file(&active_meta_path, &prev_meta)?;

    let swapped_prev_version = if let Some(mut om) = old_active_meta {
        om.cached_mtime_secs = None;
        om.cached_size_bytes = None;
        om.cached_verified_sha256 = None;
        write_runtime_meta_file(&prev_meta_path, &om)?;
        Some(om.build_version)
    } else {
        let _ = std::fs::remove_file(&prev_meta_path);
        None
    };

    // Read persisted config WITHOUT lowering `max_seen_release_sequence`!
    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    write_bloodborne_wrapper_script(&runtime_dir, cfg.use_extract_and_run)?;
    invalidate_sha256_cache(&active_app);
    invalidate_sha256_cache(&prev_app);

    Ok(BloodborneRollbackResult {
        active_version: prev_meta.build_version.clone(),
        previous_version: swapped_prev_version,
        release_sequence: prev_meta.release_sequence,
        max_seen_release_sequence: cfg.max_seen_release_sequence,
        message: format!(
            "已离线回滚至《血源诅咒》运行器版本 {}（存档与防降级安全基线均已完整保留）",
            prev_meta.build_version
        ),
    })
}

pub fn rollback_bloodborne_runtime(db: &Database) -> CoreResult<BloodborneRollbackResult> {
    let roots = BloodborneRoots::resolve_system();
    rollback_bloodborne_runtime_with_roots(
        db,
        &roots,
        None,
        MIN_BLOODBORNE_APPIMAGE_BYTES,
        MAX_BLOODBORNE_APPIMAGE_BYTES,
    )
}

/// Repair `0755` permissions on active AppImage, rebuild `launch-bloodborne.sh` (updating
/// `use_extract_and_run` if supplied), invalidate SHA-256 cache, and re-verify `health == "ready"`.
pub fn repair_bloodborne_runtime_permissions_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
    use_extract_and_run: Option<bool>,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<BloodborneRepairResult> {
    if install_progress_lock().lock().active {
        return Err(CoreError::InvalidInput(
            "当前正在下载或安装《血源诅咒》运行器，请等待完成或取消后再修复运行权限".into(),
        ));
    }

    let final_extract_and_run =
        db.update_kv::<BloodbornePersistedConfig, bool>(BLOODBORNE_KV_KEY, |cfg| {
            if let Some(val) = use_extract_and_run {
                cfg.use_extract_and_run = val;
            }
            Ok(cfg.use_extract_and_run)
        })?;

    let runtime_dir = roots.runtime_dir();
    let active_app = roots.appimage_path();
    let active_meta_path = roots.runtime_meta_path();
    invalidate_sha256_cache(&active_app);

    let (health, detail, parsed_meta, size_bytes) =
        check_bloodborne_runtime_health_bounds(&runtime_dir, min_bytes, max_bytes, true);
    match health.as_str() {
        "not_installed" => {
            return Err(CoreError::NotFound(
                "尚未安装《血源诅咒》运行器，请先一键下载安装".into(),
            ));
        }
        "corrupted" => {
            return Err(CoreError::SecurityViolation(format!(
                "运行器文件已损坏，仅修复权限无法恢复，请重新安装或使用离线回滚（{}）",
                detail.unwrap_or_else(|| "SHA-256 或 ELF64 校验失败".into())
            )));
        }
        _ => {}
    }

    ensure_not_symlink(&active_app)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&active_app, std::fs::Permissions::from_mode(0o755))?;
    }
    let wrapper_path = write_bloodborne_wrapper_script(&runtime_dir, final_extract_and_run)?;

    // Refresh persisted verified cache fields in `runtime-meta.json`
    if let Some(mut rt_meta) = parsed_meta {
        if let Ok(fs_meta) = std::fs::symlink_metadata(&active_app) {
            if let Ok(fresh_sha) = compute_file_sha256_hex(&active_app) {
                rt_meta.cached_mtime_secs = Some(metadata_mtime_secs(&fs_meta));
                rt_meta.cached_size_bytes = Some(size_bytes);
                rt_meta.cached_verified_sha256 = Some(fresh_sha);
                let _ = write_runtime_meta_file(&active_meta_path, &rt_meta);
            }
        }
    }

    let (post_health, post_detail, _, _) =
        check_bloodborne_runtime_health_bounds(&runtime_dir, min_bytes, max_bytes, false);
    if post_health != "ready" {
        return Err(CoreError::CommandFailed(format!(
            "权限修复后校验仍未就绪（{}）：{}",
            post_health,
            post_detail.unwrap_or_default()
        )));
    }

    let fuse_note = if final_extract_and_run {
        "（已开启 FUSE 免挂载兜底 APPIMAGE_EXTRACT_AND_RUN=1）"
    } else {
        ""
    };
    Ok(BloodborneRepairResult {
        runtime_health: post_health,
        use_extract_and_run: final_extract_and_run,
        wrapper_path: wrapper_path.to_string_lossy().into_owned(),
        message: format!(
            "已修复运行器执行权限 (0755)、重建启动脚本并通过全量 SHA-256 校验{}",
            fuse_note
        ),
    })
}

pub fn repair_bloodborne_runtime_permissions(
    db: &Database,
    use_extract_and_run: Option<bool>,
) -> CoreResult<BloodborneRepairResult> {
    let roots = BloodborneRoots::resolve_system();
    repair_bloodborne_runtime_permissions_with_roots(
        db,
        &roots,
        use_extract_and_run,
        MIN_BLOODBORNE_APPIMAGE_BYTES,
        MAX_BLOODBORNE_APPIMAGE_BYTES,
    )
}

/// Persist or clear the skipped remote Bloodborne runtime version.
pub fn skip_bloodborne_remote_version(
    db: &Database,
    version: Option<String>,
) -> CoreResult<Option<String>> {
    let cleaned = version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    db.update_kv::<BloodbornePersistedConfig, Option<String>>(BLOODBORNE_KV_KEY, |cfg| {
        cfg.skipped_build_version = cleaned.clone();
        Ok(cfg.skipped_build_version.clone())
    })
}

// ==================== Layer-2 Launch Error Diagnostics & Desktop Launch ====================

fn sanitize_snippet(raw: &str, max_chars: usize) -> String {
    let collapsed: String = raw
        .chars()
        .map(|c| {
            if c == '\r' || c == '\n' || c == '\t' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let compact = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(max_chars).collect()
}

fn contains_ascii_word(haystack_lower: &str, word_lower: &str) -> bool {
    if word_lower.is_empty() {
        return false;
    }
    let bytes = haystack_lower.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = haystack_lower[start..].find(word_lower) {
        let idx = start + rel;
        let end = idx + word_lower.len();
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Match known Bloodborne launch/runtime failure signatures in text (used by both 2-second stderr
/// classifier and recent log reader). Returns `Some(chinese_diagnosis)` only when a concrete
/// failure pattern matches (avoiding false positives on normal info lines such as `"balanced"`,
/// `"Loaded libc.prx"`, or `"loading shader.dcx"`).
pub fn diagnose_bloodborne_log_text(raw_text: &str) -> Option<String> {
    let lower = raw_text.to_ascii_lowercase();

    // 1. Legacy 60 FPS hardcoded eboot patch (avoid matching "balanced" via substring "lance")
    let has_60fps_patch = lower.contains("bbc91f4d")
        || lower.contains("60 fps patch")
        || lower.contains("60fps patch")
        || lower.contains("lance mcdonald")
        || lower.contains("lance's 60")
        || lower.contains("lance 60")
        || lower.lines().any(|line| {
            (contains_ascii_word(line, "lance")
                && (line.contains("patch")
                    || line.contains("eboot")
                    || line.contains("60fps")
                    || line.contains("60 fps")
                    || line.contains("gesture")))
                || (line.contains("patched eboot")
                    && (line.contains("60") || line.contains("gesture")))
        });
    if has_60fps_patch {
        return Some(
            "检测到 eboot.bin 包含旧版 60 FPS 硬改补丁（打开手势菜单会崩溃），请更换干净的原版 v1.09 游戏文件，运行器已内置高帧率".into(),
        );
    }

    // 2. Missing / broken PS4 PRX modules (require concrete failure indicator on the same line)
    const PRX_ERR_TOKENS: &[&str] = &[
        "missing",
        "not found",
        "no such file",
        "cannot open",
        "can't open",
        "failed",
        "error",
        "fatal",
        "could not",
        "unable to",
        "required",
        "corrupt",
        "invalid",
        "absent",
    ];
    let has_prx_failure = lower.lines().any(|line| {
        (line.contains("libc.prx") || line.contains("libscefios2.prx"))
            && PRX_ERR_TOKENS.iter().any(|tok| line.contains(tok))
    });
    if has_prx_failure {
        return Some(
            "缺少 sce_module/libc.prx 或 libSceFios2.prx，请确认完整解包了游戏目录".into(),
        );
    }

    // 3. Corrupted `.dcx` shader archive (require LibOrbisPkg or concrete decompression/corruption failure)
    const DCX_ERR_TOKENS: &[&str] = &[
        "corrupt",
        "invalid",
        "failed",
        "error",
        "fatal",
        "decompress",
        "zlib",
        "checksum",
        "crc",
        "truncated",
        "bad magic",
        "malformed",
        "unexpected eof",
        "cannot read",
        "damaged",
    ];
    let has_dcx_failure = lower.contains("liborbispkg")
        || lower.lines().any(|line| {
            (line.contains(".dcx") || contains_ascii_word(line, "dcx"))
                && DCX_ERR_TOKENS.iter().any(|tok| line.contains(tok))
        });
    if has_dcx_failure {
        return Some(
            "检测到 dvdroot_ps4/shader 存在损坏的 .dcx 文件（常见于 .NET 6+ 版 LibOrbisPkg 解包缺陷），请更换解包工具重新解包游戏".into(),
        );
    }

    // 4. Non-v1.09 game executable
    let has_wrong_ver = lower.contains("unsupported executable")
        || lower.contains("wrong version")
        || lower.contains("must be 1.09")
        || lower.contains("not v1.09")
        || lower.lines().any(|line| {
            line.contains("01.00")
                && (line.contains("version")
                    || line.contains("app_ver")
                    || line.contains("eboot")
                    || line.contains("1.09")
                    || line.contains("patch")
                    || line.contains("unsupported"))
        });
    if has_wrong_ver {
        return Some(
            "检测到游戏不是干净的 v1.09 版本，请先合并 1.09 升级补丁后再启动".into(),
        );
    }

    if lower.contains("cannot use the game's memory in place")
        || lower.contains("failed to enumerate physical devices")
        || lower.contains("vk_error_")
        || lower.contains("no compatible gpu")
        || lower.contains("vulkan 1.3")
    {
        return Some(
            "检测到 Vulkan / GPU 驱动不兼容或不支持游戏内存直访，请检查 SteamOS / Mesa 驱动更新及 Vulkan 1.3 支持".into(),
        );
    }

    if lower.contains("fusermount")
        || lower.contains("libfuse")
        || lower.contains("cannot mount appimage")
        || lower.contains("appimage_extract_and_run")
        || lower.contains("fuse: ")
    {
        return Some(
            "检测到 AppImage FUSE 挂载失败，请开启「FUSE 免挂载兜底（APPIMAGE_EXTRACT_AND_RUN=1）」后重试".into(),
        );
    }

    if lower.contains("permission denied") || lower.contains("noexec") {
        return Some(
            "检测到执行权限不足或文件系统挂载了 noexec，请点击「修复运行权限」后重试".into(),
        );
    }

    None
}

/// Layer-2 Chinese error classifier for Bloodborne startup failures within the 2-second window.
pub fn classify_bloodborne_launch_stderr(exit_code: Option<i32>, raw_stderr: &str) -> String {
    let snippet = sanitize_snippet(raw_stderr, 400);
    let code_str = exit_code
        .map(|c| c.to_string())
        .unwrap_or_else(|| "信号中止".into());

    let diagnosed = if exit_code == Some(126) {
        Some(
            "检测到执行权限不足（退出码 126）或所在分区为 noexec，请点击「修复运行权限」后重试"
                .to_string(),
        )
    } else {
        diagnose_bloodborne_log_text(raw_stderr)
    };

    let base = match diagnosed {
        Some(msg) => format!("《血源诅咒》启动失败（退出码 {}）：{}", code_str, msg),
        None => format!(
            "《血源诅咒》启动后异常退出（退出码 {}），可点击「查看最近日志」定位详情",
            code_str
        ),
    };

    if snippet.is_empty() {
        base
    } else {
        format!("{}。错误输出：{}", base, snippet)
    }
}

#[cfg(target_os = "linux")]
fn observe_bloodborne_launch(mut child: std::process::Child, timeout: Duration) -> CoreResult<()> {
    let stderr_buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let stderr_done = Arc::new(AtomicBool::new(true));

    if let Some(mut stderr_pipe) = child.stderr.take() {
        stderr_done.store(false, Ordering::Release);
        let buf_clone = Arc::clone(&stderr_buf);
        let done_clone = Arc::clone(&stderr_done);
        let _ = std::thread::Builder::new()
            .name("lindeck-bb-stderr".into())
            .spawn(move || {
                let mut chunk = [0u8; 1024];
                loop {
                    match stderr_pipe.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let mut guard = buf_clone.lock();
                            if guard.len() < MAX_LAUNCH_STDERR_BYTES {
                                let avail = MAX_LAUNCH_STDERR_BYTES - guard.len();
                                let take = n.min(avail);
                                guard.extend_from_slice(&chunk[..take]);
                            }
                            // Continue draining past cap so a long-running child never blocks on SIGPIPE.
                        }
                    }
                }
                done_clone.store(true, Ordering::Release);
            });
    }

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                for _ in 0..10 {
                    if stderr_done.load(Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                let raw_stderr = String::from_utf8_lossy(&stderr_buf.lock()).into_owned();
                return Err(CoreError::CommandFailed(classify_bloodborne_launch_stderr(
                    status.code(),
                    &raw_stderr,
                )));
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                reap_child_process(child);
                return Ok(());
            }
            Err(e) => {
                reap_child_process(child);
                return Err(CoreError::CommandFailed(format!(
                    "监控《血源诅咒》启动状态失败：{}",
                    e
                )));
            }
        }
    }
}

/// Launch Bloodborne in `"play"` (`--play`) or `"launcher"` (upstream settings GUI) mode.
pub fn launch_bloodborne(db: &Database, mode: &str) -> CoreResult<BloodborneLaunchResult> {
    let norm_mode = match mode.trim().to_ascii_lowercase().as_str() {
        "play" => "play",
        "launcher" => "launcher",
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的启动模式：{}（允许：play / launcher）",
                other
            )));
        }
    };

    let roots = BloodborneRoots::resolve_system();
    let runtime_dir = roots.runtime_dir();
    let (health, detail, _, _) = check_bloodborne_runtime_health(&runtime_dir);
    match health.as_str() {
        "not_installed" => {
            return Err(CoreError::NotFound(
                "尚未安装《血源诅咒》运行器，请先点击「一键安装运行器」".into(),
            ));
        }
        "corrupted" => {
            return Err(CoreError::SecurityViolation(format!(
                "《血源诅咒》运行器校验异常，请先重新安装或离线回滚（{}）",
                detail.unwrap_or_else(|| "SHA-256 或 ELF64 异常".into())
            )));
        }
        "missing_exec_perm" => {
            return Err(CoreError::CommandFailed(
                "Bloodborne-bbport.AppImage 缺少可执行权限 (+x)，请先点击「修复运行权限」".into(),
            ));
        }
        _ => {}
    }

    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let wrapper_path = write_bloodborne_wrapper_script(&runtime_dir, cfg.use_extract_and_run)?;

    if norm_mode == "play" {
        let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
        let game_dir = json_str_opt(&settings_map, "game_dir").ok_or_else(|| {
            CoreError::InvalidInput(
                "尚未配置《血源诅咒》游戏目录，请先在下方选择并保存已解包的 v1.09 游戏目录".into(),
            )
        })?;
        let dlc_dir = json_str_opt(&settings_map, "dlc_dir");
        let check = inspect_bloodborne_game_dir_with_roots(&game_dir, dlc_dir.as_deref(), &roots)?;
        if !check.ready_to_play {
            return Err(CoreError::InvalidInput(format!(
                "游戏目录未通过启动前体检：{}",
                check.blocking_issues.join("；")
            )));
        }
    }

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        let mut cmd = host_command(&wrapper_path);
        if norm_mode == "play" {
            cmd.arg("--play");
        }
        let child = cmd
            .current_dir(&runtime_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动《血源诅咒》失败：{}", e)))?;

        observe_bloodborne_launch(child, BB_LAUNCH_OBSERVE_TIMEOUT)?;

        let msg = if norm_mode == "play" {
            "已在桌面模式直接启动《血源诅咒》（--play）".into()
        } else {
            "已打开《血源诅咒》上游配置启动器（高级画质 / Mod / 联机设置）".into()
        };
        Ok(BloodborneLaunchResult {
            mode: norm_mode.into(),
            launched: true,
            message: msg,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = wrapper_path;
        Err(CoreError::UnsupportedPlatform(
            "启动《血源诅咒》仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Isolated Native Linux Steam Shortcut Sync ====================

fn shortcut_exe_clean(entry: &SteamShortcutEntry) -> &str {
    let u = entry.exe_unquoted.trim();
    if !u.is_empty() {
        u
    } else {
        entry.exe.trim().trim_matches('"')
    }
}

fn exe_matches_bloodborne_wrapper(exe_str: &str, wrapper_path: &Path) -> bool {
    let trimmed = exe_str.trim();
    if trimmed.is_empty() {
        return false;
    }
    let exe_lower = trimmed.to_ascii_lowercase();
    if exe_lower.ends_with(".exe") {
        return false;
    }
    let exe_p = Path::new(trimmed);
    if exe_p == wrapper_path || canonical_or_self(exe_p) == canonical_or_self(wrapper_path) {
        return true;
    }
    let is_leaf = exe_p
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(BLOODBORNE_WRAPPER_FILENAME));
    if !is_leaf {
        return false;
    }
    let slash = exe_lower.replace('\\', "/");
    slash.ends_with("/lindeck/runtimes/bloodborne/launch-bloodborne.sh")
        || exe_p
            .parent()
            .zip(wrapper_path.parent())
            .is_some_and(|(ep, wp)| ep == wp || canonical_or_self(ep) == canonical_or_self(wp))
}

/// Strictly identify whether a Steam Non-Steam shortcut is owned by LinDeck's Bloodborne Hub.
///
/// P2-4 Security Contract:
/// - NEVER claims ownership from tags (`LinDeck` + `Bloodborne`) alone.
/// - Requires the shortcut's actual executable path to point to LinDeck's managed
///   `launch-bloodborne.sh` wrapper (exact path, canonical path, or managed runtime subpath).
/// - When `current_account_id` and `managed_account_id` are both provided and differ, never
///   matches solely by `managed_appid`.
pub fn is_lindeck_managed_bloodborne_shortcut(
    entry: &SteamShortcutEntry,
    wrapper_path: &Path,
    current_account_id: Option<&str>,
    managed_account_id: Option<&str>,
    managed_appid: Option<u32>,
) -> bool {
    let exe_str = shortcut_exe_clean(entry);
    if !exe_matches_bloodborne_wrapper(exe_str, wrapper_path) {
        return false;
    }
    // Wrapper path verified! If a specific managed AppID + account matches, great; any shortcut
    // pointing directly to LinDeck's managed `launch-bloodborne.sh` is owned by LinDeck.
    let _ = (current_account_id, managed_account_id, managed_appid);
    true
}

/// Find the preferred LinDeck-managed Bloodborne shortcut inside a specific Steam account:
/// 1. First prefers the recorded `(managed_account_id, managed_appid)` entry ONLY if its live
///    `exe` still points to LinDeck's `launch-bloodborne.sh`.
/// 2. Otherwise matches any entry in that account whose live `exe` points directly to
///    `launch-bloodborne.sh`.
fn find_managed_bloodborne_shortcut<'a>(
    shortcuts: &'a [SteamShortcutEntry],
    wrapper_path: &Path,
    current_account_id: &str,
    managed_account_id: Option<&str>,
    managed_appid: Option<u32>,
) -> Option<&'a SteamShortcutEntry> {
    let account_matches = managed_account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_none_or(|aid| aid == current_account_id);

    if account_matches {
        if let Some(mid) = managed_appid {
            if let Some(exact) = shortcuts.iter().find(|sc| {
                sc.appid_u32 == mid
                    && is_lindeck_managed_bloodborne_shortcut(
                        sc,
                        wrapper_path,
                        Some(current_account_id),
                        managed_account_id,
                        managed_appid,
                    )
            }) {
                return Some(exact);
            }
        }
    }

    shortcuts.iter().find(|sc| {
        is_lindeck_managed_bloodborne_shortcut(
            sc,
            wrapper_path,
            Some(current_account_id),
            managed_account_id,
            managed_appid,
        )
    })
}

/// Detect unmanaged external Bloodborne shortcuts (e.g. upstream `Add to Steam` or user-authored
/// scripts, even if user-tagged with `LinDeck` / `Bloodborne`) so LinDeck can display them
/// transparently WITHOUT ever hijacking or overwriting them.
pub fn is_external_bloodborne_shortcut(
    entry: &SteamShortcutEntry,
    wrapper_path: &Path,
    current_account_id: Option<&str>,
    managed_account_id: Option<&str>,
    managed_appid: Option<u32>,
) -> bool {
    let exe_str = shortcut_exe_clean(entry);
    let exe_lower = exe_str.to_ascii_lowercase();
    if exe_lower.ends_with(".exe") {
        return false;
    }
    if is_lindeck_managed_bloodborne_shortcut(
        entry,
        wrapper_path,
        current_account_id,
        managed_account_id,
        managed_appid,
    ) {
        return false;
    }
    exe_lower.contains("bloodborne")
        || exe_lower.contains("bbport")
        || entry.app_name.to_ascii_lowercase().contains("bloodborne")
        || entry.app_name.contains("血源")
}

fn select_steam_account(
    steam_root: &Path,
    requested_account_id: Option<&str>,
) -> CoreResult<SteamAccountInfo> {
    let accounts = discover_steam_accounts(steam_root);
    if accounts.is_empty() {
        return Err(CoreError::NotFound(
            "未在 Steam userdata 目录中发现已登录账号，请先启动并登录一次 Steam".into(),
        ));
    }
    if let Some(req_id) = requested_account_id.map(str::trim).filter(|s| !s.is_empty()) {
        accounts
            .into_iter()
            .find(|a| a.account_id == req_id)
            .ok_or_else(|| CoreError::NotFound(format!("未找到指定的 Steam 账号 ID：{}", req_id)))
    } else {
        Ok(accounts[0].clone())
    }
}

fn ensure_steam_safe_for_vdf_write(
    home_dir: &Path,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<bool> {
    if !manage_live_steam {
        return Ok(false);
    }
    if !is_steam_running(home_dir) {
        return Ok(false);
    }
    if !restart_steam {
        return Err(CoreError::InvalidInput(
            "检测到 Steam 正在运行，直接修改 shortcuts.vdf 会在 Steam 退出时被覆盖。请开启「自动重启 Steam」或先完全退出 Steam 后重试。".into(),
        ));
    }
    shutdown_steam_gracefully(home_dir, 10_000)
}

fn finalize_steam_restart(
    steam_was_running: bool,
    restart_steam: bool,
    manage_live_steam: bool,
) -> bool {
    if !manage_live_steam {
        return false;
    }
    if steam_was_running && restart_steam {
        relaunch_steam_silent().is_ok()
    } else {
        false
    }
}

/// Core testable implementation of `sync_bloodborne_steam_shortcut`.
/// Writes `"血源诅咒 · LinDeck"` pointing to `launch-bloodborne.sh` with `LaunchOptions = "--play"`
/// ONLY, strips any stale Proton mapping, and NEVER hijacks external `"Bloodborne"` shortcuts.
#[allow(clippy::too_many_arguments)]
pub fn sync_bloodborne_steam_shortcut_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<BloodborneShortcutSyncResult> {
    let runtime_dir = roots.runtime_dir();
    let (health, health_detail, _, _) =
        check_bloodborne_runtime_health_bounds(&runtime_dir, min_bytes, max_bytes, false);
    match health.as_str() {
        "not_installed" => {
            return Err(CoreError::NotFound(
                "尚未安装《血源诅咒》运行器，请先完成下载安装后再加入 Steam 游戏模式".into(),
            ));
        }
        "corrupted" => {
            return Err(CoreError::SecurityViolation(format!(
                "《血源诅咒》运行器校验异常，请先重新安装后再加入 Steam（{}）",
                health_detail.unwrap_or_else(|| "校验未通过".into())
            )));
        }
        "missing_exec_perm" => {
            return Err(CoreError::CommandFailed(
                "Bloodborne-bbport.AppImage 缺少可执行权限 (+x)，请先点击「修复运行权限」".into(),
            ));
        }
        _ => {}
    }

    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let wrapper_path = write_bloodborne_wrapper_script(&runtime_dir, cfg.use_extract_and_run)?;

    let steam_root = find_primary_steam_root(&roots.home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let effective_req_account = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(cfg.managed_steam_account_id.as_deref());
    let account = select_steam_account(&steam_root, effective_req_account)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(&roots.home_dir, restart_steam, manage_live_steam)?;

    let mutation_res: CoreResult<(SteamShortcutEntry, bool)> = (|| {
        let existing_shortcuts = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();

        // ONLY match LinDeck-owned shortcut (strict wrapper path + account/AppID) — NEVER hijack external!
        let existing_managed_appid = find_managed_bloodborne_shortcut(
            &existing_shortcuts,
            &wrapper_path,
            &account.account_id,
            cfg.managed_steam_account_id.as_deref(),
            cfg.managed_steam_appid,
        )
        .map(|sc| sc.appid_u32);

        let entry = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: existing_managed_appid,
                app_name: BLOODBORNE_SHORTCUT_NAME.into(),
                exe: wrapper_path.to_string_lossy().into_owned(),
                start_dir: runtime_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some("--play".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![
                    "LinDeck".into(),
                    "Bloodborne".into(),
                    "NativeLinux".into(),
                ],
            },
        )?;

        let cleared_stale_proton = remove_compat_tool_mapping_file(&config_vdf, entry.appid_u32)?;

        // Readback verification
        let verified = read_shortcuts_file(&shortcuts_vdf)?;
        if !verified.iter().any(|s| s.appid_u32 == entry.appid_u32) {
            return Err(CoreError::CommandFailed(
                "写入 shortcuts.vdf 后回读校验未找到《血源诅咒 · LinDeck》条目".into(),
            ));
        }
        let verified_compat = read_compat_tool_mapping_file(&config_vdf);
        if verified_compat.contains_key(&entry.appid_u32) {
            return Err(CoreError::CommandFailed(
                "清除 config.vdf 残留 Proton 兼容层映射后回读仍存在，请关闭 Steam 后重试".into(),
            ));
        }

        Ok((entry, cleared_stale_proton))
    })();

    let steam_restarted =
        finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);
    let (entry, cleared_stale_proton) = mutation_res?;

    db.update_kv::<BloodbornePersistedConfig, ()>(BLOODBORNE_KV_KEY, |c| {
        c.managed_steam_account_id = Some(account.account_id.clone());
        c.managed_steam_appid = Some(entry.appid_u32);
        Ok(())
    })?;

    let steam_uri = format!("steam://rungameid/{}", entry.rungameid);
    let restart_note = if steam_restarted {
        "（已自动安全重启 Steam 生效）"
    } else {
        "（原生 Linux 启动，已清除 Proton 映射）"
    };

    Ok(BloodborneShortcutSyncResult {
        appid_u32: entry.appid_u32,
        rungameid: entry.rungameid,
        steam_uri,
        app_name: entry.app_name.clone(),
        account_id: account.account_id,
        steam_restarted,
        cleared_stale_proton,
        message: format!("已将「{}」同步到 Steam 游戏模式{}", entry.app_name, restart_note),
    })
}

pub fn sync_bloodborne_steam_shortcut(
    db: &Database,
    account_id: Option<&str>,
    restart_steam: Option<bool>,
) -> CoreResult<BloodborneShortcutSyncResult> {
    #[cfg(target_os = "linux")]
    {
        let roots = BloodborneRoots::resolve_system();
        sync_bloodborne_steam_shortcut_with_roots(
            db,
            &roots,
            account_id,
            restart_steam.unwrap_or(true),
            true,
            MIN_BLOODBORNE_APPIMAGE_BYTES,
            MAX_BLOODBORNE_APPIMAGE_BYTES,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, account_id, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "同步 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Core testable implementation of `remove_bloodborne_steam_shortcut`.
/// Strictly removes ONLY the LinDeck-managed Bloodborne shortcut, NEVER external shortcuts.
pub fn remove_bloodborne_steam_shortcut_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<bool> {
    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let wrapper_path = roots.wrapper_path();
    let steam_root = find_primary_steam_root(&roots.home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let effective_req_account = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(cfg.managed_steam_account_id.as_deref());
    let account = select_steam_account(&steam_root, effective_req_account)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let before = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();
    let target_appid = find_managed_bloodborne_shortcut(
        &before,
        &wrapper_path,
        &account.account_id,
        cfg.managed_steam_account_id.as_deref(),
        cfg.managed_steam_appid,
    )
    .map(|sc| sc.appid_u32);

    let Some(appid) = target_appid else {
        db.update_kv::<BloodbornePersistedConfig, ()>(BLOODBORNE_KV_KEY, |c| {
            if c.managed_steam_account_id.as_deref() == Some(account.account_id.as_str()) {
                c.managed_steam_appid = None;
            }
            Ok(())
        })?;
        return Ok(false);
    };

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(&roots.home_dir, restart_steam, manage_live_steam)?;

    let removal_res: CoreResult<bool> = (|| {
        let post = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();
        // Re-verify live target wrapper path inside this exact account before deleting!
        let still_managed = post.iter().any(|sc| {
            sc.appid_u32 == appid
                && is_lindeck_managed_bloodborne_shortcut(
                    sc,
                    &wrapper_path,
                    Some(&account.account_id),
                    cfg.managed_steam_account_id.as_deref(),
                    cfg.managed_steam_appid,
                )
        });
        if !still_managed {
            return Ok(false);
        }
        let removed_sc = remove_shortcut_in_file(&shortcuts_vdf, appid)?;
        let removed_compat = remove_compat_tool_mapping_file(&config_vdf, appid)?;
        Ok(removed_sc || removed_compat)
    })();

    let _ = finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);
    let removed = removal_res?;

    db.update_kv::<BloodbornePersistedConfig, ()>(BLOODBORNE_KV_KEY, |c| {
        c.managed_steam_appid = None;
        Ok(())
    })?;
    Ok(removed)
}

pub fn remove_bloodborne_steam_shortcut(
    db: &Database,
    account_id: Option<&str>,
    restart_steam: Option<bool>,
) -> CoreResult<bool> {
    #[cfg(target_os = "linux")]
    {
        let roots = BloodborneRoots::resolve_system();
        remove_bloodborne_steam_shortcut_with_roots(
            db,
            &roots,
            account_id,
            restart_steam.unwrap_or(true),
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, account_id, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "移除 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Dynamic Save Path Resolution, Dual-Format Backup/Restore & SSD Migration ====================

fn expand_tilde_path(raw: &str, home_dir: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        home_dir.to_path_buf()
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        home_dir.join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}

/// Extract ONLY `BB_USER_DIR` from upstream `settings.json["extra_env"]` matching
/// `bbport_launcher.py::game_environment()`:
/// - String form: split by ASCII whitespace into `NAME=value` segments, split at first `=`,
///   no quoting, last definition wins.
/// - Defensive Object form: read `obj["BB_USER_DIR"]` if present.
///
/// SECURITY: Never inspects, logs, stores, or returns any other key/value from `extra_env`.
fn parse_bb_user_dir_from_extra_env(settings_map: &Map<String, Value>) -> Option<String> {
    match settings_map.get("extra_env") {
        Some(Value::String(raw)) => {
            let mut found: Option<String> = None;
            for token in raw.split_whitespace() {
                if let Some((k, v)) = token.split_once('=') {
                    if k == "BB_USER_DIR" {
                        found = Some(v.to_string());
                    }
                }
            }
            found
        }
        Some(Value::Object(obj)) => obj
            .get("BB_USER_DIR")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string()),
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct ResolvedUserDirSource {
    raw_path: String,
    /// "extra_env" | "settings_user_dir" | "process_env" | "default_ssd"
    source: &'static str,
    is_default_ssd: bool,
    extra_env_has_bb_user_dir: bool,
    conflict_notice: Option<String>,
}

/// Resolve effective `user_dir` strictly matching upstream `bbport_launcher.py::game_environment()`:
/// 1. Inherited process env `BB_USER_DIR`
/// 2. Overridden by `settings.json["user_dir"]` (when non-empty)
/// 3. Finally overridden by `settings.json["extra_env"]` (`BB_USER_DIR=...`, last wins; empty resets to default SSD)
/// 4. Fallback: default internal SSD `<bb_data_dir>/user`
fn resolve_effective_user_dir_source(
    roots: &BloodborneRoots,
    settings_map: &Map<String, Value>,
) -> ResolvedUserDirSource {
    let env_val = roots
        .bb_user_dir_env
        .as_ref()
        .map(|p| p.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty());
    let cfg_val = json_str_opt(settings_map, "user_dir");
    let extra_raw = parse_bb_user_dir_from_extra_env(settings_map);
    let extra_env_has_bb_user_dir = extra_raw.is_some();

    let default_ssd = roots.default_ssd_user_dir().to_string_lossy().into_owned();

    let mut active_sources: Vec<&'static str> = Vec::new();
    if env_val.is_some() {
        active_sources.push("环境变量 BB_USER_DIR");
    }
    if cfg_val.is_some() {
        active_sources.push("启动器 settings.json 的 user_dir");
    }
    if extra_env_has_bb_user_dir {
        active_sources.push("启动器 extra_env 中的 BB_USER_DIR");
    }

    let (raw_path, source, is_default_ssd, effective_label) = match extra_raw {
        Some(v) if !v.trim().is_empty() => (
            v.trim().to_string(),
            "extra_env",
            false,
            "启动器 extra_env 中的 BB_USER_DIR",
        ),
        Some(_) => (
            default_ssd.clone(),
            "default_ssd",
            true,
            "内置 SSD 默认目录（extra_env 中的空 BB_USER_DIR 清空了上游覆盖）",
        ),
        None => {
            if let Some(cfg) = cfg_val {
                (cfg, "settings_user_dir", false, "启动器 settings.json 的 user_dir")
            } else if let Some(env_p) = env_val {
                (env_p, "process_env", false, "环境变量 BB_USER_DIR")
            } else {
                (default_ssd, "default_ssd", true, "内置 SSD 默认目录")
            }
        }
    };

    let conflict_notice = if active_sources.len() >= 2 {
        Some(format!(
            "检测到多处存档目录覆盖配置（{}），按上游启动器实际启动优先级当前生效：{}（建议仅保留一处以免备份错位）",
            active_sources.join("、"),
            effective_label
        ))
    } else {
        None
    };

    ResolvedUserDirSource {
        raw_path,
        source,
        is_default_ssd,
        extra_env_has_bb_user_dir,
        conflict_notice,
    }
}

fn reject_secrets_dir_overlap(resolved: &Path, roots: &BloodborneRoots) -> CoreResult<()> {
    if let Some(secrets_dir) = roots.bb_launcher_settings_path.parent() {
        let canon_secrets = canonical_or_self(secrets_dir);
        let canon_home = canonical_or_self(&roots.home_dir);
        if resolved == canon_secrets
            || resolved.starts_with(&canon_secrets)
            || (canon_secrets != canon_home && canon_secrets.starts_with(resolved))
        {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：存档目录 '{}' 不得指向或包含启动器敏感配置目录 '{}'",
                resolved.display(),
                canon_secrets.display()
            )));
        }
    }
    Ok(())
}

/// Strictly validate and resolve the effective Bloodborne `user_dir` matching upstream
/// `bbport_launcher.py` precedence (`extra_env` `BB_USER_DIR` -> `settings.json["user_dir"]` ->
/// process `BB_USER_DIR` -> default `<bb_data_dir>/user`).
///
/// Enforces:
/// - `~/` expansion and containment under `$HOME` (excluding `$HOME` itself) or mounted `media_roots`.
/// - Zero intermediate or leaf symlinks (while tolerating OS-level `/home -> var/home`).
/// - Explicit rejection of the `~/.config/bbport-launcher` secrets directory and its ancestors/subtrees.
pub fn resolve_validated_user_dir(
    roots: &BloodborneRoots,
    settings_map: &Map<String, Value>,
    must_exist: bool,
) -> CoreResult<PathBuf> {
    let src = resolve_effective_user_dir_source(roots, settings_map);

    // Validate confinement & symlinks BEFORE existence so disallowed/escaped paths always yield SecurityViolation.
    let resolved = resolve_non_symlink_dir_under_roots(
        &src.raw_path,
        &roots.home_dir,
        &roots.media_roots,
        false,
    )?;
    reject_secrets_dir_overlap(&resolved, roots)?;

    if must_exist {
        match std::fs::symlink_metadata(&resolved) {
            Ok(m) if !m.file_type().is_symlink() && m.is_dir() => {}
            Ok(_) => {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：存档目录 '{}' 为符号链接或非目录",
                    resolved.display()
                )));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CoreError::NotFound(format!(
                    "存档目录不存在或外置存储未挂载：{}",
                    resolved.display()
                )));
            }
            Err(e) => return Err(CoreError::Io(e)),
        }
    }

    Ok(resolved)
}

fn scan_existing_save_ids(user_dir: &Path) -> Vec<String> {
    let profile_dir = user_dir.join("savedata").join("1");
    let Ok(rd) = std::fs::read_dir(&profile_dir) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if m.file_type().is_symlink() || !m.is_dir() {
            continue;
        }
        let sprj = p.join("SPRJ0005");
        if std::fs::symlink_metadata(&sprj)
            .map(|sm| !sm.file_type().is_symlink() && sm.is_dir())
            .unwrap_or(false)
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.is_empty() && !name.starts_with('.') {
                ids.push(name);
            }
        }
    }
    ids.sort();
    ids
}

fn resolve_save_id(
    game_check: Option<&BloodborneGameDirCheck>,
    user_dir: &Path,
) -> Option<String> {
    if let Some(gc) = game_check {
        if let Some(ref ov) = gc.install_dir_savedata {
            if !ov.trim().is_empty() {
                return Some(ov.trim().to_string());
            }
        }
        if let Some(ref tid) = gc.title_id {
            if !tid.trim().is_empty() {
                return Some(tid.trim().to_string());
            }
        }
    }
    scan_existing_save_ids(user_dir).into_iter().next()
}

fn is_forbidden_backup_rel(rel: &str) -> bool {
    let norm = rel.replace('\\', "/");
    for seg in norm.split('/') {
        let low = seg.trim().to_ascii_lowercase();
        if low.is_empty() || low.starts_with('.') {
            return true;
        }
        if FORBIDDEN_BACKUP_SEGMENTS.contains(&low.as_str()) {
            return true;
        }
    }
    false
}

fn resolve_unique_file_dest(dir: &Path, desired_name: &str) -> PathBuf {
    let direct = dir.join(desired_name);
    if !direct.exists() && std::fs::symlink_metadata(&direct).is_err() {
        return direct;
    }
    let (stem, ext) = match desired_name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < desired_name.len() => (
            desired_name[..dot].to_string(),
            desired_name[dot..].to_string(),
        ),
        _ => (desired_name.to_string(), String::new()),
    };
    for idx in 1..=999usize {
        let cand = dir.join(format!("{} ({}){}", stem, idx, ext));
        if !cand.exists() && std::fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
    dir.join(format!("{} ({}){}", stem, uuid::Uuid::new_v4().simple(), ext))
}

fn inspect_backup_zip_summary(zip_path: &Path) -> (String, bool, Option<String>) {
    let Ok(mut f) = std::fs::File::open(zip_path) else {
        return ("unknown".into(), false, None);
    };
    let Ok((file_len, entries)) =
        parse_zip_central_directory_with_limit(&mut f, MAX_BB_BACKUP_ENTRIES)
    else {
        return ("unknown".into(), false, None);
    };

    let mut has_ini = false;
    let mut has_lindeck_user = false;
    let mut detected_save_id: Option<String> = None;

    for e in &entries {
        let Ok((clean, is_dir)) = normalize_and_validate_zip_rel_path(&e.name, false) else {
            continue;
        };
        if !is_dir && clean == BLOODBORNE_BACKUP_MANIFEST_FILE && e.compression_method == 0 {
            if let Ok(raw) = read_stored_zip_entry_bytes(&mut f, file_len, e, 64 * 1024) {
                if let Ok(m) = serde_json::from_slice::<BloodborneBackupManifest>(&raw) {
                    return (
                        if m.format.is_empty() {
                            "lindeck_snapshot".into()
                        } else {
                            m.format
                        },
                        m.includes_bbport_ini,
                        m.save_id,
                    );
                }
            }
        }
        if !is_dir && clean.eq_ignore_ascii_case("bbport.ini") {
            has_ini = true;
        }
        if clean.starts_with("user/savedata/") || clean.starts_with("user/trophies/") {
            has_lindeck_user = true;
        }
        if detected_save_id.is_none() {
            if let Some(first) = clean.split('/').next() {
                if let Some(sid) = first.strip_suffix("_SPRJ0005") {
                    if !sid.is_empty() {
                        detected_save_id = Some(sid.to_string());
                    }
                }
            }
        }
    }

    if has_lindeck_user {
        ("lindeck_snapshot".into(), has_ini, detected_save_id)
    } else if detected_save_id.is_some()
        || entries.iter().any(|e| e.name.starts_with("SPRJ0005/"))
    {
        ("upstream_compat".into(), false, detected_save_id)
    } else {
        ("unknown".into(), has_ini, detected_save_id)
    }
}

fn scan_bloodborne_backup_zips_in_dir(
    dir: &Path,
    location_label: &str,
    out: &mut Vec<BloodborneSaveBackupEntry>,
) {
    let Ok(dir_meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with('.') {
            continue;
        }
        let is_zip = p
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            continue;
        }
        let (format, has_bbport_ini, save_id) = inspect_backup_zip_summary(&p);
        let created_at = meta
            .modified()
            .map(format_system_time_rfc3339)
            .unwrap_or_default();
        out.push(BloodborneSaveBackupEntry {
            file_name,
            path: p.to_string_lossy().into_owned(),
            format,
            has_bbport_ini,
            save_id,
            size_bytes: meta.len(),
            created_at,
            location_label: location_label.to_string(),
        });
    }
}

fn inspect_bloodborne_saves_with_roots(
    roots: &BloodborneRoots,
    settings_map: &Map<String, Value>,
    game_check: Option<&BloodborneGameDirCheck>,
) -> BloodborneSavesOverview {
    let dir_src = resolve_effective_user_dir_source(roots, settings_map);
    let display_user_dir = expand_tilde_path(&dir_src.raw_path, &roots.home_dir);
    let default_ssd_user_dir = roots.default_ssd_user_dir();
    let (validated_user_dir, user_dir_warning) =
        match resolve_validated_user_dir(roots, settings_map, false) {
            Ok(valid) => (Some(valid), dir_src.conflict_notice.clone()),
            Err(e) => (None, Some(e.to_string())),
        };
    let effective_user_dir = validated_user_dir
        .clone()
        .unwrap_or_else(|| display_user_dir.clone());
    let (saves_storage_location, saves_on_removable_warning) =
        classify_storage_location(&effective_user_dir, roots);
    let save_id = match validated_user_dir.as_deref() {
        Some(valid_dir) => resolve_save_id(game_check, valid_dir),
        None => game_check
            .and_then(|gc| gc.install_dir_savedata.clone().or_else(|| gc.title_id.clone())),
    };

    let mut save_slots: Vec<BloodborneSaveFileEntry> = Vec::new();
    let mut savedata_total_bytes: u64 = 0;

    // Collect save files ONLY when `user_dir` passed confinement & non-symlink validation
    if let Some(ref valid_user_dir) = validated_user_dir {
        let savedata_root = valid_user_dir.join("savedata");
        if let Ok(meta) = std::fs::symlink_metadata(&savedata_root) {
            if !meta.file_type().is_symlink() && meta.is_dir() {
                let mut all_save_files: Vec<(String, PathBuf)> = Vec::new();
                let _ = collect_regular_files_non_symlink(
                    &savedata_root,
                    "",
                    6,
                    MAX_BB_BACKUP_ENTRIES,
                    &mut all_save_files,
                );
                for (rel, path) in all_save_files {
                    let Ok(fm) = std::fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if fm.file_type().is_symlink() || !fm.is_file() {
                        continue;
                    }
                    savedata_total_bytes = savedata_total_bytes.saturating_add(fm.len());
                    let segs: Vec<&str> = rel.split('/').collect();
                    // Standard layout: `1/<save_id>/SPRJ0005/<file_name>`
                    if segs.len() >= 4
                        && segs[0] == "1"
                        && segs[2].eq_ignore_ascii_case("SPRJ0005")
                    {
                        let sid = segs[1].to_string();
                        let fname = segs[3..].join("/");
                        let lower = fname.to_ascii_lowercase();
                        let is_backup_file = lower.starts_with("backup") || lower.ends_with(".bak");
                        save_slots.push(BloodborneSaveFileEntry {
                            file_name: fname,
                            save_id: sid,
                            path: path.to_string_lossy().into_owned(),
                            size_bytes: fm.len(),
                            modified_at: fm
                                .modified()
                                .map(format_system_time_rfc3339)
                                .unwrap_or_default(),
                            is_backup_file,
                        });
                    }
                }
            }
        }
    }
    save_slots.sort_by(|a, b| {
        a.save_id
            .cmp(&b.save_id)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });

    // Collect trophies under `<validated_user_dir>/trophies/`
    let mut trophies: Vec<BloodborneTrophyEntry> = Vec::new();
    let mut trophies_total_bytes: u64 = 0;
    if let Some(ref valid_user_dir) = validated_user_dir {
        let trophies_root = valid_user_dir.join("trophies");
        if let Ok(tm) = std::fs::symlink_metadata(&trophies_root) {
            if !tm.file_type().is_symlink() && tm.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&trophies_root) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        let Ok(em) = std::fs::symlink_metadata(&p) else {
                            continue;
                        };
                        if em.file_type().is_symlink() {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') {
                            continue;
                        }
                        if em.is_dir() {
                            let mut sub_files = Vec::new();
                            let _ = collect_regular_files_non_symlink(
                                &p,
                                "",
                                5,
                                MAX_BB_BACKUP_ENTRIES,
                                &mut sub_files,
                            );
                            let mut bytes = 0u64;
                            for (_, sp) in &sub_files {
                                if let Ok(sm) = std::fs::symlink_metadata(sp) {
                                    bytes = bytes.saturating_add(sm.len());
                                }
                            }
                            trophies_total_bytes = trophies_total_bytes.saturating_add(bytes);
                            trophies.push(BloodborneTrophyEntry {
                                name,
                                path: p.to_string_lossy().into_owned(),
                                file_count: sub_files.len(),
                                size_bytes: bytes,
                                modified_at: em
                                    .modified()
                                    .map(format_system_time_rfc3339)
                                    .unwrap_or_default(),
                            });
                        } else if em.is_file() {
                            trophies_total_bytes = trophies_total_bytes.saturating_add(em.len());
                            trophies.push(BloodborneTrophyEntry {
                                name,
                                path: p.to_string_lossy().into_owned(),
                                file_count: 1,
                                size_bytes: em.len(),
                                modified_at: em
                                    .modified()
                                    .map(format_system_time_rfc3339)
                                    .unwrap_or_default(),
                            });
                        }
                    }
                }
            }
        }
    }
    trophies.sort_by(|a, b| a.name.cmp(&b.name));

    let backups_dir = roots.backups_dir();
    let mut backups: Vec<BloodborneSaveBackupEntry> = Vec::new();
    scan_bloodborne_backup_zips_in_dir(&backups_dir, "内置存储", &mut backups);

    let export_targets = build_storage_mounts(&roots.media_roots);
    for mount in &export_targets {
        scan_bloodborne_backup_zips_in_dir(
            Path::new(&mount.recommended_backup_dir),
            &mount.label,
            &mut backups,
        );
    }
    backups.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });

    BloodborneSavesOverview {
        effective_user_dir: effective_user_dir.to_string_lossy().into_owned(),
        default_ssd_user_dir: default_ssd_user_dir.to_string_lossy().into_owned(),
        saves_storage_location,
        saves_on_removable_warning,
        user_dir_warning,
        save_id,
        savedata_total_bytes,
        trophies_total_bytes,
        backups_dir: backups_dir.to_string_lossy().into_owned(),
        save_slots,
        trophies,
        backups,
        export_targets,
    }
}

pub fn inspect_bloodborne_saves(_db: &Database) -> CoreResult<BloodborneSavesOverview> {
    let roots = BloodborneRoots::resolve_system();
    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let game_check = json_str_opt(&settings_map, "game_dir").and_then(|gd| {
        let dlc = json_str_opt(&settings_map, "dlc_dir");
        inspect_bloodborne_game_dir_with_roots(&gd, dlc.as_deref(), &roots).ok()
    });
    Ok(inspect_bloodborne_saves_with_roots(
        &roots,
        &settings_map,
        game_check.as_ref(),
    ))
}

fn validate_bb_backup_files_policy(
    files: &[(String, PathBuf)],
    extra_entry_count: usize,
    extra_bytes: u64,
    policy: &ZipSecurityPolicy,
) -> CoreResult<u64> {
    let total_entries = files
        .len()
        .checked_add(extra_entry_count)
        .ok_or_else(|| CoreError::SecurityViolation("备份文件数量计算溢出".into()))?;
    if total_entries > policy.max_entries {
        return Err(CoreError::SecurityViolation(format!(
            "待备份文件过多（{} 个，安全恢复上限 {} 个），为确保生成快照可恢复已中止",
            total_entries, policy.max_entries
        )));
    }
    let mut total_bytes = extra_bytes;
    for (rel, path) in files {
        let meta = std::fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：拒绝备份符号链接或非普通文件 '{}'",
                path.display()
            )));
        }
        let sz = meta.len();
        if sz > policy.max_single_file_bytes {
            return Err(CoreError::SecurityViolation(format!(
                "单个存档文件 '{}' 体积 ({:.1} MB) 超过安全恢复上限 ({} MB)，为确保快照可恢复已中止",
                rel,
                (sz as f64) / (1024.0 * 1024.0),
                policy.max_single_file_bytes / (1024 * 1024)
            )));
        }
        total_bytes = total_bytes.checked_add(sz).ok_or_else(|| {
            CoreError::SecurityViolation("备份总大小计算溢出".into())
        })?;
        if total_bytes > policy.max_total_uncompressed_bytes {
            return Err(CoreError::SecurityViolation(format!(
                "存档备份总大小 ({:.1} MB) 超过安全恢复上限 ({} MB)，为确保快照可恢复已中止",
                (total_bytes as f64) / (1024.0 * 1024.0),
                policy.max_total_uncompressed_bytes / (1024 * 1024)
            )));
        }
    }
    Ok(total_bytes)
}

/// P1-2: Fail-closed pre-upgrade / pre-restore save backup helper.
/// Returns `Ok(PreUpgradeSaveBackupOutcome::NoSavesPresent)` ONLY when:
/// - `user_dir` passes confinement/symlink/secrets validation AND
/// - either `user_dir` is the default internal SSD path and does not exist yet (first install / never played),
///   OR `user_dir` exists as a readable directory and contains zero regular save/trophy files.
///
/// Unmounted custom/removable `user_dir`, permission errors, I/O failures, disk full, policy violations,
/// CRC races, and `SecurityViolation` ALL fail closed and propagate their exact error!
fn backup_bloodborne_saves_if_present_for_upgrade(
    roots: &BloodborneRoots,
    file_prefix: &str,
    check_running: bool,
) -> CoreResult<PreUpgradeSaveBackupOutcome> {
    if check_running {
        ensure_bloodborne_not_running(None, "备份存档")?;
    }

    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let dir_src = resolve_effective_user_dir_source(roots, &settings_map);
    let effective_user_dir = resolve_validated_user_dir(roots, &settings_map, false)?;

    match std::fs::symlink_metadata(&effective_user_dir) {
        Ok(m) if !m.file_type().is_symlink() && m.is_dir() => {}
        Ok(_) => {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：存档目录 '{}' 为符号链接或非目录",
                effective_user_dir.display()
            )));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if dir_src.is_default_ssd {
                return Ok(PreUpgradeSaveBackupOutcome::NoSavesPresent);
            }
            return Err(CoreError::InvalidInput(format!(
                "安全备份失败：自定义的存档目录 '{}'（来源：{}）不存在或外置存储未挂载，为防止存档丢失已中止操作",
                effective_user_dir.display(),
                dir_src.source
            )));
        }
        Err(e) => return Err(CoreError::Io(e)),
    }

    let mut probe_files: Vec<(String, PathBuf)> = Vec::new();
    let max_collect = MAX_BB_BACKUP_ENTRIES.saturating_sub(1);
    collect_regular_files_non_symlink(
        &effective_user_dir.join("savedata"),
        "user/savedata",
        6,
        max_collect,
        &mut probe_files,
    )?;
    let remaining = max_collect.saturating_sub(probe_files.len());
    collect_regular_files_non_symlink(
        &effective_user_dir.join("trophies"),
        "user/trophies",
        6,
        remaining,
        &mut probe_files,
    )?;
    probe_files.retain(|(rel, _)| !is_forbidden_backup_rel(rel));

    if probe_files.is_empty() {
        return Ok(PreUpgradeSaveBackupOutcome::NoSavesPresent);
    }

    let res = backup_bloodborne_saves_internal_with_policy(
        roots,
        "lindeck_snapshot",
        true,
        None,
        file_prefix,
        check_running,
        &BB_ZIP_SECURITY_POLICY,
    )?;
    Ok(PreUpgradeSaveBackupOutcome::Created(res))
}

fn backup_bloodborne_saves_internal(
    roots: &BloodborneRoots,
    format: &str,
    include_bbport_ini: bool,
    export_dir: Option<&str>,
    file_prefix: &str,
    check_running: bool,
) -> CoreResult<BloodborneSaveBackupResult> {
    backup_bloodborne_saves_internal_with_policy(
        roots,
        format,
        include_bbport_ini,
        export_dir,
        file_prefix,
        check_running,
        &BB_ZIP_SECURITY_POLICY,
    )
}

fn backup_bloodborne_saves_internal_with_policy(
    roots: &BloodborneRoots,
    format: &str,
    include_bbport_ini: bool,
    export_dir: Option<&str>,
    file_prefix: &str,
    check_running: bool,
    policy: &ZipSecurityPolicy,
) -> CoreResult<BloodborneSaveBackupResult> {
    if check_running {
        let (game_running, launcher_running) = detect_bloodborne_running_processes();
        if game_running || launcher_running {
            return Err(CoreError::InvalidInput(
                "检测到《血源诅咒》游戏或上游启动器正在运行，为防止存档写入竞争导致损坏，请先完全退出游戏与启动器后再备份".into(),
            ));
        }
    }

    let norm_format = match format.trim().to_ascii_lowercase().as_str() {
        "" | "lindeck_snapshot" => "lindeck_snapshot",
        "upstream_compat" => "upstream_compat",
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的存档备份格式：{}（允许：lindeck_snapshot / upstream_compat）",
                other
            )));
        }
    };

    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let effective_user_dir = resolve_validated_user_dir(roots, &settings_map, true)?;

    let game_check = json_str_opt(&settings_map, "game_dir").and_then(|gd| {
        let dlc = json_str_opt(&settings_map, "dlc_dir");
        inspect_bloodborne_game_dir_with_roots(&gd, dlc.as_deref(), roots).ok()
    });
    let resolved_save_id = resolve_save_id(game_check.as_ref(), &effective_user_dir);

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut included_ini = false;
    // Reserve 1 entry slot for `lindeck-bb-backup.json` in `lindeck_snapshot`
    let max_disk_entries = if norm_format == "lindeck_snapshot" {
        policy.max_entries.saturating_sub(1)
    } else {
        policy.max_entries
    };

    if norm_format == "lindeck_snapshot" {
        let savedata_dir = effective_user_dir.join("savedata");
        let trophies_dir = effective_user_dir.join("trophies");
        collect_regular_files_non_symlink(
            &savedata_dir,
            "user/savedata",
            6,
            max_disk_entries,
            &mut files,
        )?;
        let remaining = max_disk_entries.saturating_sub(files.len());
        collect_regular_files_non_symlink(
            &trophies_dir,
            "user/trophies",
            6,
            remaining,
            &mut files,
        )?;
        // Defense-in-depth exclusion of secrets/logs/recompachievements
        files.retain(|(rel, _)| !is_forbidden_backup_rel(rel));

        if include_bbport_ini {
            let ini_path = roots.bbport_ini_path();
            if let Ok(m) = std::fs::symlink_metadata(&ini_path) {
                if !m.file_type().is_symlink() && m.is_file() {
                    files.push(("bbport.ini".into(), ini_path));
                    included_ini = true;
                }
            }
        }
    } else {
        // `upstream_compat`: `<save_id>_SPRJ0005/userdata*` & `backup*`
        let profile_dir = effective_user_dir.join("savedata").join("1");
        if let Ok(pm) = std::fs::symlink_metadata(&profile_dir) {
            if pm.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(
                    "安全策略已拦截：savedata/1 目录为符号链接".into(),
                ));
            }
            if pm.is_dir() {
                let mut candidate_sids = scan_existing_save_ids(&effective_user_dir);
                if let Some(ref active_sid) = resolved_save_id {
                    if candidate_sids.iter().any(|s| s == active_sid) {
                        candidate_sids.retain(|s| s == active_sid);
                    }
                }
                for sid in candidate_sids {
                    let sprj_dir = profile_dir.join(&sid).join("SPRJ0005");
                    let mut raw_entries = Vec::new();
                    let remaining = max_disk_entries.saturating_sub(files.len());
                    collect_regular_files_non_symlink(
                        &sprj_dir,
                        "",
                        2,
                        remaining,
                        &mut raw_entries,
                    )?;
                    for (rel, path) in raw_entries {
                        let low = rel.to_ascii_lowercase();
                        if is_forbidden_backup_rel(&rel) {
                            continue;
                        }
                        if low.starts_with("userdata") || low.starts_with("backup") {
                            files.push((format!("{}_SPRJ0005/{}", sid, rel), path));
                        }
                    }
                }
            }
        }
    }

    if files.is_empty() {
        return Err(CoreError::NotFound(
            "当前未找到可备份的《血源诅咒》存档或奖杯文件".into(),
        ));
    }

    let manifest_bytes: Vec<u8>;
    let extra_entries: Vec<(&str, &[u8])> = if norm_format == "lindeck_snapshot" {
        let manifest = BloodborneBackupManifest {
            schema_version: 1,
            format: norm_format.into(),
            save_id: resolved_save_id.clone(),
            includes_bbport_ini: included_ini,
            created_at: Utc::now().to_rfc3339(),
            entry_count: files.len(),
        };
        manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        vec![(BLOODBORNE_BACKUP_MANIFEST_FILE, manifest_bytes.as_slice())]
    } else {
        Vec::new()
    };

    let extra_bytes: u64 = extra_entries.iter().map(|(_, b)| b.len() as u64).sum();
    // P2-3: Enforce identical policy limits BEFORE writing ZIP
    let planned_uncompressed =
        validate_bb_backup_files_policy(&files, extra_entries.len(), extra_bytes, policy)?;

    let dest_dir = match export_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let resolved =
                resolve_non_symlink_dir_under_roots(raw, &roots.home_dir, &roots.media_roots, false)?;
            std::fs::create_dir_all(&resolved)?;
            resolved
        }
        None => {
            let default_dir = roots.backups_dir();
            std::fs::create_dir_all(&default_dir)?;
            default_dir
        }
    };

    let (_, dest_free) = statvfs_nearest_existing_bytes(&dest_dir);
    check_disk_headroom(dest_free, planned_uncompressed, "创建存档备份")?;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let format_slug = if norm_format == "upstream_compat" {
        "upstream"
    } else {
        "snapshot"
    };
    let desired_name = format!("{}-{}-{}.zip", file_prefix, format_slug, stamp);
    let dest_zip = resolve_unique_file_dest(&dest_dir, &desired_name);
    let file_name = dest_zip
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(desired_name);

    let (zip_size_bytes, _total_uncompressed) =
        write_stored_zip_archive_with_policy(&dest_zip, &files, &extra_entries, policy)?;

    // P2-3: Bloodborne-specific recoverability check after write; remove broken ZIP if check fails
    if let Err(e) =
        verify_bloodborne_backup_zip_recoverable(&dest_zip, resolved_save_id.as_deref(), policy)
    {
        let _ = std::fs::remove_file(&dest_zip);
        return Err(e);
    }

    let format_label = if norm_format == "upstream_compat" {
        "上游兼容格式"
    } else {
        "LinDeck 完整快照"
    };

    Ok(BloodborneSaveBackupResult {
        backup_path: dest_zip.to_string_lossy().into_owned(),
        file_name: file_name.clone(),
        format: norm_format.into(),
        included_entries: files.len(),
        included_bbport_ini: included_ini,
        size_bytes: zip_size_bytes,
        message: format!(
            "已创建《血源诅咒》{}备份「{}」（共 {} 个文件，不含任何账号/密钥）",
            format_label,
            file_name,
            files.len()
        ),
    })
}

pub fn backup_bloodborne_saves_with_roots(
    roots: &BloodborneRoots,
    format: &str,
    include_bbport_ini: bool,
    export_dir: Option<&str>,
    proc_root: Option<&Path>,
) -> CoreResult<BloodborneSaveBackupResult> {
    if let Some(pr) = proc_root {
        let (gr, lr) = detect_bloodborne_running_processes_in_proc(pr);
        if gr || lr {
            return Err(CoreError::InvalidInput(
                "检测到《血源诅咒》游戏或上游启动器正在运行，为防止存档写入竞争导致损坏，请先完全退出游戏与启动器后再备份".into(),
            ));
        }
    }
    backup_bloodborne_saves_internal(
        roots,
        format,
        include_bbport_ini,
        export_dir,
        "bloodborne-saves",
        proc_root.is_none(),
    )
}

pub fn backup_bloodborne_saves(
    _db: &Database,
    format: &str,
    include_bbport_ini: bool,
    export_dir: Option<&str>,
) -> CoreResult<BloodborneSaveBackupResult> {
    let roots = BloodborneRoots::resolve_system();
    backup_bloodborne_saves_internal(
        &roots,
        format,
        include_bbport_ini,
        export_dir,
        "bloodborne-saves",
        true,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RestoreDestination {
    SkipMetadata,
    UserRel(String),
    BbportIni,
    AllowedDir,
}

fn is_valid_cusa_save_id(sid: &str) -> bool {
    let len = sid.len();
    (4..=24).contains(&len)
        && sid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Extract source save ID (if present) from a validated Bloodborne backup entry path.
/// Returns `(is_upstream_compat, source_save_id, is_bare_sprj0005)`.
fn inspect_bb_entry_save_id(clean_rel: &str, is_dir: bool) -> (bool, Option<String>, bool) {
    let segs: Vec<&str> = clean_rel.split('/').collect();
    if segs.is_empty() {
        return (false, None, false);
    }
    if let Some(sid) = segs[0].strip_suffix("_SPRJ0005") {
        if is_valid_cusa_save_id(sid) && (!is_dir || segs.len() >= 1) {
            return (true, Some(sid.to_string()), false);
        }
    }
    if segs[0] == "SPRJ0005" {
        return (true, None, true);
    }
    if clean_rel.starts_with("user/savedata/1/")
        && segs.len() >= 5
        && segs[4].eq_ignore_ascii_case("SPRJ0005")
        && is_valid_cusa_save_id(segs[3])
    {
        return (false, Some(segs[3].to_string()), false);
    }
    (false, None, false)
}

fn classify_bloodborne_restore_entry_mapped(
    clean_rel: &str,
    is_dir: bool,
    fallback_save_id: Option<&str>,
    selected_upstream_source_sid: Option<&str>,
    target_upstream_sid: Option<&str>,
) -> CoreResult<(RestoreDestination, &'static str)> {
    // Hard reject ANY forbidden or hidden path segment (settings.json, recompachievements, logs, etc.)
    if is_forbidden_backup_rel(clean_rel) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含禁止恢复的敏感或受限路径 '{}'，已拒绝恢复",
            clean_rel
        )));
    }

    let segs: Vec<&str> = clean_rel.split('/').collect();
    if segs.is_empty() {
        return Err(CoreError::SecurityViolation("备份包包含空路径条目".into()));
    }

    if is_dir {
        if clean_rel == "user"
            || clean_rel == "user/savedata"
            || clean_rel == "user/trophies"
            || clean_rel.starts_with("user/savedata/")
            || clean_rel.starts_with("user/trophies/")
        {
            return Ok((RestoreDestination::AllowedDir, "lindeck_snapshot"));
        }
        if segs[0] == "SPRJ0005"
            || segs[0]
                .strip_suffix("_SPRJ0005")
                .is_some_and(is_valid_cusa_save_id)
        {
            return Ok((RestoreDestination::AllowedDir, "upstream_compat"));
        }
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含允许范围之外的目录 '{}'，已拒绝恢复",
            clean_rel
        )));
    }

    // 1. LinDeck snapshot manifest
    if clean_rel == BLOODBORNE_BACKUP_MANIFEST_FILE {
        return Ok((RestoreDestination::SkipMetadata, "lindeck_snapshot"));
    }

    // 2. Optional `bbport.ini` (only at archive root)
    if clean_rel == "bbport.ini" {
        return Ok((RestoreDestination::BbportIni, "lindeck_snapshot"));
    }

    // 3. LinDeck snapshot files: `user/savedata/...` or `user/trophies/...`
    if (clean_rel.starts_with("user/savedata/") || clean_rel.starts_with("user/trophies/"))
        && segs.len() >= 3
    {
        let stripped = clean_rel.strip_prefix("user/").unwrap_or(clean_rel);
        return Ok((
            RestoreDestination::UserRel(stripped.to_string()),
            "lindeck_snapshot",
        ));
    }

    // 4. Upstream `bbport` export format A: `<save_id>_SPRJ0005/<subpath>`
    if let Some(sid) = segs[0].strip_suffix("_SPRJ0005") {
        if is_valid_cusa_save_id(sid) && segs.len() >= 2 {
            // If user selected a specific source save ID in a multi-ID archive, skip non-selected IDs
            if let Some(sel) = selected_upstream_source_sid {
                if !sid.eq_ignore_ascii_case(sel) {
                    return Ok((RestoreDestination::SkipMetadata, "upstream_compat"));
                }
            }
            let dest_sid = target_upstream_sid
                .map(str::trim)
                .filter(|s| is_valid_cusa_save_id(s))
                .unwrap_or(sid);
            let sub = segs[1..].join("/");
            return Ok((
                RestoreDestination::UserRel(format!("savedata/1/{}/SPRJ0005/{}", dest_sid, sub)),
                "upstream_compat",
            ));
        }
    }

    // 5. Upstream `bbport` export format B: `SPRJ0005/<subpath>`
    if segs[0] == "SPRJ0005" && segs.len() >= 2 {
        if let Some(sel) = selected_upstream_source_sid {
            if !sel.eq_ignore_ascii_case("SPRJ0005") {
                return Ok((RestoreDestination::SkipMetadata, "upstream_compat"));
            }
        }
        let sid = target_upstream_sid
            .or(fallback_save_id)
            .map(str::trim)
            .filter(|s| is_valid_cusa_save_id(s))
            .ok_or_else(|| {
                CoreError::InvalidInput(
                    "该外部备份包仅包含 SPRJ0005 目录且尚未配置游戏目录，无法确定目标存档 ID（如 CUSA03173），请先设置游戏目录后再恢复".into(),
                )
            })?;
        let sub = segs[1..].join("/");
        return Ok((
            RestoreDestination::UserRel(format!("savedata/1/{}/SPRJ0005/{}", sid, sub)),
            "upstream_compat",
        ));
    }

    Err(CoreError::SecurityViolation(format!(
        "安全策略已拦截：备份包包含允许范围之外的文件 '{}'，已拒绝恢复",
        clean_rel
    )))
}

fn classify_bloodborne_restore_entry(
    clean_rel: &str,
    is_dir: bool,
    fallback_save_id: Option<&str>,
) -> CoreResult<(RestoreDestination, &'static str)> {
    classify_bloodborne_restore_entry_mapped(clean_rel, is_dir, fallback_save_id, None, None)
}

/// P2-3: Post-write recoverability check verifying that a freshly written Bloodborne backup ZIP
/// satisfies the exact same Central Directory, policy, path whitelist, and non-empty checks
/// enforced during restore.
fn verify_bloodborne_backup_zip_recoverable(
    zip_path: &Path,
    fallback_save_id: Option<&str>,
    policy: &ZipSecurityPolicy,
) -> CoreResult<()> {
    let mut f = std::fs::File::open(zip_path)?;
    let (_file_len, cd_entries) =
        parse_zip_central_directory_with_limit(&mut f, policy.max_entries)?;
    if cd_entries.is_empty() {
        return Err(CoreError::CommandFailed(
            "生成的备份 ZIP 为空，可恢复性校验失败".into(),
        ));
    }
    let mut total_uncompressed: u64 = 0;
    let mut restorable_files = 0usize;
    for entry in &cd_entries {
        let (clean_rel, is_dir) = validate_zip_cd_entry_security(entry, policy)?;
        total_uncompressed = total_uncompressed
            .checked_add(entry.uncompressed_size as u64)
            .ok_or_else(|| CoreError::SecurityViolation("备份包体积校验溢出".into()))?;
        if total_uncompressed > policy.max_total_uncompressed_bytes {
            return Err(CoreError::SecurityViolation(
                "生成的备份 ZIP 总大小超过可恢复安全上限".into(),
            ));
        }
        let (dest, _) = classify_bloodborne_restore_entry(&clean_rel, is_dir, fallback_save_id)?;
        if !is_dir
            && (matches!(dest, RestoreDestination::UserRel(_))
                || dest == RestoreDestination::BbportIni)
        {
            restorable_files += 1;
        }
    }
    if restorable_files == 0 {
        return Err(CoreError::CommandFailed(
            "生成的备份 ZIP 未包含可恢复文件，可恢复性校验失败".into(),
        ));
    }
    Ok(())
}

fn validate_and_resolve_zip_path(roots: &BloodborneRoots, zip_path_raw: &str) -> CoreResult<PathBuf> {
    let trimmed = zip_path_raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
    {
        return Err(CoreError::InvalidInput("备份文件路径无效".into()));
    }
    let zip_path = expand_tilde_path(trimmed, &roots.home_dir);
    for comp in zip_path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份文件路径不允许包含相对穿越 '..'：{}",
                trimmed
            )));
        }
    }
    let mut zip_allowed_bases = vec![roots.home_dir.clone(), std::env::temp_dir()];
    zip_allowed_bases.extend(roots.media_roots.iter().cloned());
    check_no_intermediate_symlinks_under_bases(&zip_path, &zip_allowed_bases)?;

    let meta = std::fs::symlink_metadata(&zip_path)
        .map_err(|_| CoreError::NotFound(format!("找不到存档备份文件：{}", zip_path.display())))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝从符号链接或非普通文件恢复 '{}'",
            zip_path.display()
        )));
    }
    if !zip_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        return Err(CoreError::InvalidInput(
            "仅支持恢复 .zip 格式的《血源诅咒》存档备份包".into(),
        ));
    }
    Ok(zip_path)
}

/// P2-1: Read-only pre-restore ZIP inspection returning format, source save ID(s), active game
/// save ID, cross-region mismatch flag, and multi-ID selection requirement BEFORE touching disk.
pub fn inspect_bloodborne_backup_zip_with_roots(
    roots: &BloodborneRoots,
    zip_path_raw: &str,
) -> CoreResult<BloodborneBackupInspectResult> {
    let zip_path = validate_and_resolve_zip_path(roots, zip_path_raw)?;
    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let effective_user_dir = resolve_validated_user_dir(roots, &settings_map, false)?;
    let game_check = json_str_opt(&settings_map, "game_dir").and_then(|gd| {
        let dlc = json_str_opt(&settings_map, "dlc_dir");
        inspect_bloodborne_game_dir_with_roots(&gd, dlc.as_deref(), roots).ok()
    });
    let current_game_save_id = resolve_save_id(game_check.as_ref(), &effective_user_dir);

    let mut f = std::fs::File::open(&zip_path)?;
    let (_file_len, cd_entries) =
        parse_zip_central_directory_with_limit(&mut f, MAX_BB_BACKUP_ENTRIES)?;
    if cd_entries.is_empty() {
        return Err(CoreError::InvalidInput("备份 ZIP 为空，无法恢复".into()));
    }

    let mut total_uncompressed: u64 = 0;
    let mut entry_count: usize = 0;
    let mut has_bbport_ini = false;
    let mut detected_format = "lindeck_snapshot";
    let mut source_save_ids_set: BTreeSet<String> = BTreeSet::new();
    let mut has_bare_sprj0005 = false;

    for entry in &cd_entries {
        let (clean_rel, is_dir) = validate_zip_cd_entry_security(entry, &BB_ZIP_SECURITY_POLICY)?;
        total_uncompressed = total_uncompressed.saturating_add(entry.uncompressed_size as u64);
        if total_uncompressed > MAX_BB_BACKUP_TOTAL_BYTES {
            return Err(CoreError::SecurityViolation(
                "安全策略已拦截：备份包声明解压体积超过 512 MB 上限".into(),
            ));
        }
        // Check path allowlist & forbidden segments without failing on bare SPRJ0005 if game_dir unset
        let preview_fb = current_game_save_id.as_deref().or(Some("CUSA00000"));
        let (dest, fmt_hint) =
            classify_bloodborne_restore_entry(&clean_rel, is_dir, preview_fb)?;
        if fmt_hint == "upstream_compat" {
            detected_format = "upstream_compat";
        }
        let (_, opt_sid, is_bare) = inspect_bb_entry_save_id(&clean_rel, is_dir);
        if let Some(sid) = opt_sid {
            source_save_ids_set.insert(sid);
        }
        if is_bare {
            has_bare_sprj0005 = true;
        }
        if !is_dir {
            if dest == RestoreDestination::BbportIni {
                has_bbport_ini = true;
                entry_count += 1;
            } else if matches!(dest, RestoreDestination::UserRel(_)) {
                entry_count += 1;
            }
        }
    }

    if entry_count == 0 {
        return Err(CoreError::InvalidInput(
            "该 ZIP 备份包内不包含任何可恢复的《血源诅咒》存档或奖杯文件".into(),
        ));
    }

    let source_save_ids: Vec<String> = source_save_ids_set.into_iter().collect();
    let requires_source_selection = detected_format == "upstream_compat"
        && (source_save_ids.len() > 1 || (has_bare_sprj0005 && !source_save_ids.is_empty()));

    let recommended_target_save_id = if detected_format == "upstream_compat" {
        current_game_save_id
            .clone()
            .or_else(|| source_save_ids.first().cloned())
    } else {
        source_save_ids.first().cloned().or_else(|| current_game_save_id.clone())
    };

    let is_cross_region = detected_format == "upstream_compat"
        && recommended_target_save_id.as_deref().is_some_and(|target| {
            source_save_ids
                .iter()
                .any(|src| !src.eq_ignore_ascii_case(target))
        });

    let notice = if requires_source_selection {
        Some(format!(
            "该外部兼容备份包包含多个地区存档 ID（{}），请先选择需要导入的源存档版本。",
            source_save_ids.join("、")
        ))
    } else if is_cross_region {
        let src_label = source_save_ids
            .first()
            .map(String::as_str)
            .unwrap_or("未知");
        let tgt_label = recommended_target_save_id
            .as_deref()
            .unwrap_or("当前游戏");
        Some(format!(
            "检测到跨地区导入：备份包源存档 ID 为 {}，当前游戏有效存档 ID 为 {}。确认后将自动写入当前游戏目录 {} 以便直接读档。",
            src_label, tgt_label, tgt_label
        ))
    } else {
        None
    };

    let file_name = zip_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| zip_path.to_string_lossy().into_owned());

    Ok(BloodborneBackupInspectResult {
        zip_path: zip_path.to_string_lossy().into_owned(),
        file_name,
        detected_format: detected_format.into(),
        has_bbport_ini,
        entry_count,
        total_uncompressed_bytes: total_uncompressed,
        source_save_ids,
        has_bare_sprj0005,
        current_game_save_id,
        recommended_target_save_id,
        is_cross_region,
        requires_source_selection,
        notice,
    })
}

pub fn inspect_bloodborne_backup_zip(
    _db: &Database,
    zip_path: &str,
) -> CoreResult<BloodborneBackupInspectResult> {
    let roots = BloodborneRoots::resolve_system();
    inspect_bloodborne_backup_zip_with_roots(&roots, zip_path)
}

#[allow(clippy::too_many_arguments)]
fn collect_staged_bb_files_with_limits_mapped(
    staging_root: &Path,
    dir: &Path,
    depth: usize,
    fallback_save_id: Option<&str>,
    selected_upstream_source_sid: Option<&str>,
    target_upstream_sid: Option<&str>,
    max_single_file_bytes: u64,
    max_total_bytes: u64,
    max_entries: usize,
    total_bytes: &mut u64,
    out: &mut Vec<(RestoreDestination, PathBuf)>,
) -> CoreResult<()> {
    if depth > 10 {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：备份包目录嵌套深度超过安全上限".into(),
        ));
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let meta = std::fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：解压产物包含符号链接 '{}'，已中止恢复",
                p.display()
            )));
        }
        let rel_path = p
            .strip_prefix(staging_root)
            .map_err(|_| CoreError::SecurityViolation("恢复暂存路径越界".into()))?;
        let rel_str = rel_path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if meta.is_dir() {
            let _ = classify_bloodborne_restore_entry_mapped(
                &rel_str,
                true,
                fallback_save_id,
                selected_upstream_source_sid,
                target_upstream_sid,
            )?;
            collect_staged_bb_files_with_limits_mapped(
                staging_root,
                &p,
                depth + 1,
                fallback_save_id,
                selected_upstream_source_sid,
                target_upstream_sid,
                max_single_file_bytes,
                max_total_bytes,
                max_entries,
                total_bytes,
                out,
            )?;
        } else if meta.is_file() {
            let file_len = meta.len();
            if file_len > max_single_file_bytes {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：解压产物 '{}' 实际体积 ({} 字节) 超出单文件上限 ({} 字节)",
                    rel_str, file_len, max_single_file_bytes
                )));
            }
            *total_bytes = total_bytes.checked_add(file_len).ok_or_else(|| {
                CoreError::SecurityViolation("安全策略已拦截：解压产物累计体积整数溢出".into())
            })?;
            if *total_bytes > max_total_bytes {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：解压产物实际总体积 ({} 字节) 超出安全上限 ({} 字节)",
                    *total_bytes, max_total_bytes
                )));
            }
            let (dest, _) = classify_bloodborne_restore_entry_mapped(
                &rel_str,
                false,
                fallback_save_id,
                selected_upstream_source_sid,
                target_upstream_sid,
            )?;
            if dest != RestoreDestination::SkipMetadata {
                if out.len() >= max_entries {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：解压产物文件数量超出安全上限 ({})",
                        max_entries
                    )));
                }
                out.push((dest, p));
            }
        } else {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：解压产物包含非普通文件 '{}'",
                p.display()
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_staged_bb_files_with_limits(
    staging_root: &Path,
    dir: &Path,
    depth: usize,
    fallback_save_id: Option<&str>,
    max_single_file_bytes: u64,
    max_total_bytes: u64,
    max_entries: usize,
    total_bytes: &mut u64,
    out: &mut Vec<(RestoreDestination, PathBuf)>,
) -> CoreResult<()> {
    collect_staged_bb_files_with_limits_mapped(
        staging_root,
        dir,
        depth,
        fallback_save_id,
        None,
        None,
        max_single_file_bytes,
        max_total_bytes,
        max_entries,
        total_bytes,
        out,
    )
}

fn ensure_non_symlink_subdir(base: &Path, canon_base: &Path, segs: &[&str]) -> CoreResult<PathBuf> {
    let mut cursor = base.to_path_buf();
    for seg in segs {
        cursor.push(seg);
        match std::fs::symlink_metadata(&cursor) {
            Ok(m) => {
                if m.file_type().is_symlink() || !m.is_dir() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：目标路径段 '{}' 为符号链接或非目录",
                        cursor.display()
                    )));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&cursor)?;
            }
            Err(e) => return Err(CoreError::Io(e)),
        }
        let canon_cur = std::fs::canonicalize(&cursor)?;
        if !canon_cur.starts_with(canon_base) {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：目标路径 '{}' 逃逸出存档根目录",
                cursor.display()
            )));
        }
    }
    Ok(cursor)
}

fn stage_file_into_tree(
    src_file: &Path,
    tree_root: &Path,
    rel_subpath: &str,
) -> CoreResult<u64> {
    let src_meta = std::fs::symlink_metadata(src_file)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：待暂存文件 '{}' 为符号链接或非普通文件",
            src_file.display()
        )));
    }
    let expected_len = src_meta.len();
    let mut dst = tree_root.to_path_buf();
    for seg in rel_subpath.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：无效的暂存子路径 '{}'",
                rel_subpath
            )));
        }
        dst.push(seg);
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Same-filesystem rename from extract staging into clean assembled tree (fallback copy if needed)
    if std::fs::rename(src_file, &dst).is_err() {
        std::fs::copy(src_file, &dst)?;
    }
    let dst_meta = std::fs::symlink_metadata(&dst)?;
    if dst_meta.file_type().is_symlink() || !dst_meta.is_file() || dst_meta.len() != expected_len {
        return Err(CoreError::CommandFailed(format!(
            "暂存文件 '{}' 完整性验证失败",
            rel_subpath
        )));
    }
    Ok(expected_len)
}

fn verify_swapped_dir_files(dir: &Path, expected_files: &[(String, u64)]) -> CoreResult<()> {
    let dm = std::fs::symlink_metadata(dir)?;
    if dm.file_type().is_symlink() || !dm.is_dir() {
        return Err(CoreError::CommandFailed(format!(
            "恢复后目录 '{}' 状态异常",
            dir.display()
        )));
    }
    for (subpath, expected_len) in expected_files {
        let mut p = dir.to_path_buf();
        for seg in subpath.split('/') {
            p.push(seg);
        }
        let fm = std::fs::symlink_metadata(&p).map_err(|_| {
            CoreError::CommandFailed(format!("恢复后缺少预期文件 '{}'", subpath))
        })?;
        if fm.file_type().is_symlink() || !fm.is_file() || fm.len() != *expected_len {
            return Err(CoreError::CommandFailed(format!(
                "恢复后文件 '{}' 体积校验失败（实际 {}，预期 {}）",
                subpath,
                fm.len(),
                expected_len
            )));
        }
    }
    Ok(())
}

/// Core testable directory-level transactional restore (P1-4 + P2-1):
/// - Supports BOTH `lindeck_snapshot` and upstream `DEFLATED` exports.
/// - Automatically creates a fail-closed `pre-restore` snapshot before mutating live saves.
/// - For `upstream_compat`, targets the active game's effective save ID (matching `save_import.py`),
///   requiring explicit selection for multi-ID archives and explicit confirmation for cross-region imports.
/// - Stages complete `SPRJ0005` (and optional `trophies`) trees on the SAME target filesystem and
///   performs atomic directory-level swap + verification + full rollback on failure (preventing
///   stale character slots from mixing with restored saves).
#[allow(clippy::too_many_arguments)]
pub fn restore_bloodborne_saves_backup_with_roots_opts_and_hook(
    roots: &BloodborneRoots,
    zip_path_raw: &str,
    restore_bbport_ini: bool,
    opts: &BloodborneRestoreOptions,
    proc_root: Option<&Path>,
    fail_stage: Option<&str>,
) -> CoreResult<BloodborneSaveRestoreResult> {
    let (gr, lr) = match proc_root {
        Some(pr) => detect_bloodborne_running_processes_in_proc(pr),
        None => detect_bloodborne_running_processes(),
    };
    if gr || lr {
        return Err(CoreError::InvalidInput(
            "检测到《血源诅咒》游戏或上游启动器正在运行，请先完全退出游戏与启动器后再恢复存档".into(),
        ));
    }

    let zip_path = validate_and_resolve_zip_path(roots, zip_path_raw)?;

    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let effective_user_dir = resolve_validated_user_dir(roots, &settings_map, false)?;
    let game_check = json_str_opt(&settings_map, "game_dir").and_then(|gd| {
        let dlc = json_str_opt(&settings_map, "dlc_dir");
        inspect_bloodborne_game_dir_with_roots(&gd, dlc.as_deref(), roots).ok()
    });
    let current_game_save_id = resolve_save_id(game_check.as_ref(), &effective_user_dir);

    // 1. Pre-validate EVERY entry in ZIP Central Directory BEFORE touching live saves
    let mut f = std::fs::File::open(&zip_path)?;
    let (file_len, cd_entries) =
        parse_zip_central_directory_with_limit(&mut f, MAX_BB_BACKUP_ENTRIES)?;
    if cd_entries.is_empty() {
        return Err(CoreError::InvalidInput("备份 ZIP 为空，无法恢复".into()));
    }

    let mut total_uncompressed: u64 = 0;
    let mut pre_scanned: Vec<(ZipCdEntry, String, bool)> = Vec::with_capacity(cd_entries.len());
    let mut detected_format = "lindeck_snapshot";
    let mut upstream_source_sids_set: BTreeSet<String> = BTreeSet::new();
    let mut has_bare_sprj0005 = false;

    for entry in cd_entries {
        let (clean_rel, is_dir) = validate_zip_cd_entry_security(&entry, &BB_ZIP_SECURITY_POLICY)?;
        total_uncompressed = total_uncompressed.saturating_add(entry.uncompressed_size as u64);
        if total_uncompressed > MAX_BB_BACKUP_TOTAL_BYTES {
            return Err(CoreError::SecurityViolation(
                "安全策略已拦截：备份包声明解压体积超过 512 MB 上限".into(),
            ));
        }
        // Always check path whitelist & forbidden segments on every single entry first
        let preview_fb = current_game_save_id
            .as_deref()
            .or(opts.target_save_id.as_deref())
            .or(Some("CUSA00000"));
        let (_dest, fmt_hint) =
            classify_bloodborne_restore_entry(&clean_rel, is_dir, preview_fb)?;
        if fmt_hint == "upstream_compat" {
            detected_format = "upstream_compat";
            let (_, opt_sid, is_bare) = inspect_bb_entry_save_id(&clean_rel, is_dir);
            if let Some(sid) = opt_sid {
                upstream_source_sids_set.insert(sid);
            }
            if is_bare {
                has_bare_sprj0005 = true;
            }
        }
        pre_scanned.push((entry, clean_rel, is_dir));
    }

    // Resolve P2-1 source/target save ID mapping for `upstream_compat`
    let mut selected_source_sid: Option<String> = None;
    let mut effective_target_sid: Option<String> = None;
    let mut cross_region_mapped = false;

    if detected_format == "upstream_compat" {
        let mut available_sources: Vec<String> = upstream_source_sids_set.into_iter().collect();
        if has_bare_sprj0005 {
            available_sources.push("SPRJ0005".into());
        }
        if available_sources.len() > 1 {
            let req = opts
                .source_save_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    CoreError::InvalidInput(format!(
                        "该外部兼容备份包包含多个存档版本（{}），请先明确选择要导入的一个存档 ID",
                        available_sources.join("、")
                    ))
                })?;
            let matched = available_sources
                .iter()
                .find(|s| s.eq_ignore_ascii_case(req))
                .cloned()
                .ok_or_else(|| {
                    CoreError::InvalidInput(format!(
                        "所选源存档 ID '{}' 不存在于该备份包中（可选：{}）",
                        req,
                        available_sources.join("、")
                    ))
                })?;
            selected_source_sid = Some(matched);
        } else if let Some(only) = available_sources.first() {
            if let Some(req) = opts
                .source_save_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if !only.eq_ignore_ascii_case(req) {
                    return Err(CoreError::InvalidInput(format!(
                        "所选源存档 ID '{}' 与备份包内实际存档 ID '{}' 不一致",
                        req, only
                    )));
                }
            }
            selected_source_sid = Some(only.clone());
        }

        let explicit_target = match opts.target_save_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => {
                if !is_valid_cusa_save_id(t) {
                    return Err(CoreError::InvalidInput(format!(
                        "指定的目标存档 ID '{}' 格式无效（应为如 CUSA03023）",
                        t
                    )));
                }
                Some(t.to_string())
            }
            None => None,
        };

        let source_is_named_sid = selected_source_sid
            .as_deref()
            .filter(|s| !s.eq_ignore_ascii_case("SPRJ0005"));

        // Match upstream `save_import.py`: prefer explicit target -> active game's save ID -> source save ID
        let target_sid = explicit_target
            .or_else(|| current_game_save_id.clone())
            .or_else(|| source_is_named_sid.map(String::from))
            .ok_or_else(|| {
                CoreError::InvalidInput(
                    "该外部备份包仅包含 SPRJ0005 目录且尚未配置游戏目录，无法确定目标存档 ID（如 CUSA03173），请先设置游戏目录后再恢复".into(),
                )
            })?;

        if let Some(src_sid) = source_is_named_sid {
            if !src_sid.eq_ignore_ascii_case(&target_sid) {
                if !opts.confirm_cross_region {
                    return Err(CoreError::InvalidInput(format!(
                        "检测到跨地区存档导入：备份包源存档 ID 为 {}，目标游戏存档 ID 为 {}。请先确认跨地区导入后再执行恢复。",
                        src_sid, target_sid
                    )));
                }
                cross_region_mapped = true;
            }
        }
        effective_target_sid = Some(target_sid);
    }

    let mut validated: Vec<(ZipCdEntry, String, bool)> = Vec::with_capacity(pre_scanned.len());
    let mut restorable_file_count = 0usize;
    let mut all_stored = true;

    for (entry, clean_rel, is_dir) in pre_scanned {
        let (dest, _) = classify_bloodborne_restore_entry_mapped(
            &clean_rel,
            is_dir,
            current_game_save_id.as_deref(),
            selected_source_sid.as_deref(),
            effective_target_sid.as_deref(),
        )?;
        if !is_dir {
            if entry.compression_method != 0 {
                all_stored = false;
            }
            if matches!(dest, RestoreDestination::UserRel(_))
                || (restore_bbport_ini && dest == RestoreDestination::BbportIni)
            {
                restorable_file_count += 1;
            }
        }
        validated.push((entry, clean_rel, is_dir));
    }

    if restorable_file_count == 0 {
        return Err(CoreError::InvalidInput(
            "该 ZIP 备份包内不包含任何可恢复的《血源诅咒》存档或奖杯文件".into(),
        ));
    }

    // 2. Verify destination dirs are non-symlink & check disk headroom on target filesystem
    let backups_dir = roots.backups_dir();
    ensure_not_symlink(&backups_dir)?;
    ensure_not_symlink(&effective_user_dir)?;
    ensure_not_symlink(&roots.bb_data_dir)?;
    std::fs::create_dir_all(&backups_dir)?;
    std::fs::create_dir_all(&effective_user_dir)?;
    std::fs::create_dir_all(&roots.bb_data_dir)?;

    let canon_user_dir = std::fs::canonicalize(&effective_user_dir)?;
    let canon_bb_data = std::fs::canonicalize(&roots.bb_data_dir)?;

    let (_, b_free) = statvfs_nearest_existing_bytes(&backups_dir);
    check_disk_headroom(b_free, total_uncompressed, "生成恢复前安全快照")?;
    let (_, u_free) = statvfs_nearest_existing_bytes(&effective_user_dir);
    check_disk_headroom(u_free, total_uncompressed, "目标存储设备暂存与恢复存档")?;

    // 3. Auto-create fail-closed `pre-restore` safety snapshot BEFORE creating staging dirs or mutating saves
    let pre_restore_backup_path = match backup_bloodborne_saves_if_present_for_upgrade(
        roots,
        "pre-restore",
        false,
    )? {
        PreUpgradeSaveBackupOutcome::Created(b) => Some(b.backup_path),
        PreUpgradeSaveBackupOutcome::NoSavesPresent => None,
    };

    // 4. Extract into isolated RAII staging dir ON THE TARGET FILESYSTEM (`effective_user_dir`)
    //    so directory-level `fs::rename` is atomic and never hits EXDEV across mounts!
    let extract_staging = StagingDirGuard::create_with_prefix(&effective_user_dir, ".lindeck-extract-")?;
    if all_stored {
        for (entry, clean_rel, is_dir) in &validated {
            if *is_dir || clean_rel == BLOODBORNE_BACKUP_MANIFEST_FILE {
                continue;
            }
            let dest_in_stage = extract_staging.path.join(clean_rel);
            stream_extract_stored_zip_entry(&mut f, file_len, entry, &dest_in_stage)?;
        }
    } else {
        #[cfg(target_os = "linux")]
        {
            drop(f);
            let fb_owned = current_game_save_id.clone();
            let sel_owned = selected_source_sid.clone();
            let tgt_owned = effective_target_sid.clone();
            extract_deflate_zip_to_staging_linux(
                &zip_path,
                &extract_staging.path,
                &BB_ZIP_SECURITY_POLICY,
                &|clean_rel, is_dir| {
                    let _ = classify_bloodborne_restore_entry_mapped(
                        clean_rel,
                        is_dir,
                        fb_owned.as_deref(),
                        sel_owned.as_deref(),
                        tgt_owned.as_deref(),
                    )?;
                    Ok(())
                },
            )?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            return Err(CoreError::UnsupportedPlatform(
                "包含 Deflate 压缩条目的外部备份包仅在 SteamOS / Linux 环境下支持解压恢复".into(),
            ));
        }
    }

    // 5. Walk & validate extracted files with strict actual on-disk size/count limits
    let mut staged_files: Vec<(RestoreDestination, PathBuf)> = Vec::new();
    let mut actual_total_bytes = 0u64;
    collect_staged_bb_files_with_limits_mapped(
        &extract_staging.path,
        &extract_staging.path,
        0,
        current_game_save_id.as_deref(),
        selected_source_sid.as_deref(),
        effective_target_sid.as_deref(),
        MAX_BB_BACKUP_SINGLE_FILE_BYTES,
        MAX_BB_BACKUP_TOTAL_BYTES,
        MAX_BB_BACKUP_ENTRIES,
        &mut actual_total_bytes,
        &mut staged_files,
    )?;
    if staged_files.is_empty() {
        return Err(CoreError::InvalidInput(
            "解压后未找到有效的《血源诅咒》存档文件，未改动现有存档".into(),
        ));
    }

    // 6. Assemble complete directory trees in a same-filesystem staging root (per `<save_id>/SPRJ0005` + optional `trophies`)
    let assemble_staging = StagingDirGuard::create_with_prefix(&effective_user_dir, ".lindeck-stage-")?;
    let mut sprj_groups: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    let mut trophy_files: Vec<(String, PathBuf)> = Vec::new();
    let mut other_user_files: Vec<(String, PathBuf)> = Vec::new();
    let mut ini_src: Option<PathBuf> = None;

    for (dest, src_file) in staged_files {
        match dest {
            RestoreDestination::UserRel(rel_posix) => {
                let segs: Vec<&str> = rel_posix.split('/').collect();
                if segs.len() >= 5
                    && segs[0] == "savedata"
                    && segs[1] == "1"
                    && is_valid_cusa_save_id(segs[2])
                    && segs[3].eq_ignore_ascii_case("SPRJ0005")
                {
                    let sid = segs[2].to_string();
                    let sub = segs[4..].join("/");
                    sprj_groups.entry(sid).or_default().push((sub, src_file));
                } else if segs.len() >= 2 && segs[0] == "trophies" {
                    let sub = segs[1..].join("/");
                    trophy_files.push((sub, src_file));
                } else {
                    other_user_files.push((rel_posix, src_file));
                }
            }
            RestoreDestination::BbportIni => {
                if restore_bbport_ini {
                    ini_src = Some(src_file);
                }
            }
            RestoreDestination::SkipMetadata | RestoreDestination::AllowedDir => {}
        }
    }

    let mut staged_sprj_dirs: Vec<(String, PathBuf, Vec<(String, u64)>)> = Vec::new();
    for (sid, entries) in sprj_groups {
        let tree_root = assemble_staging.path.join("sprj").join(&sid).join("SPRJ0005");
        std::fs::create_dir_all(&tree_root)?;
        let mut verified_list = Vec::with_capacity(entries.len());
        for (sub, src_f) in entries {
            let sz = stage_file_into_tree(&src_f, &tree_root, &sub)?;
            verified_list.push((sub, sz));
        }
        staged_sprj_dirs.push((sid, tree_root, verified_list));
    }

    let staged_trophies_dir: Option<(PathBuf, Vec<(String, u64)>)> = if !trophy_files.is_empty() {
        let tree_root = assemble_staging.path.join("trophies");
        std::fs::create_dir_all(&tree_root)?;
        let mut verified_list = Vec::with_capacity(trophy_files.len());
        for (sub, src_f) in trophy_files {
            let sz = stage_file_into_tree(&src_f, &tree_root, &sub)?;
            verified_list.push((sub, sz));
        }
        Some((tree_root, verified_list))
    } else {
        None
    };

    // 7. P1-4 Directory-level transactional swap with full rollback on ANY error
    let tx = uuid::Uuid::new_v4().simple().to_string();
    let mut swapped_dirs: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let mut swapped_files: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();

    let swap_res: CoreResult<(usize, bool, Vec<String>)> = (|| {
        let mut restored_entries = 0usize;
        let mut restored_save_ids: Vec<String> = Vec::new();

        for (idx, (sid, staged_dir, expected_files)) in staged_sprj_dirs.iter().enumerate() {
            let sid_parent =
                ensure_non_symlink_subdir(&effective_user_dir, &canon_user_dir, &["savedata", "1", sid])?;
            let live_sprj = sid_parent.join("SPRJ0005");
            ensure_not_symlink(&live_sprj)?;

            let old_backup = if live_sprj.exists() {
                let lm = std::fs::symlink_metadata(&live_sprj)?;
                if !lm.is_dir() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：现有存档目标 '{}' 不是目录",
                        live_sprj.display()
                    )));
                }
                let bak = sid_parent.join(format!(".SPRJ0005.lindeck-old.{}", tx));
                std::fs::rename(&live_sprj, &bak)?;
                Some(bak)
            } else {
                None
            };
            swapped_dirs.push((live_sprj.clone(), old_backup));

            if fail_stage == Some("mid_sprj_swap") && idx == 0 {
                return Err(CoreError::CommandFailed(
                    "injected restore transactional failure: mid_sprj_swap".into(),
                ));
            }
            if fail_stage == Some("second_sprj_swap") && idx >= 1 {
                return Err(CoreError::CommandFailed(
                    "injected restore transactional failure: second_sprj_swap".into(),
                ));
            }

            std::fs::rename(staged_dir, &live_sprj)?;
            verify_swapped_dir_files(&live_sprj, expected_files)?;
            restored_entries += expected_files.len();
            restored_save_ids.push(sid.clone());
        }

        if let Some((ref staged_tr, ref expected_tr)) = staged_trophies_dir {
            let live_trophies = effective_user_dir.join("trophies");
            ensure_not_symlink(&live_trophies)?;
            let old_tr = if live_trophies.exists() {
                let tm = std::fs::symlink_metadata(&live_trophies)?;
                if !tm.is_dir() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：现有奖杯目标 '{}' 不是目录",
                        live_trophies.display()
                    )));
                }
                let bak = effective_user_dir.join(format!(".trophies.lindeck-old.{}", tx));
                std::fs::rename(&live_trophies, &bak)?;
                Some(bak)
            } else {
                None
            };
            swapped_dirs.push((live_trophies.clone(), old_tr));

            if fail_stage == Some("trophies_swap") {
                return Err(CoreError::CommandFailed(
                    "injected restore transactional failure: trophies_swap".into(),
                ));
            }

            std::fs::rename(staged_tr, &live_trophies)?;
            verify_swapped_dir_files(&live_trophies, expected_tr)?;
            restored_entries += expected_tr.len();
        }

        for (rel_posix, src_file) in &other_user_files {
            let mut target = effective_user_dir.clone();
            for seg in rel_posix.split('/') {
                target.push(seg);
            }
            let old_f = if target.is_file() {
                let bak = target
                    .parent()
                    .unwrap_or(&effective_user_dir)
                    .join(format!(
                        ".{}.lindeck-old.{}",
                        target
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "file".into()),
                        tx
                    ));
                std::fs::copy(&target, &bak)?;
                Some(bak)
            } else {
                None
            };
            swapped_files.push((target, old_f));
            safe_install_staged_file(src_file, &effective_user_dir, &canon_user_dir, rel_posix)?;
            restored_entries += 1;
        }

        let mut restored_ini = false;
        if let Some(ref src_ini) = ini_src {
            let live_ini = roots.bbport_ini_path();
            ensure_not_symlink(&live_ini)?;
            let old_ini = if live_ini.is_file() {
                let bak = roots.bb_data_dir.join(format!(".bbport.ini.lindeck-old.{}", tx));
                std::fs::copy(&live_ini, &bak)?;
                Some(bak)
            } else {
                None
            };
            swapped_files.push((live_ini, old_ini));

            if fail_stage == Some("before_ini_commit") {
                return Err(CoreError::CommandFailed(
                    "injected restore transactional failure: before_ini_commit".into(),
                ));
            }

            safe_install_staged_file(src_ini, &roots.bb_data_dir, &canon_bb_data, "bbport.ini")?;
            restored_ini = true;
            restored_entries += 1;
        }

        if fail_stage == Some("after_swap_before_commit") {
            return Err(CoreError::CommandFailed(
                "injected restore transactional failure: after_swap_before_commit".into(),
            ));
        }

        Ok((restored_entries, restored_ini, restored_save_ids))
    })();

    let (restored_entries, restored_ini, restored_save_ids) = match swap_res {
        Ok(ok) => {
            // Commit succeeded: remove all old directory/file backups
            for (_, old_opt) in swapped_dirs {
                if let Some(old_dir) = old_opt {
                    let _ = std::fs::remove_dir_all(&old_dir);
                }
            }
            for (_, old_opt) in swapped_files {
                if let Some(old_file) = old_opt {
                    let _ = std::fs::remove_file(&old_file);
                }
            }
            ok
        }
        Err(err) => {
            // Roll back ALL swapped files & directories in reverse order!
            for (live_file, old_opt) in swapped_files.into_iter().rev() {
                let _ = std::fs::remove_file(&live_file);
                if let Some(old_file) = old_opt {
                    if old_file.exists() {
                        let _ = std::fs::rename(&old_file, &live_file);
                    }
                }
            }
            for (live_dir, old_opt) in swapped_dirs.into_iter().rev() {
                if live_dir.exists() {
                    let _ = std::fs::remove_dir_all(&live_dir);
                }
                if let Some(old_dir) = old_opt {
                    if old_dir.exists() {
                        let _ = std::fs::rename(&old_dir, &live_dir);
                    }
                }
            }
            return Err(err);
        }
    };

    let safety_note = if pre_restore_backup_path.is_some() {
        "（已先自动备份原有存档至 backups/）"
    } else {
        ""
    };
    let region_note = if cross_region_mapped {
        format!(
            "（跨区导入：{} → {}）",
            selected_source_sid.as_deref().unwrap_or("未知"),
            effective_target_sid.as_deref().unwrap_or("当前游戏")
        )
    } else {
        String::new()
    };

    Ok(BloodborneSaveRestoreResult {
        restored_entries,
        restored_bbport_ini: restored_ini,
        detected_format: detected_format.into(),
        pre_restore_backup_path,
        target_user_dir: effective_user_dir.to_string_lossy().into_owned(),
        source_save_id: selected_source_sid,
        target_save_id: effective_target_sid,
        restored_save_ids,
        cross_region_mapped,
        message: format!(
            "已按目录级事务安全恢复 {} 个《血源诅咒》存档/奖杯文件{}{}",
            restored_entries, region_note, safety_note
        ),
    })
}

pub fn restore_bloodborne_saves_backup_with_roots(
    roots: &BloodborneRoots,
    zip_path_raw: &str,
    restore_bbport_ini: bool,
    proc_root: Option<&Path>,
) -> CoreResult<BloodborneSaveRestoreResult> {
    restore_bloodborne_saves_backup_with_roots_opts_and_hook(
        roots,
        zip_path_raw,
        restore_bbport_ini,
        &BloodborneRestoreOptions::default(),
        proc_root,
        None,
    )
}

pub fn restore_bloodborne_saves_backup(
    _db: &Database,
    zip_path: &str,
    restore_bbport_ini: bool,
    source_save_id: Option<String>,
    target_save_id: Option<String>,
    confirm_cross_region: Option<bool>,
) -> CoreResult<BloodborneSaveRestoreResult> {
    let roots = BloodborneRoots::resolve_system();
    let opts = BloodborneRestoreOptions {
        source_save_id,
        target_save_id,
        confirm_cross_region: confirm_cross_region.unwrap_or(false),
    };
    restore_bloodborne_saves_backup_with_roots_opts_and_hook(
        &roots,
        zip_path,
        restore_bbport_ini,
        &opts,
        None,
        None,
    )
}

/// Migrate saves & trophies from removable media `user_dir` back to default internal SSD
/// `~/.local/share/bbport/user` with SHA-256 verification, clearing `settings.json["user_dir"] = ""`
/// (`0o600`) while leaving the original files intact on removable media for safety.
pub fn migrate_bloodborne_saves_to_ssd_with_roots(
    roots: &BloodborneRoots,
    proc_root: Option<&Path>,
) -> CoreResult<BloodborneMigrateSavesResult> {
    let (gr, lr) = match proc_root {
        Some(pr) => detect_bloodborne_running_processes_in_proc(pr),
        None => detect_bloodborne_running_processes(),
    };
    if gr || lr {
        return Err(CoreError::InvalidInput(
            "检测到《血源诅咒》或启动器正在运行，请先完全退出后再迁移存档至内置 SSD".into(),
        ));
    }

    let (mut settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
    let dir_src = resolve_effective_user_dir_source(roots, &settings_map);
    if dir_src.extra_env_has_bb_user_dir {
        return Err(CoreError::InvalidInput(
            "上游启动器 extra_env 中配置了 BB_USER_DIR，会持续覆盖 user_dir 设置；请先在上游启动器「高级 -> 开发者」移除该 BB_USER_DIR 变量后再迁移至内置 SSD".into(),
        ));
    }
    if roots.bb_user_dir_env.is_some() {
        return Err(CoreError::InvalidInput(
            "当前环境变量 BB_USER_DIR 覆盖了存档目录，请先移除该环境变量后再迁移至内置 SSD".into(),
        ));
    }
    let source_user_dir = resolve_validated_user_dir(roots, &settings_map, true)?;
    let target_user_dir = resolve_non_symlink_dir_under_roots(
        &roots.default_ssd_user_dir().to_string_lossy(),
        &roots.home_dir,
        &roots.media_roots,
        false,
    )?;
    reject_secrets_dir_overlap(&target_user_dir, roots)?;

    if canonical_or_self(&source_user_dir) == canonical_or_self(&target_user_dir) {
        return Err(CoreError::InvalidInput(
            "当前存档目录已位于内置 SSD 默认路径，无需迁移".into(),
        ));
    }

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    collect_regular_files_non_symlink(
        &source_user_dir.join("savedata"),
        "savedata",
        6,
        MAX_BB_BACKUP_ENTRIES,
        &mut files,
    )?;
    let remaining = MAX_BB_BACKUP_ENTRIES.saturating_sub(files.len());
    collect_regular_files_non_symlink(
        &source_user_dir.join("trophies"),
        "trophies",
        6,
        remaining,
        &mut files,
    )?;
    files.retain(|(rel, _)| !is_forbidden_backup_rel(rel));

    let total_bytes: u64 = files
        .iter()
        .filter_map(|(_, p)| std::fs::symlink_metadata(p).ok().map(|m| m.len()))
        .sum();
    std::fs::create_dir_all(&target_user_dir)?;
    let canon_target = std::fs::canonicalize(&target_user_dir)?;
    let (_, free_bytes) = statvfs_nearest_existing_bytes(&target_user_dir);
    check_disk_headroom(free_bytes, total_bytes, "迁移存档至内置 SSD")?;

    // If default SSD user dir already has saves or trophies, create a `pre-migrate` safety snapshot
    // before overwriting any files on SSD.
    let mut existing_ssd_files: Vec<(String, PathBuf)> = Vec::new();
    collect_regular_files_non_symlink(
        &target_user_dir.join("savedata"),
        "user/savedata",
        6,
        MAX_BB_BACKUP_ENTRIES,
        &mut existing_ssd_files,
    )?;
    let ssd_rem = MAX_BB_BACKUP_ENTRIES.saturating_sub(existing_ssd_files.len());
    collect_regular_files_non_symlink(
        &target_user_dir.join("trophies"),
        "user/trophies",
        6,
        ssd_rem,
        &mut existing_ssd_files,
    )?;
    existing_ssd_files.retain(|(rel, _)| !is_forbidden_backup_rel(rel));

    let mut pre_migrate_backup: Option<String> = None;
    if !existing_ssd_files.is_empty() {
        let backups_dir = roots.backups_dir();
        ensure_not_symlink(&backups_dir)?;
        std::fs::create_dir_all(&backups_dir)?;
        let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let desired_name = format!("pre-migrate-snapshot-{}.zip", stamp);
        let dest_zip = resolve_unique_file_dest(&backups_dir, &desired_name);
        let manifest = BloodborneBackupManifest {
            schema_version: 1,
            format: "lindeck_snapshot".into(),
            save_id: scan_existing_save_ids(&target_user_dir).into_iter().next(),
            includes_bbport_ini: false,
            created_at: Utc::now().to_rfc3339(),
            entry_count: existing_ssd_files.len(),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        let extra = [(BLOODBORNE_BACKUP_MANIFEST_FILE, manifest_bytes.as_slice())];
        let _ = write_stored_zip_archive_with_policy(
            &dest_zip,
            &existing_ssd_files,
            &extra,
            &BB_ZIP_SECURITY_POLICY,
        )?;
        pre_migrate_backup = Some(dest_zip.to_string_lossy().into_owned());
    }

    let mut migrated_files = 0usize;
    let mut migrated_bytes = 0u64;

    for (rel_posix, src_path) in &files {
        let src_sha = compute_file_sha256_hex(src_path)?;
        let src_len = std::fs::symlink_metadata(src_path)?.len();
        safe_install_staged_file(src_path, &target_user_dir, &canon_target, rel_posix)?;

        let mut dest_path = target_user_dir.clone();
        for seg in rel_posix.split('/') {
            dest_path.push(seg);
        }
        let dest_sha = compute_file_sha256_hex(&dest_path)?;
        if !ct_eq_sha256(&src_sha, &dest_sha) {
            return Err(CoreError::SecurityViolation(format!(
                "迁移文件 '{}' SHA-256 校验不一致，已中止（外置原文件已完整保留）",
                rel_posix
            )));
        }
        migrated_files += 1;
        migrated_bytes = migrated_bytes.saturating_add(src_len);
    }

    settings_map.insert("user_dir".into(), Value::String(String::new()));
    write_settings_json_map(&roots.bb_launcher_settings_path, &settings_map)?;

    let pre_note = if pre_migrate_backup.is_some() {
        "，已先自动备份内置 SSD 原有存档至 backups/"
    } else {
        ""
    };
    Ok(BloodborneMigrateSavesResult {
        source_user_dir: source_user_dir.to_string_lossy().into_owned(),
        target_user_dir: target_user_dir.to_string_lossy().into_owned(),
        migrated_files,
        migrated_bytes,
        message: format!(
            "已将 {} 个存档/奖杯文件安全迁移至内置 SSD（SHA-256 校验一致，外置存储原文件已保留作双保险{}）",
            migrated_files, pre_note
        ),
    })
}

pub fn migrate_bloodborne_saves_to_ssd(_db: &Database) -> CoreResult<BloodborneMigrateSavesResult> {
    let roots = BloodborneRoots::resolve_system();
    migrate_bloodborne_saves_to_ssd_with_roots(&roots, None)
}

// ==================== Recent Log Reader ====================

pub fn read_bloodborne_recent_log_with_roots(
    roots: &BloodborneRoots,
) -> CoreResult<BloodborneRecentLog> {
    let logs_dir = roots.logs_dir();
    let dir_meta = match std::fs::symlink_metadata(&logs_dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BloodborneRecentLog::default());
        }
        Err(e) => return Err(CoreError::Io(e)),
    };
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：日志目录 '{}' 为符号链接或非目录",
            logs_dir.display()
        )));
    }

    // P3-2: Prioritize `.log` files and strictly ignore performance telemetry CSVs
    // (`.frames.csv`, `.readbacks.csv`, or any `.csv`) written alongside logs by upstream `run.sh`.
    let mut newest_log: Option<(SystemTime, PathBuf, String)> = None;
    let mut newest_txt: Option<(SystemTime, PathBuf, String)> = None;
    for entry in std::fs::read_dir(&logs_dir)?.flatten() {
        let p = entry.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if m.file_type().is_symlink() || !m.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let lower_name = name.to_ascii_lowercase();
        if lower_name.ends_with(".csv") {
            continue;
        }
        let mtime = m.modified().unwrap_or(UNIX_EPOCH);
        let is_better = |cur: &Option<(SystemTime, PathBuf, String)>| -> bool {
            match cur {
                None => true,
                Some((best_t, _, best_name)) => mtime > *best_t || (mtime == *best_t && name > *best_name),
            }
        };
        if lower_name.ends_with(".log") {
            if is_better(&newest_log) {
                newest_log = Some((mtime, p, name));
            }
        } else if lower_name.ends_with(".txt") && is_better(&newest_txt) {
            newest_txt = Some((mtime, p, name));
        }
    }

    let Some((mtime, log_path, file_name)) = newest_log.or(newest_txt) else {
        return Ok(BloodborneRecentLog::default());
    };

    let mut f = std::fs::File::open(&log_path)?;
    let file_len = f.metadata()?.len();
    let mut byte_truncated = false;
    let mut buf = Vec::new();
    if file_len > MAX_RECENT_LOG_BYTES {
        byte_truncated = true;
        f.seek(SeekFrom::Start(file_len - MAX_RECENT_LOG_BYTES))?;
        f.take(MAX_RECENT_LOG_BYTES).read_to_end(&mut buf)?;
    } else {
        f.take(MAX_RECENT_LOG_BYTES).read_to_end(&mut buf)?;
    }

    let raw_str = String::from_utf8_lossy(&buf);
    let normalized = raw_str.replace("\r\n", "\n").replace('\r', "\n");
    let body = if byte_truncated {
        normalized
            .split_once('\n')
            .map(|(_, rest)| rest)
            .unwrap_or(&normalized)
    } else {
        normalized.as_str()
    };

    let all_lines: Vec<&str> = body.lines().collect();
    let line_truncated = all_lines.len() > MAX_RECENT_LOG_LINES;
    let tail_lines = if line_truncated {
        &all_lines[all_lines.len() - MAX_RECENT_LOG_LINES..]
    } else {
        &all_lines[..]
    };
    let content = tail_lines.join("\n");
    let diagnosis = diagnose_bloodborne_log_text(&content);

    Ok(BloodborneRecentLog {
        log_path: Some(log_path.to_string_lossy().into_owned()),
        file_name: Some(file_name),
        modified_at: Some(format_system_time_rfc3339(mtime)),
        line_count: tail_lines.len(),
        truncated: byte_truncated || line_truncated,
        content,
        diagnosis,
    })
}

pub fn read_bloodborne_recent_log(_db: &Database) -> CoreResult<BloodborneRecentLog> {
    let roots = BloodborneRoots::resolve_system();
    read_bloodborne_recent_log_with_roots(&roots)
}

// ==================== Hub Overview Aggregator (`inspect_bloodborne_hub`) ====================

pub fn inspect_bloodborne_hub_with_roots(
    db: &Database,
    roots: &BloodborneRoots,
    check_remote: bool,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<BloodborneHubOverview> {
    let cfg = db.get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)?;
    let runtime_dir = roots.runtime_dir();

    // 1. Environment probes
    let (vulkan_1_3_supported, vulkan_gpu_name, vulkan_detail) = probe_vulkan_1_3();
    let (free_memory_mb, total_memory_mb) = probe_memory_mb();
    let memory_ok = free_memory_mb >= 5800;
    let (cjk_font_detected, cjk_font_path) = probe_cjk_font(&roots.home_dir);
    let (_, int_free) = statvfs_nearest_existing_bytes(&roots.home_dir);
    let internal_free_bytes = (int_free > 0).then_some(int_free);
    let microsd_mounts = build_storage_mounts(&roots.media_roots);

    // 2. Runtime & Rollback state
    let (runtime_health, runtime_health_detail, runtime_meta, runtime_size_bytes) =
        check_bloodborne_runtime_health_bounds(&runtime_dir, min_bytes, max_bytes, false);
    let runtime_installed = runtime_health == "ready";
    let runtime_version = if runtime_health != "not_installed" {
        runtime_meta
            .as_ref()
            .map(|m| m.build_version.clone())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let upstream_tag = if runtime_health != "not_installed" {
        runtime_meta
            .as_ref()
            .map(|m| m.upstream_tag.clone())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let installed_seq = runtime_meta.as_ref().map(|m| m.release_sequence).unwrap_or(0);

    let prev_candidate = check_rollback_candidate_bounds(&runtime_dir, min_bytes, max_bytes, false);
    let rollback_available = prev_candidate.is_some();
    let previous_version = prev_candidate.as_ref().map(|m| m.build_version.clone());
    let previous_installed_at = prev_candidate.as_ref().map(|m| m.installed_at.clone());

    // Remote check (only hit network when `check_remote == true`; otherwise reuse cached session check)
    #[cfg(target_os = "linux")]
    if check_remote {
        let fetched = fetch_verified_signed_manifest_dual_source(
            BLOODBORNE_MIRROR_GITCODE_REPO,
            BLOODBORNE_MIRROR_GITHUB_REPO,
            BLOODBORNE_RUNTIME_TAG,
            BLOODBORNE_MANIFEST_FILE,
            BLOODBORNE_RUNTIME_ID,
            BLOODBORNE_PROVIDER,
            cfg.max_seen_release_sequence,
        );
        let entry = match fetched {
            Ok(ok) => CachedRemoteCheck {
                manifest: Some(ok.manifest),
                error: None,
            },
            Err(e) => CachedRemoteCheck {
                manifest: None,
                error: Some(e.to_string()),
            },
        };
        *remote_check_cache().lock() = Some(entry);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = check_remote;

    let cached_remote = remote_check_cache().lock().clone();
    let latest_remote_version = cached_remote
        .as_ref()
        .and_then(|c| c.manifest.as_ref().map(|m| m.build_version.clone()));
    let latest_remote_sequence = cached_remote
        .as_ref()
        .and_then(|c| c.manifest.as_ref().map(|m| m.release_sequence));
    let latest_remote_size_bytes = cached_remote
        .as_ref()
        .and_then(|c| c.manifest.as_ref().map(|m| m.size));
    let remote_check_error = cached_remote.as_ref().and_then(|c| c.error.clone());

    let update_available = match (&latest_remote_version, latest_remote_sequence) {
        (Some(rem_ver), Some(rem_seq)) if runtime_installed => {
            let is_newer = rem_seq > installed_seq
                || (rem_seq == installed_seq && runtime_version.as_deref() != Some(rem_ver.as_str()));
            let is_skipped = cfg.skipped_build_version.as_deref() == Some(rem_ver.as_str());
            is_newer && !is_skipped
        }
        _ => false,
    };

    let (is_game_running, is_launcher_running) = detect_bloodborne_running_processes();

    // 3. Live upstream config & dynamic saves
    let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)
        .unwrap_or_else(|_| (Map::new(), false));
    let (ini_text, _) =
        read_bbport_ini_text(&roots.bbport_ini_path()).unwrap_or_else(|_| (String::new(), false));
    let ini_map = parse_flat_ini(&ini_text);

    let game_dir = json_str_opt(&settings_map, "game_dir");
    let dlc_dir = json_str_opt(&settings_map, "dlc_dir");

    let (game_dir_storage, game_dir_mounted, game_check) = match game_dir.as_deref() {
        Some(gd) => {
            let p = Path::new(gd);
            let (storage_kind, _) = classify_storage_location(p, roots);
            match inspect_bloodborne_game_dir_with_roots(gd, dlc_dir.as_deref(), roots) {
                Ok(check) => (storage_kind, true, Some(check)),
                Err(e) => {
                    let msg = e.to_string();
                    (
                        storage_kind,
                        false,
                        Some(BloodborneGameDirCheck {
                            game_dir: gd.to_string(),
                            dlc_dir: dlc_dir.clone(),
                            ready_to_play: false,
                            verification_tier: "unsupported".into(),
                            checks: vec![BloodborneCheckItem {
                                id: "game_dir_access".into(),
                                label: "游戏目录访问".into(),
                                status: "fail".into(),
                                detail: msg.clone(),
                            }],
                            blocking_issues: vec![msg],
                            ..BloodborneGameDirCheck::default()
                        }),
                    )
                }
            }
        }
        None => ("unset".into(), false, None),
    };

    let saves_ov = inspect_bloodborne_saves_with_roots(roots, &settings_map, game_check.as_ref());
    let effective_savedata_dir = saves_ov.save_id.as_ref().map(|sid| {
        PathBuf::from(&saves_ov.effective_user_dir)
            .join("savedata")
            .join("1")
            .join(sid)
            .join("SPRJ0005")
            .to_string_lossy()
            .into_owned()
    });
    let latest_backup_at = saves_ov.backups.first().map(|b| b.created_at.clone());
    let backup_count = saves_ov.backups.len();
    let save_file_count = saves_ov.save_slots.len();
    let trophy_count = saves_ov.trophies.len();
    let saves_total_bytes = saves_ov
        .savedata_total_bytes
        .saturating_add(saves_ov.trophies_total_bytes);

    // 4. Preset state
    let diff = evaluate_preset_diff(&settings_map, &ini_map, cfg.preset_snapshot.is_some());
    let current_output_res = ini_map
        .get("output_res")
        .cloned()
        .unwrap_or_else(|| "auto".into());
    let current_upscaler = ini_map
        .get("upscaler")
        .cloned()
        .unwrap_or_else(|| "off".into());
    let current_preset = ini_map
        .get("preset")
        .cloned()
        .unwrap_or_else(|| "未设置".into());
    let current_fps_mode = json_str_opt(&settings_map, "fps_mode").unwrap_or_else(|| "cap".into());
    let current_fps_limit = json_u32_opt(&settings_map, "fps_limit").unwrap_or(30);
    let current_frame_gen = ini_map
        .get("frame_generation")
        .cloned()
        .unwrap_or_else(|| "off".into());
    let current_ui_language =
        json_str_opt(&settings_map, "ui_language").unwrap_or_else(|| "en_US".into());

    // 5. Steam shortcut state
    let steam_root = find_primary_steam_root(&roots.home_dir);
    let steam_accounts = steam_root
        .as_deref()
        .map(discover_steam_accounts)
        .unwrap_or_default();
    let active_account = cfg
        .managed_steam_account_id
        .as_deref()
        .and_then(|aid| steam_accounts.iter().find(|a| a.account_id == aid).cloned())
        .or_else(|| steam_accounts.first().cloned());

    let compat_map = steam_root
        .as_deref()
        .map(|r| read_compat_tool_mapping_file(&r.join("config/config.vdf")))
        .unwrap_or_default();
    let shortcuts = active_account
        .as_ref()
        .and_then(|a| read_shortcuts_file(Path::new(&a.shortcuts_vdf_path)).ok())
        .unwrap_or_default();

    let wrapper_path = roots.wrapper_path();
    let mut managed_shortcut_present = false;
    let mut managed_shortcut_appid = None;
    let mut managed_shortcut_name = Some(BLOODBORNE_SHORTCUT_NAME.to_string());
    let mut managed_shortcut_has_stale_proton = false;
    let mut external_bloodborne_shortcuts = Vec::new();

    let active_acct_id = active_account.as_ref().map(|a| a.account_id.as_str());
    let managed_match = active_acct_id.and_then(|aid| {
        find_managed_bloodborne_shortcut(
            &shortcuts,
            &wrapper_path,
            aid,
            cfg.managed_steam_account_id.as_deref(),
            cfg.managed_steam_appid,
        )
    });
    if let Some(sc) = managed_match {
        managed_shortcut_present = true;
        managed_shortcut_appid = Some(sc.appid_u32);
        managed_shortcut_name = Some(sc.app_name.clone());
        managed_shortcut_has_stale_proton = compat_map
            .get(&sc.appid_u32)
            .is_some_and(|c| !c.name.trim().is_empty());
    }

    for sc in &shortcuts {
        if managed_shortcut_appid == Some(sc.appid_u32)
            || is_lindeck_managed_bloodborne_shortcut(
                sc,
                &wrapper_path,
                active_acct_id,
                cfg.managed_steam_account_id.as_deref(),
                cfg.managed_steam_appid,
            )
        {
            continue;
        }
        if is_external_bloodborne_shortcut(
            sc,
            &wrapper_path,
            active_acct_id,
            cfg.managed_steam_account_id.as_deref(),
            cfg.managed_steam_appid,
        ) {
            let label = if sc.app_name.trim().is_empty() {
                shortcut_exe_clean(sc).to_string()
            } else {
                format!("{} ({})", sc.app_name.trim(), shortcut_exe_clean(sc))
            };
            external_bloodborne_shortcuts.push(label);
        }
    }

    Ok(BloodborneHubOverview {
        vulkan_1_3_supported,
        vulkan_gpu_name,
        vulkan_detail,
        free_memory_mb,
        total_memory_mb,
        memory_ok,
        cjk_font_detected,
        cjk_font_path,
        internal_free_bytes,
        microsd_mounts,
        runtime_health,
        runtime_health_detail,
        runtime_installed,
        runtime_version,
        upstream_tag,
        provider: BLOODBORNE_PROVIDER.into(),
        runtime_path: roots.appimage_path().to_string_lossy().into_owned(),
        wrapper_path: wrapper_path.to_string_lossy().into_owned(),
        runtime_size_bytes,
        use_extract_and_run: cfg.use_extract_and_run,
        rollback_available,
        previous_version,
        previous_installed_at,
        latest_remote_version,
        latest_remote_sequence,
        latest_remote_size_bytes,
        update_available,
        skipped_version: cfg.skipped_build_version,
        remote_check_error,
        is_game_running,
        is_launcher_running,
        game_dir,
        game_dir_storage,
        game_dir_mounted,
        dlc_dir,
        game_check,
        effective_user_dir: saves_ov.effective_user_dir,
        effective_savedata_dir,
        save_id: saves_ov.save_id,
        saves_storage_location: saves_ov.saves_storage_location,
        saves_on_removable_warning: saves_ov.saves_on_removable_warning,
        user_dir_warning: saves_ov.user_dir_warning,
        saves_total_bytes,
        save_file_count,
        trophy_count,
        latest_backup_at,
        backup_count,
        preset_applied: diff.preset_already_applied,
        preset_can_revert: diff.can_revert,
        current_output_res,
        current_upscaler,
        current_preset,
        current_fps_mode,
        current_fps_limit,
        current_frame_gen,
        current_ui_language,
        steam_accounts,
        managed_shortcut_present,
        managed_shortcut_appid,
        managed_shortcut_name,
        managed_shortcut_has_stale_proton,
        external_bloodborne_shortcuts,
    })
}

pub fn inspect_bloodborne_hub(
    db: &Database,
    check_remote: bool,
) -> CoreResult<BloodborneHubOverview> {
    let roots = BloodborneRoots::resolve_system();
    inspect_bloodborne_hub_with_roots(
        db,
        &roots,
        check_remote,
        MIN_BLOODBORNE_APPIMAGE_BYTES,
        MAX_BLOODBORNE_APPIMAGE_BYTES,
    )
}

// ==================== Native Desktop Pickers & Folder Opener ====================

/// Native KDE (`kdialog`) / GTK (`zenity`) picker for `"game" | "dlc" | "backup_export" | "backup_zip"`.
pub fn pick_bloodborne_folder(kind: &str) -> CoreResult<Option<String>> {
    let norm = kind.trim().to_ascii_lowercase();
    let (title, is_zip_file) = match norm.as_str() {
        "game" => ("选择《血源诅咒》v1.09 解包游戏目录 - LinDeck", false),
        "dlc" => ("选择《血源诅咒》DLC 授权目录 - LinDeck", false),
        "backup_export" => ("选择存档备份导出目录（如 TF 卡） - LinDeck", false),
        "backup_zip" => ("选择《血源诅咒》存档备份包 (.zip) - LinDeck", true),
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的选择器类型：{}（允许：game / dlc / backup_export / backup_zip）",
                other
            )));
        }
    };

    #[cfg(target_os = "linux")]
    {
        let roots = BloodborneRoots::resolve_system();
        let start_dir = if is_zip_file {
            if roots.backups_dir().is_dir() {
                roots.backups_dir()
            } else {
                roots.home_dir.clone()
            }
        } else if norm == "backup_export" && !roots.media_roots.is_empty() {
            roots.media_roots[0].clone()
        } else if !roots.media_roots.is_empty() && Path::new("/run/media").is_dir() {
            PathBuf::from("/run/media")
        } else if roots.home_dir.join("Games").is_dir() {
            roots.home_dir.join("Games")
        } else {
            roots.home_dir.clone()
        };
        let start_str = start_dir.to_string_lossy().into_owned();

        let kd_out = if is_zip_file {
            host_command("kdialog")
                .args([
                    "--title",
                    title,
                    "--getopenfilename",
                    &start_str,
                    "*.zip *.ZIP|《血源诅咒》存档备份包 (.zip)",
                ])
                .output()
        } else {
            host_command("kdialog")
                .args(["--title", title, "--getexistingdirectory", &start_str])
                .output()
        };
        if let Ok(out) = kd_out {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        let zn_out = if is_zip_file {
            host_command("zenity")
                .args([
                    "--file-selection",
                    &format!("--title={}", title),
                    "--file-filter=《血源诅咒》存档备份包 (.zip) | *.zip *.ZIP",
                    &format!("--filename={}/", start_str.trim_end_matches('/')),
                ])
                .output()
        } else {
            host_command("zenity")
                .args([
                    "--file-selection",
                    "--directory",
                    &format!("--title={}", title),
                    &format!("--filename={}/", start_str.trim_end_matches('/')),
                ])
                .output()
        };
        if let Ok(out) = zn_out {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        Err(CoreError::UnsupportedPlatform(
            "未检测到系统文件选择器（kdialog / zenity）".into(),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (title, is_zip_file);
        Err(CoreError::UnsupportedPlatform(
            "原生文件/目录选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

pub fn resolve_bloodborne_folder_with_roots(
    roots: &BloodborneRoots,
    kind: &str,
) -> CoreResult<PathBuf> {
    let dir = match kind.trim().to_ascii_lowercase().as_str() {
        "game" => {
            let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
            let gd = json_str_opt(&settings_map, "game_dir").ok_or_else(|| {
                CoreError::NotFound("尚未配置《血源诅咒》游戏目录".into())
            })?;
            return resolve_non_symlink_dir_under_roots(
                &gd,
                &roots.home_dir,
                &roots.media_roots,
                true,
            );
        }
        "saves" | "savedata" => {
            let (settings_map, _) = read_settings_json_map(&roots.bb_launcher_settings_path)?;
            let user_dir = resolve_validated_user_dir(roots, &settings_map, false)?;
            let sd = user_dir.join("savedata");
            ensure_not_symlink(&sd)?;
            if sd.is_dir() {
                sd
            } else {
                user_dir
            }
        }
        "backups" => roots.backups_dir(),
        "logs" => roots.logs_dir(),
        "runtime" => roots.runtime_dir(),
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的目录类型：{}（允许：game / saves / backups / logs / runtime）",
                other
            )));
        }
    };
    ensure_not_symlink(&dir)?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn open_bloodborne_folder(_db: &Database, kind: &str) -> CoreResult<String> {
    let roots = BloodborneRoots::resolve_system();
    let dir = resolve_bloodborne_folder_with_roots(&roots, kind)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        let child = host_command("xdg-open")
            .arg(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("调用 xdg-open 打开目录失败：{}", e)))?;
        reap_child_process(child);
        Ok(format!("已打开目录：{}", dir.display()))
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(format!(
            "打开目录 '{}' 仅在 SteamOS / Linux 桌面环境下可用",
            dir.display()
        )))
    }
}

// ==================== Comprehensive Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::games::classify_shortcut_recipe;
    use crate::core::runtime_download::{SignedRuntimeChunk, SignedRuntimeUpstream};
    use crate::core::save_archive::write_stored_zip_archive;
    use crate::core::steam_vdf::{
        upsert_compat_tool_mapping_file, upsert_shortcut_file, UpsertShortcutParams,
    };
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    fn make_temp_roots(tag: &str) -> (PathBuf, Database, BloodborneRoots) {
        let base = std::env::temp_dir().join(format!("lindeck_bb_{}_{}", tag, Uuid::new_v4()));
        let home_dir = base.join("home");
        let data_dir = base.join("lindeck_data");
        let bb_data_dir = home_dir.join(".local").join("share").join("bbport");
        let bb_cfg = home_dir
            .join(".config")
            .join("bbport-launcher")
            .join("settings.json");
        let sd_mount = base.join("media").join("mmcblk0p1");
        std::fs::create_dir_all(&home_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&bb_data_dir).unwrap();
        std::fs::create_dir_all(&sd_mount).unwrap();

        let db = Database::open(&base.join("test.db")).expect("open test db");
        let roots = BloodborneRoots {
            home_dir,
            data_dir,
            bb_data_dir,
            bb_launcher_settings_path: bb_cfg,
            bb_user_dir_env: None,
            media_roots: vec![sd_mount],
        };
        (base, db, roots)
    }

    fn build_synthetic_sfo(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut key_table = Vec::new();
        let mut data_table = Vec::new();
        let mut index_entries: Vec<(u16, u16, u32, u32, u32)> = Vec::new();

        for &(k, v) in entries {
            let key_off = key_table.len() as u16;
            key_table.extend_from_slice(k.as_bytes());
            key_table.push(0);

            let data_off = data_table.len() as u32;
            let mut val_bytes = v.as_bytes().to_vec();
            val_bytes.push(0);
            let data_len = val_bytes.len() as u32;
            let data_max_len = (data_len + 3) & !3;
            data_table.extend_from_slice(&val_bytes);
            while data_table.len() < (data_off + data_max_len) as usize {
                data_table.push(0);
            }
            index_entries.push((key_off, 0x0204u16, data_len, data_max_len, data_off));
        }

        while key_table.len() % 4 != 0 {
            key_table.push(0);
        }

        let key_table_start = (20 + index_entries.len() * 16) as u32;
        let data_table_start = key_table_start + key_table.len() as u32;

        let mut out = Vec::new();
        out.extend_from_slice(b"\x00PSF");
        out.extend_from_slice(&0x0000_0101u32.to_le_bytes());
        out.extend_from_slice(&key_table_start.to_le_bytes());
        out.extend_from_slice(&data_table_start.to_le_bytes());
        out.extend_from_slice(&(index_entries.len() as u32).to_le_bytes());
        for (k_off, fmt, len, max_len, d_off) in index_entries {
            out.extend_from_slice(&k_off.to_le_bytes());
            out.extend_from_slice(&fmt.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&max_len.to_le_bytes());
            out.extend_from_slice(&d_off.to_le_bytes());
        }
        out.extend_from_slice(&key_table);
        out.extend_from_slice(&data_table);
        out
    }

    fn create_mock_bb_game_dir(
        dir: &Path,
        title_id: &str,
        app_ver: &str,
        with_libc: bool,
        with_fios2: bool,
    ) {
        std::fs::create_dir_all(dir.join("sce_module")).unwrap();
        std::fs::create_dir_all(dir.join("sce_sys")).unwrap();
        std::fs::create_dir_all(dir.join("dvdroot_ps4").join("shader")).unwrap();
        std::fs::write(dir.join("eboot.bin"), b"MOCK_EBOOT_BINARY").unwrap();
        if with_libc {
            std::fs::write(dir.join("sce_module/libc.prx"), b"MOCK_LIBC").unwrap();
        }
        if with_fios2 {
            std::fs::write(dir.join("sce_module/libSceFios2.prx"), b"MOCK_FIOS2").unwrap();
        }
        let sfo = build_synthetic_sfo(&[
            ("TITLE_ID", title_id),
            ("APP_VER", app_ver),
            ("TITLE", "Bloodborne"),
            ("INSTALL_DIR_SAVEDATA", title_id),
        ]);
        std::fs::write(dir.join("sce_sys/param.sfo"), sfo).unwrap();
        std::fs::write(
            dir.join("dvdroot_ps4/shader/shader_01.sbd.dcx"),
            b"MOCK_SHADER_BYTES",
        )
        .unwrap();
    }

    fn make_mock_elf64_x86_64(payload_tag: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0u8; 4096];
        bytes[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        bytes[4] = 2; // ELF64
        bytes[5] = 1; // little-endian
        bytes[18..20].copy_from_slice(&62u16.to_le_bytes()); // x86_64
        bytes[64..64 + payload_tag.len()].copy_from_slice(payload_tag);
        bytes
    }

    fn make_manifest_for_bytes(
        build_version: &str,
        seq: u64,
        bytes: &[u8],
    ) -> SignedRuntimeManifest {
        let sha = format!("{:x}", Sha256::digest(bytes));
        SignedRuntimeManifest {
            schema_version: 1,
            runtime_id: BLOODBORNE_RUNTIME_ID.into(),
            provider: BLOODBORNE_PROVIDER.into(),
            display_name: "Bloodborne Test".into(),
            platform: "linux".into(),
            arch: "x86_64".into(),
            license: "GPL-3.0-or-later".into(),
            key_id: "lindeck-runtime-2026-01".into(),
            release_sequence: seq,
            published_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2027-06-01T00:00:00Z".into(),
            upstream: SignedRuntimeUpstream {
                repo: "ayozetr/bloodborne_linux".into(),
                tag: "0.70-linux.12".into(),
                commit: "d9778b8def4820bf735ca7e815470514d3c7a90f".into(),
            },
            build_version: build_version.into(),
            asset_name: "Bloodborne-bbport-x86_64.AppImage".into(),
            size: bytes.len() as u64,
            sha256: sha.clone(),
            chunks: vec![SignedRuntimeChunk {
                name: "part00".into(),
                size: bytes.len() as u64,
                sha256: sha,
            }],
            source_archive: "src.tar.xz".into(),
            notes_zh: "test".into(),
        }
    }

    #[test]
    fn layer1_preflight_validates_prx_version_pkg_hint_editions_dlc_and_alpha() {
        let (base, _db, roots) = make_temp_roots("preflight");

        // 1. Missing libc.prx -> rejected!
        let missing_libc = roots.home_dir.join("Games/BB_no_libc");
        create_mock_bb_game_dir(&missing_libc, "CUSA03173", "01.09", false, true);
        let c1 = inspect_bloodborne_game_dir_with_roots(
            &missing_libc.to_string_lossy(),
            None,
            &roots,
        )
        .unwrap();
        assert!(!c1.ready_to_play);
        assert!(c1.blocking_issues.iter().any(|s| s.contains("libc.prx")));

        // 2. Missing libSceFios2.prx -> rejected!
        let missing_fios = roots.home_dir.join("Games/BB_no_fios");
        create_mock_bb_game_dir(&missing_fios, "CUSA03173", "01.09", true, false);
        let c2 = inspect_bloodborne_game_dir_with_roots(
            &missing_fios.to_string_lossy(),
            None,
            &roots,
        )
        .unwrap();
        assert!(!c2.ready_to_play);
        assert!(c2
            .blocking_issues
            .iter()
            .any(|s| s.contains("libSceFios2.prx")));

        // 3. Version 01.00 -> rejected!
        let v100_dir = roots.home_dir.join("Games/BB_v100");
        create_mock_bb_game_dir(&v100_dir, "CUSA03173", "01.00", true, true);
        let c3 =
            inspect_bloodborne_game_dir_with_roots(&v100_dir.to_string_lossy(), None, &roots)
                .unwrap();
        assert!(!c3.ready_to_play);
        assert!(!c3.is_v109);
        assert!(c3.blocking_issues.iter().any(|s| s.contains("01.00")));

        // 4. Raw .pkg folder without eboot.bin -> friendly Chinese .pkg hint!
        let pkg_dir = roots.home_dir.join("Games/BB_raw_pkg");
        std::fs::create_dir_all(&pkg_dir).unwrap();
        std::fs::write(pkg_dir.join("CUSA03173-app.pkg"), b"PKG").unwrap();
        let c4 =
            inspect_bloodborne_game_dir_with_roots(&pkg_dir.to_string_lossy(), None, &roots)
                .unwrap();
        assert!(!c4.ready_to_play);
        assert!(c4.blocking_issues.iter().any(|s| s.contains(".pkg")));

        // 5. Verified GOTY CUSA03173 v1.09 -> pass!
        let goty_eu = roots.home_dir.join("Games/BB_CUSA03173");
        create_mock_bb_game_dir(&goty_eu, "CUSA03173", "01.09", true, true);
        let c5 =
            inspect_bloodborne_game_dir_with_roots(&goty_eu.to_string_lossy(), None, &roots)
                .unwrap();
        assert!(c5.ready_to_play);
        assert!(c5.is_v109);
        assert_eq!(c5.verification_tier, "verified");
        assert!(c5.includes_old_hunters_dlc);

        // 6. Supported unverified CUSA03023 (AS/HK GOTY with CN) -> pass + non-blocking warning!
        let goty_hk = roots.home_dir.join("Games/BB_CUSA03023");
        create_mock_bb_game_dir(&goty_hk, "CUSA03023", "01.09", true, true);
        let c6 =
            inspect_bloodborne_game_dir_with_roots(&goty_hk.to_string_lossy(), None, &roots)
                .unwrap();
        assert!(c6.ready_to_play);
        assert_eq!(c6.verification_tier, "supported_unverified");
        assert!(c6.includes_old_hunters_dlc);
        assert!(!c6.warnings.is_empty());

        // 7. Base CUSA00900 + matching DLC vs mismatched DLC
        let base_us = roots.home_dir.join("Games/BB_CUSA00900");
        create_mock_bb_game_dir(&base_us, "CUSA00900", "01.09", true, true);
        let dlc_ok = roots.home_dir.join("Games/BB_DLC_US");
        std::fs::create_dir_all(dlc_ok.join("SPEXPANSIONDLC03/sce_sys")).unwrap();
        std::fs::write(
            dlc_ok.join("SPEXPANSIONDLC03/sce_sys/param.sfo"),
            build_synthetic_sfo(&[("TITLE_ID", "CUSA00900")]),
        )
        .unwrap();
        let c7 = inspect_bloodborne_game_dir_with_roots(
            &base_us.to_string_lossy(),
            Some(&dlc_ok.to_string_lossy()),
            &roots,
        )
        .unwrap();
        assert!(c7.ready_to_play);
        assert!(!c7.includes_old_hunters_dlc);
        assert_eq!(c7.dlc_entitlement_count, 1);
        assert!(c7.dlc_warnings.is_empty());

        let dlc_mismatch = roots.home_dir.join("Games/BB_DLC_EU");
        std::fs::create_dir_all(dlc_mismatch.join("SPEXPANSIONDLC03/sce_sys")).unwrap();
        std::fs::write(
            dlc_mismatch.join("SPEXPANSIONDLC03/sce_sys/param.sfo"),
            build_synthetic_sfo(&[("TITLE_ID", "CUSA00207")]),
        )
        .unwrap();
        let c7_warn = inspect_bloodborne_game_dir_with_roots(
            &base_us.to_string_lossy(),
            Some(&dlc_mismatch.to_string_lossy()),
            &roots,
        )
        .unwrap();
        assert!(c7_warn.ready_to_play);
        assert!(!c7_warn.dlc_warnings.is_empty());

        // 8. Alpha CUSA01318 -> rejected!
        let alpha = roots.home_dir.join("Games/BB_Alpha");
        create_mock_bb_game_dir(&alpha, "CUSA01318", "01.09", true, true);
        let c8 =
            inspect_bloodborne_game_dir_with_roots(&alpha.to_string_lossy(), None, &roots).unwrap();
        assert!(!c8.ready_to_play);
        assert_eq!(c8.verification_tier, "unsupported");
        assert!(c8.blocking_issues.iter().any(|s| s.contains("Alpha")));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn settings_merge_preserves_secrets_clears_dlc_and_preset_apply_revert_never_stores_secrets_in_db(
    ) {
        let (base, db, roots) = make_temp_roots("settings_preset");
        let game_dir = roots.home_dir.join("Games/BB_CUSA03173");
        create_mock_bb_game_dir(&game_dir, "CUSA03173", "01.09", true, true);

        // Seed settings.json with upstream secrets + stale dlc_dir + custom keys
        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        let seed_json = serde_json::json!({
            "dlc_dir": "/old/stale/dlc",
            "online_password": "SUPER_SECRET_PASSWORD",
            "online_accounts": [{"user": "hunter", "pass": "pw"}],
            "thd_token": "THD_TOKEN_XYZ",
            "trophy_key": "TROPHY_KEY_ABC",
            "extra_env": {"SECRET_ENV": "1"},
            "ui_language": "en_US",
            "fps_limit": 30
        });
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string_pretty(&seed_json).unwrap(),
        )
        .unwrap();

        // Seed bbport.ini with comments, untouched custom key, and stale frame_generation_multiplier
        let seed_ini = "# Upstream Bloodborne config\n\
                        output_res=1080p\n\
                        upscaler=off\n\
                        frame_generation_multiplier=2\n\
                        custom_user_opt=keep_me\n";
        std::fs::write(roots.bbport_ini_path(), seed_ini).unwrap();

        // 1. Save game path with dlc_dir = None -> MUST explicitly write "dlc_dir": "" AND keep secrets!
        let saved = set_bloodborne_game_paths_with_roots(
            &db,
            &game_dir.to_string_lossy(),
            None,
            &roots,
        )
        .unwrap();
        assert!(saved.game_check.ready_to_play);

        let after_paths: Value =
            serde_json::from_str(&std::fs::read_to_string(&roots.bb_launcher_settings_path).unwrap())
                .unwrap();
        assert_eq!(after_paths["dlc_dir"], "");
        assert_eq!(after_paths["online_password"], "SUPER_SECRET_PASSWORD");
        assert_eq!(after_paths["thd_token"], "THD_TOKEN_XYZ");
        assert_eq!(after_paths["trophy_key"], "TROPHY_KEY_ABC");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&roots.bb_launcher_settings_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "settings.json MUST be chmod 0600 on Unix");
        }

        // 2. Preview preset diff before apply
        let diff_before = preview_bloodborne_preset_diff_with_roots(&db, &roots).unwrap();
        assert!(diff_before.has_changes);
        assert!(!diff_before.preset_already_applied);

        // 3. Apply Steam Deck balanced preset
        let applied = apply_bloodborne_steamdeck_preset_with_roots(&db, &roots).unwrap();
        assert!(applied.snapshot_saved);
        assert!(applied.can_revert);

        // Verify settings.json values & secrets preserved
        let after_preset: Value =
            serde_json::from_str(&std::fs::read_to_string(&roots.bb_launcher_settings_path).unwrap())
                .unwrap();
        assert_eq!(after_preset["ui_language"], "zh_CN");
        assert_eq!(after_preset["fullscreen"], true);
        assert_eq!(after_preset["fps_mode"], "uncap");
        assert_eq!(after_preset["fps_limit"], 40);
        assert_eq!(after_preset["online_password"], "SUPER_SECRET_PASSWORD");
        assert_eq!(after_preset["thd_token"], "THD_TOKEN_XYZ");
        assert_eq!(after_preset["trophy_key"], "TROPHY_KEY_ABC");

        // Verify bbport.ini values, comment preserved, custom key preserved, multiplier removed!
        let ini_after = std::fs::read_to_string(roots.bbport_ini_path()).unwrap();
        assert!(ini_after.contains("# Upstream Bloodborne config"));
        assert!(ini_after.contains("custom_user_opt=keep_me"));
        assert!(ini_after.contains("output_res=auto"));
        assert!(ini_after.contains("aspect_ratio=auto"));
        assert!(ini_after.contains("upscaler=fsr3"));
        assert!(ini_after.contains("preset=1"));
        assert!(ini_after.contains("frame_generation=off"));
        assert!(!ini_after.contains("frame_generation_multiplier"));

        // Verify SQLite kv_store NEVER contains any secret!
        let persisted_cfg = db
            .get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)
            .unwrap();
        let persisted_json = serde_json::to_string(&persisted_cfg).unwrap();
        assert!(!persisted_json.contains("SUPER_SECRET_PASSWORD"));
        assert!(!persisted_json.contains("THD_TOKEN_XYZ"));
        assert!(!persisted_json.contains("TROPHY_KEY_ABC"));
        assert!(!persisted_json.contains("SECRET_ENV"));

        // Verify diff reports already applied
        let diff_applied = preview_bloodborne_preset_diff_with_roots(&db, &roots).unwrap();
        assert!(!diff_applied.has_changes);
        assert!(diff_applied.preset_already_applied);

        // 4. Revert preset -> restores exact prior keys while leaving secrets & custom keys untouched!
        let reverted = revert_bloodborne_preset_with_roots(&db, &roots).unwrap();
        assert!(!reverted.can_revert);

        let after_revert: Value =
            serde_json::from_str(&std::fs::read_to_string(&roots.bb_launcher_settings_path).unwrap())
                .unwrap();
        assert_eq!(after_revert["ui_language"], "en_US");
        assert_eq!(after_revert["fps_limit"], 30);
        assert!(after_revert.get("fullscreen").is_none());
        assert!(after_revert.get("fps_mode").is_none());
        assert_eq!(after_revert["online_password"], "SUPER_SECRET_PASSWORD");
        assert_eq!(after_revert["thd_token"], "THD_TOKEN_XYZ");

        let ini_reverted = std::fs::read_to_string(roots.bbport_ini_path()).unwrap();
        assert!(ini_reverted.contains("# Upstream Bloodborne config"));
        assert!(ini_reverted.contains("output_res=1080p"));
        assert!(ini_reverted.contains("upscaler=off"));
        assert!(ini_reverted.contains("frame_generation_multiplier=2"));
        assert!(ini_reverted.contains("custom_user_opt=keep_me"));
        assert!(!ini_reverted.contains("aspect_ratio="));

        let _ = std::fs::remove_dir_all(&base);
    }

    static TEST_INSTALL_STATE_SERIAL: OnceLock<Mutex<()>> = OnceLock::new();

    fn lock_install_state_test() -> parking_lot::MutexGuard<'static, ()> {
        TEST_INSTALL_STATE_SERIAL.get_or_init(|| Mutex::new(())).lock()
    }

    #[test]
    fn offline_rollback_swaps_previous_active_preserves_saves_and_never_lowers_high_water_mark() {
        let _serial = lock_install_state_test();
        let (base, db, roots) = make_temp_roots("rollback");

        // Place a live save file to prove rollback never touches saves
        let save_file = roots
            .default_ssd_user_dir()
            .join("savedata/1/CUSA03173/SPRJ0005/userdata0000");
        std::fs::create_dir_all(save_file.parent().unwrap()).unwrap();
        std::fs::write(&save_file, b"HUNTER_SAVE_DATA_V1").unwrap();

        // Install v1 (seq 10)
        let elf_v1 = make_mock_elf64_x86_64(b"BB_RUNTIME_V1");
        let m1 = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 10, &elf_v1);
        let stage1 = base.join("stage1.AppImage");
        std::fs::write(&stage1, &elf_v1).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage1,
            &m1,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        // Upgrade to v2 (seq 12) -> rotates v1 to `.previous` & creates pre-upgrade backup
        let elf_v2 = make_mock_elf64_x86_64(b"BB_RUNTIME_V2");
        let m2 = make_manifest_for_bytes("0.70-linux.12-lindeck.2", 12, &elf_v2);
        let stage2 = base.join("stage2.AppImage");
        std::fs::write(&stage2, &elf_v2).unwrap();
        let (meta2, pre_upgrade_bk) = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage2,
            &m2,
            "github",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(meta2.build_version, "0.70-linux.12-lindeck.2");
        assert!(pre_upgrade_bk.is_some(), "pre-upgrade save snapshot expected");

        let cfg_before = db
            .get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)
            .unwrap();
        assert_eq!(cfg_before.max_seen_release_sequence, 12);

        // Execute offline rollback -> swaps back to v1!
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();
        let rb = rollback_bloodborne_runtime_with_roots(
            &db,
            &roots,
            Some(&empty_proc),
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(rb.active_version, "0.70-linux.12-lindeck.1");
        assert_eq!(rb.previous_version.as_deref(), Some("0.70-linux.12-lindeck.2"));
        assert_eq!(rb.release_sequence, 10);
        // CRITICAL: max_seen_release_sequence MUST stay 12 (NEVER lowered!)
        assert_eq!(rb.max_seen_release_sequence, 12);
        let cfg_after = db
            .get_kv::<BloodbornePersistedConfig>(BLOODBORNE_KV_KEY)
            .unwrap();
        assert_eq!(cfg_after.max_seen_release_sequence, 12);

        // Active binary bytes are now v1, previous binary bytes are now v2, save file untouched!
        assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v1);
        assert_eq!(
            std::fs::read(roots.previous_appimage_path()).unwrap(),
            elf_v2
        );
        assert_eq!(std::fs::read(&save_file).unwrap(), b"HUNTER_SAVE_DATA_V1");

        // Verify rollback is refused if bb-probe is running!
        let running_proc = base.join("running_proc");
        std::fs::create_dir_all(running_proc.join("4242")).unwrap();
        std::fs::write(running_proc.join("4242/comm"), "bb-probe\n").unwrap();
        std::fs::write(running_proc.join("4242/stat"), "4242 (bb-probe) S 1 1").unwrap();
        let blocked = rollback_bloodborne_runtime_with_roots(
            &db,
            &roots,
            Some(&running_proc),
            1024,
            1024 * 1024,
        );
        assert!(blocked.is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn dual_format_save_backup_excludes_secrets_and_roundtrip_restores_with_pre_restore_snapshot() {
        let (base, _db, roots) = make_temp_roots("saves_roundtrip");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        let user_dir = roots.default_ssd_user_dir();
        let sprj = user_dir.join("savedata/1/CUSA03173/SPRJ0005");
        let trophy = user_dir.join("trophies/NPWR07475_00");
        let secret_dir = user_dir.join("recompachievements");
        std::fs::create_dir_all(&sprj).unwrap();
        std::fs::create_dir_all(&trophy).unwrap();
        std::fs::create_dir_all(&secret_dir).unwrap();
        std::fs::create_dir_all(roots.logs_dir()).unwrap();

        std::fs::write(sprj.join("userdata0000"), b"ORIGINAL_SAVE_SLOT_0").unwrap();
        std::fs::write(sprj.join("backup0000"), b"ORIGINAL_BACKUP_0").unwrap();
        std::fs::write(trophy.join("TROPCONF.SFM"), b"TROPHY_DATA").unwrap();
        // Plant sensitive files that MUST be excluded from backup!
        std::fs::write(secret_dir.join("token.json"), b"SENSITIVE_ACHIEVEMENT_TOKEN").unwrap();
        std::fs::write(roots.logs_dir().join("latest.log"), b"LOG_OUTPUT").unwrap();
        std::fs::write(roots.bbport_ini_path(), "upscaler=fsr3\npreset=1\n").unwrap();
        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            r#"{"online_password":"DO_NOT_BACKUP"}"#,
        )
        .unwrap();

        // 1. LinDeck snapshot backup
        let snap = backup_bloodborne_saves_with_roots(
            &roots,
            "lindeck_snapshot",
            true,
            None,
            Some(&empty_proc),
        )
        .unwrap();
        assert!(snap.included_bbport_ini);
        assert_eq!(snap.format, "lindeck_snapshot");

        // Inspect ZIP entries: MUST include savedata/trophies/bbport.ini, NEVER settings.json / recompachievements / logs!
        {
            let mut zf = std::fs::File::open(&snap.backup_path).unwrap();
            let (_, entries) = parse_zip_central_directory_with_limit(&mut zf, 2000).unwrap();
            let names: Vec<String> = entries.into_iter().map(|e| e.name).collect();
            assert!(names.iter().any(|n| n.ends_with("userdata0000")));
            assert!(names.iter().any(|n| n.ends_with("TROPCONF.SFM")));
            assert!(names.iter().any(|n| n == "bbport.ini"));
            assert!(!names.iter().any(|n| n.contains("settings.json")));
            assert!(!names.iter().any(|n| n.contains("recompachievements")));
            assert!(!names.iter().any(|n| n.contains("logs")));
        }

        // 2. Upstream-compatible backup (`<save_id>_SPRJ0005/userdata*` & `backup*`)
        let upstream = backup_bloodborne_saves_with_roots(
            &roots,
            "upstream_compat",
            false,
            None,
            Some(&empty_proc),
        )
        .unwrap();
        assert_eq!(upstream.format, "upstream_compat");
        {
            let mut zf = std::fs::File::open(&upstream.backup_path).unwrap();
            let (_, entries) = parse_zip_central_directory_with_limit(&mut zf, 2000).unwrap();
            let names: Vec<String> = entries.into_iter().map(|e| e.name).collect();
            assert!(names.contains(&"CUSA03173_SPRJ0005/userdata0000".to_string()));
            assert!(names.contains(&"CUSA03173_SPRJ0005/backup0000".to_string()));
            assert!(!names.iter().any(|n| n.contains("settings.json")));
        }

        // 3. Mutate live saves & restore from LinDeck snapshot -> creates pre-restore backup & restores exact bytes!
        std::fs::write(sprj.join("userdata0000"), b"MUTATED_SAVE").unwrap();
        std::fs::write(roots.bbport_ini_path(), "upscaler=off\n").unwrap();
        let restored = restore_bloodborne_saves_backup_with_roots(
            &roots,
            &snap.backup_path,
            true,
            Some(&empty_proc),
        )
        .unwrap();
        assert!(restored.pre_restore_backup_path.is_some());
        assert!(restored.restored_bbport_ini);
        assert_eq!(
            std::fs::read(sprj.join("userdata0000")).unwrap(),
            b"ORIGINAL_SAVE_SLOT_0"
        );
        assert_eq!(
            std::fs::read_to_string(roots.bbport_ini_path()).unwrap(),
            "upscaler=fsr3\npreset=1\n"
        );

        // 4. Restore from upstream-compat ZIP cleanly
        std::fs::write(sprj.join("userdata0000"), b"MUTATED_AGAIN").unwrap();
        let restored_up = restore_bloodborne_saves_backup_with_roots(
            &roots,
            &upstream.backup_path,
            false,
            Some(&empty_proc),
        )
        .unwrap();
        assert_eq!(restored_up.detected_format, "upstream_compat");
        assert_eq!(
            std::fs::read(sprj.join("userdata0000")).unwrap(),
            b"ORIGINAL_SAVE_SLOT_0"
        );

        // 5. Malicious ZIP containing `settings.json` MUST be hard rejected before touching saves!
        let evil_zip = base.join("evil.zip");
        write_stored_zip_archive(
            &evil_zip,
            &[],
            &[("settings.json", b"{\"online_password\":\"pwned\"}")],
        )
        .unwrap();
        let evil_res = restore_bloodborne_saves_backup_with_roots(
            &roots,
            &evil_zip.to_string_lossy(),
            false,
            Some(&empty_proc),
        );
        assert!(matches!(evil_res, Err(CoreError::SecurityViolation(_))));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn steam_shortcut_sync_isolates_external_strips_proton_and_games_rs_classifies_native_linux() {
        let (base, db, roots) = make_temp_roots("steam_shortcut");

        // Prepare valid mock runtime
        let elf = make_mock_elf64_x86_64(b"BB_SC_TEST");
        let manifest = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 1, &elf);
        let stage = base.join("stage.AppImage");
        std::fs::write(&stage, &elf).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage,
            &manifest,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        // Prepare mock Steam root + account + existing external "Bloodborne" shortcut!
        let steam_root = roots.home_dir.join(".local/share/Steam");
        let acct_cfg = steam_root.join("userdata/12345678/config");
        let global_cfg = steam_root.join("config");
        std::fs::create_dir_all(&acct_cfg).unwrap();
        std::fs::create_dir_all(&global_cfg).unwrap();
        let shortcuts_vdf = acct_cfg.join("shortcuts.vdf");
        let config_vdf = global_cfg.join("config.vdf");

        // External upstream "Add to Steam" shortcut that MUST NEVER be hijacked!
        let external = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Bloodborne".into(),
                exe: "/home/deck/Downloads/Bloodborne-bbport-x86_64.AppImage".into(),
                start_dir: "/home/deck/Downloads".into(),
                icon: None,
                launch_options: Some("--play".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![],
            },
        )
        .unwrap();

        // Pre-plant a stale Proton CompatToolMapping on the predicted LinDeck AppID
        let expected_appid = crate::core::steam_vdf::compute_shortcut_appid(
            &roots.wrapper_path().to_string_lossy(),
            BLOODBORNE_SHORTCUT_NAME,
        );
        upsert_compat_tool_mapping_file(&config_vdf, expected_appid, "proton_experimental")
            .unwrap();

        // Sync LinDeck shortcut
        let synced = sync_bloodborne_steam_shortcut_with_roots(
            &db,
            &roots,
            Some("12345678"),
            false,
            false,
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(synced.app_name, BLOODBORNE_SHORTCUT_NAME);
        assert!(synced.cleared_stale_proton);
        assert_ne!(synced.appid_u32, external.appid_u32);

        // Verify both shortcuts exist: external untouched, LinDeck has `--play` ONLY & proper tags
        let all_sc = read_shortcuts_file(&shortcuts_vdf).unwrap();
        assert_eq!(all_sc.len(), 2);
        let ext_after = all_sc
            .iter()
            .find(|s| s.appid_u32 == external.appid_u32)
            .expect("external shortcut preserved");
        assert_eq!(ext_after.app_name, "Bloodborne");

        let managed = all_sc
            .iter()
            .find(|s| s.appid_u32 == synced.appid_u32)
            .expect("managed shortcut present");
        assert_eq!(managed.app_name, "血源诅咒 · LinDeck");
        assert_eq!(managed.launch_options, "--play");
        assert!(!managed.launch_options.contains("--game="));
        assert!(!managed.launch_options.contains("--dlc="));
        assert_eq!(
            Path::new(&managed.exe_unquoted),
            roots.wrapper_path().as_path()
        );

        // Verify Proton mapping stripped
        assert!(!read_compat_tool_mapping_file(&config_vdf).contains_key(&synced.appid_u32));

        // Verify `games.rs` classifies our shortcut as native Linux bloodborne-linux!
        let (recipe_id, edition_id, is_cloud, is_native_linux) = classify_shortcut_recipe(managed);
        assert_eq!(recipe_id.as_deref(), Some("bloodborne-linux"));
        assert_eq!(edition_id.as_deref(), Some("native-linux"));
        assert!(!is_cloud);
        assert!(is_native_linux);

        // Verify hub inspection reports external shortcut transparently without hijacking
        let hub =
            inspect_bloodborne_hub_with_roots(&db, &roots, false, 1024, 1024 * 1024).unwrap();
        assert!(hub.managed_shortcut_present);
        assert_eq!(hub.managed_shortcut_appid, Some(synced.appid_u32));
        assert_eq!(hub.external_bloodborne_shortcuts.len(), 1);
        assert!(hub.external_bloodborne_shortcuts[0].contains("Bloodborne"));

        // Removing LinDeck shortcut removes ONLY LinDeck entry and preserves external entry!
        let removed = remove_bloodborne_steam_shortcut_with_roots(
            &db,
            &roots,
            Some("12345678"),
            false,
            false,
        )
        .unwrap();
        assert!(removed);
        let remaining = read_shortcuts_file(&shortcuts_vdf).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].appid_u32, external.appid_u32);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn layer2_stderr_classifier_translates_all_known_bloodborne_errors_to_chinese() {
        let lance = classify_bloodborne_launch_stderr(
            Some(1),
            "ERROR: detected Lance McDonald 60 fps patch (hash bbc91f4d)",
        );
        assert!(lance.contains("60 FPS") && lance.contains("手势菜单"));

        let dcx = classify_bloodborne_launch_stderr(
            Some(1),
            "Failed to decompress shader.sbd.dcx (LibOrbisPkg corrupt archive)",
        );
        assert!(dcx.contains(".dcx") && dcx.contains("LibOrbisPkg"));

        let prx = classify_bloodborne_launch_stderr(
            Some(1),
            "Fatal: cannot open sce_module/libc.prx",
        );
        assert!(prx.contains("libc.prx") && prx.contains("libSceFios2.prx"));

        let fuse = classify_bloodborne_launch_stderr(
            Some(127),
            "dlopen(): error loading libfuse.so.2 - cannot mount AppImage",
        );
        assert!(fuse.contains("APPIMAGE_EXTRACT_AND_RUN=1"));

        let perm = classify_bloodborne_launch_stderr(Some(126), "Permission denied");
        assert!(perm.contains("修复运行权限"));

        let gpu = classify_bloodborne_launch_stderr(
            Some(1),
            "STOP: the GPU driver cannot use the game's memory in place",
        );
        assert!(gpu.contains("Vulkan") && gpu.contains("Mesa"));

        let ver = classify_bloodborne_launch_stderr(
            Some(1),
            "Unsupported executable version 01.00 detected",
        );
        assert!(ver.contains("v1.09"));
    }

    #[test]
    fn wrapper_script_is_static_lf_and_toggles_extract_and_run_cleanly() {
        let normal = build_bloodborne_wrapper_script(false);
        assert!(!normal.contains('\r'));
        assert!(normal.contains("export RECOMPLAUNCHER=1"));
        assert!(!normal.contains("APPIMAGE_EXTRACT_AND_RUN=1"));
        assert!(normal.contains("exec \"$APPIMAGE\" \"$@\""));

        let fallback = build_bloodborne_wrapper_script(true);
        assert!(!fallback.contains('\r'));
        assert!(fallback.contains("export RECOMPLAUNCHER=1"));
        assert!(fallback.contains("export APPIMAGE_EXTRACT_AND_RUN=1"));
    }

    #[test]
    fn migrate_saves_to_ssd_verifies_sha256_clears_user_dir_and_keeps_removable_copy() {
        let (base, _db, roots) = make_temp_roots("migrate_ssd");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        let sd_user = roots.media_roots[0].join("bbport-user");
        let sd_save = sd_user.join("savedata/1/CUSA03173/SPRJ0005/userdata0000");
        std::fs::create_dir_all(sd_save.parent().unwrap()).unwrap();
        std::fs::write(&sd_save, b"SD_CARD_HUNTER_SAVE").unwrap();

        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string_pretty(&serde_json::json!({
                "user_dir": sd_user.to_string_lossy(),
                "online_password": "KEEP_SECRET"
            }))
            .unwrap(),
        )
        .unwrap();

        let res = migrate_bloodborne_saves_to_ssd_with_roots(&roots, Some(&empty_proc)).unwrap();
        assert_eq!(res.migrated_files, 1);

        // SSD copy matches & removable copy remains intact
        let ssd_save = roots
            .default_ssd_user_dir()
            .join("savedata/1/CUSA03173/SPRJ0005/userdata0000");
        assert_eq!(std::fs::read(&ssd_save).unwrap(), b"SD_CARD_HUNTER_SAVE");
        assert_eq!(std::fs::read(&sd_save).unwrap(), b"SD_CARD_HUNTER_SAVE");

        // settings.json user_dir cleared to "", secret preserved
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(&roots.bb_launcher_settings_path).unwrap())
                .unwrap();
        assert_eq!(after["user_dir"], "");
        assert_eq!(after["online_password"], "KEEP_SECRET");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_vulkaninfo_summary_and_meminfo_and_reads_bounded_recent_log() {
        let vk_sample = "GPU0:\n\
                         \tapiVersion         = 1.3.289\n\
                         \tdeviceType         = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU\n\
                         \tdeviceName         = AMD Custom GPU 0405 (RADV VANGOGH)\n\
                         GPU1:\n\
                         \tapiVersion         = 1.3.274\n\
                         \tdeviceType         = PHYSICAL_DEVICE_TYPE_CPU\n\
                         \tdeviceName         = llvmpipe (LLVM 17.0.6, 256 bits)\n";
        let (supported, name, detail) = parse_vulkaninfo_summary(vk_sample);
        assert_eq!(supported, Some(true));
        assert!(name.unwrap().contains("VANGOGH"));
        assert!(detail.contains("1.3.289"));

        let mem_sample = "MemTotal:       15360000 kB\nMemFree:         2048000 kB\nMemAvailable:   11264000 kB\n";
        let (avail, total) = parse_proc_meminfo_mb(mem_sample);
        assert_eq!(avail, 11000);
        assert_eq!(total, 15000);

        let (base, _db, roots) = make_temp_roots("recent_log");
        std::fs::create_dir_all(roots.logs_dir()).unwrap();
        let mut lines = String::new();
        for i in 0..150 {
            lines.push_str(&format!("line {}\n", i));
        }
        lines.push_str("ERROR: missing sce_module/libc.prx\n");
        std::fs::write(roots.logs_dir().join("bbport.log"), &lines).unwrap();

        let log = read_bloodborne_recent_log_with_roots(&roots).unwrap();
        assert!(log.truncated);
        assert_eq!(log.line_count, MAX_RECENT_LOG_LINES);
        assert!(log.diagnosis.as_deref().is_some_and(|d| d.contains("libc.prx")));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn repair_permissions_skip_version_proc_detection_removable_warning_and_serde_defaults() {
        let _serial = lock_install_state_test();
        let (base, db, roots) = make_temp_roots("repair_and_misc");

        // 1. Install valid mock runtime, delete wrapper, then repair with use_extract_and_run = true
        let elf = make_mock_elf64_x86_64(b"BB_REPAIR_TEST");
        let manifest = make_manifest_for_bytes("0.70-linux.12-lindeck.3", 5, &elf);
        let stage = base.join("stage.AppImage");
        std::fs::write(&stage, &elf).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage,
            &manifest,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        std::fs::remove_file(roots.wrapper_path()).unwrap();
        let (h_missing, _, _, _) =
            check_bloodborne_runtime_health_bounds(&roots.runtime_dir(), 1024, 1024 * 1024, false);
        assert_eq!(h_missing, "missing_wrapper");

        let repaired = repair_bloodborne_runtime_permissions_with_roots(
            &db,
            &roots,
            Some(true),
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(repaired.runtime_health, "ready");
        assert!(repaired.use_extract_and_run);
        let wrapper_text = std::fs::read_to_string(roots.wrapper_path()).unwrap();
        assert!(wrapper_text.contains("export APPIMAGE_EXTRACT_AND_RUN=1"));

        // Corrupt binary -> repair MUST fail closed with SecurityViolation
        std::fs::write(roots.appimage_path(), b"NOT_AN_ELF").unwrap();
        let corrupt_res = repair_bloodborne_runtime_permissions_with_roots(
            &db,
            &roots,
            None,
            1024,
            1024 * 1024,
        );
        assert!(matches!(corrupt_res, Err(CoreError::SecurityViolation(_))));

        // 2. skip_bloodborne_remote_version set & clear
        assert_eq!(
            skip_bloodborne_remote_version(&db, Some("0.70-linux.13-lindeck.1".into())).unwrap(),
            Some("0.70-linux.13-lindeck.1".into())
        );
        assert_eq!(skip_bloodborne_remote_version(&db, None).unwrap(), None);

        // 3. Process detection: live bb-probe & bbport_launcher.py detected, zombie ignored
        let mock_proc = base.join("mock_proc");
        std::fs::create_dir_all(mock_proc.join("1001")).unwrap();
        std::fs::write(mock_proc.join("1001/comm"), "bb-probe\n").unwrap();
        std::fs::write(mock_proc.join("1001/stat"), "1001 (bb-probe) Z 1 1").unwrap();
        assert_eq!(
            detect_bloodborne_running_processes_in_proc(&mock_proc),
            (false, false)
        );

        std::fs::write(mock_proc.join("1001/stat"), "1001 (bb-probe) S 1 1").unwrap();
        std::fs::create_dir_all(mock_proc.join("1002")).unwrap();
        std::fs::write(mock_proc.join("1002/comm"), "python3\n").unwrap();
        std::fs::write(mock_proc.join("1002/stat"), "1002 (python3) S 1 1").unwrap();
        std::fs::write(
            mock_proc.join("1002/cmdline"),
            b"python3\0/tmp/.mount_bb/bbport_launcher.py\0--gui\0",
        )
        .unwrap();
        assert_eq!(
            detect_bloodborne_running_processes_in_proc(&mock_proc),
            (true, true)
        );

        // 4. Removable saves warning when settings.json["user_dir"] points to microSD mount
        let sd_user = roots.media_roots[0].join("bb_user");
        std::fs::create_dir_all(&sd_user).unwrap();
        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string(&serde_json::json!({
                "user_dir": sd_user.to_string_lossy()
            }))
            .unwrap(),
        )
        .unwrap();
        let hub = inspect_bloodborne_hub_with_roots(&db, &roots, false, 1024, 1024 * 1024).unwrap();
        assert_eq!(hub.saves_storage_location, "microsd");
        assert!(hub.saves_on_removable_warning);

        // 5. All serde structs survive empty JSON `{}` via #[serde(default)]
        let _: BloodborneRuntimeMeta = serde_json::from_str("{}").unwrap();
        let _: BloodbornePersistedConfig = serde_json::from_str("{}").unwrap();
        let _: BloodborneHubOverview = serde_json::from_str("{}").unwrap();
        let _: BloodborneGameDirCheck = serde_json::from_str("{}").unwrap();
        let _: BloodborneInstallProgress = serde_json::from_str("{}").unwrap();
        let _: BloodbornePresetDiff = serde_json::from_str("{}").unwrap();
        let _: BloodborneSavesOverview = serde_json::from_str("{}").unwrap();
        let _: BloodborneRecentLog = serde_json::from_str("{}").unwrap();

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn audit_p0_1_blocks_backup_and_restore_when_upstream_launcher_is_running() {
        let (base, _db, roots) = make_temp_roots("p0_1_launcher_lock");
        let sprj = roots
            .default_ssd_user_dir()
            .join("savedata/1/CUSA03173/SPRJ0005");
        std::fs::create_dir_all(&sprj).unwrap();
        std::fs::write(sprj.join("userdata0000"), b"HUNTER_SAVE").unwrap();

        // Create a valid snapshot first while nothing is running
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();
        let snap = backup_bloodborne_saves_with_roots(
            &roots,
            "lindeck_snapshot",
            false,
            None,
            Some(&empty_proc),
        )
        .unwrap();

        // Now simulate ONLY upstream `bbport_launcher.py` running (bb-probe NOT running!)
        let launcher_proc = base.join("launcher_proc");
        std::fs::create_dir_all(launcher_proc.join("2026")).unwrap();
        std::fs::write(launcher_proc.join("2026/comm"), "python3\n").unwrap();
        std::fs::write(launcher_proc.join("2026/stat"), "2026 (python3) S 1 1").unwrap();
        std::fs::write(
            launcher_proc.join("2026/cmdline"),
            b"python3\0/tmp/.mount_bb/bbport_launcher.py\0",
        )
        .unwrap();

        let bk_blocked = backup_bloodborne_saves_with_roots(
            &roots,
            "lindeck_snapshot",
            false,
            None,
            Some(&launcher_proc),
        );
        assert!(matches!(bk_blocked, Err(CoreError::InvalidInput(_))));

        let rs_blocked = restore_bloodborne_saves_backup_with_roots(
            &roots,
            &snap.backup_path,
            false,
            Some(&launcher_proc),
        );
        assert!(matches!(rs_blocked, Err(CoreError::InvalidInput(_))));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn audit_p0_2_validates_user_dir_confinement_secrets_exclusion_and_nonfatal_inspect() {
        let (base, db, roots) = make_temp_roots("p0_2_user_dir");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        // 1. Valid `~/` path expands cleanly under `$HOME`
        let tilde_target = roots.home_dir.join("Games/bb_custom_user");
        std::fs::create_dir_all(&tilde_target).unwrap();
        let mut settings_map = Map::new();
        settings_map.insert("user_dir".into(), Value::String("~/Games/bb_custom_user".into()));
        let resolved = resolve_validated_user_dir(&roots, &settings_map, true).unwrap();
        assert_eq!(resolved, canonical_or_self(&tilde_target));

        // 2. Pointing `user_dir` directly at `~/.config/bbport-launcher` (secrets dir!) MUST fail closed
        let secrets_dir = roots.bb_launcher_settings_path.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&secrets_dir).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string(&serde_json::json!({
                "user_dir": secrets_dir.to_string_lossy(),
                "online_password": "TOP_SECRET_PASSWORD"
            }))
            .unwrap(),
        )
        .unwrap();

        assert!(matches!(
            backup_bloodborne_saves_with_roots(
                &roots,
                "lindeck_snapshot",
                false,
                None,
                Some(&empty_proc)
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            migrate_bloodborne_saves_to_ssd_with_roots(&roots, Some(&empty_proc)),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            resolve_bloodborne_folder_with_roots(&roots, "saves"),
            Err(CoreError::SecurityViolation(_))
        ));

        // Pre-upgrade backup in `commit_verified_bloodborne_runtime_with_roots` MUST propagate SecurityViolation!
        let elf1 = make_mock_elf64_x86_64(b"BB_P2_PREUP_1");
        let m1 = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 1, &elf1);
        let stage1 = base.join("s1.AppImage");
        std::fs::write(&stage1, &elf1).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage1,
            &m1,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        let elf2 = make_mock_elf64_x86_64(b"BB_P2_PREUP_2");
        let m2 = make_manifest_for_bytes("0.70-linux.12-lindeck.2", 2, &elf2);
        let stage2 = base.join("s2.AppImage");
        std::fs::write(&stage2, &elf2).unwrap();
        let upgrade_res = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage2,
            &m2,
            "gitcode",
            1024,
            1024 * 1024,
        );
        assert!(matches!(upgrade_res, Err(CoreError::SecurityViolation(_))));

        // 3. Pointing `user_dir` at `~/.config` (parent containing secrets dir) MUST also fail closed
        let mut cfg_parent_map = Map::new();
        cfg_parent_map.insert(
            "user_dir".into(),
            Value::String(secrets_dir.parent().unwrap().to_string_lossy().into_owned()),
        );
        assert!(matches!(
            resolve_validated_user_dir(&roots, &cfg_parent_map, false),
            Err(CoreError::SecurityViolation(_))
        ));

        // 4. Escaped path outside `$HOME` & `media_roots` MUST fail closed on restore & backup,
        //    while read-only `inspect_bloodborne_hub_with_roots` stays non-fatal & surfaces `user_dir_warning`!
        let outside_dir = base.join("outside_evil");
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string(&serde_json::json!({
                "user_dir": outside_dir.to_string_lossy()
            }))
            .unwrap(),
        )
        .unwrap();

        let hub = inspect_bloodborne_hub_with_roots(&db, &roots, false, 1024, 1024 * 1024).unwrap();
        assert!(
            hub.user_dir_warning.is_some(),
            "read-only hub inspect must surface user_dir_warning when user_dir is invalid"
        );
        assert_eq!(hub.save_file_count, 0);

        let dummy_zip = roots.home_dir.join("Games/dummy.zip");
        write_stored_zip_archive(
            &dummy_zip,
            &[],
            &[("user/savedata/1/CUSA03173/SPRJ0005/userdata0000", b"DATA")],
        )
        .unwrap();
        assert!(matches!(
            restore_bloodborne_saves_backup_with_roots(
                &roots,
                &dummy_zip.to_string_lossy(),
                false,
                Some(&empty_proc)
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn audit_p1_1_health_check_fails_closed_when_runtime_meta_or_sha256_missing() {
        let (base, db, roots) = make_temp_roots("p1_1_fail_closed");

        let elf = make_mock_elf64_x86_64(b"BB_FAIL_CLOSED");
        let manifest = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 1, &elf);
        let stage = base.join("stage.AppImage");
        std::fs::write(&stage, &elf).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage,
            &manifest,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        // Sanity: ready with valid runtime-meta.json
        let (h_ok, _, _, _) =
            check_bloodborne_runtime_health_bounds(&roots.runtime_dir(), 1024, 1024 * 1024, false);
        assert_eq!(h_ok, "ready");

        // 1. Delete runtime-meta.json -> MUST fail closed as "corrupted"!
        std::fs::remove_file(roots.runtime_meta_path()).unwrap();
        let (h_no_meta, detail_no_meta, _, _) =
            check_bloodborne_runtime_health_bounds(&roots.runtime_dir(), 1024, 1024 * 1024, false);
        assert_eq!(h_no_meta, "corrupted");
        assert!(detail_no_meta
            .as_deref()
            .is_some_and(|d| d.contains("runtime-meta.json")));

        // 2. Write runtime-meta.json with empty/short sha256 -> MUST fail closed as "corrupted"!
        let empty_sha_meta = BloodborneRuntimeMeta {
            build_version: "0.70-linux.12-lindeck.1".into(),
            sha256: String::new(),
            ..BloodborneRuntimeMeta::default()
        };
        write_runtime_meta_file(&roots.runtime_meta_path(), &empty_sha_meta).unwrap();
        let (h_empty_sha, _, _, _) =
            check_bloodborne_runtime_health_bounds(&roots.runtime_dir(), 1024, 1024 * 1024, false);
        assert_eq!(h_empty_sha, "corrupted");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn audit_p1_2_p1_3_p1_4_and_p2_hardening_regressions() {
        let _serial = lock_install_state_test();
        let (base, db, roots) = make_temp_roots("p1_234_p2");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        // P1-2: Bazzite / Fedora Silverblue `/home -> var/home` alias symlink test (Unix)
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let var_home_deck = base.join("var/home/deck");
            let real_game = var_home_deck.join("Games/Bloodborne");
            std::fs::create_dir_all(&real_game).unwrap();
            let alias_home = base.join("home_alias");
            symlink(base.join("var/home"), &alias_home).unwrap();

            // Accessing via OS alias `<base>/home_alias/deck/Games/Bloodborne` while home_dir is
            // `<base>/var/home/deck` MUST succeed!
            let aliased_game = alias_home.join("deck/Games/Bloodborne");
            let resolved = resolve_non_symlink_dir_under_roots(
                &aliased_game.to_string_lossy(),
                &var_home_deck,
                &[],
                true,
            )
            .expect("Bazzite-style OS home alias must be accepted");
            assert_eq!(resolved, canonical_or_self(&real_game));

            // User symlink INSIDE `$HOME` MUST remain 100% blocked even through the OS alias!
            let user_link = var_home_deck.join("evil_link");
            symlink(&real_game, &user_link).unwrap();
            let via_user_link = alias_home.join("deck/evil_link");
            assert!(matches!(
                resolve_non_symlink_dir_under_roots(
                    &via_user_link.to_string_lossy(),
                    &var_home_deck,
                    &[],
                    true
                ),
                Err(CoreError::SecurityViolation(_))
            ));

            // User loop-back symlink (`deck/loop -> deck`) MUST also remain blocked!
            let loop_link = var_home_deck.join("loop_back");
            symlink(&var_home_deck, &loop_link).unwrap();
            let via_loop = alias_home.join("deck/loop_back/Games/Bloodborne");
            assert!(matches!(
                resolve_non_symlink_dir_under_roots(
                    &via_loop.to_string_lossy(),
                    &var_home_deck,
                    &[],
                    true
                ),
                Err(CoreError::SecurityViolation(_))
            ));
        }

        // P1-3: Post-extraction Deflate staging size & entry count limits
        let stage_root = base.join("stage_bounds");
        let sprj_stage = stage_root.join("user/savedata/1/CUSA03173/SPRJ0005");
        std::fs::create_dir_all(&sprj_stage).unwrap();
        std::fs::write(sprj_stage.join("userdata0000"), vec![b'A'; 64]).unwrap();
        std::fs::write(sprj_stage.join("userdata0001"), vec![b'B'; 64]).unwrap();

        // Single-file limit exceeded (64 > 32)
        let mut out1 = Vec::new();
        let mut tot1 = 0u64;
        assert!(matches!(
            collect_staged_bb_files_with_limits(
                &stage_root,
                &stage_root,
                0,
                None,
                32,
                1024,
                10,
                &mut tot1,
                &mut out1
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // Total cumulative bytes exceeded (128 > 100)
        let mut out2 = Vec::new();
        let mut tot2 = 0u64;
        assert!(matches!(
            collect_staged_bb_files_with_limits(
                &stage_root,
                &stage_root,
                0,
                None,
                64,
                100,
                10,
                &mut tot2,
                &mut out2
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // Entry count limit exceeded (2 > 1)
        let mut out3 = Vec::new();
        let mut tot3 = 0u64;
        assert!(matches!(
            collect_staged_bb_files_with_limits(
                &stage_root,
                &stage_root,
                0,
                None,
                64,
                1024,
                1,
                &mut tot3,
                &mut out3
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // Within limits passes cleanly
        let mut out_ok = Vec::new();
        let mut tot_ok = 0u64;
        collect_staged_bb_files_with_limits(
            &stage_root,
            &stage_root,
            0,
            None,
            64,
            128,
            2,
            &mut tot_ok,
            &mut out_ok,
        )
        .unwrap();
        assert_eq!(out_ok.len(), 2);
        assert_eq!(tot_ok, 128);

        // P1-4: Rollback & repair MUST reject with InvalidInput while install is active
        {
            struct ResetActive;
            impl Drop for ResetActive {
                fn drop(&mut self) {
                    install_progress_lock().lock().active = false;
                }
            }
            install_progress_lock().lock().active = true;
            let _reset_guard = ResetActive;

            let rb_busy = rollback_bloodborne_runtime_with_roots(
                &db,
                &roots,
                Some(&empty_proc),
                1024,
                1024 * 1024,
            );
            assert!(matches!(rb_busy, Err(CoreError::InvalidInput(_))));

            let rp_busy = repair_bloodborne_runtime_permissions_with_roots(
                &db,
                &roots,
                None,
                1024,
                1024 * 1024,
            );
            assert!(matches!(rp_busy, Err(CoreError::InvalidInput(_))));
        }

        // P2: `restore_bloodborne_saves_backup_with_roots` rejects `Component::ParentDir` (`..`) in `zip_path`
        let parent_dir_zip = format!(
            "{}/Games/../Games/traversal.zip",
            roots.home_dir.to_string_lossy()
        );
        assert!(matches!(
            restore_bloodborne_saves_backup_with_roots(
                &roots,
                &parent_dir_zip,
                false,
                Some(&empty_proc)
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // P2: `migrate_bloodborne_saves_to_ssd_with_roots` creates `pre-migrate` snapshot if SSD already has saves
        let existing_ssd_save = roots
            .default_ssd_user_dir()
            .join("savedata/1/CUSA03173/SPRJ0005/userdata0000");
        std::fs::create_dir_all(existing_ssd_save.parent().unwrap()).unwrap();
        std::fs::write(&existing_ssd_save, b"OLD_SSD_SAVE_MUST_BE_SNAPSHOTTED").unwrap();

        let sd_user = roots.media_roots[0].join("bb_mig_src");
        let sd_save = sd_user.join("savedata/1/CUSA03173/SPRJ0005/userdata0000");
        std::fs::create_dir_all(sd_save.parent().unwrap()).unwrap();
        std::fs::write(&sd_save, b"NEW_SD_SAVE").unwrap();

        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string(&serde_json::json!({
                "user_dir": sd_user.to_string_lossy()
            }))
            .unwrap(),
        )
        .unwrap();

        let mig = migrate_bloodborne_saves_to_ssd_with_roots(&roots, Some(&empty_proc)).unwrap();
        assert_eq!(mig.migrated_files, 1);
        assert!(mig.message.contains("已先自动备份内置 SSD 原有存档"));
        assert_eq!(std::fs::read(&existing_ssd_save).unwrap(), b"NEW_SD_SAVE");

        let pre_migrate_zips: Vec<_> = std::fs::read_dir(roots.backups_dir())
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("pre-migrate-snapshot-")
            })
            .collect();
        assert_eq!(
            pre_migrate_zips.len(),
            1,
            "pre-migrate safety snapshot zip must exist when SSD had existing saves"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v0910_p1_2_pre_upgrade_backup_fails_closed_on_real_errors_and_unmounted_custom_user_dir() {
        let _serial = lock_install_state_test();
        let (base, db, roots) = make_temp_roots("p1_2_pre_upgrade");

        // 0. Disk headroom check rejects low free space with concrete Chinese message
        let low_disk = check_disk_headroom(16 * 1024 * 1024, 10 * 1024 * 1024, "创建存档备份");
        assert!(matches!(low_disk, Err(CoreError::InvalidInput(_))));
        assert!(low_disk.unwrap_err().to_string().contains("剩余空间不足"));

        // 1. Install V1 on fresh system (default SSD user_dir doesn't exist yet)
        let elf_v1 = make_mock_elf64_x86_64(b"BB_P1_2_V1");
        let m1 = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 1, &elf_v1);
        let stage1 = base.join("s1.AppImage");
        std::fs::write(&stage1, &elf_v1).unwrap();
        let (_, bk1) = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage1,
            &m1,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert!(bk1.is_none());

        // 2. Upgrade V1 -> V2 when default SSD has NO saves yet -> clean NoSavesPresent succeeds
        let elf_v2 = make_mock_elf64_x86_64(b"BB_P1_2_V2");
        let m2 = make_manifest_for_bytes("0.70-linux.12-lindeck.2", 2, &elf_v2);
        let stage2 = base.join("s2.AppImage");
        std::fs::write(&stage2, &elf_v2).unwrap();
        let (meta2, bk2) = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage2,
            &m2,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(meta2.build_version, "0.70-linux.12-lindeck.2");
        assert!(bk2.is_none());

        // 3. Configure custom user_dir on microSD that does NOT exist (simulating unmounted/missing dir)
        //    -> Upgrade V2 -> V3 MUST fail closed and keep V2 untouched!
        let missing_custom = roots.media_roots[0].join("unmounted_bb_saves");
        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string(&serde_json::json!({
                "user_dir": missing_custom.to_string_lossy()
            }))
            .unwrap(),
        )
        .unwrap();
        let elf_v3 = make_mock_elf64_x86_64(b"BB_P1_2_V3");
        let m3 = make_manifest_for_bytes("0.70-linux.13-lindeck.1", 3, &elf_v3);
        let stage3 = base.join("s3.AppImage");
        std::fs::write(&stage3, &elf_v3).unwrap();
        let res_unmounted = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage3,
            &m3,
            "gitcode",
            1024,
            1024 * 1024,
        );
        assert!(
            matches!(res_unmounted, Err(CoreError::InvalidInput(_))),
            "missing custom user_dir must abort upgrade instead of treating as NoSavesPresent: {:?}",
            res_unmounted
        );
        assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v2);

        // 4. Real I/O error during pre-upgrade backup (backups_dir blocked by a regular file)
        //    MUST abort upgrade instead of being swallowed!
        std::fs::write(&roots.bb_launcher_settings_path, "{}").unwrap();
        let live_save = roots
            .default_ssd_user_dir()
            .join("savedata/1/CUSA03173/SPRJ0005/userdata0000");
        std::fs::create_dir_all(live_save.parent().unwrap()).unwrap();
        std::fs::write(&live_save, b"PRECIOUS_SAVE").unwrap();
        let backups_dir = roots.backups_dir();
        if backups_dir.exists() {
            let _ = std::fs::remove_dir_all(&backups_dir);
        }
        std::fs::create_dir_all(backups_dir.parent().unwrap()).unwrap();
        std::fs::write(&backups_dir, b"BLOCK_BACKUPS_DIR_IO_ERR").unwrap();

        let res_io = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage3,
            &m3,
            "gitcode",
            1024,
            1024 * 1024,
        );
        assert!(
            res_io.is_err(),
            "I/O failure creating pre-upgrade backup MUST abort upgrade"
        );
        assert_eq!(
            std::fs::read(roots.appimage_path()).unwrap(),
            elf_v2,
            "active runtime V2 must stay untouched after aborted upgrade"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v0910_p1_3_preserves_healthy_previous_on_reinstall_repair_and_rolls_back_failed_swap() {
        let _serial = lock_install_state_test();
        let (base, db, roots) = make_temp_roots("p1_3_tx_rollback");

        // Install V1 -> Upgrade to V2 (active=V2, previous=V1)
        let elf_v1 = make_mock_elf64_x86_64(b"BB_P1_3_V1");
        let m1 = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 1, &elf_v1);
        let s1 = base.join("s1.AppImage");
        std::fs::write(&s1, &elf_v1).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &s1,
            &m1,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        let elf_v2 = make_mock_elf64_x86_64(b"BB_P1_3_V2");
        let m2 = make_manifest_for_bytes("0.70-linux.12-lindeck.2", 2, &elf_v2);
        let s2 = base.join("s2.AppImage");
        std::fs::write(&s2, &elf_v2).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &s2,
            &m2,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v2);
        assert_eq!(std::fs::read(roots.previous_appimage_path()).unwrap(), elf_v1);

        // Case 1: Reinstalling SAME healthy V2 MUST preserve healthy previous V1!
        let s2_again = base.join("s2_again.AppImage");
        std::fs::write(&s2_again, &elf_v2).unwrap();
        let (reinstalled, _) = commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &s2_again,
            &m2,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(reinstalled.build_version, "0.70-linux.12-lindeck.2");
        assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v2);
        assert_eq!(
            std::fs::read(roots.previous_appimage_path()).unwrap(),
            elf_v1,
            "same-version healthy reinstall MUST NOT overwrite previous V1!"
        );
        assert_eq!(
            read_runtime_meta_file(&roots.previous_meta_path())
                .unwrap()
                .build_version,
            "0.70-linux.12-lindeck.1"
        );

        // Case 2: Corrupt active V2, then reinstall V2 -> repairs V2 in-place while preserving healthy V1!
        std::fs::write(roots.appimage_path(), b"CORRUPTED_V2_BYTES").unwrap();
        let s2_repair = base.join("s2_repair.AppImage");
        std::fs::write(&s2_repair, &elf_v2).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &s2_repair,
            &m2,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v2);
        assert_eq!(
            std::fs::read(roots.previous_appimage_path()).unwrap(),
            elf_v1,
            "repairing corrupted V2 MUST preserve healthy previous V1!"
        );

        // Case 3: Corrupt active V2, then upgrade to V3 -> installs V3 while STILL preserving healthy V1!
        std::fs::write(roots.appimage_path(), b"CORRUPTED_V2_AGAIN").unwrap();
        let elf_v3 = make_mock_elf64_x86_64(b"BB_P1_3_V3");
        let m3 = make_manifest_for_bytes("0.70-linux.13-lindeck.1", 3, &elf_v3);
        let s3 = base.join("s3.AppImage");
        std::fs::write(&s3, &elf_v3).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &s3,
            &m3,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();
        assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v3);
        assert_eq!(
            std::fs::read(roots.previous_appimage_path()).unwrap(),
            elf_v1,
            "upgrading over corrupted V2 MUST NOT overwrite healthy previous V1 with corrupted V2!"
        );

        // Case 4: Mid-swap transactional failure rollback at all 3 injection points!
        let elf_v4 = make_mock_elf64_x86_64(b"BB_P1_3_V4");
        let m4 = make_manifest_for_bytes("0.70-linux.14-lindeck.1", 4, &elf_v4);
        for stage_name in ["after_rotate", "before_meta", "before_wrapper"] {
            let s4 = base.join(format!("s4_{}.AppImage", stage_name));
            std::fs::write(&s4, &elf_v4).unwrap();
            let err = commit_verified_bloodborne_runtime_with_hook(
                &db,
                &roots,
                &s4,
                &m4,
                "gitcode",
                1024,
                1024 * 1024,
                Some(stage_name),
            );
            assert!(err.is_err(), "injected failure {} must return Err", stage_name);
            assert_eq!(std::fs::read(roots.appimage_path()).unwrap(), elf_v3);
            assert_eq!(std::fs::read(roots.previous_appimage_path()).unwrap(), elf_v1);
            assert_eq!(
                read_runtime_meta_file(&roots.runtime_meta_path())
                    .unwrap()
                    .build_version,
                "0.70-linux.13-lindeck.1"
            );
            assert_eq!(
                read_runtime_meta_file(&roots.previous_meta_path())
                    .unwrap()
                    .build_version,
                "0.70-linux.12-lindeck.1"
            );
            let (health, _, _, _) =
                check_bloodborne_runtime_health_bounds(&roots.runtime_dir(), 1024, 1024 * 1024, true);
            assert_eq!(
                health, "ready",
                "runtime must remain healthy after {} rollback",
                stage_name
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v0910_p1_4_directory_level_save_restore_prevents_mixed_slots_and_rolls_back_on_failure() {
        let (base, _db, roots) = make_temp_roots("p1_4_dir_restore");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        let user_dir = roots.default_ssd_user_dir();
        let sprj_eu = user_dir.join("savedata/1/CUSA03173/SPRJ0005");
        let sprj_us = user_dir.join("savedata/1/CUSA00900/SPRJ0005");
        std::fs::create_dir_all(&sprj_eu).unwrap();
        std::fs::create_dir_all(&sprj_us).unwrap();

        // Older state: ONLY userdata0000 and userdata0010 in EU + userdata0000 in US
        std::fs::write(sprj_eu.join("userdata0000"), b"OLD_CHAR_0").unwrap();
        std::fs::write(sprj_eu.join("userdata0010"), b"OLD_SYS_10").unwrap();
        std::fs::write(sprj_us.join("userdata0000"), b"OLD_US_CHAR_0").unwrap();
        std::fs::write(roots.bbport_ini_path(), "upscaler=fsr3\npreset=1\n").unwrap();

        let old_snap = backup_bloodborne_saves_with_roots(
            &roots,
            "lindeck_snapshot",
            true,
            None,
            Some(&empty_proc),
        )
        .unwrap();

        // Newer live state adds extra character slots userdata0001 & userdata0002 + mutates existing
        std::fs::write(sprj_eu.join("userdata0000"), b"NEW_CHAR_0").unwrap();
        std::fs::write(sprj_eu.join("userdata0001"), b"STALE_EXTRA_CHAR_1").unwrap();
        std::fs::write(sprj_eu.join("userdata0002"), b"STALE_EXTRA_CHAR_2").unwrap();
        std::fs::write(sprj_eu.join("userdata0010"), b"NEW_SYS_10").unwrap();
        std::fs::write(sprj_us.join("userdata0000"), b"NEW_US_CHAR_0").unwrap();
        std::fs::write(roots.bbport_ini_path(), "upscaler=off\n").unwrap();

        // 1. Mid-restore failure during swap MUST roll back ALL changes!
        for fail_stage in [
            "mid_sprj_swap",
            "second_sprj_swap",
            "before_ini_commit",
            "after_swap_before_commit",
        ] {
            let err = restore_bloodborne_saves_backup_with_roots_opts_and_hook(
                &roots,
                &old_snap.backup_path,
                true,
                &BloodborneRestoreOptions::default(),
                Some(&empty_proc),
                Some(fail_stage),
            );
            assert!(err.is_err(), "injected restore failure {} must return Err", fail_stage);
            assert_eq!(std::fs::read(sprj_eu.join("userdata0000")).unwrap(), b"NEW_CHAR_0");
            assert_eq!(
                std::fs::read(sprj_eu.join("userdata0001")).unwrap(),
                b"STALE_EXTRA_CHAR_1"
            );
            assert_eq!(
                std::fs::read(sprj_eu.join("userdata0002")).unwrap(),
                b"STALE_EXTRA_CHAR_2"
            );
            assert_eq!(
                std::fs::read(sprj_us.join("userdata0000")).unwrap(),
                b"NEW_US_CHAR_0"
            );
            assert_eq!(
                std::fs::read_to_string(roots.bbport_ini_path()).unwrap(),
                "upscaler=off\n"
            );
        }

        // 2. Full restore succeeds and REMOVES stale userdata0001 & userdata0002 (ZERO mixed files!)
        let ok = restore_bloodborne_saves_backup_with_roots(
            &roots,
            &old_snap.backup_path,
            true,
            Some(&empty_proc),
        )
        .unwrap();
        assert_eq!(ok.restored_save_ids, vec!["CUSA00900", "CUSA03173"]);
        assert_eq!(std::fs::read(sprj_eu.join("userdata0000")).unwrap(), b"OLD_CHAR_0");
        assert_eq!(std::fs::read(sprj_eu.join("userdata0010")).unwrap(), b"OLD_SYS_10");
        assert!(
            !sprj_eu.join("userdata0001").exists(),
            "stale userdata0001 must NOT remain after directory-level restore"
        );
        assert!(
            !sprj_eu.join("userdata0002").exists(),
            "stale userdata0002 must NOT remain after directory-level restore"
        );
        assert_eq!(
            std::fs::read(sprj_us.join("userdata0000")).unwrap(),
            b"OLD_US_CHAR_0"
        );
        assert_eq!(
            std::fs::read_to_string(roots.bbport_ini_path()).unwrap(),
            "upscaler=fsr3\npreset=1\n"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v0910_p2_1_upstream_compat_cross_region_confirmation_and_multi_id_selection() {
        let (base, db, roots) = make_temp_roots("p2_1_cross_region");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        // Configure active game as Asian GOTY CUSA03023
        let game_dir = roots.home_dir.join("Games/BB_CUSA03023");
        create_mock_bb_game_dir(&game_dir, "CUSA03023", "01.09", true, true);
        set_bloodborne_game_paths_with_roots_and_proc(
            &db,
            &game_dir.to_string_lossy(),
            None,
            &roots,
            Some(&empty_proc),
        )
        .unwrap();

        // 1. Single-region EU CUSA03173 upstream-compat ZIP imported into active CUSA03023 game
        let eu_zip = roots.home_dir.join("Games/eu_export.zip");
        write_stored_zip_archive(
            &eu_zip,
            &[],
            &[
                ("CUSA03173_SPRJ0005/userdata0000", b"EU_CHAR_DATA"),
                ("CUSA03173_SPRJ0005/userdata0010", b"EU_SYS_DATA"),
            ],
        )
        .unwrap();

        let inspected =
            inspect_bloodborne_backup_zip_with_roots(&roots, &eu_zip.to_string_lossy()).unwrap();
        assert_eq!(inspected.detected_format, "upstream_compat");
        assert_eq!(inspected.source_save_ids, vec!["CUSA03173"]);
        assert_eq!(inspected.current_game_save_id.as_deref(), Some("CUSA03023"));
        assert_eq!(
            inspected.recommended_target_save_id.as_deref(),
            Some("CUSA03023")
        );
        assert!(inspected.is_cross_region);
        assert!(!inspected.requires_source_selection);

        // Without confirm_cross_region -> MUST reject and explain source vs target ID
        let unconfirmed = restore_bloodborne_saves_backup_with_roots_opts_and_hook(
            &roots,
            &eu_zip.to_string_lossy(),
            false,
            &BloodborneRestoreOptions::default(),
            Some(&empty_proc),
            None,
        );
        assert!(matches!(unconfirmed, Err(CoreError::InvalidInput(_))));
        assert!(unconfirmed.unwrap_err().to_string().contains("CUSA03173"));

        // With confirm_cross_region = true -> imports cleanly into CURRENT game's CUSA03023!
        let confirmed = restore_bloodborne_saves_backup_with_roots_opts_and_hook(
            &roots,
            &eu_zip.to_string_lossy(),
            false,
            &BloodborneRestoreOptions {
                source_save_id: None,
                target_save_id: None,
                confirm_cross_region: true,
            },
            Some(&empty_proc),
            None,
        )
        .unwrap();
        assert!(confirmed.cross_region_mapped);
        assert_eq!(confirmed.source_save_id.as_deref(), Some("CUSA03173"));
        assert_eq!(confirmed.target_save_id.as_deref(), Some("CUSA03023"));
        assert_eq!(
            std::fs::read(
                roots
                    .default_ssd_user_dir()
                    .join("savedata/1/CUSA03023/SPRJ0005/userdata0000")
            )
            .unwrap(),
            b"EU_CHAR_DATA"
        );
        assert!(
            !roots
                .default_ssd_user_dir()
                .join("savedata/1/CUSA03173/SPRJ0005/userdata0000")
                .exists(),
            "cross-region import must target active game's CUSA03023, not unreferenced CUSA03173"
        );

        // 2. Multi-ID upstream-compat ZIP requires explicit source_save_id selection
        let multi_zip = roots.home_dir.join("Games/multi_export.zip");
        write_stored_zip_archive(
            &multi_zip,
            &[],
            &[
                ("CUSA00900_SPRJ0005/userdata0000", b"US_DATA"),
                ("CUSA03173_SPRJ0005/userdata0000", b"EU_DATA"),
            ],
        )
        .unwrap();
        let multi_info =
            inspect_bloodborne_backup_zip_with_roots(&roots, &multi_zip.to_string_lossy()).unwrap();
        assert!(multi_info.requires_source_selection);
        assert_eq!(multi_info.source_save_ids, vec!["CUSA00900", "CUSA03173"]);

        assert!(matches!(
            restore_bloodborne_saves_backup_with_roots_opts_and_hook(
                &roots,
                &multi_zip.to_string_lossy(),
                false,
                &BloodborneRestoreOptions {
                    source_save_id: None,
                    target_save_id: None,
                    confirm_cross_region: true,
                },
                Some(&empty_proc),
                None,
            ),
            Err(CoreError::InvalidInput(_))
        ));

        let picked = restore_bloodborne_saves_backup_with_roots_opts_and_hook(
            &roots,
            &multi_zip.to_string_lossy(),
            false,
            &BloodborneRestoreOptions {
                source_save_id: Some("CUSA00900".into()),
                target_save_id: Some("CUSA03023".into()),
                confirm_cross_region: true,
            },
            Some(&empty_proc),
            None,
        )
        .unwrap();
        assert_eq!(picked.source_save_id.as_deref(), Some("CUSA00900"));
        assert_eq!(picked.target_save_id.as_deref(), Some("CUSA03023"));
        assert_eq!(
            std::fs::read(
                roots
                    .default_ssd_user_dir()
                    .join("savedata/1/CUSA03023/SPRJ0005/userdata0000")
            )
            .unwrap(),
            b"US_DATA"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v0910_p2_2_user_dir_precedence_matches_upstream_launcher_and_redacts_extra_env() {
        let (base, _db, mut roots) = make_temp_roots("p2_2_precedence");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        let env_dir = roots.home_dir.join("Games/from_env");
        let cfg_dir = roots.home_dir.join("Games/from_settings");
        let extra_first = roots.home_dir.join("Games/from_extra_first");
        let extra_winner = roots.home_dir.join("Games/from_extra_winner");
        for d in [&env_dir, &cfg_dir, &extra_first, &extra_winner] {
            std::fs::create_dir_all(d).unwrap();
        }

        roots.bb_user_dir_env = Some(env_dir.clone());

        // 1. settings.json["user_dir"] overrides process BB_USER_DIR (matching bbport_launcher.py!)
        let mut s1 = Map::new();
        s1.insert(
            "user_dir".into(),
            Value::String(cfg_dir.to_string_lossy().into_owned()),
        );
        let resolved1 = resolve_validated_user_dir(&roots, &s1, true).unwrap();
        assert_eq!(resolved1, canonical_or_self(&cfg_dir));
        let ov1 = inspect_bloodborne_saves_with_roots(&roots, &s1, None);
        assert!(ov1
            .user_dir_warning
            .as_deref()
            .is_some_and(|w| w.contains("多处存档目录")));

        // 2. extra_env string overrides BOTH settings["user_dir"] AND process env (last wins!),
        //    and NEVER leaks sibling secret env vars into user_dir_warning!
        let mut s2 = s1.clone();
        s2.insert(
            "extra_env".into(),
            Value::String(format!(
                "SECRET_TOKEN=DO_NOT_LEAK_XYZ BB_USER_DIR={} BB_USER_DIR={}",
                extra_first.to_string_lossy(),
                extra_winner.to_string_lossy()
            )),
        );
        let resolved2 = resolve_validated_user_dir(&roots, &s2, true).unwrap();
        assert_eq!(resolved2, canonical_or_self(&extra_winner));
        let ov2 = inspect_bloodborne_saves_with_roots(&roots, &s2, None);
        let warn2 = ov2.user_dir_warning.unwrap_or_default();
        assert!(warn2.contains("extra_env"));
        assert!(!warn2.contains("DO_NOT_LEAK_XYZ"));
        assert!(!warn2.contains("SECRET_TOKEN"));

        // 3. migrate_bloodborne_saves_to_ssd refuses when extra_env defines BB_USER_DIR
        std::fs::create_dir_all(roots.bb_launcher_settings_path.parent().unwrap()).unwrap();
        std::fs::write(
            &roots.bb_launcher_settings_path,
            serde_json::to_string(&Value::Object(s2)).unwrap(),
        )
        .unwrap();
        let mig_err = migrate_bloodborne_saves_to_ssd_with_roots(&roots, Some(&empty_proc));
        assert!(matches!(mig_err, Err(CoreError::InvalidInput(_))));
        let mig_msg = mig_err.unwrap_err().to_string();
        assert!(mig_msg.contains("extra_env"));
        assert!(!mig_msg.contains("DO_NOT_LEAK_XYZ"));

        // 4. Empty `BB_USER_DIR=` in extra_env resets to default SSD
        std::fs::create_dir_all(roots.default_ssd_user_dir()).unwrap();
        let mut s3 = s1.clone();
        s3.insert("extra_env".into(), Value::String("BB_USER_DIR=".into()));
        let resolved3 = resolve_validated_user_dir(&roots, &s3, false).unwrap();
        assert_eq!(resolved3, canonical_or_self(&roots.default_ssd_user_dir()));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v0910_p2_3_p2_4_p3_2_p3_3_policy_shortcut_logs_and_launcher_config_guards() {
        let (base, db, roots) = make_temp_roots("p2_3_4_p3_all");
        let empty_proc = base.join("empty_proc");
        std::fs::create_dir_all(&empty_proc).unwrap();

        // --- P2-3: Unified backup/restore policy rejects oversized backups BEFORE leaving ZIP on disk ---
        let sprj = roots
            .default_ssd_user_dir()
            .join("savedata/1/CUSA03173/SPRJ0005");
        std::fs::create_dir_all(&sprj).unwrap();
        std::fs::write(sprj.join("userdata0000"), vec![0xABu8; 512]).unwrap();
        let tight = ZipSecurityPolicy {
            max_entries: 10,
            max_total_uncompressed_bytes: 1024,
            max_single_file_bytes: 256,
            compression: ZipCompressionPolicy::StoredOrDeflate,
        };
        let oversized_err = backup_bloodborne_saves_internal_with_policy(
            &roots,
            "lindeck_snapshot",
            false,
            None,
            "tight-test",
            false,
            &tight,
        );
        assert!(matches!(oversized_err, Err(CoreError::SecurityViolation(_))));
        assert!(
            !roots.backups_dir().exists()
                || std::fs::read_dir(roots.backups_dir()).unwrap().count() == 0,
            "rejected backup must not leave an unrecoverable ZIP on disk"
        );

        // --- P2-4: Tags alone (`LinDeck` + `Bloodborne`) MUST NOT claim external shortcut ---
        let elf = make_mock_elf64_x86_64(b"BB_P2_4");
        let m1 = make_manifest_for_bytes("0.70-linux.12-lindeck.1", 1, &elf);
        let stage = base.join("st.AppImage");
        std::fs::write(&stage, &elf).unwrap();
        commit_verified_bloodborne_runtime_with_roots(
            &db,
            &roots,
            &stage,
            &m1,
            "gitcode",
            1024,
            1024 * 1024,
        )
        .unwrap();

        let steam_root = roots.home_dir.join(".local/share/Steam");
        let acct_cfg = steam_root.join("userdata/7777777/config");
        std::fs::create_dir_all(&acct_cfg).unwrap();
        std::fs::create_dir_all(steam_root.join("config")).unwrap();
        let shortcuts_vdf = acct_cfg.join("shortcuts.vdf");

        let user_tagged = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "My Custom Bloodborne".into(),
                exe: "/home/deck/custom-bb-launcher.sh".into(),
                start_dir: "/home/deck".into(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into(), "Bloodborne".into()],
            },
        )
        .unwrap();

        assert!(!is_lindeck_managed_bloodborne_shortcut(
            &user_tagged,
            &roots.wrapper_path(),
            Some("7777777"),
            Some("7777777"),
            Some(user_tagged.appid_u32),
        ));
        assert!(is_external_bloodborne_shortcut(
            &user_tagged,
            &roots.wrapper_path(),
            Some("7777777"),
            Some("7777777"),
            Some(user_tagged.appid_u32),
        ));

        // Even if SQLite recorded user_tagged's AppID, remove MUST NOT delete it!
        db.update_kv::<BloodbornePersistedConfig, ()>(BLOODBORNE_KV_KEY, |c| {
            c.managed_steam_account_id = Some("7777777".into());
            c.managed_steam_appid = Some(user_tagged.appid_u32);
            Ok(())
        })
        .unwrap();
        let removed_ext = remove_bloodborne_steam_shortcut_with_roots(
            &db,
            &roots,
            Some("7777777"),
            false,
            false,
        )
        .unwrap();
        assert!(!removed_ext);
        assert_eq!(read_shortcuts_file(&shortcuts_vdf).unwrap().len(), 1);

        // --- P3-2: Log diagnostics eliminate false positives & recent log skips CSV files ---
        assert_eq!(
            diagnose_bloodborne_log_text("[INFO] Upscaler FSR3 preset=balanced (40 FPS)"),
            None,
            "'balanced' must NOT trigger 'lance' 60 FPS patch false positive"
        );
        assert_eq!(
            diagnose_bloodborne_log_text(
                "[INFO] Loaded sce_module/libc.prx and libSceFios2.prx OK"
            ),
            None,
            "normal PRX load log must NOT trigger missing PRX false positive"
        );
        assert_eq!(
            diagnose_bloodborne_log_text("[INFO] Caching dvdroot_ps4/shader/s01.dcx (12ms)"),
            None,
            "normal .dcx load log must NOT trigger corrupted shader false positive"
        );
        assert_eq!(
            diagnose_bloodborne_log_text("[INFO] Frame delta 01.00 ms"),
            None,
            "timestamp 01.00 must NOT trigger wrong version false positive"
        );
        assert!(diagnose_bloodborne_log_text("ERROR: Lance McDonald 60 fps patch detected").is_some());
        assert!(
            diagnose_bloodborne_log_text("ERROR: failed to load sce_module/libSceFios2.prx")
                .is_some()
        );
        assert!(
            diagnose_bloodborne_log_text("ERROR: failed to decompress shader.dcx: invalid zlib")
                .is_some()
        );

        std::fs::create_dir_all(roots.logs_dir()).unwrap();
        std::fs::write(roots.logs_dir().join("session.log"), "REAL_LOG_CONTENT\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(
            roots.logs_dir().join("session.frames.csv"),
            "frame,ms\n1,25.0\n",
        )
        .unwrap();
        std::fs::write(
            roots.logs_dir().join("session.readbacks.csv"),
            "rb,ms\n1,0.5\n",
        )
        .unwrap();
        let recent = read_bloodborne_recent_log_with_roots(&roots).unwrap();
        assert_eq!(recent.file_name.as_deref(), Some("session.log"));
        assert!(recent.content.contains("REAL_LOG_CONTENT"));

        // --- P3-3: Config edits refuse while upstream launcher is running ---
        let game_dir = roots.home_dir.join("Games/BB_GUARD");
        create_mock_bb_game_dir(&game_dir, "CUSA03173", "01.09", true, true);
        let launcher_proc = base.join("launcher_proc");
        std::fs::create_dir_all(launcher_proc.join("8888")).unwrap();
        std::fs::write(launcher_proc.join("8888/comm"), "python3\n").unwrap();
        std::fs::write(launcher_proc.join("8888/stat"), "8888 (python3) S 1 1").unwrap();
        std::fs::write(
            launcher_proc.join("8888/cmdline"),
            b"python3\0/tmp/.mount_bb/bbport_launcher.py\0",
        )
        .unwrap();

        assert!(matches!(
            set_bloodborne_game_paths_with_roots_and_proc(
                &db,
                &game_dir.to_string_lossy(),
                None,
                &roots,
                Some(&launcher_proc),
            ),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            apply_bloodborne_steamdeck_preset_with_roots_and_proc(
                &db,
                &roots,
                Some(&launcher_proc)
            ),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            revert_bloodborne_preset_with_roots_and_proc(&db, &roots, Some(&launcher_proc)),
            Err(CoreError::InvalidInput(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }
}
