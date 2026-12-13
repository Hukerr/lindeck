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
use crate::core::env::{resolve_data_dir, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{trash_entries_with_roots, validate_single_entry_name};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use crate::core::lan_drop::LanDropStartConfig;
use crate::core::steam_vdf::{
    atomic_write_with_backup, discover_steam_accounts, find_primary_steam_root, is_steam_running,
    read_compat_tool_mapping_file, read_shortcuts_file, relaunch_steam_silent,
    remove_compat_tool_mapping_file, remove_shortcut_in_file, shutdown_steam_gracefully,
    upsert_shortcut_file, SteamAccountInfo, SteamShortcutEntry, UpsertShortcutParams,
};
#[cfg(target_os = "linux")]
use crate::core::steam_vdf::reap_child_process;
#[cfg(target_os = "linux")]
use crate::core::updater::{
    concise_curl_stderr, parse_http_redirect_header, split_curl_body_and_http_code,
};
#[cfg(target_os = "linux")]
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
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
pub struct PspHubOverview {
    pub emulator_id: String,
    pub runtime_installed: bool,
    pub runtime_version: Option<String>,
    pub runtime_source: Option<String>,
    pub appimage_path: String,
    pub wrapper_path: String,
    pub root_dir: String,
    pub roms_dir: String,
    pub memstick_dir: String,
    pub savedata_dir: String,
    pub states_dir: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub requires_bios: bool,
    pub preset: PspPresetState,
    pub console_shortcut: Option<PspShortcutSummary>,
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
}

impl Default for SyncPspShortcutRequest {
    fn default() -> Self {
        Self {
            account_id: None,
            game_path: None,
            custom_name: None,
            restart_steam: true,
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

fn install_progress_lock() -> &'static Mutex<EmulatorInstallProgress> {
    EMULATOR_INSTALL_PROGRESS.get_or_init(|| Mutex::new(EmulatorInstallProgress::default()))
}

fn roms_dest_lock() -> &'static Mutex<()> {
    ROMS_DEST_LOCK.get_or_init(|| Mutex::new(()))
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

pub fn ppsspp_runtime_dir_with_data(data_dir: &Path) -> PathBuf {
    data_dir.join("emulators").join("ppsspp")
}

pub fn ppsspp_runtime_dir() -> PathBuf {
    ppsspp_runtime_dir_with_data(&resolve_data_dir())
}

/// Ensure the portable `~/Games/PSP/{roms, memstick/PSP/{SYSTEM,SAVEDATA,PPSSPP_STATE,TEXTURES}}` tree exists.
pub fn ensure_psp_user_dirs_with_home(home_dir: &Path) -> CoreResult<()> {
    for dir in [
        psp_roms_dir_with_home(home_dir),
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
        if let Err(e) = std::fs::rename(&tmp_appimage, &final_appimage) {
            let _ = std::fs::remove_file(&tmp_appimage);
            return Err(finish_err(e.into()));
        }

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
            "已通过{}安装开源 PPSSPP {}（SHA-256 与 ELF64 校验通过）{}",
            final_label, entry.version, preset_note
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

// ==================== Line-Preserving INI Patcher & Golden Preset ====================

fn parse_ini_section_header(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if !inner.is_empty() {
            return Some(inner);
        }
    }
    None
}

fn parse_ini_kv_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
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

/// Idempotently patch `[Section]` key-value entries in an INI document while preserving
/// user comments, blank lines, untouched sections, and untouched keys.
///
/// Output strictly uses LF (`\n`) line endings.
pub fn patch_ini_sections(existing: &str, patches: &[(&str, &[(&str, String)])]) -> String {
    let raw_lines: Vec<String> = existing
        .split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    // Drop single trailing empty split element caused by trailing '\n'
    let mut lines = raw_lines;
    if existing.ends_with('\n') && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 32);
    let mut handled_sections: HashSet<String> = HashSet::new();

    let flush_missing_keys = |out_buf: &mut Vec<String>,
                              section_idx: Option<usize>,
                              seen_keys: &HashSet<String>| {
        let Some(s_idx) = section_idx else {
            return;
        };
        let (_, kv_list) = patches[s_idx];
        let missing: Vec<String> = kv_list
            .iter()
            .filter(|(k, _)| !seen_keys.contains(&k.to_ascii_lowercase()))
            .map(|(k, v)| format!("{} = {}", k, v))
            .collect();
        if missing.is_empty() {
            return;
        }
        // Insert before trailing blank separator lines so section spacing stays crisp.
        let mut insert_pos = out_buf.len();
        while insert_pos > 0 && out_buf[insert_pos - 1].trim().is_empty() {
            insert_pos -= 1;
        }
        for (offset, line) in missing.into_iter().enumerate() {
            out_buf.insert(insert_pos + offset, line);
        }
    };

    let mut current_patch_idx: Option<usize> = None;
    let mut seen_keys_in_section: HashSet<String> = HashSet::new();

    for line in lines {
        if let Some(sec_name) = parse_ini_section_header(&line) {
            flush_missing_keys(&mut out, current_patch_idx, &seen_keys_in_section);
            seen_keys_in_section.clear();

            current_patch_idx = patches
                .iter()
                .position(|(p_sec, _)| p_sec.eq_ignore_ascii_case(sec_name));
            if let Some(idx) = current_patch_idx {
                handled_sections.insert(patches[idx].0.to_ascii_lowercase());
            }
            out.push(line);
            continue;
        }

        if let Some(s_idx) = current_patch_idx {
            if let Some((key, _)) = parse_ini_kv_line(&line) {
                if let Some((canon_key, new_val)) = patches[s_idx]
                    .1
                    .iter()
                    .find(|(pk, _)| pk.eq_ignore_ascii_case(key))
                {
                    let lower_k = canon_key.to_ascii_lowercase();
                    if seen_keys_in_section.insert(lower_k) {
                        out.push(format!("{} = {}", canon_key, new_val));
                    }
                    // Drop duplicate occurrences of the same patched key inside the same section.
                    continue;
                }
            }
        }

        out.push(line);
    }

    flush_missing_keys(&mut out, current_patch_idx, &seen_keys_in_section);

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

fn parse_ini_into_map(content: &str) -> HashMap<String, HashMap<String, String>> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_sec = String::new();
    for raw_line in content.lines() {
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
        let map = parse_ini_into_map(cfg);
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
        let map = parse_ini_into_map(ctrl);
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
    if !matches!(internal_res, 1 | 2 | 3 | 4) {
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

    // Preserve existing `ButtonPreference` (0 = O/B confirm, 1 = X/A confirm) when caller omits it
    // (e.g. quick 1x/2x/4x resolution switching from Stage 3).
    let button_pref_val = match req.button_confirm_cross {
        Some(true) => "1".to_string(),
        Some(false) => "0".to_string(),
        None => {
            let existing_map = parse_ini_into_map(&existing_cfg);
            existing_map
                .get("systemparam")
                .and_then(|sp| sp.get("buttonpreference"))
                .map(|v| v.trim())
                .filter(|v| *v == "0" || *v == "1")
                .unwrap_or("1")
                .to_string()
        }
    };

    let roms_dir_str = roms_dir.to_string_lossy().into_owned();
    let general_kv = vec![
        ("Language", "zh_CN".to_string()),
        ("CurrentDirectory", roms_dir_str),
        ("DefaultTab", "1".to_string()),
        ("CheckForNewVersion", "False".to_string()),
        ("FirstRun", "False".to_string()),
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
        ("VulkanDisableImplicitLayers", "False".to_string()),
    ];
    let system_param_kv = vec![
        ("GameLanguage", "11".to_string()),
        ("ButtonPreference", button_pref_val),
    ];

    let patched_cfg = patch_ini_sections(
        &existing_cfg,
        &[
            ("General", &general_kv),
            ("Graphics", &graphics_kv),
            ("SystemParam", &system_param_kv),
        ],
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
/// Extracts `(TITLE, DISC_ID)` cleanly, returning `(None, None)` on any malformed or truncated input.
pub fn parse_param_sfo(bytes: &[u8]) -> (Option<String>, Option<String>) {
    if bytes.len() < 20 || bytes.len() > MAX_SFO_READ_BYTES {
        return (None, None);
    }
    if &bytes[0..4] != b"\x00PSF" {
        return (None, None);
    }

    let key_table_start = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let data_table_start =
        u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let entry_count =
        (u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize).min(256);

    if key_table_start > bytes.len() || data_table_start > bytes.len() {
        return (None, None);
    }

    let mut title: Option<String> = None;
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

        if key_str != "TITLE" && key_str != "DISC_ID" {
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

        if key_str == "TITLE" && title.is_none() {
            title = sanitize_sfo_title(&decoded);
        } else if key_str == "DISC_ID" && disc_id.is_none() {
            disc_id = sanitize_sfo_disc_id(&decoded);
        }

        if title.is_some() && disc_id.is_some() {
            break;
        }
    }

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

fn is_ppsspp_shortcut(sc: &SteamShortcutEntry, wrapper_path: &Path) -> bool {
    let exe_str = sc.exe_unquoted.trim();
    let lower = exe_str.to_ascii_lowercase();
    // Never classify Windows `.exe` emulators (e.g. PPSSPPWindows64.exe under Proton) as native Linux PPSSPP.
    if lower.ends_with(".exe") {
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
        if lower.ends_with("launch-ppsspp.sh") || lower.contains("ppsspp") {
            return true;
        }
    }
    let has_psp = sc.tags.iter().any(|t| t.eq_ignore_ascii_case("psp"));
    let has_emu = sc.tags.iter().any(|t| t.eq_ignore_ascii_case("emulator"));
    has_psp && has_emu
}

fn canonical_or_self(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn scan_psp_games_in_dir(
    roms_dir: &Path,
    per_game_shortcuts: &HashMap<PathBuf, (u32, u64)>,
) -> Vec<PspGameEntry> {
    if !roms_dir.is_dir() {
        return Vec::new();
    }

    let mut games: Vec<PspGameEntry> = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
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
            if name.starts_with('.') || name.ends_with(".part") || name.starts_with(".extract-") {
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
            if !seen_paths.insert(canon.clone()) {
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
            });
        }
    }

    games.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    games
}

// ==================== Hardened Archive Extraction, Local Picker & Importer ====================

struct StagingDirGuard {
    path: PathBuf,
}

impl StagingDirGuard {
    fn create_in(parent: &Path) -> CoreResult<Self> {
        std::fs::create_dir_all(parent)?;
        let path = parent.join(format!(".extract-{}", uuid::Uuid::new_v4()));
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
        format!("已导入 {} 款 PSP 游戏到 ~/Games/PSP/roms/", imported_games.len())
    };

    Ok(PspImportResult {
        imported_games,
        skipped_files,
        extracted_archives,
        warnings,
        message,
    })
}

/// Import user-selected PSP disc images (`.iso`/`.cso`/`.chd`/`.pbp`) or archives
/// (`.zip`/`.7z`/`.rar`) into `~/Games/PSP/roms/`.
pub fn import_psp_game_files(paths: Vec<String>) -> CoreResult<PspImportResult> {
    let home = resolve_home_dir();
    ensure_psp_user_dirs_with_home(&home)?;
    let roms_dir = psp_roms_dir_with_home(&home);
    import_psp_game_files_into(paths, &roms_dir)
}

/// Build the ready-to-start Pure-LAN QR Drop configuration targeting `~/Games/PSP/roms/`.
pub fn psp_lan_drop_config(preferred_ip: Option<String>) -> LanDropStartConfig {
    let home = resolve_home_dir();
    let _ = ensure_psp_user_dirs_with_home(&home);
    LanDropStartConfig {
        target_dir: psp_roms_dir_with_home(&home),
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
    }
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

/// Core testable implementation of `inspect_psp_hub` with explicit home & data roots.
pub fn inspect_psp_hub_with_roots(
    home_dir: &Path,
    data_dir: &Path,
    account_id: Option<&str>,
) -> PspHubOverview {
    let root_dir = psp_root_dir_with_home(home_dir);
    let roms_dir = psp_roms_dir_with_home(home_dir);
    let memstick_dir = psp_memstick_dir_with_home(home_dir);
    let system_dir = psp_system_dir_with_home(home_dir);
    let savedata_dir = psp_savedata_dir_with_home(home_dir);
    let states_dir = psp_states_dir_with_home(home_dir);

    let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
    let appimage_path = runtime_dir.join("PPSSPP.AppImage");
    let wrapper_path = runtime_dir.join("launch-ppsspp.sh");
    let meta_path = runtime_dir.join("runtime-meta.json");

    let runtime_installed = appimage_path.is_file();
    let runtime_meta: Option<EmulatorRuntimeMeta> = std::fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let runtime_version = if runtime_installed {
        runtime_meta
            .as_ref()
            .map(|m| m.version.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let runtime_source = if runtime_installed {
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
    if runtime_installed && !wrapper_path.is_file() {
        warnings.push("PPSSPP 便携启动脚本缺失，点击「加入 Steam」或重新安装会自动补全".into());
    }
    if free_bytes > 0 && free_bytes < 2 * 1024 * 1024 * 1024 {
        warnings.push("内置存储剩余空间不足 2 GB，导入大型 PSP 镜像或压缩包解压可能空间不足".into());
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
    let mut per_game_shortcuts: HashMap<PathBuf, (u32, u64)> = HashMap::new();
    let mut stale_proton_count: usize = 0;

    for sc in raw_shortcuts {
        if !is_ppsspp_shortcut(&sc, &wrapper_path) {
            continue;
        }
        let has_stale_proton = compat_map
            .get(&sc.appid_u32)
            .is_some_and(|c| !c.name.trim().is_empty());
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
            let exe_exists = !sc.exe_unquoted.trim().is_empty()
                && Path::new(&sc.exe_unquoted).is_file();
            console_shortcut = Some(PspShortcutSummary {
                appid_u32: sc.appid_u32,
                rungameid: sc.rungameid,
                steam_uri: format!("steam://rungameid/{}", sc.rungameid),
                app_name: sc.app_name,
                exe_path: sc.exe_unquoted,
                launch_options: sc.launch_options,
                has_stale_proton_mapping: has_stale_proton,
                exe_exists,
            });
        }
    }

    if stale_proton_count > 0 {
        warnings.push(format!(
            "检测到 {} 个 PPSSPP 快捷方式残留了 Proton 兼容层映射（原生 Linux 模拟器不需要 Proton），重新同步快捷方式可自动清除",
            stale_proton_count
        ));
    }

    let games = scan_psp_games_in_dir(&roms_dir, &per_game_shortcuts);

    PspHubOverview {
        emulator_id: "psp".into(),
        runtime_installed,
        runtime_version,
        runtime_source,
        appimage_path: appimage_path.to_string_lossy().into_owned(),
        wrapper_path: wrapper_path.to_string_lossy().into_owned(),
        root_dir: root_dir.to_string_lossy().into_owned(),
        roms_dir: roms_dir.to_string_lossy().into_owned(),
        memstick_dir: memstick_dir.to_string_lossy().into_owned(),
        savedata_dir: savedata_dir.to_string_lossy().into_owned(),
        states_dir: states_dir.to_string_lossy().into_owned(),
        free_bytes,
        total_bytes,
        requires_bios: false,
        preset,
        console_shortcut,
        games,
        active_account_id,
        warnings,
    }
}

/// Inspect the complete PSP (PPSSPP) hub state for an optional Steam account ID.
pub fn inspect_psp_hub(account_id: Option<&str>) -> PspHubOverview {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    inspect_psp_hub_with_roots(&home, &data_dir, account_id)
}

fn shortcut_name_collides(
    existing_shortcuts: &[SteamShortcutEntry],
    wrapper_path: &Path,
    candidate_name: &str,
) -> bool {
    existing_shortcuts.iter().any(|sc| {
        is_ppsspp_shortcut(sc, wrapper_path) && sc.app_name.eq_ignore_ascii_case(candidate_name)
    })
}

/// Core testable implementation of `sync_psp_steam_shortcut` with explicit roots & live Steam control.
pub fn sync_psp_steam_shortcut_with_roots(
    home_dir: &Path,
    data_dir: &Path,
    req: SyncPspShortcutRequest,
    manage_live_steam: bool,
) -> CoreResult<SyncPspShortcutResult> {
    let runtime_dir = ppsspp_runtime_dir_with_data(data_dir);
    let appimage_path = runtime_dir.join("PPSSPP.AppImage");
    if !appimage_path.is_file() {
        return Err(CoreError::NotFound(
            "尚未安装 PPSSPP 模拟器本体，请先完成步骤 1 一键安装后再加入 Steam 游戏模式".into(),
        ));
    }

    ensure_psp_user_dirs_with_home(home_dir)?;
    let wrapper_path = write_ppsspp_wrapper_script(&runtime_dir)?;
    let roms_dir = psp_roms_dir_with_home(home_dir);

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

    // Pre-validate per-game path & launch options BEFORE shutting down live Steam.
    let prepared_game: Option<(PathBuf, String, String, String)> = match req
        .game_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(raw_game_path) => {
            let canon_game = validate_psp_game_path_contained(raw_game_path, &roms_dir)?;
            let (sfo_title, _) = read_psp_metadata(&canon_game);
            let file_stem = clean_psp_filename_title(&canon_game, Some(&roms_dir));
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

        let (is_per_game, app_name, launch_options, existing_appid_u32) = match &prepared_game {
            None => {
                let existing_id = existing_shortcuts
                    .iter()
                    .find(|sc| {
                        is_ppsspp_shortcut(sc, &wrapper_path)
                            && extract_game_path_from_launch_options(&sc.launch_options).is_none()
                    })
                    .map(|sc| sc.appid_u32);
                let name = cleaned_custom_name
                    .clone()
                    .unwrap_or_else(|| PSP_CONSOLE_SHORTCUT_NAME.to_string());
                (false, name, "--fullscreen".to_string(), existing_id)
            }
            Some((canon_game, derived_title, file_stem, launch_opts)) => {
                let existing_id = existing_shortcuts
                    .iter()
                    .find(|sc| {
                        if !is_ppsspp_shortcut(sc, &wrapper_path) {
                            return false;
                        }
                        let Some(sc_game) =
                            extract_game_path_from_launch_options(&sc.launch_options)
                        else {
                            return false;
                        };
                        canonical_or_self(Path::new(&sc_game)) == *canon_game
                    })
                    .map(|sc| sc.appid_u32);

                let name = if let Some(custom) = cleaned_custom_name.clone() {
                    if existing_id.is_none()
                        && shortcut_name_collides(&existing_shortcuts, &wrapper_path, &custom)
                    {
                        return Err(CoreError::InvalidInput(format!(
                            "已存在同名的 PPSSPP Steam 快捷方式「{}」，请更换自定义名称以防覆盖已有条目",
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
                                let cand = format!("{} · {} [{}] (PSP)", derived_title, file_stem, idx);
                                if !shortcut_name_collides(&existing_shortcuts, &wrapper_path, &cand) {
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
pub fn sync_psp_steam_shortcut(req: SyncPspShortcutRequest) -> CoreResult<SyncPspShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        sync_psp_steam_shortcut_with_roots(&home, &data_dir, req, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = req;
        Err(CoreError::UnsupportedPlatform(
            "写入 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Core testable implementation of `remove_psp_steam_shortcut` with explicit roots.
pub fn remove_psp_steam_shortcut_with_roots(
    home_dir: &Path,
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

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_steam_account_for_psp(&steam_root, account_id)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let existing_has_sc = read_shortcuts_file(&shortcuts_vdf)
        .unwrap_or_default()
        .iter()
        .any(|s| s.appid_u32 == appid_u32);
    let existing_has_compat = read_compat_tool_mapping_file(&config_vdf).contains_key(&appid_u32);
    if !existing_has_sc && !existing_has_compat {
        return Ok(false);
    }

    let steam_was_running =
        ensure_steam_safe_for_psp_vdf_write(home_dir, restart_steam, manage_live_steam)?;

    // Always relaunch Steam even if either VDF removal encounters an I/O error.
    let removal_res: CoreResult<bool> = (|| {
        let removed_sc = remove_shortcut_in_file(&shortcuts_vdf, appid_u32)?;
        let removed_compat = remove_compat_tool_mapping_file(&config_vdf, appid_u32)?;
        Ok(removed_sc || removed_compat)
    })();

    let _ = finalize_psp_steam_restart(steam_was_running, restart_steam, manage_live_steam);
    removal_res
}

/// Remove a PPSSPP Non-Steam shortcut from `shortcuts.vdf` and clear any stale `CompatToolMapping`.
pub fn remove_psp_steam_shortcut(
    appid_u32: u32,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<bool> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        remove_psp_steam_shortcut_with_roots(&home, appid_u32, account_id, restart_steam, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (appid_u32, account_id, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "移除 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Core testable implementation of `delete_psp_game_file` with strict `roms/` containment guard.
pub fn delete_psp_game_file_with_roots(
    home_dir: &Path,
    data_dir: &Path,
    xdg_data_home: Option<&Path>,
    game_path: &str,
    remove_shortcut: bool,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<DeletePspGameResult> {
    let roms_dir = psp_roms_dir_with_home(home_dir);
    let canon_target = validate_psp_game_path_contained(game_path, &roms_dir)?;
    let canon_str = canon_target.to_string_lossy().into_owned();
    let leaf = canon_target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| canon_str.clone());

    // Locate matching per-game Steam shortcut BEFORE trashing the file so canonicalization matches.
    let matching_appid: Option<u32> = if remove_shortcut {
        let wrapper_path = ppsspp_runtime_dir_with_data(data_dir).join("launch-ppsspp.sh");
        find_primary_steam_root(home_dir)
            .and_then(|root| select_steam_account_for_psp(&root, account_id).ok())
            .and_then(|acc| read_shortcuts_file(Path::new(&acc.shortcuts_vdf_path)).ok())
            .and_then(|shortcuts| {
                shortcuts.into_iter().find_map(|sc| {
                    if !is_ppsspp_shortcut(&sc, &wrapper_path) {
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
    if let Some(appid) = matching_appid {
        if let Ok(removed) = remove_psp_steam_shortcut_with_roots(
            home_dir,
            appid,
            account_id,
            restart_steam,
            manage_live_steam,
        ) {
            shortcut_removed = removed;
        }
    }

    let sc_note = if shortcut_removed {
        "，并已同步移除对应的 Steam 快捷方式"
    } else {
        ""
    };
    Ok(DeletePspGameResult {
        trashed_path: canon_str,
        shortcut_removed,
        message: format!("已将「{}」移入系统回收站（不会删除存档）{}", leaf, sc_note),
    })
}

/// Move a validated PSP game image inside `~/Games/PSP/roms/` to the user's XDG Trash,
/// optionally removing its associated per-game Steam shortcut.
pub fn delete_psp_game_file(
    game_path: &str,
    remove_shortcut: bool,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<DeletePspGameResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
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
        &home,
        &data_dir,
        xdg_owned.as_deref(),
        game_path,
        remove_shortcut,
        account_id,
        restart_steam,
        manage_live_steam,
    )
}

/// Resolve and create one of the user-facing PSP folders (`"roms" | "saves" | "states" | "root"`).
pub fn resolve_psp_folder_with_home(home_dir: &Path, kind: &str) -> CoreResult<PathBuf> {
    let dir = match kind.trim().to_ascii_lowercase().as_str() {
        "roms" => psp_roms_dir_with_home(home_dir),
        "saves" | "savedata" => psp_savedata_dir_with_home(home_dir),
        "states" | "savestates" => psp_states_dir_with_home(home_dir),
        "root" => psp_root_dir_with_home(home_dir),
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的 PSP 目录类型：{}（允许：roms / saves / states / root）",
                other
            )));
        }
    };
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Open a portable PSP folder (`"roms" | "saves" | "states" | "root"`) via `xdg-open` in a clean host env.
pub fn open_psp_folder(kind: &str) -> CoreResult<String> {
    let home = resolve_home_dir();
    let dir = resolve_psp_folder_with_home(&home, kind)?;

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

/// Launch PPSSPP directly on Desktop Mode via `launch-ppsspp.sh` (optional validated PSP game path),
/// detached and reaped in a clean host environment (`host_command`).
pub fn launch_psp_desktop(game_path: Option<&str>) -> CoreResult<String> {
    let home = resolve_home_dir();
    let runtime_dir = ppsspp_runtime_dir();
    let appimage_path = runtime_dir.join("PPSSPP.AppImage");
    if !appimage_path.is_file() {
        return Err(CoreError::NotFound(
            "尚未安装 PPSSPP 模拟器本体，请先完成步骤 1 一键安装".into(),
        ));
    }

    ensure_psp_user_dirs_with_home(&home)?;
    let wrapper_path = write_ppsspp_wrapper_script(&runtime_dir)?;
    let roms_dir = psp_roms_dir_with_home(&home);

    let validated_game = match game_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(validate_psp_game_path_contained(raw, &roms_dir)?),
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
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动 PPSSPP 失败：{}", e)))?;
        reap_child_process(child);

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
    use crate::core::steam_vdf::{upsert_compat_tool_mapping_file, BinaryVdfValue, serialize_binary_vdf};
    use uuid::Uuid;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_emu_{}_{}", tag, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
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
                &home,
                &data,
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
                &home,
                &data,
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
            &home,
            &data,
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
        assert!(xdg.join("Trash/files/Patapon.iso").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_and_remove_native_linux_psp_shortcuts_strip_stale_proton_and_link_games() {
        let root = temp_test_dir("shortcuts");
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

        // Create runtime AppImage + portable game ISO
        let runtime_dir = ppsspp_runtime_dir_with_data(&data);
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::write(runtime_dir.join("PPSSPP.AppImage"), build_elf64_x86_64_bytes(1024))
            .unwrap();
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
            &home,
            &data,
            SyncPspShortcutRequest {
                account_id: Some("123456".into()),
                game_path: None,
                custom_name: None,
                restart_steam: false,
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
            &home,
            &data,
            SyncPspShortcutRequest {
                account_id: Some("123456".into()),
                game_path: None,
                custom_name: None,
                restart_steam: false,
            },
            false,
        )
        .expect("re-sync console shortcut clears stale proton");
        assert_eq!(console_res2.appid_u32, console_res.appid_u32);
        assert!(console_res2.cleared_stale_proton);
        assert!(!read_compat_tool_mapping_file(&config_vdf).contains_key(&console_res.appid_u32));

        // 2. Sync per-game shortcut
        let game_res = sync_psp_steam_shortcut_with_roots(
            &home,
            &data,
            SyncPspShortcutRequest {
                account_id: Some("123456".into()),
                game_path: Some(iso_path.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
            },
            false,
        )
        .expect("sync per-game shortcut");
        assert!(game_res.is_per_game);
        assert_eq!(game_res.app_name, "Silent Hill: Origins (PSP)");

        // 3. Inspect hub links both console shortcut and per-game shortcut
        let overview = inspect_psp_hub_with_roots(&home, &data, Some("123456"));
        assert!(overview.runtime_installed);
        assert!(!overview.requires_bios);
        assert!(overview.console_shortcut.is_some());
        assert_eq!(overview.games.len(), 1);
        assert_eq!(overview.games[0].title, "Silent Hill: Origins");
        assert_eq!(overview.games[0].disc_id.as_deref(), Some("ULUS10285"));
        assert_eq!(overview.games[0].steam_shortcut_appid, Some(game_res.appid_u32));

        // 4. Remove per-game shortcut
        let removed =
            remove_psp_steam_shortcut_with_roots(&home, game_res.appid_u32, Some("123456"), false, false)
                .expect("remove per-game shortcut");
        assert!(removed);
        let overview_after = inspect_psp_hub_with_roots(&home, &data, Some("123456"));
        assert_eq!(overview_after.games[0].steam_shortcut_appid, None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn imports_disc_images_atomically_and_builds_lan_drop_config() {
        let root = temp_test_dir("import");
        let src_dir = root.join("src");
        let roms_dir = root.join("roms");
        std::fs::create_dir_all(&src_dir).unwrap();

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

        let cfg = psp_lan_drop_config(Some("192.168.1.50".into()));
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

        let runtime_dir = ppsspp_runtime_dir_with_data(&data);
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::write(runtime_dir.join("PPSSPP.AppImage"), build_elf64_x86_64_bytes(1024))
            .unwrap();
        let wrapper_path = runtime_dir.join("launch-ppsspp.sh");
        assert!(
            !is_ppsspp_shortcut(&win_sc, &wrapper_path),
            "Windows .exe shortcut must never be classified as native Linux PPSSPP"
        );

        // Hub inspection must NOT claim Windows `.exe` as console_shortcut or emit stale-Proton warning
        let overview_initial = inspect_psp_hub_with_roots(&home, &data, Some("777777"));
        assert!(overview_initial.console_shortcut.is_none());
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
            &home,
            &data,
            SyncPspShortcutRequest {
                account_id: Some("777777".into()),
                game_path: Some(disc1.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
            },
            false,
        )
        .expect("sync disc 1");
        let sc2 = sync_psp_steam_shortcut_with_roots(
            &home,
            &data,
            SyncPspShortcutRequest {
                account_id: Some("777777".into()),
                game_path: Some(disc2.to_string_lossy().into_owned()),
                custom_name: None,
                restart_steam: false,
            },
            false,
        )
        .expect("sync disc 2 without clobbering disc 1");

        assert_ne!(sc1.appid_u32, sc2.appid_u32, "multi-disc shortcuts must have distinct AppIDs");
        assert_eq!(sc1.app_name, "Final Fantasy Type-0 (PSP)");
        assert_ne!(sc1.app_name, sc2.app_name);
        assert!(sc2.app_name.contains("FF Type0 Disc2"));

        let overview_after = inspect_psp_hub_with_roots(&home, &data, Some("777777"));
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
}
