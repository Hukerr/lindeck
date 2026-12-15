//! Pure-Rust Extensible Classic Emulators Hub & PSP (PPSSPP) Engine.
//!
//! Architecture & Compliance:
//! - Strictly open-source emulator runtimes only (starting with GPL-2.0-or-later PPSSPP).
//! - ZERO proprietary BIOS, firmware, decryption keys, or copyrighted game ROMs are bundled or downloaded.
//! - Portable user data under `~/Games/PSP/` survives LinDeck and PPSSPP AppImage upgrades.
//! - Native Linux execution via `launch-ppsspp.sh` (`DISABLE_AUTO_UPDATES=1` + `--memstick`),
//!   explicitly stripping any stale Steam `CompatToolMapping` so Proton is never attached.
//! - Strictly pure Rust: ZERO UI runtime framework imports; all external binaries run via
//!   `crate::core::host_cmd::host_command`; all serde structs carry `#[serde(default)]`.

use crate::core::archive::{extract_archive_windows_style, inspect_archive};
use crate::core::db::Database;
use crate::core::env::{resolve_data_dir, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{trash_entries_with_roots, validate_single_entry_name};
#[cfg(any(target_os = "linux", test))]
use crate::core::host_cmd::host_command;
use crate::core::lan_drop::LanDropStartConfig;
use crate::core::steam_vdf::{
    atomic_write_with_backup, discover_steam_accounts, find_primary_steam_root, is_steam_running,
    read_compat_tool_mapping_file, read_shortcuts_file, relaunch_steam_silent,
    remove_compat_tool_mapping_file, remove_shortcut_in_file, shutdown_steam_gracefully,
    upsert_shortcut_file, SteamAccountInfo, SteamShortcutEntry, UpsertShortcutParams,
};
#[cfg(any(target_os = "linux", test))]
use crate::core::steam_vdf::reap_child_process;
#[cfg(target_os = "linux")]
use crate::core::updater::{
    concise_curl_stderr, parse_http_redirect_header, split_curl_body_and_http_code,
};
use chrono::{DateTime, Datelike, Timelike, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
#[cfg(any(target_os = "linux", test))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
#[cfg(any(target_os = "linux", test))]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;

/// Open-source emulator runtime mirror release tag & manifest filename (published to GitCode & GitHub).
pub const EMULATOR_RUNTIMES_TAG: &str = "emulator-runtimes";
pub const EMULATOR_RUNTIMES_MANIFEST_FILE: &str = "emulator-runtimes.json";
pub const EMULATOR_MIRROR_GITCODE_REPO: &str = "alltogether/lindeck";
pub const EMULATOR_MIRROR_GITHUB_REPO: &str = "Hukerr/lindeck";

/// Plausible size bounds for an official x86_64 PPSSPP Anylinux AppImage (10 MiB..300 MiB).
pub const MIN_PPSSPP_APPIMAGE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_PPSSPP_APPIMAGE_BYTES: u64 = 300 * 1024 * 1024;

/// Maximum `PARAM.SFO` / ISO9660 directory read buffer (64 KiB) to guarantee bounded memory.
const MAX_SFO_READ_BYTES: usize = 64 * 1024;

/// Maximum directory recursion depth when scanning `~/Games/PSP/roms/`.
const MAX_ROM_SCAN_DEPTH: usize = 2;

/// Maximum file size accepted for Pure-LAN PSP QR Drop uploads (4 GiB).
pub const PSP_LAN_DROP_MAX_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Safety headroom required on disk before extracting a PSP archive into `roms/` (64 MiB).
const EXTRACT_DISK_HEADROOM_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum manifest download size passed to `curl --max-filesize` (1 MiB).
#[cfg(target_os = "linux")]
const MAX_MANIFEST_DOWNLOAD_BYTES: &str = "1048576";

/// Supported PSP disc/game image extensions (lowercase, without leading dot).
pub const PSP_DISC_EXTENSIONS: &[&str] = &["iso", "cso", "chd", "pbp"];

/// Supported archive extensions for importing or LAN-dropping PSP games.
pub const PSP_ARCHIVE_EXTENSIONS: &[&str] = &["zip", "7z", "rar"];

/// Default Steam Non-Steam shortcut title for PPSSPP Big-Screen handheld console mode.
pub const PSP_CONSOLE_SHORTCUT_NAME: &str = "PPSSPP · PSP 掌机模式";

/// SQLite `kv_store` key persisting multi-library & microSD ROM directory preferences.
pub const PSP_LIBRARIES_KV_KEY: &str = "psp_libraries_v1";

/// Metadata manifest filename embedded inside LinDeck PSP save backup `.zip` archives.
const PSP_BACKUP_MANIFEST_FILE: &str = "lindeck-psp-backup.json";

/// Maximum entries and total uncompressed bytes permitted in a PSP save backup archive (2 GiB, ZIP32 safe).
const MAX_PSP_BACKUP_ENTRIES: usize = 10_000;
const MAX_PSP_BACKUP_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Maximum stderr bytes captured during the 2-second desktop startup observation window.
#[cfg(any(target_os = "linux", test))]
const MAX_LAUNCH_STDERR_BYTES: usize = 8 * 1024;

/// Startup observation window for `launch_psp_desktop` to catch immediate exit/permission/FUSE crashes.
#[cfg(target_os = "linux")]
const PSP_LAUNCH_OBSERVE_TIMEOUT: Duration = Duration::from_secs(2);

/// Static launcher wrapper script (`0755`, LF endings, zero untrusted interpolation).
/// - `DISABLE_AUTO_UPDATES=1` disables `quick-sharun` `10-self-updater.hook` GitHub popups.
/// - `--memstick` pins all saves, savestates, textures, and configs inside `~/Games/PSP/memstick`.
pub const PPSSPP_WRAPPER_SCRIPT: &str = "#!/usr/bin/env bash\n\
set -euo pipefail\n\
export DISABLE_AUTO_UPDATES=1\n\
MEMSTICK_DIR=\"${LINDECK_PSP_MEMSTICK:-$HOME/Games/PSP/memstick}\"\n\
mkdir -p \"$MEMSTICK_DIR/PSP/SYSTEM\" \"$HOME/Games/PSP/roms\"\n\
APPIMAGE=\"$(dirname \"$(readlink -f \"$0\")\")/PPSSPP.AppImage\"\n\
exec \"$APPIMAGE\" --memstick \"$MEMSTICK_DIR\" \"$@\"\n";

/// Complete PPSSPP `v2.0` Steam Deck `[ControlMapping]` bindings.
///
/// Verified directly against `hrydgard/ppsspp@v2.0` (`SDLJoystick.cpp`, `KeyMapDefaults.cpp`,
/// `KeyMap.cpp`):
/// 1. Stock Linux SDL3 maps Steam Deck L1/R1 to `NKCODE_BUTTON_6` (`193`) / `NKCODE_BUTTON_5` (`192`),
///    while default Linux bindings use `10-194`/`10-195` (leaving L1/R1 dead!).
/// 2. `KeyMap::LoadFromIni()` erases every PSP button omitted from `[ControlMapping]`, so all
///    24 mappings MUST be written as a complete block.
/// 3. `Pause = 1-111,10-4034,10-106:10-107` binds Esc + L2 (`AXIS_LTRIGGER+`) + L3+R3 combo
///    for instant Gaming Mode Pause / Save-State / Exit access.
pub const PSP_STEAM_DECK_CONTROL_MAPPINGS: &[(&str, &str)] = &[
    ("Up", "1-19,10-19"),
    ("Down", "1-20,10-20"),
    ("Left", "1-21,10-21"),
    ("Right", "1-22,10-22"),
    ("Cross", "1-54,10-189"),
    ("Circle", "1-52,10-190"),
    ("Square", "1-29,10-191"),
    ("Triangle", "1-47,10-188"),
    ("Start", "1-62,10-197"),
    ("Select", "1-66,10-196"),
    ("L", "1-45,10-193"),
    ("R", "1-51,10-192"),
    ("An.Up", "1-37,10-4003"),
    ("An.Down", "1-39,10-4002"),
    ("An.Left", "1-38,10-4001"),
    ("An.Right", "1-40,10-4000"),
    ("RightAn.Up", "10-4029"),
    ("RightAn.Down", "10-4028"),
    ("RightAn.Left", "10-4023"),
    ("RightAn.Right", "10-4022"),
    ("Pause", "1-111,10-4034,10-106:10-107"),
    ("Analog speed", "10-4036"),
    ("Fast-forward", "1-61"),
    ("Pause (no menu)", "1-138"),
];

// ==================== Extensible Emulator Catalog ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EmulatorSpec {
    pub emulator_id: String,
    pub runtime_id: String,
    pub display_name: String,
    pub console_name: String,
    pub upstream_repo: String,
    pub license: String,
    pub requires_bios: bool,
    pub supported_extensions: Vec<String>,
    pub active: bool,
}

/// Build LinDeck's extensible classic emulator catalog (PSP/PPSSPP live; ready for future consoles).
pub fn build_emulator_catalog() -> Vec<EmulatorSpec> {
    vec![EmulatorSpec {
        emulator_id: "psp".into(),
        runtime_id: "ppsspp".into(),
        display_name: "PPSSPP (PSP 开源模拟器)".into(),
        console_name: "PlayStation Portable".into(),
        upstream_repo: "hrydgard/ppsspp".into(),
        license: "GPL-2.0-or-later".into(),
        requires_bios: false,
        supported_extensions: PSP_DISC_EXTENSIONS.iter().map(|s| (*s).to_string()).collect(),
        active: true,
    }]
}

// ==================== Public IPC Data Models (All Carry #[serde(default)]) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EmulatorInstallProgress {
    pub active: bool,
    pub emulator_id: String,
    /// "idle" | "fetching_manifest" | "downloading" | "verifying" | "installing" | "done" | "error"
    pub stage: String,
    pub source_label: String,
    pub current_part: usize,
    pub total_parts: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
}

impl Default for EmulatorInstallProgress {
    fn default() -> Self {
        Self {
            active: false,
            emulator_id: String::new(),
            stage: "idle".into(),
            source_label: String::new(),
            current_part: 0,
            total_parts: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspGameEntry {
    pub file_name: String,
    pub path: String,
    pub format: String,
    pub size_bytes: u64,
    pub title: String,
    pub disc_id: Option<String>,
    pub steam_shortcut_appid: Option<u32>,
    pub steam_uri: Option<String>,
    pub library_id: String,
    pub library_label: String,
    pub library_kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspPresetState {
    pub config_exists: bool,
    pub controls_exists: bool,
    pub golden_preset_applied: bool,
    pub language: String,
    pub graphics_backend: String,
    pub internal_resolution: u32,
    pub skip_buffer_effects: bool,
    pub gamepad_l1_r1_fixed: bool,
    pub pause_hotkey_configured: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspShortcutSummary {
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub app_name: String,
    pub exe_path: String,
    pub launch_options: String,
    pub has_stale_proton_mapping: bool,
    pub exe_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspRomLibrariesConfig {
    pub active_import_dir: Option<String>,
    pub custom_dirs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspRomLibraryDir {
    pub id: String,
    pub label: String,
    pub path: String,
    /// "internal" | "microsd" | "custom"
    pub kind: String,
    pub mounted: bool,
    pub exists: bool,
    pub is_active_import: bool,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub game_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspMigrateGameResult {
    pub old_path: String,
    pub new_path: String,
    pub steam_shortcut_updated: bool,
    pub steam_restarted: bool,
    pub shortcut_warning: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspSaveSlotEntry {
    pub dir_name: String,
    pub disc_id: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspSaveStateEntry {
    pub file_name: String,
    pub path: String,
    pub disc_id: Option<String>,
    pub slot: Option<u32>,
    pub size_bytes: u64,
    pub modified_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspSaveBackupEntry {
    pub file_name: String,
    pub path: String,
    pub scope: String,
    pub size_bytes: u64,
    pub created_at: String,
    pub location_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspSavesOverview {
    pub savedata_bytes: u64,
    pub states_bytes: u64,
    pub backups_dir: String,
    pub saves: Vec<PspSaveSlotEntry>,
    pub savestates: Vec<PspSaveStateEntry>,
    pub backups: Vec<PspSaveBackupEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspSaveBackupResult {
    pub backup_path: String,
    pub file_name: String,
    pub scope: String,
    pub included_entries: usize,
    pub size_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspSaveRestoreResult {
    pub restored_entries: usize,
    pub pre_restore_backup_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspHubOverview {
    pub emulator_id: String,
    pub runtime_installed: bool,
    /// "not_installed" | "ready" | "corrupted" | "missing_exec_perm" | "missing_wrapper"
    pub runtime_health: String,
    pub runtime_health_detail: Option<String>,
    pub runtime_version: Option<String>,
    pub runtime_source: Option<String>,
    pub appimage_path: String,
    pub wrapper_path: String,
    pub root_dir: String,
    pub roms_dir: String,
    pub active_roms_dir: String,
    pub memstick_dir: String,
    pub savedata_dir: String,
    pub states_dir: String,
    pub backups_dir: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub requires_bios: bool,
    pub preset: PspPresetState,
    pub console_shortcut: Option<PspShortcutSummary>,
    pub external_shortcuts: Vec<PspShortcutSummary>,
    pub rom_libraries: Vec<PspRomLibraryDir>,
    pub games: Vec<PspGameEntry>,
    pub active_account_id: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstallEmulatorRuntimeResult {
    pub emulator_id: String,
    pub version: String,
    pub source: String,
    pub appimage_path: String,
    pub wrapper_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ApplyPspPresetRequest {
    pub internal_resolution: Option<u32>,
    pub graphics_backend: Option<String>,
    pub button_confirm_cross: Option<bool>,
    pub apply_controls: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ApplyPspPresetResult {
    pub config_path: String,
    pub controls_path: String,
    pub internal_resolution: u32,
    pub graphics_backend: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PspImportResult {
    pub imported_games: Vec<String>,
    pub skipped_files: Vec<String>,
    pub extracted_archives: usize,
    pub warnings: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncPspShortcutRequest {
    pub account_id: Option<String>,
    pub game_path: Option<String>,
    pub custom_name: Option<String>,
    pub restart_steam: bool,
    pub adopt_external_appid: Option<u32>,
}

impl Default for SyncPspShortcutRequest {
    fn default() -> Self {
        Self {
            account_id: None,
            game_path: None,
            custom_name: None,
            restart_steam: true,
            adopt_external_appid: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncPspShortcutResult {
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub app_name: String,
    pub is_per_game: bool,
    pub steam_restarted: bool,
    pub cleared_stale_proton: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeletePspGameResult {
    pub trashed_path: String,
    pub shortcut_removed: bool,
    pub shortcut_cleanup_warning: Option<String>,
    pub orphaned_shortcut_appid: Option<u32>,
    pub message: String,
}

// ==================== Mirror Manifest & Runtime Metadata Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EmulatorRuntimePart {
    pub name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub gitcode_url: String,
    pub github_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EmulatorRuntimeEntry {
    pub emulator_id: String,
    pub runtime_id: String,
    pub display_name: String,
    pub version: String,
    pub upstream_repo: String,
    pub upstream_tag: String,
    pub license: String,
    pub format: String,
    pub asset_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub parts: Vec<EmulatorRuntimePart>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EmulatorRuntimeManifest {
    pub schema_version: u32,
    pub generated_at: String,
    pub runtimes: Vec<EmulatorRuntimeEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EmulatorRuntimeMeta {
    pub emulator_id: String,
    pub runtime_id: String,
    pub version: String,
    pub source: String,
    pub asset_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub upstream_repo: String,
    pub license: String,
    pub installed_at: String,
}

// ==================== Live Install Progress State ====================

static EMULATOR_INSTALL_PROGRESS: OnceLock<Mutex<EmulatorInstallProgress>> = OnceLock::new();
static ROMS_DEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
/// In-memory `(len, mtime_nanos, ino) -> sha256` verification cache for `PPSSPP.AppImage`.
static RUNTIME_SHA256_CACHE: OnceLock<Mutex<HashMap<PathBuf, (u64, u64, u64, String)>>> =
    OnceLock::new();

fn install_progress_lock() -> &'static Mutex<EmulatorInstallProgress> {
    EMULATOR_INSTALL_PROGRESS.get_or_init(|| Mutex::new(EmulatorInstallProgress::default()))
}

fn roms_dest_lock() -> &'static Mutex<()> {
    ROMS_DEST_LOCK.get_or_init(|| Mutex::new(()))
}

fn runtime_sha256_cache() -> &'static Mutex<HashMap<PathBuf, (u64, u64, u64, String)>> {
    RUNTIME_SHA256_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn invalidate_runtime_sha256_cache(path: &Path) {
    let mut cache = runtime_sha256_cache().lock();
    cache.remove(path);
    if let Ok(canon) = std::fs::canonicalize(path) {
        cache.remove(&canon);
    }
}

/// Read current in-flight emulator runtime install progress.
pub fn get_emulator_install_progress() -> EmulatorInstallProgress {
    install_progress_lock().lock().clone()
}

/// RAII guard ensuring `active` is never left stuck `true` if an install exits early or panics.
#[cfg(target_os = "linux")]
struct InstallProgressActiveGuard {
    finished: bool,
}

#[cfg(target_os = "linux")]
impl InstallProgressActiveGuard {
    fn new() -> Self {
        Self { finished: false }
    }

    fn mark_finished(&mut self) {
        self.finished = true;
    }
}

#[cfg(target_os = "linux")]
impl Drop for InstallProgressActiveGuard {
    fn drop(&mut self) {
        if !self.finished {
            let mut p = install_progress_lock().lock();
            p.active = false;
            if p.stage != "done" && p.stage != "error" {
                p.stage = "error".into();
                if p.message.is_empty() {
                    p.message = "PPSSPP 安装过程意外中断".into();
                }
            }
        }
    }
}

// ==================== Portable Paths & Wrapper Script ====================

pub fn psp_root_dir_with_home(home_dir: &Path) -> PathBuf {
    home_dir.join("Games").join("PSP")
}

pub fn psp_roms_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_root_dir_with_home(home_dir).join("roms")
}

/// Default portable PSP ROMs directory (`~/Games/PSP/roms`).
pub fn psp_roms_dir() -> PathBuf {
    psp_roms_dir_with_home(&resolve_home_dir())
}

pub fn psp_memstick_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_root_dir_with_home(home_dir).join("memstick")
}

pub fn psp_system_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_memstick_dir_with_home(home_dir).join("PSP").join("SYSTEM")
}

pub fn psp_savedata_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_memstick_dir_with_home(home_dir)
        .join("PSP")
        .join("SAVEDATA")
}

pub fn psp_states_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_memstick_dir_with_home(home_dir)
        .join("PSP")
        .join("PPSSPP_STATE")
}

pub fn psp_textures_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_memstick_dir_with_home(home_dir)
        .join("PSP")
        .join("TEXTURES")
}

pub fn psp_backups_dir_with_home(home_dir: &Path) -> PathBuf {
    psp_root_dir_with_home(home_dir).join("backups")
}

pub fn ppsspp_runtime_dir_with_data(data_dir: &Path) -> PathBuf {
    data_dir.join("emulators").join("ppsspp")
}

pub fn ppsspp_runtime_dir() -> PathBuf {
    ppsspp_runtime_dir_with_data(&resolve_data_dir())
}

/// Ensure the portable `~/Games/PSP/{roms, backups, memstick/PSP/{SYSTEM,SAVEDATA,PPSSPP_STATE,TEXTURES}}` tree exists.
pub fn ensure_psp_user_dirs_with_home(home_dir: &Path) -> CoreResult<()> {
    for dir in [
        psp_roms_dir_with_home(home_dir),
        psp_backups_dir_with_home(home_dir),
        psp_system_dir_with_home(home_dir),
        psp_savedata_dir_with_home(home_dir),
        psp_states_dir_with_home(home_dir),
        psp_textures_dir_with_home(home_dir),
    ] {
        std::fs::create_dir_all(&dir)?;
    }
    Ok(())
}

fn ensure_not_symlink(path: &Path) -> CoreResult<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接目标：{}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn atomic_write_file_no_backup(target: &Path, bytes: &[u8], executable: bool) -> CoreResult<()> {
    ensure_not_symlink(target)?;
    let parent = target.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的目标文件路径：{}", target.display()))
    })?;
    std::fs::create_dir_all(parent)?;

    let leaf = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("runtime.tmp");
    let tmp_path = parent.join(format!(".{}.{}.tmp", leaf, uuid::Uuid::new_v4()));

    let write_res = (|| -> CoreResult<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(bytes)?;
        f.flush()?;
        drop(f);

        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o755))?;
        }
        #[cfg(not(unix))]
        let _ = executable;

        std::fs::rename(&tmp_path, target)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
}

/// Atomically write the static `launch-ppsspp.sh` wrapper (`0755`, strict LF, symlink-safe).
pub fn write_ppsspp_wrapper_script(runtime_dir: &Path) -> CoreResult<PathBuf> {
    let wrapper_path = runtime_dir.join("launch-ppsspp.sh");
    atomic_write_file_no_backup(&wrapper_path, PPSSPP_WRAPPER_SCRIPT.as_bytes(), true)?;
    Ok(wrapper_path)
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

// ==================== Mirror HTTPS-443 Validation, SHA-256 & ELF64 Checks ====================

/// Strict HTTPS-443 host allowlist validation for LinDeck's GitCode / GitHub emulator runtime mirror.
pub fn validate_emulator_mirror_url(url: &str, source: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "模拟器镜像链接包含非法空白或控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "模拟器镜像链接必须使用 HTTPS-443：{}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(
            "模拟器镜像链接域名或凭证格式非法".into(),
        ));
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝非 443 端口的模拟器镜像链接：{}",
                port
            )));
        }
        h.to_ascii_lowercase()
    } else {
        authority.to_ascii_lowercase()
    };

    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.starts_with('-')
        || host.ends_with('-')
        || host.contains("..")
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(CoreError::SecurityViolation(format!(
            "模拟器镜像域名格式非法：{}",
            host
        )));
    }

    let allowed = match source.trim().to_ascii_lowercase().as_str() {
        "gitcode" => {
            host == "gitcode.com"
                || host == "api.gitcode.com"
                || host == "raw.gitcode.com"
                || host.ends_with(".gitcode.com")
                || host == "gitcode.net"
                || host.ends_with(".gitcode.net")
                || host.ends_with(".myhuaweicloud.com")
                || host.ends_with(".huaweicloud.com")
                || host.ends_with(".aliyuncs.com")
        }
        "github" => {
            host == "github.com"
                || host == "api.github.com"
                || host == "objects.githubusercontent.com"
                || host == "release-assets.githubusercontent.com"
                || host == "github-releases.githubusercontent.com"
                || host.ends_with(".githubusercontent.com")
        }
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的模拟器镜像源：{}",
                other
            )));
        }
    };

    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "域名 '{}' 不在 {} 源 HTTPS-443 白名单内",
            host, source
        )));
    }

    Ok(host)
}

/// Resolve an absolute `https://` or origin-relative `/...` HTTP `Location` header safely.
pub fn resolve_emulator_redirect_url(current_url: &str, location: &str) -> CoreResult<String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err(CoreError::CommandFailed(
            "HTTP 重定向响应缺少 Location 目标地址".into(),
        ));
    }
    if loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        let rest = current_url.trim().strip_prefix("https://").ok_or_else(|| {
            CoreError::SecurityViolation(format!("源镜像链接必须使用 HTTPS：{}", current_url))
        })?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
            return Err(CoreError::SecurityViolation(
                "无法安全解析镜像源主机名以拼接相对重定向路径".into(),
            ));
        }
        return Ok(format!("https://{}{}", authority, loc));
    }
    Err(CoreError::SecurityViolation(format!(
        "拒绝非 HTTPS 或非法重定向目标：{}",
        loc
    )))
}

fn validate_sha256_hex_format(expected_hex: &str) -> CoreResult<String> {
    let norm = expected_hex.trim().to_ascii_lowercase();
    if norm.len() != 64 || !norm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidInput(format!(
            "无效的 SHA-256 校验值格式（需 64 位十六进制）：{}",
            expected_hex
        )));
    }
    Ok(norm)
}

/// Compute lowercase hex SHA-256 of a regular non-symlink file and compare in constant time.
pub fn verify_emulator_file_sha256_ct(path: &Path, expected_hex: &str) -> CoreResult<String> {
    let expected_norm = validate_sha256_hex_format(expected_hex)?;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝校验符号链接或非普通文件：{}",
            path.display()
        )));
    }
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual_hex = format!("{:x}", hasher.finalize());
    if !bool::from(actual_hex.as_bytes().ct_eq(expected_norm.as_bytes())) {
        return Err(CoreError::SecurityViolation(format!(
            "文件 {} SHA-256 校验失败（实际 {}，预期 {}）",
            path.display(),
            &actual_hex[..16],
            &expected_norm[..16]
        )));
    }
    Ok(actual_hex)
}

/// Verify an assembled AppImage is a regular non-symlink ELF64 little-endian x86_64 binary
/// within plausible byte size bounds.
pub fn verify_elf64_x86_64_binary(path: &Path, min_bytes: u64, max_bytes: u64) -> CoreResult<u64> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝校验符号链接或非普通二进制文件：{}",
            path.display()
        )));
    }
    let size = meta.len();
    if size < min_bytes || size > max_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "二进制文件体积异常（{} 字节，允许范围 {}..={} 字节）",
            size, min_bytes, max_bytes
        )));
    }

    let mut f = std::fs::File::open(path)?;
    let mut hdr = [0u8; 20];
    f.read_exact(&mut hdr).map_err(|_| {
        CoreError::SecurityViolation("二进制文件头部截断，无法验证 ELF64 头".into())
    })?;

    if hdr[0..4] != [0x7F, b'E', b'L', b'F'] {
        return Err(CoreError::SecurityViolation(
            "下载文件不是有效的 Linux ELF 可执行文件（缺少 \\x7fELF 魔数）".into(),
        ));
    }
    if hdr[4] != 2 {
        return Err(CoreError::SecurityViolation(format!(
            "仅接受 64 位 ELF64 可执行文件（检测到 class={}）",
            hdr[4]
        )));
    }
    if hdr[5] != 1 {
        return Err(CoreError::SecurityViolation(format!(
            "仅接受小端序 ELF 可执行文件（检测到 data={}）",
            hdr[5]
        )));
    }
    let e_machine = u16::from_le_bytes([hdr[18], hdr[19]]);
    if e_machine != 62 {
        return Err(CoreError::SecurityViolation(format!(
            "仅接受 x86_64 架构 AppImage（e_machine=0x{:02X}，预期 0x3E）",
            e_machine
        )));
    }

    Ok(size)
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

fn compute_file_sha256_hex(path: &Path) -> CoreResult<String> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝校验符号链接或非普通文件：{}",
            path.display()
        )));
    }
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn cached_runtime_file_sha256(path: &Path, meta: &std::fs::Metadata) -> CoreResult<String> {
    let key = canonical_or_self(path);
    let (len, mtime_nanos, ino) = file_cache_fingerprint(meta);
    {
        let cache = runtime_sha256_cache().lock();
        if let Some((c_len, c_mtime, c_ino, hex)) = cache.get(&key) {
            if *c_len == len && *c_mtime == mtime_nanos && *c_ino == ino {
                return Ok(hex.clone());
            }
        }
    }
    let hex = compute_file_sha256_hex(path)?;
    {
        let mut cache = runtime_sha256_cache().lock();
        cache.insert(key, (len, mtime_nanos, ino, hex.clone()));
    }
    Ok(hex)
}

/// Strictly inspect the PPSSPP runtime directory health:
/// - `"not_installed"`: `PPSSPP.AppImage` does not exist
/// - `"corrupted"`: symlink/non-file, size out of bounds, invalid ELF64 x86_64 header, or `runtime-meta.json` SHA-256 mismatch
/// - `"missing_exec_perm"`: valid binary missing Unix `+x` permission
/// - `"missing_wrapper"`: `launch-ppsspp.sh` missing, symlink, or missing Unix `+x`
/// - `"ready"`: binary + metadata SHA-256 + executable bits + wrapper all verified
pub fn check_psp_runtime_health(
    runtime_dir: &Path,
) -> (String, Option<String>, Option<EmulatorRuntimeMeta>) {
    let appimage_path = runtime_dir.join("PPSSPP.AppImage");
    let wrapper_path = runtime_dir.join("launch-ppsspp.sh");
    let meta_path = runtime_dir.join("runtime-meta.json");

    let meta_exists = std::fs::symlink_metadata(&meta_path).is_ok();
    let parsed_meta: Option<EmulatorRuntimeMeta> = if meta_exists {
        std::fs::symlink_metadata(&meta_path)
            .ok()
            .filter(|m| !m.file_type().is_symlink() && m.is_file())
            .and_then(|_| std::fs::read_to_string(&meta_path).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
    } else {
        None
    };

    let appimage_meta = match std::fs::symlink_metadata(&appimage_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return ("not_installed".into(), None, None);
        }
        Err(e) => {
            return (
                "corrupted".into(),
                Some(format!("无法读取 PPSSPP.AppImage 状态：{}", e)),
                parsed_meta,
            );
        }
    };

    if appimage_meta.file_type().is_symlink() || !appimage_meta.is_file() {
        return (
            "corrupted".into(),
            Some("PPSSPP.AppImage 为符号链接或非普通文件，请重新安装 PPSSPP".into()),
            parsed_meta,
        );
    }

    if let Err(e) = verify_elf64_x86_64_binary(
        &appimage_path,
        MIN_PPSSPP_APPIMAGE_BYTES,
        MAX_PPSSPP_APPIMAGE_BYTES,
    ) {
        return (
            "corrupted".into(),
            Some(format!("PPSSPP.AppImage 校验异常：{}", e)),
            parsed_meta,
        );
    }

    if meta_exists {
        let Some(ref rt_meta) = parsed_meta else {
            return (
                "corrupted".into(),
                Some("runtime-meta.json 损坏或为非法符号链接，请重新安装 PPSSPP".into()),
                None,
            );
        };
        if !rt_meta.sha256.trim().is_empty() {
            let expected_sha = match validate_sha256_hex_format(&rt_meta.sha256) {
                Ok(v) => v,
                Err(e) => {
                    return (
                        "corrupted".into(),
                        Some(format!("runtime-meta.json 中的 SHA-256 格式异常：{}", e)),
                        parsed_meta,
                    );
                }
            };
            match cached_runtime_file_sha256(&appimage_path, &appimage_meta) {
                Ok(actual_sha) => {
                    if !bool::from(actual_sha.as_bytes().ct_eq(expected_sha.as_bytes())) {
                        return (
                            "corrupted".into(),
                            Some(format!(
                                "PPSSPP.AppImage SHA-256 与安装记录不符（实际 {}…，预期 {}…），请重新安装",
                                &actual_sha[..16],
                                &expected_sha[..16]
                            )),
                            parsed_meta,
                        );
                    }
                }
                Err(e) => {
                    return (
                        "corrupted".into(),
                        Some(format!("校验 PPSSPP.AppImage SHA-256 失败：{}", e)),
                        parsed_meta,
                    );
                }
            }
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (appimage_meta.permissions().mode() & 0o100) == 0 {
            return (
                "missing_exec_perm".into(),
                Some("PPSSPP.AppImage 缺少所有者可执行权限 (u+x)，点击「修复运行权限」即可一键恢复".into()),
                parsed_meta,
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
            Some("PPSSPP 便携启动脚本 launch-ppsspp.sh 缺失或缺少可执行权限，点击「修复运行权限」可自动重建".into()),
            parsed_meta,
        );
    }

    ("ready".into(), None, parsed_meta)
}

/// Core testable implementation of `repair_psp_runtime_permissions` targeting an explicit data dir.
pub fn repair_psp_runtime_permissions_with_data(data_dir: &Path) -> CoreResult<String> {
    let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
    let appimage_path = runtime_dir.join("PPSSPP.AppImage");

    let (health, detail, _meta) = check_psp_runtime_health(&runtime_dir);
    match health.as_str() {
        "not_installed" => {
            return Err(CoreError::NotFound(
                "尚未安装 PPSSPP.AppImage，无法修复权限，请先点击「一键安装 PPSSPP」".into(),
            ));
        }
        "corrupted" => {
            return Err(CoreError::SecurityViolation(format!(
                "PPSSPP 运行时文件已损坏，仅修复权限无法恢复，请点击「重新安装 PPSSPP」（{}）",
                detail.unwrap_or_else(|| "二进制或 SHA-256 校验未通过".into())
            )));
        }
        _ => {}
    }

    ensure_not_symlink(&appimage_path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&appimage_path, std::fs::Permissions::from_mode(0o755))?;
    }
    write_ppsspp_wrapper_script(&runtime_dir)?;
    invalidate_runtime_sha256_cache(&appimage_path);

    let (after_health, after_detail, _) = check_psp_runtime_health(&runtime_dir);
    if after_health != "ready" {
        return Err(CoreError::CommandFailed(format!(
            "修复后 PPSSPP 运行时状态仍为 {}（{}），建议重新安装 PPSSPP",
            after_health,
            after_detail.unwrap_or_else(|| "未知原因".into())
        )));
    }

    Ok("已修复 PPSSPP.AppImage 可执行权限 (0755) 并原子重建便携启动脚本 launch-ppsspp.sh".into())
}

/// Repair executable permissions (`0755`) on a verified non-symlink `PPSSPP.AppImage`
/// and atomically rewrite `launch-ppsspp.sh`. Rejects missing or corrupted binaries.
pub fn repair_psp_runtime_permissions() -> CoreResult<String> {
    let data_dir = resolve_data_dir();
    repair_psp_runtime_permissions_with_data(&data_dir)
}

/// Parse and structurally validate `emulator-runtimes.json` (schema v1) and select the `psp`/`ppsspp` entry.
pub fn parse_and_validate_psp_manifest(json_text: &str) -> CoreResult<EmulatorRuntimeEntry> {
    let manifest: EmulatorRuntimeManifest = serde_json::from_str(json_text)
        .map_err(|e| CoreError::InvalidInput(format!("解析模拟器镜像清单 JSON 失败：{}", e)))?;
    if manifest.schema_version != 1 {
        return Err(CoreError::InvalidInput(format!(
            "不支持的模拟器镜像清单版本 schema_version={}（预期 1）",
            manifest.schema_version
        )));
    }
    let entry = manifest
        .runtimes
        .into_iter()
        .find(|r| {
            r.emulator_id.eq_ignore_ascii_case("psp") && r.runtime_id.eq_ignore_ascii_case("ppsspp")
        })
        .ok_or_else(|| {
            CoreError::NotFound("模拟器镜像清单中未找到 psp / ppsspp 运行时条目".into())
        })?;

    if entry.version.trim().is_empty() {
        return Err(CoreError::InvalidInput("PPSSPP 清单缺少版本号".into()));
    }
    validate_sha256_hex_format(&entry.sha256)?;
    if entry.size_bytes < MIN_PPSSPP_APPIMAGE_BYTES || entry.size_bytes > MAX_PPSSPP_APPIMAGE_BYTES
    {
        return Err(CoreError::SecurityViolation(format!(
            "PPSSPP 清单声明大小 {} 字节超出安全范围（{}..={}）",
            entry.size_bytes, MIN_PPSSPP_APPIMAGE_BYTES, MAX_PPSSPP_APPIMAGE_BYTES
        )));
    }
    if entry.parts.is_empty() {
        return Err(CoreError::InvalidInput("PPSSPP 镜像清单分片列表为空".into()));
    }

    let mut sum_bytes: u64 = 0;
    for part in &entry.parts {
        validate_single_entry_name(&part.name)?;
        validate_sha256_hex_format(&part.sha256)?;
        if part.size_bytes == 0 {
            return Err(CoreError::InvalidInput(format!(
                "分片 {} 声明大小为 0",
                part.name
            )));
        }
        if part.gitcode_url.trim().is_empty() && part.github_url.trim().is_empty() {
            return Err(CoreError::InvalidInput(format!(
                "分片 {} 缺少镜像下载地址",
                part.name
            )));
        }
        if !part.gitcode_url.trim().is_empty() {
            validate_emulator_mirror_url(&part.gitcode_url, "gitcode")?;
        }
        if !part.github_url.trim().is_empty() {
            validate_emulator_mirror_url(&part.github_url, "github")?;
        }
        sum_bytes = sum_bytes.checked_add(part.size_bytes).ok_or_else(|| {
            CoreError::SecurityViolation("分片总大小整数溢出".into())
        })?;
    }
    if sum_bytes != entry.size_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "PPSSPP 分片总大小（{}）与完整文件声明大小（{}）不一致",
            sum_bytes, entry.size_bytes
        )));
    }

    Ok(entry)
}

/// Stream-concatenate verified part files into `dest_tmp`, verifying each part's SHA-256 and the
/// assembled whole-file SHA-256 in constant time with O(1) RAM (256 KiB buffer).
pub fn assemble_verified_parts(
    parts: &[(PathBuf, String)],
    dest_tmp: &Path,
    expected_full_sha256: &str,
) -> CoreResult<u64> {
    if parts.is_empty() {
        return Err(CoreError::InvalidInput("分片列表为空，无法拼装 AppImage".into()));
    }
    let expected_norm = validate_sha256_hex_format(expected_full_sha256)?;
    ensure_not_symlink(dest_tmp)?;
    if let Some(parent) = dest_tmp.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest_tmp)?;
    let mut full_hasher = Sha256::new();
    let mut total_written: u64 = 0;
    let mut buf = vec![0u8; 256 * 1024];

    let stream_res = (|| -> CoreResult<()> {
        for (part_path, part_sha) in parts {
            verify_emulator_file_sha256_ct(part_path, part_sha)?;
            let mut src = std::fs::File::open(part_path)?;
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                full_hasher.update(&buf[..n]);
                total_written = total_written.saturating_add(n as u64);
            }
        }
        out.flush()?;
        Ok(())
    })();

    drop(out);
    if let Err(e) = stream_res {
        let _ = std::fs::remove_file(dest_tmp);
        return Err(e);
    }

    let actual_full = format!("{:x}", full_hasher.finalize());
    if !bool::from(actual_full.as_bytes().ct_eq(expected_norm.as_bytes())) {
        let _ = std::fs::remove_file(dest_tmp);
        return Err(CoreError::SecurityViolation(format!(
            "拼装后的 PPSSPP AppImage SHA-256 校验失败（实际 {}，预期 {}）",
            &actual_full[..16],
            &expected_norm[..16]
        )));
    }

    Ok(total_written)
}

#[cfg(target_os = "linux")]
fn resolve_emulator_mirror_redirect_chain(initial_url: &str, source: &str) -> CoreResult<String> {
    let mut current = initial_url.trim().to_string();
    for _ in 0..=5 {
        validate_emulator_mirror_url(&current, source)?;
        let mut cmd = host_command("curl");
        if source == "gitcode" {
            cmd.args(["--noproxy", "*"]);
        }
        // Use `GET -r 0-0` instead of `HEAD` (`-I`): GitCode's ELB answers HEAD with synthetic 200 OK
        // without Location, while GET returns the real 302 -> signed CDN URL (0 bytes transferred).
        let out = cmd
            .args([
                "-sS",
                "-r",
                "0-0",
                "-D",
                "-",
                "-o",
                "/dev/null",
                "--max-redirs",
                "0",
                "--proto",
                "=https",
                "--tlsv1.2",
                "--http1.1",
                "--connect-timeout",
                "15",
                "--max-time",
                "25",
                "-A",
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
                &current,
            ])
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("解析镜像跳转失败：{}", e)))?;

        let stderr_str = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        if !out.status.success() {
            return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
                format!("探测 {} 镜像跳转失败（{}）", source, out.status)
            } else {
                format!("探测 {} 镜像跳转失败：{}", source, stderr_str)
            }));
        }

        let headers = String::from_utf8_lossy(&out.stdout);
        let (status, location) = parse_http_redirect_header(&headers);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(raw_loc) = location else {
                return Err(CoreError::CommandFailed(format!(
                    "{} 返回 HTTP {} 但缺少 Location 跳转头",
                    source, status
                )));
            };
            let next_url = resolve_emulator_redirect_url(&current, &raw_loc)?;
            validate_emulator_mirror_url(&next_url, source)?;
            current = next_url;
            continue;
        }
        if matches!(status, 200 | 206) {
            return Ok(current);
        }
        return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
            format!("{} 镜像返回异常 HTTP 状态码 {}", source, status)
        } else {
            format!("{} 镜像返回异常 HTTP {}（{}）", source, status, stderr_str)
        }));
    }
    Err(CoreError::SecurityViolation(format!(
        "{} 镜像 HTTPS 重定向跳数超过上限（5 跳）",
        source
    )))
}

#[cfg(target_os = "linux")]
fn fetch_psp_runtime_manifest() -> CoreResult<(EmulatorRuntimeEntry, String)> {
    let sources = [
        (
            "gitcode",
            format!(
                "https://gitcode.com/{}/releases/download/{}/{}",
                EMULATOR_MIRROR_GITCODE_REPO, EMULATOR_RUNTIMES_TAG, EMULATOR_RUNTIMES_MANIFEST_FILE
            ),
        ),
        (
            "github",
            format!(
                "https://github.com/{}/releases/download/{}/{}",
                EMULATOR_MIRROR_GITHUB_REPO, EMULATOR_RUNTIMES_TAG, EMULATOR_RUNTIMES_MANIFEST_FILE
            ),
        ),
    ];

    let mut errors: Vec<String> = Vec::new();
    for (source, url) in &sources {
        let final_url = match resolve_emulator_mirror_redirect_chain(url, source) {
            Ok(u) => u,
            Err(e) => {
                errors.push(format!("{}: {}", source, e));
                continue;
            }
        };
        let mut cmd = host_command("curl");
        if *source == "gitcode" {
            cmd.args(["--noproxy", "*"]);
        }
        let out = cmd
            .args([
                "--silent",
                "--show-error",
                "--max-redirs",
                "0",
                "--max-filesize",
                MAX_MANIFEST_DOWNLOAD_BYTES,
                "--proto",
                "=https",
                "--tlsv1.2",
                "--http1.1",
                "--connect-timeout",
                "15",
                "--max-time",
                "30",
                "-w",
                "\n%{http_code}",
                "-A",
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
                &final_url,
            ])
            .output();
        match out {
            Ok(o) if o.status.success() => {
                let raw_stdout = String::from_utf8_lossy(&o.stdout);
                let (body, http_code) = split_curl_body_and_http_code(&raw_stdout);
                if http_code != Some(200) {
                    errors.push(format!(
                        "{}: 预期 HTTP 200，实际返回 HTTP {}",
                        source,
                        http_code
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "未知".into())
                    ));
                    continue;
                }
                match parse_and_validate_psp_manifest(body) {
                    Ok(entry) => return Ok((entry, (*source).to_string())),
                    Err(e) => errors.push(format!("{}: {}", source, e)),
                }
            }
            Ok(o) => errors.push(format!(
                "{}: curl 请求失败 ({})",
                source,
                concise_curl_stderr(&String::from_utf8_lossy(&o.stderr))
            )),
            Err(e) => errors.push(format!("{}: 调用 curl 失败 ({})", source, e)),
        }
    }

    Err(CoreError::CommandFailed(format!(
        "无法从 GitCode 或 GitHub 获取 PPSSPP 模拟器镜像清单（{}）",
        errors.join("；")
    )))
}

/// Download, constant-time SHA-256 & ELF64 x86_64 verify, and atomically install the official
/// open-source PPSSPP AppImage via LinDeck's GitCode-first (GitHub fallback) mirror.
///
/// Automatically writes `launch-ppsspp.sh` (`DISABLE_AUTO_UPDATES=1` + `--memstick`) and applies
/// the Steam Deck Golden Preset on first install when `ppsspp.ini` does not yet exist.
pub fn install_psp_runtime() -> CoreResult<InstallEmulatorRuntimeResult> {
    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        use std::time::Duration;

        {
            let mut p = install_progress_lock().lock();
            if p.active {
                return Err(CoreError::InvalidInput(
                    "已有 PPSSPP 模拟器安装任务正在进行中，请等待完成".into(),
                ));
            }
            *p = EmulatorInstallProgress {
                active: true,
                emulator_id: "psp".into(),
                stage: "fetching_manifest".into(),
                source_label: "GitCode 国内镜像".into(),
                current_part: 0,
                total_parts: 0,
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 2.0,
                message: "正在直连国内镜像获取最新开源 PPSSPP 运行时清单…".into(),
            };
        }

        let mut active_guard = InstallProgressActiveGuard::new();

        let finish_err = |err: CoreError| -> CoreError {
            let mut p = install_progress_lock().lock();
            p.active = false;
            p.stage = "error".into();
            p.message = err.to_string();
            err
        };

        let home = resolve_home_dir();
        let runtime_dir = ppsspp_runtime_dir();
        let cache_dir = runtime_dir.join("cache");
        std::fs::create_dir_all(&cache_dir).map_err(|e| finish_err(e.into()))?;
        ensure_psp_user_dirs_with_home(&home).map_err(&finish_err)?;

        let (entry, primary_source) = fetch_psp_runtime_manifest().map_err(&finish_err)?;
        let part_count = entry.parts.len();
        let total_bytes = entry.size_bytes.max(1);
        let initial_label = if primary_source == "gitcode" {
            "GitCode 国内镜像"
        } else {
            "GitHub 官方镜像"
        };

        {
            let mut p = install_progress_lock().lock();
            p.stage = "downloading".into();
            p.source_label = initial_label.into();
            p.total_parts = part_count;
            p.total_bytes = total_bytes;
            p.percent = 4.0;
            p.message = format!(
                "已连接{}，准备下载 PPSSPP {}（共 {} 个文件，支持断点续传）…",
                initial_label, entry.version, part_count
            );
        }

        let mut completed_bytes: u64 = 0;
        let mut verified_parts: Vec<(PathBuf, String)> = Vec::with_capacity(part_count);
        let mut used_source_final = primary_source.clone();

        for (idx, part) in entry.parts.iter().enumerate() {
            let safe_part_name = validate_single_entry_name(&part.name).map_err(&finish_err)?;
            let part_path = cache_dir.join(&safe_part_name);
            ensure_not_symlink(&part_path).map_err(&finish_err)?;

            // Fast resume: reuse cached part if it already passes constant-time SHA-256.
            if part_path.is_file()
                && verify_emulator_file_sha256_ct(&part_path, &part.sha256).is_ok()
            {
                completed_bytes = completed_bytes.saturating_add(part.size_bytes);
                verified_parts.push((part_path, part.sha256.clone()));
                let mut p = install_progress_lock().lock();
                p.current_part = idx + 1;
                p.downloaded_bytes = completed_bytes.min(total_bytes);
                p.percent = ((completed_bytes as f64 / total_bytes as f64) * 86.0).min(86.0);
                p.message = format!("已复用本地校验通过的文件 {}/{}…", idx + 1, part_count);
                continue;
            }

            // Discard full-size or oversized corrupt partial file before resuming (avoids HTTP 416).
            if let Ok(m) = std::fs::symlink_metadata(&part_path) {
                if m.file_type().is_symlink() {
                    return Err(finish_err(CoreError::SecurityViolation(format!(
                        "拒绝写入符号链接缓存分片：{}",
                        part_path.display()
                    ))));
                }
                if m.len() >= part.size_bytes {
                    let _ = std::fs::remove_file(&part_path);
                }
            }

            let max_part_filesize = part.size_bytes.saturating_add(1024 * 1024).to_string();

            let candidate_sources: Vec<(&str, &str)> = if primary_source == "gitcode" {
                vec![
                    ("gitcode", part.gitcode_url.as_str()),
                    ("github", part.github_url.as_str()),
                ]
            } else {
                vec![
                    ("github", part.github_url.as_str()),
                    ("gitcode", part.gitcode_url.as_str()),
                ]
            };

            let mut part_ok = false;
            let mut last_part_err = String::new();

            for (src_kind, raw_url) in candidate_sources {
                if raw_url.trim().is_empty() {
                    continue;
                }
                let final_url = match resolve_emulator_mirror_redirect_chain(raw_url, src_kind) {
                    Ok(u) => u,
                    Err(e) => {
                        last_part_err = e.to_string();
                        continue;
                    }
                };

                let src_label = if src_kind == "gitcode" {
                    "GitCode 国内镜像"
                } else {
                    "GitHub 官方镜像"
                };

                {
                    let mut p = install_progress_lock().lock();
                    p.current_part = idx + 1;
                    p.source_label = src_label.into();
                    p.message = format!(
                        "正在从{}下载 PPSSPP {}（{}/{}）…",
                        src_label,
                        entry.version,
                        idx + 1,
                        part_count
                    );
                }

                ensure_not_symlink(&part_path).map_err(&finish_err)?;
                let mut cmd = host_command("curl");
                if src_kind == "gitcode" {
                    cmd.args(["--noproxy", "*"]);
                }
                let mut child = match cmd
                    .args([
                        "--fail",
                        "--silent",
                        "--show-error",
                        "--max-redirs",
                        "0",
                        "--max-filesize",
                        max_part_filesize.as_str(),
                        "--proto",
                        "=https",
                        "--tlsv1.2",
                        "--http1.1",
                        "--continue-at",
                        "-",
                        "--connect-timeout",
                        "20",
                        "--speed-time",
                        "35",
                        "--speed-limit",
                        "1024",
                        "-A",
                        "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
                        "-o",
                    ])
                    .arg(&part_path)
                    .arg(&final_url)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                {
                    Ok(ch) => ch,
                    Err(e) => {
                        last_part_err = e.to_string();
                        continue;
                    }
                };

                let exit_status = loop {
                    match child.try_wait() {
                        Ok(Some(st)) => break Some(st),
                        Ok(None) => {
                            let cur_part =
                                std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                            let cur_total = completed_bytes.saturating_add(cur_part);
                            let pct =
                                ((cur_total as f64 / total_bytes as f64) * 86.0).clamp(4.0, 86.0);
                            {
                                let mut p = install_progress_lock().lock();
                                p.downloaded_bytes = cur_total.min(total_bytes);
                                p.percent = pct;
                            }
                            std::thread::sleep(Duration::from_millis(250));
                        }
                        Err(e) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            last_part_err = e.to_string();
                            break None;
                        }
                    }
                };

                let Some(st) = exit_status else {
                    continue;
                };
                if !st.success() {
                    let mut err_s = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut err_s);
                    }
                    last_part_err = concise_curl_stderr(&err_s);
                    if last_part_err.is_empty() {
                        last_part_err = format!("curl 退出状态 {}", st);
                    }
                    continue;
                }

                match verify_emulator_file_sha256_ct(&part_path, &part.sha256) {
                    Ok(_) => {
                        used_source_final = src_kind.to_string();
                        part_ok = true;
                        break;
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&part_path);
                        last_part_err = e.to_string();
                    }
                }
            }

            if !part_ok {
                return Err(finish_err(CoreError::CommandFailed(format!(
                    "下载或校验 PPSSPP 分片 {}/{} 失败（再次点击可断点续传）：{}",
                    idx + 1,
                    part_count,
                    last_part_err
                ))));
            }

            completed_bytes = completed_bytes.saturating_add(part.size_bytes);
            verified_parts.push((part_path, part.sha256.clone()));
        }

        // Stage: verify assembled whole-file SHA-256 + ELF64 x86_64 header
        {
            let mut p = install_progress_lock().lock();
            p.stage = "verifying".into();
            p.downloaded_bytes = total_bytes;
            p.percent = 90.0;
            p.message = "下载完成，正在执行全量 SHA-256 与 ELF64 x86_64 二进制校验…".into();
        }

        let tmp_appimage =
            runtime_dir.join(format!(".PPSSPP.AppImage.{}.tmp", uuid::Uuid::new_v4()));
        let assembled_bytes =
            assemble_verified_parts(&verified_parts, &tmp_appimage, &entry.sha256)
                .map_err(&finish_err)?;

        if assembled_bytes != entry.size_bytes {
            let _ = std::fs::remove_file(&tmp_appimage);
            return Err(finish_err(CoreError::SecurityViolation(format!(
                "拼装后 PPSSPP 文件大小不匹配（实际 {}，预期 {}）",
                assembled_bytes, entry.size_bytes
            ))));
        }

        let verified_size = match verify_elf64_x86_64_binary(
            &tmp_appimage,
            MIN_PPSSPP_APPIMAGE_BYTES,
            MAX_PPSSPP_APPIMAGE_BYTES,
        ) {
            Ok(sz) => sz,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_appimage);
                return Err(finish_err(e));
            }
        };

        // Stage: atomic install (`chmod 0755`, rename, metadata, wrapper, initial golden preset)
        {
            let mut p = install_progress_lock().lock();
            p.stage = "installing".into();
            p.percent = 95.0;
            p.message = format!("校验通过！正在部署 PPSSPP {} 与便携启动脚本…", entry.version);
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Err(e) =
                std::fs::set_permissions(&tmp_appimage, std::fs::Permissions::from_mode(0o755))
            {
                let _ = std::fs::remove_file(&tmp_appimage);
                return Err(finish_err(e.into()));
            }
        }

        let final_appimage = runtime_dir.join("PPSSPP.AppImage");
        if let Err(e) = ensure_not_symlink(&final_appimage) {
            let _ = std::fs::remove_file(&tmp_appimage);
            return Err(finish_err(e));
        }

        // Best-effort automatic save backup before overwriting an existing PPSSPP installation.
        let mut upgrade_backup_note = String::new();
        if final_appimage.exists() && has_any_psp_save_files(&home) {
            match backup_psp_saves_with_prefix(&home, "all", None, "auto-pre-upgrade", &[]) {
                Ok(b) => {
                    upgrade_backup_note = format!("，升级前已自动备份存档至 {}", b.file_name);
                }
                Err(e) => {
                    upgrade_backup_note = format!("（升级前自动备份存档跳过：{}）", e);
                }
            }
        }

        if let Err(e) = std::fs::rename(&tmp_appimage, &final_appimage) {
            let _ = std::fs::remove_file(&tmp_appimage);
            return Err(finish_err(e.into()));
        }
        invalidate_runtime_sha256_cache(&final_appimage);

        let wrapper_path = write_ppsspp_wrapper_script(&runtime_dir).map_err(&finish_err)?;

        let meta = EmulatorRuntimeMeta {
            emulator_id: "psp".into(),
            runtime_id: "ppsspp".into(),
            version: entry.version.clone(),
            source: used_source_final.clone(),
            asset_name: entry.asset_name.clone(),
            sha256: entry.sha256.to_ascii_lowercase(),
            size_bytes: verified_size,
            upstream_repo: entry.upstream_repo.clone(),
            license: entry.license.clone(),
            installed_at: Utc::now().to_rfc3339(),
        };
        let meta_bytes = serde_json::to_vec_pretty(&meta).map_err(|e| finish_err(e.into()))?;
        atomic_write_file_no_backup(&runtime_dir.join("runtime-meta.json"), &meta_bytes, false)
            .map_err(&finish_err)?;

        // Clean temporary chunk cache after verified install succeeds.
        let _ = std::fs::remove_dir_all(&cache_dir);

        // Auto-apply Steam Deck Golden Preset on first install if `ppsspp.ini` does not yet exist!
        let ppsspp_ini_path = psp_system_dir_with_home(&home).join("ppsspp.ini");
        let preset_note = if !ppsspp_ini_path.exists() {
            match apply_psp_golden_preset_with_home(&home, ApplyPspPresetRequest::default()) {
                Ok(_) => "，并已自动写入 Steam Deck 4× Vulkan 中文黄金预设",
                Err(_) => "",
            }
        } else {
            ""
        };

        let final_label = if used_source_final == "gitcode" {
            "GitCode 国内镜像"
        } else {
            "GitHub 官方镜像"
        };
        let done_msg = format!(
            "已通过{}安装开源 PPSSPP {}（SHA-256 与 ELF64 校验通过）{}{}",
            final_label, entry.version, upgrade_backup_note, preset_note
        );

        {
            let mut p = install_progress_lock().lock();
            p.active = false;
            p.stage = "done".into();
            p.source_label = final_label.into();
            p.current_part = part_count;
            p.total_parts = part_count;
            p.downloaded_bytes = verified_size;
            p.total_bytes = verified_size;
            p.percent = 100.0;
            p.message = done_msg.clone();
        }
        active_guard.mark_finished();

        Ok(InstallEmulatorRuntimeResult {
            emulator_id: "psp".into(),
            version: entry.version,
            source: used_source_final,
            appimage_path: final_appimage.to_string_lossy().into_owned(),
            wrapper_path: wrapper_path.to_string_lossy().into_owned(),
            sha256: entry.sha256.to_ascii_lowercase(),
            size_bytes: verified_size,
            message: done_msg,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "一键下载安装 Linux PPSSPP 运行时仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Line-Preserving INI Patcher, BOM Normalization & Golden Preset ====================

fn strip_utf8_bom(s: &str) -> &str {
    s.strip_prefix('\u{FEFF}').unwrap_or(s)
}

fn parse_ini_section_header(line: &str) -> Option<&str> {
    let trimmed = strip_utf8_bom(line).trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if !inner.is_empty() {
            return Some(inner);
        }
    }
    None
}

fn parse_ini_kv_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = strip_utf8_bom(line).trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
        return None;
    }
    let (k, v) = trimmed.split_once('=')?;
    let key = k.trim();
    if key.is_empty() {
        return None;
    }
    Some((key, v.trim()))
}

struct IniSectionBlock {
    header_line: String,
    name_lower: String,
    lines: Vec<String>,
    had_trailing_blank: bool,
}

/// Idempotently patch `[Section]` key-value entries and optionally remove stale keys in an INI
/// document while stripping any leading UTF-8 BOM, auto-repairing/merging duplicate `[Section]`
/// blocks (case-insensitive, preferring first occurrence for untouched user keys), and preserving
/// comments, untouched sections, and untouched keys.
///
/// Output strictly uses UTF-8 without BOM and LF (`\n`) line endings.
pub fn patch_ini_sections_with_removals(
    existing: &str,
    patches: &[(&str, &[(&str, String)])],
    removals: &[(&str, &[&str])],
) -> String {
    let clean_existing = strip_utf8_bom(existing);
    let mut raw_lines: Vec<String> = clean_existing
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    // Drop single trailing empty split element caused by trailing '\n'
    if clean_existing.ends_with('\n') && raw_lines.last().is_some_and(|l| l.is_empty()) {
        raw_lines.pop();
    }

    let mut preamble: Vec<String> = Vec::new();
    let mut blocks: Vec<IniSectionBlock> = Vec::new();
    let mut block_index: HashMap<String, usize> = HashMap::new();
    let mut current_block: Option<usize> = None;

    for line in raw_lines {
        if let Some(sec_name) = parse_ini_section_header(&line) {
            let name_lower = sec_name.to_ascii_lowercase();
            if let Some(&idx) = block_index.get(&name_lower) {
                // Duplicate `[Section]` detected: merge lines into first occurrence cleanly.
                let blk = &mut blocks[idx];
                while blk.lines.last().is_some_and(|l| l.trim().is_empty()) {
                    blk.lines.pop();
                    blk.had_trailing_blank = true;
                }
                current_block = Some(idx);
            } else {
                let idx = blocks.len();
                blocks.push(IniSectionBlock {
                    header_line: format!("[{}]", sec_name),
                    name_lower: name_lower.clone(),
                    lines: Vec::new(),
                    had_trailing_blank: false,
                });
                block_index.insert(name_lower, idx);
                current_block = Some(idx);
            }
            continue;
        }

        match current_block {
            Some(idx) => blocks[idx].lines.push(line),
            None => preamble.push(line),
        }
    }

    let mut out: Vec<String> = Vec::with_capacity(preamble.len() + blocks.len() * 12 + 32);
    out.extend(preamble);

    let mut handled_sections: HashSet<String> = HashSet::new();
    let total_blocks = blocks.len();

    for (bi, block) in blocks.into_iter().enumerate() {
        let patch_entry = patches
            .iter()
            .find(|(p_sec, _)| p_sec.eq_ignore_ascii_case(&block.name_lower));
        let mut remove_keys: HashSet<String> = HashSet::new();
        for (r_sec, r_keys) in removals {
            if r_sec.eq_ignore_ascii_case(&block.name_lower) {
                for rk in *r_keys {
                    remove_keys.insert(rk.to_ascii_lowercase());
                }
            }
        }

        let header = if let Some((canon_sec, _)) = patch_entry {
            handled_sections.insert(block.name_lower.clone());
            format!("[{}]", canon_sec)
        } else {
            block.header_line
        };

        let mut sec_lines: Vec<String> = Vec::with_capacity(block.lines.len() + 16);
        let mut seen_keys: HashSet<String> = HashSet::new();

        for line in block.lines {
            if let Some((key, _)) = parse_ini_kv_line(&line) {
                let key_lower = key.to_ascii_lowercase();
                if remove_keys.contains(&key_lower) {
                    continue;
                }
                if let Some((_, kv_list)) = patch_entry {
                    if let Some((canon_key, new_val)) =
                        kv_list.iter().find(|(pk, _)| pk.eq_ignore_ascii_case(key))
                    {
                        if seen_keys.insert(key_lower) {
                            sec_lines.push(format!("{} = {}", canon_key, new_val));
                        }
                        continue;
                    }
                }
                // Untouched user key: preserve first occurrence verbatim, drop later duplicates.
                if seen_keys.insert(key_lower) {
                    sec_lines.push(line);
                }
                continue;
            }

            // Avoid stacked consecutive blank lines produced by merging duplicate sections.
            if line.trim().is_empty() && sec_lines.last().is_some_and(|l| l.trim().is_empty()) {
                continue;
            }
            sec_lines.push(line);
        }

        if let Some((_, kv_list)) = patch_entry {
            let missing: Vec<String> = kv_list
                .iter()
                .filter(|(k, _)| {
                    let kl = k.to_ascii_lowercase();
                    !seen_keys.contains(&kl) && !remove_keys.contains(&kl)
                })
                .map(|(k, v)| format!("{} = {}", k, v))
                .collect();
            if !missing.is_empty() {
                let mut insert_pos = sec_lines.len();
                while insert_pos > 0 && sec_lines[insert_pos - 1].trim().is_empty() {
                    insert_pos -= 1;
                }
                for (offset, mline) in missing.into_iter().enumerate() {
                    sec_lines.insert(insert_pos + offset, mline);
                }
            }
        }

        if bi + 1 < total_blocks
            && block.had_trailing_blank
            && !sec_lines.last().is_some_and(|l| l.trim().is_empty())
        {
            sec_lines.push(String::new());
        }

        out.push(header);
        out.extend(sec_lines);
    }

    // Trim any stray trailing blank lines left behind if a bottom duplicate section was merged upward.
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }

    // Append any sections from `patches` that did not exist in the original file.
    for (sec_name, kv_list) in patches {
        if handled_sections.contains(&sec_name.to_ascii_lowercase()) {
            continue;
        }
        if !out.is_empty() && !out.last().is_some_and(|l| l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push(format!("[{}]", sec_name));
        for (k, v) in *kv_list {
            out.push(format!("{} = {}", k, v));
        }
    }

    if out.is_empty() {
        String::new()
    } else {
        let mut rendered = out.join("\n");
        rendered.push('\n');
        rendered
    }
}

/// Idempotently patch `[Section]` key-value entries in an INI document while preserving
/// user comments, blank lines, untouched sections, and untouched keys, normalizing UTF-8 BOM
/// and auto-repairing duplicate `[Section]` blocks.
///
/// Output strictly uses UTF-8 without BOM and LF (`\n`) line endings.
pub fn patch_ini_sections(existing: &str, patches: &[(&str, &[(&str, String)])]) -> String {
    patch_ini_sections_with_removals(existing, patches, &[])
}

/// Parse an INI document into `section_lower -> (key_lower -> value)`, normalizing any leading
/// UTF-8 BOM (as written by PPSSPP v2.0) and case-insensitive section/key names.
pub fn parse_ini_sections(content: &str) -> HashMap<String, HashMap<String, String>> {
    let clean = strip_utf8_bom(content);
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_sec = String::new();
    for raw_line in clean.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(sec) = parse_ini_section_header(line) {
            current_sec = sec.to_ascii_lowercase();
            continue;
        }
        if let Some((k, v)) = parse_ini_kv_line(line) {
            sections
                .entry(current_sec.clone())
                .or_default()
                .insert(k.to_ascii_lowercase(), v.to_string());
        }
    }
    sections
}

fn parse_ini_bool(raw: Option<&String>) -> Option<bool> {
    let v = raw?.trim();
    if v.eq_ignore_ascii_case("true") || v == "1" {
        Some(true)
    } else if v.eq_ignore_ascii_case("false") || v == "0" {
        Some(false)
    } else {
        None
    }
}

fn normalize_backend_label(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        String::new()
    } else if lower.contains("opengl") || lower == "0" || lower.starts_with("0 ") {
        "opengl".into()
    } else if lower.contains("vulkan") || lower == "3" || lower.starts_with("3 ") {
        "vulkan".into()
    } else {
        lower
    }
}

/// Inspect `ppsspp.ini` & `controls.ini` inside `<memstick>/PSP/SYSTEM` to summarize preset health.
/// Handles PPSSPP v2.0 UTF-8 BOM-prefixed INI files transparently.
pub fn inspect_psp_preset_state(system_dir: &Path) -> PspPresetState {
    let config_path = system_dir.join("ppsspp.ini");
    let controls_path = system_dir.join("controls.ini");

    let config_text = std::fs::symlink_metadata(&config_path)
        .ok()
        .filter(|m| !m.file_type().is_symlink() && m.is_file())
        .and_then(|_| std::fs::read_to_string(&config_path).ok());
    let controls_text = std::fs::symlink_metadata(&controls_path)
        .ok()
        .filter(|m| !m.file_type().is_symlink() && m.is_file())
        .and_then(|_| std::fs::read_to_string(&controls_path).ok());

    let config_exists = config_text.is_some();
    let controls_exists = controls_text.is_some();

    let mut state = PspPresetState {
        config_exists,
        controls_exists,
        ..PspPresetState::default()
    };

    if let Some(ref cfg) = config_text {
        let map = parse_ini_sections(strip_utf8_bom(cfg));
        if let Some(gen) = map.get("general") {
            if let Some(lang) = gen.get("language") {
                state.language = lang.trim().to_string();
            }
        }
        if let Some(gfx) = map.get("graphics") {
            if let Some(be) = gfx.get("graphicsbackend") {
                state.graphics_backend = normalize_backend_label(be);
            }
            if let Some(res_str) = gfx.get("internalresolution") {
                if let Ok(res) = res_str.trim().parse::<u32>() {
                    state.internal_resolution = res;
                }
            }
            if let Some(skip) = parse_ini_bool(gfx.get("skipbuffereffects")) {
                state.skip_buffer_effects = skip;
            }
        }
    }

    if let Some(ref ctrl) = controls_text {
        let map = parse_ini_sections(strip_utf8_bom(ctrl));
        if let Some(cm) = map.get("controlmapping") {
            let l_ok = cm.get("l").is_some_and(|v| v.contains("10-193"));
            let r_ok = cm.get("r").is_some_and(|v| v.contains("10-192"));
            state.gamepad_l1_r1_fixed = l_ok && r_ok;

            let pause_ok = cm
                .get("pause")
                .is_some_and(|v| v.contains("10-4034") || v.contains("10-106:10-107"));
            state.pause_hotkey_configured = pause_ok;
        }
    }

    state.golden_preset_applied = state.config_exists
        && state.language.eq_ignore_ascii_case("zh_CN")
        && !state.skip_buffer_effects
        && matches!(state.internal_resolution, 1..=4)
        && state.gamepad_l1_r1_fixed
        && state.pause_hotkey_configured;

    state
}

/// Core testable implementation of `apply_psp_golden_preset` with explicit home directory.
pub fn apply_psp_golden_preset_with_home(
    home_dir: &Path,
    req: ApplyPspPresetRequest,
) -> CoreResult<ApplyPspPresetResult> {
    let internal_res = req.internal_resolution.unwrap_or(4);
    if !matches!(internal_res, 1..=4) {
        return Err(CoreError::InvalidInput(format!(
            "不支持的内部分辨率倍数：{}（允许值：1、2、3、4）",
            internal_res
        )));
    }

    let (backend_key, backend_ini_val) = match req.graphics_backend.as_deref().map(str::trim) {
        None | Some("") => ("vulkan", "3 (VULKAN)"),
        Some(s) if s.eq_ignore_ascii_case("vulkan") || s == "3" => ("vulkan", "3 (VULKAN)"),
        Some(s) if s.eq_ignore_ascii_case("opengl") || s == "0" => ("opengl", "0 (OPENGL)"),
        Some(other) => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的图形后端：{}（仅支持 vulkan / opengl）",
                other
            )));
        }
    };

    let apply_controls = req.apply_controls.unwrap_or(true);

    ensure_psp_user_dirs_with_home(home_dir)?;
    let roms_dir = psp_roms_dir_with_home(home_dir);
    let system_dir = psp_system_dir_with_home(home_dir);
    let config_path = system_dir.join("ppsspp.ini");
    let controls_path = system_dir.join("controls.ini");

    ensure_not_symlink(&config_path)?;
    let existing_cfg = if config_path.is_file() {
        std::fs::read_to_string(&config_path)?
    } else {
        String::new()
    };

    let existing_map = parse_ini_sections(&existing_cfg);

    // Preserve existing `ButtonPreference` (0 = O/B confirm, 1 = X/A confirm) when caller omits it.
    let button_pref_val = match req.button_confirm_cross {
        Some(true) => "1".to_string(),
        Some(false) => "0".to_string(),
        None => existing_map
            .get("systemparam")
            .and_then(|sp| sp.get("buttonpreference"))
            .map(|v| v.trim())
            .filter(|v| *v == "0" || *v == "1")
            .unwrap_or("1")
            .to_string(),
    };

    // Preserve an existing valid custom/microSD `CurrentDirectory` if present, otherwise use `roms_dir`.
    let current_dir_val = existing_map
        .get("general")
        .and_then(|g| g.get("currentdirectory"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && Path::new(s).is_dir())
        .map(String::from)
        .unwrap_or_else(|| roms_dir.to_string_lossy().into_owned());

    // Note: `VulkanDisableImplicitLayers` lives under `[General]` in `hrydgard/ppsspp@v2.0/Core/Config.cpp:533`.
    // We also explicitly strip any stale `[Graphics] VulkanDisableImplicitLayers` left by older LinDeck builds.
    let general_kv = vec![
        ("Language", "zh_CN".to_string()),
        ("CurrentDirectory", current_dir_val),
        ("DefaultTab", "1".to_string()),
        ("CheckForNewVersion", "False".to_string()),
        ("FirstRun", "False".to_string()),
        ("VulkanDisableImplicitLayers", "False".to_string()),
    ];
    let graphics_kv = vec![
        ("GraphicsBackend", backend_ini_val.to_string()),
        ("InternalResolution", internal_res.to_string()),
        ("FullScreen", "True".to_string()),
        ("SkipBufferEffects", "False".to_string()),
        ("AnisotropyLevel", "4".to_string()),
        ("TextureFiltering", "1".to_string()),
        ("TexScalingLevel", "1".to_string()),
        ("TexScalingType", "0".to_string()),
        ("VerticalSync", "True".to_string()),
        ("FrameSkip", "0".to_string()),
        ("AutoFrameSkip", "False".to_string()),
        ("DisplayCropTo16x9", "True".to_string()),
    ];
    let system_param_kv = vec![
        ("GameLanguage", "11".to_string()),
        ("ButtonPreference", button_pref_val),
    ];

    let patched_cfg = patch_ini_sections_with_removals(
        &existing_cfg,
        &[
            ("General", &general_kv),
            ("Graphics", &graphics_kv),
            ("SystemParam", &system_param_kv),
        ],
        &[("Graphics", &["VulkanDisableImplicitLayers"])],
    );
    atomic_write_with_backup(&config_path, patched_cfg.as_bytes())?;

    if apply_controls {
        ensure_not_symlink(&controls_path)?;
        let existing_ctrl = if controls_path.is_file() {
            std::fs::read_to_string(&controls_path)?
        } else {
            String::new()
        };
        let control_kv: Vec<(&str, String)> = PSP_STEAM_DECK_CONTROL_MAPPINGS
            .iter()
            .map(|(k, v)| (*k, (*v).to_string()))
            .collect();
        let patched_ctrl =
            patch_ini_sections(&existing_ctrl, &[("ControlMapping", &control_kv)]);
        atomic_write_with_backup(&controls_path, patched_ctrl.as_bytes())?;
    }

    let backend_display = if backend_key == "vulkan" {
        "Vulkan"
    } else {
        "OpenGL"
    };
    let ctrl_note = if apply_controls {
        "、Steam Deck L1/R1 与 L2/L3+R3 暂停热键"
    } else {
        ""
    };
    let message = format!(
        "已写入 Steam Deck 黄金预设：{} {}× 分辨率、简体中文、开启缓冲渲染（修手电筒特效）{}",
        backend_display, internal_res, ctrl_note
    );

    Ok(ApplyPspPresetResult {
        config_path: config_path.to_string_lossy().into_owned(),
        controls_path: controls_path.to_string_lossy().into_owned(),
        internal_resolution: internal_res,
        graphics_backend: backend_key.to_string(),
        message,
    })
}

/// Apply LinDeck's Steam Deck Golden Preset (`ppsspp.ini` + complete Steam Deck `controls.ini`).
pub fn apply_psp_golden_preset(req: ApplyPspPresetRequest) -> CoreResult<ApplyPspPresetResult> {
    let home = resolve_home_dir();
    apply_psp_golden_preset_with_home(&home, req)
}

/// Core testable implementation of `set_psp_internal_resolution` targeting an explicit home dir.
///
/// Surgically patches ONLY `[Graphics] InternalResolution = <resolution>` (1..=4) in `ppsspp.ini`,
/// normalizing BOM and preserving every other user setting (`Language`, `FullScreen`, `VerticalSync`,
/// `FrameSkip`, `GameLanguage`, `CurrentDirectory`, `ButtonPreference`, and `controls.ini`).
pub fn set_psp_internal_resolution_with_home(
    home_dir: &Path,
    resolution: u32,
) -> CoreResult<ApplyPspPresetResult> {
    if !matches!(resolution, 1..=4) {
        return Err(CoreError::InvalidInput(format!(
            "不支持的内部分辨率倍数：{}（允许值：1、2、3、4）",
            resolution
        )));
    }

    ensure_psp_user_dirs_with_home(home_dir)?;
    let system_dir = psp_system_dir_with_home(home_dir);
    let config_path = system_dir.join("ppsspp.ini");
    let controls_path = system_dir.join("controls.ini");

    ensure_not_symlink(&config_path)?;
    let existing_cfg = if config_path.is_file() {
        std::fs::read_to_string(&config_path)?
    } else {
        String::new()
    };

    let graphics_kv = vec![("InternalResolution", resolution.to_string())];
    let patched_cfg = patch_ini_sections(&existing_cfg, &[("Graphics", &graphics_kv)]);
    atomic_write_with_backup(&config_path, patched_cfg.as_bytes())?;

    let after_map = parse_ini_sections(&patched_cfg);
    let graphics_backend = after_map
        .get("graphics")
        .and_then(|g| g.get("graphicsbackend"))
        .map(|b| normalize_backend_label(b))
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "vulkan".to_string());

    Ok(ApplyPspPresetResult {
        config_path: config_path.to_string_lossy().into_owned(),
        controls_path: controls_path.to_string_lossy().into_owned(),
        internal_resolution: resolution,
        graphics_backend,
        message: format!(
            "已将 PPSSPP 内部分辨率切换为 {}×（保留您的语言、按键、帧跳过与其余自定义设置）",
            resolution
        ),
    })
}

/// Surgically update ONLY `[Graphics] InternalResolution` (`1..=4`) without clobbering any other
/// user settings in `ppsspp.ini` or touching `controls.ini`.
pub fn set_psp_internal_resolution(resolution: u32) -> CoreResult<ApplyPspPresetResult> {
    let home = resolve_home_dir();
    set_psp_internal_resolution_with_home(&home, resolution)
}

// ==================== Pure-Rust Bounded PARAM.SFO, ISO9660 & PBP Metadata Reader ====================

fn sanitize_sfo_title(raw: &str) -> Option<String> {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if c == '\r' || c == '\n' || c == '\t' {
                ' '
            } else if c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn sanitize_sfo_disc_id(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Pure-Rust, zero-panic, strictly bounded (`<= 64 KiB`) Sony PSF / `PARAM.SFO` parser.
/// Extracts `(TITLE, SAVEDATA_TITLE, SAVEDATA_DETAIL, DISC_ID)` cleanly, returning all `None`
/// on any malformed or truncated input.
pub fn parse_param_sfo_save_fields(
    bytes: &[u8],
) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
    if bytes.len() < 20 || bytes.len() > MAX_SFO_READ_BYTES {
        return (None, None, None, None);
    }
    if &bytes[0..4] != b"\x00PSF" {
        return (None, None, None, None);
    }

    let key_table_start = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let data_table_start =
        u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let entry_count =
        (u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize).min(256);

    if key_table_start > bytes.len() || data_table_start > bytes.len() {
        return (None, None, None, None);
    }

    let mut title: Option<String> = None;
    let mut savedata_title: Option<String> = None;
    let mut savedata_detail: Option<String> = None;
    let mut disc_id: Option<String> = None;

    for i in 0..entry_count {
        let Some(idx_off) = 20usize.checked_add(i.saturating_mul(16)) else {
            break;
        };
        let Some(entry_slice) = bytes.get(idx_off..idx_off + 16) else {
            break;
        };

        let key_off = u16::from_le_bytes([entry_slice[0], entry_slice[1]]) as usize;
        let data_fmt = u16::from_le_bytes([entry_slice[2], entry_slice[3]]);
        let data_len = u32::from_le_bytes([
            entry_slice[4],
            entry_slice[5],
            entry_slice[6],
            entry_slice[7],
        ]) as usize;
        let data_max_len = u32::from_le_bytes([
            entry_slice[8],
            entry_slice[9],
            entry_slice[10],
            entry_slice[11],
        ]) as usize;
        let data_off = u32::from_le_bytes([
            entry_slice[12],
            entry_slice[13],
            entry_slice[14],
            entry_slice[15],
        ]) as usize;

        // Only UTF-8 string entries (`0x0204` NUL-terminated, `0x0004` special UTF-8)
        if data_fmt != 0x0204 && data_fmt != 0x0004 {
            continue;
        }

        let Some(key_start) = key_table_start.checked_add(key_off) else {
            continue;
        };
        if key_start >= bytes.len() {
            continue;
        }
        let key_limit = data_table_start.max(key_start).min(bytes.len());
        let key_region = &bytes[key_start..key_limit];
        let key_end = key_region
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(key_region.len());
        let key_str = String::from_utf8_lossy(&key_region[..key_end]);

        if !matches!(
            key_str.as_ref(),
            "TITLE" | "SAVEDATA_TITLE" | "SAVEDATA_DETAIL" | "DISC_ID"
        ) {
            continue;
        }

        let Some(val_start) = data_table_start.checked_add(data_off) else {
            continue;
        };
        if val_start >= bytes.len() {
            continue;
        }
        let effective_len = if data_max_len > 0 {
            data_len.min(data_max_len)
        } else {
            data_len
        };
        let val_end = val_start
            .saturating_add(effective_len)
            .min(bytes.len());
        let val_raw = &bytes[val_start..val_end];
        let nul_pos = val_raw.iter().position(|&b| b == 0).unwrap_or(val_raw.len());
        let decoded = String::from_utf8_lossy(&val_raw[..nul_pos]);

        match key_str.as_ref() {
            "TITLE" if title.is_none() => title = sanitize_sfo_title(&decoded),
            "SAVEDATA_TITLE" if savedata_title.is_none() => {
                savedata_title = sanitize_sfo_title(&decoded);
            }
            "SAVEDATA_DETAIL" if savedata_detail.is_none() => {
                savedata_detail = sanitize_sfo_title(&decoded);
            }
            "DISC_ID" if disc_id.is_none() => disc_id = sanitize_sfo_disc_id(&decoded),
            _ => {}
        }

        if title.is_some()
            && savedata_title.is_some()
            && savedata_detail.is_some()
            && disc_id.is_some()
        {
            break;
        }
    }

    (title, savedata_title, savedata_detail, disc_id)
}

/// Pure-Rust, zero-panic, strictly bounded (`<= 64 KiB`) Sony PSF / `PARAM.SFO` parser.
/// Extracts `(TITLE, DISC_ID)` cleanly, returning `(None, None)` on any malformed or truncated input.
pub fn parse_param_sfo(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let (title, _, _, disc_id) = parse_param_sfo_save_fields(bytes);
    (title, disc_id)
}

fn extract_sfo_from_pbp(file: &mut std::fs::File, file_len: u64) -> Option<Vec<u8>> {
    if file_len < 40 {
        return None;
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut hdr = [0u8; 40];
    file.read_exact(&mut hdr).ok()?;
    if &hdr[0..4] != b"\x00PBP" {
        return None;
    }

    let sfo_start = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as u64;
    let sfo_end = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]) as u64;
    if sfo_start < 40 || sfo_end <= sfo_start || sfo_end > file_len {
        return None;
    }
    let sfo_len = (sfo_end - sfo_start).min(MAX_SFO_READ_BYTES as u64) as usize;
    if sfo_len < 20 {
        return None;
    }

    file.seek(SeekFrom::Start(sfo_start)).ok()?;
    let mut buf = vec![0u8; sfo_len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn find_iso9660_dir_entry(
    file: &mut std::fs::File,
    file_len: u64,
    sector_size: usize,
    dir_lba: u32,
    dir_size: u32,
    target_name: &str,
    want_dir: bool,
) -> Option<(u32, u32)> {
    let dir_offset = (dir_lba as u64).checked_mul(sector_size as u64)?;
    if dir_offset >= file_len || dir_size == 0 {
        return None;
    }
    let avail = file_len.saturating_sub(dir_offset);
    let to_read = (dir_size as u64)
        .min(avail)
        .min(MAX_SFO_READ_BYTES as u64) as usize;
    if to_read < 34 {
        return None;
    }

    file.seek(SeekFrom::Start(dir_offset)).ok()?;
    let mut buf = vec![0u8; to_read];
    file.read_exact(&mut buf).ok()?;

    let mut pos = 0usize;
    while pos < buf.len() {
        let rec_len = buf[pos] as usize;
        if rec_len == 0 {
            // Padding to end of current logical sector
            let next_sector = ((pos / sector_size) + 1).saturating_mul(sector_size);
            if next_sector >= buf.len() || next_sector <= pos {
                break;
            }
            pos = next_sector;
            continue;
        }
        if rec_len < 34 || pos.saturating_add(rec_len) > buf.len() {
            break;
        }
        let rec = &buf[pos..pos + rec_len];
        let extent_lba = u32::from_le_bytes([rec[2], rec[3], rec[4], rec[5]]);
        let data_len = u32::from_le_bytes([rec[10], rec[11], rec[12], rec[13]]);
        let flags = rec[25];
        let is_dir = (flags & 0x02) != 0;
        let name_len = rec[32] as usize;

        if 33usize.saturating_add(name_len) <= rec_len && name_len > 0 {
            let raw_name = &rec[33..33 + name_len];
            // Skip `.` (0x00) and `..` (0x01) special entries
            if !(name_len == 1 && (raw_name[0] == 0x00 || raw_name[0] == 0x01)) {
                let name_str = String::from_utf8_lossy(raw_name);
                let clean_name = name_str
                    .split_once(';')
                    .map(|(n, _)| n)
                    .unwrap_or(&name_str);
                if is_dir == want_dir && clean_name.eq_ignore_ascii_case(target_name) {
                    return Some((extent_lba, data_len));
                }
            }
        }

        pos = pos.saturating_add(rec_len);
    }

    None
}

fn extract_sfo_from_iso(file: &mut std::fs::File, file_len: u64) -> Option<Vec<u8>> {
    const ISO_BASE_SECTOR: u64 = 2048;
    // Primary Volume Descriptor starts at sector 16 (`32768` bytes)
    if file_len < 17 * ISO_BASE_SECTOR {
        return None;
    }

    let mut pvd = [0u8; 2048];
    let mut found_pvd = false;
    for sec in 16u64..32u64 {
        let off = sec * ISO_BASE_SECTOR;
        if off + ISO_BASE_SECTOR > file_len {
            break;
        }
        file.seek(SeekFrom::Start(off)).ok()?;
        file.read_exact(&mut pvd).ok()?;
        if &pvd[1..6] != b"CD001" {
            continue;
        }
        if pvd[0] == 0x01 {
            found_pvd = true;
            break;
        }
        if pvd[0] == 0xFF {
            break;
        }
    }
    if !found_pvd {
        return None;
    }

    let logical_block_size = u16::from_le_bytes([pvd[128], pvd[129]]) as usize;
    let sector_size = if logical_block_size == 2048 {
        2048usize
    } else if (512..=4096).contains(&logical_block_size) && logical_block_size.is_power_of_two() {
        logical_block_size
    } else {
        return None;
    };

    // Root Directory Record starts at PVD byte offset 156 (length 34 bytes)
    let root_rec = &pvd[156..190];
    if root_rec[0] < 34 {
        return None;
    }
    let root_lba = u32::from_le_bytes([root_rec[2], root_rec[3], root_rec[4], root_rec[5]]);
    let root_size = u32::from_le_bytes([root_rec[10], root_rec[11], root_rec[12], root_rec[13]]);

    let (psp_game_lba, psp_game_size) =
        find_iso9660_dir_entry(file, file_len, sector_size, root_lba, root_size, "PSP_GAME", true)?;
    let (sfo_lba, sfo_size) = find_iso9660_dir_entry(
        file,
        file_len,
        sector_size,
        psp_game_lba,
        psp_game_size,
        "PARAM.SFO",
        false,
    )?;

    let sfo_offset = (sfo_lba as u64).checked_mul(sector_size as u64)?;
    if sfo_offset >= file_len || sfo_size < 20 {
        return None;
    }
    let avail = file_len.saturating_sub(sfo_offset);
    let sfo_len = (sfo_size as u64)
        .min(avail)
        .min(MAX_SFO_READ_BYTES as u64) as usize;
    if sfo_len < 20 {
        return None;
    }

    file.seek(SeekFrom::Start(sfo_offset)).ok()?;
    let mut buf = vec![0u8; sfo_len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Safely extract `(TITLE, DISC_ID)` from a PSP `.iso` or `.pbp` file (bounded `<= 64 KiB`, zero panics).
/// Returns `(None, None)` gracefully for `.cso`, `.chd`, or any unreadable/corrupt file.
pub fn read_psp_metadata(path: &Path) -> (Option<String>, Option<String>) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return (None, None);
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return (None, None);
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let Ok(mut file) = std::fs::File::open(path) else {
        return (None, None);
    };
    let file_len = meta.len();

    let sfo_bytes = match ext.as_str() {
        "iso" => extract_sfo_from_iso(&mut file, file_len),
        "pbp" => extract_sfo_from_pbp(&mut file, file_len),
        _ => None,
    };

    match sfo_bytes {
        Some(bytes) => parse_param_sfo(&bytes),
        None => (None, None),
    }
}

// ==================== Pure-Rust Standard ZIP Engine & PSP Save / Savestate Manager ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct PspBackupManifest {
    schema_version: u32,
    scope: String,
    created_at: String,
    entry_count: usize,
}

const fn build_crc32_ieee_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (c & 1) != 0 {
                c = 0xEDB8_8320 ^ (c >> 1);
            } else {
                c >>= 1;
            }
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

const CRC32_IEEE_TABLE: [u32; 256] = build_crc32_ieee_table();

struct Crc32Hasher {
    state: u32,
}

impl Crc32Hasher {
    fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    fn update(&mut self, bytes: &[u8]) {
        let mut crc = self.state;
        for &b in bytes {
            let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
            crc = (crc >> 8) ^ CRC32_IEEE_TABLE[idx];
        }
        self.state = crc;
    }

    fn finalize(self) -> u32 {
        !self.state
    }
}

fn current_dos_date_time() -> (u16, u16) {
    let now = Utc::now();
    let year = now.year().clamp(1980, 2107) as u16;
    let month = now.month().clamp(1, 12) as u16;
    let day = now.day().clamp(1, 31) as u16;
    let hour = now.hour().min(23) as u16;
    let min = now.minute().min(59) as u16;
    let sec_half = (now.second().min(59) / 2) as u16;

    let dos_time = (hour << 11) | (min << 5) | sec_half;
    let dos_date = ((year - 1980) << 9) | (month << 5) | day;
    (dos_time, dos_date)
}

fn format_system_time_rfc3339(st: SystemTime) -> String {
    DateTime::<Utc>::from(st).to_rfc3339()
}

fn infer_psp_disc_id_from_name(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.len() < 9 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[0..4].iter().all(|b| b.is_ascii_alphabetic())
        && bytes[4..9].iter().all(|b| b.is_ascii_digit())
    {
        return Some(trimmed[0..9].to_ascii_uppercase());
    }
    None
}

fn parse_psp_savestate_filename(file_name: &str) -> (Option<String>, Option<u32>) {
    let stem = if file_name.len() > 5
        && file_name[file_name.len() - 5..].eq_ignore_ascii_case(".ppst")
    {
        &file_name[..file_name.len() - 5]
    } else {
        file_name
    };
    let parts: Vec<&str> = stem.split('_').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return (None, None);
    }
    let disc_id = infer_psp_disc_id_from_name(parts[0]);
    let slot = if parts.len() >= 2 {
        parts
            .last()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&n| n <= 99)
    } else {
        None
    };
    (disc_id, slot)
}

fn validate_psp_backup_entry_rel(raw_name: &str, is_dir_hint: bool) -> CoreResult<(String, bool)> {
    if raw_name.is_empty()
        || raw_name.contains('\0')
        || raw_name.contains('\r')
        || raw_name.contains('\n')
    {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：备份包条目路径为空或包含非法控制字符".into(),
        ));
    }
    let norm = raw_name.replace('\\', "/");
    let stripped = norm.strip_prefix("./").unwrap_or(&norm);
    if stripped.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含绝对路径条目（Zip-Slip 风险）：{}",
            raw_name
        )));
    }
    if stripped.len() >= 2
        && stripped.as_bytes()[0].is_ascii_alphabetic()
        && stripped.as_bytes()[1] == b':'
    {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含盘符路径条目（Zip-Slip 风险）：{}",
            raw_name
        )));
    }

    let is_dir = is_dir_hint || stripped.ends_with('/');
    let mut segs: Vec<&str> = Vec::new();
    for seg in stripped.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份包包含路径穿越 '..'（Zip-Slip 风险）：{}",
                raw_name
            )));
        }
        segs.push(seg);
    }
    if segs.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含无效空条目：{}",
            raw_name
        )));
    }

    let clean = segs.join("/");
    if is_dir {
        let allowed_dir = clean == "PSP"
            || clean == "PSP/SAVEDATA"
            || clean == "PSP/PPSSPP_STATE"
            || clean.starts_with("PSP/SAVEDATA/")
            || clean.starts_with("PSP/PPSSPP_STATE/");
        if !allowed_dir {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份包包含非 PSP 存档目录 '{}'，已拒绝恢复",
                raw_name
            )));
        }
        return Ok((clean, true));
    }

    let allowed_file = clean == PSP_BACKUP_MANIFEST_FILE
        || (clean.starts_with("PSP/SAVEDATA/") && segs.len() >= 3)
        || (clean.starts_with("PSP/PPSSPP_STATE/") && segs.len() >= 3);
    if !allowed_file {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含允许范围之外的文件 '{}'，已拒绝恢复",
            raw_name
        )));
    }

    Ok((clean, false))
}

#[derive(Debug, Clone)]
struct ZipCdEntry {
    name: String,
    compression_method: u16,
    flags: u16,
    crc32: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    local_header_offset: u32,
    version_made_by: u16,
    external_attrs: u32,
}

fn read_zip_central_directory(
    file: &mut std::fs::File,
    file_len: u64,
) -> CoreResult<Vec<ZipCdEntry>> {
    if file_len < 22 {
        return Err(CoreError::InvalidInput("不是有效的 ZIP 备份文件（文件过小）".into()));
    }
    let search_len = file_len.min(65_535 + 22) as usize;
    let search_start = file_len - (search_len as u64);
    file.seek(SeekFrom::Start(search_start))?;
    let mut tail = vec![0u8; search_len];
    file.read_exact(&mut tail)?;

    let mut eocd_off_in_tail: Option<usize> = None;
    let mut pos = search_len.saturating_sub(22);
    loop {
        if tail[pos..pos + 4] == [0x50, 0x4B, 0x05, 0x06] {
            let comment_len = u16::from_le_bytes([tail[pos + 20], tail[pos + 21]]) as usize;
            if pos + 22 + comment_len == search_len {
                eocd_off_in_tail = Some(pos);
                break;
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }

    let Some(eocd_pos) = eocd_off_in_tail else {
        return Err(CoreError::InvalidInput(
            "无法解析 ZIP 中央目录结束标记（EOCD），文件可能已损坏".into(),
        ));
    };
    let eocd = &tail[eocd_pos..eocd_pos + 22];
    let disk_num = u16::from_le_bytes([eocd[4], eocd[5]]);
    let cd_disk = u16::from_le_bytes([eocd[6], eocd[7]]);
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]);
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]);
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]);

    if disk_num != 0 || cd_disk != 0 {
        return Err(CoreError::InvalidInput("不支持分卷 ZIP 存档备份包".into()));
    }
    if total_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err(CoreError::InvalidInput(
            "不支持 ZIP64 超大存档备份包（上限 2 GB）".into(),
        ));
    }
    if (total_entries as usize) > MAX_PSP_BACKUP_ENTRIES {
        return Err(CoreError::SecurityViolation(format!(
            "备份包条目数 ({}) 超过安全上限 ({})",
            total_entries, MAX_PSP_BACKUP_ENTRIES
        )));
    }
    let cd_end = (cd_offset as u64)
        .checked_add(cd_size as u64)
        .ok_or_else(|| CoreError::SecurityViolation("ZIP 中央目录偏移溢出".into()))?;
    if cd_end > file_len || cd_size > 32 * 1024 * 1024 {
        return Err(CoreError::InvalidInput("ZIP 中央目录区域越界或损坏".into()));
    }

    file.seek(SeekFrom::Start(cd_offset as u64))?;
    let mut cd_buf = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd_buf)?;

    let mut entries = Vec::with_capacity(total_entries as usize);
    let mut cursor = 0usize;
    for _ in 0..total_entries {
        if cursor + 46 > cd_buf.len() {
            return Err(CoreError::InvalidInput("ZIP 中央目录条目截断".into()));
        }
        let hdr = &cd_buf[cursor..cursor + 46];
        if hdr[0..4] != [0x50, 0x4B, 0x01, 0x02] {
            return Err(CoreError::InvalidInput("ZIP 中央目录条目签名无效".into()));
        }
        let version_made_by = u16::from_le_bytes([hdr[4], hdr[5]]);
        let flags = u16::from_le_bytes([hdr[8], hdr[9]]);
        let compression_method = u16::from_le_bytes([hdr[10], hdr[11]]);
        let crc32 = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
        let compressed_size = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
        let uncompressed_size = u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]]);
        let name_len = u16::from_le_bytes([hdr[28], hdr[29]]) as usize;
        let extra_len = u16::from_le_bytes([hdr[30], hdr[31]]) as usize;
        let comment_len = u16::from_le_bytes([hdr[32], hdr[33]]) as usize;
        let external_attrs = u32::from_le_bytes([hdr[38], hdr[39], hdr[40], hdr[41]]);
        let local_header_offset = u32::from_le_bytes([hdr[42], hdr[43], hdr[44], hdr[45]]);

        let name_start = cursor + 46;
        let next_cursor = name_start
            .checked_add(name_len)
            .and_then(|v| v.checked_add(extra_len))
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| CoreError::InvalidInput("ZIP 条目长度溢出".into()))?;
        if next_cursor > cd_buf.len() {
            return Err(CoreError::InvalidInput("ZIP 中央目录文件名区域越界".into()));
        }
        let name = String::from_utf8_lossy(&cd_buf[name_start..name_start + name_len]).into_owned();
        entries.push(ZipCdEntry {
            name,
            compression_method,
            flags,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            version_made_by,
            external_attrs,
        });
        cursor = next_cursor;
    }

    Ok(entries)
}

fn validate_zip_cd_entry_security(entry: &ZipCdEntry) -> CoreResult<(String, bool)> {
    if (entry.flags & 0x0001) != 0 {
        return Err(CoreError::InvalidInput(
            "暂不支持恢复加密的 ZIP 存档备份包".into(),
        ));
    }
    if !matches!(entry.compression_method, 0 | 8) {
        return Err(CoreError::InvalidInput(format!(
            "暂不支持的 ZIP 压缩方式 (method={})：{}",
            entry.compression_method, entry.name
        )));
    }
    let host_os = entry.version_made_by >> 8;
    let unix_mode = entry.external_attrs >> 16;
    let unix_ftype = unix_mode & 0o170000;
    // Enforce Unix file-type allowlist for both Unix (3) and macOS/Darwin (19) ZIP creators.
    if matches!(host_os, 3 | 19) && unix_ftype != 0 && !matches!(unix_ftype, 0o100000 | 0o040000) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含符号链接或特殊文件条目 '{}' (host_os={}, mode=0o{:o})，已拒绝恢复",
            entry.name, host_os, unix_mode
        )));
    }
    let is_dir_hint = (matches!(host_os, 3 | 19) && unix_ftype == 0o040000)
        || (host_os == 0 && (entry.external_attrs & 0x10) != 0);
    validate_psp_backup_entry_rel(&entry.name, is_dir_hint)
}

fn read_stored_zip_entry_bytes(
    file: &mut std::fs::File,
    file_len: u64,
    entry: &ZipCdEntry,
    max_bytes: usize,
) -> CoreResult<Vec<u8>> {
    if entry.compression_method != 0 {
        return Err(CoreError::InvalidInput("条目非 Stored 压缩方式".into()));
    }
    let size = entry.uncompressed_size as usize;
    if size > max_bytes || entry.compressed_size != entry.uncompressed_size {
        return Err(CoreError::InvalidInput("条目体积超出限制或压缩大小不一致".into()));
    }
    let lfh_off = entry.local_header_offset as u64;
    if lfh_off.saturating_add(30) > file_len {
        return Err(CoreError::InvalidInput("ZIP 本地文件头越界".into()));
    }
    file.seek(SeekFrom::Start(lfh_off))?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh)?;
    if lfh[0..4] != [0x50, 0x4B, 0x03, 0x04] {
        return Err(CoreError::InvalidInput("ZIP 本地文件头签名无效".into()));
    }
    let lfh_name_len = u16::from_le_bytes([lfh[26], lfh[27]]) as u64;
    let lfh_extra_len = u16::from_le_bytes([lfh[28], lfh[29]]) as u64;
    let data_start = lfh_off
        .checked_add(30)
        .and_then(|v| v.checked_add(lfh_name_len))
        .and_then(|v| v.checked_add(lfh_extra_len))
        .ok_or_else(|| CoreError::InvalidInput("ZIP 数据偏移溢出".into()))?;
    if data_start.saturating_add(size as u64) > file_len {
        return Err(CoreError::InvalidInput("ZIP 数据区越界".into()));
    }
    file.seek(SeekFrom::Start(data_start))?;
    let mut data = vec![0u8; size];
    file.read_exact(&mut data)?;

    let mut crc = Crc32Hasher::new();
    crc.update(&data);
    if crc.finalize() != entry.crc32 {
        return Err(CoreError::SecurityViolation(format!(
            "备份包内文件 '{}' CRC32 校验失败，文件可能已损坏",
            entry.name
        )));
    }
    Ok(data)
}

fn stream_extract_stored_zip_entry(
    file: &mut std::fs::File,
    file_len: u64,
    entry: &ZipCdEntry,
    dest_file: &Path,
) -> CoreResult<()> {
    if entry.compression_method != 0 {
        return Err(CoreError::InvalidInput("条目非 Stored 压缩方式".into()));
    }
    if entry.compressed_size != entry.uncompressed_size {
        return Err(CoreError::InvalidInput("ZIP Stored 条目大小不一致".into()));
    }
    let lfh_off = entry.local_header_offset as u64;
    if lfh_off.saturating_add(30) > file_len {
        return Err(CoreError::InvalidInput("ZIP 本地文件头越界".into()));
    }
    file.seek(SeekFrom::Start(lfh_off))?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh)?;
    if lfh[0..4] != [0x50, 0x4B, 0x03, 0x04] {
        return Err(CoreError::InvalidInput("ZIP 本地文件头签名无效".into()));
    }
    let lfh_name_len = u16::from_le_bytes([lfh[26], lfh[27]]) as u64;
    let lfh_extra_len = u16::from_le_bytes([lfh[28], lfh[29]]) as u64;
    let data_start = lfh_off
        .checked_add(30)
        .and_then(|v| v.checked_add(lfh_name_len))
        .and_then(|v| v.checked_add(lfh_extra_len))
        .ok_or_else(|| CoreError::InvalidInput("ZIP 数据偏移溢出".into()))?;
    let data_len = entry.uncompressed_size as u64;
    if data_start.saturating_add(data_len) > file_len {
        return Err(CoreError::InvalidInput("ZIP 条目数据区越界".into()));
    }

    if let Some(parent) = dest_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ensure_not_symlink(dest_file)?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest_file)?;

    file.seek(SeekFrom::Start(data_start))?;
    let mut remaining = data_len;
    let mut crc = Crc32Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        file.read_exact(&mut buf[..to_read])?;
        crc.update(&buf[..to_read]);
        out.write_all(&buf[..to_read])?;
        remaining -= to_read as u64;
    }
    out.flush()?;
    drop(out);

    if crc.finalize() != entry.crc32 {
        let _ = std::fs::remove_file(dest_file);
        return Err(CoreError::SecurityViolation(format!(
            "备份包内文件 '{}' CRC32 校验失败，已中止恢复",
            entry.name
        )));
    }
    Ok(())
}

/// Write a standard PKWARE 2.0 Stored `.zip` archive atomically using pure Rust (zero external
/// binaries, O(1) RAM streaming, non-symlink verified).
fn write_stored_psp_backup_zip(
    dest_zip: &Path,
    manifest_bytes: &[u8],
    files: &[(String, PathBuf)],
) -> CoreResult<u64> {
    if files.len() + 1 > MAX_PSP_BACKUP_ENTRIES {
        return Err(CoreError::InvalidInput(format!(
            "待备份文件过多（{} 个，上限 {} 个）",
            files.len(),
            MAX_PSP_BACKUP_ENTRIES
        )));
    }
    ensure_not_symlink(dest_zip)?;
    let parent = dest_zip
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无效的备份目标路径".into()))?;
    std::fs::create_dir_all(parent)?;

    let (dos_time, dos_date) = current_dos_date_time();
    let tmp_zip = parent.join(format!(".backup-{}.tmp", uuid::Uuid::new_v4()));

    struct WrittenCdRec {
        name_bytes: Vec<u8>,
        crc32: u32,
        size: u32,
        local_offset: u32,
    }

    let write_res: CoreResult<u64> = (|| {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_zip)?;
        let mut offset: u64 = 0;
        let mut total_uncompressed: u64 = 0;
        let mut cd_records: Vec<WrittenCdRec> = Vec::with_capacity(files.len() + 1);
        let mut buf = vec![0u8; 256 * 1024];

        let write_lfh = |writer: &mut std::fs::File,
                         name_bytes: &[u8],
                         crc32: u32,
                         size: u32|
         -> CoreResult<u64> {
            let name_len = u16::try_from(name_bytes.len())
                .map_err(|_| CoreError::InvalidInput("ZIP 条目路径过长".into()))?;
            let mut lfh = [0u8; 30];
            lfh[0..4].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
            lfh[4..6].copy_from_slice(&20u16.to_le_bytes()); // version needed 2.0
            lfh[6..8].copy_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
            lfh[8..10].copy_from_slice(&0u16.to_le_bytes()); // method 0 (Stored)
            lfh[10..12].copy_from_slice(&dos_time.to_le_bytes());
            lfh[12..14].copy_from_slice(&dos_date.to_le_bytes());
            lfh[14..18].copy_from_slice(&crc32.to_le_bytes());
            lfh[18..22].copy_from_slice(&size.to_le_bytes());
            lfh[22..26].copy_from_slice(&size.to_le_bytes());
            lfh[26..28].copy_from_slice(&name_len.to_le_bytes());
            lfh[28..30].copy_from_slice(&0u16.to_le_bytes());
            writer.write_all(&lfh)?;
            writer.write_all(name_bytes)?;
            Ok(30 + name_bytes.len() as u64)
        };

        // 1. Write `lindeck-psp-backup.json`
        {
            let name_bytes = PSP_BACKUP_MANIFEST_FILE.as_bytes().to_vec();
            let size = u32::try_from(manifest_bytes.len())
                .map_err(|_| CoreError::InvalidInput("备份清单体积溢出".into()))?;
            let mut crc = Crc32Hasher::new();
            crc.update(manifest_bytes);
            let crc32 = crc.finalize();
            let local_offset = u32::try_from(offset)
                .map_err(|_| CoreError::InvalidInput("ZIP 偏移溢出".into()))?;
            offset = offset.saturating_add(write_lfh(&mut out, &name_bytes, crc32, size)?);
            out.write_all(manifest_bytes)?;
            offset = offset.saturating_add(size as u64);
            total_uncompressed = total_uncompressed.saturating_add(size as u64);
            cd_records.push(WrittenCdRec {
                name_bytes,
                crc32,
                size,
                local_offset,
            });
        }

        // 2. Stream every regular non-symlink save / savestate file
        for (rel_path, src_path) in files {
            let (clean_rel, is_dir) = validate_psp_backup_entry_rel(rel_path, false)?;
            if is_dir {
                continue;
            }
            let meta = std::fs::symlink_metadata(src_path)?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let file_size = meta.len();
            total_uncompressed = total_uncompressed.saturating_add(file_size);
            if total_uncompressed > MAX_PSP_BACKUP_TOTAL_BYTES {
                return Err(CoreError::InvalidInput(
                    "存档总大小超过 2 GB ZIP 备份安全上限，建议分批按单游戏槽位备份".into(),
                ));
            }

            // Pass 1: compute CRC32 & verified byte count
            let mut crc = Crc32Hasher::new();
            let mut counted: u64 = 0;
            {
                let mut f = std::fs::File::open(src_path)?;
                loop {
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    crc.update(&buf[..n]);
                    counted = counted.saturating_add(n as u64);
                }
            }
            let size_u32 = u32::try_from(counted)
                .map_err(|_| CoreError::InvalidInput("单个存档文件超过 ZIP32 上限".into()))?;
            let crc32 = crc.finalize();
            let local_offset = u32::try_from(offset)
                .map_err(|_| CoreError::InvalidInput("备份 ZIP 总体积超过 4 GB 上限".into()))?;

            let name_bytes = clean_rel.into_bytes();
            offset = offset.saturating_add(write_lfh(&mut out, &name_bytes, crc32, size_u32)?);

            // Pass 2: stream exact bytes into ZIP payload and verify CRC32 matches Pass 1
            // (detects concurrent in-place same-length save mutation while PPSSPP is running).
            let mut f = std::fs::File::open(src_path)?;
            let mut crc_pass2 = Crc32Hasher::new();
            let mut written_this: u64 = 0;
            while written_this < counted {
                let want = ((counted - written_this) as usize).min(buf.len());
                let n = f.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(CoreError::CommandFailed(format!(
                        "备份过程中源文件大小发生变化：{}",
                        src_path.display()
                    )));
                }
                crc_pass2.update(&buf[..n]);
                out.write_all(&buf[..n])?;
                written_this = written_this.saturating_add(n as u64);
            }
            let mut eof_probe = [0u8; 1];
            if f.read(&mut eof_probe)? != 0 || crc_pass2.finalize() != crc32 {
                return Err(CoreError::CommandFailed(format!(
                    "备份过程中存档文件 '{}' 内容发生变化（游戏可能正在写入），请退出 PPSSPP 后重试",
                    src_path.display()
                )));
            }
            offset = offset.saturating_add(written_this);

            cd_records.push(WrittenCdRec {
                name_bytes,
                crc32,
                size: size_u32,
                local_offset,
            });
        }

        // 3. Write Central Directory headers
        let cd_offset = u32::try_from(offset)
            .map_err(|_| CoreError::InvalidInput("ZIP 中央目录偏移溢出".into()))?;
        let mut cd_size: u64 = 0;
        for rec in &cd_records {
            let name_len = u16::try_from(rec.name_bytes.len())
                .map_err(|_| CoreError::InvalidInput("ZIP 文件名过长".into()))?;
            let mut cdh = [0u8; 46];
            cdh[0..4].copy_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
            cdh[4..6].copy_from_slice(&0x0314u16.to_le_bytes()); // Unix + 2.0
            cdh[6..8].copy_from_slice(&20u16.to_le_bytes()); // version needed 2.0
            cdh[8..10].copy_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
            cdh[10..12].copy_from_slice(&0u16.to_le_bytes()); // Stored
            cdh[12..14].copy_from_slice(&dos_time.to_le_bytes());
            cdh[14..16].copy_from_slice(&dos_date.to_le_bytes());
            cdh[16..20].copy_from_slice(&rec.crc32.to_le_bytes());
            cdh[20..24].copy_from_slice(&rec.size.to_le_bytes());
            cdh[24..28].copy_from_slice(&rec.size.to_le_bytes());
            cdh[28..30].copy_from_slice(&name_len.to_le_bytes());
            cdh[38..42].copy_from_slice(&(0o100644u32 << 16).to_le_bytes()); // regular 0644
            cdh[42..46].copy_from_slice(&rec.local_offset.to_le_bytes());
            out.write_all(&cdh)?;
            out.write_all(&rec.name_bytes)?;
            cd_size = cd_size.saturating_add(46 + rec.name_bytes.len() as u64);
        }

        let cd_size_u32 = u32::try_from(cd_size)
            .map_err(|_| CoreError::InvalidInput("ZIP 中央目录体积溢出".into()))?;
        let count_u16 = u16::try_from(cd_records.len())
            .map_err(|_| CoreError::InvalidInput("ZIP 条目数溢出".into()))?;

        // 4. Write End of Central Directory (EOCD)
        let mut eocd = [0u8; 22];
        eocd[0..4].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        eocd[8..10].copy_from_slice(&count_u16.to_le_bytes());
        eocd[10..12].copy_from_slice(&count_u16.to_le_bytes());
        eocd[12..16].copy_from_slice(&cd_size_u32.to_le_bytes());
        eocd[16..20].copy_from_slice(&cd_offset.to_le_bytes());
        out.write_all(&eocd)?;
        out.flush()?;
        let _ = out.sync_all();
        let final_size = offset.saturating_add(cd_size).saturating_add(22);
        drop(out);

        std::fs::rename(&tmp_zip, dest_zip)?;
        Ok(final_size)
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_zip);
    }
    write_res
}

fn dir_stats_no_symlinks(dir: &Path) -> (u64, usize, Option<SystemTime>) {
    let mut total_bytes = 0u64;
    let mut file_count = 0usize;
    let mut latest: Option<SystemTime> = None;

    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((cur, depth)) = stack.pop() {
        if depth > 8 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if let Ok(m) = meta.modified() {
                if latest.map(|l| m > l).unwrap_or(true) {
                    latest = Some(m);
                }
            }
            if meta.is_dir() {
                stack.push((p, depth + 1));
            } else if meta.is_file() {
                total_bytes = total_bytes.saturating_add(meta.len());
                file_count += 1;
            }
        }
    }
    (total_bytes, file_count, latest)
}

fn collect_regular_files_for_zip(
    base_dir: &Path,
    zip_prefix: &str,
    out: &mut Vec<(String, PathBuf)>,
) -> CoreResult<()> {
    let base_meta = match std::fs::symlink_metadata(base_dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(CoreError::Io(e)),
    };
    if base_meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝从符号链接目录 '{}' 备份 PSP 存档",
            base_dir.display()
        )));
    }
    if !base_meta.is_dir() {
        return Ok(());
    }
    let mut stack = vec![(base_dir.to_path_buf(), zip_prefix.trim_end_matches('/').to_string(), 0usize)];
    while let Some((cur_dir, cur_prefix, depth)) = stack.pop() {
        if depth > 8 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&cur_dir) else {
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            let rel = format!("{}/{}", cur_prefix, name);
            if meta.is_dir() {
                stack.push((p, rel, depth + 1));
            } else if meta.is_file() {
                out.push((rel, p));
                if out.len() >= MAX_PSP_BACKUP_ENTRIES {
                    return Err(CoreError::InvalidInput(format!(
                        "存档文件总数超过安全上限 ({})",
                        MAX_PSP_BACKUP_ENTRIES
                    )));
                }
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn has_any_psp_save_files(home_dir: &Path) -> bool {
    let mut files = Vec::new();
    let _ = collect_regular_files_for_zip(
        &psp_savedata_dir_with_home(home_dir),
        "PSP/SAVEDATA",
        &mut files,
    );
    if !files.is_empty() {
        return true;
    }
    let _ = collect_regular_files_for_zip(
        &psp_states_dir_with_home(home_dir),
        "PSP/PPSSPP_STATE",
        &mut files,
    );
    !files.is_empty()
}

fn peek_backup_manifest_from_zip(zip_path: &Path) -> Option<PspBackupManifest> {
    let meta = std::fs::symlink_metadata(zip_path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let mut f = std::fs::File::open(zip_path).ok()?;
    let entries = read_zip_central_directory(&mut f, meta.len()).ok()?;
    let manifest_entry = entries
        .into_iter()
        .find(|e| e.name.trim_start_matches("./") == PSP_BACKUP_MANIFEST_FILE)?;
    let bytes = read_stored_zip_entry_bytes(&mut f, meta.len(), &manifest_entry, 64 * 1024).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn scan_backup_zips_in_dir(
    dir: &Path,
    location_label: &str,
    out: &mut Vec<PspSaveBackupEntry>,
) {
    if !dir.is_dir() {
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

        let manifest = peek_backup_manifest_from_zip(&p);
        let scope = manifest
            .as_ref()
            .map(|m| m.scope.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if file_name.contains("savedata") {
                    "savedata".into()
                } else if file_name.contains("states") {
                    "states".into()
                } else {
                    "all".into()
                }
            });
        let created_at = manifest
            .as_ref()
            .map(|m| m.created_at.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                meta.modified()
                    .map(format_system_time_rfc3339)
                    .unwrap_or_default()
            });

        out.push(PspSaveBackupEntry {
            file_name,
            path: p.to_string_lossy().into_owned(),
            scope,
            size_bytes: meta.len(),
            created_at,
            location_label: location_label.to_string(),
        });
    }
}

/// Core testable implementation of `inspect_psp_saves` with explicit home dir & removable media roots.
pub fn inspect_psp_saves_with_roots(
    home_dir: &Path,
    media_roots: &[PathBuf],
) -> CoreResult<PspSavesOverview> {
    let savedata_dir = psp_savedata_dir_with_home(home_dir);
    let states_dir = psp_states_dir_with_home(home_dir);
    let backups_dir = psp_backups_dir_with_home(home_dir);

    let mut saves: Vec<PspSaveSlotEntry> = Vec::new();
    let mut savedata_bytes: u64 = 0;

    if savedata_dir.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&savedata_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().into_owned();
                if dir_name.starts_with('.') {
                    continue;
                }

                let (slot_bytes, file_count, latest_mtime) = dir_stats_no_symlinks(&p);
                savedata_bytes = savedata_bytes.saturating_add(slot_bytes);

                let sfo_path = p.join("PARAM.SFO");
                let (sfo_title, sfo_subtitle, sfo_detail, sfo_disc_id) =
                    std::fs::symlink_metadata(&sfo_path)
                        .ok()
                        .filter(|m| {
                            !m.file_type().is_symlink()
                                && m.is_file()
                                && m.len() <= MAX_SFO_READ_BYTES as u64
                        })
                        .and_then(|_| std::fs::read(&sfo_path).ok())
                        .map(|bytes| parse_param_sfo_save_fields(&bytes))
                        .unwrap_or((None, None, None, None));

                let disc_id = sfo_disc_id.or_else(|| infer_psp_disc_id_from_name(&dir_name));
                let title = sfo_title.unwrap_or_else(|| dir_name.clone());
                let subtitle = sfo_subtitle.or(sfo_detail).unwrap_or_default();
                let modified_at = latest_mtime
                    .or_else(|| meta.modified().ok())
                    .map(format_system_time_rfc3339)
                    .unwrap_or_default();

                saves.push(PspSaveSlotEntry {
                    dir_name,
                    disc_id,
                    title,
                    subtitle,
                    path: p.to_string_lossy().into_owned(),
                    size_bytes: slot_bytes,
                    modified_at,
                    file_count,
                });
            }
        }
    }
    saves.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| a.dir_name.cmp(&b.dir_name))
    });

    let mut savestates: Vec<PspSaveStateEntry> = Vec::new();
    let mut states_bytes: u64 = 0;

    if states_dir.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&states_dir) {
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
                states_bytes = states_bytes.saturating_add(meta.len());

                let is_ppst = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("ppst"));
                if !is_ppst {
                    continue;
                }

                let (disc_id, slot) = parse_psp_savestate_filename(&file_name);
                let modified_at = meta
                    .modified()
                    .map(format_system_time_rfc3339)
                    .unwrap_or_default();

                savestates.push(PspSaveStateEntry {
                    file_name,
                    path: p.to_string_lossy().into_owned(),
                    disc_id,
                    slot,
                    size_bytes: meta.len(),
                    modified_at,
                });
            }
        }
    }
    savestates.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });

    let mut backups: Vec<PspSaveBackupEntry> = Vec::new();
    scan_backup_zips_in_dir(&backups_dir, "内置存储", &mut backups);

    for mount in media_roots {
        let sd_backups = mount.join("Games").join("PSP").join("backups");
        if sd_backups.is_dir() {
            let mount_name = mount
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "microSD".into());
            scan_backup_zips_in_dir(
                &sd_backups,
                &format!("microSD · {}", mount_name),
                &mut backups,
            );
        }
    }
    backups.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });

    Ok(PspSavesOverview {
        savedata_bytes,
        states_bytes,
        backups_dir: backups_dir.to_string_lossy().into_owned(),
        saves,
        savestates,
        backups,
    })
}

/// Inspect PSP save data slots (`SAVEDATA`), savestates (`PPSSPP_STATE/*.ppst`), and ZIP backups
/// across internal storage and mounted microSD cards.
pub fn inspect_psp_saves() -> CoreResult<PspSavesOverview> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    inspect_psp_saves_with_roots(&home, &mounts)
}

fn backup_psp_saves_with_prefix(
    home_dir: &Path,
    scope: &str,
    target_dir: Option<&str>,
    file_prefix: &str,
    media_roots: &[PathBuf],
) -> CoreResult<PspSaveBackupResult> {
    let trimmed_scope = scope.trim();
    let savedata_dir = psp_savedata_dir_with_home(home_dir);
    let states_dir = psp_states_dir_with_home(home_dir);

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let (normalized_scope, scope_slug): (String, String) = if trimmed_scope.eq_ignore_ascii_case("all") {
        collect_regular_files_for_zip(&savedata_dir, "PSP/SAVEDATA", &mut files)?;
        collect_regular_files_for_zip(&states_dir, "PSP/PPSSPP_STATE", &mut files)?;
        ("all".into(), "all".into())
    } else if trimmed_scope.eq_ignore_ascii_case("savedata") {
        collect_regular_files_for_zip(&savedata_dir, "PSP/SAVEDATA", &mut files)?;
        ("savedata".into(), "savedata".into())
    } else if trimmed_scope.eq_ignore_ascii_case("states") {
        collect_regular_files_for_zip(&states_dir, "PSP/PPSSPP_STATE", &mut files)?;
        ("states".into(), "states".into())
    } else if let Some(raw_slot) = trimmed_scope.strip_prefix("slot:") {
        let safe_slot = validate_single_entry_name(raw_slot)?;
        if safe_slot.starts_with('.') {
            return Err(CoreError::SecurityViolation("无效的存档槽位目录名".into()));
        }
        let slot_dir = savedata_dir.join(&safe_slot);
        let meta = std::fs::symlink_metadata(&slot_dir).map_err(|_| {
            CoreError::NotFound(format!("找不到 PSP 存档槽位：{}", safe_slot))
        })?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝备份符号链接或非目录存档槽位：{}",
                safe_slot
            )));
        }
        collect_regular_files_for_zip(
            &slot_dir,
            &format!("PSP/SAVEDATA/{}", safe_slot),
            &mut files,
        )?;
        let slug: String = safe_slot
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(32)
            .collect();
        (
            format!("slot:{}", safe_slot),
            if slug.is_empty() { "slot".into() } else { slug },
        )
    } else {
        return Err(CoreError::InvalidInput(format!(
            "不支持的备份范围：{}（允许：all / savedata / states / slot:<目录名>）",
            trimmed_scope
        )));
    };

    if files.is_empty() {
        return Err(CoreError::NotFound(
            "当前所选范围内没有可备份的 PSP 存档或即时存档文件".into(),
        ));
    }

    let dest_dir = match target_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let resolved = resolve_non_symlink_dir_under_roots(raw, home_dir, media_roots, false)?;
            std::fs::create_dir_all(&resolved)?;
            resolved
        }
        None => {
            let default_dir = psp_backups_dir_with_home(home_dir);
            std::fs::create_dir_all(&default_dir)?;
            default_dir
        }
    };

    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let desired_name = if file_prefix.is_empty() {
        format!("psp-saves-{}-{}.zip", scope_slug, stamp)
    } else {
        format!("{}-{}-{}.zip", file_prefix, scope_slug, stamp)
    };
    let dest_zip = resolve_unique_roms_dest(&dest_dir, &desired_name);
    let file_name = dest_zip
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(desired_name);

    let manifest = PspBackupManifest {
        schema_version: 1,
        scope: normalized_scope.clone(),
        created_at: Utc::now().to_rfc3339(),
        entry_count: files.len(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let size_bytes = write_stored_psp_backup_zip(&dest_zip, &manifest_bytes, &files)?;

    Ok(PspSaveBackupResult {
        backup_path: dest_zip.to_string_lossy().into_owned(),
        file_name: file_name.clone(),
        scope: normalized_scope,
        included_entries: files.len(),
        size_bytes,
        message: format!(
            "已创建 PSP 存档 ZIP 备份「{}」（共包含 {} 个文件）",
            file_name,
            files.len()
        ),
    })
}

/// Core testable implementation of `backup_psp_saves` with explicit home dir & removable media roots.
pub fn backup_psp_saves_with_roots(
    home_dir: &Path,
    scope: &str,
    target_dir: Option<&str>,
    media_roots: &[PathBuf],
) -> CoreResult<PspSaveBackupResult> {
    backup_psp_saves_with_prefix(home_dir, scope, target_dir, "psp-saves", media_roots)
}

/// Create a clean pure-Rust ZIP backup of PSP save data (`"all" | "savedata" | "states" | "slot:<dir_name>"`).
pub fn backup_psp_saves(
    scope: &str,
    target_dir: Option<&str>,
) -> CoreResult<PspSaveBackupResult> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    backup_psp_saves_with_roots(&home, scope, target_dir, &mounts)
}

fn collect_staged_restore_files(
    staging_root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(String, PathBuf)>,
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
            let _ = validate_psp_backup_entry_rel(&rel_str, true)?;
            collect_staged_restore_files(staging_root, &p, depth + 1, out)?;
        } else if meta.is_file() {
            let (clean_rel, _) = validate_psp_backup_entry_rel(&rel_str, false)?;
            if clean_rel == PSP_BACKUP_MANIFEST_FILE {
                continue;
            }
            out.push((clean_rel, p));
        } else {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：解压产物包含非普通文件 '{}'",
                p.display()
            )));
        }
    }
    Ok(())
}

/// Core testable implementation of `restore_psp_saves_backup` with explicit home dir.
pub fn restore_psp_saves_backup_with_home(
    home_dir: &Path,
    backup_path: &str,
    confirmed: bool,
) -> CoreResult<PspSaveRestoreResult> {
    if !confirmed {
        return Err(CoreError::InvalidInput(
            "恢复存档会覆盖现有同名存档或即时存档，请先确认后再继续".into(),
        ));
    }
    let trimmed = backup_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r')
    {
        return Err(CoreError::InvalidInput("备份文件路径无效".into()));
    }
    let zip_path = PathBuf::from(trimmed);
    let meta = std::fs::symlink_metadata(&zip_path)
        .map_err(|_| CoreError::NotFound(format!("找不到存档备份文件：{}", zip_path.display())))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝从符号链接或非普通文件恢复：{}",
            zip_path.display()
        )));
    }
    let is_zip = zip_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        return Err(CoreError::InvalidInput("仅支持恢复 .zip 格式的 PSP 存档备份包".into()));
    }

    // 1. Pre-validate EVERY entry in ZIP Central Directory BEFORE touching user saves!
    let mut f = std::fs::File::open(&zip_path)?;
    let file_len = meta.len();
    let cd_entries = read_zip_central_directory(&mut f, file_len)?;
    if cd_entries.is_empty() {
        return Err(CoreError::InvalidInput("备份 ZIP 为空，无法恢复".into()));
    }

    let mut total_uncompressed: u64 = 0;
    let mut validated_entries: Vec<(ZipCdEntry, String, bool)> =
        Vec::with_capacity(cd_entries.len());
    let mut save_file_count: usize = 0;
    let mut all_stored = true;

    for entry in cd_entries {
        let (clean_rel, is_dir) = validate_zip_cd_entry_security(&entry)?;
        total_uncompressed = total_uncompressed.saturating_add(entry.uncompressed_size as u64);
        if total_uncompressed > MAX_PSP_BACKUP_TOTAL_BYTES {
            return Err(CoreError::SecurityViolation(
                "安全策略已拦截：备份包声明解压体积超过 2 GB 上限".into(),
            ));
        }
        if !is_dir {
            if entry.compression_method != 0 {
                all_stored = false;
            }
            if clean_rel != PSP_BACKUP_MANIFEST_FILE {
                save_file_count += 1;
            }
        }
        validated_entries.push((entry, clean_rel, is_dir));
    }

    if save_file_count == 0 {
        return Err(CoreError::InvalidInput(
            "该 ZIP 备份包内不包含任何 PSP/SAVEDATA 或 PSP/PPSSPP_STATE 存档文件".into(),
        ));
    }

    let backups_dir = psp_backups_dir_with_home(home_dir);
    let memstick_dir = psp_memstick_dir_with_home(home_dir);
    let savedata_dir = psp_savedata_dir_with_home(home_dir);
    let states_dir = psp_states_dir_with_home(home_dir);

    // Reject symlinked memstick / backup root directories before creating or mutating anything.
    ensure_not_symlink(&psp_root_dir_with_home(home_dir))?;
    ensure_not_symlink(&backups_dir)?;
    ensure_not_symlink(&memstick_dir)?;
    ensure_not_symlink(&memstick_dir.join("PSP"))?;
    ensure_not_symlink(&savedata_dir)?;
    ensure_not_symlink(&states_dir)?;
    ensure_psp_user_dirs_with_home(home_dir)?;

    let memstick_meta = std::fs::symlink_metadata(&memstick_dir)?;
    if memstick_meta.file_type().is_symlink() || !memstick_meta.is_dir() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：memstick 目录 '{}' 为符号链接或非目录，已拒绝恢复",
            memstick_dir.display()
        )));
    }
    let canon_memstick = std::fs::canonicalize(&memstick_dir)?;

    // Check available free disk space on both `backups_dir` (staging) and `memstick_dir` (final target).
    let (_b_total, b_free) = statvfs_nearest_existing_bytes(&backups_dir);
    check_extract_free_space(b_free, total_uncompressed)?;
    let (_m_total, m_free) = statvfs_nearest_existing_bytes(&memstick_dir);
    check_extract_free_space(m_free, total_uncompressed)?;

    // 2. Automatically create a pre-restore safety backup if existing saves/states are non-empty.
    let mut existing_check = Vec::new();
    collect_regular_files_for_zip(&savedata_dir, "PSP/SAVEDATA", &mut existing_check)?;
    if existing_check.is_empty() {
        collect_regular_files_for_zip(&states_dir, "PSP/PPSSPP_STATE", &mut existing_check)?;
    }

    let pre_restore_backup_path = if !existing_check.is_empty() {
        let safety = backup_psp_saves_with_prefix(home_dir, "all", None, "pre-restore", &[])?;
        Some(safety.backup_path)
    } else {
        None
    };

    // 3. Extract into isolated staging directory inside `backups/.restore-<uuid>/` (RAII Drop guard).
    let staging = StagingDirGuard::create_with_prefix(&backups_dir, ".restore-")?;
    if all_stored {
        for (entry, clean_rel, is_dir) in &validated_entries {
            if *is_dir || clean_rel == PSP_BACKUP_MANIFEST_FILE {
                continue;
            }
            let dest_in_stage = staging.path.join(clean_rel);
            stream_extract_stored_zip_entry(&mut f, file_len, entry, &dest_in_stage)?;
        }
    } else {
        #[cfg(target_os = "linux")]
        {
            drop(f);
            let archive_str = zip_path.to_string_lossy().into_owned();
            let inspection = inspect_archive(&archive_str)?;
            if !inspection.can_extract {
                return Err(CoreError::CommandFailed(
                    inspection
                        .missing_tool_hint
                        .unwrap_or_else(|| "当前系统缺少解压该 ZIP 备份包所需的工具".into()),
                ));
            }
            if inspection.truncated {
                return Err(CoreError::SecurityViolation(
                    "安全策略已拦截：备份包条目列表被截断，无法完整校验所有路径，已拒绝恢复".into(),
                ));
            }
            if inspection.total_entries > MAX_PSP_BACKUP_ENTRIES {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：备份包条目数 ({}) 超过安全上限 ({})",
                    inspection.total_entries, MAX_PSP_BACKUP_ENTRIES
                )));
            }
            if inspection.total_uncompressed_bytes > MAX_PSP_BACKUP_TOTAL_BYTES {
                return Err(CoreError::SecurityViolation(
                    "安全策略已拦截：备份包声明解压体积超过 2 GB 上限".into(),
                ));
            }
            if inspection.tool_name.eq_ignore_ascii_case("unzip") {
                return Err(CoreError::CommandFailed(
                    "安全策略已拦截：当前仅检测到 unzip（无法在解压前可靠拦截符号链接），请安装 bsdtar 或 7z 后再恢复外部 Deflate 备份包".into(),
                ));
            }
            check_extract_free_space(b_free, inspection.total_uncompressed_bytes)?;
            check_extract_free_space(m_free, inspection.total_uncompressed_bytes)?;
            for e in &inspection.entries {
                let _ = validate_psp_backup_entry_rel(&e.path, e.is_dir)?;
            }
            let stage_str = staging.path.to_string_lossy().into_owned();
            let _ = extract_archive_windows_style(&archive_str, "custom", Some(&stage_str), false)?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            return Err(CoreError::UnsupportedPlatform(
                "包含 Deflate 压缩条目的外部 ZIP 仅在 SteamOS / Linux 环境下支持解压恢复".into(),
            ));
        }
    }

    // 4. Walk staged tree (rejecting symlinks & unexpected paths) and atomically write into `memstick/`.
    let mut staged_files: Vec<(String, PathBuf)> = Vec::new();
    collect_staged_restore_files(&staging.path, &staging.path, 0, &mut staged_files)?;
    if staged_files.is_empty() {
        return Err(CoreError::InvalidInput(
            "解压后未找到有效的 PSP 存档文件，未改动现有存档".into(),
        ));
    }

    let mut restored_entries = 0usize;
    for (rel_path, src_file) in staged_files {
        let segs: Vec<&str> = rel_path.split('/').collect();
        if segs.len() < 3 {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：非法的恢复目标路径 '{}'",
                rel_path
            )));
        }
        // Incrementally walk and verify EVERY parent component below `memstick_dir` is a real non-symlink dir!
        let mut parent_cursor = memstick_dir.clone();
        for dir_seg in &segs[..segs.len() - 1] {
            parent_cursor.push(dir_seg);
            match std::fs::symlink_metadata(&parent_cursor) {
                Ok(m) => {
                    if m.file_type().is_symlink() {
                        return Err(CoreError::SecurityViolation(format!(
                            "安全策略已拦截：恢复目标父目录 '{}' 为符号链接，已中止恢复",
                            parent_cursor.display()
                        )));
                    }
                    if !m.is_dir() {
                        return Err(CoreError::SecurityViolation(format!(
                            "安全策略已拦截：恢复目标父路径 '{}' 不是目录",
                            parent_cursor.display()
                        )));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    std::fs::create_dir(&parent_cursor)?;
                }
                Err(e) => return Err(CoreError::Io(e)),
            }
        }
        let canon_parent = std::fs::canonicalize(&parent_cursor)?;
        if !canon_parent.starts_with(&canon_memstick) {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：恢复目标目录 '{}' 超出受管 memstick 范围",
                canon_parent.display()
            )));
        }

        let target = parent_cursor.join(segs[segs.len() - 1]);
        ensure_not_symlink(&target)?;
        let tmp_dest = parent_cursor.join(format!(".restore-{}.tmp", uuid::Uuid::new_v4()));
        let copy_res = (|| -> CoreResult<()> {
            let mut reader = std::fs::File::open(&src_file)?;
            let mut writer = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_dest)?;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                writer.write_all(&buf[..n])?;
            }
            writer.flush()?;
            drop(writer);
            std::fs::rename(&tmp_dest, &target)?;
            Ok(())
        })();
        if let Err(e) = copy_res {
            let _ = std::fs::remove_file(&tmp_dest);
            return Err(e);
        }
        restored_entries += 1;
    }

    let safety_note = if pre_restore_backup_path.is_some() {
        "（已自动先将原有存档安全备份到 backups/）"
    } else {
        ""
    };

    Ok(PspSaveRestoreResult {
        restored_entries,
        pre_restore_backup_path,
        message: format!(
            "已从备份包安全恢复 {} 个 PSP 存档/即时存档文件{}",
            restored_entries, safety_note
        ),
    })
}

/// Restore a validated PSP save ZIP backup into `~/Games/PSP/memstick/`, automatically creating
/// a `pre-restore-*.zip` safety snapshot before overwriting any existing saves.
pub fn restore_psp_saves_backup(
    backup_path: &str,
    confirmed: bool,
) -> CoreResult<PspSaveRestoreResult> {
    let home = resolve_home_dir();
    restore_psp_saves_backup_with_home(&home, backup_path, confirmed)
}

/// Core testable implementation of `delete_psp_savestate` moving `.ppst` (+ optional `.jpg`) to XDG Trash.
pub fn delete_psp_savestate_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    state_path: &str,
) -> CoreResult<String> {
    let trimmed = state_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r')
    {
        return Err(CoreError::InvalidInput("即时存档路径无效".into()));
    }
    let candidate = PathBuf::from(trimmed);
    let meta = std::fs::symlink_metadata(&candidate).map_err(|_| {
        CoreError::NotFound(format!("找不到即时存档文件：{}", candidate.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝删除符号链接或非普通文件：{}",
            candidate.display()
        )));
    }
    let is_ppst = candidate
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ppst"));
    if !is_ppst {
        return Err(CoreError::SecurityViolation(
            "仅允许删除 PPSSPP_STATE 目录下的 .ppst 即时存档文件".into(),
        ));
    }

    let states_dir = psp_states_dir_with_home(home_dir);
    let canon_states = std::fs::canonicalize(&states_dir).map_err(|_| {
        CoreError::NotFound(format!("即时存档目录不存在：{}", states_dir.display()))
    })?;
    let canon_target = std::fs::canonicalize(&candidate)?;
    if !canon_target.starts_with(&canon_states) || canon_target == canon_states {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：文件 '{}' 不在受管的 PPSSPP_STATE 目录内",
            canon_target.display()
        )));
    }

    let mut to_trash = vec![canon_target.to_string_lossy().into_owned()];
    // Also trash companion PPSSPP screenshot thumbnail (`<stem>.jpg`) if present and contained.
    let companion_jpg = canon_target.with_extension("jpg");
    if let Ok(jm) = std::fs::symlink_metadata(&companion_jpg) {
        if !jm.file_type().is_symlink() && jm.is_file() {
            if let Ok(canon_jpg) = std::fs::canonicalize(&companion_jpg) {
                if canon_jpg.starts_with(&canon_states) && canon_jpg != canon_states {
                    to_trash.push(canon_jpg.to_string_lossy().into_owned());
                }
            }
        }
    }

    let trash_res = trash_entries_with_roots(&to_trash, home_dir, xdg_data_home)?;
    if trash_res.trashed_count == 0 {
        let detail = if trash_res.errors.is_empty() {
            "移入回收站未生效".to_string()
        } else {
            trash_res.errors.join("；")
        };
        return Err(CoreError::CommandFailed(format!(
            "将即时存档移入回收站失败：{}",
            detail
        )));
    }

    let leaf = canon_target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| trimmed.to_string());
    Ok(format!(
        "已将即时存档「{}」{}移入系统回收站",
        leaf,
        if to_trash.len() > 1 { "及缩略图" } else { "" }
    ))
}

/// Move a validated `.ppst` savestate (and optional companion `.jpg`) inside `PPSSPP_STATE/` to Trash.
pub fn delete_psp_savestate(state_path: &str) -> CoreResult<String> {
    let home = resolve_home_dir();
    let xdg_owned = std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    delete_psp_savestate_with_roots(&home, xdg_owned.as_deref(), state_path)
}

/// Open a native KDE (`kdialog`) or GTK (`zenity`) file picker for selecting a PSP backup `.zip`.
pub fn pick_psp_backup_zip() -> CoreResult<Option<String>> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let backups = psp_backups_dir_with_home(&home);
        let start_dir = if backups.is_dir() {
            backups
        } else if psp_root_dir_with_home(&home).is_dir() {
            psp_root_dir_with_home(&home)
        } else {
            home
        };
        let start_str = start_dir.to_string_lossy().into_owned();

        let kd = host_command("kdialog")
            .args([
                "--title",
                "选择 PSP 存档备份包 (.zip) - LinDeck",
                "--getopenfilename",
                &start_str,
                "*.zip *.ZIP|PSP 存档备份包 (.zip)",
            ])
            .output();
        if let Ok(out) = kd {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        let zn = host_command("zenity")
            .args([
                "--file-selection",
                "--title=选择 PSP 存档备份包 (.zip) - LinDeck",
                "--file-filter=PSP 存档备份包 (.zip) | *.zip *.ZIP",
                &format!("--filename={}/", start_str.trim_end_matches('/')),
            ])
            .output();
        if let Ok(out) = zn {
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
        Err(CoreError::UnsupportedPlatform(
            "原生文件选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

fn is_psp_disc_extension(ext_lower: &str) -> bool {
    PSP_DISC_EXTENSIONS.contains(&ext_lower)
}

fn is_psp_archive_extension(ext_lower: &str) -> bool {
    PSP_ARCHIVE_EXTENSIONS.contains(&ext_lower)
}

fn clean_psp_filename_title(path: &Path, roms_root: Option<&Path>) -> String {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("PSP Game");
    let raw_stem = if file_name.eq_ignore_ascii_case("EBOOT.PBP") {
        // For `roms/<GameFolder>/EBOOT.PBP`, prefer the parent folder name over generic "EBOOT".
        path.parent()
            .filter(|p| roms_root.map(|r| *p != r).unwrap_or(true))
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("EBOOT")
    } else {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name)
    };

    let cleaned = raw_stem
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        file_name.to_string()
    } else {
        cleaned
    }
}

// ==================== Launch Options Shell-Quote Escaping & Parsing ====================

/// Escape a file path for placement inside double quotes (`"..."`) in Steam `LaunchOptions`.
/// Rejects control characters and Steam's `%command%` placeholder, and escapes `\`, `"`, `$`,
/// and backtick so Steam's shell wrapper never expands variables or executes subshells.
pub fn escape_steam_launch_arg_double_quoted(raw: &str) -> CoreResult<String> {
    if raw.is_empty() {
        return Err(CoreError::InvalidInput("启动参数路径不能为空".into()));
    }
    if raw.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "启动参数路径包含非法控制字符".into(),
        ));
    }
    if raw.to_ascii_lowercase().contains("%command%") {
        return Err(CoreError::SecurityViolation(
            "启动参数路径不允许包含 Steam 保留占位符 %command%".into(),
        ));
    }
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' | '"' | '$' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Build per-game Steam `LaunchOptions` (`--fullscreen --pause-menu-exit "<escaped_path>"`).
pub fn build_per_game_launch_options(game_path: &Path) -> CoreResult<String> {
    let raw = game_path.to_string_lossy();
    let escaped = escape_steam_launch_arg_double_quoted(&raw)?;
    Ok(format!("--fullscreen --pause-menu-exit \"{}\"", escaped))
}

fn tokenize_shell_args(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' {
                if let Some(&next) = chars.peek() {
                    if matches!(next, '\\' | '"' | '$' | '`') {
                        current.push(chars.next().unwrap());
                    } else {
                        current.push('\\');
                    }
                } else {
                    current.push('\\');
                }
            } else {
                current.push(ch);
            }
            continue;
        }

        match ch {
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_single = true;
                in_token = true;
            }
            '"' => {
                in_double = true;
                in_token = true;
            }
            '\\' => {
                in_token = true;
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            other => {
                in_token = true;
                current.push(other);
            }
        }
    }

    if in_token {
        tokens.push(current);
    }
    tokens
}

/// Extract a per-game PSP disc path from PPSSPP `LaunchOptions`, if present.
/// Returns `None` for console-mode shortcuts (e.g. `"--fullscreen"`).
pub fn extract_game_path_from_launch_options(launch_options: &str) -> Option<String> {
    let tokens = tokenize_shell_args(launch_options);
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        if matches!(
            tok,
            "--memstick" | "--state" | "--log" | "--root" | "--graphics" | "-r" | "-i"
        ) {
            i += 2;
            continue;
        }
        if tok.starts_with('-') || tok == "%command%" {
            i += 1;
            continue;
        }
        let ext = Path::new(tok)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if is_psp_disc_extension(&ext) {
            return Some(tok.to_string());
        }
        i += 1;
    }
    None
}

// ==================== Path Containment & Game Scanner ====================

/// Strictly validate that `raw_path` refers to an existing regular non-symlink PSP disc image
/// strictly inside `roms_dir` (preventing arbitrary file read/launch/delete escapes).
pub fn validate_psp_game_path_contained(raw_path: &str, roms_dir: &Path) -> CoreResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("PSP 游戏文件路径不能为空".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "文件路径包含非法控制字符".into(),
        ));
    }

    let candidate = PathBuf::from(trimmed);
    let meta = std::fs::symlink_metadata(&candidate).map_err(|_| {
        CoreError::NotFound(format!("找不到 PSP 游戏文件：{}", candidate.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝操作符号链接或非普通文件：{}",
            candidate.display()
        )));
    }

    let ext = candidate
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !is_psp_disc_extension(&ext) {
        return Err(CoreError::SecurityViolation(format!(
            "仅允许操作受支持的 PSP 游戏镜像（.iso/.cso/.chd/.pbp）：{}",
            candidate.display()
        )));
    }

    let canon_roms = std::fs::canonicalize(roms_dir).map_err(|_| {
        CoreError::NotFound(format!("PSP 游戏目录不存在：{}", roms_dir.display()))
    })?;
    let canon_target = std::fs::canonicalize(&candidate)?;

    if !canon_target.starts_with(&canon_roms) || canon_target == canon_roms {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：文件 '{}' 不在受管的 PSP 游戏目录 '{}' 内",
            canon_target.display(),
            canon_roms.display()
        )));
    }

    Ok(canon_target)
}

fn shortcut_exe_clean(entry: &SteamShortcutEntry) -> &str {
    let u = entry.exe_unquoted.trim();
    if !u.is_empty() {
        u
    } else {
        entry.exe.trim().trim_matches('"')
    }
}

/// Strictly determine whether a Steam Non-Steam shortcut is owned and managed by LinDeck's PSP Hub.
///
/// Returns `true` ONLY when:
/// - `entry` is NOT a Windows `.exe` shortcut, AND
/// - Either `entry`'s executable matches LinDeck's `launch-ppsspp.sh` wrapper (direct/canonical
///   path or exact filename `launch-ppsspp.sh` inside LinDeck's data dir),
/// - OR `entry` carries BOTH the `"LinDeck"` tag AND (`"PSP"` or `"Emulator"`) tag.
pub fn is_lindeck_managed_psp_shortcut(entry: &SteamShortcutEntry, wrapper_path: &Path) -> bool {
    let exe_str = shortcut_exe_clean(entry);
    let exe_lower = exe_str.to_ascii_lowercase();
    // Never classify Windows `.exe` emulators (e.g. PPSSPPWindows64.exe under Proton) as native Linux PPSSPP.
    if exe_lower.ends_with(".exe") {
        return false;
    }

    if !exe_str.is_empty() {
        let exe_p = Path::new(exe_str);
        if exe_p == wrapper_path {
            return true;
        }
        if let (Ok(ce), Ok(cw)) = (std::fs::canonicalize(exe_p), std::fs::canonicalize(wrapper_path))
        {
            if ce == cw {
                return true;
            }
        }
        let is_wrapper_leaf = exe_p
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("launch-ppsspp.sh"));
        if is_wrapper_leaf {
            if let (Some(ep), Some(wp)) = (exe_p.parent(), wrapper_path.parent()) {
                if ep == wp || canonical_or_self(ep) == canonical_or_self(wp) {
                    return true;
                }
            }
            let slash_norm = exe_lower.replace('\\', "/");
            if slash_norm.contains("/lindeck/emulators/ppsspp/launch-ppsspp.sh") {
                return true;
            }
        }
    }

    let has_lindeck = entry.tags.iter().any(|t| t.eq_ignore_ascii_case("lindeck"));
    let has_psp_or_emu = entry
        .tags
        .iter()
        .any(|t| t.eq_ignore_ascii_case("psp") || t.eq_ignore_ascii_case("emulator"));
    has_lindeck && has_psp_or_emu
}

/// Detect an unmanaged / external native Linux PPSSPP shortcut (e.g. `/opt/PPSSPP/PPSSPPSDL`
/// or Flatpak `org.ppsspp.PPSSPP`) that is NOT owned by LinDeck. Windows `.exe` entries are excluded.
pub fn is_external_ppsspp_shortcut(entry: &SteamShortcutEntry, wrapper_path: &Path) -> bool {
    let exe_str = shortcut_exe_clean(entry);
    let exe_lower = exe_str.to_ascii_lowercase();
    if exe_lower.ends_with(".exe") {
        return false;
    }
    if is_lindeck_managed_psp_shortcut(entry, wrapper_path) {
        return false;
    }
    let opts_lower = entry.launch_options.to_ascii_lowercase();
    if exe_lower.contains("ppsspp") || exe_lower.contains("org.ppsspp.ppsspp") {
        return true;
    }
    if exe_lower.contains("flatpak") && opts_lower.contains("org.ppsspp.ppsspp") {
        return true;
    }
    false
}

fn canonical_or_self(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// ==================== Multi-Library & MicroSD / TF Card Discovery ====================

/// Discover mounted microSD / external removable storage roots under `/run/media/<user>/*` and
/// `/run/media/*` on Linux (skipping hidden entries, symlinks, non-dirs, and POSIX root `/`).
#[cfg(target_os = "linux")]
pub fn discover_psp_microsd_mounts_linux() -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    for base in [Path::new("/run/media"), Path::new("/media")] {
        let Ok(base_meta) = std::fs::symlink_metadata(base) else {
            continue;
        };
        if !base_meta.is_dir() {
            continue;
        }
        let base_dev = base_meta.dev();
        let Ok(rd) = std::fs::read_dir(base) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            // Strictly require a distinct filesystem device (`st_dev`) so stale unmounted
            // directories on tmpfs/rootfs (e.g. `/run/media/mmcblk0p1` or `/run/media/sdeck`)
            // are NEVER misclassified as mounted removable storage.
            if meta.dev() != base_dev {
                if let Ok(canon) = std::fs::canonicalize(&p) {
                    if canon != Path::new("/") && seen.insert(canon.clone()) {
                        out.push(canon);
                    }
                }
                continue;
            }

            // `/run/media/<user>/<mount_label>` layout (udisks2 / SteamOS 3.5+)
            let user_dir_dev = meta.dev();
            if let Ok(sub_rd) = std::fs::read_dir(&p) {
                for sub in sub_rd.flatten() {
                    let sp = sub.path();
                    let sub_name = sub.file_name().to_string_lossy().into_owned();
                    if sub_name.starts_with('.') {
                        continue;
                    }
                    let Ok(sub_meta) = std::fs::symlink_metadata(&sp) else {
                        continue;
                    };
                    if sub_meta.file_type().is_symlink() || !sub_meta.is_dir() {
                        continue;
                    }
                    if sub_meta.dev() == user_dir_dev {
                        continue;
                    }
                    if let Ok(canon) = std::fs::canonicalize(&sp) {
                        if canon != Path::new("/") && seen.insert(canon.clone()) {
                            out.push(canon);
                        }
                    }
                }
            }
        }
    }

    out.sort();
    out
}

#[cfg(not(target_os = "linux"))]
pub fn discover_psp_microsd_mounts_linux() -> Vec<PathBuf> {
    Vec::new()
}

fn is_forbidden_psp_system_path(path: &Path) -> bool {
    let s = path.to_string_lossy().replace('\\', "/");
    let norm = s.trim_end_matches('/');
    if norm.is_empty() || norm == "/" || norm == "/var" {
        return true;
    }
    // Note: intentionally list explicit `/var/*` system subdirs (NOT broad `/var`) so immutable
    // distros where `$HOME` lives under `/var/home/<user>` (Bazzite / Fedora Silverblue / Kinoite)
    // are never falsely blocked!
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

/// Strictly validate that a user-provided directory path is non-symlink, free of `..` / control
/// chars, not a forbidden system dir, and lives inside `$HOME` (excluding `$HOME` itself and
/// optionally `~/Games/PSP/memstick`) or inside an existing mounted removable media root.
fn resolve_non_symlink_dir_under_roots(
    raw: &str,
    home_dir: &Path,
    media_roots: &[PathBuf],
    disallow_memstick: bool,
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
    } else if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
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
    if is_forbidden_psp_system_path(&expanded) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝使用系统目录 '{}'",
            expanded.display()
        )));
    }

    // Find the deepest existing ancestor by popping tail components from the end,
    // avoiding OS-level root/prefix pitfalls (Windows `\\?\C:`, immutable distros `/home -> /var/home`).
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
            Err(e) => {
                return Err(CoreError::Io(e));
            }
        }
    }
    tail_segments.reverse();

    let canon_existing = std::fs::canonicalize(&existing_prefix)?;
    let mut resolved = canon_existing.clone();
    for seg in &tail_segments {
        resolved.push(seg);
    }

    if is_forbidden_psp_system_path(&resolved) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：解析后的目录位于受保护系统路径 '{}'",
            resolved.display()
        )));
    }

    let canon_home = std::fs::canonicalize(home_dir).unwrap_or_else(|_| home_dir.to_path_buf());
    let inside_home = resolved.starts_with(&canon_home) && resolved != canon_home;

    // For removable media, require the mount root ITSELF to already exist (never create ghost folders on tmpfs!).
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

    // Walk the NON-canonicalized `existing_prefix` relative to the raw (or canonical) allowed root
    // so intermediate symlinks inside `$HOME` or removable media are caught before canonicalization hides them.
    let raw_rel_opt = existing_prefix
        .strip_prefix(&matched_raw_base)
        .ok()
        .map(|rel| (matched_raw_base.clone(), rel.to_path_buf()))
        .or_else(|| {
            existing_prefix
                .strip_prefix(&matched_canon_base)
                .ok()
                .map(|rel| (matched_canon_base.clone(), rel.to_path_buf()))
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
        // `existing_prefix` only landed inside the allowed root via an external alias; verify no
        // symlink component was traversed anywhere along `existing_prefix`.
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

    if disallow_memstick {
        let memstick_canon = canonical_or_self(&psp_memstick_dir_with_home(home_dir));
        if resolved == memstick_canon || resolved.starts_with(&memstick_canon) {
            return Err(CoreError::InvalidInput(
                "请勿将 PSP 存档配置目录 (memstick) 设为游戏镜像库目录".into(),
            ));
        }
    }

    Ok(resolved)
}

fn load_psp_libraries_config(db: &Database) -> CoreResult<PspRomLibrariesConfig> {
    db.get_kv::<PspRomLibrariesConfig>(PSP_LIBRARIES_KV_KEY)
}

fn make_library_id(kind: &str, path: &Path) -> String {
    if kind == "internal" {
        return "internal".into();
    }
    let norm = path.to_string_lossy().replace('\\', "/");
    let mut crc = Crc32Hasher::new();
    crc.update(norm.as_bytes());
    format!("{}-{:08x}", kind, crc.finalize())
}

fn resolve_microsd_roms_candidates(mount_root: &Path) -> Vec<(PathBuf, String)> {
    let mount_name = mount_root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "microSD".into());

    let lindeck_roms = mount_root.join("Games").join("PSP").join("roms");
    let emudeck_roms = mount_root.join("Emulation").join("roms").join("psp");

    let mut out = Vec::new();
    let lindeck_exists = lindeck_roms.is_dir();
    let emudeck_exists = emudeck_roms.is_dir();

    if lindeck_exists {
        out.push((lindeck_roms, format!("microSD · {}", mount_name)));
        if emudeck_exists {
            out.push((emudeck_roms, format!("microSD · {} (EmuDeck)", mount_name)));
        }
    } else if emudeck_exists {
        out.push((emudeck_roms, format!("microSD · {} (EmuDeck)", mount_name)));
    } else {
        out.push((lindeck_roms, format!("microSD · {}", mount_name)));
    }

    out
}

/// Build the full list of PSP ROM libraries (`internal`, auto-discovered `microsd`, and `custom`),
/// returning `(libraries, effective_active_roms_dir, optional_unmounted_fallback_warning)`.
pub fn build_psp_rom_libraries_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
) -> CoreResult<(Vec<PspRomLibraryDir>, String, Option<String>)> {
    let cfg = load_psp_libraries_config(db)?;
    let internal_roms = psp_roms_dir_with_home(home_dir);
    let internal_canon = canonical_or_self(&internal_roms);
    let (int_total, int_free) = statvfs_nearest_existing_bytes(&internal_roms);

    let mut libraries: Vec<PspRomLibraryDir> = Vec::new();
    let mut seen_canon: HashSet<PathBuf> = HashSet::new();

    seen_canon.insert(internal_canon.clone());
    libraries.push(PspRomLibraryDir {
        id: "internal".into(),
        label: "内置存储 (~/Games/PSP/roms)".into(),
        path: internal_roms.to_string_lossy().into_owned(),
        kind: "internal".into(),
        mounted: true,
        exists: internal_roms.is_dir(),
        is_active_import: false,
        free_bytes: int_free,
        total_bytes: int_total,
        game_count: 0,
    });

    for mount in media_roots {
        if !mount.is_dir() {
            continue;
        }
        let (sd_total, sd_free) = statvfs_nearest_existing_bytes(mount);
        for (roms_path, label) in resolve_microsd_roms_candidates(mount) {
            let canon = canonical_or_self(&roms_path);
            if !seen_canon.insert(canon) {
                continue;
            }
            libraries.push(PspRomLibraryDir {
                id: make_library_id("microsd", &roms_path),
                label,
                path: roms_path.to_string_lossy().into_owned(),
                kind: "microsd".into(),
                mounted: true,
                exists: roms_path.is_dir(),
                is_active_import: false,
                free_bytes: sd_free,
                total_bytes: sd_total,
                game_count: 0,
            });
        }
    }

    for raw_custom in &cfg.custom_dirs {
        let trimmed = raw_custom.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        let sym_meta = std::fs::symlink_metadata(&p).ok();
        let is_symlink_leaf = sym_meta
            .as_ref()
            .is_some_and(|m| m.file_type().is_symlink());
        let slash_str = trimmed.replace('\\', "/");
        let is_media_path =
            slash_str.starts_with("/run/media/") || slash_str.starts_with("/media/");

        let validation_res = if sym_meta.is_some() || is_media_path {
            Some(resolve_non_symlink_dir_under_roots(
                trimmed,
                home_dir,
                media_roots,
                true,
            ))
        } else {
            None
        };
        let security_rejected = is_symlink_leaf
            || matches!(validation_res, Some(Err(CoreError::SecurityViolation(_))));

        let dedup_key = if security_rejected {
            p.clone()
        } else {
            canonical_or_self(&p)
        };
        if !seen_canon.insert(dedup_key) {
            continue;
        }

        let (exists, mounted) = if security_rejected {
            (false, false)
        } else {
            let ex = sym_meta
                .as_ref()
                .is_some_and(|m| !m.file_type().is_symlink() && m.is_dir());
            let mt = if is_media_path {
                matches!(validation_res, Some(Ok(_)))
                    && (ex || media_roots.iter().any(|m| m.is_dir() && p.starts_with(m)))
            } else {
                ex && matches!(validation_res, Some(Ok(_)))
            };
            (ex, mt)
        };
        let (c_total, c_free) = if mounted {
            statvfs_nearest_existing_bytes(&p)
        } else {
            (0, 0)
        };
        let leaf = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| trimmed.to_string());
        libraries.push(PspRomLibraryDir {
            id: make_library_id("custom", &p),
            label: format!("自定义目录 · {}", leaf),
            path: trimmed.to_string(),
            kind: "custom".into(),
            mounted,
            exists,
            is_active_import: false,
            free_bytes: c_free,
            total_bytes: c_total,
            game_count: 0,
        });
    }

    let mut fallback_warning: Option<String> = None;
    let mut active_idx: usize = 0;

    if let Some(ref raw_active) = cfg.active_import_dir {
        let trimmed = raw_active.trim();
        if !trimmed.is_empty() {
            let active_canon = canonical_or_self(Path::new(trimmed));
            if let Some(pos) = libraries.iter().position(|lib| {
                lib.mounted
                    && (Path::new(&lib.path) == Path::new(trimmed)
                        || canonical_or_self(Path::new(&lib.path)) == active_canon)
            }) {
                active_idx = pos;
            } else {
                fallback_warning = Some(format!(
                    "此前设为默认导入目录的存储路径 '{}' 当前未挂载或不可访问，已自动回退到内置存储 ~/Games/PSP/roms",
                    trimmed
                ));
            }
        }
    }

    if let Some(active_lib) = libraries.get_mut(active_idx) {
        active_lib.is_active_import = true;
    }
    let active_roms_dir = libraries
        .get(active_idx)
        .map(|l| l.path.clone())
        .unwrap_or_else(|| internal_roms.to_string_lossy().into_owned());

    Ok((libraries, active_roms_dir, fallback_warning))
}

fn validate_psp_game_path_in_libraries(
    raw_path: &str,
    libraries: &[PspRomLibraryDir],
) -> CoreResult<(PathBuf, PspRomLibraryDir)> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("PSP 游戏文件路径不能为空".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "文件路径包含非法控制字符".into(),
        ));
    }

    let candidate = PathBuf::from(trimmed);
    let meta = std::fs::symlink_metadata(&candidate).map_err(|_| {
        CoreError::NotFound(format!("找不到 PSP 游戏文件：{}", candidate.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝操作符号链接或非普通文件：{}",
            candidate.display()
        )));
    }

    let ext = candidate
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !is_psp_disc_extension(&ext) {
        return Err(CoreError::SecurityViolation(format!(
            "仅允许操作受支持的 PSP 游戏镜像（.iso/.cso/.chd/.pbp）：{}",
            candidate.display()
        )));
    }

    let canon_target = std::fs::canonicalize(&candidate)?;
    for lib in libraries {
        if !lib.mounted || !lib.exists {
            continue;
        }
        let Ok(canon_lib) = std::fs::canonicalize(&lib.path) else {
            continue;
        };
        if canon_target.starts_with(&canon_lib) && canon_target != canon_lib {
            return Ok((canon_target, lib.clone()));
        }
    }

    Err(CoreError::SecurityViolation(format!(
        "安全策略已拦截：文件 '{}' 不在任何已挂载的受管 PSP 游戏库目录内",
        canon_target.display()
    )))
}

fn scan_psp_games_in_library(
    lib: &PspRomLibraryDir,
    per_game_shortcuts: &HashMap<PathBuf, (u32, u64)>,
    global_seen: &mut HashSet<PathBuf>,
) -> Vec<PspGameEntry> {
    let roms_dir = Path::new(&lib.path);
    let non_symlink_dir = std::fs::symlink_metadata(roms_dir)
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false);
    if !lib.mounted || !lib.exists || !non_symlink_dir {
        return Vec::new();
    }

    let mut games: Vec<PspGameEntry> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(roms_dir.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                || name.ends_with(".part")
                || name.starts_with(".extract-")
                || name.starts_with(".migrate-")
            {
                continue;
            }

            if meta.is_dir() {
                if depth + 1 < MAX_ROM_SCAN_DEPTH {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !is_psp_disc_extension(&ext) {
                continue;
            }

            let canon = canonical_or_self(&p);
            if !global_seen.insert(canon.clone()) {
                continue;
            }

            let (sfo_title, disc_id) = read_psp_metadata(&p);
            let title = sfo_title.unwrap_or_else(|| clean_psp_filename_title(&p, Some(roms_dir)));

            let matched_sc = per_game_shortcuts
                .get(&canon)
                .or_else(|| per_game_shortcuts.get(&p))
                .copied();

            games.push(PspGameEntry {
                file_name: name,
                path: p.to_string_lossy().into_owned(),
                format: ext.to_ascii_uppercase(),
                size_bytes: meta.len(),
                title,
                disc_id,
                steam_shortcut_appid: matched_sc.map(|(appid, _)| appid),
                steam_uri: matched_sc.map(|(_, rgid)| format!("steam://rungameid/{}", rgid)),
                library_id: lib.id.clone(),
                library_label: lib.label.clone(),
                library_kind: lib.kind.clone(),
            });
        }
    }

    games
}

fn scan_psp_games_across_libraries(
    libraries: &mut [PspRomLibraryDir],
    per_game_shortcuts: &HashMap<PathBuf, (u32, u64)>,
) -> Vec<PspGameEntry> {
    let mut all_games = Vec::new();
    let mut global_seen: HashSet<PathBuf> = HashSet::new();

    for lib in libraries.iter_mut() {
        let found = scan_psp_games_in_library(lib, per_game_shortcuts, &mut global_seen);
        lib.game_count = found.len();
        all_games.extend(found);
    }

    all_games.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
            .then_with(|| a.file_name.cmp(&b.file_name))
            .then_with(|| a.path.cmp(&b.path))
    });
    all_games
}

// ==================== Hardened Archive Extraction, Local Picker & Importer ====================

struct StagingDirGuard {
    path: PathBuf,
}

impl StagingDirGuard {
    fn create_in(parent: &Path) -> CoreResult<Self> {
        Self::create_with_prefix(parent, ".extract-")
    }

    fn create_with_prefix(parent: &Path, prefix: &str) -> CoreResult<Self> {
        std::fs::create_dir_all(parent)?;
        let path = parent.join(format!("{}{}", prefix, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn detect_psp_archive_ext_by_name_or_magic(path: &Path) -> CoreResult<&'static str> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "zip" => return Ok("zip"),
        "7z" => return Ok("7z"),
        "rar" => return Ok("rar"),
        _ => {}
    }

    // Fallback: detect archive magic bytes when called on a `.part` staging file (e.g. from Pure-LAN QR Drop).
    let mut f = std::fs::File::open(path)?;
    let mut magic = [0u8; 8];
    let n = f.read(&mut magic)?;
    let head = &magic[..n];
    if head.len() >= 4
        && (head.starts_with(b"PK\x03\x04")
            || head.starts_with(b"PK\x05\x06")
            || head.starts_with(b"PK\x07\x08"))
    {
        Ok("zip")
    } else if head.len() >= 6 && head.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        Ok("7z")
    } else if head.len() >= 7 && head.starts_with(b"Rar!\x1A\x07") {
        Ok("rar")
    } else {
        Err(CoreError::InvalidInput(format!(
            "不支持的压缩包格式（仅支持 .zip / .7z / .rar）：{}",
            path.display()
        )))
    }
}

fn collect_extracted_psp_images(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, String)>,
) {
    if depth > 8 {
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
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let trimmed_name = name.trim();
        if trimmed_name.is_empty()
            || trimmed_name.starts_with('.')
            || trimmed_name == "__MACOSX"
        {
            continue;
        }
        if meta.is_dir() {
            collect_extracted_psp_images(root, &p, depth + 1, out);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !is_psp_disc_extension(&ext) {
            continue;
        }

        // If `SomeGame/EBOOT.PBP` was packaged inside a named folder, preserve the folder name
        // as `<SomeGame>.pbp` so multiple EBOOTs stay distinguishable in `roms/`.
        let desired_name = if trimmed_name.eq_ignore_ascii_case("EBOOT.PBP") {
            p.parent()
                .filter(|parent| *parent != root)
                .and_then(|parent| parent.file_name())
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|folder| !folder.is_empty() && !folder.starts_with('.'))
                .and_then(|folder| validate_single_entry_name(&format!("{}.pbp", folder)).ok())
                .unwrap_or_else(|| trimmed_name.to_string())
        } else {
            trimmed_name.to_string()
        };

        if let Ok(safe_name) = validate_single_entry_name(&desired_name) {
            if !safe_name.starts_with('.') {
                out.push((p, safe_name));
            }
        }
    }
}

/// Pick a non-colliding filename inside `roms_dir` without clobbering existing files or dangling symlinks.
fn resolve_unique_roms_dest(roms_dir: &Path, desired_name: &str) -> PathBuf {
    let direct = roms_dir.join(desired_name);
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

    for idx in 1..=9999usize {
        let candidate = roms_dir.join(format!("{} ({}){}", stem, idx, ext));
        if !candidate.exists() && std::fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }

    roms_dir.join(format!("{} ({}){}", stem, uuid::Uuid::new_v4().simple(), ext))
}

fn check_extract_free_space(free_bytes: u64, uncompressed_bytes: u64) -> CoreResult<()> {
    let required = uncompressed_bytes.saturating_add(EXTRACT_DISK_HEADROOM_BYTES);
    if free_bytes > 0 && free_bytes < required {
        return Err(CoreError::InvalidInput(format!(
            "目标磁盘剩余空间不足（当前可用约 {} MB，解压至少需要约 {} MB + 64 MB 安全余量），已取消解压",
            free_bytes / (1024 * 1024),
            uncompressed_bytes / (1024 * 1024)
        )));
    }
    Ok(())
}

/// Hardened PSP archive extractor shared by both local import and Pure-LAN QR Drop.
///
/// 1. Pre-inspects via `crate::core::archive::inspect_archive` (Zip-Slip, symlink, device-node,
///    and zip-bomb guards) and fails fast if 0 valid PSP disc images exist.
/// 2. Extracts into `roms_dir/.extract-<uuid>/out/` (unconditionally cleaned by RAII Drop guard).
/// 3. Moves ONLY regular non-symlink `.iso`/`.cso`/`.chd`/`.pbp` files into `roms_dir` using
///    non-colliding filenames, returning the list of saved filenames.
pub fn extract_psp_archive_into_roms(
    archive_path: &Path,
    roms_dir: &Path,
) -> CoreResult<Vec<String>> {
    let meta = std::fs::symlink_metadata(archive_path).map_err(|_| {
        CoreError::NotFound(format!("找不到压缩包：{}", archive_path.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝解压符号链接或非普通文件：{}",
            archive_path.display()
        )));
    }

    let detected_ext = detect_psp_archive_ext_by_name_or_magic(archive_path)?;
    let staging = StagingDirGuard::create_in(roms_dir)?;
    let extract_out_dir = staging.path.join("out");
    std::fs::create_dir_all(&extract_out_dir)?;

    // Ensure the path passed to `archive::inspect_archive` carries a recognized `.zip`/`.7z`/`.rar`
    // extension even when invoked on a `.part` staging file from Pure-LAN QR Drop.
    let current_ext = archive_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let archive_for_tools: PathBuf = if is_psp_archive_extension(&current_ext) {
        archive_path.to_path_buf()
    } else {
        let aliased = staging.path.join(format!("upload.{}", detected_ext));
        if std::fs::hard_link(archive_path, &aliased).is_err() {
            std::fs::copy(archive_path, &aliased)?;
        }
        aliased
    };
    let archive_str = archive_for_tools.to_string_lossy().into_owned();

    // 1. Pre-inspect archive with full Zip-Slip / symlink / bomb validation
    let inspection = inspect_archive(&archive_str)?;
    if !inspection.can_extract {
        return Err(CoreError::CommandFailed(
            inspection
                .missing_tool_hint
                .unwrap_or_else(|| "当前系统缺少解压该压缩包所需的工具".into()),
        ));
    }

    if !inspection.truncated {
        let has_psp_image = inspection.entries.iter().any(|e| {
            !e.is_dir
                && !e.name.trim().starts_with('.')
                && Path::new(e.name.trim())
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|ext| is_psp_disc_extension(&ext.to_ascii_lowercase()))
                    .unwrap_or(false)
        });
        if !has_psp_image {
            return Err(CoreError::InvalidInput(
                "压缩包内未找到有效的 PSP 游戏镜像（.iso / .cso / .chd / .pbp），已取消解压"
                    .into(),
            ));
        }
    }

    // Verify sufficient disk space for declared uncompressed size + 64 MiB safety headroom before extracting
    let (_total_disk, free_disk) = statvfs_nearest_existing_bytes(roms_dir);
    check_extract_free_space(free_disk, inspection.total_uncompressed_bytes)?;

    // 2. Extract into isolated staging directory inside `roms_dir`
    let extract_out_str = extract_out_dir.to_string_lossy().into_owned();
    let _ = extract_archive_windows_style(&archive_str, "custom", Some(&extract_out_str), false)?;

    // 3. Move ONLY regular non-symlink `.iso`/`.cso`/`.chd`/`.pbp` files into `roms_dir`
    let mut found: Vec<(PathBuf, String)> = Vec::new();
    collect_extracted_psp_images(&extract_out_dir, &extract_out_dir, 0, &mut found);
    if found.is_empty() {
        return Err(CoreError::InvalidInput(
            "压缩包解压后未发现有效的 PSP 游戏镜像（.iso / .cso / .chd / .pbp）".into(),
        ));
    }

    found.sort_by(|a, b| a.1.cmp(&b.1));
    let mut saved_names = Vec::with_capacity(found.len());
    {
        let _dest_guard = roms_dest_lock().lock();
        for (src_file, safe_name) in found {
            let dest = resolve_unique_roms_dest(roms_dir, &safe_name);
            ensure_not_symlink(&dest)?;
            std::fs::rename(&src_file, &dest)?;
            let saved_leaf = dest
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(safe_name);
            saved_names.push(saved_leaf);
        }
    }

    Ok(saved_names)
}

/// Open a native KDE (`kdialog`) or GTK (`zenity`) multi-file picker for PSP images & archives.
pub fn pick_psp_game_files() -> CoreResult<Vec<String>> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let downloads = home.join("Downloads");
        let start_dir = if downloads.is_dir() {
            downloads
        } else {
            home
        };
        let start_str = start_dir.to_string_lossy().into_owned();

        let kd = host_command("kdialog")
            .args([
                "--title",
                "选择 PSP 游戏镜像或压缩包 - LinDeck",
                "--multiple",
                "--separate-output",
                "--getopenfilename",
                &start_str,
                "*.iso *.ISO *.cso *.CSO *.chd *.CHD *.pbp *.PBP *.zip *.ZIP *.7z *.7Z *.rar *.RAR|PSP 游戏镜像与压缩包 (.iso .cso .chd .pbp .zip .7z .rar)",
            ])
            .output();
        if let Ok(out) = kd {
            if out.status.success() {
                let picked: Vec<String> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                return Ok(picked);
            }
            if out.status.code() == Some(1) {
                return Ok(Vec::new());
            }
        }

        let zn = host_command("zenity")
            .args([
                "--file-selection",
                "--multiple",
                "--separator=\n",
                "--title=选择 PSP 游戏镜像或压缩包 - LinDeck",
                "--file-filter=PSP 游戏与压缩包 | *.iso *.ISO *.cso *.CSO *.chd *.CHD *.pbp *.PBP *.zip *.ZIP *.7z *.7Z *.rar *.RAR",
                &format!("--filename={}/", start_str.trim_end_matches('/')),
            ])
            .output();
        if let Ok(out) = zn {
            if out.status.success() {
                let picked: Vec<String> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                return Ok(picked);
            }
            if out.status.code() == Some(1) {
                return Ok(Vec::new());
            }
        }

        Err(CoreError::UnsupportedPlatform(
            "未检测到系统文件选择器（kdialog / zenity），可使用局域网扫码直传或直接放入 ~/Games/PSP/roms/".into(),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "原生文件选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

fn copy_file_atomically_via_part(src: &Path, roms_dir: &Path, safe_name: &str) -> CoreResult<String> {
    let part_path = roms_dir.join(format!(".import-{}.part", uuid::Uuid::new_v4()));
    let copy_res = (|| -> CoreResult<()> {
        let mut reader = std::fs::File::open(src)?;
        let mut writer = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
        }
        writer.flush()?;
        Ok(())
    })();

    if let Err(e) = copy_res {
        let _ = std::fs::remove_file(&part_path);
        return Err(e);
    }

    let saved_leaf = {
        let _dest_guard = roms_dest_lock().lock();
        let dest = resolve_unique_roms_dest(roms_dir, safe_name);
        if let Err(e) = ensure_not_symlink(&dest).and_then(|()| {
            std::fs::rename(&part_path, &dest).map_err(CoreError::Io)
        }) {
            let _ = std::fs::remove_file(&part_path);
            return Err(e);
        }
        dest.file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| safe_name.to_string())
    };

    Ok(saved_leaf)
}

/// Core testable implementation of `import_psp_game_files` targeting an explicit `roms_dir`.
pub fn import_psp_game_files_into(
    paths: Vec<String>,
    roms_dir: &Path,
) -> CoreResult<PspImportResult> {
    if paths.is_empty() {
        return Err(CoreError::InvalidInput("未选择任何游戏镜像或压缩包".into()));
    }
    std::fs::create_dir_all(roms_dir)?;
    let canon_roms = std::fs::canonicalize(roms_dir).unwrap_or_else(|_| roms_dir.to_path_buf());

    let mut imported_games: Vec<String> = Vec::new();
    let mut skipped_files: Vec<String> = Vec::new();
    let mut extracted_archives: usize = 0;
    let mut warnings: Vec<String> = Vec::new();

    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.contains('\0')
            || trimmed.contains('\n')
            || trimmed.contains('\r')
        {
            skipped_files.push(raw);
            warnings.push("跳过包含非法字符的空路径".into());
            continue;
        }

        let src = PathBuf::from(trimmed);
        let leaf = src
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| trimmed.to_string());

        let meta = match std::fs::symlink_metadata(&src) {
            Ok(m) => m,
            Err(_) => {
                skipped_files.push(leaf.clone());
                warnings.push(format!("找不到文件：{}", leaf));
                continue;
            }
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            skipped_files.push(leaf.clone());
            warnings.push(format!("跳过符号链接或非普通文件：{}", leaf));
            continue;
        }

        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        if is_psp_disc_extension(&ext) {
            if let Ok(canon_src) = std::fs::canonicalize(&src) {
                if canon_src.starts_with(&canon_roms) {
                    skipped_files.push(leaf.clone());
                    warnings.push(format!("{} 已位于 PSP 游戏目录中，跳过重复复制", leaf));
                    continue;
                }
            }
            let safe_name = match validate_single_entry_name(&leaf) {
                Ok(n) => n,
                Err(e) => {
                    skipped_files.push(leaf.clone());
                    warnings.push(format!("{}：{}", leaf, e));
                    continue;
                }
            };
            match copy_file_atomically_via_part(&src, roms_dir, &safe_name) {
                Ok(saved_name) => imported_games.push(saved_name),
                Err(e) => {
                    skipped_files.push(leaf.clone());
                    warnings.push(format!("导入 {} 失败：{}", leaf, e));
                }
            }
        } else if is_psp_archive_extension(&ext) {
            match extract_psp_archive_into_roms(&src, roms_dir) {
                Ok(extracted) => {
                    extracted_archives += 1;
                    imported_games.extend(extracted);
                }
                Err(e) => {
                    skipped_files.push(leaf.clone());
                    warnings.push(format!("解压 {} 失败：{}", leaf, e));
                }
            }
        } else {
            skipped_files.push(leaf.clone());
            warnings.push(format!(
                "不支持的文件格式 {}（仅支持 .iso/.cso/.chd/.pbp 及 .zip/.7z/.rar）",
                leaf
            ));
        }
    }

    let message = if imported_games.is_empty() {
        if warnings.is_empty() {
            "未导入任何新的 PSP 游戏镜像".into()
        } else {
            format!("未能导入 PSP 游戏：{}", warnings[0])
        }
    } else if extracted_archives > 0 {
        format!(
            "已导入 {} 款 PSP 游戏（自动解压 {} 个压缩包）",
            imported_games.len(),
            extracted_archives
        )
    } else {
        format!(
            "已导入 {} 款 PSP 游戏到 {}",
            imported_games.len(),
            roms_dir.display()
        )
    };

    Ok(PspImportResult {
        imported_games,
        skipped_files,
        extracted_archives,
        warnings,
        message,
    })
}

/// Core testable implementation of `import_psp_game_files` supporting multi-library & microSD targets.
pub fn import_psp_game_files_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
    paths: Vec<String>,
    target_dir: Option<&str>,
) -> CoreResult<PspImportResult> {
    ensure_psp_user_dirs_with_home(home_dir)?;
    let dest_dir = match target_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => resolve_non_symlink_dir_under_roots(raw, home_dir, media_roots, true)?,
        None => {
            let (_libs, active_dir, _) =
                build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
            resolve_non_symlink_dir_under_roots(&active_dir, home_dir, media_roots, true)?
        }
    };
    import_psp_game_files_into(paths, &dest_dir)
}

/// Import user-selected PSP disc images (`.iso`/`.cso`/`.chd`/`.pbp`) or archives
/// (`.zip`/`.7z`/`.rar`) into the specified or active PSP ROM library directory.
pub fn import_psp_game_files(
    db: &Database,
    paths: Vec<String>,
    target_dir: Option<&str>,
) -> CoreResult<PspImportResult> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    import_psp_game_files_with_roots(db, &home, &mounts, paths, target_dir)
}

/// Core testable implementation of `psp_lan_drop_config` targeting `target_dir` or the active
/// ROM library directory (automatically falling back to `~/Games/PSP/roms` if microSD is unmounted).
pub fn psp_lan_drop_config_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
    preferred_ip: Option<String>,
    target_dir: Option<&str>,
) -> CoreResult<LanDropStartConfig> {
    ensure_psp_user_dirs_with_home(home_dir)?;
    let dest_dir = match target_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let resolved = resolve_non_symlink_dir_under_roots(raw, home_dir, media_roots, true)?;
            std::fs::create_dir_all(&resolved)?;
            resolved
        }
        None => {
            let (_libs, active_dir, _) =
                build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
            let resolved =
                resolve_non_symlink_dir_under_roots(&active_dir, home_dir, media_roots, true)?;
            std::fs::create_dir_all(&resolved)?;
            resolved
        }
    };

    Ok(LanDropStartConfig {
        target_dir: dest_dir,
        preferred_ip,
        allowed_extensions: vec![
            "iso".into(),
            "cso".into(),
            "chd".into(),
            "pbp".into(),
            "zip".into(),
            "7z".into(),
            "rar".into(),
        ],
        archive_extensions: vec!["zip".into(), "7z".into(), "rar".into()],
        max_file_bytes: PSP_LAN_DROP_MAX_FILE_BYTES,
        title: "LinDeck · PSP 游戏局域网直传".into(),
        extractor: Some(Arc::new(extract_psp_archive_into_roms)),
    })
}

/// Build the ready-to-start Pure-LAN QR Drop configuration targeting `target_dir` or the active
/// PSP ROM library (falling back to `~/Games/PSP/roms` if the selected microSD card is unmounted).
pub fn psp_lan_drop_config(
    db: &Database,
    preferred_ip: Option<String>,
    target_dir: Option<&str>,
) -> CoreResult<LanDropStartConfig> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    psp_lan_drop_config_with_roots(db, &home, &mounts, preferred_ip, target_dir)
}

// ==================== Multi-Library Configuration & SHA-256-Verified Game Migration ====================

/// Core testable implementation of `set_psp_active_rom_dir`.
///
/// Validates a non-symlink writable user/microSD directory, creates it if needed, persists
/// `active_import_dir` under SQLite key `"psp_libraries_v1"`, and updates ONLY
/// `[General] CurrentDirectory` in `ppsspp.ini` when `ppsspp.ini` already exists.
pub fn set_psp_active_rom_dir_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
    path: &str,
) -> CoreResult<PspRomLibraryDir> {
    ensure_psp_user_dirs_with_home(home_dir)?;
    let resolved = resolve_non_symlink_dir_under_roots(path, home_dir, media_roots, true)?;
    std::fs::create_dir_all(&resolved)?;
    let canon = std::fs::canonicalize(&resolved)?;
    let canon_str = canon.to_string_lossy().into_owned();

    let internal_canon = canonical_or_self(&psp_roms_dir_with_home(home_dir));
    let auto_microsd_canons: HashSet<PathBuf> = media_roots
        .iter()
        .filter(|m| m.is_dir())
        .flat_map(|m| resolve_microsd_roms_candidates(m))
        .map(|(p, _)| canonical_or_self(&p))
        .collect();

    db.update_kv::<PspRomLibrariesConfig, ()>(PSP_LIBRARIES_KV_KEY, |cfg| {
        if canon == internal_canon {
            cfg.active_import_dir = Some(canon_str.clone());
        } else {
            cfg.active_import_dir = Some(canon_str.clone());
            if !auto_microsd_canons.contains(&canon)
                && !cfg
                    .custom_dirs
                    .iter()
                    .any(|d| canonical_or_self(Path::new(d)) == canon)
            {
                cfg.custom_dirs.push(canon_str.clone());
            }
        }
        Ok(())
    })?;

    // If `ppsspp.ini` already exists, update ONLY `[General] CurrentDirectory` cleanly (BOM-safe).
    let config_path = psp_system_dir_with_home(home_dir).join("ppsspp.ini");
    if let Ok(meta) = std::fs::symlink_metadata(&config_path) {
        if !meta.file_type().is_symlink() && meta.is_file() {
            let existing = std::fs::read_to_string(&config_path)?;
            let gen_kv = vec![("CurrentDirectory", canon_str.clone())];
            let patched = patch_ini_sections(&existing, &[("General", &gen_kv)]);
            atomic_write_with_backup(&config_path, patched.as_bytes())?;
        }
    }

    let (mut libs, _, _) = build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
    let _ = scan_psp_games_across_libraries(&mut libs, &HashMap::new());
    libs.into_iter()
        .find(|l| l.is_active_import)
        .ok_or_else(|| CoreError::NotFound("无法定位激活的 PSP 游戏库目录".into()))
}

/// Select the active PSP ROM import directory (internal storage, microSD card, or custom folder).
pub fn set_psp_active_rom_dir(db: &Database, path: &str) -> CoreResult<PspRomLibraryDir> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    set_psp_active_rom_dir_with_roots(db, &home, &mounts, path)
}

/// Open a native KDE (`kdialog`) or GTK (`zenity`) folder picker for adding a PSP ROM library directory.
pub fn pick_psp_rom_dir() -> CoreResult<Option<String>> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let start_dir = if Path::new("/run/media").is_dir()
            && !discover_psp_microsd_mounts_linux().is_empty()
        {
            PathBuf::from("/run/media")
        } else if psp_root_dir_with_home(&home).is_dir() {
            psp_root_dir_with_home(&home)
        } else {
            home
        };
        let start_str = start_dir.to_string_lossy().into_owned();

        let kd = host_command("kdialog")
            .args([
                "--title",
                "选择 PSP 游戏库目录 - LinDeck",
                "--getexistingdirectory",
                &start_str,
            ])
            .output();
        if let Ok(out) = kd {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        let zn = host_command("zenity")
            .args([
                "--file-selection",
                "--directory",
                "--title=选择 PSP 游戏库目录 - LinDeck",
                &format!("--filename={}/", start_str.trim_end_matches('/')),
            ])
            .output();
        if let Ok(out) = zn {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        Err(CoreError::UnsupportedPlatform(
            "未检测到系统目录选择器（kdialog / zenity）".into(),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "原生目录选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

/// Core testable implementation of `add_psp_custom_rom_dir`.
pub fn add_psp_custom_rom_dir_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
    path: &str,
) -> CoreResult<Vec<PspRomLibraryDir>> {
    ensure_psp_user_dirs_with_home(home_dir)?;
    let resolved = resolve_non_symlink_dir_under_roots(path, home_dir, media_roots, true)?;
    std::fs::create_dir_all(&resolved)?;
    let canon = std::fs::canonicalize(&resolved)?;
    let canon_str = canon.to_string_lossy().into_owned();

    let internal_canon = canonical_or_self(&psp_roms_dir_with_home(home_dir));
    let auto_microsd_canons: HashSet<PathBuf> = media_roots
        .iter()
        .filter(|m| m.is_dir())
        .flat_map(|m| resolve_microsd_roms_candidates(m))
        .map(|(p, _)| canonical_or_self(&p))
        .collect();

    if canon != internal_canon && !auto_microsd_canons.contains(&canon) {
        db.update_kv::<PspRomLibrariesConfig, ()>(PSP_LIBRARIES_KV_KEY, |cfg| {
            if !cfg
                .custom_dirs
                .iter()
                .any(|d| canonical_or_self(Path::new(d)) == canon)
            {
                cfg.custom_dirs.push(canon_str);
            }
            Ok(())
        })?;
    }

    let (mut libs, _, _) = build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
    let _ = scan_psp_games_across_libraries(&mut libs, &HashMap::new());
    Ok(libs)
}

/// Register an additional custom user/microSD PSP ROM library directory.
pub fn add_psp_custom_rom_dir(db: &Database, path: &str) -> CoreResult<Vec<PspRomLibraryDir>> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    add_psp_custom_rom_dir_with_roots(db, &home, &mounts, path)
}

/// Core testable implementation of `remove_psp_custom_rom_dir` (unregisters only; never deletes ROMs).
pub fn remove_psp_custom_rom_dir_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
    path: &str,
) -> CoreResult<Vec<PspRomLibraryDir>> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("要移除的目录路径不能为空".into()));
    }
    let target_p = PathBuf::from(trimmed);
    let target_canon = canonical_or_self(&target_p);
    let internal_canon = canonical_or_self(&psp_roms_dir_with_home(home_dir));
    if target_canon == internal_canon {
        return Err(CoreError::InvalidInput(
            "内置默认游戏目录 ~/Games/PSP/roms 不可移除".into(),
        ));
    }

    db.update_kv::<PspRomLibrariesConfig, ()>(PSP_LIBRARIES_KV_KEY, |cfg| {
        cfg.custom_dirs.retain(|d| {
            let dp = Path::new(d);
            dp != target_p && canonical_or_self(dp) != target_canon
        });
        if let Some(ref act) = cfg.active_import_dir {
            let ap = Path::new(act);
            if ap == target_p || canonical_or_self(ap) == target_canon {
                cfg.active_import_dir = None;
            }
        }
        Ok(())
    })?;

    let (mut libs, _, _) = build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
    let _ = scan_psp_games_across_libraries(&mut libs, &HashMap::new());
    Ok(libs)
}

/// Unregister a custom PSP ROM library directory without deleting any game files on disk.
pub fn remove_psp_custom_rom_dir(db: &Database, path: &str) -> CoreResult<Vec<PspRomLibraryDir>> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    remove_psp_custom_rom_dir_with_roots(db, &home, &mounts, path)
}

/// Core testable implementation of `migrate_psp_game_to_library`.
///
/// Protocol:
/// 1. Validates source game is contained inside a configured/mounted PSP ROM library and target
///    is a different mounted PSP ROM library (non-symlink, sufficient disk space).
/// 2. Copies source to `<target_dir>/.migrate-<uuid>.part` computing source SHA-256 on the fly.
/// 3. Re-reads `.part` from target storage and verifies SHA-256 in constant time (`ct_eq`).
/// 4. Atomically renames `.part` into a non-colliding filename in `<target_dir>`, and ONLY then
///    deletes the source file.
/// 5. Automatically updates any LinDeck-managed per-game Steam shortcut pointing to `old_path`
///    (preserving its AppID & tags and stripping any stale Proton mapping).
pub fn migrate_psp_game_to_library_with_roots(
    db: &Database,
    home_dir: &Path,
    data_dir: &Path,
    media_roots: &[PathBuf],
    game_path: &str,
    target_dir: &str,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<PspMigrateGameResult> {
    let (libraries, _, _) = build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
    let (canon_src, src_lib) = validate_psp_game_path_in_libraries(game_path, &libraries)?;
    let src_lib_canon = canonical_or_self(Path::new(&src_lib.path));

    let raw_target = target_dir.trim();
    if raw_target.is_empty() {
        return Err(CoreError::InvalidInput("目标游戏库目录不能为空".into()));
    }
    let resolved_target =
        resolve_non_symlink_dir_under_roots(raw_target, home_dir, media_roots, true)?;
    let resolved_target_canon = canonical_or_self(&resolved_target);

    // Ensure `target_dir` matches one of the currently mounted PSP ROM libraries.
    let target_lib = libraries
        .iter()
        .find(|lib| {
            lib.mounted
                && (Path::new(&lib.path) == Path::new(raw_target)
                    || canonical_or_self(Path::new(&lib.path)) == resolved_target_canon)
        })
        .cloned()
        .ok_or_else(|| {
            CoreError::SecurityViolation(format!(
                "安全策略已拦截：目标目录 '{}' 不是已挂载的受管 PSP 游戏库目录",
                raw_target
            ))
        })?;

    std::fs::create_dir_all(&resolved_target)?;
    let canon_target_dir = std::fs::canonicalize(&resolved_target)?;
    ensure_not_symlink(&canon_target_dir)?;

    if canon_target_dir == src_lib_canon
        || canon_src.parent().map(canonical_or_self) == Some(canon_target_dir.clone())
    {
        return Err(CoreError::InvalidInput(
            "源游戏已位于目标游戏库目录中，无需重复迁移".into(),
        ));
    }

    let src_meta = std::fs::symlink_metadata(&canon_src)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return Err(CoreError::SecurityViolation("拒绝迁移符号链接或非普通文件".into()));
    }
    let src_size = src_meta.len();
    let (_total_disk, free_disk) = statvfs_nearest_existing_bytes(&canon_target_dir);
    check_extract_free_space(free_disk, src_size)?;

    let raw_leaf = canon_src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CoreError::InvalidInput("无法解析源游戏文件名".into()))?;
    let safe_leaf = validate_single_entry_name(raw_leaf)?;

    // 1. Copy source -> `.migrate-<uuid>.part` while computing source SHA-256
    let part_path = canon_target_dir.join(format!(".migrate-{}.part", uuid::Uuid::new_v4()));
    let copy_and_hash_res: CoreResult<(String, u64)> = (|| {
        let mut reader = std::fs::File::open(&canon_src)?;
        let mut writer = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part_path)?;
        let mut src_hasher = Sha256::new();
        let mut copied: u64 = 0;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            src_hasher.update(&buf[..n]);
            writer.write_all(&buf[..n])?;
            copied = copied.saturating_add(n as u64);
        }
        writer.flush()?;
        let _ = writer.sync_all();
        Ok((format!("{:x}", src_hasher.finalize()), copied))
    })();

    let (src_sha, copied_bytes) = match copy_and_hash_res {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_file(&part_path);
            return Err(e);
        }
    };

    // 2. Re-read `.part` from target media and constant-time verify SHA-256 + byte length!
    let dest_sha = match compute_file_sha256_hex(&part_path) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&part_path);
            return Err(e);
        }
    };
    let part_len = std::fs::symlink_metadata(&part_path)
        .map(|m| m.len())
        .unwrap_or(0);
    if copied_bytes != src_size
        || part_len != src_size
        || !bool::from(src_sha.as_bytes().ct_eq(dest_sha.as_bytes()))
    {
        let _ = std::fs::remove_file(&part_path);
        return Err(CoreError::SecurityViolation(
            "迁移后目标文件 SHA-256 校验不一致（外置存储卡可能存在坏块或写入异常），已取消迁移并完整保留源文件".into(),
        ));
    }

    // 3. Atomically rename verified `.part` into final destination inside `canon_target_dir`
    let final_dest = {
        let _dest_guard = roms_dest_lock().lock();
        let dest = resolve_unique_roms_dest(&canon_target_dir, &safe_leaf);
        if let Err(e) = ensure_not_symlink(&dest)
            .and_then(|()| std::fs::rename(&part_path, &dest).map_err(CoreError::Io))
        {
            let _ = std::fs::remove_file(&part_path);
            return Err(e);
        }
        dest
    };
    let canon_dest = canonical_or_self(&final_dest);

    // Locate matching LinDeck-managed per-game Steam shortcut BEFORE deleting `canon_src`
    // so symlinked aliases (e.g. `/home/...` -> `/var/home/...` or `/run/media/...`) still
    // canonicalize properly while the source file still exists on disk!
    let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
    let wrapper_path = runtime_dir.join("launch-ppsspp.sh");
    let pre_matched_shortcut: Option<(PathBuf, PathBuf, u32)> =
        find_primary_steam_root(home_dir).and_then(|steam_root| {
            let account = select_steam_account_for_psp(&steam_root, account_id).ok()?;
            let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
            let config_vdf = steam_root.join("config/config.vdf");
            let matched_appid = read_shortcuts_file(&shortcuts_vdf)
                .unwrap_or_default()
                .into_iter()
                .find_map(|sc| {
                    if !is_lindeck_managed_psp_shortcut(&sc, &wrapper_path) {
                        return None;
                    }
                    let sc_game = extract_game_path_from_launch_options(&sc.launch_options)?;
                    let sc_p = Path::new(&sc_game);
                    if sc_p == canon_src
                        || canonical_or_self(sc_p) == canon_src
                        || sc_p == Path::new(game_path.trim())
                    {
                        Some(sc.appid_u32)
                    } else {
                        None
                    }
                })?;
            Some((shortcuts_vdf, config_vdf, matched_appid))
        });

    // 4. Delete source ONLY after verified atomic rename succeeded!
    std::fs::remove_file(&canon_src)?;

    // 5. Auto-update the pre-matched LinDeck-managed per-game Steam shortcut to point to `canon_dest`
    let mut steam_shortcut_updated = false;
    let mut steam_restarted = false;
    let mut shortcut_warning: Option<String> = None;

    if let Some((shortcuts_vdf, config_vdf, matched_appid)) = pre_matched_shortcut {
        let update_res: CoreResult<(bool, bool)> = (|| {
            let new_launch_opts = build_per_game_launch_options(&canon_dest)?;
            let steam_was_running =
                ensure_steam_safe_for_psp_vdf_write(home_dir, restart_steam, manage_live_steam)?;
            let inner: CoreResult<bool> = (|| {
                let current_shortcuts = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();
                let Some(old_sc) = current_shortcuts
                    .into_iter()
                    .find(|s| s.appid_u32 == matched_appid && is_lindeck_managed_psp_shortcut(s, &wrapper_path))
                else {
                    return Ok(false);
                };
                let mut preserved_tags = old_sc.tags.clone();
                for t in ["LinDeck", "Emulator", "PSP", "NativeLinux"] {
                    if !preserved_tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                        preserved_tags.push(t.to_string());
                    }
                }
                let _ = upsert_shortcut_file(
                    &shortcuts_vdf,
                    &UpsertShortcutParams {
                        existing_appid_u32: Some(old_sc.appid_u32),
                        app_name: old_sc.app_name.clone(),
                        exe: shortcut_exe_clean(&old_sc).to_string(),
                        start_dir: old_sc.start_dir_unquoted.clone(),
                        icon: if old_sc.icon.trim().is_empty() {
                            None
                        } else {
                            Some(old_sc.icon.clone())
                        },
                        launch_options: Some(new_launch_opts),
                        allow_desktop_config: old_sc.allow_desktop_config,
                        allow_overlay: old_sc.allow_overlay,
                        tags: preserved_tags,
                    },
                )?;
                let _ = remove_compat_tool_mapping_file(&config_vdf, old_sc.appid_u32)?;
                Ok(true)
            })();
            let restarted =
                finalize_psp_steam_restart(steam_was_running, restart_steam, manage_live_steam);
            let updated = inner?;
            Ok((updated, restarted))
        })();

        match update_res {
            Ok((updated, restarted)) => {
                steam_shortcut_updated = updated;
                steam_restarted = restarted;
            }
            Err(e) => {
                shortcut_warning = Some(format!(
                    "游戏镜像已迁移并 SHA-256 校验通过，但更新 Steam 快捷方式启动路径失败：{}",
                    e
                ));
            }
        }
    }

    let sc_note = if steam_shortcut_updated {
        "，并已自动更新对应 Steam 快捷方式路径"
    } else if shortcut_warning.is_some() {
        "，但 Steam 快捷方式更新失败，请稍后重新同步"
    } else {
        ""
    };

    Ok(PspMigrateGameResult {
        old_path: canon_src.to_string_lossy().into_owned(),
        new_path: canon_dest.to_string_lossy().into_owned(),
        steam_shortcut_updated,
        steam_restarted,
        shortcut_warning,
        message: format!(
            "已将「{}」安全迁移至「{}」（SHA-256 校验一致）{}",
            safe_leaf, target_lib.label, sc_note
        ),
    })
}

/// Safely migrate a PSP game image to another mounted library (e.g. internal <-> microSD) with
/// full SHA-256 verification before removing the source and automatic Steam shortcut retargeting.
pub fn migrate_psp_game_to_library(
    db: &Database,
    game_path: &str,
    target_dir: &str,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<PspMigrateGameResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    #[cfg(target_os = "linux")]
    let manage_live_steam = true;
    #[cfg(not(target_os = "linux"))]
    let manage_live_steam = false;

    migrate_psp_game_to_library_with_roots(
        db,
        &home,
        &data_dir,
        &mounts,
        game_path,
        target_dir,
        account_id,
        restart_steam,
        manage_live_steam,
    )
}

// ==================== Steam Hub Inspection, Shortcuts & Desktop Actions ====================

fn select_steam_account_for_psp(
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
            .ok_or_else(|| {
                CoreError::NotFound(format!("未找到指定的 Steam 账号 ID：{}", req_id))
            })
    } else {
        Ok(accounts[0].clone())
    }
}

fn ensure_steam_safe_for_psp_vdf_write(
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

fn finalize_psp_steam_restart(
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

/// Core testable implementation of `inspect_psp_hub` with explicit DB, home, data & media roots.
pub fn inspect_psp_hub_with_roots(
    db: &Database,
    home_dir: &Path,
    data_dir: &Path,
    media_roots: &[PathBuf],
    account_id: Option<&str>,
) -> CoreResult<PspHubOverview> {
    let root_dir = psp_root_dir_with_home(home_dir);
    let roms_dir = psp_roms_dir_with_home(home_dir);
    let memstick_dir = psp_memstick_dir_with_home(home_dir);
    let system_dir = psp_system_dir_with_home(home_dir);
    let savedata_dir = psp_savedata_dir_with_home(home_dir);
    let states_dir = psp_states_dir_with_home(home_dir);
    let backups_dir = psp_backups_dir_with_home(home_dir);

    let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
    let appimage_path = runtime_dir.join("PPSSPP.AppImage");
    let wrapper_path = runtime_dir.join("launch-ppsspp.sh");

    let (runtime_health, runtime_health_detail, runtime_meta) =
        check_psp_runtime_health(&runtime_dir);
    let runtime_installed = runtime_health == "ready";
    let runtime_version = if runtime_health != "not_installed" {
        runtime_meta
            .as_ref()
            .map(|m| m.version.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let runtime_source = if runtime_health != "not_installed" {
        runtime_meta
            .as_ref()
            .map(|m| m.source.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let (total_bytes, free_bytes) = statvfs_nearest_existing_bytes(&root_dir);
    let preset = inspect_psp_preset_state(&system_dir);

    let mut warnings: Vec<String> = Vec::new();
    match runtime_health.as_str() {
        "corrupted" => {
            warnings.push(format!(
                "检测到 PPSSPP 运行时损坏：{}",
                runtime_health_detail
                    .clone()
                    .unwrap_or_else(|| "请点击重新安装 PPSSPP".into())
            ));
        }
        "missing_exec_perm" => {
            warnings.push(
                "PPSSPP.AppImage 缺少可执行权限 (+x)，点击「修复运行权限」可一键修复".into(),
            );
        }
        "missing_wrapper" => {
            warnings.push(
                "PPSSPP 便携启动脚本 launch-ppsspp.sh 缺失或不可执行，点击「修复运行权限」或「加入 Steam」会自动补全".into(),
            );
        }
        _ => {}
    }
    if free_bytes > 0 && free_bytes < 2 * 1024 * 1024 * 1024 {
        warnings.push("内置存储剩余空间不足 2 GB，导入大型 PSP 镜像或压缩包解压可能空间不足".into());
    }

    let (mut rom_libraries, active_roms_dir, lib_warning) =
        build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
    if let Some(w) = lib_warning {
        warnings.push(w);
    }

    let steam_root = find_primary_steam_root(home_dir);
    let accounts = steam_root
        .as_deref()
        .map(discover_steam_accounts)
        .unwrap_or_default();
    let active_account = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|req| accounts.iter().find(|a| a.account_id == req).cloned())
        .or_else(|| accounts.first().cloned());
    let active_account_id = active_account.as_ref().map(|a| a.account_id.clone());

    let compat_map = steam_root
        .as_deref()
        .map(|r| read_compat_tool_mapping_file(&r.join("config/config.vdf")))
        .unwrap_or_default();

    let raw_shortcuts = active_account
        .as_ref()
        .and_then(|a| read_shortcuts_file(Path::new(&a.shortcuts_vdf_path)).ok())
        .unwrap_or_default();

    let mut console_shortcut: Option<PspShortcutSummary> = None;
    let mut external_shortcuts: Vec<PspShortcutSummary> = Vec::new();
    let mut per_game_shortcuts: HashMap<PathBuf, (u32, u64)> = HashMap::new();
    let mut stale_proton_count: usize = 0;

    for sc in raw_shortcuts {
        let exe_clean = shortcut_exe_clean(&sc).to_string();
        let has_stale_proton = compat_map
            .get(&sc.appid_u32)
            .is_some_and(|c| !c.name.trim().is_empty());
        let exe_exists = !exe_clean.is_empty() && Path::new(&exe_clean).is_file();

        if is_lindeck_managed_psp_shortcut(&sc, &wrapper_path) {
            if has_stale_proton {
                stale_proton_count += 1;
            }
            if let Some(game_raw) = extract_game_path_from_launch_options(&sc.launch_options) {
                let p = PathBuf::from(&game_raw);
                let canon = canonical_or_self(&p);
                per_game_shortcuts
                    .entry(canon)
                    .or_insert((sc.appid_u32, sc.rungameid));
                per_game_shortcuts
                    .entry(p)
                    .or_insert((sc.appid_u32, sc.rungameid));
            } else if console_shortcut.is_none() {
                console_shortcut = Some(PspShortcutSummary {
                    appid_u32: sc.appid_u32,
                    rungameid: sc.rungameid,
                    steam_uri: format!("steam://rungameid/{}", sc.rungameid),
                    app_name: sc.app_name,
                    exe_path: exe_clean,
                    launch_options: sc.launch_options,
                    has_stale_proton_mapping: has_stale_proton,
                    exe_exists,
                });
            }
        } else if is_external_ppsspp_shortcut(&sc, &wrapper_path) {
            external_shortcuts.push(PspShortcutSummary {
                appid_u32: sc.appid_u32,
                rungameid: sc.rungameid,
                steam_uri: format!("steam://rungameid/{}", sc.rungameid),
                app_name: sc.app_name,
                exe_path: exe_clean,
                launch_options: sc.launch_options,
                has_stale_proton_mapping: has_stale_proton,
                exe_exists,
            });
        }
    }

    if stale_proton_count > 0 {
        warnings.push(format!(
            "检测到 {} 个 LinDeck PPSSPP 快捷方式残留了 Proton 兼容层映射（原生 Linux 模拟器不需要 Proton），重新同步快捷方式可自动清除",
            stale_proton_count
        ));
    }

    let games = scan_psp_games_across_libraries(&mut rom_libraries, &per_game_shortcuts);

    Ok(PspHubOverview {
        emulator_id: "psp".into(),
        runtime_installed,
        runtime_health,
        runtime_health_detail,
        runtime_version,
        runtime_source,
        appimage_path: appimage_path.to_string_lossy().into_owned(),
        wrapper_path: wrapper_path.to_string_lossy().into_owned(),
        root_dir: root_dir.to_string_lossy().into_owned(),
        roms_dir: roms_dir.to_string_lossy().into_owned(),
        active_roms_dir,
        memstick_dir: memstick_dir.to_string_lossy().into_owned(),
        savedata_dir: savedata_dir.to_string_lossy().into_owned(),
        states_dir: states_dir.to_string_lossy().into_owned(),
        backups_dir: backups_dir.to_string_lossy().into_owned(),
        free_bytes,
        total_bytes,
        requires_bios: false,
        preset,
        console_shortcut,
        external_shortcuts,
        rom_libraries,
        games,
        active_account_id,
        warnings,
    })
}

/// Inspect the complete PSP (PPSSPP) hub state for an optional Steam account ID.
pub fn inspect_psp_hub(db: &Database, account_id: Option<&str>) -> CoreResult<PspHubOverview> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    inspect_psp_hub_with_roots(db, &home, &data_dir, &mounts, account_id)
}

fn shortcut_name_collides(
    existing_shortcuts: &[SteamShortcutEntry],
    wrapper_path: &Path,
    candidate_name: &str,
) -> bool {
    existing_shortcuts.iter().any(|sc| {
        is_lindeck_managed_psp_shortcut(sc, wrapper_path)
            && sc.app_name.eq_ignore_ascii_case(candidate_name)
    })
}

/// Core testable implementation of `sync_psp_steam_shortcut` with explicit DB, roots & live Steam control.
pub fn sync_psp_steam_shortcut_with_roots(
    db: &Database,
    home_dir: &Path,
    data_dir: &Path,
    media_roots: &[PathBuf],
    req: SyncPspShortcutRequest,
    manage_live_steam: bool,
) -> CoreResult<SyncPspShortcutResult> {
    let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
    let (health, health_detail, _) = check_psp_runtime_health(&runtime_dir);
    match health.as_str() {
        "not_installed" => {
            return Err(CoreError::NotFound(
                "尚未安装 PPSSPP 模拟器本体，请先完成步骤 1 一键安装后再加入 Steam 游戏模式".into(),
            ));
        }
        "corrupted" => {
            return Err(CoreError::SecurityViolation(format!(
                "PPSSPP 运行时文件已损坏，请先重新安装后再加入 Steam（{}）",
                health_detail.unwrap_or_else(|| "校验未通过".into())
            )));
        }
        "missing_exec_perm" => {
            return Err(CoreError::CommandFailed(
                "PPSSPP.AppImage 缺少可执行权限 (+x)，请先点击「修复运行权限」后再加入 Steam".into(),
            ));
        }
        _ => {}
    }

    ensure_psp_user_dirs_with_home(home_dir)?;
    let wrapper_path = write_ppsspp_wrapper_script(&runtime_dir)?;
    let (libraries, _, _) = build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_steam_account_for_psp(&steam_root, req.account_id.as_deref())?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let cleaned_custom_name = req
        .custom_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    // Pre-validate per-game path across ALL configured/mounted PSP ROM libraries BEFORE shutting down Steam.
    let prepared_game: Option<(PathBuf, String, String, String)> = match req
        .game_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw_game_path) => {
            let (canon_game, lib) = validate_psp_game_path_in_libraries(raw_game_path, &libraries)?;
            let (sfo_title, _) = read_psp_metadata(&canon_game);
            let file_stem = clean_psp_filename_title(&canon_game, Some(Path::new(&lib.path)));
            let derived_title = sfo_title.unwrap_or_else(|| file_stem.clone());
            let launch_opts = build_per_game_launch_options(&canon_game)?;
            Some((canon_game, derived_title, file_stem, launch_opts))
        }
    };

    let steam_was_running =
        ensure_steam_safe_for_psp_vdf_write(home_dir, req.restart_steam, manage_live_steam)?;

    // Execute all post-shutdown reads & writes inside a closure so Steam is ALWAYS relaunched
    // even if any VDF write or readback check returns an error.
    let mutation_res: CoreResult<(SteamShortcutEntry, bool, bool)> = (|| {
        // Read `existing_shortcuts` AFTER Steam exits so freshly-flushed entries are never missed.
        let existing_shortcuts = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();

        // Validate optional explicit adoption of an external PPSSPP shortcut.
        let adopted_appid: Option<u32> = match req.adopt_external_appid {
            None => None,
            Some(adopt_id) => {
                let target = existing_shortcuts
                    .iter()
                    .find(|sc| sc.appid_u32 == adopt_id)
                    .ok_or_else(|| {
                        CoreError::NotFound(format!(
                            "未找到 AppID {} 对应的 Steam 快捷方式，无法接管",
                            adopt_id
                        ))
                    })?;
                if !is_external_ppsspp_shortcut(target, &wrapper_path)
                    && !is_lindeck_managed_psp_shortcut(target, &wrapper_path)
                {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：快捷方式「{}」(AppID {}) 不是原生 Linux PPSSPP 条目，拒绝接管",
                        target.app_name, adopt_id
                    )));
                }
                Some(adopt_id)
            }
        };

        let (is_per_game, app_name, launch_options, existing_appid_u32) = match &prepared_game {
            None => {
                // Strictly update ONLY a LinDeck-managed console shortcut unless explicit adoption was requested.
                let existing_id = adopted_appid.or_else(|| {
                    existing_shortcuts
                        .iter()
                        .find(|sc| {
                            is_lindeck_managed_psp_shortcut(sc, &wrapper_path)
                                && extract_game_path_from_launch_options(&sc.launch_options)
                                    .is_none()
                        })
                        .map(|sc| sc.appid_u32)
                });
                let name = cleaned_custom_name
                    .clone()
                    .unwrap_or_else(|| PSP_CONSOLE_SHORTCUT_NAME.to_string());
                (false, name, "--fullscreen".to_string(), existing_id)
            }
            Some((canon_game, derived_title, file_stem, launch_opts)) => {
                let existing_id = adopted_appid.or_else(|| {
                    existing_shortcuts
                        .iter()
                        .find(|sc| {
                            if !is_lindeck_managed_psp_shortcut(sc, &wrapper_path) {
                                return false;
                            }
                            let Some(sc_game) =
                                extract_game_path_from_launch_options(&sc.launch_options)
                            else {
                                return false;
                            };
                            canonical_or_self(Path::new(&sc_game)) == *canon_game
                        })
                        .map(|sc| sc.appid_u32)
                });

                let name = if let Some(custom) = cleaned_custom_name.clone() {
                    if existing_id.is_none()
                        && shortcut_name_collides(&existing_shortcuts, &wrapper_path, &custom)
                    {
                        return Err(CoreError::InvalidInput(format!(
                            "已存在同名的 LinDeck PPSSPP 快捷方式「{}」，请更换自定义名称以防覆盖已有条目",
                            custom
                        )));
                    }
                    custom
                } else {
                    let base_name = format!("{} (PSP)", derived_title);
                    if existing_id.is_none()
                        && shortcut_name_collides(&existing_shortcuts, &wrapper_path, &base_name)
                    {
                        // Multi-disc / duplicate PARAM.SFO TITLE disambiguation using filename stem
                        let stem_name = if file_stem.eq_ignore_ascii_case(derived_title) {
                            format!("{} [2] (PSP)", derived_title)
                        } else {
                            format!("{} · {} (PSP)", derived_title, file_stem)
                        };
                        if !shortcut_name_collides(&existing_shortcuts, &wrapper_path, &stem_name) {
                            stem_name
                        } else {
                            let mut chosen = stem_name.clone();
                            for idx in 2..=999usize {
                                let cand =
                                    format!("{} · {} [{}] (PSP)", derived_title, file_stem, idx);
                                if !shortcut_name_collides(&existing_shortcuts, &wrapper_path, &cand)
                                {
                                    chosen = cand;
                                    break;
                                }
                            }
                            chosen
                        }
                    } else {
                        base_name
                    }
                };

                (true, name, launch_opts.clone(), existing_id)
            }
        };

        let entry = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32,
                app_name,
                exe: wrapper_path.to_string_lossy().into_owned(),
                start_dir: runtime_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some(launch_options),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![
                    "LinDeck".into(),
                    "Emulator".into(),
                    "PSP".into(),
                    "NativeLinux".into(),
                ],
            },
        )?;

        // Explicitly remove any stale Proton CompatToolMapping so PPSSPP runs natively on Linux!
        let cleared_stale_proton = remove_compat_tool_mapping_file(&config_vdf, entry.appid_u32)?;

        // Readback verification before relaunching Steam
        let verified_shortcuts = read_shortcuts_file(&shortcuts_vdf)?;
        if !verified_shortcuts
            .iter()
            .any(|s| s.appid_u32 == entry.appid_u32)
        {
            return Err(CoreError::CommandFailed(
                "写入 shortcuts.vdf 后回读校验未找到目标快捷方式，已中止操作".into(),
            ));
        }
        let verified_compat = read_compat_tool_mapping_file(&config_vdf);
        if verified_compat.contains_key(&entry.appid_u32) {
            return Err(CoreError::CommandFailed(
                "清除 config.vdf 中残留 Proton 兼容层映射后回读仍存在，请关闭 Steam 后重试".into(),
            ));
        }

        Ok((entry, is_per_game, cleared_stale_proton))
    })();

    let steam_restarted =
        finalize_psp_steam_restart(steam_was_running, req.restart_steam, manage_live_steam);
    let (entry, is_per_game, cleared_stale_proton) = mutation_res?;

    let steam_uri = format!("steam://rungameid/{}", entry.rungameid);
    let restart_note = if steam_restarted {
        "（已自动安全重启 Steam 生效）"
    } else {
        "（已写入原生 Linux 快捷方式，零 Proton 依赖）"
    };
    let message = format!("已将「{}」加入 Steam 游戏模式{}", entry.app_name, restart_note);

    Ok(SyncPspShortcutResult {
        appid_u32: entry.appid_u32,
        rungameid: entry.rungameid,
        steam_uri,
        app_name: entry.app_name,
        is_per_game,
        steam_restarted,
        cleared_stale_proton,
        message,
    })
}

/// Register or update a native Linux PPSSPP Steam shortcut (Console Big-Screen or Per-Game).
pub fn sync_psp_steam_shortcut(
    db: &Database,
    req: SyncPspShortcutRequest,
) -> CoreResult<SyncPspShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        let mounts = discover_psp_microsd_mounts_linux();
        sync_psp_steam_shortcut_with_roots(db, &home, &data_dir, &mounts, req, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, req);
        Err(CoreError::UnsupportedPlatform(
            "写入 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Core testable implementation of `remove_psp_steam_shortcut` with strict LinDeck ownership guard.
pub fn remove_psp_steam_shortcut_with_roots(
    home_dir: &Path,
    data_dir: &Path,
    appid_u32: u32,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<bool> {
    if appid_u32 < 0x8000_0000 {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：拒绝移除非 Steam 快捷方式范围以外的 AppID".into(),
        ));
    }

    let wrapper_path = ppsspp_runtime_dir_with_data(data_dir).join("launch-ppsspp.sh");
    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_steam_account_for_psp(&steam_root, account_id)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let shortcuts_before = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();
    if let Some(found) = shortcuts_before.iter().find(|s| s.appid_u32 == appid_u32) {
        if !is_lindeck_managed_psp_shortcut(found, &wrapper_path) {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：快捷方式「{}」(AppID {}) 不属于 LinDeck 管理的 PPSSPP 条目，拒绝删除",
                found.app_name, appid_u32
            )));
        }
    } else {
        let existing_has_compat = read_compat_tool_mapping_file(&config_vdf).contains_key(&appid_u32);
        if existing_has_compat {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：shortcuts.vdf 中未找到属于 LinDeck 管理的 PPSSPP 快捷方式 (AppID {})，拒绝修改未知兼容层映射",
                appid_u32
            )));
        }
        return Ok(false);
    }

    let steam_was_running =
        ensure_steam_safe_for_psp_vdf_write(home_dir, restart_steam, manage_live_steam)?;

    // Always relaunch Steam even if either VDF removal encounters an I/O error.
    let removal_res: CoreResult<bool> = (|| {
        // Re-verify ownership after Steam exits before mutating shortcuts.vdf
        let post_shortcuts = read_shortcuts_file(&shortcuts_vdf).unwrap_or_default();
        if let Some(found) = post_shortcuts.iter().find(|s| s.appid_u32 == appid_u32) {
            if !is_lindeck_managed_psp_shortcut(found, &wrapper_path) {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：快捷方式「{}」(AppID {}) 不属于 LinDeck 管理的 PPSSPP 条目，拒绝删除",
                    found.app_name, appid_u32
                )));
            }
        } else {
            return Ok(false);
        }

        let removed_sc = remove_shortcut_in_file(&shortcuts_vdf, appid_u32)?;
        let removed_compat = remove_compat_tool_mapping_file(&config_vdf, appid_u32)?;
        Ok(removed_sc || removed_compat)
    })();

    let _ = finalize_psp_steam_restart(steam_was_running, restart_steam, manage_live_steam);
    removal_res
}

/// Remove a LinDeck-managed PPSSPP Non-Steam shortcut from `shortcuts.vdf` and clear any stale
/// `CompatToolMapping`. Refuses to delete unrelated apps or unmanaged external PPSSPP shortcuts.
pub fn remove_psp_steam_shortcut(
    appid_u32: u32,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<bool> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        remove_psp_steam_shortcut_with_roots(
            &home,
            &data_dir,
            appid_u32,
            account_id,
            restart_steam,
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (appid_u32, account_id, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "移除 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Core testable implementation of `delete_psp_game_file` with multi-library containment guard
/// and explicit orphaned-shortcut warning feedback.
#[allow(clippy::too_many_arguments)]
pub fn delete_psp_game_file_with_roots(
    db: &Database,
    home_dir: &Path,
    data_dir: &Path,
    media_roots: &[PathBuf],
    xdg_data_home: Option<&Path>,
    game_path: &str,
    remove_shortcut: bool,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<DeletePspGameResult> {
    let (libraries, _, _) = build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
    let (canon_target, _) = validate_psp_game_path_in_libraries(game_path, &libraries)?;
    let canon_str = canon_target.to_string_lossy().into_owned();
    let leaf = canon_target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| canon_str.clone());

    // Locate matching LinDeck-managed per-game Steam shortcut BEFORE trashing so canonicalization matches.
    let matching_appid: Option<u32> = if remove_shortcut {
        let wrapper_path = ppsspp_runtime_dir_with_data(data_dir).join("launch-ppsspp.sh");
        find_primary_steam_root(home_dir)
            .and_then(|root| select_steam_account_for_psp(&root, account_id).ok())
            .and_then(|acc| read_shortcuts_file(Path::new(&acc.shortcuts_vdf_path)).ok())
            .and_then(|shortcuts| {
                shortcuts.into_iter().find_map(|sc| {
                    if !is_lindeck_managed_psp_shortcut(&sc, &wrapper_path) {
                        return None;
                    }
                    let sc_game = extract_game_path_from_launch_options(&sc.launch_options)?;
                    let sc_path = Path::new(&sc_game);
                    if sc_path == canon_target || canonical_or_self(sc_path) == canon_target {
                        Some(sc.appid_u32)
                    } else {
                        None
                    }
                })
            })
    } else {
        None
    };

    let trash_res = trash_entries_with_roots(&[canon_str.clone()], home_dir, xdg_data_home)?;
    if trash_res.trashed_count == 0 {
        let err_detail = if trash_res.errors.is_empty() {
            "移入回收站未生效".to_string()
        } else {
            trash_res.errors.join("；")
        };
        return Err(CoreError::CommandFailed(format!(
            "将 {} 移入回收站失败：{}",
            leaf, err_detail
        )));
    }

    let mut shortcut_removed = false;
    let mut shortcut_cleanup_warning: Option<String> = None;
    let mut orphaned_shortcut_appid: Option<u32> = None;

    if let Some(appid) = matching_appid {
        match remove_psp_steam_shortcut_with_roots(
            home_dir,
            data_dir,
            appid,
            account_id,
            restart_steam,
            manage_live_steam,
        ) {
            Ok(removed) => {
                shortcut_removed = removed;
            }
            Err(err) => {
                shortcut_removed = false;
                orphaned_shortcut_appid = Some(appid);
                shortcut_cleanup_warning = Some(format!(
                    "Steam 快捷方式 (AppID {}) 清理失败：{}",
                    appid, err
                ));
            }
        }
    }

    let message = if shortcut_cleanup_warning.is_some() {
        "游戏镜像已移入回收站，存档已保留。Steam 快捷方式清理失败，可点击重新清理".to_string()
    } else if shortcut_removed {
        format!(
            "已将「{}」移入系统回收站（不会删除存档），并已同步移除对应的 Steam 快捷方式",
            leaf
        )
    } else {
        format!("已将「{}」移入系统回收站（不会删除存档）", leaf)
    };

    Ok(DeletePspGameResult {
        trashed_path: canon_str,
        shortcut_removed,
        shortcut_cleanup_warning,
        orphaned_shortcut_appid,
        message,
    })
}

/// Move a validated PSP game image inside any configured/mounted PSP ROM library to XDG Trash,
/// optionally removing its associated LinDeck-managed per-game Steam shortcut with explicit
/// warning feedback if shortcut cleanup fails.
pub fn delete_psp_game_file(
    db: &Database,
    game_path: &str,
    remove_shortcut: bool,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<DeletePspGameResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    let xdg_owned = std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    #[cfg(target_os = "linux")]
    let manage_live_steam = true;
    #[cfg(not(target_os = "linux"))]
    let manage_live_steam = false;

    delete_psp_game_file_with_roots(
        db,
        &home,
        &data_dir,
        &mounts,
        xdg_owned.as_deref(),
        game_path,
        remove_shortcut,
        account_id,
        restart_steam,
        manage_live_steam,
    )
}

/// Resolve and create one of the user-facing PSP folders
/// (`"roms" | "active_roms" | "saves" | "states" | "backups" | "root"`).
pub fn resolve_psp_folder_with_roots(
    db: &Database,
    home_dir: &Path,
    media_roots: &[PathBuf],
    kind: &str,
) -> CoreResult<PathBuf> {
    let dir = match kind.trim().to_ascii_lowercase().as_str() {
        "roms" => psp_roms_dir_with_home(home_dir),
        "active_roms" => {
            let (_libs, active_dir, _) =
                build_psp_rom_libraries_with_roots(db, home_dir, media_roots)?;
            resolve_non_symlink_dir_under_roots(&active_dir, home_dir, media_roots, true)?
        }
        "saves" | "savedata" => psp_savedata_dir_with_home(home_dir),
        "states" | "savestates" => psp_states_dir_with_home(home_dir),
        "backups" => psp_backups_dir_with_home(home_dir),
        "root" => psp_root_dir_with_home(home_dir),
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的 PSP 目录类型：{}（允许：roms / active_roms / saves / states / backups / root）",
                other
            )));
        }
    };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Resolve and create one of the static portable PSP folders (`"roms" | "saves" | "states" | "backups" | "root"`).
pub fn resolve_psp_folder_with_home(home_dir: &Path, kind: &str) -> CoreResult<PathBuf> {
    let dir = match kind.trim().to_ascii_lowercase().as_str() {
        "roms" | "active_roms" => psp_roms_dir_with_home(home_dir),
        "saves" | "savedata" => psp_savedata_dir_with_home(home_dir),
        "states" | "savestates" => psp_states_dir_with_home(home_dir),
        "backups" => psp_backups_dir_with_home(home_dir),
        "root" => psp_root_dir_with_home(home_dir),
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的 PSP 目录类型：{}（允许：roms / active_roms / saves / states / backups / root）",
                other
            )));
        }
    };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Open a portable PSP folder (`"roms" | "active_roms" | "saves" | "states" | "backups" | "root"`)
/// via `xdg-open` in a clean host env.
pub fn open_psp_folder(db: &Database, kind: &str) -> CoreResult<String> {
    let home = resolve_home_dir();
    let mounts = discover_psp_microsd_mounts_linux();
    let dir = resolve_psp_folder_with_roots(db, &home, &mounts, kind)?;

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

#[cfg(any(target_os = "linux", test))]
fn sanitize_stderr_snippet(raw: &str) -> String {
    let collapsed: String = raw
        .chars()
        .map(|c| {
            if c == '\r' || c == '\n' || c == '\t' {
                ' '
            } else if c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let compact = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for ch in compact.chars().take(400) {
        out.push(ch);
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn classify_psp_launch_failure(label: &str, exit_code: Option<i32>, raw_stderr: &str) -> String {
    let lower = raw_stderr.to_ascii_lowercase();
    let snippet = sanitize_stderr_snippet(raw_stderr);
    let code_str = exit_code
        .map(|c| c.to_string())
        .unwrap_or_else(|| "信号中止".into());

    let base = if exit_code == Some(126) || lower.contains("permission denied") {
        format!(
            "{} 启动失败（权限不足 / 退出码 {}）：可执行权限缺失或所在文件系统挂载了 noexec，请点击「修复运行权限」后重试",
            label, code_str
        )
    } else if lower.contains("fusermount")
        || lower.contains("appimage_extract_and_run")
        || lower.contains("cannot mount appimage")
        || lower.contains("libfuse")
    {
        format!(
            "{} 启动失败（AppImage FUSE 挂载异常 / 退出码 {}）：系统 FUSE 挂载受限，可检查 fuse2/fuse3 或设置 APPIMAGE_EXTRACT_AND_RUN=1",
            label, code_str
        )
    } else if lower.contains("error while loading shared libraries")
        || lower.contains("cannot open shared object file")
    {
        format!(
            "{} 启动失败（缺少共享库依赖 / 退出码 {}）：检测到动态链接库加载失败，请检查系统图形/音频运行库或重新安装最新版 AppImage",
            label, code_str
        )
    } else {
        format!("{} 启动后立即异常退出（退出码 {}）", label, code_str)
    };

    if snippet.is_empty() {
        base
    } else {
        format!("{}。错误输出：{}", base, snippet)
    }
}

/// Observe a spawned PPSSPP child process for up to `timeout` (`50ms` ticks) while draining stderr
/// in a background thread capped at 8 KiB (continuing to drain until EOF so a long-running child
/// never hits `SIGPIPE` or blocks on a full pipe).
///
/// - Non-zero exit within `timeout` -> returns classified Chinese error + stderr snippet.
/// - Clean exit `0` OR still running past `timeout` -> hands child to `reap_child_process` and returns `Ok(())`.
#[cfg(any(target_os = "linux", test))]
fn observe_psp_launch(
    mut child: std::process::Child,
    label: &str,
    timeout: Duration,
) -> CoreResult<()> {
    let stderr_buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let stderr_done = Arc::new(AtomicBool::new(true));

    if let Some(mut stderr_pipe) = child.stderr.take() {
        stderr_done.store(false, Ordering::Release);
        let buf_clone = Arc::clone(&stderr_buf);
        let done_clone = Arc::clone(&stderr_done);
        let _ = std::thread::Builder::new()
            .name("lindeck-psp-stderr".into())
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
                            // Continue draining pipe past cap to prevent SIGPIPE / pipe stall!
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
                // Wait briefly (<= 200ms) for the stderr reader thread to observe pipe EOF.
                for _ in 0..10 {
                    if stderr_done.load(Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                let raw_stderr = String::from_utf8_lossy(&stderr_buf.lock()).into_owned();
                return Err(CoreError::CommandFailed(classify_psp_launch_failure(
                    label,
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
                    "监控 {} 进程启动状态失败：{}",
                    label, e
                )));
            }
        }
    }
}

/// Launch PPSSPP directly on Desktop Mode via `launch-ppsspp.sh` (optional validated PSP game path
/// across any configured/mounted ROM library), verifying runtime health pre-launch and observing
/// startup for 2 seconds with bounded stderr capture.
pub fn launch_psp_desktop(db: &Database, game_path: Option<&str>) -> CoreResult<String> {
    let home = resolve_home_dir();
    let runtime_dir = ppsspp_runtime_dir();
    let mounts = discover_psp_microsd_mounts_linux();

    let (health, health_detail, _) = check_psp_runtime_health(&runtime_dir);
    match health.as_str() {
        "not_installed" => {
            return Err(CoreError::NotFound(
                "尚未安装 PPSSPP 模拟器本体，请先完成步骤 1 一键安装".into(),
            ));
        }
        "corrupted" => {
            return Err(CoreError::SecurityViolation(format!(
                "PPSSPP 运行时文件已损坏，请先重新安装后再启动（{}）",
                health_detail.unwrap_or_else(|| "校验未通过".into())
            )));
        }
        "missing_exec_perm" => {
            return Err(CoreError::CommandFailed(
                "PPSSPP.AppImage 缺少可执行权限 (+x)，请先点击「修复运行权限」后再启动".into(),
            ));
        }
        _ => {}
    }

    ensure_psp_user_dirs_with_home(&home)?;
    let wrapper_path = write_ppsspp_wrapper_script(&runtime_dir)?;
    let (libraries, _, _) = build_psp_rom_libraries_with_roots(db, &home, &mounts)?;

    let validated_game = match game_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(validate_psp_game_path_in_libraries(raw, &libraries)?.0),
        None => None,
    };

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        let mut cmd = host_command(&wrapper_path);
        if let Some(ref game) = validated_game {
            cmd.arg(game);
        }
        let child = cmd
            .current_dir(&runtime_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动 PPSSPP 失败：{}", e)))?;

        observe_psp_launch(child, "PPSSPP", PSP_LAUNCH_OBSERVE_TIMEOUT)?;

        Ok(match validated_game {
            Some(ref game) => format!(
                "已在桌面模式启动 PPSSPP 并直接加载：{}",
                game.file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| game.display().to_string())
            ),
            None => "已在桌面模式启动 PPSSPP（已自动隔离便携存档目录 ~/Games/PSP/memstick）".into(),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (wrapper_path, validated_game);
        Err(CoreError::UnsupportedPlatform(
            "桌面模式启动 PPSSPP 仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Comprehensive Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::steam_vdf::{
        crc32_ieee, serialize_binary_vdf, upsert_compat_tool_mapping_file, BinaryVdfValue,
    };
    use std::process::Stdio;
    use uuid::Uuid;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_emu_{}_{}", tag, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn temp_test_db(root: &Path) -> Database {
        Database::open(&root.join("lindeck_test.db")).expect("open test sqlite db")
    }

    fn cached_valid_appimage_fixture() -> &'static (Vec<u8>, String) {
        static FIXTURE: OnceLock<(Vec<u8>, String)> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            let bytes = build_elf64_x86_64_bytes(MIN_PPSSPP_APPIMAGE_BYTES as usize);
            let sha = format!("{:x}", Sha256::digest(&bytes));
            (bytes, sha)
        })
    }

    fn install_valid_test_runtime(data_dir: &Path) -> PathBuf {
        let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let (bytes, sha) = cached_valid_appimage_fixture();
        let appimage = runtime_dir.join("PPSSPP.AppImage");
        std::fs::write(&appimage, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&appimage, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let meta = EmulatorRuntimeMeta {
            emulator_id: "psp".into(),
            runtime_id: "ppsspp".into(),
            version: "v2.0".into(),
            source: "gitcode".into(),
            asset_name: "PPSSPP-v2.0-anylinux-x86_64.AppImage".into(),
            sha256: sha.clone(),
            size_bytes: bytes.len() as u64,
            upstream_repo: "hrydgard/ppsspp".into(),
            license: "GPL-2.0-or-later".into(),
            installed_at: "2026-12-15T00:00:00Z".into(),
        };
        std::fs::write(
            runtime_dir.join("runtime-meta.json"),
            serde_json::to_vec_pretty(&meta).unwrap(),
        )
        .unwrap();
        let _ = write_ppsspp_wrapper_script(&runtime_dir).unwrap();
        invalidate_runtime_sha256_cache(&appimage);
        runtime_dir
    }

    /// Build a raw Stored ZIP buffer with explicit `version_made_by` & `external_attrs`
    /// so tests can construct adversarial Zip-Slip, symlink, and disallowed-path archives.
    fn build_synthetic_raw_zip(entries: &[(&str, &[u8], u16, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();

        for &(name, data, version_made_by, external_attrs) in entries {
            let local_off = out.len() as u32;
            let name_bytes = name.as_bytes();
            let crc = crc32_ieee(data);
            let sz = data.len() as u32;

            // Local File Header
            out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0x0800u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            // Central Directory Header
            cd.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
            cd.extend_from_slice(&version_made_by.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0x0800u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&external_attrs.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);

        // End of Central Directory
        out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// Build a valid synthetic Sony `PARAM.SFO` binary for deterministic offline testing.
    fn build_synthetic_param_sfo(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut key_table = Vec::new();
        let mut data_table = Vec::new();
        let mut index_entries: Vec<(u16, u16, u32, u32, u32)> = Vec::new();

        for (k, v) in pairs {
            let key_off = key_table.len() as u16;
            key_table.extend_from_slice(k.as_bytes());
            key_table.push(0);

            let data_off = data_table.len() as u32;
            let mut val_bytes = v.as_bytes().to_vec();
            val_bytes.push(0);
            let data_len = val_bytes.len() as u32;
            // Align max_len to 4-byte boundary like real PSP PARAM.SFO files
            let data_max_len = (data_len + 3) & !3;
            data_table.extend_from_slice(&val_bytes);
            while data_table.len() < (data_off + data_max_len) as usize {
                data_table.push(0);
            }

            index_entries.push((key_off, 0x0204, data_len, data_max_len, data_off));
        }

        // Pad key table to 4-byte boundary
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

    fn build_iso_dir_record(lba: u32, size: u32, is_dir: bool, name: &[u8]) -> Vec<u8> {
        let mut rec_len = 33 + name.len();
        if rec_len % 2 != 0 {
            rec_len += 1;
        }
        let mut rec = vec![0u8; rec_len];
        rec[0] = rec_len as u8;
        rec[2..6].copy_from_slice(&lba.to_le_bytes());
        rec[6..10].copy_from_slice(&lba.to_be_bytes());
        rec[10..14].copy_from_slice(&size.to_le_bytes());
        rec[14..18].copy_from_slice(&size.to_be_bytes());
        rec[25] = if is_dir { 0x02 } else { 0x00 };
        rec[32] = name.len() as u8;
        rec[33..33 + name.len()].copy_from_slice(name);
        rec
    }

    fn build_synthetic_psp_iso(sfo_bytes: &[u8]) -> Vec<u8> {
        const SECTOR: usize = 2048;
        let sfo_sectors = sfo_bytes.len().div_ceil(SECTOR).max(1);
        let mut img = vec![0u8; (20 + sfo_sectors) * SECTOR];

        // Sector 16: Primary Volume Descriptor
        let pvd = &mut img[16 * SECTOR..17 * SECTOR];
        pvd[0] = 0x01;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 0x01;
        pvd[128..130].copy_from_slice(&(SECTOR as u16).to_le_bytes());
        pvd[130..132].copy_from_slice(&(SECTOR as u16).to_be_bytes());
        let root_rec = build_iso_dir_record(18, SECTOR as u32, true, &[0x00]);
        pvd[156..156 + root_rec.len()].copy_from_slice(&root_rec);

        // Sector 17: Volume Descriptor Set Terminator
        let term = &mut img[17 * SECTOR..18 * SECTOR];
        term[0] = 0xFF;
        term[1..6].copy_from_slice(b"CD001");
        term[6] = 0x01;

        // Sector 18: Root directory containing `.`, `..`, and `PSP_GAME` (LBA 19)
        let mut root_dir = Vec::new();
        root_dir.extend_from_slice(&build_iso_dir_record(18, SECTOR as u32, true, &[0x00]));
        root_dir.extend_from_slice(&build_iso_dir_record(18, SECTOR as u32, true, &[0x01]));
        root_dir.extend_from_slice(&build_iso_dir_record(19, SECTOR as u32, true, b"PSP_GAME"));
        img[18 * SECTOR..18 * SECTOR + root_dir.len()].copy_from_slice(&root_dir);

        // Sector 19: PSP_GAME directory containing `PARAM.SFO;1` (LBA 20)
        let mut psp_game_dir = Vec::new();
        psp_game_dir.extend_from_slice(&build_iso_dir_record(19, SECTOR as u32, true, &[0x00]));
        psp_game_dir.extend_from_slice(&build_iso_dir_record(18, SECTOR as u32, true, &[0x01]));
        psp_game_dir.extend_from_slice(&build_iso_dir_record(
            20,
            sfo_bytes.len() as u32,
            false,
            b"PARAM.SFO;1",
        ));
        img[19 * SECTOR..19 * SECTOR + psp_game_dir.len()].copy_from_slice(&psp_game_dir);

        // Sector 20+: PARAM.SFO payload
        img[20 * SECTOR..20 * SECTOR + sfo_bytes.len()].copy_from_slice(sfo_bytes);
        img
    }

    fn build_synthetic_pbp(sfo_bytes: &[u8]) -> Vec<u8> {
        let sfo_start = 40u32;
        let sfo_end = sfo_start + sfo_bytes.len() as u32;
        let mut out = Vec::with_capacity(sfo_end as usize + 16);
        out.extend_from_slice(b"\x00PBP");
        out.extend_from_slice(&0x0001_0000u32.to_le_bytes());
        out.extend_from_slice(&sfo_start.to_le_bytes());
        for _ in 0..7 {
            out.extend_from_slice(&sfo_end.to_le_bytes());
        }
        out.extend_from_slice(sfo_bytes);
        out.extend_from_slice(b"EXTRA_DATA");
        out
    }

    fn build_elf64_x86_64_bytes(size: usize) -> Vec<u8> {
        let mut data = vec![0u8; size.max(64)];
        data[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        data[4] = 2; // ELFCLASS64
        data[5] = 1; // ELFDATA2LSB
        data[6] = 1; // EV_CURRENT
        data[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        data[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
        data
    }

    #[test]
    fn ini_patcher_is_idempotent_and_preserves_comments_and_untouched_sections() {
        let original = "\
# User custom header comment\n\
[General]\n\
; keep my comment\n\
Language = en_US\n\
EnableCheats = True\n\
Language = ja_JP\n\
\n\
[Audio]\n\
GlobalVolume = 7\n\
\n\
[Graphics]\n\
ShowFPSCounter = 1\n\
SkipBufferEffects = True\n\
";
        let gen_kv = vec![
            ("Language", "zh_CN".to_string()),
            ("CheckForNewVersion", "False".to_string()),
        ];
        let gfx_kv = vec![
            ("GraphicsBackend", "3 (VULKAN)".to_string()),
            ("SkipBufferEffects", "False".to_string()),
            ("VerticalSync", "True".to_string()),
        ];
        let sys_kv = vec![("GameLanguage", "11".to_string())];

        let patches: &[(&str, &[(&str, String)])] = &[
            ("General", &gen_kv),
            ("Graphics", &gfx_kv),
            ("SystemParam", &sys_kv),
        ];

        let once = patch_ini_sections(original, patches);
        assert!(once.contains("# User custom header comment"));
        assert!(once.contains("; keep my comment"));
        assert!(once.contains("EnableCheats = True"));
        assert!(once.contains("[Audio]\nGlobalVolume = 7"));
        assert!(once.contains("ShowFPSCounter = 1"));
        assert!(once.contains("Language = zh_CN"));
        assert_eq!(
            once.lines()
                .filter(|l| l.starts_with("Language = "))
                .count(),
            1,
            "duplicates collapsed"
        );
        assert!(once.contains("CheckForNewVersion = False"));
        assert!(once.contains("GraphicsBackend = 3 (VULKAN)"));
        assert!(once.contains("SkipBufferEffects = False"));
        assert!(once.contains("VerticalSync = True"));
        assert!(once.contains("[SystemParam]\nGameLanguage = 11"));
        assert!(!once.contains('\r'), "must output strict LF");

        // Strict idempotency: running a second time must produce exact same bytes.
        let twice = patch_ini_sections(&once, patches);
        assert_eq!(once, twice);
    }

    #[test]
    fn golden_preset_writes_verified_v2_keys_and_complete_steam_deck_controls() {
        let root = temp_test_dir("preset");
        let res = apply_psp_golden_preset_with_home(
            &root,
            ApplyPspPresetRequest {
                internal_resolution: Some(4),
                graphics_backend: Some("vulkan".into()),
                button_confirm_cross: Some(true),
                apply_controls: Some(true),
            },
        )
        .expect("apply golden preset");

        assert_eq!(res.internal_resolution, 4);
        assert_eq!(res.graphics_backend, "vulkan");

        let cfg_text = std::fs::read_to_string(&res.config_path).expect("read ppsspp.ini");
        assert!(cfg_text.contains("Language = zh_CN"));
        assert!(cfg_text.contains("DefaultTab = 1"));
        assert!(cfg_text.contains("CheckForNewVersion = False"));
        assert!(cfg_text.contains("FirstRun = False"));
        assert!(cfg_text.contains("GraphicsBackend = 3 (VULKAN)"));
        assert!(cfg_text.contains("InternalResolution = 4"));
        assert!(cfg_text.contains("FullScreen = True"));
        assert!(cfg_text.contains("SkipBufferEffects = False"));
        assert!(cfg_text.contains("AnisotropyLevel = 4"));
        assert!(cfg_text.contains("VerticalSync = True"));
        assert!(cfg_text.contains("DisplayCropTo16x9 = True"));
        assert!(cfg_text.contains("VulkanDisableImplicitLayers = False"));
        assert!(cfg_text.contains("GameLanguage = 11"));
        assert!(cfg_text.contains("ButtonPreference = 1"));
        assert!(!cfg_text.contains('\r'));

        let ctrl_text = std::fs::read_to_string(&res.controls_path).expect("read controls.ini");
        assert!(!ctrl_text.contains('\r'));
        // Verify ALL 24 ControlMapping keys are present so PPSSPP KeyMap::LoadFromIni never erases keys!
        for &(k, v) in PSP_STEAM_DECK_CONTROL_MAPPINGS {
            let expected_line = format!("{} = {}", k, v);
            assert!(
                ctrl_text.lines().any(|l| l == expected_line),
                "missing expected controls.ini mapping: {}",
                expected_line
            );
        }
        assert!(ctrl_text.contains("L = 1-45,10-193"));
        assert!(ctrl_text.contains("R = 1-51,10-192"));
        assert!(ctrl_text.contains("Pause = 1-111,10-4034,10-106:10-107"));
        assert!(ctrl_text.contains("Analog speed = 10-4036"));

        let state = inspect_psp_preset_state(&psp_system_dir_with_home(&root));
        assert!(state.config_exists);
        assert!(state.controls_exists);
        assert!(state.golden_preset_applied);
        assert_eq!(state.language, "zh_CN");
        assert_eq!(state.graphics_backend, "vulkan");
        assert_eq!(state.internal_resolution, 4);
        assert!(!state.skip_buffer_effects);
        assert!(state.gamepad_l1_r1_fixed);
        assert!(state.pause_hotkey_configured);

        // Switching to OpenGL 2x + O-confirm creates `.lindeck.bak` backup and updates cleanly
        let res2 = apply_psp_golden_preset_with_home(
            &root,
            ApplyPspPresetRequest {
                internal_resolution: Some(2),
                graphics_backend: Some("opengl".into()),
                button_confirm_cross: Some(false),
                apply_controls: Some(false),
            },
        )
        .expect("apply opengl 2x");
        assert_eq!(res2.graphics_backend, "opengl");
        assert_eq!(res2.internal_resolution, 2);
        assert!(psp_system_dir_with_home(&root)
            .join("ppsspp.ini.lindeck.bak")
            .is_file());
        let cfg2 = std::fs::read_to_string(&res2.config_path).unwrap();
        assert!(cfg2.contains("GraphicsBackend = 0 (OPENGL)"));
        assert!(cfg2.contains("InternalResolution = 2"));
        assert!(cfg2.contains("ButtonPreference = 0"));

        // Quick resolution switch omitting `button_confirm_cross` MUST preserve existing `ButtonPreference = 0`!
        let res3 = apply_psp_golden_preset_with_home(
            &root,
            ApplyPspPresetRequest {
                internal_resolution: Some(4),
                graphics_backend: Some("vulkan".into()),
                button_confirm_cross: None,
                apply_controls: Some(false),
            },
        )
        .expect("quick switch resolution preserving button preference");
        let cfg3 = std::fs::read_to_string(&res3.config_path).unwrap();
        assert!(cfg3.contains("InternalResolution = 4"));
        assert!(cfg3.contains("ButtonPreference = 0"));

        // Invalid resolution or backend rejected
        assert!(apply_psp_golden_preset_with_home(
            &root,
            ApplyPspPresetRequest {
                internal_resolution: Some(8),
                ..Default::default()
            }
        )
        .is_err());
        assert!(apply_psp_golden_preset_with_home(
            &root,
            ApplyPspPresetRequest {
                graphics_backend: Some("dx11".into()),
                ..Default::default()
            }
        )
        .is_err());

        // Broken stock SDL3 L1/R1 (10-194 / 10-195) is accurately detected as unfixed
        std::fs::write(
            &res.controls_path,
            "[ControlMapping]\nL = 10-194\nR = 10-195\nPause = 1-111\n",
        )
        .unwrap();
        let broken_state = inspect_psp_preset_state(&psp_system_dir_with_home(&root));
        assert!(!broken_state.gamepad_l1_r1_fixed);
        assert!(!broken_state.pause_hotkey_configured);
        assert!(!broken_state.golden_preset_applied);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_synthetic_param_sfo_iso_and_pbp_safely_without_panics() {
        let root = temp_test_dir("sfo");

        // 1. Direct PARAM.SFO parsing (including embedded newline normalization)
        let sfo_sh = build_synthetic_param_sfo(&[
            ("DISC_ID", "ULUS10285"),
            ("TITLE", "Silent Hill:\nOrigins"),
        ]);
        assert_eq!(
            parse_param_sfo(&sfo_sh),
            (Some("Silent Hill: Origins".into()), Some("ULUS10285".into()))
        );

        // 2. Synthetic ISO9660 `.iso` containing PSP_GAME/PARAM.SFO
        let iso_path = root.join("silent_hill_origins.iso");
        std::fs::write(&iso_path, build_synthetic_psp_iso(&sfo_sh)).unwrap();
        assert_eq!(
            read_psp_metadata(&iso_path),
            (Some("Silent Hill: Origins".into()), Some("ULUS10285".into()))
        );

        // 3. Synthetic `.pbp` containing PARAM.SFO
        let sfo_mh = build_synthetic_param_sfo(&[
            ("TITLE", "Monster Hunter Portable 3rd"),
            ("DISC_ID", "NPJH50398"),
        ]);
        let pbp_path = root.join("EBOOT.PBP");
        std::fs::write(&pbp_path, build_synthetic_pbp(&sfo_mh)).unwrap();
        assert_eq!(
            read_psp_metadata(&pbp_path),
            (
                Some("Monster Hunter Portable 3rd".into()),
                Some("NPJH50398".into())
            )
        );

        // 4. Malformed / truncated / out-of-bounds inputs MUST never panic
        assert_eq!(parse_param_sfo(b""), (None, None));
        assert_eq!(parse_param_sfo(b"\x00PSFshort"), (None, None));
        let mut crafted = vec![0u8; 64];
        crafted[0..4].copy_from_slice(b"\x00PSF");
        crafted[8..12].copy_from_slice(&u32::MAX.to_le_bytes()); // OOB key_table_start
        crafted[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        crafted[16..20].copy_from_slice(&999_999u32.to_le_bytes());
        assert_eq!(parse_param_sfo(&crafted), (None, None));

        // Oversized buffer (> 64 KiB) cleanly rejected
        let oversized = vec![0u8; MAX_SFO_READ_BYTES + 16];
        assert_eq!(parse_param_sfo(&oversized), (None, None));

        // Truncated .iso and .pbp files cleanly fall back to (None, None)
        let bad_iso = root.join("corrupt.iso");
        std::fs::write(&bad_iso, b"not an iso at all").unwrap();
        assert_eq!(read_psp_metadata(&bad_iso), (None, None));

        let bad_pbp = root.join("corrupt.pbp");
        let mut bad_pbp_bytes = vec![0u8; 40];
        bad_pbp_bytes[0..4].copy_from_slice(b"\x00PBP");
        bad_pbp_bytes[8..12].copy_from_slice(&99999u32.to_le_bytes());
        bad_pbp_bytes[12..16].copy_from_slice(&100000u32.to_le_bytes());
        std::fs::write(&bad_pbp, &bad_pbp_bytes).unwrap();
        assert_eq!(read_psp_metadata(&bad_pbp), (None, None));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn validates_elf64_x86_64_headers_and_size_bounds() {
        let root = temp_test_dir("elf");

        let valid = root.join("valid.AppImage");
        std::fs::write(&valid, build_elf64_x86_64_bytes(4096)).unwrap();
        assert_eq!(verify_elf64_x86_64_binary(&valid, 1024, 8192).unwrap(), 4096);

        // Size below min or above max rejected
        assert!(verify_elf64_x86_64_binary(&valid, 5000, 8192).is_err());
        assert!(verify_elf64_x86_64_binary(&valid, 100, 2048).is_err());

        // HTML error page / wrong magic rejected
        let html = root.join("error.AppImage");
        std::fs::write(&html, vec![b'<'; 2048]).unwrap();
        assert!(matches!(
            verify_elf64_x86_64_binary(&html, 100, 8192),
            Err(CoreError::SecurityViolation(_))
        ));

        // ARM64 (e_machine = 183) rejected
        let arm64 = root.join("arm64.AppImage");
        let mut arm_bytes = build_elf64_x86_64_bytes(2048);
        arm_bytes[18..20].copy_from_slice(&183u16.to_le_bytes());
        std::fs::write(&arm64, &arm_bytes).unwrap();
        assert!(matches!(
            verify_elf64_x86_64_binary(&arm64, 100, 8192),
            Err(CoreError::SecurityViolation(_))
        ));

        // ELF32 (class = 1) rejected
        let elf32 = root.join("elf32.AppImage");
        let mut e32 = build_elf64_x86_64_bytes(2048);
        e32[4] = 1;
        std::fs::write(&elf32, &e32).unwrap();
        assert!(matches!(
            verify_elf64_x86_64_binary(&elf32, 100, 8192),
            Err(CoreError::SecurityViolation(_))
        ));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_manifest_schema_url_allowlist_and_part_reassembly() {
        let sha_part = "a".repeat(64);
        let manifest_json = format!(
            r#"{{
              "schema_version": 1,
              "generated_at": "2026-12-13T00:00:00Z",
              "runtimes": [{{
                "emulator_id": "psp",
                "runtime_id": "ppsspp",
                "display_name": "PPSSPP (PSP 开源模拟器)",
                "version": "v2.0",
                "upstream_repo": "hrydgard/ppsspp",
                "upstream_tag": "v2.0",
                "license": "GPL-2.0-or-later",
                "format": "appimage",
                "asset_name": "PPSSPP-v2.0-anylinux-x86_64.AppImage",
                "sha256": "{sha}",
                "size_bytes": 60940026,
                "parts": [{{
                  "name": "PPSSPP-v2.0-anylinux-x86_64.AppImage",
                  "sha256": "{sha}",
                  "size_bytes": 60940026,
                  "gitcode_url": "https://gitcode.com/alltogether/lindeck/releases/download/emulator-runtimes/PPSSPP-v2.0-anylinux-x86_64.AppImage",
                  "github_url": "https://github.com/Hukerr/lindeck/releases/download/emulator-runtimes/PPSSPP-v2.0-anylinux-x86_64.AppImage"
                }}]
              }}]
            }}"#,
            sha = sha_part
        );
        let entry = parse_and_validate_psp_manifest(&manifest_json).expect("valid manifest");
        assert_eq!(entry.version, "v2.0");
        assert_eq!(entry.parts.len(), 1);
        assert_eq!(entry.size_bytes, 60_940_026);

        // Strict HTTPS-443 host allowlist checks
        assert!(validate_emulator_mirror_url(
            "https://file-cdn.gitcode.com/foo/bar?auth_key=123",
            "gitcode"
        )
        .is_ok());
        assert!(validate_emulator_mirror_url(
            "https://release-assets.githubusercontent.com:443/pkg",
            "github"
        )
        .is_ok());
        // Reject HTTP, non-443, userinfo `@`, query-authority spoof, evil host
        assert!(validate_emulator_mirror_url("http://gitcode.com/a", "gitcode").is_err());
        assert!(validate_emulator_mirror_url("https://gitcode.com:8443/a", "gitcode").is_err());
        assert!(
            validate_emulator_mirror_url("https://gitcode.com@evil.com/a", "gitcode").is_err()
        );
        assert!(
            validate_emulator_mirror_url("https://evil.com?gitcode.com/a", "gitcode").is_err()
        );
        assert!(validate_emulator_mirror_url("https://evil.com/a", "github").is_err());

        // Multi-part reassembly + constant-time SHA-256 verification
        let root = temp_test_dir("reassemble");
        let p0 = root.join("app.part00");
        let p1 = root.join("app.part01");
        let bytes0 = b"hello-ppsspp-part-0-";
        let bytes1 = b"world-ppsspp-part-1!";
        std::fs::write(&p0, bytes0).unwrap();
        std::fs::write(&p1, bytes1).unwrap();

        let sha0 = format!("{:x}", Sha256::digest(bytes0));
        let sha1 = format!("{:x}", Sha256::digest(bytes1));
        let mut combined = Vec::new();
        combined.extend_from_slice(bytes0);
        combined.extend_from_slice(bytes1);
        let full_sha = format!("{:x}", Sha256::digest(&combined));

        let out_file = root.join("assembled.AppImage");
        let total = assemble_verified_parts(
            &[(p0.clone(), sha0.clone()), (p1.clone(), sha1.clone())],
            &out_file,
            &full_sha,
        )
        .expect("assemble valid chunks");
        assert_eq!(total as usize, combined.len());
        assert_eq!(std::fs::read(&out_file).unwrap(), combined);

        // Tampered expected SHA fails closed and deletes temp output
        let out_bad = root.join("bad.AppImage");
        let wrong_sha = "0".repeat(64);
        assert!(matches!(
            assemble_verified_parts(&[(p0, sha0), (p1, sha1)], &out_bad, &wrong_sha),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(!out_bad.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn escapes_and_roundtrips_steam_launch_options_safely() {
        let tricky = Path::new("/home/deck/Games/PSP/roms/Silent Hill \"Origins\" ($1) `test`.iso");
        let opts = build_per_game_launch_options(tricky).expect("build launch options");
        assert!(opts.starts_with("--fullscreen --pause-menu-exit \""));
        assert!(opts.contains("\\\"Origins\\\""));
        assert!(opts.contains("\\$1"));
        assert!(opts.contains("\\`test\\`"));

        let extracted =
            extract_game_path_from_launch_options(&opts).expect("extract game path back");
        assert_eq!(extracted, tricky.to_string_lossy());

        // Console mode `--fullscreen` extracts None
        assert_eq!(extract_game_path_from_launch_options("--fullscreen"), None);

        // Control characters & Steam `%command%` placeholder rejected
        assert!(matches!(
            escape_steam_launch_arg_double_quoted("/tmp/a\nb.iso"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            escape_steam_launch_arg_double_quoted("/tmp/a\0b.iso"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            escape_steam_launch_arg_double_quoted("/tmp/a\tb.iso"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            escape_steam_launch_arg_double_quoted("/tmp/a\x1bb.iso"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            escape_steam_launch_arg_double_quoted("/home/deck/Games/PSP/roms/%command%.iso"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            build_per_game_launch_options(Path::new("/home/deck/Games/PSP/roms/evil_%COMMAND%_game.iso")),
            Err(CoreError::SecurityViolation(_))
        ));
    }

    #[test]
    fn enforces_path_containment_for_delete_psp_game_file() {
        let root = temp_test_dir("delete_guard");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let xdg = home.join(".local/share");
        ensure_psp_user_dirs_with_home(&home).unwrap();
        let roms = psp_roms_dir_with_home(&home);

        // Legitimate game inside ~/Games/PSP/roms/
        let good_iso = roms.join("Patapon.iso");
        std::fs::write(&good_iso, b"dummy iso").unwrap();

        // Sensitive file OUTSIDE roms/ (even with .iso extension!)
        let docs = home.join("Documents");
        std::fs::create_dir_all(&docs).unwrap();
        let outside_iso = docs.join("backup.iso");
        std::fs::write(&outside_iso, b"do not delete").unwrap();

        // Non-PSP file INSIDE roms/
        let readme = roms.join("notes.txt");
        std::fs::write(&readme, b"keep me").unwrap();

        // 1. Outside file MUST be rejected
        assert!(matches!(
            delete_psp_game_file_with_roots(
                &db,
                &home,
                &data,
                &[],
                Some(&xdg),
                &outside_iso.to_string_lossy(),
                false,
                None,
                false,
                false
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(outside_iso.is_file(), "outside file must stay intact");

        // 2. Traversal path `roms/../../Documents/backup.iso` MUST be rejected
        let traversal = roms.join("..").join("..").join("..").join("Documents").join("backup.iso");
        assert!(matches!(
            validate_psp_game_path_contained(&traversal.to_string_lossy(), &roms),
            Err(CoreError::SecurityViolation(_))
        ));

        // 3. Non-PSP file inside roms/ MUST be rejected
        assert!(matches!(
            delete_psp_game_file_with_roots(
                &db,
                &home,
                &data,
                &[],
                Some(&xdg),
                &readme.to_string_lossy(),
                false,
                None,
                false,
                false
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(readme.is_file());

        // 4. Legitimate PSP game inside roms/ moves safely to Trash
        let del = delete_psp_game_file_with_roots(
            &db,
            &home,
            &data,
            &[],
            Some(&xdg),
            &good_iso.to_string_lossy(),
            false,
            None,
            false,
            false,
        )
        .expect("trash contained iso");
        assert!(!good_iso.exists(), "game should be moved out of roms/");
        assert!(!del.shortcut_removed);
        assert!(del.shortcut_cleanup_warning.is_none());
        assert!(del.orphaned_shortcut_appid.is_none());
        assert!(xdg.join("Trash/files/Patapon.iso").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_and_remove_native_linux_psp_shortcuts_strip_stale_proton_and_link_games() {
        let root = temp_test_dir("shortcuts");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let steam_root = home.join(".local/share/Steam");
        let userdata_cfg = steam_root.join("userdata/123456/config");
        let steam_cfg = steam_root.join("config");
        std::fs::create_dir_all(&userdata_cfg).unwrap();
        std::fs::create_dir_all(&steam_cfg).unwrap();

        // Seed minimal shortcuts.vdf and config.vdf
        let shortcuts_vdf = userdata_cfg.join("shortcuts.vdf");
        std::fs::write(
            &shortcuts_vdf,
            serialize_binary_vdf(&[("shortcuts".into(), BinaryVdfValue::Map(Vec::new()))]),
        )
        .unwrap();
        let config_vdf = steam_cfg.join("config.vdf");
        std::fs::write(
            &config_vdf,
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();

        // Create verified runtime AppImage + portable game ISO
        let runtime_dir = install_valid_test_runtime(&data);
        ensure_psp_user_dirs_with_home(&home).unwrap();
        let roms = psp_roms_dir_with_home(&home);
        let iso_path = roms.join("SilentHill.iso");
        let sfo = build_synthetic_param_sfo(&[
            ("TITLE", "Silent Hill: Origins"),
            ("DISC_ID", "ULUS10285"),
        ]);
        std::fs::write(&iso_path, build_synthetic_psp_iso(&sfo)).unwrap();

        // 1. Sync Console shortcut
        let console_res = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("123456".into()),
                game_path: None,
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync console shortcut");
        assert!(!console_res.is_per_game);
        assert_eq!(console_res.app_name, PSP_CONSOLE_SHORTCUT_NAME);

        // Verify wrapper was written with LF endings & DISABLE_AUTO_UPDATES=1
        let wrapper = std::fs::read_to_string(runtime_dir.join("launch-ppsspp.sh")).unwrap();
        assert!(wrapper.contains("DISABLE_AUTO_UPDATES=1"));
        assert!(wrapper.contains("--memstick"));
        assert!(!wrapper.contains('\r'));

        // Inject a stale Proton mapping for the console shortcut, then re-sync to verify it gets purged!
        upsert_compat_tool_mapping_file(&config_vdf, console_res.appid_u32, "proton_experimental")
            .unwrap();
        assert!(read_compat_tool_mapping_file(&config_vdf).contains_key(&console_res.appid_u32));

        let console_res2 = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("123456".into()),
                game_path: None,
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("re-sync console shortcut clears stale proton");
        assert_eq!(console_res2.appid_u32, console_res.appid_u32);
        assert!(console_res2.cleared_stale_proton);
        assert!(!read_compat_tool_mapping_file(&config_vdf).contains_key(&console_res.appid_u32));

        // 2. Sync per-game shortcut
        let game_res = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("123456".into()),
                game_path: Some(iso_path.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync per-game shortcut");
        assert!(game_res.is_per_game);
        assert_eq!(game_res.app_name, "Silent Hill: Origins (PSP)");

        // 3. Inspect hub links both console shortcut and per-game shortcut
        let overview =
            inspect_psp_hub_with_roots(&db, &home, &data, &[], Some("123456")).expect("inspect hub");
        assert!(overview.runtime_installed);
        assert_eq!(overview.runtime_health, "ready");
        assert!(!overview.requires_bios);
        assert!(overview.console_shortcut.is_some());
        assert_eq!(overview.games.len(), 1);
        assert_eq!(overview.games[0].title, "Silent Hill: Origins");
        assert_eq!(overview.games[0].disc_id.as_deref(), Some("ULUS10285"));
        assert_eq!(overview.games[0].steam_shortcut_appid, Some(game_res.appid_u32));
        assert_eq!(overview.games[0].library_id, "internal");
        assert_eq!(overview.games[0].library_kind, "internal");

        // 4. Remove per-game shortcut
        let removed = remove_psp_steam_shortcut_with_roots(
            &home,
            &data,
            game_res.appid_u32,
            Some("123456"),
            false,
            false,
        )
        .expect("remove per-game shortcut");
        assert!(removed);
        let overview_after =
            inspect_psp_hub_with_roots(&db, &home, &data, &[], Some("123456")).expect("inspect hub");
        assert_eq!(overview_after.games[0].steam_shortcut_appid, None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn imports_disc_images_atomically_and_builds_lan_drop_config() {
        let root = temp_test_dir("import");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let src_dir = root.join("src");
        let roms_dir = root.join("roms");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();

        let iso = src_dir.join("TestGame.iso");
        let junk = src_dir.join("readme.txt");
        std::fs::write(&iso, b"iso-bytes-123").unwrap();
        std::fs::write(&junk, b"ignore").unwrap();

        let res = import_psp_game_files_into(
            vec![
                iso.to_string_lossy().into_owned(),
                junk.to_string_lossy().into_owned(),
            ],
            &roms_dir,
        )
        .expect("import files");
        assert_eq!(res.imported_games, vec!["TestGame.iso".to_string()]);
        assert_eq!(res.skipped_files, vec!["readme.txt".to_string()]);
        assert_eq!(std::fs::read(roms_dir.join("TestGame.iso")).unwrap(), b"iso-bytes-123");

        let cfg = psp_lan_drop_config_with_roots(
            &db,
            &home,
            &[],
            Some("192.168.1.50".into()),
            None,
        )
        .expect("lan drop config");
        assert_eq!(cfg.preferred_ip.as_deref(), Some("192.168.1.50"));
        assert_eq!(cfg.max_file_bytes, 4 * 1024 * 1024 * 1024);
        assert!(cfg.extractor.is_some());
        assert!(cfg.allowed_extensions.contains(&"iso".to_string()));
        assert!(cfg.archive_extensions.contains(&"7z".to_string()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn guards_archive_free_space_and_whitespace_hidden_entries() {
        // 1. Disk headroom enforcement (uncompressed + 64 MiB safety margin)
        let gib = 1024 * 1024 * 1024u64;
        assert!(check_extract_free_space(0, 4 * gib).is_ok()); // non-Linux sentinel
        assert!(check_extract_free_space(2 * gib, gib).is_ok());
        assert!(check_extract_free_space(gib + EXTRACT_DISK_HEADROOM_BYTES, gib).is_ok());
        assert!(check_extract_free_space(gib + EXTRACT_DISK_HEADROOM_BYTES - 1, gib).is_err());
        assert!(check_extract_free_space(500 * 1024 * 1024, u64::MAX).is_err());

        // 2. Hidden & whitespace-padded dotfile/folder bypass rejected during extraction scan
        let root = temp_test_dir("extract_scan");
        std::fs::write(root.join("RealGame.iso"), b"ok").unwrap();
        std::fs::write(root.join(".hidden.iso"), b"no").unwrap();
        std::fs::write(root.join(" .leading_space_hidden.iso"), b"no").unwrap();
        std::fs::create_dir_all(root.join(" .evil_dir")).unwrap();
        std::fs::write(root.join(" .evil_dir").join("EBOOT.PBP"), b"no").unwrap();
        std::fs::create_dir_all(root.join("__MACOSX")).unwrap();
        std::fs::write(root.join("__MACOSX").join("Ghost.iso"), b"no").unwrap();
        std::fs::create_dir_all(root.join("Patapon3")).unwrap();
        std::fs::write(root.join("Patapon3").join("EBOOT.PBP"), b"ok").unwrap();

        let mut found = Vec::new();
        collect_extracted_psp_images(&root, &root, 0, &mut found);
        found.sort_by(|a, b| a.1.cmp(&b.1));
        let names: Vec<&str> = found.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, vec!["Patapon3.pbp", "RealGame.iso"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disambiguates_multi_disc_titles_and_excludes_windows_exe_ppsspp_shortcuts() {
        let root = temp_test_dir("multidisc_exe");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let steam_root = home.join(".local/share/Steam");
        let userdata_cfg = steam_root.join("userdata/777777/config");
        let steam_cfg = steam_root.join("config");
        std::fs::create_dir_all(&userdata_cfg).unwrap();
        std::fs::create_dir_all(&steam_cfg).unwrap();

        let shortcuts_vdf = userdata_cfg.join("shortcuts.vdf");
        std::fs::write(
            &shortcuts_vdf,
            serialize_binary_vdf(&[("shortcuts".into(), BinaryVdfValue::Map(Vec::new()))]),
        )
        .unwrap();
        let config_vdf = steam_cfg.join("config.vdf");
        std::fs::write(
            &config_vdf,
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();

        // Add a Windows `.exe` PPSSPP shortcut with Proton binding — MUST be excluded from native Linux PPSSPP!
        let win_sc = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "PPSSPP Windows".into(),
                exe: "/home/deck/Games/PPSSPP/PPSSPPWindows64.exe".into(),
                start_dir: "/home/deck/Games/PPSSPP".into(),
                icon: None,
                launch_options: Some(String::new()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["Emulator".into(), "PSP".into()],
            },
        )
        .expect("insert windows ppsspp exe shortcut");
        upsert_compat_tool_mapping_file(&config_vdf, win_sc.appid_u32, "proton_experimental")
            .unwrap();

        let runtime_dir = install_valid_test_runtime(&data);
        let wrapper_path = runtime_dir.join("launch-ppsspp.sh");
        assert!(
            !is_lindeck_managed_psp_shortcut(&win_sc, &wrapper_path)
                && !is_external_ppsspp_shortcut(&win_sc, &wrapper_path),
            "Windows .exe shortcut must never be classified as native Linux PPSSPP"
        );

        // Hub inspection must NOT claim Windows `.exe` as console_shortcut or emit stale-Proton warning
        let overview_initial =
            inspect_psp_hub_with_roots(&db, &home, &data, &[], Some("777777")).expect("inspect hub");
        assert!(overview_initial.console_shortcut.is_none());
        assert!(overview_initial.external_shortcuts.is_empty());
        assert!(
            !overview_initial
                .warnings
                .iter()
                .any(|w| w.contains("Proton")),
            "Windows .exe shortcut must not trigger native Linux stale-Proton warning"
        );

        // Create two discs with IDENTICAL PARAM.SFO `TITLE` ("Final Fantasy Type-0")
        ensure_psp_user_dirs_with_home(&home).unwrap();
        let roms = psp_roms_dir_with_home(&home);
        let shared_sfo = build_synthetic_param_sfo(&[
            ("TITLE", "Final Fantasy Type-0"),
            ("DISC_ID", "NPJH50443"),
        ]);
        let disc1 = roms.join("FF_Type0_Disc1.iso");
        let disc2 = roms.join("FF_Type0_Disc2.iso");
        std::fs::write(&disc1, build_synthetic_psp_iso(&shared_sfo)).unwrap();
        std::fs::write(&disc2, build_synthetic_psp_iso(&shared_sfo)).unwrap();

        let sc1 = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("777777".into()),
                game_path: Some(disc1.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync disc 1");
        let sc2 = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("777777".into()),
                game_path: Some(disc2.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync disc 2 without clobbering disc 1");

        assert_ne!(sc1.appid_u32, sc2.appid_u32, "multi-disc shortcuts must have distinct AppIDs");
        assert_eq!(sc1.app_name, "Final Fantasy Type-0 (PSP)");
        assert_ne!(sc1.app_name, sc2.app_name);
        assert!(sc2.app_name.contains("FF Type0 Disc2"));

        let overview_after =
            inspect_psp_hub_with_roots(&db, &home, &data, &[], Some("777777")).expect("inspect hub");
        assert_eq!(overview_after.games.len(), 2);
        let appids: HashSet<u32> = overview_after
            .games
            .iter()
            .filter_map(|g| g.steam_shortcut_appid)
            .collect();
        assert_eq!(appids.len(), 2);
        assert!(appids.contains(&sc1.appid_u32));
        assert!(appids.contains(&sc2.appid_u32));

        let _ = std::fs::remove_dir_all(&root);
    }

    // ==================== P1/P2 Defect Fix & New Feature Regression Tests ====================

    #[test]
    fn normalizes_utf8_bom_and_auto_repairs_duplicate_ini_sections() {
        let root = temp_test_dir("bom_dup_ini");
        ensure_psp_user_dirs_with_home(&root).unwrap();
        let system_dir = psp_system_dir_with_home(&root);

        // (a) PPSSPP v2.0 writes UTF-8 BOM (`\u{FEFF}`) at byte 0 of `ppsspp.ini` & `controls.ini`.
        let bom_ppsspp = "\u{FEFF}[General]\n\
            Language = zh_CN\n\
            FirstRun = False\n\
            \n\
            [Graphics]\n\
            GraphicsBackend = 3 (VULKAN)\n\
            InternalResolution = 4\n\
            SkipBufferEffects = False\n";
        let bom_controls = "\u{FEFF}[ControlMapping]\n\
            L = 1-45,10-193\n\
            R = 1-51,10-192\n\
            Pause = 1-111,10-4034,10-106:10-107\n";
        std::fs::write(system_dir.join("ppsspp.ini"), bom_ppsspp.as_bytes()).unwrap();
        std::fs::write(system_dir.join("controls.ini"), bom_controls.as_bytes()).unwrap();

        let state = inspect_psp_preset_state(&system_dir);
        assert!(state.config_exists);
        assert!(state.controls_exists);
        assert_eq!(state.language, "zh_CN");
        assert_eq!(state.internal_resolution, 4);
        assert!(state.gamepad_l1_r1_fixed);
        assert!(state.pause_hotkey_configured);
        assert!(
            state.golden_preset_applied,
            "BOM-prefixed PPSSPP v2.0 INIs must be recognized as golden_preset_applied == true"
        );

        // (b) Already-corrupted INI with BOM + duplicate `[General]` / `[general]` sections
        //     must be auto-repaired into ONE canonical `[General]` section without BOM!
        let corrupted = "\u{FEFF}[General]\n\
            Language = en_US\n\
            EnableCheats = True\n\
            UserFirstOnly = alpha\n\
            \n\
            [Graphics]\n\
            InternalResolution = 2\n\
            VulkanDisableImplicitLayers = True\n\
            \n\
            [general]\n\
            Language = ja_JP\n\
            EnableCheats = False\n\
            UserSecondOnly = beta\n";

        let gen_patch = vec![
            ("Language", "zh_CN".to_string()),
            ("VulkanDisableImplicitLayers", "False".to_string()),
        ];
        let repaired = patch_ini_sections_with_removals(
            corrupted,
            &[("General", &gen_patch)],
            &[("Graphics", &["VulkanDisableImplicitLayers"])],
        );

        assert!(
            !repaired.starts_with('\u{FEFF}'),
            "output must never carry a UTF-8 BOM"
        );
        assert_eq!(
            repaired
                .lines()
                .filter(|l| l.trim().eq_ignore_ascii_case("[general]"))
                .count(),
            1,
            "duplicate [General] sections must be merged into one canonical section"
        );
        let parsed = parse_ini_sections(&repaired);
        let gen = parsed.get("general").expect("single general section");
        assert_eq!(gen.get("language").map(String::as_str), Some("zh_CN"));
        assert_eq!(
            gen.get("enablecheats").map(String::as_str),
            Some("True"),
            "first occurrence must win for untouched duplicate user key"
        );
        assert_eq!(gen.get("userfirstonly").map(String::as_str), Some("alpha"));
        assert_eq!(gen.get("usersecondonly").map(String::as_str), Some("beta"));
        assert_eq!(
            gen.get("vulkandisableimplicitlayers").map(String::as_str),
            Some("False")
        );

        let gfx = parsed.get("graphics").expect("graphics section");
        assert!(
            !gfx.contains_key("vulkandisableimplicitlayers"),
            "stale [Graphics] VulkanDisableImplicitLayers must be stripped"
        );

        // Re-running must be strictly idempotent
        let repaired_twice = patch_ini_sections_with_removals(
            &repaired,
            &[("General", &gen_patch)],
            &[("Graphics", &["VulkanDisableImplicitLayers"])],
        );
        assert_eq!(repaired, repaired_twice);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn isolates_steam_shortcut_ownership_and_blocks_external_hijack_or_unrelated_delete() {
        let root = temp_test_dir("shortcut_ownership");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let steam_root = home.join(".local/share/Steam");
        let userdata_cfg = steam_root.join("userdata/555555/config");
        let steam_cfg = steam_root.join("config");
        std::fs::create_dir_all(&userdata_cfg).unwrap();
        std::fs::create_dir_all(&steam_cfg).unwrap();

        let shortcuts_vdf = userdata_cfg.join("shortcuts.vdf");
        std::fs::write(
            &shortcuts_vdf,
            serialize_binary_vdf(&[("shortcuts".into(), BinaryVdfValue::Map(Vec::new()))]),
        )
        .unwrap();
        let config_vdf = steam_cfg.join("config.vdf");
        std::fs::write(
            &config_vdf,
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();

        // Insert user's own personal PPSSPP shortcut (`/opt/PPSSPP/PPSSPPSDL`)
        let personal_ppsspp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "My personal PPSSPP".into(),
                exe: "/opt/PPSSPP/PPSSPPSDL".into(),
                start_dir: "/opt/PPSSPP".into(),
                icon: None,
                launch_options: Some("--fullscreen".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["Emulator".into(), "PSP".into()],
            },
        )
        .unwrap();

        // Insert user's Flatpak PPSSPP shortcut
        let flatpak_ppsspp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Flatpak PPSSPP".into(),
                exe: "/usr/bin/flatpak".into(),
                start_dir: "/usr/bin".into(),
                icon: None,
                launch_options: Some("run org.ppsspp.PPSSPP".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![],
            },
        )
        .unwrap();

        // Insert an unrelated text editor shortcut
        let editor_sc = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Kate Text Editor".into(),
                exe: "/usr/bin/kate".into(),
                start_dir: "/usr/bin".into(),
                icon: None,
                launch_options: Some(String::new()),
                allow_desktop_config: true,
                allow_overlay: false,
                tags: vec!["Tools".into()],
            },
        )
        .unwrap();

        let runtime_dir = install_valid_test_runtime(&data);
        let wrapper_path = runtime_dir.join("launch-ppsspp.sh");

        assert!(!is_lindeck_managed_psp_shortcut(&personal_ppsspp, &wrapper_path));
        assert!(is_external_ppsspp_shortcut(&personal_ppsspp, &wrapper_path));
        assert!(!is_lindeck_managed_psp_shortcut(&flatpak_ppsspp, &wrapper_path));
        assert!(is_external_ppsspp_shortcut(&flatpak_ppsspp, &wrapper_path));
        assert!(!is_lindeck_managed_psp_shortcut(&editor_sc, &wrapper_path));
        assert!(!is_external_ppsspp_shortcut(&editor_sc, &wrapper_path));

        // 1. Hub overview exposes external shortcuts read-only without claiming console_shortcut
        let ov_before =
            inspect_psp_hub_with_roots(&db, &home, &data, &[], Some("555555")).unwrap();
        assert!(ov_before.console_shortcut.is_none());
        assert_eq!(ov_before.external_shortcuts.len(), 2);

        // 2. Syncing LinDeck console shortcut MUST create a NEW entry and leave `/opt/PPSSPP/PPSSPPSDL` untouched!
        let synced = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("555555".into()),
                game_path: None,
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync lindeck console shortcut");
        assert_ne!(synced.appid_u32, personal_ppsspp.appid_u32);
        assert_ne!(synced.appid_u32, flatpak_ppsspp.appid_u32);

        let all_after = read_shortcuts_file(&shortcuts_vdf).unwrap();
        let personal_after = all_after
            .iter()
            .find(|s| s.appid_u32 == personal_ppsspp.appid_u32)
            .expect("personal PPSSPP must still exist");
        assert_eq!(personal_after.app_name, "My personal PPSSPP");
        assert_eq!(personal_after.exe_unquoted, "/opt/PPSSPP/PPSSPPSDL");

        // 3. `remove_psp_steam_shortcut` MUST refuse unrelated editor AND unmanaged external PPSSPP!
        assert!(matches!(
            remove_psp_steam_shortcut_with_roots(
                &home,
                &data,
                editor_sc.appid_u32,
                Some("555555"),
                false,
                false
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            remove_psp_steam_shortcut_with_roots(
                &home,
                &data,
                personal_ppsspp.appid_u32,
                Some("555555"),
                false,
                false
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 4. Attempting to adopt an unrelated editor shortcut MUST be rejected with SecurityViolation
        assert!(matches!(
            sync_psp_steam_shortcut_with_roots(
                &db,
                &home,
                &data,
                &[],
                SyncPspShortcutRequest {
                    account_id: Some("555555".into()),
                    game_path: None,
                    custom_name: None,
                    restart_steam: false,
                    adopt_external_appid: Some(editor_sc.appid_u32),
                },
                false,
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 5. Explicit adoption of user's external PPSSPP shortcut succeeds preserving its AppID
        let adopted = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("555555".into()),
                game_path: None,
                custom_name: Some("Adopted PPSSPP".into()),
                restart_steam: false,
                adopt_external_appid: Some(personal_ppsspp.appid_u32),
            },
            false,
        )
        .expect("explicitly adopt external PPSSPP shortcut");
        assert_eq!(adopted.appid_u32, personal_ppsspp.appid_u32);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn set_psp_internal_resolution_preserves_all_user_settings_and_supports_3x() {
        let root = temp_test_dir("res_only");
        ensure_psp_user_dirs_with_home(&root).unwrap();
        let system_dir = psp_system_dir_with_home(&root);
        let cfg_path = system_dir.join("ppsspp.ini");
        let ctrl_path = system_dir.join("controls.ini");

        let custom_cfg = "\u{FEFF}[General]\n\
            Language = en_US\n\
            CurrentDirectory = /run/media/mmcblk0p1/Games/PSP/roms\n\
            \n\
            [Graphics]\n\
            GraphicsBackend = 0 (OPENGL)\n\
            InternalResolution = 4\n\
            FullScreen = False\n\
            VerticalSync = False\n\
            FrameSkip = 2\n\
            \n\
            [SystemParam]\n\
            GameLanguage = 1\n\
            ButtonPreference = 0\n";
        let custom_ctrl = "[ControlMapping]\nCross = 1-54,10-189\nCustomKey = 10-999\n";
        std::fs::write(&cfg_path, custom_cfg.as_bytes()).unwrap();
        std::fs::write(&ctrl_path, custom_ctrl.as_bytes()).unwrap();

        // Switch to 2x and 3x: ONLY InternalResolution may change; everything else untouched!
        for target_res in [2u32, 3u32] {
            let res = set_psp_internal_resolution_with_home(&root, target_res)
                .expect("set internal resolution");
            assert_eq!(res.internal_resolution, target_res);
            assert_eq!(res.graphics_backend, "opengl");

            let text = std::fs::read_to_string(&cfg_path).unwrap();
            assert!(!text.starts_with('\u{FEFF}'));
            let map = parse_ini_sections(&text);
            assert_eq!(
                map["general"].get("language").map(String::as_str),
                Some("en_US")
            );
            assert_eq!(
                map["general"].get("currentdirectory").map(String::as_str),
                Some("/run/media/mmcblk0p1/Games/PSP/roms")
            );
            let expected_res = target_res.to_string();
            assert_eq!(
                map["graphics"].get("internalresolution").map(String::as_str),
                Some(expected_res.as_str())
            );
            assert_eq!(
                map["graphics"].get("fullscreen").map(String::as_str),
                Some("False")
            );
            assert_eq!(
                map["graphics"].get("verticalsync").map(String::as_str),
                Some("False")
            );
            assert_eq!(
                map["graphics"].get("frameskip").map(String::as_str),
                Some("2")
            );
            assert_eq!(
                map["systemparam"].get("gamelanguage").map(String::as_str),
                Some("1")
            );
            assert_eq!(
                map["systemparam"].get("buttonpreference").map(String::as_str),
                Some("0")
            );
            assert_eq!(
                std::fs::read_to_string(&ctrl_path).unwrap(),
                custom_ctrl,
                "controls.ini must remain 100% untouched"
            );
        }

        // Reject out-of-range resolutions (0, 5)
        assert!(set_psp_internal_resolution_with_home(&root, 0).is_err());
        assert!(set_psp_internal_resolution_with_home(&root, 5).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn places_vulkan_disable_implicit_layers_in_general_and_strips_stale_graphics_key() {
        let root = temp_test_dir("vulkan_section");
        ensure_psp_user_dirs_with_home(&root).unwrap();
        let cfg_path = psp_system_dir_with_home(&root).join("ppsspp.ini");

        // Seed older LinDeck config that mistakenly placed VulkanDisableImplicitLayers in [Graphics]
        std::fs::write(
            &cfg_path,
            "[General]\nLanguage = en_US\n\n[Graphics]\nVulkanDisableImplicitLayers = False\nInternalResolution = 2\n",
        )
        .unwrap();

        let _ = apply_psp_golden_preset_with_home(&root, ApplyPspPresetRequest::default())
            .expect("apply golden preset");

        let text = std::fs::read_to_string(&cfg_path).unwrap();
        let map = parse_ini_sections(&text);
        assert_eq!(
            map.get("general")
                .and_then(|g| g.get("vulkandisableimplicitlayers"))
                .map(String::as_str),
            Some("False"),
            "VulkanDisableImplicitLayers must be written under [General]"
        );
        assert!(
            !map.get("graphics")
                .is_some_and(|g| g.contains_key("vulkandisableimplicitlayers")),
            "stale [Graphics] VulkanDisableImplicitLayers must be removed"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_strict_runtime_health_status_and_repairs_permissions() {
        let root = temp_test_dir("runtime_health");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let runtime_dir = ppsspp_runtime_dir_with_data(&data);
        std::fs::create_dir_all(&runtime_dir).unwrap();

        // 1. Not installed
        let ov_empty = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
        assert_eq!(ov_empty.runtime_health, "not_installed");
        assert!(!ov_empty.runtime_installed);
        assert!(repair_psp_runtime_permissions_with_data(&data).is_err());

        // 2. 0-byte PPSSPP.AppImage MUST report "corrupted" (never "ready"!) and repair refuses it
        let appimage = runtime_dir.join("PPSSPP.AppImage");
        std::fs::write(&appimage, b"").unwrap();
        let ov_zero = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
        assert_eq!(ov_zero.runtime_health, "corrupted");
        assert!(!ov_zero.runtime_installed);
        assert!(ov_zero.runtime_health_detail.is_some());
        assert!(matches!(
            repair_psp_runtime_permissions_with_data(&data),
            Err(CoreError::SecurityViolation(_))
        ));

        // 3. Valid binary + meta, missing wrapper -> "missing_wrapper" -> repaired to "ready"
        let _ = install_valid_test_runtime(&data);
        let wrapper = runtime_dir.join("launch-ppsspp.sh");
        std::fs::remove_file(&wrapper).unwrap();
        let ov_nowrap = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
        assert_eq!(ov_nowrap.runtime_health, "missing_wrapper");
        assert!(!ov_nowrap.runtime_installed);

        let repaired_msg =
            repair_psp_runtime_permissions_with_data(&data).expect("repair missing wrapper");
        assert!(repaired_msg.contains("launch-ppsspp.sh"));

        let ov_ready = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
        assert_eq!(ov_ready.runtime_health, "ready");
        assert!(ov_ready.runtime_installed);
        assert_eq!(ov_ready.runtime_version.as_deref(), Some("v2.0"));

        // 4. On Unix, stripping owner +x (even with group/other +x `0o655`) reports "missing_exec_perm"
        //    and repair restores 0755 -> "ready"
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&appimage, std::fs::Permissions::from_mode(0o655)).unwrap();
            let ov_noexec = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
            assert_eq!(ov_noexec.runtime_health, "missing_exec_perm");
            assert!(!ov_noexec.runtime_installed);

            repair_psp_runtime_permissions_with_data(&data).expect("repair +x perm");
            let ov_fixed = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
            assert_eq!(ov_fixed.runtime_health, "ready");
            assert!(ov_fixed.runtime_installed);
        }

        // 5. SHA-256 mismatch in runtime-meta.json reports "corrupted"
        let bad_meta = EmulatorRuntimeMeta {
            emulator_id: "psp".into(),
            runtime_id: "ppsspp".into(),
            version: "v2.0".into(),
            source: "gitcode".into(),
            sha256: "f".repeat(64),
            size_bytes: MIN_PPSSPP_APPIMAGE_BYTES,
            ..EmulatorRuntimeMeta::default()
        };
        std::fs::write(
            runtime_dir.join("runtime-meta.json"),
            serde_json::to_vec_pretty(&bad_meta).unwrap(),
        )
        .unwrap();
        let ov_badsha = inspect_psp_hub_with_roots(&db, &home, &data, &[], None).unwrap();
        assert_eq!(ov_badsha.runtime_health, "corrupted");
        assert!(!ov_badsha.runtime_installed);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn observes_desktop_launch_startup_and_classifies_stderr_failures() {
        let spawn_shell = |script_win: &str, script_unix: &str| -> std::process::Child {
            #[cfg(windows)]
            {
                let _ = script_unix;
                host_command("cmd")
                    .args(["/C", script_win])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("spawn cmd test child")
            }
            #[cfg(not(windows))]
            {
                let _ = script_win;
                host_command("sh")
                    .args(["-c", script_unix])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("spawn sh test child")
            }
        };

        // 1. Permission denied / exit 126 classification
        let c126 = spawn_shell(
            "echo Permission denied 1>&2 & exit 126",
            "echo 'Permission denied' >&2; exit 126",
        );
        let err126 = observe_psp_launch(c126, "PPSSPP", Duration::from_secs(2))
            .expect_err("exit 126 must fail");
        let msg126 = err126.to_string();
        assert!(msg126.contains("权限") || msg126.contains("126"), "got: {}", msg126);
        assert!(msg126.contains("Permission denied"), "stderr snippet preserved");

        // 2. FUSE / AppImage mount error classification
        let cfuse = spawn_shell(
            "echo fusermount: failed to mount AppImage 1>&2 & exit 1",
            "echo 'fusermount: failed to mount AppImage' >&2; exit 1",
        );
        let err_fuse = observe_psp_launch(cfuse, "PPSSPP", Duration::from_secs(2))
            .expect_err("fuse failure must fail");
        let msg_fuse = err_fuse.to_string();
        assert!(msg_fuse.contains("FUSE") || msg_fuse.contains("APPIMAGE_EXTRACT_AND_RUN"));

        // 3. Missing shared library classification
        let clib = spawn_shell(
            "echo error while loading shared libraries: libSDL3.so.0 1>&2 & exit 127",
            "echo 'error while loading shared libraries: libSDL3.so.0' >&2; exit 127",
        );
        let err_lib = observe_psp_launch(clib, "PPSSPP", Duration::from_secs(2))
            .expect_err("missing shared lib must fail");
        assert!(err_lib.to_string().contains("共享库"));

        // 4. Clean exit 0 returns Ok
        let cok = spawn_shell("exit 0", "exit 0");
        assert!(observe_psp_launch(cok, "PPSSPP", Duration::from_secs(2)).is_ok());

        // 5. Still-running child past observation timeout hands off cleanly to reaper
        let calive = spawn_shell("ping -n 2 127.0.0.1 >nul", "sleep 0.4");
        assert!(observe_psp_launch(calive, "PPSSPP", Duration::from_millis(120)).is_ok());
    }

    #[test]
    fn reports_explicit_shortcut_cleanup_warning_when_shortcut_removal_fails() {
        let root = temp_test_dir("delete_warn");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let xdg = home.join(".local/share");
        let steam_root = home.join(".local/share/Steam");
        let userdata_cfg = steam_root.join("userdata/222222/config");
        let steam_cfg = steam_root.join("config");
        std::fs::create_dir_all(&userdata_cfg).unwrap();
        std::fs::create_dir_all(&steam_cfg).unwrap();

        let shortcuts_vdf = userdata_cfg.join("shortcuts.vdf");
        std::fs::write(
            &shortcuts_vdf,
            serialize_binary_vdf(&[("shortcuts".into(), BinaryVdfValue::Map(Vec::new()))]),
        )
        .unwrap();
        let config_vdf = steam_cfg.join("config.vdf");
        std::fs::write(
            &config_vdf,
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();

        let _ = install_valid_test_runtime(&data);
        ensure_psp_user_dirs_with_home(&home).unwrap();
        let iso = psp_roms_dir_with_home(&home).join("LocoRoco.iso");
        std::fs::write(&iso, b"locoroco-iso").unwrap();

        let sc = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &[],
            SyncPspShortcutRequest {
                account_id: Some("222222".into()),
                game_path: Some(iso.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync per-game shortcut");

        // Replace `config.vdf` with a directory so `remove_compat_tool_mapping_file` deterministically fails!
        std::fs::remove_file(&config_vdf).unwrap();
        std::fs::create_dir_all(&config_vdf).unwrap();

        let del = delete_psp_game_file_with_roots(
            &db,
            &home,
            &data,
            &[],
            Some(&xdg),
            &iso.to_string_lossy(),
            true,
            Some("222222"),
            false,
            false,
        )
        .expect("ROM deletion must succeed even when shortcut cleanup fails");

        assert!(!iso.exists(), "ROM must be trashed");
        assert!(!del.shortcut_removed);
        assert_eq!(del.orphaned_shortcut_appid, Some(sc.appid_u32));
        assert!(del.shortcut_cleanup_warning.is_some());
        assert_eq!(
            del.message,
            "游戏镜像已移入回收站，存档已保留。Steam 快捷方式清理失败，可点击重新清理"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn backs_up_inspects_restores_and_deletes_psp_saves_with_security_guards() {
        // Cross-check our streaming Crc32Hasher against steam_vdf::crc32_ieee
        let mut h = Crc32Hasher::new();
        h.update(b"12345");
        h.update(b"6789");
        assert_eq!(h.finalize(), crc32_ieee(b"123456789"));

        let root = temp_test_dir("saves_zip");
        let home = root.join("home");
        let xdg = home.join(".local/share");
        let sd_mount = root.join("sd_card");
        std::fs::create_dir_all(&sd_mount).unwrap();
        ensure_psp_user_dirs_with_home(&home).unwrap();

        // Populate synthetic save slot with PARAM.SFO + save payload + savestate + companion jpg
        let slot_dir = psp_savedata_dir_with_home(&home).join("ULUS102850000");
        std::fs::create_dir_all(&slot_dir).unwrap();
        let save_sfo = build_synthetic_param_sfo(&[
            ("TITLE", "Silent Hill: Origins"),
            ("SAVEDATA_TITLE", "Hospital 2F · 02:14"),
            ("DISC_ID", "ULUS10285"),
        ]);
        std::fs::write(slot_dir.join("PARAM.SFO"), &save_sfo).unwrap();
        std::fs::write(slot_dir.join("DATA.BIN"), b"original-save-payload-v1").unwrap();

        let state_file = psp_states_dir_with_home(&home).join("ULUS10285_1.00_2.ppst");
        let state_thumb = psp_states_dir_with_home(&home).join("ULUS10285_1.00_2.jpg");
        std::fs::write(&state_file, b"ppst-state-bytes-v1").unwrap();
        std::fs::write(&state_thumb, b"jpeg-thumb").unwrap();

        // 1. Inspect saves
        let ov = inspect_psp_saves_with_roots(&home, &[sd_mount.clone()]).expect("inspect saves");
        assert_eq!(ov.saves.len(), 1);
        assert_eq!(ov.saves[0].dir_name, "ULUS102850000");
        assert_eq!(ov.saves[0].title, "Silent Hill: Origins");
        assert_eq!(ov.saves[0].subtitle, "Hospital 2F · 02:14");
        assert_eq!(ov.saves[0].disc_id.as_deref(), Some("ULUS10285"));
        assert_eq!(ov.saves[0].file_count, 2);
        assert_eq!(ov.savestates.len(), 1);
        assert_eq!(ov.savestates[0].disc_id.as_deref(), Some("ULUS10285"));
        assert_eq!(ov.savestates[0].slot, Some(2));

        // 2. Full backup ("all") + single slot backup to microSD
        let full_backup =
            backup_psp_saves_with_roots(&home, "all", None, &[sd_mount.clone()]).expect("backup all");
        assert_eq!(full_backup.included_entries, 4);
        assert!(Path::new(&full_backup.backup_path).is_file());

        let sd_backups_dir = sd_mount.join("Games/PSP/backups");
        let slot_backup = backup_psp_saves_with_roots(
            &home,
            "slot:ULUS102850000",
            Some(&sd_backups_dir.to_string_lossy()),
            &[sd_mount.clone()],
        )
        .expect("backup single slot to microSD");
        assert_eq!(slot_backup.included_entries, 2);
        assert!(Path::new(&slot_backup.backup_path).is_file());

        // Inspect discovers both internal + microSD backups
        let ov2 = inspect_psp_saves_with_roots(&home, &[sd_mount.clone()]).unwrap();
        assert_eq!(ov2.backups.len(), 2);
        assert!(ov2.backups.iter().any(|b| b.location_label == "内置存储"));
        assert!(ov2.backups.iter().any(|b| b.location_label.contains("microSD")));

        // 3. Mutate save data, then verify restore requires `confirmed == true` and restores cleanly
        std::fs::write(slot_dir.join("DATA.BIN"), b"overwritten-bad-save").unwrap();
        assert!(restore_psp_saves_backup_with_home(&home, &full_backup.backup_path, false).is_err());

        let restored = restore_psp_saves_backup_with_home(&home, &full_backup.backup_path, true)
            .expect("restore confirmed backup");
        assert_eq!(restored.restored_entries, 4);
        assert!(
            restored
                .pre_restore_backup_path
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file()),
            "pre-restore safety backup must be created automatically"
        );
        assert_eq!(
            std::fs::read(slot_dir.join("DATA.BIN")).unwrap(),
            b"original-save-payload-v1"
        );

        // 4. Security guards: Zip-Slip, symlink ZIP entry, and disallowed path MUST all be rejected!
        let bad_zipslip = root.join("zipslip.zip");
        std::fs::write(
            &bad_zipslip,
            build_synthetic_raw_zip(&[("../../evil.txt", b"pwn", 0x0314, 0o100644 << 16)]),
        )
        .unwrap();
        assert!(matches!(
            restore_psp_saves_backup_with_home(&home, &bad_zipslip.to_string_lossy(), true),
            Err(CoreError::SecurityViolation(_))
        ));

        let bad_symlink = root.join("symlink.zip");
        std::fs::write(
            &bad_symlink,
            build_synthetic_raw_zip(&[(
                "PSP/SAVEDATA/ULUS102850000/link",
                b"/etc/passwd",
                0x0314,
                0o120777 << 16,
            )]),
        )
        .unwrap();
        assert!(matches!(
            restore_psp_saves_backup_with_home(&home, &bad_symlink.to_string_lossy(), true),
            Err(CoreError::SecurityViolation(_))
        ));

        let bad_scope = root.join("bad_scope.zip");
        std::fs::write(
            &bad_scope,
            build_synthetic_raw_zip(&[(
                "PSP/SYSTEM/ppsspp.ini",
                b"[General]\n",
                0x0314,
                0o100644 << 16,
            )]),
        )
        .unwrap();
        assert!(matches!(
            restore_psp_saves_backup_with_home(&home, &bad_scope.to_string_lossy(), true),
            Err(CoreError::SecurityViolation(_))
        ));

        // 5. Delete savestate moves `.ppst` and companion `.jpg` to Trash and blocks outside files
        let outside_ppst = home.join("outside.ppst");
        std::fs::write(&outside_ppst, b"nope").unwrap();
        assert!(matches!(
            delete_psp_savestate_with_roots(&home, Some(&xdg), &outside_ppst.to_string_lossy()),
            Err(CoreError::SecurityViolation(_))
        ));
        let del_msg =
            delete_psp_savestate_with_roots(&home, Some(&xdg), &state_file.to_string_lossy())
                .expect("trash savestate + jpg");
        assert!(del_msg.contains("ULUS10285_1.00_2.ppst"));
        assert!(!state_file.exists());
        assert!(!state_thumb.exists());
        assert!(xdg.join("Trash/files/ULUS10285_1.00_2.ppst").is_file());
        assert!(xdg.join("Trash/files/ULUS10285_1.00_2.jpg").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discovers_microsd_libraries_switches_active_dir_and_migrates_games_with_sha256_and_shortcut_retarget() {
        let root = temp_test_dir("multi_lib");
        let db = temp_test_db(&root);
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let steam_root = home.join(".local/share/Steam");
        let userdata_cfg = steam_root.join("userdata/999999/config");
        let steam_cfg = steam_root.join("config");
        std::fs::create_dir_all(&userdata_cfg).unwrap();
        std::fs::create_dir_all(&steam_cfg).unwrap();

        let shortcuts_vdf = userdata_cfg.join("shortcuts.vdf");
        std::fs::write(
            &shortcuts_vdf,
            serialize_binary_vdf(&[("shortcuts".into(), BinaryVdfValue::Map(Vec::new()))]),
        )
        .unwrap();
        let config_vdf = steam_cfg.join("config.vdf");
        std::fs::write(
            &config_vdf,
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();

        let _ = install_valid_test_runtime(&data);
        ensure_psp_user_dirs_with_home(&home).unwrap();
        let _ = apply_psp_golden_preset_with_home(&home, ApplyPspPresetRequest::default()).unwrap();

        // Synthetic mounted microSD cards: one fresh SD (`SD_A`) and one existing EmuDeck SD (`SD_B`)
        let sd_a = root.join("media").join("SD_A");
        let sd_b = root.join("media").join("SD_B");
        std::fs::create_dir_all(&sd_a).unwrap();
        std::fs::create_dir_all(sd_b.join("Emulation/roms/psp")).unwrap();
        let media_roots = vec![sd_a.clone(), sd_b.clone()];

        // Place one game on internal storage and one game on EmuDeck microSD
        let internal_iso = psp_roms_dir_with_home(&home).join("MonsterHunter.iso");
        let mh_sfo = build_synthetic_param_sfo(&[
            ("TITLE", "Monster Hunter Portable 3rd"),
            ("DISC_ID", "NPJH50398"),
        ]);
        let mh_bytes = build_synthetic_psp_iso(&mh_sfo);
        std::fs::write(&internal_iso, &mh_bytes).unwrap();

        let emudeck_iso = sd_b.join("Emulation/roms/psp/Patapon2.cso");
        std::fs::write(&emudeck_iso, b"patapon-2-cso").unwrap();

        // 1. Inspect hub discovers internal + SD_A + SD_B (EmuDeck) and scans games across all libraries
        let ov = inspect_psp_hub_with_roots(&db, &home, &data, &media_roots, Some("999999")).unwrap();
        assert_eq!(ov.rom_libraries.len(), 3);
        assert_eq!(ov.games.len(), 2);
        assert!(ov.games.iter().any(|g| g.library_kind == "internal"));
        assert!(ov.games.iter().any(|g| g.library_kind == "microsd"));

        // 2. Add & remove custom ROM dir (persisted in SQLite `psp_libraries_v1`)
        let custom_dir = home.join("CustomPspRoms");
        let libs_added = add_psp_custom_rom_dir_with_roots(
            &db,
            &home,
            &media_roots,
            &custom_dir.to_string_lossy(),
        )
        .expect("add custom rom dir");
        assert_eq!(libs_added.len(), 4);
        assert!(libs_added.iter().any(|l| l.kind == "custom"));

        let libs_removed = remove_psp_custom_rom_dir_with_roots(
            &db,
            &home,
            &media_roots,
            &custom_dir.to_string_lossy(),
        )
        .expect("remove custom rom dir");
        assert_eq!(libs_removed.len(), 3);
        // Removing internal default directory must be rejected
        assert!(remove_psp_custom_rom_dir_with_roots(
            &db,
            &home,
            &media_roots,
            &psp_roms_dir_with_home(&home).to_string_lossy(),
        )
        .is_err());

        // 3. Switch active import dir to SD_A `<mount>/Games/PSP/roms`: creates dir & updates ONLY CurrentDirectory
        let sd_a_roms = sd_a.join("Games/PSP/roms");
        let active_lib = set_psp_active_rom_dir_with_roots(
            &db,
            &home,
            &media_roots,
            &sd_a_roms.to_string_lossy(),
        )
        .expect("set active rom dir to SD_A");
        assert!(active_lib.is_active_import);
        assert!(sd_a_roms.is_dir());

        let ini_after =
            std::fs::read_to_string(psp_system_dir_with_home(&home).join("ppsspp.ini")).unwrap();
        let ini_map = parse_ini_sections(&ini_after);
        assert_eq!(
            canonical_or_self(Path::new(
                ini_map["general"]["currentdirectory"].as_str()
            )),
            canonical_or_self(&sd_a_roms)
        );
        assert_eq!(
            ini_map["graphics"].get("internalresolution").map(String::as_str),
            Some("4"),
            "other ppsspp.ini settings must remain untouched"
        );

        // 4. `open_psp_folder` resolves `active_roms` & `backups`, and LAN drop falls back if SD unmounted!
        let resolved_active =
            resolve_psp_folder_with_roots(&db, &home, &media_roots, "active_roms").unwrap();
        assert_eq!(canonical_or_self(&resolved_active), canonical_or_self(&sd_a_roms));
        let resolved_backups =
            resolve_psp_folder_with_roots(&db, &home, &media_roots, "backups").unwrap();
        assert_eq!(resolved_backups, psp_backups_dir_with_home(&home));

        // Simulate unplugging SD_A (`media_roots = &[]`): LAN drop MUST gracefully fall back to internal!
        let fallback_cfg =
            psp_lan_drop_config_with_roots(&db, &home, &[], None, None).expect("fallback lan drop");
        assert_eq!(
            canonical_or_self(&fallback_cfg.target_dir),
            canonical_or_self(&psp_roms_dir_with_home(&home))
        );

        // 5. Sync per-game Steam shortcut for `internal_iso`, inject stale Proton, then migrate to SD_A!
        let sc_before = sync_psp_steam_shortcut_with_roots(
            &db,
            &home,
            &data,
            &media_roots,
            SyncPspShortcutRequest {
                account_id: Some("999999".into()),
                game_path: Some(internal_iso.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
                adopt_external_appid: None,
            },
            false,
        )
        .expect("sync shortcut before migration");
        upsert_compat_tool_mapping_file(&config_vdf, sc_before.appid_u32, "proton_experimental")
            .unwrap();

        let mig = migrate_psp_game_to_library_with_roots(
            &db,
            &home,
            &data,
            &media_roots,
            &internal_iso.to_string_lossy(),
            &sd_a_roms.to_string_lossy(),
            Some("999999"),
            false,
            false,
        )
        .expect("migrate internal ISO to microSD SD_A");

        assert!(!internal_iso.exists(), "source removed ONLY after verified rename");
        assert!(Path::new(&mig.new_path).is_file());
        assert_eq!(std::fs::read(&mig.new_path).unwrap(), mh_bytes);
        assert!(mig.steam_shortcut_updated);
        assert!(mig.shortcut_warning.is_none());

        // Verify Steam shortcut kept exact same AppID, updated LaunchOptions to new SD path, and cleared Proton!
        let shortcuts_after = read_shortcuts_file(&shortcuts_vdf).unwrap();
        let retargeted = shortcuts_after
            .iter()
            .find(|s| s.appid_u32 == sc_before.appid_u32)
            .expect("shortcut AppID preserved");
        let extracted_new = extract_game_path_from_launch_options(&retargeted.launch_options)
            .expect("new path in launch options");
        assert_eq!(
            canonical_or_self(Path::new(&extracted_new)),
            canonical_or_self(Path::new(&mig.new_path))
        );
        assert!(
            !read_compat_tool_mapping_file(&config_vdf).contains_key(&sc_before.appid_u32),
            "stale Proton mapping must be cleared during shortcut retarget"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hardens_bazzite_paths_macos_zip_entries_owner_exec_and_symlink_guards() {
        // 1. [P1-3] Bazzite / Fedora Atomic `/var/home/<user>` allowed while `/var/{lib,log,spool,cache,run,db}` blocked
        assert!(!is_forbidden_psp_system_path(Path::new(
            "/var/home/deck/Games/PSP/roms"
        )));
        assert!(!is_forbidden_psp_system_path(Path::new(
            "/var/home/bazzite/CustomRoms"
        )));
        assert!(is_forbidden_psp_system_path(Path::new("/var")));
        assert!(is_forbidden_psp_system_path(Path::new("/var/lib/pacman")));
        assert!(is_forbidden_psp_system_path(Path::new("/var/log")));
        assert!(is_forbidden_psp_system_path(Path::new("/var/spool")));
        assert!(is_forbidden_psp_system_path(Path::new("/var/cache")));
        assert!(is_forbidden_psp_system_path(Path::new("/var/run")));
        assert!(is_forbidden_psp_system_path(Path::new("/var/db")));

        // 2. [P1-2] macOS/Darwin (`host_os == 19`) symlink, special file, and unsupported compression method rejected
        let root = temp_test_dir("audit_hardening");
        let home = root.join("home");
        ensure_psp_user_dirs_with_home(&home).unwrap();

        let macos_symlink_zip = root.join("macos_symlink.zip");
        std::fs::write(
            &macos_symlink_zip,
            build_synthetic_raw_zip(&[(
                "PSP/SAVEDATA/ULUS102850000/link",
                b"/etc/passwd",
                (19u16 << 8) | 20, // macOS/Darwin + ZIP 2.0
                0o120777 << 16,
            )]),
        )
        .unwrap();
        assert!(matches!(
            restore_psp_saves_backup_with_home(&home, &macos_symlink_zip.to_string_lossy(), true),
            Err(CoreError::SecurityViolation(_))
        ));

        let macos_fifo_entry = ZipCdEntry {
            name: "PSP/SAVEDATA/ULUS102850000/fifo".into(),
            compression_method: 0,
            flags: 0,
            crc32: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            local_header_offset: 0,
            version_made_by: (19u16 << 8) | 20,
            external_attrs: 0o010644 << 16,
        };
        assert!(matches!(
            validate_zip_cd_entry_security(&macos_fifo_entry),
            Err(CoreError::SecurityViolation(_))
        ));

        let bad_method_entry = ZipCdEntry {
            name: "PSP/SAVEDATA/ULUS102850000/DATA.BIN".into(),
            compression_method: 99, // unsupported method
            flags: 0,
            crc32: 0,
            compressed_size: 4,
            uncompressed_size: 4,
            local_header_offset: 0,
            version_made_by: (19u16 << 8) | 20,
            external_attrs: 0o100644 << 16,
        };
        assert!(matches!(
            validate_zip_cd_entry_security(&bad_method_entry),
            Err(CoreError::InvalidInput(_))
        ));

        let ok_macos_deflate = ZipCdEntry {
            name: "PSP/SAVEDATA/ULUS102850000/DATA.BIN".into(),
            compression_method: 8,
            flags: 0,
            crc32: 0,
            compressed_size: 4,
            uncompressed_size: 4,
            local_header_offset: 0,
            version_made_by: (19u16 << 8) | 20,
            external_attrs: 0o100644 << 16,
        };
        assert!(validate_zip_cd_entry_security(&ok_macos_deflate).is_ok());

        // 3. [P1-1 / P1-3 / P1-4] Unix symlink defense-in-depth regressions
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            // (a) `collect_regular_files_for_zip` rejects symlinked base_dir
            let real_dir = home.join("real_saves");
            std::fs::create_dir_all(&real_dir).unwrap();
            std::fs::write(real_dir.join("DATA.BIN"), b"abc").unwrap();
            let sym_base = home.join("sym_saves");
            symlink(&real_dir, &sym_base).unwrap();
            let mut collected = Vec::new();
            assert!(matches!(
                collect_regular_files_for_zip(&sym_base, "PSP/SAVEDATA", &mut collected),
                Err(CoreError::SecurityViolation(_))
            ));

            // (b) `resolve_non_symlink_dir_under_roots` catches intermediate symlink INSIDE `$HOME`
            let real_inner = home.join("real_inner");
            std::fs::create_dir_all(real_inner.join("sub")).unwrap();
            let sym_mid = home.join("sym_mid");
            symlink(&real_inner, &sym_mid).unwrap();
            assert!(matches!(
                resolve_non_symlink_dir_under_roots(
                    &sym_mid.join("sub").to_string_lossy(),
                    &home,
                    &[],
                    true
                ),
                Err(CoreError::SecurityViolation(_))
            ));

            // (c) `build_psp_rom_libraries_with_roots` marks symlinked custom dir unmounted/non-existent
            let db = temp_test_db(&root);
            let outside_dir = root.join("outside_roms");
            std::fs::create_dir_all(&outside_dir).unwrap();
            std::fs::write(outside_dir.join("Secret.iso"), b"iso").unwrap();
            let evil_custom = home.join("EvilCustomLink");
            symlink(&outside_dir, &evil_custom).unwrap();
            db.set_kv(
                PSP_LIBRARIES_KV_KEY,
                &PspRomLibrariesConfig {
                    active_import_dir: Some(evil_custom.to_string_lossy().into_owned()),
                    custom_dirs: vec![evil_custom.to_string_lossy().into_owned()],
                },
            )
            .unwrap();
            let (mut libs, active_dir, fallback_warn) =
                build_psp_rom_libraries_with_roots(&db, &home, &[]).unwrap();
            let custom_lib = libs.iter().find(|l| l.kind == "custom").expect("custom entry");
            assert!(!custom_lib.exists);
            assert!(!custom_lib.mounted);
            assert!(fallback_warn.is_some());
            assert_eq!(
                canonical_or_self(Path::new(&active_dir)),
                canonical_or_self(&psp_roms_dir_with_home(&home))
            );
            let scanned = scan_psp_games_across_libraries(&mut libs, &HashMap::new());
            assert!(scanned.is_empty(), "symlinked custom library must never be scanned");

            // (d) `restore_psp_saves_backup_with_home` rejects symlinked intermediate slot dir
            let valid_zip = root.join("valid_restore.zip");
            std::fs::write(
                &valid_zip,
                build_synthetic_raw_zip(&[(
                    "PSP/SAVEDATA/ULUS999990000/DATA.BIN",
                    b"restored",
                    0x0314,
                    0o100644 << 16,
                )]),
            )
            .unwrap();
            let escape_target = root.join("escape_slot");
            std::fs::create_dir_all(&escape_target).unwrap();
            symlink(
                &escape_target,
                psp_savedata_dir_with_home(&home).join("ULUS999990000"),
            )
            .unwrap();
            assert!(matches!(
                restore_psp_saves_backup_with_home(&home, &valid_zip.to_string_lossy(), true),
                Err(CoreError::SecurityViolation(_))
            ));
            assert!(!escape_target.join("DATA.BIN").exists());
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
