//! Pure-Rust Epic Games Hub ("Epic 游戏库") Engine powered by open-source Legendary.
//!
//! Architecture & Compliance:
//! - Strictly open-source GPL-3.0 `Heroic-Games-Launcher/legendary` standalone x86_64 ELF binary,
//!   managed exclusively inside `<data_dir>/runtimes/epic/` (zero `/usr` writes, immune to SteamOS
//!   atomic updates).
//! - Isolated Epic credentials inside `<data_dir>/epic/legendary-config/` (`0o700` dir, `0o600`
//!   `user.json`); OAuth tokens & authorization codes are NEVER returned over IPC, NEVER stored
//!   in SQLite, and NEVER written to audit logs.
//! - Direct Steam Gaming Mode integration:
//!   - Registers each installed Epic game's REAL Windows `.exe` into `shortcuts.vdf` via
//!     `crate::core::steam_vdf` (preserving `appid_u32` and per-game Proton `compatdata` prefix).
//!   - Binds Steam Play Proton (`CompatToolMapping` in `config.vdf`).
//!   - Wraps Steam's `%command%` with `launch-epic-game.sh` so Gaming Mode fetches a fresh Epic
//!     exchange code online (with automatic `--offline` fallback) and launches natively through
//!     Steam's own `SteamLinuxRuntime_sniper` + Proton + Steam Input + Steam Overlay.
//!   - Populates Steam custom Grid artwork (`userdata/<uid>/config/grid/<appid>p.jpg`, `<appid>.jpg`,
//!     `<appid>_hero.jpg`, `<appid>_logo.png`) from locally cached Epic catalog cover art.
//! - Strictly pure Rust: ZERO UI runtime framework imports; ALL external binaries execute via
//!   `crate::core::host_cmd::host_command`; ALL IPC & persisted structs carry `#[serde(default)]`.

use crate::core::db::Database;
use crate::core::env::{resolve_data_dir, resolve_home_dir};
#[cfg(target_os = "linux")]
use crate::core::epic_zh_titles::ensure_legendary_zh_locale_config;
use crate::core::epic_zh_titles::{
    is_zh_cache_entry_stale, load_zh_titles_cache, lookup_cached_steam_appid,
    normalize_game_title_key, resolve_authoritative_zh_title_online,
    resolve_cached_or_curated_zh_title, save_zh_titles_cache,
};
#[cfg(target_os = "linux")]
use crate::core::epic_zh_titles::lookup_steam_appid_online;
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{build_virtual_drives, discover_removable_media_dirs};
use crate::core::games::build_proton_launch_options_with_mounts;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::runtime_download::validate_elf64_x86_64_file;
#[cfg(target_os = "linux")]
use crate::core::runtime_download::{compute_file_sha256_hex, ct_eq_sha256};
use crate::core::save_archive::ensure_not_symlink;
use crate::core::steam::discover_steam_libraries;
use crate::core::steam_vdf::{
    compute_shortcut_appid, detect_steam_grid_image_ext, discover_proton_tools,
    discover_steam_accounts, find_primary_steam_root, has_steam_grid_portrait,
    is_dwproton_tool_id, is_steam_running, launch_steam_rungameid,
    read_compat_tool_mapping_file, read_shortcuts_file, relaunch_steam_silent,
    remove_compat_tool_mapping_file, remove_shortcut_in_file, remove_steam_grid_artwork,
    shutdown_steam_gracefully, steam_grid_dir_for_shortcuts, upsert_compat_tool_mapping_file,
    upsert_shortcut_file, write_steam_grid_artwork_file, ProtonToolOption, SteamAccountInfo,
    SteamGridSlot, UpsertShortcutParams,
};
#[cfg(target_os = "linux")]
use crate::core::updater::{concise_curl_stderr, parse_http_redirect_header};
use chrono::Utc;
use parking_lot::Mutex;
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
#[cfg(target_os = "linux")]
use std::io::Read;
#[cfg(target_os = "linux")]
use std::process::Stdio;
#[cfg(target_os = "linux")]
use std::time::Duration;

// ==================== Constants ====================

/// SQLite `kv_store` key for persisted LinDeck Epic Hub configuration & shortcut index.
pub const EPIC_CONFIG_KV_KEY: &str = "epic_config_v1";

/// Dual-source LinDeck mirror tag & manifest filename for `Heroic-Games-Launcher/legendary`.
pub const EPIC_RUNTIMES_TAG: &str = "epic-runtimes";
pub const EPIC_RUNTIMES_MANIFEST_FILE: &str = "epic-runtimes.json";
pub const EPIC_MIRROR_GITCODE_REPO: &str = "alltogether/lindeck";
pub const EPIC_MIRROR_GITHUB_REPO: &str = "Hukerr/lindeck";
pub const EPIC_UPSTREAM_LEGENDARY_REPO: &str = "Heroic-Games-Launcher/legendary";
pub const EPIC_UPSTREAM_ASSET_NAME: &str = "legendary_linux_x86_64";

/// Official Epic Games OAuth2 login page returning the `authorizationCode` JSON payload.
pub const EPIC_OFFICIAL_LOGIN_URL: &str = "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode";

/// Official Epic Games logout -> login URL for switching accounts cleanly inside the embedded WebView.
pub const EPIC_SWITCH_ACCOUNT_LOGIN_URL: &str = "https://www.epicgames.com/id/logout?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Flogin%3FredirectUrl%3Dhttps%253A%252F%252Fwww.epicgames.com%252Fid%252Fapi%252Fredirect%253FclientId%253D34a02cf8f4414e29b15921876da36f9a%2526responseType%253Dcode";

/// Internal localhost callback path intercepted by the embedded Epic login WebView (never hits network).
pub const EPIC_AUTO_LOGIN_CALLBACK_PATH: &str = "/lindeck-epic-callback";

/// Plausible size bounds for standalone `legendary_linux_x86_64` ELF64 binary (1 MiB ..= 120 MiB).
pub const MIN_LEGENDARY_BINARY_BYTES: u64 = 1 * 1024 * 1024;
pub const MAX_LEGENDARY_BINARY_BYTES: u64 = 120 * 1024 * 1024;

/// Maximum single cover image download size (8 MiB).
pub const MAX_EPIC_COVER_BYTES: usize = 8 * 1024 * 1024;

/// Maximum cover images fetched per batch request.
const MAX_COVER_BATCH_SIZE: usize = 24;

/// Maximum JSON manifest download size (1 MiB).
#[cfg(target_os = "linux")]
const MAX_MANIFEST_BYTES: &str = "1048576";

/// Managed filenames under `<data_dir>/runtimes/epic/`.
pub const LEGENDARY_BIN_FILENAME: &str = "legendary";
pub const EPIC_WRAPPER_FILENAME: &str = "launch-epic-game.sh";
pub const EPIC_RUNTIME_META_FILENAME: &str = "runtime-meta.json";
pub const EPIC_LIBRARY_CACHE_FILENAME: &str = "library-cache.json";

/// Static Gaming Mode & Desktop Mode Proton wrapper script (`0o755`, LF endings).
///
/// Invoked by Steam via `LaunchOptions`:
///   `"<wrapper>" "<app_name>" -- %command%`
///
/// 1. Queries `legendary launch <app_name> --dry-run --json` for a fresh single-use Epic
///    `exchange_code`, falling back to `--offline --dry-run --json` when offline.
/// 2. Safely extracts `egl_parameters`, `game_parameters`, `user_parameters`, `environment`,
///    and `working_directory` via stdin-piped Python 3 into NUL-delimited bash arrays.
/// 3. Executes Steam's native `%command%` (reaper + SteamLinuxRuntime_sniper + Proton + Game.exe)
///    with Epic launch arguments appended — ZERO token logging, ZERO shell injection.
pub const EPIC_WRAPPER_SCRIPT: &str = r#"#!/usr/bin/env bash
set -uo pipefail
# LinDeck Epic Games Steam Proton Wrapper v2 (Gaming Mode & Desktop Mode)
# Usage: launch-epic-game.sh <epic_app_name> -- %command%

APP_NAME="${1:-}"
if [ -z "$APP_NAME" ]; then
  exit 2
fi
shift
if [ "${1:-}" = "--" ]; then
  shift
fi
if [ "$#" -eq 0 ]; then
  exit 2
fi

SCRIPT_DIR="$(dirname "$(readlink -f "$0")")"
LEGENDARY_BIN="${LINDECK_LEGENDARY_BIN:-$SCRIPT_DIR/legendary}"
EPIC_DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/lindeck/epic"
export LEGENDARY_CONFIG_PATH="${LINDECK_EPIC_CONFIG:-$EPIC_DATA_DIR/legendary-config}"
LAUNCH_LOG="${LINDECK_EPIC_LOG:-$EPIC_DATA_DIR/last-launch.log}"

# Prevent AppImage leakage into Steam/Proton while preserving Steam's LD_LIBRARY_PATH / LD_PRELOAD for exec "$@"
unset APPIMAGE APPDIR

# Run host Legendary / Python 3 isolated from Steam Linux Runtime LD_* & Python env pollution
run_clean() {
  env -u LD_LIBRARY_PATH -u LD_PRELOAD -u PYTHONHOME -u PYTHONPATH -u PYTHONUSERBASE -u APPIMAGE -u APPDIR -u ORIG_LD_LIBRARY_PATH PYTHONUTF8=1 PYTHONIOENCODING=utf-8 "$@"
}

run_with_timeout() {
  local secs="$1"
  shift
  if command -v timeout >/dev/null 2>&1; then
    run_clean timeout "${secs}s" "$@"
  else
    run_clean "$@"
  fi
}

EXTRA_ARGS=()
WORKDIR=""
LAUNCH_MODE="direct"

if [ -x "$LEGENDARY_BIN" ] && command -v python3 >/dev/null 2>&1; then
  DRY_JSON="$(run_with_timeout 12 "$LEGENDARY_BIN" launch "$APP_NAME" --dry-run --json 2>/dev/null || true)"
  if [ -n "$DRY_JSON" ] && [[ "$DRY_JSON" == *"{"* ]]; then
    LAUNCH_MODE="online"
  else
    DRY_JSON="$(run_with_timeout 8 "$LEGENDARY_BIN" launch "$APP_NAME" --offline --dry-run --json 2>/dev/null || true)"
    if [ -n "$DRY_JSON" ] && [[ "$DRY_JSON" == *"{"* ]]; then
      LAUNCH_MODE="offline"
    else
      LAUNCH_MODE="fallback_no_auth"
    fi
  fi

  if [ -n "$DRY_JSON" ] && [[ "$DRY_JSON" == *"{"* ]]; then
    WORKDIR="$(printf '%s' "$DRY_JSON" | run_clean python3 -c '
import json, sys
try:
    raw = sys.stdin.read()
    idx = raw.find("{")
    if idx >= 0:
        d = json.loads(raw[idx:])
        wd = d.get("working_directory") or d.get("game_directory") or ""
        if isinstance(wd, str):
            sys.stdout.write(wd)
except Exception:
    pass
' 2>/dev/null || true)"

    while IFS= read -r -d '' arg; do
      EXTRA_ARGS+=("$arg")
    done < <(printf '%s' "$DRY_JSON" | run_clean python3 -c '
import json, sys
try:
    raw = sys.stdin.read()
    idx = raw.find("{")
    if idx >= 0:
        d = json.loads(raw[idx:])
        for key in ("egl_parameters", "game_parameters", "user_parameters"):
            vals = d.get(key) or []
            if isinstance(vals, list):
                for item in vals:
                    if isinstance(item, str) and item:
                        sys.stdout.write(item + "\0")
except Exception:
    pass
' 2>/dev/null)

    while IFS= read -r -d '' kv; do
      KEY="${kv%%=*}"
      VAL="${kv#*=}"
      if [[ "$KEY" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
        export "$KEY=$VAL"
      fi
    done < <(printf '%s' "$DRY_JSON" | run_clean python3 -c '
import json, sys
BLOCKED_EXACT = {
    "LD_LIBRARY_PATH", "LD_PRELOAD", "PATH", "HOME", "USER",
    "WINEPREFIX", "WINEARCH", "WINELOADER", "WINESERVER",
    "DISPLAY", "WAYLAND_DISPLAY", "PYTHONHOME", "PYTHONPATH",
}
BLOCKED_PREFIXES = ("STEAM_", "PRESSURE_VESSEL_", "PROTON_", "XDG_")
try:
    raw = sys.stdin.read()
    idx = raw.find("{")
    if idx >= 0:
        d = json.loads(raw[idx:])
        env = d.get("environment") or {}
        if isinstance(env, dict):
            for k, v in env.items():
                if not isinstance(k, str) or not isinstance(v, str):
                    continue
                if k in BLOCKED_EXACT or k.startswith(BLOCKED_PREFIXES):
                    continue
                sys.stdout.write(f"{k}={v}\0")
except Exception:
    pass
' 2>/dev/null)
  fi
fi

# Write strictly redacted launch diagnostic line (ZERO tokens, ZERO raw args)
if [ -d "$EPIC_DATA_DIR" ] && [ ! -L "$LAUNCH_LOG" ]; then
  printf '%s app=%s mode=%s args=%d\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || echo unknown)" "$APP_NAME" "$LAUNCH_MODE" "${#EXTRA_ARGS[@]}" > "$LAUNCH_LOG" 2>/dev/null || true
fi

if [ -n "$WORKDIR" ] && [ -d "$WORKDIR" ]; then
  cd "$WORKDIR" || true
fi

exec "$@" "${EXTRA_ARGS[@]}"
"#;

// ==================== Persisted & IPC Data Models (All Carry #[serde(default)]) ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct EpicRuntimeMeta {
    pub version: String,
    pub source: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct EpicSteamShortcutRecord {
    pub appid_u32: u32,
    pub account_id: String,
    pub proton_tool: String,
    pub added_at: String,
    pub artwork_synced: bool,
}

/// Persisted under SQLite `kv_store` key `"epic_config_v1"`.
/// NEVER persists OAuth tokens, refresh tokens, or authorization codes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EpicPersistedConfig {
    pub install_base_dir: Option<String>,
    pub auto_add_to_steam: bool,
    pub preferred_proton_tool: Option<String>,
    pub managed_steam_account_id: Option<String>,
    pub steam_shortcuts: BTreeMap<String, EpicSteamShortcutRecord>,
}

impl Default for EpicPersistedConfig {
    fn default() -> Self {
        Self {
            install_base_dir: None,
            auto_add_to_steam: true,
            preferred_proton_tool: None,
            managed_steam_account_id: None,
            steam_shortcuts: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicAccountStatus {
    pub logged_in: bool,
    pub display_name: Option<String>,
    pub account_id: Option<String>,
    pub has_heroic_importable_session: bool,
    pub heroic_session_source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicStorageOption {
    pub id: String,
    pub label: String,
    pub mount_path: String,
    pub install_base_dir: String,
    /// `"ssd"` | `"microsd"` | `"usb"` | `"custom"`
    pub kind: String,
    pub is_removable: bool,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct CachedEpicCatalogGame {
    pub app_name: String,
    pub app_title: String,
    pub namespace: String,
    pub catalog_item_id: String,
    pub developer: String,
    pub description: String,
    pub build_version: String,
    pub can_run_offline: bool,
    pub cloud_save_supported: bool,
    pub is_dlc: bool,
    pub cover_tall_url: Option<String>,
    pub cover_wide_url: Option<String>,
    pub cover_logo_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicLibraryCacheFile {
    pub refreshed_at: String,
    pub account_display_name: Option<String>,
    pub games: Vec<CachedEpicCatalogGame>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LegendaryInstalledRecord {
    pub app_name: String,
    pub title: String,
    pub install_path: String,
    pub executable: String,
    pub version: String,
    pub install_size: u64,
    pub can_run_offline: bool,
    pub is_dlc: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicGameEntry {
    pub app_name: String,
    pub app_title: String,
    pub zh_title: Option<String>,
    pub namespace: String,
    pub catalog_item_id: String,
    pub developer: String,
    pub description: String,
    pub build_version: String,
    pub installed_version: Option<String>,
    pub update_available: bool,
    pub installed: bool,
    pub install_path: Option<String>,
    pub install_size_bytes: u64,
    pub executable_rel: Option<String>,
    pub executable_abs: Option<String>,
    pub executable_exists: bool,
    pub can_run_offline: bool,
    pub cloud_save_supported: bool,
    pub cover_tall_url: Option<String>,
    pub cover_wide_url: Option<String>,
    pub cover_logo_url: Option<String>,
    pub has_local_cover: bool,
    pub in_steam: bool,
    pub steam_appid_u32: Option<u32>,
    pub steam_rungameid: Option<u64>,
    pub steam_uri: Option<String>,
    pub steam_proton_tool: Option<String>,
    pub steam_artwork_synced: bool,
    pub steam_shortcut_healthy: bool,
    pub steam_issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicHubOverview {
    pub checked_at: String,
    /// `"not_installed"` | `"ready"` | `"missing_exec_perm"` | `"missing_wrapper"` | `"corrupted"`
    pub runtime_health: String,
    pub runtime_health_detail: Option<String>,
    pub runtime_installed: bool,
    pub runtime_version: Option<String>,
    pub runtime_source: Option<String>,
    pub runtime_path: String,
    pub wrapper_path: String,
    pub runtime_size_bytes: u64,
    pub system_legendary_path: Option<String>,

    pub account: EpicAccountStatus,
    pub epic_login_url: String,
    pub epic_login_qr_svg: String,

    pub install_base_dir: String,
    pub storage_options: Vec<EpicStorageOption>,
    pub auto_add_to_steam: bool,
    pub preferred_proton_tool: String,

    pub steam_root: Option<String>,
    pub steam_running: bool,
    pub steam_accounts: Vec<SteamAccountInfo>,
    pub active_steam_account_id: Option<String>,
    pub proton_tools: Vec<ProtonToolOption>,
    pub recommended_proton_tool: String,

    pub library_cached_at: Option<String>,
    pub library_total_count: usize,
    pub installed_count: usize,
    pub in_steam_count: usize,
    pub games: Vec<EpicGameEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EpicRuntimeInstallProgress {
    pub active: bool,
    /// `"idle"` | `"fetching_manifest"` | `"downloading"` | `"verifying"` | `"installing"` | `"done"` | `"cancelled"` | `"error"`
    pub stage: String,
    pub source: String,
    pub version: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
    pub error: Option<String>,
}

impl Default for EpicRuntimeInstallProgress {
    fn default() -> Self {
        Self {
            active: false,
            stage: "idle".into(),
            source: String::new(),
            version: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: String::new(),
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EpicGameTaskProgress {
    pub active: bool,
    pub app_name: String,
    pub app_title: String,
    /// `"idle"` | `"install"` | `"update"` | `"verify"` | `"uninstall"` | `"sync_saves"`
    pub operation: String,
    /// `"idle"` | `"preparing"` | `"downloading"` | `"verifying"` | `"syncing_steam"` | `"done"` | `"cancelled"` | `"error"`
    pub stage: String,
    pub percent: f64,
    pub downloaded_mib: f64,
    pub written_mib: f64,
    pub download_size_bytes: u64,
    pub install_size_bytes: u64,
    pub download_speed: String,
    pub eta: String,
    pub running_for: String,
    pub current_item: u64,
    pub total_items: u64,
    pub message: String,
    pub error: Option<String>,
    pub completed_steam_sync: bool,
}

impl Default for EpicGameTaskProgress {
    fn default() -> Self {
        Self {
            active: false,
            app_name: String::new(),
            app_title: String::new(),
            operation: "idle".into(),
            stage: "idle".into(),
            percent: 0.0,
            downloaded_mib: 0.0,
            written_mib: 0.0,
            download_size_bytes: 0,
            install_size_bytes: 0,
            download_speed: String::new(),
            eta: String::new(),
            running_for: String::new(),
            current_item: 0,
            total_items: 0,
            message: String::new(),
            error: None,
            completed_steam_sync: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicLoginResult {
    pub display_name: String,
    pub account_id: Option<String>,
    pub library_count: usize,
    pub installed_count: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EpicAutoLoginStatus {
    /// `"idle"` | `"waiting"` | `"logging_in"` | `"success"` | `"error"` | `"closed"`
    pub stage: String,
    pub message: String,
    pub display_name: Option<String>,
    pub library_count: usize,
    pub installed_count: usize,
    pub error: Option<String>,
}

impl Default for EpicAutoLoginStatus {
    fn default() -> Self {
        Self {
            stage: "idle".into(),
            message: String::new(),
            display_name: None,
            library_count: 0,
            installed_count: 0,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicLibraryRefreshResult {
    pub library_total_count: usize,
    pub installed_count: usize,
    pub in_steam_count: usize,
    pub refreshed_at: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicGameSizeInfo {
    pub app_name: String,
    pub app_title: String,
    pub download_size_bytes: u64,
    pub install_size_bytes: u64,
    pub target_dir: String,
    pub target_free_bytes: u64,
    pub space_sufficient: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicSteamSyncRequest {
    pub app_name: String,
    pub account_id: Option<String>,
    pub proton_tool: Option<String>,
    pub restart_steam: bool,
    pub sync_artwork: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicSteamSyncResult {
    pub app_name: String,
    pub app_title: String,
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub proton_tool: String,
    pub artwork_files_written: usize,
    pub steam_restarted: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicBatchSteamSyncResult {
    pub synced_count: usize,
    pub failed_games: Vec<String>,
    pub artwork_files_written: usize,
    pub steam_restarted: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicCoverBatchItem {
    pub app_name: String,
    pub data_url: Option<String>,
    pub zh_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicActionResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicSettingsUpdateReq {
    pub install_base_dir: Option<String>,
    pub auto_add_to_steam: Option<bool>,
    pub preferred_proton_tool: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicInstallGameReq {
    pub app_name: String,
    pub install_base_dir: Option<String>,
    pub with_dlcs: bool,
    pub auto_add_to_steam: bool,
    pub steam_account_id: Option<String>,
    pub proton_tool: Option<String>,
    pub restart_steam_after_sync: bool,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct EpicMirrorManifest {
    schema_version: u32,
    runtime_id: String,
    version: String,
    asset_name: String,
    size: u64,
    sha256: String,
}

// ==================== Global Single-Flight Task State ====================

static EPIC_RUNTIME_PROGRESS: OnceLock<Mutex<EpicRuntimeInstallProgress>> = OnceLock::new();
static EPIC_RUNTIME_CANCEL: OnceLock<AtomicBool> = OnceLock::new();
#[cfg(target_os = "linux")]
static EPIC_RUNTIME_BUSY: OnceLock<AtomicBool> = OnceLock::new();

static EPIC_GAME_PROGRESS: OnceLock<Mutex<EpicGameTaskProgress>> = OnceLock::new();
static EPIC_GAME_CANCEL: OnceLock<AtomicBool> = OnceLock::new();
#[cfg(target_os = "linux")]
static EPIC_GAME_BUSY: OnceLock<AtomicBool> = OnceLock::new();
#[cfg(target_os = "linux")]
static EPIC_GAME_ACTIVE_PID: OnceLock<Mutex<Option<u32>>> = OnceLock::new();
#[cfg(target_os = "linux")]
static EPIC_AUTH_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

static EPIC_AUTO_LOGIN_STATUS: OnceLock<Mutex<EpicAutoLoginStatus>> = OnceLock::new();

#[cfg(target_os = "linux")]
fn auth_lock() -> &'static Mutex<()> {
    EPIC_AUTH_LOCK.get_or_init(|| Mutex::new(()))
}

#[cfg(target_os = "linux")]
struct GameBusyGuard;

#[cfg(target_os = "linux")]
impl Drop for GameBusyGuard {
    fn drop(&mut self) {
        game_busy_flag().store(false, Ordering::SeqCst);
    }
}

#[cfg(target_os = "linux")]
fn acquire_game_busy_guard(busy_msg: &str) -> CoreResult<GameBusyGuard> {
    if game_busy_flag()
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(CoreError::InvalidInput(busy_msg.into()));
    }
    Ok(GameBusyGuard)
}

/// Render an offline high-contrast SVG QR code for the Epic login URL so Steam Deck users can
/// scan with their phone when an embedded WebView hits CAPTCHA or third-party OAuth popups.
pub fn render_epic_login_qr_svg(url: &str) -> String {
    let Ok(qr) = QrCode::encode_text(url, QrCodeEcc::Low) else {
        return String::new();
    };
    let size = qr.size();
    let border = 3;
    let dim = size + border * 2;
    let mut path = String::with_capacity((size * size) as usize * 6);
    for y in 0..size {
        for x in 0..size {
            if qr.get_module(x, y) {
                use std::fmt::Write;
                let _ = write!(path, "M{},{}h1v1h-1z", x + border, y + border);
            }
        }
    }
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {dim} {dim}" shape-rendering="crispEdges" role="img" aria-label="Epic 官方登录二维码"><rect width="100%" height="100%" fill="#ffffff"/><path d="{path}" fill="#0f172a"/></svg>"##
    )
}

fn auto_login_status_lock() -> &'static Mutex<EpicAutoLoginStatus> {
    EPIC_AUTO_LOGIN_STATUS.get_or_init(|| Mutex::new(EpicAutoLoginStatus::default()))
}

pub fn get_epic_auto_login_status() -> EpicAutoLoginStatus {
    auto_login_status_lock().lock().clone()
}

pub fn reset_epic_auto_login_idle() {
    *auto_login_status_lock().lock() = EpicAutoLoginStatus::default();
}

pub fn reset_epic_auto_login_waiting(message: impl Into<String>) {
    let mut s = auto_login_status_lock().lock();
    *s = EpicAutoLoginStatus {
        stage: "waiting".into(),
        message: message.into(),
        display_name: None,
        library_count: 0,
        installed_count: 0,
        error: None,
    };
}

pub fn set_epic_auto_login_logging_in() {
    let mut s = auto_login_status_lock().lock();
    s.stage = "logging_in".into();
    s.message = "已自动捕获 Epic 登录授权码，正在验证账号并拉取您的全部游戏库…".into();
    s.error = None;
}

pub fn set_epic_auto_login_success(res: &EpicLoginResult) {
    let mut s = auto_login_status_lock().lock();
    s.stage = "success".into();
    s.message = res.message.clone();
    s.display_name = Some(res.display_name.clone());
    s.library_count = res.library_count;
    s.installed_count = res.installed_count;
    s.error = None;
}

pub fn set_epic_auto_login_error(err: impl Into<String>) {
    let err_str = err.into();
    let mut s = auto_login_status_lock().lock();
    s.stage = "error".into();
    s.message = format!("自动登录失败：{}", err_str);
    s.error = Some(err_str);
}

pub fn mark_epic_auto_login_closed_if_waiting() {
    let mut s = auto_login_status_lock().lock();
    if s.stage == "waiting" {
        s.stage = "closed".into();
        s.message = "登录窗口已关闭（尚未完成登录）".into();
    }
}

/// Extract a validated Epic authorization code from an intercepted localhost callback URL
/// (`https://localhost/lindeck-epic-callback?code=...` or `https://localhost/launcher/authorized?code=...`).
pub fn extract_epic_callback_code_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_callback = lower.starts_with("https://localhost/lindeck-epic-callback")
        || lower.starts_with("http://localhost/lindeck-epic-callback")
        || lower.starts_with("https://127.0.0.1/lindeck-epic-callback")
        || lower.starts_with("https://localhost/launcher/authorized")
        || lower.starts_with("http://localhost/launcher/authorized");
    if !is_callback {
        return None;
    }
    let raw_code = extract_code_query_param(trimmed)?;
    extract_epic_auth_code(&raw_code).ok()
}

/// Translate Legendary `auth --code` stderr/stdout diagnostics into actionable Chinese guidance,
/// strictly scrubbing any OAuth tokens or secrets.
pub fn diagnose_epic_auth_failure(stderr: &str, stdout: &str) -> String {
    let combined = format!("{}\n{}", stderr, stdout);
    let lower = combined.to_ascii_lowercase();

    if lower.contains("authorization_code_not_found")
        || lower.contains("invalid_grant")
        || lower.contains("code_not_found")
    {
        return "Epic 授权码已过期、已使用或无效（Epic 授权码仅几分钟有效且单次有效）。请直接点击「一键登录 Epic 账号」，登录完成后系统将自动捕获并完成登录，无需手动复制粘贴！".into();
    }

    if lower.contains("corrective_action_required") {
        return "Epic 要求该账号先在网页完成协议确认或安全验证（corrective_action_required），请在登录窗口完成提示步骤后重试。".into();
    }

    if lower.contains("connectionerror")
        || lower.contains("newconnectionerror")
        || lower.contains("nameresolutionerror")
        || lower.contains("connecttimeout")
        || lower.contains("readtimeout")
        || lower.contains("proxyerror")
        || lower.contains("sslerror")
        || lower.contains("max retries exceeded")
    {
        return "无法连接 Epic 官方认证服务器（account-public-service-prod03.ol.epicgames.com），请检查网络或开启代理/加速器后重试。".into();
    }

    if lower.contains("modulenotfounderror")
        || lower.contains("no module named")
        || lower.contains("python3: not found")
        || lower.contains("permission denied")
    {
        return format!(
            "Legendary 运行环境异常，请点击「修复引擎」或重新安装开源 Epic 引擎（详情：{}）",
            sanitize_legendary_diagnostic_line(&combined)
        );
    }

    let detail = sanitize_legendary_diagnostic_line(&combined);
    if detail.is_empty() {
        "Epic 认证未生成有效会话文件 user.json（授权码可能已过期或网络异常），请直接点击「一键登录 Epic 账号」重试。".into()
    } else {
        format!("Epic 登录失败：{}", detail)
    }
}

fn sanitize_legendary_diagnostic_line(combined: &str) -> String {
    let lines: Vec<&str> = combined
        .lines()
        .map(str::trim)
        .filter(|t| {
            !t.is_empty()
                && !t.contains("AUTH_PASSWORD")
                && !t.contains("access_token")
                && !t.contains("refresh_token")
                && !t.contains("authorizationCode")
                && !t.contains("--code")
        })
        .collect();

    for line in lines.iter().rev() {
        if line.contains("errorCode")
            || line.contains("Logging in failed")
            || line.contains("InvalidCredentialsError")
            || line.contains("ERROR")
            || line.contains("CRITICAL")
            || line.contains("Error:")
        {
            return line.chars().take(240).collect();
        }
    }
    lines
        .last()
        .copied()
        .unwrap_or("")
        .chars()
        .take(240)
        .collect()
}

fn runtime_progress_lock() -> &'static Mutex<EpicRuntimeInstallProgress> {
    EPIC_RUNTIME_PROGRESS.get_or_init(|| Mutex::new(EpicRuntimeInstallProgress::default()))
}

fn runtime_cancel_flag() -> &'static AtomicBool {
    EPIC_RUNTIME_CANCEL.get_or_init(|| AtomicBool::new(false))
}

#[cfg(target_os = "linux")]
fn runtime_busy_flag() -> &'static AtomicBool {
    EPIC_RUNTIME_BUSY.get_or_init(|| AtomicBool::new(false))
}

fn game_progress_lock() -> &'static Mutex<EpicGameTaskProgress> {
    EPIC_GAME_PROGRESS.get_or_init(|| Mutex::new(EpicGameTaskProgress::default()))
}

fn game_cancel_flag() -> &'static AtomicBool {
    EPIC_GAME_CANCEL.get_or_init(|| AtomicBool::new(false))
}

#[cfg(target_os = "linux")]
fn game_busy_flag() -> &'static AtomicBool {
    EPIC_GAME_BUSY.get_or_init(|| AtomicBool::new(false))
}

#[cfg(target_os = "linux")]
fn game_active_pid_lock() -> &'static Mutex<Option<u32>> {
    EPIC_GAME_ACTIVE_PID.get_or_init(|| Mutex::new(None))
}

pub fn get_epic_runtime_install_progress() -> EpicRuntimeInstallProgress {
    runtime_progress_lock().lock().clone()
}

pub fn get_epic_game_task_progress() -> EpicGameTaskProgress {
    game_progress_lock().lock().clone()
}

pub fn cancel_epic_runtime_install() -> EpicActionResult {
    runtime_cancel_flag().store(true, Ordering::SeqCst);
    let mut p = runtime_progress_lock().lock();
    if p.active {
        p.stage = "cancelled".into();
        p.message = "正在取消 Epic 引擎安装…".into();
    }
    EpicActionResult {
        ok: true,
        message: "已请求取消 Epic 引擎安装".into(),
    }
}

pub fn cancel_epic_game_task() -> EpicActionResult {
    game_cancel_flag().store(true, Ordering::SeqCst);
    #[cfg(target_os = "linux")]
    {
        if let Some(pid) = *game_active_pid_lock().lock() {
            // Send SIGTERM so Legendary cleanly saves `.resume` state for future resume!
            unsafe {
                let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
    let mut p = game_progress_lock().lock();
    if p.active {
        p.stage = "cancelled".into();
        p.message = "已发送暂停/取消信号，正在保存断点续传状态…".into();
    }
    EpicActionResult {
        ok: true,
        message: "已暂停/取消当前任务，已下载分片已保留支持断点续传".into(),
    }
}

// ==================== Path Layout & Security Validators ====================

pub fn epic_runtime_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("runtimes").join("epic")
}

pub fn epic_legendary_bin_path(data_dir: &Path) -> PathBuf {
    epic_runtime_dir(data_dir).join(LEGENDARY_BIN_FILENAME)
}

pub fn epic_wrapper_path(data_dir: &Path) -> PathBuf {
    epic_runtime_dir(data_dir).join(EPIC_WRAPPER_FILENAME)
}

pub fn epic_runtime_meta_path(data_dir: &Path) -> PathBuf {
    epic_runtime_dir(data_dir).join(EPIC_RUNTIME_META_FILENAME)
}

pub fn epic_data_root(data_dir: &Path) -> PathBuf {
    data_dir.join("epic")
}

pub fn epic_legendary_config_dir(data_dir: &Path) -> PathBuf {
    epic_data_root(data_dir).join("legendary-config")
}

pub fn epic_covers_dir(data_dir: &Path) -> PathBuf {
    epic_data_root(data_dir).join("covers")
}

pub fn epic_library_cache_path(data_dir: &Path) -> PathBuf {
    epic_data_root(data_dir).join(EPIC_LIBRARY_CACHE_FILENAME)
}

pub fn default_epic_games_dir(home_dir: &Path) -> PathBuf {
    home_dir.join("Games").join("Epic")
}

/// Strictly validate an Epic `app_name` identifier to prevent CLI flag injection or path traversal.
pub fn validate_epic_app_name(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(CoreError::InvalidInput(
            "Epic 游戏标识 (app_name) 不能为空且长度需在 1..=128 字符内".into(),
        ));
    }
    if trimmed.starts_with('-') || trimmed.starts_with('.') || trimmed.contains("..") {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截非法的 Epic 游戏标识：'{}'",
            trimmed
        )));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
    {
        return Err(CoreError::SecurityViolation(format!(
            "Epic 游戏标识包含不允许的字符：'{}'",
            trimmed
        )));
    }
    Ok(trimmed.to_string())
}

/// Produce a deterministic filesystem-safe filename stem for a validated Epic `app_name`.
pub fn safe_epic_file_stem(app_name: &str) -> String {
    app_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Extract and validate an Epic OAuth2 `authorizationCode` from raw user input.
///
/// Accepts ALL common copy-paste formats from Epic's redirect page:
/// 1. Raw code string: `a1b2c3d4e5f6...`
/// 2. Full JSON body: `{"redirectUrl":"...","authorizationCode":"a1b2c3d4...","sid":null}`
/// 3. Redirect URL: `https://localhost/launcher/authorized?code=a1b2c3d4...`
/// 4. Quoted or whitespace-padded strings.
pub fn extract_epic_auth_code(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "请先粘贴 Epic 登录页面返回的 authorizationCode 或整段 JSON 内容".into(),
        ));
    }

    let mut candidate: Option<String> = None;

    // 1. Try parsing as JSON object containing `"authorizationCode"` or `"redirectUrl"`
    if let Some(brace_idx) = trimmed.find('{') {
        if let Ok(val) = serde_json::from_str::<Value>(&trimmed[brace_idx..]) {
            if let Some(code) = val.get("authorizationCode").and_then(Value::as_str) {
                let c = code.trim();
                if !c.is_empty() {
                    candidate = Some(c.to_string());
                }
            }
            if candidate.is_none() {
                if let Some(redir) = val.get("redirectUrl").and_then(Value::as_str) {
                    if let Some(c) = extract_code_query_param(redir) {
                        candidate = Some(c);
                    }
                }
            }
        }
    }

    // 2. Try extracting `"authorizationCode": "..."` even from partially truncated JSON paste
    if candidate.is_none() {
        if let Some(pos) = trimmed.find("authorizationCode") {
            let after = &trimmed[pos + "authorizationCode".len()..];
            if let Some(colon) = after.find(':') {
                let val_part = after[colon + 1..].trim_start();
                let unquoted = val_part
                    .strip_prefix('"')
                    .and_then(|s| s.split('"').next())
                    .or_else(|| {
                        val_part
                            .strip_prefix('\'')
                            .and_then(|s| s.split('\'').next())
                    });
                if let Some(c) = unquoted.map(str::trim).filter(|s| !s.is_empty()) {
                    candidate = Some(c.to_string());
                }
            }
        }
    }

    // 3. Try extracting `?code=...` or `&code=...` from a pasted URL
    if candidate.is_none() {
        if let Some(c) = extract_code_query_param(trimmed) {
            candidate = Some(c);
        }
    }

    // 4. Fallback: raw code string (strip surrounding quotes)
    let code = candidate.unwrap_or_else(|| {
        trimmed
            .trim_matches(|c| c == '"' || c == '\'' || c == '`' || c == ';')
            .trim()
            .to_string()
    });

    if code.len() < 16 || code.len() > 128 {
        return Err(CoreError::InvalidInput(
            "未能识别有效的 Epic authorizationCode（长度通常为 32 位字母数字），请完整复制页面中的 JSON 或 code 字符串".into(),
        ));
    }
    if code.starts_with('-')
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(CoreError::SecurityViolation(
            "粘贴的 authorizationCode 包含非法字符，请仅粘贴 Epic 登录重定向页的 JSON 或授权码".into(),
        ));
    }

    Ok(code)
}

fn extract_code_query_param(s: &str) -> Option<String> {
    for needle in ["?code=", "&code="] {
        if let Some(idx) = s.find(needle) {
            let rest = &s[idx + needle.len()..];
            let end = rest
                .find(|c: char| matches!(c, '&' | '#' | '"' | '\'' | ' ' | '\n' | '\r' | '}'))
                .unwrap_or(rest.len());
            let c = rest[..end].trim();
            if !c.is_empty() {
                return Some(c.to_string());
            }
        }
    }
    None
}

/// Validate that a URL is an HTTPS-443 Epic/Steam CDN image host (prevents SSRF / arbitrary host fetching).
/// Automatically percent-encodes literal spaces that Epic CDN filenames frequently contain.
pub fn validate_epic_cdn_url(url: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('\t') {
        return Err(CoreError::SecurityViolation(
            "封面链接包含非法控制字符".into(),
        ));
    }
    let normalized = if trimmed.contains(' ') {
        trimmed.replace(' ', "%20")
    } else {
        trimmed.to_string()
    };
    let rest = normalized.strip_prefix("https://").ok_or_else(|| {
        CoreError::SecurityViolation("仅允许从 HTTPS Epic 官方 CDN 下载游戏封面".into())
    })?;
    if normalized.contains(char::is_whitespace) {
        return Err(CoreError::SecurityViolation(
            "封面链接包含非法空白或控制字符".into(),
        ));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return Err(CoreError::SecurityViolation(format!(
            "封面链接主机段格式不合法：'{}'",
            authority
        )));
    }
    let host = authority.to_ascii_lowercase();
    let allowed = host == "epicgames.com"
        || host.ends_with(".epicgames.com")
        || host == "unrealengine.com"
        || host.ends_with(".unrealengine.com")
        || host == "epicgames.dev"
        || host.ends_with(".epicgames.dev")
        || host.ends_with(".akamaized.net")
        || host.ends_with(".steamstatic.com");
    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "封面链接域名 '{}' 不在 Epic 官方 CDN 白名单内",
            host
        )));
    }
    Ok(normalized)
}

/// Validate a runtime download URL against strict HTTPS-443 GitCode/GitHub mirror & upstream hosts.
pub fn validate_epic_runtime_download_url(url: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    let rest = trimmed.strip_prefix("https://").ok_or_else(|| {
        CoreError::SecurityViolation("仅允许从 HTTPS 官方源下载 Legendary 运行时".into())
    })?;
    if trimmed.contains('\0')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || trimmed.contains(char::is_whitespace)
    {
        return Err(CoreError::SecurityViolation(
            "运行时下载链接包含非法字符".into(),
        ));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return Err(CoreError::SecurityViolation(format!(
            "运行时下载链接主机段非法：'{}'",
            authority
        )));
    }
    let host = authority.to_ascii_lowercase();
    let allowed = matches!(
        host.as_str(),
        "gitcode.com"
            | "api.gitcode.com"
            | "raw.gitcode.com"
            | "cdn.gitcode.com"
            | "release.gitcode.com"
            | "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    ) || host.ends_with(".gitcode.com")
        || host.ends_with(".gitcode.net")
        || host.ends_with(".githubusercontent.com");
    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "运行时下载域名 '{}' 不在 GitCode/GitHub 白名单内",
            host
        )));
    }
    Ok(trimmed.to_string())
}

/// Validate a user-chosen Epic game library base directory (must be absolute, non-root, no traversal).
pub fn validate_epic_install_base_dir(raw: &str, home_dir: &Path) -> CoreResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::InvalidInput("游戏安装目录不能为空或包含非法字符".into()));
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        home_dir.join(rest)
    } else if trimmed == "~" {
        home_dir.to_path_buf()
    } else {
        PathBuf::from(trimmed)
    };
    if !expanded.is_absolute() {
        return Err(CoreError::InvalidInput("游戏安装目录必须是绝对路径".into()));
    }
    for comp in expanded.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(CoreError::SecurityViolation(
                "游戏安装目录不允许包含 '..' 路径穿越".into(),
            ));
        }
    }
    let s = expanded.to_string_lossy();
    let norm = s.trim_end_matches('/');
    if norm.is_empty()
        || norm == "/"
        || norm == "/usr"
        || norm.starts_with("/usr/")
        || norm == "/etc"
        || norm.starts_with("/etc/")
        || norm == "/var"
        || norm.starts_with("/var/")
        || norm == "/boot"
        || norm.starts_with("/boot/")
        || norm == "/sys"
        || norm.starts_with("/sys/")
        || norm == "/proc"
        || norm.starts_with("/proc/")
    {
        return Err(CoreError::SecurityViolation(format!(
            "禁止将 Epic 游戏安装到受保护的系统目录：{}",
            expanded.display()
        )));
    }
    Ok(expanded)
}

/// Guard against writing/downloading into an unmounted removable media path (`/run/media/...` or
/// `/media/...`), which on SteamOS would silently create folders inside RAM-backed tmpfs or fail.
pub fn validate_epic_removable_mount_target(
    target_dir: &Path,
    mounted_removable_dirs: &[PathBuf],
) -> CoreResult<()> {
    let raw = target_dir.to_string_lossy().replace('\\', "/");
    let norm = raw.trim_end_matches('/');
    let is_removable_prefix = norm == "/run/media"
        || norm.starts_with("/run/media/")
        || norm == "/media"
        || norm.starts_with("/media/");
    if !is_removable_prefix {
        return Ok(());
    }

    let mounted = mounted_removable_dirs.iter().any(|m| {
        let mr = m.to_string_lossy().replace('\\', "/");
        let mnorm = mr.trim_end_matches('/');
        !mnorm.is_empty() && (norm == mnorm || norm.starts_with(&format!("{}/", mnorm)))
    });
    if !mounted {
        return Err(CoreError::NotFound(format!(
            "目标外置存储（microSD 卡 / U 盘）当前未挂载，已阻止写入临时文件系统：{}。请先插入存储卡或切换至内置 SSD 后重试",
            target_dir.display()
        )));
    }
    Ok(())
}

/// Parse Legendary `sync-saves` CLI output into a clear Chinese status summary (never echoing tokens).
pub fn summarize_cloud_save_sync_output(game_title: &str, stdout: &str, stderr: &str) -> String {
    let combined = format!("{}\n{}", stdout, stderr);
    let lower = combined.to_ascii_lowercase();
    if lower.contains("no cloud saves") || lower.contains("no saves found") || lower.contains("not found on server") {
        return format!("《{}》云端与本地均暂无可同步的云存档记录", game_title);
    }
    if lower.contains("up to date") || lower.contains("already up-to-date") || lower.contains("nothing to do") {
        return format!("《{}》Epic 云存档已是最新状态，无需覆盖", game_title);
    }
    let uploaded = lower.contains("uploading") || lower.contains("uploaded");
    let downloaded = lower.contains("downloading") || lower.contains("downloaded");
    match (uploaded, downloaded) {
        (true, true) => format!("已完成《{}》Epic 云存档双向同步（上传与下载）", game_title),
        (true, false) => format!("已将《{}》本地最新存档上传至 Epic 云端", game_title),
        (false, true) => format!("已从 Epic 云端拉取《{}》最新存档到 Steam Proton 前缀", game_title),
        (false, false) => format!("已完成《{}》Epic 云存档同步", game_title),
    }
}

/// Atomically restore backed-up `user.json` bytes with strict `0o600` permissions on failed re-login.
pub fn restore_user_json_bytes(config_dir: &Path, backup: &[u8]) -> CoreResult<()> {
    ensure_private_config_dir(config_dir)?;
    let user_path = config_dir.join("user.json");
    if user_path.exists() {
        ensure_not_symlink(&user_path)?;
    }
    let tmp = config_dir.join(format!(".user.restore.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, backup)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, &user_path)?;
    Ok(())
}

// ==================== Pure-Rust Base64 Encoder (Zero Extra Crate) ====================

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
    }
    let rem = chunks.remainder();
    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// Detect image MIME type (`image/jpeg`, `image/png`, `image/webp`) from magic bytes.
pub fn detect_image_mime_and_ext(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 8 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("image/png", "png"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    None
}

// ==================== Legendary JSON & Progress Parsers ====================

/// Extract JSON array or object payload from `legendary --json` stdout, safely skipping
/// leading log lines such as `[cli] INFO: Getting game list...`.
pub fn extract_json_payload(raw: &str) -> CoreResult<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Legendary 返回了空输出，请检查网络连接或重新登录 Epic 账号".into(),
        ));
    }

    // Fast path: pure JSON directly at byte 0
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        return Ok(trimmed);
    }

    // Scan line boundaries for the first line beginning with '[' or '{' that forms valid JSON
    let mut offset = 0usize;
    for line in raw.split_inclusive('\n') {
        let lt = line.trim_start();
        if lt.starts_with('[') || lt.starts_with('{') {
            let lead_ws = line.len() - lt.len();
            let candidate = raw[offset + lead_ws..].trim();
            if serde_json::from_str::<Value>(candidate).is_ok() {
                return Ok(candidate);
            }
        }
        offset += line.len();
    }

    Err(CoreError::InvalidInput(
        "Legendary 输出中未找到有效的 JSON 数据".into(),
    ))
}

/// Parse `legendary list --json` output into normalized [`CachedEpicCatalogGame`] entries,
/// excluding DLCs & Unreal Engine marketplace assets and selecting optimal cover art URLs.
pub fn parse_legendary_list_json(raw: &str) -> CoreResult<Vec<CachedEpicCatalogGame>> {
    let payload = extract_json_payload(raw)?;
    let arr: Vec<Value> = serde_json::from_str(payload)
        .map_err(|e| CoreError::InvalidInput(format!("解析 Epic 游戏库 JSON 失败：{}", e)))?;

    let mut seen: HashSet<String> = HashSet::new();
    let mut games: Vec<CachedEpicCatalogGame> = Vec::new();

    for item in arr {
        let Some(app_name_raw) = item.get("app_name").and_then(Value::as_str) else {
            continue;
        };
        let Ok(app_name) = validate_epic_app_name(app_name_raw) else {
            continue;
        };
        if !seen.insert(app_name.clone()) {
            continue;
        }

        let metadata = item.get("metadata").unwrap_or(&Value::Null);
        let is_dlc = item
            .get("is_dlc")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || metadata.get("mainGameItem").is_some();
        if is_dlc {
            continue;
        }

        // Skip non-game Unreal Engine marketplace plugins/assets if present
        if let Some(cats) = metadata.get("categories").and_then(Value::as_array) {
            let is_ue_only = !cats.is_empty()
                && cats.iter().all(|c| {
                    c.get("path")
                        .and_then(Value::as_str)
                        .map(|p| p == "engines" || p == "plugins" || p.starts_with("assets"))
                        .unwrap_or(false)
                });
            if is_ue_only {
                continue;
            }
        }

        let app_title = item
            .get("app_title")
            .and_then(Value::as_str)
            .or_else(|| metadata.get("title").and_then(Value::as_str))
            .unwrap_or(&app_name)
            .trim()
            .to_string();

        let win_asset = item
            .get("asset_infos")
            .and_then(|a| a.get("Windows").or_else(|| a.get("Win32")))
            .or_else(|| item.get("asset_info"));

        let namespace = win_asset
            .and_then(|a| a.get("namespace"))
            .and_then(Value::as_str)
            .or_else(|| metadata.get("namespace").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();

        let catalog_item_id = win_asset
            .and_then(|a| a.get("catalog_item_id"))
            .and_then(Value::as_str)
            .or_else(|| metadata.get("id").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();

        let build_version = win_asset
            .and_then(|a| a.get("build_version"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let developer = metadata
            .get("developer")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        let description = metadata
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(280)
            .collect::<String>();

        let custom_attrs = metadata.get("customAttributes");
        let cloud_save_supported = custom_attrs
            .and_then(|ca| {
                ca.get("CloudSaveFolder")
                    .or_else(|| ca.get("CloudSaveFolder_MAC"))
            })
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        let can_run_offline = custom_attrs
            .and_then(|ca| ca.get("CanRunOffline"))
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .map(|s| s.eq_ignore_ascii_case("true"))
            .unwrap_or(true);

        let (cover_tall_url, cover_wide_url, cover_logo_url) = extract_epic_key_images(metadata);

        games.push(CachedEpicCatalogGame {
            app_name,
            app_title,
            namespace,
            catalog_item_id,
            developer,
            description,
            build_version,
            can_run_offline,
            cloud_save_supported,
            is_dlc: false,
            cover_tall_url,
            cover_wide_url,
            cover_logo_url,
        });
    }

    games.sort_by(|a, b| {
        a.app_title
            .to_ascii_lowercase()
            .cmp(&b.app_title.to_ascii_lowercase())
    });
    Ok(games)
}

fn extract_epic_key_images(metadata: &Value) -> (Option<String>, Option<String>, Option<String>) {
    let Some(images) = metadata.get("keyImages").and_then(Value::as_array) else {
        return (None, None, None);
    };

    let find_first = |priorities: &[&str]| -> Option<String> {
        for &target_type in priorities {
            for img in images {
                let kind = img.get("type").and_then(Value::as_str).unwrap_or("");
                if kind.eq_ignore_ascii_case(target_type) {
                    if let Some(url) = img.get("url").and_then(Value::as_str) {
                        if let Ok(valid) = validate_epic_cdn_url(url) {
                            return Some(valid);
                        }
                    }
                }
            }
        }
        None
    };

    let find_any_non_logo = || -> Option<String> {
        for img in images {
            let kind = img
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if kind.contains("logo") || kind.contains("esrb") || kind.contains("rating") {
                continue;
            }
            if let Some(url) = img.get("url").and_then(Value::as_str) {
                if let Ok(valid) = validate_epic_cdn_url(url) {
                    return Some(valid);
                }
            }
        }
        None
    };

    let tall = find_first(&[
        "DieselGameBoxTall",
        "OfferImageTall",
        "OfferImage_Portrait",
        "DieselStoreFrontTall",
        "Thumbnail",
        "CodeRedemption_340x440",
        "DieselGameBox",
        "OfferImageWide",
        "OfferImage_Wide",
        "DieselStoreFrontWide",
        "FeaturedMedia",
    ])
    .or_else(find_any_non_logo);
    let wide = find_first(&[
        "DieselGameBox",
        "OfferImageWide",
        "OfferImage_Wide",
        "DieselStoreFrontWide",
        "FeaturedMedia",
        "DieselGameBoxTall",
        "OfferImageTall",
        "Thumbnail",
    ])
    .or_else(find_any_non_logo);
    let logo = find_first(&["DieselGameBoxLogo", "ProductLogo"]);

    (tall, wide, logo)
}

/// Parse Legendary's `<config>/installed.json` map into app_name -> [`LegendaryInstalledRecord`].
pub fn parse_legendary_installed_json(
    raw: &str,
) -> CoreResult<HashMap<String, LegendaryInstalledRecord>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(HashMap::new());
    }
    let val: Value = serde_json::from_str(trimmed)
        .map_err(|e| CoreError::InvalidInput(format!("解析 Epic installed.json 失败：{}", e)))?;

    let mut out = HashMap::new();
    if let Some(obj) = val.as_object() {
        for (key, entry) in obj {
            let app_name = entry
                .get("app_name")
                .and_then(Value::as_str)
                .unwrap_or(key.as_str());
            let Ok(valid_name) = validate_epic_app_name(app_name) else {
                continue;
            };
            let is_dlc = entry
                .get("is_dlc")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_dlc {
                continue;
            }
            let install_path = entry
                .get("install_path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let executable = entry
                .get("executable")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&valid_name)
                .trim()
                .to_string();
            let version = entry
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let install_size = entry
                .get("install_size")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let can_run_offline = entry
                .get("can_run_offline")
                .and_then(Value::as_bool)
                .unwrap_or(true);

            out.insert(
                valid_name.clone(),
                LegendaryInstalledRecord {
                    app_name: valid_name,
                    title,
                    install_path,
                    executable,
                    version,
                    install_size,
                    can_run_offline,
                    is_dlc: false,
                },
            );
        }
    }
    Ok(out)
}

/// Read `<config>/user.json` safely to extract non-sensitive `(display_name, account_id)`.
/// NEVER returns or logs `access_token` or `refresh_token`.
/// Tolerates Epic accounts whose `displayName` is missing/null as long as `account_id` or `access_token` exists.
pub fn read_legendary_user_identity(config_dir: &Path) -> Option<(String, Option<String>)> {
    let user_path = config_dir.join("user.json");
    if !user_path.is_file() {
        return None;
    }
    if ensure_not_symlink(&user_path).is_err() {
        return None;
    }
    let bytes = std::fs::read(&user_path).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    let account_id = val
        .get("account_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let has_token = val
        .get("access_token")
        .or_else(|| val.get("refresh_token"))
        .and_then(Value::as_str)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let display = val
        .get("displayName")
        .or_else(|| val.get("display_name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    match (display, account_id) {
        (Some(d), aid) => Some((d, aid)),
        (None, Some(aid)) => {
            let short: String = aid.chars().take(8).collect();
            Some((format!("Epic 用户 ({})", short), Some(aid)))
        }
        (None, None) if has_token => Some(("Epic 玩家".into(), None)),
        _ => None,
    }
}

/// Resolve an Epic game's executable safely inside `install_path`, normalizing Windows `\`
/// separators and preventing path traversal outside `install_path`.
pub fn resolve_installed_epic_executable(install_path: &str, executable_rel: &str) -> Option<PathBuf> {
    let base = Path::new(install_path.trim());
    if !base.is_absolute() || install_path.trim().is_empty() {
        return None;
    }
    let norm_rel = executable_rel
        .trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string();
    if norm_rel.is_empty() {
        return None;
    }
    let rel_path = Path::new(&norm_rel);
    for comp in rel_path.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return None;
        }
    }
    let joined = base.join(rel_path);
    if joined.is_file() {
        return Some(joined);
    }

    // Fallback: case-insensitive segment resolution for Windows titles on case-sensitive ext4
    let mut cur = base.to_path_buf();
    for comp in rel_path.components() {
        if let Component::Normal(seg) = comp {
            let direct = cur.join(seg);
            if direct.exists() {
                cur = direct;
                continue;
            }
            let target_lower = seg.to_string_lossy().to_ascii_lowercase();
            let mut matched = None;
            if let Ok(rd) = std::fs::read_dir(&cur) {
                for entry in rd.flatten() {
                    if entry.file_name().to_string_lossy().to_ascii_lowercase() == target_lower {
                        matched = Some(entry.path());
                        break;
                    }
                }
            }
            cur = matched.unwrap_or(direct);
        }
    }
    Some(cur)
}

/// Parsed update emitted from a single line of Legendary's `DLManager` / CLI output.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedLegendaryProgress {
    pub percent: Option<f64>,
    pub current_item: Option<u64>,
    pub total_items: Option<u64>,
    pub running_for: Option<String>,
    pub eta: Option<String>,
    pub downloaded_mib: Option<f64>,
    pub written_mib: Option<f64>,
    pub download_speed: Option<String>,
    pub download_size_bytes: Option<u64>,
    pub install_size_bytes: Option<u64>,
    pub stage_hint: Option<String>,
}

/// Parse a single line from Legendary `install` / `verify` / `update` output.
pub fn parse_legendary_progress_line(line: &str) -> ParsedLegendaryProgress {
    let mut out = ParsedLegendaryProgress::default();
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return out;
    }

    // 1. Standard DLManager progress line:
    //    `[DLManager] INFO: = Progress: 87.77% (868/989), Running for 00:01:29, ETA: 00:00:12`
    if let Some(idx) = trimmed.find("Progress:") {
        let rest = trimmed[idx + "Progress:".len()..].trim();
        if let Some(pct_idx) = rest.find('%') {
            let num_token = rest[..pct_idx]
                .split_whitespace()
                .last()
                .unwrap_or("")
                .trim();
            if let Ok(pct) = num_token.parse::<f64>() {
                if (0.0..=100.0).contains(&pct) {
                    out.percent = Some(pct);
                    out.stage_hint = Some("downloading".into());
                }
            }
        }
        if let (Some(lp), Some(rp)) = (rest.find('('), rest.find(')')) {
            if rp > lp + 1 {
                let pair = &rest[lp + 1..rp];
                if let Some((a, b)) = pair.split_once('/') {
                    if let (Ok(cur), Ok(tot)) = (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
                        out.current_item = Some(cur);
                        out.total_items = Some(tot);
                    }
                }
            }
        }
        if let Some(rf_idx) = rest.find("Running for ") {
            let after = &rest[rf_idx + "Running for ".len()..];
            let token = after
                .split([',', ' '])
                .next()
                .unwrap_or("")
                .trim();
            if !token.is_empty() {
                out.running_for = Some(token.to_string());
            }
        }
        if let Some(eta_idx) = rest.find("ETA:") {
            let after = rest[eta_idx + "ETA:".len()..].trim();
            let token = after.split([',', ' ']).next().unwrap_or("").trim();
            if !token.is_empty() {
                out.eta = Some(token.to_string());
            }
        }
    }

    // 2. Downloaded / Written totals:
    //    `[DLManager] INFO: - Downloaded: 1234.56 MiB, Written: 2345.67 MiB`
    if let Some(dl_idx) = trimmed.find("Downloaded:") {
        let after = trimmed[dl_idx + "Downloaded:".len()..].trim();
        if let Some(mib) = parse_size_token_to_mib(after) {
            out.downloaded_mib = Some(mib);
        }
    }
    if let Some(wr_idx) = trimmed.find("Written:") {
        let after = trimmed[wr_idx + "Written:".len()..].trim();
        if let Some(mib) = parse_size_token_to_mib(after) {
            out.written_mib = Some(mib);
        }
    }

    // 3. Speed line:
    //    `[DLManager] INFO: + Download - 45.20 MiB/s (raw) / 51.30 MiB/s (decompressed)`
    if let Some(sp_idx) = trimmed.find("+ Download -") {
        let after = trimmed[sp_idx + "+ Download -".len()..].trim();
        let speed_part = after.split('(').next().unwrap_or(after).trim();
        if !speed_part.is_empty() {
            out.download_speed = Some(speed_part.to_string());
        }
    }

    // 4. Dry-run / pre-install size summary:
    //    `[cli] INFO: Download size: 12.34 GiB, Install size: 24.56 GiB`
    //    or `Download size: 512.00 MiB`
    if let Some(ds_idx) = trimmed.find("Download size:") {
        let after = trimmed[ds_idx + "Download size:".len()..].trim();
        if let Some(bytes) = parse_size_token_to_bytes(after) {
            out.download_size_bytes = Some(bytes);
        }
    }
    if let Some(is_idx) = trimmed.find("Install size:") {
        let after = trimmed[is_idx + "Install size:".len()..].trim();
        if let Some(bytes) = parse_size_token_to_bytes(after) {
            out.install_size_bytes = Some(bytes);
        }
    }

    // 5. Verification lines
    if trimmed.contains("Verifying") || trimmed.contains("Verification") {
        out.stage_hint = Some("verifying".into());
    }

    out
}

fn parse_size_token_to_mib(s: &str) -> Option<f64> {
    let mut parts = s.split_whitespace();
    let num: f64 = parts.next()?.trim_end_matches(',').parse().ok()?;
    let unit = parts.next()?.trim_end_matches(',').to_ascii_lowercase();
    match unit.as_str() {
        "gib" | "gb" => Some(num * 1024.0),
        "mib" | "mb" => Some(num),
        "kib" | "kb" => Some(num / 1024.0),
        "b" | "bytes" => Some(num / (1024.0 * 1024.0)),
        _ => None,
    }
}

fn parse_size_token_to_bytes(s: &str) -> Option<u64> {
    let mut parts = s.split_whitespace();
    let num: f64 = parts.next()?.trim_end_matches(',').parse().ok()?;
    let unit = parts.next()?.trim_end_matches(',').to_ascii_lowercase();
    if !num.is_finite() || num < 0.0 {
        return None;
    }
    let mult: f64 = match unit.as_str() {
        "tib" | "tb" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "gib" | "gb" => 1024.0 * 1024.0 * 1024.0,
        "mib" | "mb" => 1024.0 * 1024.0,
        "kib" | "kb" => 1024.0,
        "b" | "bytes" => 1.0,
        _ => return None,
    };
    Some((num * mult).round() as u64)
}

// ==================== Proton Selection & Steam Launch Options ====================

/// Select the best installed Proton tool for Epic Windows games.
///
/// Preference order:
/// 1. `proton_experimental` (Valve rolling Proton — broadest Epic / Unreal / EOS compatibility)
/// 2. `GE-Proton*` (custom GloriousEggroll Proton — great video codec & launcher support)
/// 3. `proton_10` -> `proton_9` -> `proton_hotfix` -> `DW-Proton` -> any other installed Proton
pub fn recommend_epic_proton_tool(proton_tools: &[ProtonToolOption]) -> String {
    let installed: Vec<&ProtonToolOption> = proton_tools.iter().filter(|t| t.installed).collect();
    if installed.is_empty() {
        return "proton_experimental".into();
    }
    if let Some(t) = installed.iter().find(|t| t.tool_id == "proton_experimental") {
        return t.tool_id.clone();
    }
    if let Some(t) = installed
        .iter()
        .find(|t| t.tool_id.to_ascii_lowercase().contains("ge-proton"))
    {
        return t.tool_id.clone();
    }
    for pref in ["proton_10", "proton_9", "proton_hotfix"] {
        if let Some(t) = installed.iter().find(|t| t.tool_id == pref) {
            return t.tool_id.clone();
        }
    }
    if let Some(t) = installed.iter().find(|t| is_dwproton_tool_id(&t.tool_id)) {
        return t.tool_id.clone();
    }
    installed[0].tool_id.clone()
}

/// Build Steam `LaunchOptions` invoking `launch-epic-game.sh` around `%command%`,
/// conditionally injecting `STEAM_COMPAT_MOUNTS=...` only when active removable mounts exist
/// AND the game lives on removable storage (prevents `bwrap` dead-mount crashes!).
pub fn build_epic_steam_launch_options(
    wrapper_path: &Path,
    app_name: &str,
    game_install_path: &Path,
    removable_mounts: &[PathBuf],
) -> CoreResult<String> {
    let valid_app = validate_epic_app_name(app_name)?;
    let wrapper_str = wrapper_path.to_string_lossy();
    if wrapper_str.contains('"')
        || wrapper_str.contains('\0')
        || wrapper_str.contains('\n')
        || wrapper_str.contains('\r')
    {
        return Err(CoreError::SecurityViolation(
            "Epic 启动脚本路径包含非法字符".into(),
        ));
    }

    let base_cmd = format!("\"{}\" \"{}\" -- %command%", wrapper_str, valid_app);
    let game_on_removable = removable_mounts.iter().any(|m| {
        let ms = m.to_string_lossy();
        let norm = ms.trim_end_matches('/');
        let gs = game_install_path.to_string_lossy();
        !norm.is_empty() && (gs == norm || gs.starts_with(&format!("{}/", norm)))
    });

    build_proton_launch_options_with_mounts(Some(&base_cmd), game_on_removable, removable_mounts)
}

// ==================== Config Persistence & Local Inspection ====================

pub fn load_epic_config(db: &Database) -> EpicPersistedConfig {
    db.get_kv::<EpicPersistedConfig>(EPIC_CONFIG_KV_KEY)
        .unwrap_or_default()
}

pub fn save_epic_config(db: &Database, cfg: &EpicPersistedConfig) -> CoreResult<()> {
    db.set_kv(EPIC_CONFIG_KV_KEY, cfg)
}

/// Ensure `launch-epic-game.sh` exists, matches our hardened template, and is `0o755` on Unix.
pub fn ensure_epic_wrapper_script(data_dir: &Path) -> CoreResult<PathBuf> {
    let dir = epic_runtime_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    let wrapper = epic_wrapper_path(data_dir);
    if wrapper.exists() {
        ensure_not_symlink(&wrapper)?;
    }
    let needs_write = std::fs::read_to_string(&wrapper)
        .map(|s| s != EPIC_WRAPPER_SCRIPT)
        .unwrap_or(true);
    if needs_write {
        let tmp = dir.join(format!(".{}.{}.tmp", EPIC_WRAPPER_FILENAME, uuid::Uuid::new_v4().simple()));
        std::fs::write(&tmp, EPIC_WRAPPER_SCRIPT.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&tmp, &wrapper)?;
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perm = std::fs::metadata(&wrapper)?.permissions().mode();
            if perm & 0o111 == 0 {
                std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))?;
            }
        }
    }
    Ok(wrapper)
}

fn ensure_private_config_dir(config_dir: &Path) -> CoreResult<()> {
    std::fs::create_dir_all(config_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(config_dir, std::fs::Permissions::from_mode(0o700));
        let user_json = config_dir.join("user.json");
        if user_json.is_file() && ensure_not_symlink(&user_json).is_ok() {
            let _ = std::fs::set_permissions(&user_json, std::fs::Permissions::from_mode(0o600));
        }
    }
    Ok(())
}

fn detect_system_legendary_binary() -> Option<String> {
    for candidate in [
        "/usr/bin/legendary",
        "/usr/local/bin/legendary",
        "/opt/Heroic/resources/app.asar.unpacked/build/bin/x64/linux/legendary",
    ] {
        let p = Path::new(candidate);
        if p.is_file() {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Detect existing Heroic or standalone Legendary `user.json` session for 1-click import.
fn detect_importable_heroic_session(home_dir: &Path) -> Option<(PathBuf, String)> {
    let candidates = [
        (
            home_dir.join(".var/app/com.heroicgameslauncher.hgl/config/heroic/legendaryConfig/legendary"),
            "Heroic Games Launcher (Flatpak)",
        ),
        (
            home_dir.join(".config/heroic/legendaryConfig/legendary"),
            "Heroic Games Launcher",
        ),
        (home_dir.join(".config/legendary"), "系统 Legendary 配置"),
    ];
    for (dir, label) in candidates {
        if read_legendary_user_identity(&dir).is_some() {
            return Some((dir, label.to_string()));
        }
    }
    None
}

/// Validate a Legendary Linux executable (either standalone ELF64 x86_64 binary OR Heroic's
/// self-contained Python 3 ZipApp `#!/usr/bin/env python3\nPK\x03\x04...`), rejecting symlinks,
/// HTML error pages, Windows PE files, and out-of-range sizes.
pub fn validate_legendary_executable_file(
    path: &Path,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<u64> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝校验符号链接或非普通文件：{}",
            path.display()
        )));
    }
    let size = meta.len();
    if size < min_bytes || size > max_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "Legendary 可执行文件体积异常（{} 字节，允许范围 {}..={} 字节）",
            size, min_bytes, max_bytes
        )));
    }

    let mut f = std::fs::File::open(path)?;
    let mut head = [0u8; 64];
    let n = std::io::Read::read(&mut f, &mut head)?;
    if n < 24 {
        return Err(CoreError::SecurityViolation(
            "Legendary 文件头部截断，无法验证可执行格式".into(),
        ));
    }

    // Format A: Native ELF64 little-endian x86_64 binary
    if head[0..4] == [0x7F, b'E', b'L', b'F'] {
        return validate_elf64_x86_64_file(path, min_bytes, max_bytes);
    }

    // Format B: Heroic/Legendary official Linux Python 3 ZipApp (`#!/usr/bin/env python3\nPK\x03\x04...`)
    if head.starts_with(b"#!") {
        if let Some(nl_pos) = head[..n].iter().position(|&b| b == b'\n') {
            let shebang = String::from_utf8_lossy(&head[..nl_pos]);
            let is_python3 = shebang.contains("python3");
            let after_nl = &head[nl_pos + 1..n];
            let has_zip_magic = after_nl.len() >= 4
                && after_nl[0..4] == [b'P', b'K', 0x03, 0x04];
            if is_python3 && has_zip_magic {
                // Also verify ZIP EOCD signature exists in tail of file (prevents truncated downloads)
                use std::io::Seek;
                let tail_len = size.min(65_557) as usize;
                f.seek(std::io::SeekFrom::End(-(tail_len as i64)))?;
                let mut tail = vec![0u8; tail_len];
                std::io::Read::read_exact(&mut f, &mut tail)?;
                let has_eocd = tail.windows(4).any(|w| w == [b'P', b'K', 0x05, 0x06]);
                if has_eocd {
                    return Ok(size);
                }
                return Err(CoreError::SecurityViolation(
                    "Legendary ZipApp 压缩尾校验失败（下载可能已截断）".into(),
                ));
            }
        }
    }

    Err(CoreError::SecurityViolation(
        "下载文件既不是有效的 ELF64 x86_64 可执行文件，也不是有效的 Legendary Python3 ZipApp".into(),
    ))
}

fn inspect_runtime_health(data_dir: &Path) -> (String, Option<String>, bool, Option<EpicRuntimeMeta>, u64) {
    let bin = epic_legendary_bin_path(data_dir);
    let wrapper = epic_wrapper_path(data_dir);
    let meta = std::fs::read_to_string(epic_runtime_meta_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str::<EpicRuntimeMeta>(&s).ok());

    if !bin.exists() {
        return ("not_installed".into(), None, false, meta, 0);
    }

    let size_bytes = match validate_legendary_executable_file(
        &bin,
        MIN_LEGENDARY_BINARY_BYTES,
        MAX_LEGENDARY_BINARY_BYTES,
    ) {
        Ok(sz) => sz,
        Err(err) => {
            return (
                "corrupted".into(),
                Some(format!("Legendary 二进制校验异常：{}", err)),
                false,
                meta,
                0,
            );
        }
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(&bin) {
            if m.permissions().mode() & 0o111 == 0 {
                return (
                    "missing_exec_perm".into(),
                    Some("Legendary 运行时缺少可执行权限 (chmod +x)，点击一键修复即可".into()),
                    true,
                    meta,
                    size_bytes,
                );
            }
        }
    }

    if !wrapper.is_file() {
        return (
            "missing_wrapper".into(),
            Some("缺少 Steam 游戏模式启动包装脚本 launch-epic-game.sh，点击一键修复即可".into()),
            true,
            meta,
            size_bytes,
        );
    }

    if ensure_not_symlink(&wrapper).is_err()
        || std::fs::read_to_string(&wrapper)
            .map(|s| s != EPIC_WRAPPER_SCRIPT)
            .unwrap_or(true)
    {
        return (
            "missing_wrapper".into(),
            Some("Steam 启动脚本版本较旧或需更新，点击「一键修复引擎」即可升级（含断网超时保护与环境隔离）".into()),
            true,
            meta,
            size_bytes,
        );
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(&wrapper) {
            if m.permissions().mode() & 0o111 == 0 {
                return (
                    "missing_exec_perm".into(),
                    Some("Steam 启动脚本缺少可执行权限，点击一键修复即可".into()),
                    true,
                    meta,
                    size_bytes,
                );
            }
        }
    }

    ("ready".into(), None, true, meta, size_bytes)
}

fn load_library_cache(data_dir: &Path) -> Option<EpicLibraryCacheFile> {
    let path = epic_library_cache_path(data_dir);
    if !path.is_file() || ensure_not_symlink(&path).is_err() {
        return None;
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<EpicLibraryCacheFile>(&s).ok())
}

#[cfg(target_os = "linux")]
fn save_library_cache(data_dir: &Path, cache: &EpicLibraryCacheFile) -> CoreResult<()> {
    let dir = epic_data_root(data_dir);
    std::fs::create_dir_all(&dir)?;
    let path = epic_library_cache_path(data_dir);
    let bytes = serde_json::to_vec_pretty(cache)?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        EPIC_LIBRARY_CACHE_FILENAME,
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

fn load_installed_map(config_dir: &Path) -> HashMap<String, LegendaryInstalledRecord> {
    let path = config_dir.join("installed.json");
    if !path.is_file() || ensure_not_symlink(&path).is_err() {
        return HashMap::new();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| parse_legendary_installed_json(&s).ok())
        .unwrap_or_default()
}

fn load_key_images_from_legendary_meta_file(
    config_dir: &Path,
    app_name: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let path = config_dir.join("metadata").join(format!("{}.json", app_name));
    if !path.is_file() || ensure_not_symlink(&path).is_err() {
        return (None, None, None);
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return (None, None, None);
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return (None, None, None);
    };
    let metadata = val.get("metadata").unwrap_or(&val);
    extract_epic_key_images(metadata)
}

fn find_local_cover_file(covers_dir: &Path, app_name: &str, suffix: &str) -> Option<PathBuf> {
    let stem = safe_epic_file_stem(app_name);
    for ext in ["jpg", "png", "webp"] {
        let p = covers_dir.join(format!("{}_{}.{}", stem, suffix, ext));
        if p.is_file() && ensure_not_symlink(&p).is_ok() {
            return Some(p);
        }
    }
    None
}

/// Find ONLY Steam-Grid-compatible (`.jpg` / `.png`) cached cover files, ignoring legacy `.webp` files
/// that Steam Gaming Mode (`userdata/<uid>/config/grid/`) cannot render.
pub fn find_local_steam_cover_file(covers_dir: &Path, app_name: &str, suffix: &str) -> Option<PathBuf> {
    let stem = safe_epic_file_stem(app_name);
    for ext in ["jpg", "png"] {
        let p = covers_dir.join(format!("{}_{}.{}", stem, suffix, ext));
        if p.is_file() && ensure_not_symlink(&p).is_ok() {
            return Some(p);
        }
    }
    None
}

// ==================== Overview & Inspection ====================

pub fn inspect_epic_hub(db: &Database, requested_account_id: Option<&str>) -> EpicHubOverview {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let removable = discover_removable_media_dirs();
    let steam_libs = discover_steam_libraries(&home);
    let steam_running = is_steam_running(&home);
    inspect_epic_hub_with_roots(
        db,
        &home,
        &data_dir,
        &removable,
        &steam_libs,
        steam_running,
        requested_account_id,
    )
}

pub fn inspect_epic_hub_with_roots(
    db: &Database,
    home_dir: &Path,
    data_dir: &Path,
    removable_dirs: &[PathBuf],
    steam_libraries: &[PathBuf],
    steam_running: bool,
    requested_account_id: Option<&str>,
) -> EpicHubOverview {
    let cfg = load_epic_config(db);
    let (runtime_health, runtime_health_detail, runtime_installed, runtime_meta, runtime_size_bytes) =
        inspect_runtime_health(data_dir);
    let runtime_path = epic_legendary_bin_path(data_dir).to_string_lossy().into_owned();
    let wrapper_path = epic_wrapper_path(data_dir).to_string_lossy().into_owned();
    let system_legendary_path = detect_system_legendary_binary();

    let config_dir = epic_legendary_config_dir(data_dir);
    let identity = read_legendary_user_identity(&config_dir);
    let importable = if identity.is_none() {
        detect_importable_heroic_session(home_dir)
    } else {
        None
    };

    let account = EpicAccountStatus {
        logged_in: identity.is_some(),
        display_name: identity.as_ref().map(|(d, _)| d.clone()),
        account_id: identity.and_then(|(_, id)| id),
        has_heroic_importable_session: importable.is_some(),
        heroic_session_source: importable.map(|(_, label)| label),
    };

    let default_dir = default_epic_games_dir(home_dir);
    let active_install_dir = cfg
        .install_base_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_dir.clone());
    let active_install_str = active_install_dir.to_string_lossy().into_owned();

    // Build storage volume options (SSD + microSD/USB + optional custom dir)
    let virtual_drives = build_virtual_drives(home_dir, removable_dirs);
    let mut storage_options: Vec<EpicStorageOption> = virtual_drives
        .into_iter()
        .map(|d| {
            let mount = PathBuf::from(&d.path);
            let target_dir = mount.join("Games").join("Epic");
            let target_str = target_dir.to_string_lossy().into_owned();
            let active = target_str.trim_end_matches('/') == active_install_str.trim_end_matches('/');
            EpicStorageOption {
                id: format!("drive-{}", d.letter.to_ascii_lowercase()),
                label: if d.is_removable {
                    format!("{} ({})", d.label, d.letter)
                } else {
                    format!("内置 SSD · {}", d.label)
                },
                mount_path: d.path,
                install_base_dir: target_str,
                kind: d.kind,
                is_removable: d.is_removable,
                free_bytes: d.available_bytes,
                total_bytes: d.total_bytes,
                active,
            }
        })
        .collect();

    if !storage_options.iter().any(|o| o.active) {
        let free_bytes = query_dir_free_bytes(&active_install_dir);
        storage_options.push(EpicStorageOption {
            id: "custom".into(),
            label: "自定义目录".into(),
            mount_path: active_install_str.clone(),
            install_base_dir: active_install_str.clone(),
            kind: "custom".into(),
            is_removable: false,
            free_bytes,
            total_bytes: 0,
            active: true,
        });
    }

    // Steam accounts & Proton tools
    let steam_root = find_primary_steam_root(home_dir);
    let steam_accounts = steam_root
        .as_deref()
        .map(discover_steam_accounts)
        .unwrap_or_default();
    let active_account = requested_account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|req| steam_accounts.iter().find(|a| a.account_id == req))
        .or_else(|| {
            cfg.managed_steam_account_id
                .as_deref()
                .and_then(|id| steam_accounts.iter().find(|a| a.account_id == id))
        })
        .or_else(|| steam_accounts.iter().find(|a| a.most_recent))
        .or_else(|| steam_accounts.first());
    let active_steam_account_id = active_account.map(|a| a.account_id.clone());

    let proton_tools = discover_proton_tools(home_dir, steam_root.as_deref(), steam_libraries);
    let recommended_proton_tool = recommend_epic_proton_tool(&proton_tools);
    let preferred_proton_tool = cfg
        .preferred_proton_tool
        .as_deref()
        .filter(|tid| proton_tools.iter().any(|p| p.tool_id == *tid && p.installed))
        .map(ToString::to_string)
        .unwrap_or_else(|| recommended_proton_tool.clone());

    let compat_map = steam_root
        .as_deref()
        .map(|r| read_compat_tool_mapping_file(&r.join("config/config.vdf")))
        .unwrap_or_default();
    let shortcuts = active_account
        .and_then(|a| read_shortcuts_file(Path::new(&a.shortcuts_vdf_path)).ok())
        .unwrap_or_default();
    let grid_dir = active_account
        .and_then(|a| steam_grid_dir_for_shortcuts(Path::new(&a.shortcuts_vdf_path)));

    // Merge cached Epic library + installed.json + Steam shortcuts + zh-CN mainstream titles
    let cache = load_library_cache(data_dir);
    let zh_cache = load_zh_titles_cache(data_dir);
    let installed_map = load_installed_map(&config_dir);
    let covers_dir = epic_covers_dir(data_dir);

    let mut catalog_by_name: BTreeMap<String, CachedEpicCatalogGame> = BTreeMap::new();
    if let Some(ref c) = cache {
        for g in &c.games {
            catalog_by_name.insert(g.app_name.clone(), g.clone());
        }
    }
    // Ensure installed games appear even if library cache hasn't been refreshed yet
    for (app_name, rec) in &installed_map {
        catalog_by_name
            .entry(app_name.clone())
            .or_insert_with(|| CachedEpicCatalogGame {
                app_name: app_name.clone(),
                app_title: rec.title.clone(),
                build_version: rec.version.clone(),
                can_run_offline: rec.can_run_offline,
                ..Default::default()
            });
    }

    let mut games: Vec<EpicGameEntry> = Vec::with_capacity(catalog_by_name.len());
    for (app_name, cat) in catalog_by_name {
        let inst = installed_map.get(&app_name);
        let installed = inst.is_some();
        let install_path = inst.map(|i| i.install_path.clone()).filter(|s| !s.is_empty());
        let executable_rel = inst.map(|i| i.executable.clone()).filter(|s| !s.is_empty());
        let resolved_exe = match (install_path.as_deref(), executable_rel.as_deref()) {
            (Some(ip), Some(rel)) => resolve_installed_epic_executable(ip, rel),
            _ => None,
        };
        let executable_exists = resolved_exe.as_ref().map(|p| p.is_file()).unwrap_or(false);
        let executable_abs = resolved_exe.map(|p| p.to_string_lossy().into_owned());
        let installed_version = inst.map(|i| i.version.clone()).filter(|s| !s.is_empty());
        let update_available = match (installed_version.as_deref(), cat.build_version.trim()) {
            (Some(iv), bv) if !bv.is_empty() && iv != bv => true,
            _ => false,
        };

        // Match Steam shortcut either by persisted record appid_u32 (scoped to active account)
        // OR by wrapper launch option / exe match
        let tracked_rec = cfg.steam_shortcuts.get(&app_name).filter(|r| {
            active_steam_account_id
                .as_deref()
                .map(|aid| r.account_id == aid)
                .unwrap_or(true)
        });
        let needle_launch = format!("\"{}\" -- %command%", app_name);
        let matched_sc = tracked_rec
            .and_then(|r| shortcuts.iter().find(|s| s.appid_u32 == r.appid_u32))
            .or_else(|| {
                shortcuts.iter().find(|s| {
                    s.launch_options.contains(&needle_launch)
                        || (executable_abs.is_some()
                            && Some(s.exe_unquoted.as_str()) == executable_abs.as_deref())
                })
            });

        let in_steam = matched_sc.is_some();
        let steam_appid_u32 = matched_sc.map(|s| s.appid_u32);
        let steam_rungameid = matched_sc.map(|s| s.rungameid);
        let steam_uri = steam_rungameid.map(|id| format!("steam://rungameid/{}", id));
        let steam_proton_tool = steam_appid_u32
            .and_then(|aid| compat_map.get(&aid))
            .map(|c| c.name.clone())
            .filter(|n| !n.trim().is_empty());
        let steam_artwork_synced = match (steam_appid_u32, grid_dir.as_deref()) {
            (Some(aid), Some(gd)) => has_steam_grid_portrait(gd, aid),
            _ => false,
        };

        let mut steam_issues = Vec::new();
        if let Some(sc) = matched_sc {
            if !Path::new(&sc.exe_unquoted).is_file() {
                steam_issues.push("游戏可执行文件不存在（可能已移动或外置 TF 卡未挂载）".into());
            }
            if !sc.launch_options.contains(&needle_launch) {
                steam_issues.push("Steam 启动参数缺少 Epic 认证包装脚本，点击一键修复即可补全".into());
            }
            if steam_proton_tool.is_none() {
                steam_issues.push("未绑定 Proton 兼容层".into());
            } else if let Some(ref pt) = steam_proton_tool {
                if !proton_tools.iter().any(|p| p.tool_id == *pt && p.installed) {
                    steam_issues.push(format!("绑定的 Proton ({}) 当前未安装", pt));
                }
            }
            if runtime_health != "ready" {
                steam_issues.push("Legendary 引擎或启动脚本状态异常".into());
            }
        }
        let steam_shortcut_healthy = in_steam && steam_issues.is_empty();
        let has_local_cover = find_local_cover_file(&covers_dir, &app_name, "tall").is_some()
            || find_local_cover_file(&covers_dir, &app_name, "wide").is_some();
        let zh_title = resolve_cached_or_curated_zh_title(&cat.app_title, &zh_cache);
        let (cover_tall_url, cover_wide_url, cover_logo_url) = if cat.cover_tall_url.is_none()
            || cat.cover_wide_url.is_none()
        {
            let (mt, mw, ml) = load_key_images_from_legendary_meta_file(&config_dir, &app_name);
            (
                cat.cover_tall_url.or(mt),
                cat.cover_wide_url.or(mw),
                cat.cover_logo_url.or(ml),
            )
        } else {
            (cat.cover_tall_url, cat.cover_wide_url, cat.cover_logo_url)
        };

        games.push(EpicGameEntry {
            app_name,
            app_title: cat.app_title,
            zh_title,
            namespace: cat.namespace,
            catalog_item_id: cat.catalog_item_id,
            developer: cat.developer,
            description: cat.description,
            build_version: cat.build_version,
            installed_version,
            update_available,
            installed,
            install_path,
            install_size_bytes: inst.map(|i| i.install_size).unwrap_or(0),
            executable_rel,
            executable_abs,
            executable_exists,
            can_run_offline: inst.map(|i| i.can_run_offline).unwrap_or(cat.can_run_offline),
            cloud_save_supported: cat.cloud_save_supported,
            cover_tall_url,
            cover_wide_url,
            cover_logo_url,
            has_local_cover,
            in_steam,
            steam_appid_u32,
            steam_rungameid,
            steam_uri,
            steam_proton_tool,
            steam_artwork_synced,
            steam_shortcut_healthy,
            steam_issues,
        });
    }

    // Sort: Installed first, then In-Steam, then alphabetical title
    games.sort_by(|a, b| {
        b.installed
            .cmp(&a.installed)
            .then_with(|| b.in_steam.cmp(&a.in_steam))
            .then_with(|| {
                a.app_title
                    .to_ascii_lowercase()
                    .cmp(&b.app_title.to_ascii_lowercase())
            })
    });

    let installed_count = games.iter().filter(|g| g.installed).count();
    let in_steam_count = games.iter().filter(|g| g.in_steam).count();
    let library_total_count = games.len();

    EpicHubOverview {
        checked_at: Utc::now().to_rfc3339(),
        runtime_health,
        runtime_health_detail,
        runtime_installed,
        runtime_version: runtime_meta.as_ref().map(|m| m.version.clone()),
        runtime_source: runtime_meta.as_ref().map(|m| m.source.clone()),
        runtime_path,
        wrapper_path,
        runtime_size_bytes,
        system_legendary_path,
        account,
        epic_login_url: EPIC_OFFICIAL_LOGIN_URL.into(),
        epic_login_qr_svg: render_epic_login_qr_svg(EPIC_OFFICIAL_LOGIN_URL),
        install_base_dir: active_install_str,
        storage_options,
        auto_add_to_steam: cfg.auto_add_to_steam,
        preferred_proton_tool,
        steam_root: steam_root.map(|p| p.to_string_lossy().into_owned()),
        steam_running,
        steam_accounts,
        active_steam_account_id,
        proton_tools,
        recommended_proton_tool,
        library_cached_at: cache.map(|c| c.refreshed_at),
        library_total_count,
        installed_count,
        in_steam_count,
        games,
    }
}

#[cfg(target_os = "linux")]
fn query_dir_free_bytes(dir: &Path) -> u64 {
    use std::ffi::CString;
    let mut probe = dir.to_path_buf();
    while !probe.exists() {
        if let Some(parent) = probe.parent() {
            probe = parent.to_path_buf();
        } else {
            break;
        }
    }
    let Ok(cpath) = CString::new(probe.to_string_lossy().as_bytes()) else {
        return 0;
    };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut st) };
    if rc == 0 {
        (st.f_bavail as u64).saturating_mul(st.f_frsize as u64)
    } else {
        0
    }
}

#[cfg(not(target_os = "linux"))]
fn query_dir_free_bytes(_dir: &Path) -> u64 {
    0
}

// ==================== Runtime Installation & Repair (Dual-Source CN Mirror + Upstream Fallback) ====================

#[cfg(target_os = "linux")]
fn resolve_redirect_hop(
    current_url: &str,
    location: &str,
    url_validator: fn(&str) -> CoreResult<String>,
) -> CoreResult<String> {
    let loc = location.trim();
    if loc.starts_with("https://") {
        return url_validator(loc);
    }
    if loc.starts_with('/') {
        let after_scheme = current_url
            .strip_prefix("https://")
            .ok_or_else(|| CoreError::SecurityViolation("无效的重定向来源链接".into()))?;
        let host = after_scheme.split('/').next().unwrap_or("");
        let resolved = format!("https://{}{}", host, loc);
        return url_validator(&resolved);
    }
    Err(CoreError::SecurityViolation(format!(
        "拒绝不安全的重定向目标：'{}'",
        loc
    )))
}

#[cfg(target_os = "linux")]
fn curl_fetch_text_allowlisted(
    initial_url: &str,
    max_bytes: &str,
    timeout_secs: u64,
    url_validator: fn(&str) -> CoreResult<String>,
) -> CoreResult<String> {
    let mut current = url_validator(initial_url)?;
    let timeout_str = timeout_secs.to_string();
    for _hop in 0..=6 {
        let mut cmd = host_command("curl");
        cmd.args([
            "-sS",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            timeout_str.as_str(),
            "--max-filesize",
            max_bytes,
            "-A",
            "LinDeck-Epic/1.0",
            "-D",
            "-",
            "-o",
            "-",
            current.as_str(),
        ]);
        let out = run_command_with_timeout(cmd, Duration::from_secs(timeout_secs + 5))
            .map_err(|e| CoreError::CommandFailed(format!("网络请求失败：{}", e)))?;
        if !out.status.success() {
            return Err(CoreError::CommandFailed(format!(
                "请求 {} 失败：{}",
                current,
                concise_curl_stderr(&String::from_utf8_lossy(&out.stderr))
            )));
        }
        let raw = out.stdout;
        // Split HTTP headers & body
        let sep = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|p| (p, 4))
            .or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2)));
        let Some((hdr_end, sep_len)) = sep else {
            return Ok(String::from_utf8_lossy(&raw).into_owned());
        };
        let headers = String::from_utf8_lossy(&raw[..hdr_end]);
        let status_code = headers
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(200);
        if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
            let loc = parse_http_redirect_header(&headers).1.ok_or_else(|| {
                CoreError::CommandFailed(format!("HTTP {} 重定向缺少 Location 头", status_code))
            })?;
            current = if loc.starts_with("https://") {
                url_validator(&loc)?
            } else {
                resolve_redirect_hop(&current, &loc, url_validator)?
            };
            continue;
        }
        if !(200..300).contains(&status_code) {
            return Err(CoreError::CommandFailed(format!(
                "远端返回 HTTP {}（{}）",
                status_code, current
            )));
        }
        return Ok(String::from_utf8_lossy(&raw[hdr_end + sep_len..]).into_owned());
    }
    Err(CoreError::CommandFailed("HTTP 重定向次数过多（>6）".into()))
}

#[cfg(target_os = "linux")]
fn curl_download_file_allowlisted(
    initial_url: &str,
    dest_path: &Path,
    max_bytes: u64,
    timeout_secs: u64,
    url_validator: fn(&str) -> CoreResult<String>,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<&dyn Fn(u64, u64)>,
) -> CoreResult<u64> {
    // 1. Resolve up to 6 HTTPS redirects hop-by-hop with strict host allowlisting
    let mut current = url_validator(initial_url)?;
    let mut content_length: u64 = 0;

    for _hop in 0..=6 {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            return Err(CoreError::InvalidInput("已取消下载".into()));
        }
        let mut probe = host_command("curl");
        probe.args([
            "-sS",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-A",
            "LinDeck-Epic/1.0",
            "-r",
            "0-0",
            "-D",
            "-",
            "-o",
            "/dev/null",
            current.as_str(),
        ]);
        let out = run_command_with_timeout(probe, Duration::from_secs(25))
            .map_err(|e| CoreError::CommandFailed(format!("探测下载地址失败：{}", e)))?;
        let headers = String::from_utf8_lossy(&out.stdout);
        let status_code = headers
            .lines()
            .filter(|l| l.starts_with("HTTP/"))
            .last()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0);
        if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
            let loc = parse_http_redirect_header(&headers).1.ok_or_else(|| {
                CoreError::CommandFailed(format!("下载重定向 HTTP {} 缺少 Location", status_code))
            })?;
            current = if loc.starts_with("https://") {
                url_validator(&loc)?
            } else {
                resolve_redirect_hop(&current, &loc, url_validator)?
            };
            continue;
        }
        // Parse total length from Content-Range `bytes 0-0/12345` or Content-Length
        for line in headers.lines() {
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("content-range:") {
                if let Some((_, total_s)) = rest.trim().split_once('/') {
                    if let Ok(tot) = total_s.trim().parse::<u64>() {
                        content_length = tot;
                    }
                }
            } else if content_length == 0 {
                if let Some(rest) = lower.strip_prefix("content-length:") {
                    if let Ok(len) = rest.trim().parse::<u64>() {
                        if len > 1 {
                            content_length = len;
                        }
                    }
                }
            }
        }
        break;
    }

    if content_length > max_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "下载目标体积 ({} 字节) 超出安全上限 ({} 字节)",
            content_length, max_bytes
        )));
    }

    // 2. Download resolved final URL to dest_path while polling file size for smooth progress
    let timeout_str = timeout_secs.to_string();
    let max_bytes_str = max_bytes.to_string();
    let mut cmd = host_command("curl");
    cmd.args([
        "-sS",
        "--fail",
        "--proto",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        timeout_str.as_str(),
        "--max-filesize",
        max_bytes_str.as_str(),
        "-A",
        "LinDeck-Epic/1.0",
        "-o",
    ])
    .arg(dest_path)
    .arg(&current)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("启动 curl 下载失败：{}", e)))?;

    let mut stderr_pipe = child.stderr.take();
    let stderr_handle = std::thread::spawn(move || -> String {
        let mut s = String::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_string(&mut s);
        }
        s
    });

    loop {
        if cancel_flag.map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(dest_path);
            return Err(CoreError::InvalidInput("已取消下载".into()));
        }
        let current_bytes = std::fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0);
        if let Some(cb) = progress_cb {
            cb(current_bytes, content_length);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let err_txt = stderr_handle.join().unwrap_or_default();
                if !status.success() {
                    let _ = std::fs::remove_file(dest_path);
                    return Err(CoreError::CommandFailed(format!(
                        "下载失败：{}",
                        concise_curl_stderr(&err_txt)
                    )));
                }
                let final_bytes = std::fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0);
                if let Some(cb) = progress_cb {
                    cb(final_bytes, content_length.max(final_bytes));
                }
                return Ok(final_bytes);
            }
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(180));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CoreError::CommandFailed(format!("监控下载进程失败：{}", e)));
            }
        }
    }
}

/// Start background installation (or upgrade) of LinDeck's managed open-source Legendary engine.
///
/// Download priority:
/// 1. GitCode CN mirror (`alltogether/lindeck` tag `epic-runtimes`)
/// 2. GitHub mirror (`Hukerr/lindeck` tag `epic-runtimes`)
/// 3. Official upstream `Heroic-Games-Launcher/legendary` latest Linux x86_64 release fallback
#[cfg(target_os = "linux")]
pub fn start_epic_runtime_install() -> CoreResult<EpicActionResult> {
    if runtime_busy_flag()
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(EpicActionResult {
            ok: true,
            message: "Epic 引擎安装任务已在后台运行中".into(),
        });
    }
    runtime_cancel_flag().store(false, Ordering::SeqCst);
    {
        let mut p = runtime_progress_lock().lock();
        *p = EpicRuntimeInstallProgress {
            active: true,
            stage: "fetching_manifest".into(),
            source: "双源择优".into(),
            version: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 2.0,
            message: "正在检查 GitCode 国内镜像与上游 Legendary 发布信息…".into(),
            error: None,
        };
    }

    let data_dir = resolve_data_dir();
    std::thread::spawn(move || {
        let res = run_epic_runtime_install_worker(&data_dir);
        match res {
            Ok((version, source, size_bytes)) => {
                let mut p = runtime_progress_lock().lock();
                p.active = false;
                p.stage = "done".into();
                p.source = source;
                p.version = Some(version.clone());
                p.downloaded_bytes = size_bytes;
                p.total_bytes = size_bytes;
                p.percent = 100.0;
                p.error = None;
                p.message = format!("Legendary {} 已安装并就绪（完整性校验通过）", version);
            }
            Err(err) => {
                let cancelled = runtime_cancel_flag().load(Ordering::SeqCst);
                let mut p = runtime_progress_lock().lock();
                p.active = false;
                p.stage = if cancelled { "cancelled" } else { "error" }.into();
                p.error = if cancelled {
                    None
                } else {
                    Some(err.to_string())
                };
                p.message = if cancelled {
                    "已取消 Epic 引擎安装".into()
                } else {
                    format!("安装失败：{}", err)
                };
            }
        }
        runtime_busy_flag().store(false, Ordering::SeqCst);
    });

    Ok(EpicActionResult {
        ok: true,
        message: "已开始安装开源 Epic 引擎 (Legendary)".into(),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn start_epic_runtime_install() -> CoreResult<EpicActionResult> {
    Err(CoreError::UnsupportedPlatform(
        "安装 Linux 版 Legendary 引擎仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

#[cfg(target_os = "linux")]
fn run_epic_runtime_install_worker(data_dir: &Path) -> CoreResult<(String, String, u64)> {
    let runtime_dir = epic_runtime_dir(data_dir);
    std::fs::create_dir_all(&runtime_dir)?;
    ensure_private_config_dir(&epic_legendary_config_dir(data_dir))?;

    // 1. Discover best source: GitCode mirror -> GitHub mirror -> Upstream Heroic-Games-Launcher/legendary
    let mut resolved: Option<(String, String, String, Option<String>, u64)> = None; // (url, version, source_label, expected_sha256, expected_size)

    let mirror_candidates = [
        (
            "GitCode 国内镜像",
            format!(
                "https://gitcode.com/{}/releases/download/{}/{}",
                EPIC_MIRROR_GITCODE_REPO, EPIC_RUNTIMES_TAG, EPIC_RUNTIMES_MANIFEST_FILE
            ),
            format!(
                "https://gitcode.com/{}/releases/download/{}/",
                EPIC_MIRROR_GITCODE_REPO, EPIC_RUNTIMES_TAG
            ),
        ),
        (
            "GitHub 镜像",
            format!(
                "https://github.com/{}/releases/download/{}/{}",
                EPIC_MIRROR_GITHUB_REPO, EPIC_RUNTIMES_TAG, EPIC_RUNTIMES_MANIFEST_FILE
            ),
            format!(
                "https://github.com/{}/releases/download/{}/",
                EPIC_MIRROR_GITHUB_REPO, EPIC_RUNTIMES_TAG
            ),
        ),
    ];

    for (label, manifest_url, base_url) in mirror_candidates {
        if runtime_cancel_flag().load(Ordering::SeqCst) {
            return Err(CoreError::InvalidInput("已取消安装".into()));
        }
        if let Ok(text) = curl_fetch_text_allowlisted(
            &manifest_url,
            MAX_MANIFEST_BYTES,
            12,
            validate_epic_runtime_download_url,
        ) {
            if let Ok(mf) = serde_json::from_str::<EpicMirrorManifest>(&text) {
                if mf.schema_version == 1
                    && !mf.version.trim().is_empty()
                    && !mf.asset_name.trim().is_empty()
                    && !mf.asset_name.contains('/')
                    && !mf.asset_name.contains("..")
                    && mf.sha256.trim().len() == 64
                {
                    let dl_url = format!("{}{}", base_url, mf.asset_name.trim());
                    resolved = Some((
                        dl_url,
                        mf.version.trim().to_string(),
                        label.to_string(),
                        Some(mf.sha256.trim().to_ascii_lowercase()),
                        mf.size,
                    ));
                    break;
                }
            }
        }
    }

    // Immediate fallback to official upstream Heroic-Games-Launcher/legendary latest GitHub release
    if resolved.is_none() {
        let api_url = format!(
            "https://api.github.com/repos/{}/releases/latest",
            EPIC_UPSTREAM_LEGENDARY_REPO
        );
        let api_json = curl_fetch_text_allowlisted(
            &api_url,
            MAX_MANIFEST_BYTES,
            18,
            validate_epic_runtime_download_url,
        )
        .map_err(|e| {
            CoreError::CommandFailed(format!(
                "无法连接 GitCode 镜像或 GitHub 上游仓库获取 Legendary，请检查网络：{}",
                e
            ))
        })?;
        let val: Value = serde_json::from_str(&api_json)
            .map_err(|e| CoreError::InvalidInput(format!("解析上游 Legendary 发布信息失败：{}", e)))?;
        let tag = val
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("latest")
            .trim()
            .to_string();
        let assets = val
            .get("assets")
            .and_then(Value::as_array)
            .ok_or_else(|| CoreError::NotFound("上游发布页未包含资产列表".into()))?;
        let asset = assets
            .iter()
            .find(|a| {
                a.get("name").and_then(Value::as_str) == Some(EPIC_UPSTREAM_ASSET_NAME)
            })
            .ok_or_else(|| {
                CoreError::NotFound(format!(
                    "上游发布 {} 中未找到 {}",
                    tag, EPIC_UPSTREAM_ASSET_NAME
                ))
            })?;
        let dl_url = asset
            .get("browser_download_url")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::NotFound("缺少资产下载链接".into()))?
            .to_string();
        let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
        resolved = Some((
            dl_url,
            tag,
            "GitHub 官方上游 (Heroic/legendary)".into(),
            None,
            size,
        ));
    }

    let (dl_url, version, source_label, expected_sha, expected_size) = resolved.unwrap();

    {
        let mut p = runtime_progress_lock().lock();
        p.stage = "downloading".into();
        p.source = source_label.clone();
        p.version = Some(version.clone());
        p.total_bytes = expected_size;
        p.percent = 5.0;
        p.message = format!("正在从 {} 下载 Legendary {}…", source_label, version);
    }

    let tmp_bin = runtime_dir.join(format!(".legendary.{}.part", uuid::Uuid::new_v4().simple()));
    let source_for_cb = source_label.clone();
    let ver_for_cb = version.clone();
    let cb = move |done: u64, total: u64| {
        let tot = total.max(expected_size);
        let pct = if tot > 0 {
            ((done as f64 / tot as f64) * 85.0).clamp(5.0, 90.0)
        } else {
            35.0
        };
        let mut p = runtime_progress_lock().lock();
        p.downloaded_bytes = done;
        p.total_bytes = tot;
        p.percent = pct;
        p.message = format!(
            "正在从 {} 下载 Legendary {}（{:.1} MiB）…",
            source_for_cb,
            ver_for_cb,
            done as f64 / (1024.0 * 1024.0)
        );
    };

    let dl_res = curl_download_file_allowlisted(
        &dl_url,
        &tmp_bin,
        MAX_LEGENDARY_BINARY_BYTES,
        300,
        validate_epic_runtime_download_url,
        Some(runtime_cancel_flag()),
        Some(&cb),
    );
    if let Err(e) = dl_res {
        let _ = std::fs::remove_file(&tmp_bin);
        return Err(e);
    }

    // 2. Verify executable format (ELF64 x86_64 or Python3 ZipApp), plausible size, and constant-time SHA-256
    {
        let mut p = runtime_progress_lock().lock();
        p.stage = "verifying".into();
        p.percent = 92.0;
        p.message = "正在校验 Legendary 可执行文件格式与 SHA-256…".into();
    }

    let verified_size = match validate_legendary_executable_file(
        &tmp_bin,
        MIN_LEGENDARY_BINARY_BYTES,
        MAX_LEGENDARY_BINARY_BYTES,
    ) {
        Ok(sz) => sz,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_bin);
            return Err(e);
        }
    };

    let actual_sha = match compute_file_sha256_hex(&tmp_bin) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_bin);
            return Err(e);
        }
    };

    if let Some(ref exp) = expected_sha {
        if !ct_eq_sha256(&actual_sha, exp) {
            let _ = std::fs::remove_file(&tmp_bin);
            return Err(CoreError::SecurityViolation(
                "Legendary 运行时 SHA-256 校验不匹配，已拒绝安装".into(),
            ));
        }
    }

    // 3. Atomic install (0o755) + write Steam Gaming Mode wrapper + runtime-meta.json
    {
        let mut p = runtime_progress_lock().lock();
        p.stage = "installing".into();
        p.percent = 96.0;
        p.message = "正在原子部署运行时与 Steam 游戏模式启动脚本…".into();
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp_bin, std::fs::Permissions::from_mode(0o755))?;
    }

    let final_bin = epic_legendary_bin_path(data_dir);
    if final_bin.exists() {
        ensure_not_symlink(&final_bin)?;
    }
    std::fs::rename(&tmp_bin, &final_bin)?;

    ensure_epic_wrapper_script(data_dir)?;

    let meta = EpicRuntimeMeta {
        version: version.clone(),
        source: source_label.clone(),
        sha256: actual_sha,
        size_bytes: verified_size,
        installed_at: Utc::now().to_rfc3339(),
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta)?;
    let meta_tmp = runtime_dir.join(format!(".meta.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&meta_tmp, &meta_bytes)?;
    std::fs::rename(&meta_tmp, epic_runtime_meta_path(data_dir))?;

    Ok((version, source_label, verified_size))
}

/// Repair executable permissions (`0o755`), `launch-epic-game.sh`, and private config directory (`0o700`).
pub fn repair_epic_runtime() -> CoreResult<EpicActionResult> {
    let data_dir = resolve_data_dir();
    let bin = epic_legendary_bin_path(&data_dir);
    if !bin.is_file() {
        return Err(CoreError::NotFound(
            "尚未安装 Legendary 引擎，请先点击「一键安装开源 Epic 引擎」".into(),
        ));
    }
    validate_legendary_executable_file(&bin, MIN_LEGENDARY_BINARY_BYTES, MAX_LEGENDARY_BINARY_BYTES)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))?;
    }
    ensure_epic_wrapper_script(&data_dir)?;
    ensure_private_config_dir(&epic_legendary_config_dir(&data_dir))?;
    Ok(EpicActionResult {
        ok: true,
        message: "已修复 Epic 引擎可执行权限与 Steam 游戏模式启动脚本".into(),
    })
}

// ==================== Legendary Process Runner Helper ====================

#[cfg(target_os = "linux")]
fn build_legendary_command(data_dir: &Path) -> CoreResult<std::process::Command> {
    let bin = epic_legendary_bin_path(data_dir);
    if !bin.is_file() {
        return Err(CoreError::NotFound(
            "请先安装开源 Epic 引擎 (Legendary) 后再操作".into(),
        ));
    }
    let cfg_dir = epic_legendary_config_dir(data_dir);
    ensure_private_config_dir(&cfg_dir)?;
    let _ = ensure_legendary_zh_locale_config(&cfg_dir);
    let mut cmd = host_command(&bin);
    cmd.env("LEGENDARY_CONFIG_PATH", &cfg_dir)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    Ok(cmd)
}

#[cfg(target_os = "linux")]
fn concise_legendary_error(stderr: &str, stdout: &str) -> String {
    for line in stderr.lines().rev().chain(stdout.lines().rev()) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // Scrub any accidental token substring before returning to UI
        if t.contains("AUTH_PASSWORD")
            || t.contains("access_token")
            || t.contains("refresh_token")
            || t.contains("authorizationCode")
        {
            continue;
        }
        if t.contains("ERROR") || t.contains("CRITICAL") || t.contains("Failed") || t.contains("Error") {
            return t.chars().take(240).collect();
        }
    }
    stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Legendary 命令执行失败，请检查网络或重新登录 Epic 账号")
        .trim()
        .chars()
        .take(240)
        .collect()
}

// ==================== Epic Authentication & Account Actions ====================

/// Open the official Epic Games login URL in the user's real desktop browser (guarding against
/// SteamOS Discover / Firefox-stub traps).
#[cfg(target_os = "linux")]
pub fn open_epic_login_in_browser() -> CoreResult<EpicActionResult> {
    let home = resolve_home_dir();
    let default_handler = host_command("xdg-settings")
        .args(["get", "default-web-browser"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let native_bins = [
        "google-chrome-stable",
        "google-chrome",
        "microsoft-edge-stable",
        "microsoft-edge",
        "firefox",
        "chromium",
        "chromium-browser",
        "brave-browser",
    ];
    let flatpak_browsers = [
        "org.mozilla.firefox",
        "com.google.Chrome",
        "com.microsoft.Edge",
        "org.chromium.Chromium",
        "com.brave.Browser",
    ];

    let mut real_browser: Option<(String, Vec<String>)> = None;
    'outer: for bin in native_bins {
        for dir in ["/usr/bin", "/usr/local/bin", "/bin"] {
            let cand = Path::new(dir).join(bin);
            if cand.is_file() {
                real_browser = Some((cand.to_string_lossy().into_owned(), Vec::new()));
                break 'outer;
            }
        }
    }
    if real_browser.is_none() {
        let sys_fp = Path::new("/var/lib/flatpak/app");
        let user_fp = home.join(".local/share/flatpak/app");
        for app_id in flatpak_browsers {
            if sys_fp.join(app_id).join("current").is_dir()
                || user_fp.join(app_id).join("current").is_dir()
            {
                real_browser = Some(("flatpak".into(), vec!["run".into(), app_id.into()]));
                break;
            }
        }
    }

    if crate::core::games::is_discover_or_browser_stub_desktop_id(&default_handler) {
        if let Some((prog, args)) = real_browser {
            let mut cmd = host_command(&prog);
            cmd.args(&args)
                .arg(EPIC_OFFICIAL_LOGIN_URL)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| CoreError::CommandFailed(format!("启动浏览器失败：{}", e)))?;
            return Ok(EpicActionResult {
                ok: true,
                message: "已在系统浏览器打开 Epic 官方登录页，请登录后复制页面中的 authorizationCode 或整段 JSON".into(),
            });
        }
        return Err(CoreError::NotFound(
            "当前 SteamOS 尚未安装桌面浏览器，建议直接点击「应用内安全登录窗口」或复制链接用手机浏览器登录后粘贴授权码！".into(),
        ));
    }

    host_command("xdg-open")
        .arg(EPIC_OFFICIAL_LOGIN_URL)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("调用浏览器打开 Epic 登录页失败：{}", e)))?;

    Ok(EpicActionResult {
        ok: true,
        message: "已在系统浏览器打开 Epic 官方登录页，请登录后复制页面中的 authorizationCode 或整段 JSON".into(),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn open_epic_login_in_browser() -> CoreResult<EpicActionResult> {
    Err(CoreError::UnsupportedPlatform(
        "打开系统浏览器仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Authenticate Legendary using a user-provided `authorizationCode` (or full redirect JSON),
/// enforce strict `0o600` credential permissions, and immediately fetch the Epic library.
#[cfg(target_os = "linux")]
pub fn login_epic_with_code(db: &Database, raw_input: &str) -> CoreResult<EpicLoginResult> {
    let code = extract_epic_auth_code(raw_input)?;
    let _auth_guard = auth_lock().lock();
    let data_dir = resolve_data_dir();
    let cfg_dir = epic_legendary_config_dir(&data_dir);
    ensure_private_config_dir(&cfg_dir)?;

    // Back up any existing user.json in memory before clearing it so failed re-login / account switch
    // NEVER destroys a previously working Epic session.
    let stale_user = cfg_dir.join("user.json");
    let previous_user_backup: Option<Vec<u8>> = if stale_user.is_file()
        && ensure_not_symlink(&stale_user).is_ok()
    {
        let backup = std::fs::read(&stale_user).ok();
        let _ = std::fs::remove_file(&stale_user);
        backup
    } else {
        None
    };

    let restore_if_needed = |backup: &Option<Vec<u8>>| {
        if let Some(ref bytes) = backup {
            let _ = restore_user_json_bytes(&cfg_dir, bytes);
        }
    };

    let mut cmd = match build_legendary_command(&data_dir) {
        Ok(c) => c,
        Err(e) => {
            restore_if_needed(&previous_user_backup);
            return Err(e);
        }
    };
    cmd.args(["auth", "--code", code.as_str(), "--disable-webview"]);
    let out = match run_command_with_timeout(cmd, Duration::from_secs(45)) {
        Ok(o) => o,
        Err(e) => {
            restore_if_needed(&previous_user_backup);
            return Err(CoreError::CommandFailed(format!("执行 Epic 登录超时或失败：{}", e)));
        }
    };

    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);

    if !out.status.success() {
        restore_if_needed(&previous_user_backup);
        return Err(CoreError::CommandFailed(diagnose_epic_auth_failure(
            &stderr, &stdout,
        )));
    }

    ensure_private_config_dir(&cfg_dir)?;
    // Note: Legendary's `auth --code` returns exit code 0 even when `core.auth_code()` fails!
    // Always diagnose stderr/stdout when `user.json` was not written.
    let (display_name, account_id) = match read_legendary_user_identity(&cfg_dir) {
        Some(id) => id,
        None => {
            restore_if_needed(&previous_user_backup);
            return Err(CoreError::CommandFailed(diagnose_epic_auth_failure(
                &stderr, &stdout,
            )));
        }
    };

    // Immediately pull the user's full Epic library (do NOT fail login if library pull hits transient network snag)
    match refresh_epic_library(db, None, true) {
        Ok(refresh) => Ok(EpicLoginResult {
            display_name: display_name.clone(),
            account_id,
            library_count: refresh.library_total_count,
            installed_count: refresh.installed_count,
            message: format!(
                "已登录 Epic 账号「{}」，共获取到 {} 款游戏（其中已安装 {} 款）",
                display_name, refresh.library_total_count, refresh.installed_count
            ),
        }),
        Err(refresh_err) => {
            let installed_count = load_installed_map(&cfg_dir).len();
            Ok(EpicLoginResult {
                display_name: display_name.clone(),
                account_id,
                library_count: installed_count,
                installed_count,
                message: format!(
                    "已成功登录 Epic 账号「{}」，但首次拉取游戏列表超时（{}），请点右上角「刷新 Epic 游戏库」重试",
                    display_name, refresh_err
                ),
            })
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn login_epic_with_code(_db: &Database, raw_input: &str) -> CoreResult<EpicLoginResult> {
    let _ = extract_epic_auth_code(raw_input)?;
    Err(CoreError::UnsupportedPlatform(
        "Epic 账号登录仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Import an existing Heroic Games Launcher or system Legendary session (`user.json` + valid
/// entries from `installed.json`) into LinDeck's isolated config directory without re-logging in!
#[cfg(target_os = "linux")]
pub fn import_existing_epic_session(db: &Database) -> CoreResult<EpicLoginResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let (src_dir, src_label) = detect_importable_heroic_session(&home).ok_or_else(|| {
        CoreError::NotFound("未检测到本机已登录的 Heroic 或 Legendary 会话配置".into())
    })?;

    let src_user = src_dir.join("user.json");
    ensure_not_symlink(&src_user)?;
    let user_bytes = std::fs::read(&src_user)?;

    let dst_dir = epic_legendary_config_dir(&data_dir);
    ensure_private_config_dir(&dst_dir)?;

    let dst_user = dst_dir.join("user.json");
    let tmp_user = dst_dir.join(format!(".user.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp_user, &user_bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp_user, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp_user, &dst_user)?;

    // Also import installed.json entries whose game paths actually exist on disk (merge non-destructively)
    let src_installed = src_dir.join("installed.json");
    if src_installed.is_file() && ensure_not_symlink(&src_installed).is_ok() {
        if let Ok(raw_src) = std::fs::read_to_string(&src_installed) {
            if let Ok(Value::Object(src_map)) = serde_json::from_str::<Value>(&raw_src) {
                let dst_installed = dst_dir.join("installed.json");
                let mut merged = std::fs::read_to_string(&dst_installed)
                    .ok()
                    .and_then(|s| serde_json::from_str::<serde_json::Map<String, Value>>(&s).ok())
                    .unwrap_or_default();
                for (k, v) in src_map {
                    if validate_epic_app_name(&k).is_err() || merged.contains_key(&k) {
                        continue;
                    }
                    let path_ok = v
                        .get("install_path")
                        .and_then(Value::as_str)
                        .map(|p| {
                            let pb = Path::new(p);
                            pb.is_absolute() && pb.is_dir() && ensure_not_symlink(pb).is_ok()
                        })
                        .unwrap_or(false);
                    if path_ok {
                        merged.insert(k, v);
                    }
                }
                if !merged.is_empty() {
                    if dst_installed.exists() {
                        ensure_not_symlink(&dst_installed)?;
                    }
                    let bytes = serde_json::to_vec_pretty(&Value::Object(merged))?;
                    let tmp_inst = dst_dir.join(format!(".inst.{}.tmp", uuid::Uuid::new_v4().simple()));
                    std::fs::write(&tmp_inst, &bytes)?;
                    std::fs::rename(&tmp_inst, &dst_installed)?;
                }
            }
        }
    }

    let (display_name, account_id) = read_legendary_user_identity(&dst_dir).ok_or_else(|| {
        CoreError::InvalidInput("导入的会话文件不包含有效的 Epic 用户信息".into())
    })?;

    // Refresh library using the imported token (if Legendary engine is installed)
    let (library_count, installed_count) = if epic_legendary_bin_path(&data_dir).is_file() {
        match refresh_epic_library(db, None, false) {
            Ok(r) => (r.library_total_count, r.installed_count),
            Err(_) => (0, load_installed_map(&dst_dir).len()),
        }
    } else {
        (0, load_installed_map(&dst_dir).len())
    };

    Ok(EpicLoginResult {
        display_name: display_name.clone(),
        account_id,
        library_count,
        installed_count,
        message: format!(
            "已从 {} 复用 Epic 账号「{}」（共 {} 款游戏，已安装 {} 款）",
            src_label, display_name, library_count, installed_count
        ),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn import_existing_epic_session(_db: &Database) -> CoreResult<EpicLoginResult> {
    Err(CoreError::UnsupportedPlatform(
        "导入 Heroic/Legendary 会话仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Sign out of Epic Games inside LinDeck's isolated config (does NOT touch Heroic or installed games).
pub fn logout_epic_account() -> CoreResult<EpicActionResult> {
    let data_dir = resolve_data_dir();
    let cfg_dir = epic_legendary_config_dir(&data_dir);

    #[cfg(target_os = "linux")]
    {
        if epic_legendary_bin_path(&data_dir).is_file() {
            if let Ok(mut cmd) = build_legendary_command(&data_dir) {
                cmd.args(["auth", "--delete"]);
                let _ = run_command_with_timeout(cmd, Duration::from_secs(15));
            }
        }
    }

    let user_json = cfg_dir.join("user.json");
    if user_json.exists() && ensure_not_symlink(&user_json).is_ok() {
        let _ = std::fs::remove_file(&user_json);
    }
    let cache = epic_library_cache_path(&data_dir);
    if cache.exists() && ensure_not_symlink(&cache).is_ok() {
        let _ = std::fs::remove_file(&cache);
    }
    reset_epic_auto_login_idle();

    Ok(EpicActionResult {
        ok: true,
        message: "已安全退出当前 Epic 账号（已下载的游戏文件与 Steam 快捷方式均已保留）".into(),
    })
}

// ==================== Library Refresh & Cover Art Cache ====================

/// Query Legendary for the authenticated user's complete Windows Epic library and update cache.
#[cfg(target_os = "linux")]
pub fn refresh_epic_library(
    db: &Database,
    account_id: Option<&str>,
    force_refresh: bool,
) -> CoreResult<EpicLibraryRefreshResult> {
    let data_dir = resolve_data_dir();
    let cfg_dir = epic_legendary_config_dir(&data_dir);
    let Some((display_name, _)) = read_legendary_user_identity(&cfg_dir) else {
        return Err(CoreError::InvalidInput("请先登录 Epic 账号后再获取游戏库".into()));
    };

    let mut cmd = build_legendary_command(&data_dir)?;
    cmd.args(["list", "--platform", "Windows", "--json"]);
    if force_refresh {
        cmd.arg("--force-refresh");
    }
    let out = run_command_with_timeout(cmd, Duration::from_secs(90))
        .map_err(|e| CoreError::CommandFailed(format!("拉取 Epic 游戏库超时或失败：{}", e)))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(CoreError::CommandFailed(format!(
            "获取 Epic 游戏库失败：{}",
            concise_legendary_error(&stderr, &stdout)
        )));
    }

    let stdout_str = String::from_utf8_lossy(&out.stdout);
    let games = parse_legendary_list_json(&stdout_str)?;
    let refreshed_at = Utc::now().to_rfc3339();
    let cache = EpicLibraryCacheFile {
        refreshed_at: refreshed_at.clone(),
        account_display_name: Some(display_name),
        games,
    };
    save_library_cache(&data_dir, &cache)?;

    let ov = inspect_epic_hub(db, account_id);
    Ok(EpicLibraryRefreshResult {
        library_total_count: ov.library_total_count,
        installed_count: ov.installed_count,
        in_steam_count: ov.in_steam_count,
        refreshed_at,
        message: format!(
            "已刷新 Epic 游戏库：共 {} 款游戏，已安装 {} 款，已加入 Steam {} 款",
            ov.library_total_count, ov.installed_count, ov.in_steam_count
        ),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn refresh_epic_library(
    _db: &Database,
    _account_id: Option<&str>,
    _force_refresh: bool,
) -> CoreResult<EpicLibraryRefreshResult> {
    Err(CoreError::UnsupportedPlatform(
        "刷新 Epic 游戏库仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

#[cfg(target_os = "linux")]
fn curl_download_epic_cover_once(url: &str, dest_path: &Path) -> CoreResult<Vec<u8>> {
    let valid_url = validate_epic_cdn_url(url)?;
    let max_bytes_str = MAX_EPIC_COVER_BYTES.to_string();
    let dest_str = dest_path.to_string_lossy().to_string();
    let mut cmd = host_command("curl");
    cmd.args([
        "-sSL",
        "--fail",
        "--proto",
        "=https",
        "--max-redirs",
        "5",
        "--connect-timeout",
        "8",
        "--max-time",
        "15",
        "--max-filesize",
        max_bytes_str.as_str(),
        "-A",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        "-H",
        "Accept: image/jpeg, image/png;q=0.9",
        "-o",
        dest_str.as_str(),
        valid_url.as_str(),
    ]);
    let out = run_command_with_timeout(cmd, Duration::from_secs(18))
        .map_err(|e| CoreError::CommandFailed(format!("封面下载超时或失败：{}", e)))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(dest_path);
        return Err(CoreError::CommandFailed(format!(
            "封面下载失败：{}",
            concise_curl_stderr(&String::from_utf8_lossy(&out.stderr))
        )));
    }
    let bytes = std::fs::read(dest_path)?;
    if bytes.is_empty() || bytes.len() > MAX_EPIC_COVER_BYTES {
        let _ = std::fs::remove_file(dest_path);
        return Err(CoreError::InvalidInput("封面文件大小异常".into()));
    }
    Ok(bytes)
}

#[cfg(target_os = "linux")]
fn download_and_cache_epic_image(
    covers_dir: &Path,
    app_name: &str,
    suffix: &str,
    url: &str,
    require_steam_compatible: bool,
) -> CoreResult<PathBuf> {
    let existing = if require_steam_compatible {
        find_local_steam_cover_file(covers_dir, app_name, suffix)
    } else {
        find_local_cover_file(covers_dir, app_name, suffix)
    };
    if let Some(existing_path) = existing {
        return Ok(existing_path);
    }
    let valid_url = validate_epic_cdn_url(url)?;
    std::fs::create_dir_all(covers_dir)?;

    // Build candidate URLs: try Steam-native 2:3 600x900 resize first for tall covers, then raw unmodified URL.
    let mut attempt_urls: Vec<String> = Vec::with_capacity(2);
    if suffix == "tall"
        && !valid_url.contains('?')
        && (valid_url.contains("epicgames.com") || valid_url.contains("unrealengine.com"))
    {
        attempt_urls.push(format!("{}?h=900&w=600&resize=1", valid_url));
    }
    attempt_urls.push(valid_url);

    let stem = safe_epic_file_stem(app_name);
    let mut last_err: Option<CoreError> = None;
    for candidate_url in attempt_urls {
        let tmp = covers_dir.join(format!(
            ".cover.{}.{}.tmp",
            stem,
            uuid::Uuid::new_v4().simple()
        ));
        match curl_download_epic_cover_once(&candidate_url, &tmp) {
            Ok(bytes) => {
                let detected_ext = if require_steam_compatible {
                    detect_steam_grid_image_ext(&bytes)
                } else {
                    detect_image_mime_and_ext(&bytes).map(|(_, ext)| ext)
                };
                if let Some(ext) = detected_ext {
                    let final_path = covers_dir.join(format!("{}_{}.{}", stem, suffix, ext));
                    std::fs::rename(&tmp, &final_path)?;
                    // Remove any legacy `.webp` when we successfully cached a Steam-compatible JPEG/PNG
                    if ext != "webp" {
                        let stale_webp = covers_dir.join(format!("{}_{}.webp", stem, suffix));
                        if stale_webp.is_file() && ensure_not_symlink(&stale_webp).is_ok() {
                            let _ = std::fs::remove_file(&stale_webp);
                        }
                    }
                    return Ok(final_path);
                }
                let _ = std::fs::remove_file(&tmp);
                last_err = Some(CoreError::InvalidInput(if require_steam_compatible {
                    "下载的封面不是 Steam 兼容的 JPEG/PNG 格式".into()
                } else {
                    "下载的封面图片不是有效的 JPEG/PNG/WebP".into()
                }));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                last_err = Some(e);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| CoreError::CommandFailed("封面下载失败".into())))
}

/// Fetch or read locally cached covers AND resolve authoritative mainstream Chinese titles
/// for a batch of visible Epic games in parallel (up to 6 concurrent workers).
/// When `force == true`, bypasses negative title-cache entries and stale `.webp` covers to retry fresh fetches.
pub fn fetch_epic_game_covers(app_names: &[String], force: bool) -> Vec<EpicCoverBatchItem> {
    let data_dir = resolve_data_dir();
    let covers_dir = epic_covers_dir(&data_dir);
    let cache = load_library_cache(&data_dir);
    let zh_cache = load_zh_titles_cache(&data_dir);
    let now = Utc::now();

    struct BatchTarget {
        app_name: String,
        app_title: String,
        tall_url: Option<String>,
        wide_url: Option<String>,
        existing_zh: Option<String>,
        needs_online_zh_lookup: bool,
        cached_steam_appid: Option<u64>,
    }

    let catalog_map: HashMap<String, CachedEpicCatalogGame> = cache
        .map(|c| c.games.into_iter().map(|g| (g.app_name.clone(), g)).collect())
        .unwrap_or_default();
    let cfg_dir = epic_legendary_config_dir(&data_dir);
    let installed_map = load_installed_map(&cfg_dir);

    let mut targets: Vec<BatchTarget> = Vec::new();
    for raw in app_names.iter().take(MAX_COVER_BATCH_SIZE) {
        let Ok(app_name) = validate_epic_app_name(raw) else {
            continue;
        };
        let cat = catalog_map.get(&app_name);
        let app_title = cat
            .map(|g| g.app_title.clone())
            .or_else(|| installed_map.get(&app_name).map(|i| i.title.clone()))
            .unwrap_or_else(|| app_name.clone());
        let existing_zh = resolve_cached_or_curated_zh_title(&app_title, &zh_cache);
        let title_key = normalize_game_title_key(&app_title);
        let cached_entry = zh_cache.entries.get(&title_key);
        let needs_online_zh_lookup = if existing_zh.is_some() {
            false
        } else {
            match cached_entry {
                None => true,
                Some(entry) => force || is_zh_cache_entry_stale(entry, now),
            }
        };
        let cached_steam_appid = lookup_cached_steam_appid(&app_title, &zh_cache);

        let (meta_tall, meta_wide, _) = if cat
            .map(|g| g.cover_tall_url.is_none() && g.cover_wide_url.is_none())
            .unwrap_or(true)
        {
            load_key_images_from_legendary_meta_file(&cfg_dir, &app_name)
        } else {
            (None, None, None)
        };

        targets.push(BatchTarget {
            app_name,
            app_title,
            tall_url: cat.and_then(|g| g.cover_tall_url.clone()).or(meta_tall),
            wide_url: cat.and_then(|g| g.cover_wide_url.clone()).or(meta_wide),
            existing_zh,
            needs_online_zh_lookup,
            cached_steam_appid,
        });
    }

    if targets.is_empty() {
        return Vec::new();
    }

    let new_zh_entries = std::sync::Arc::new(Mutex::new(Vec::<(
        String,
        crate::core::epic_zh_titles::EpicZhTitleCacheEntry,
    )>::new()));
    let results = std::sync::Arc::new(Mutex::new(Vec::<(usize, EpicCoverBatchItem)>::with_capacity(
        targets.len(),
    )));
    let next_idx = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let targets = std::sync::Arc::new(targets);

    let worker_count = targets.len().min(6).max(1);
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let targets_ref = std::sync::Arc::clone(&targets);
            let results_ref = std::sync::Arc::clone(&results);
            let zh_ref = std::sync::Arc::clone(&new_zh_entries);
            let idx_ref = std::sync::Arc::clone(&next_idx);
            let covers_ref = &covers_dir;

            scope.spawn(move || loop {
                let idx = idx_ref.fetch_add(1, Ordering::Relaxed);
                let Some(t) = targets_ref.get(idx) else {
                    break;
                };

                // 1. Resolve authoritative Chinese title (curated/cached -> online Steam CN / Wikidata)
                let mut resolved_zh = t.existing_zh.clone();
                let mut steam_appid = t.cached_steam_appid;
                if t.needs_online_zh_lookup {
                    let entry = resolve_authoritative_zh_title_online(&t.app_title);
                    if entry.zh_title.is_some() {
                        resolved_zh = entry.zh_title.clone();
                    }
                    if entry.steam_appid.is_some() {
                        steam_appid = entry.steam_appid;
                    }
                    let key = normalize_game_title_key(&t.app_title);
                    zh_ref.lock().push((key, entry));
                }

                // 2. Resolve cover image: prefer Steam-compatible local JPEG/PNG (skipping stale WebP when force=true),
                //    then Epic tall -> Epic wide -> Steam CDN fallback (even for curated titles!)
                let cached_local = if force {
                    find_local_steam_cover_file(covers_ref, &t.app_name, "tall")
                        .or_else(|| find_local_steam_cover_file(covers_ref, &t.app_name, "wide"))
                } else {
                    find_local_steam_cover_file(covers_ref, &t.app_name, "tall")
                        .or_else(|| find_local_steam_cover_file(covers_ref, &t.app_name, "wide"))
                        .or_else(|| find_local_cover_file(covers_ref, &t.app_name, "tall"))
                        .or_else(|| find_local_cover_file(covers_ref, &t.app_name, "wide"))
                };

                let local_path = cached_local.or_else(|| {
                    #[cfg(target_os = "linux")]
                    {
                        if let Some(ref u) = t.tall_url {
                            if let Ok(p) = download_and_cache_epic_image(
                                covers_ref,
                                &t.app_name,
                                "tall",
                                u,
                                true,
                            ) {
                                return Some(p);
                            }
                        }
                        if let Some(ref u) = t.wide_url {
                            if let Ok(p) = download_and_cache_epic_image(
                                covers_ref,
                                &t.app_name,
                                "wide",
                                u,
                                true,
                            ) {
                                return Some(p);
                            }
                        }
                        // Even for curated titles, look up verified Steam AppID if Epic CDN failed
                        if steam_appid.is_none() {
                            if let Some(found_aid) = lookup_steam_appid_online(&t.app_title) {
                                steam_appid = Some(found_aid);
                                let key = normalize_game_title_key(&t.app_title);
                                zh_ref.lock().push((
                                    key,
                                    crate::core::epic_zh_titles::EpicZhTitleCacheEntry {
                                        zh_title: resolved_zh.clone(),
                                        steam_appid: Some(found_aid),
                                        source: if resolved_zh.is_some() {
                                            "curated".into()
                                        } else {
                                            "none".into()
                                        },
                                        checked_at: Utc::now().to_rfc3339(),
                                    },
                                ));
                            }
                        }
                        if let Some(aid) = steam_appid {
                            for (slot, steam_url) in [
                                (
                                    "tall",
                                    format!(
                                        "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900_2x.jpg",
                                        aid
                                    ),
                                ),
                                (
                                    "tall",
                                    format!(
                                        "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg",
                                        aid
                                    ),
                                ),
                                (
                                    "wide",
                                    format!(
                                        "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/header.jpg",
                                        aid
                                    ),
                                ),
                            ] {
                                if let Ok(p) = download_and_cache_epic_image(
                                    covers_ref,
                                    &t.app_name,
                                    slot,
                                    &steam_url,
                                    true,
                                ) {
                                    return Some(p);
                                }
                            }
                        }
                        // Last resort: accept WebP if Epic CDN only serves WebP for UI display
                        if let Some(ref u) = t.tall_url {
                            if let Ok(p) = download_and_cache_epic_image(
                                covers_ref,
                                &t.app_name,
                                "tall",
                                u,
                                false,
                            ) {
                                return Some(p);
                            }
                        }
                        None
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        let _ = (&t.tall_url, &t.wide_url, steam_appid);
                        None
                    }
                });

                let data_url = local_path.and_then(|p| {
                    let bytes = std::fs::read(&p).ok()?;
                    if bytes.is_empty() || bytes.len() > MAX_EPIC_COVER_BYTES {
                        return None;
                    }
                    let (mime, _) = detect_image_mime_and_ext(&bytes)?;
                    Some(format!("data:{};base64,{}", mime, encode_base64(&bytes)))
                });

                results_ref.lock().push((
                    idx,
                    EpicCoverBatchItem {
                        app_name: t.app_name.clone(),
                        data_url,
                        zh_title: resolved_zh,
                    },
                ));
            });
        }
    });

    // Persist any newly resolved online authoritative Chinese titles once
    let newly_resolved = std::mem::take(&mut *new_zh_entries.lock());
    if !newly_resolved.is_empty() {
        let mut updated_cache = load_zh_titles_cache(&data_dir);
        for (k, v) in newly_resolved {
            if !k.is_empty() {
                updated_cache.entries.insert(k, v);
            }
        }
        let _ = save_zh_titles_cache(&data_dir, &updated_cache);
    }

    let mut ordered = std::mem::take(&mut *results.lock());
    ordered.sort_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, item)| item).collect()
}

// ==================== Game Size Inspection, Download, Update, Verify, Uninstall & Cloud Saves ====================

/// Inspect estimated download size, install size, and target drive free space before downloading.
#[cfg(target_os = "linux")]
pub fn inspect_epic_game_size(
    db: &Database,
    app_name: &str,
    install_base_dir: Option<&str>,
    with_dlcs: bool,
) -> CoreResult<EpicGameSizeInfo> {
    let valid_app = validate_epic_app_name(app_name)?;
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let cfg = load_epic_config(db);

    let target_dir = if let Some(custom) = install_base_dir.filter(|s| !s.trim().is_empty()) {
        validate_epic_install_base_dir(custom, &home)?
    } else if let Some(saved) = cfg.install_base_dir.as_deref().filter(|s| !s.trim().is_empty()) {
        validate_epic_install_base_dir(saved, &home)?
    } else {
        default_epic_games_dir(&home)
    };

    let removable = discover_removable_media_dirs();
    validate_epic_removable_mount_target(&target_dir, &removable)?;

    let mut cmd = build_legendary_command(&data_dir)?;
    cmd.args([
        "install",
        valid_app.as_str(),
        "--platform",
        "Windows",
        "--dry-run",
    ]);
    if with_dlcs {
        cmd.arg("--with-dlcs");
    } else {
        cmd.arg("--skip-dlcs");
    }
    let out = run_command_with_timeout(cmd, Duration::from_secs(45))
        .map_err(|e| CoreError::CommandFailed(format!("查询游戏体积超时或失败：{}", e)))?;

    let stdout_str = String::from_utf8_lossy(&out.stdout);
    let stderr_str = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let lower = format!("{}\n{}", stderr_str, stdout_str).to_ascii_lowercase();
        if lower.contains("invalid_grant")
            || lower.contains("not logged in")
            || lower.contains("authorization_code")
            || lower.contains("invalidcredentialserror")
        {
            return Err(CoreError::CommandFailed(
                "Epic 登录会话已失效，请退出后重新一键登录 Epic 账号再试".into(),
            ));
        }
        return Err(CoreError::CommandFailed(format!(
            "查询游戏下载体积失败：{}",
            concise_legendary_error(&stderr_str, &stdout_str)
        )));
    }

    let combined = format!("{}\n{}", stdout_str, stderr_str);
    let mut dl_bytes = 0u64;
    let mut inst_bytes = 0u64;
    for line in combined.lines() {
        let parsed = parse_legendary_progress_line(line);
        if let Some(d) = parsed.download_size_bytes {
            dl_bytes = d;
        }
        if let Some(i) = parsed.install_size_bytes {
            inst_bytes = i;
        }
    }

    let free_bytes = query_dir_free_bytes(&target_dir);
    let required = inst_bytes.max(dl_bytes);
    let space_sufficient =
        free_bytes == 0 || required == 0 || free_bytes >= required.saturating_add(512 * 1024 * 1024);

    let raw_title = load_library_cache(&data_dir)
        .and_then(|c| {
            c.games
                .into_iter()
                .find(|g| g.app_name == valid_app)
                .map(|g| g.app_title)
        })
        .unwrap_or_else(|| valid_app.clone());
    let zh_cache = load_zh_titles_cache(&data_dir);
    let title = resolve_cached_or_curated_zh_title(&raw_title, &zh_cache).unwrap_or(raw_title);

    Ok(EpicGameSizeInfo {
        app_name: valid_app,
        app_title: title,
        download_size_bytes: dl_bytes,
        install_size_bytes: inst_bytes,
        target_dir: target_dir.to_string_lossy().into_owned(),
        target_free_bytes: free_bytes,
        space_sufficient,
        message: if space_sufficient {
            "目标磁盘剩余空间充足，可以开始下载安装".into()
        } else {
            "目标磁盘剩余空间不足（需预留安装空间 + 512 MiB 缓冲），建议切换至 microSD 卡或清理空间后再下载".into()
        },
    })
}

#[cfg(not(target_os = "linux"))]
pub fn inspect_epic_game_size(
    _db: &Database,
    app_name: &str,
    _install_base_dir: Option<&str>,
    _with_dlcs: bool,
) -> CoreResult<EpicGameSizeInfo> {
    let _ = validate_epic_app_name(app_name)?;
    Err(CoreError::UnsupportedPlatform(
        "查询 Epic 游戏体积仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

#[cfg(target_os = "linux")]
fn run_streaming_legendary_task(
    mut cmd: std::process::Command,
    app_name: &str,
    app_title: &str,
    operation: &str,
) -> CoreResult<()> {
    use std::io::BufReader;

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("启动 Legendary 进程失败：{}", e)))?;

    *game_active_pid_lock().lock() = Some(child.id());

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let op_owned = operation.to_string();
    let title_owned = app_title.to_string();

    let handle_stream = |stream: Option<Box<dyn Read + Send>>,
                         op_label: String,
                         title_label: String|
     -> std::thread::JoinHandle<Vec<String>> {
        std::thread::spawn(move || -> Vec<String> {
            let mut tail_lines: Vec<String> = Vec::new();
            let Some(reader_src) = stream else {
                return tail_lines;
            };
            let mut reader = BufReader::new(reader_src);
            let mut buf = [0u8; 4096];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for &b in &buf[..n] {
                            if b == b'\n' || b == b'\r' {
                                if !pending.is_empty() {
                                    let line = String::from_utf8_lossy(&pending).into_owned();
                                    pending.clear();
                                    apply_progress_line_to_global(&line, &op_label, &title_label);
                                    if tail_lines.len() >= 25 {
                                        tail_lines.remove(0);
                                    }
                                    tail_lines.push(line);
                                }
                            } else if pending.len() < 4096 {
                                pending.push(b);
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            if !pending.is_empty() {
                let line = String::from_utf8_lossy(&pending).into_owned();
                apply_progress_line_to_global(&line, &op_label, &title_label);
                tail_lines.push(line);
            }
            tail_lines
        })
    };

    let h_out = handle_stream(
        stdout.map(|s| Box::new(s) as Box<dyn Read + Send>),
        op_owned.clone(),
        title_owned.clone(),
    );
    let h_err = handle_stream(
        stderr.map(|s| Box::new(s) as Box<dyn Read + Send>),
        op_owned,
        title_owned,
    );

    let status = child
        .wait()
        .map_err(|e| CoreError::CommandFailed(format!("等待 Legendary 进程退出失败：{}", e)))?;
    *game_active_pid_lock().lock() = None;

    let out_tail = h_out.join().unwrap_or_default().join("\n");
    let err_tail = h_err.join().unwrap_or_default().join("\n");

    if game_cancel_flag().load(Ordering::SeqCst) {
        return Err(CoreError::InvalidInput(format!(
            "已暂停/取消 {}（{}），断点数据已保留",
            app_title, app_name
        )));
    }
    if !status.success() {
        return Err(CoreError::CommandFailed(format!(
            "{} 失败：{}",
            app_title,
            concise_legendary_error(&err_tail, &out_tail)
        )));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_progress_line_to_global(line: &str, operation: &str, app_title: &str) {
    let parsed = parse_legendary_progress_line(line);
    let mut p = game_progress_lock().lock();
    if let Some(pct) = parsed.percent {
        p.percent = pct;
    }
    if let Some(c) = parsed.current_item {
        p.current_item = c;
    }
    if let Some(t) = parsed.total_items {
        p.total_items = t;
    }
    if let Some(rf) = parsed.running_for {
        p.running_for = rf;
    }
    if let Some(eta) = parsed.eta {
        p.eta = eta;
    }
    if let Some(dl) = parsed.downloaded_mib {
        p.downloaded_mib = dl;
    }
    if let Some(wr) = parsed.written_mib {
        p.written_mib = wr;
    }
    if let Some(sp) = parsed.download_speed {
        p.download_speed = sp;
    }
    if let Some(ds) = parsed.download_size_bytes {
        p.download_size_bytes = ds;
    }
    if let Some(is) = parsed.install_size_bytes {
        p.install_size_bytes = is;
    }
    if let Some(st) = parsed.stage_hint {
        p.stage = st;
    }

    let action_zh = match operation {
        "update" => "更新",
        "verify" => "校验修复",
        "sync_saves" => "同步云存档",
        _ => "下载安装",
    };
    if p.percent > 0.0 {
        let speed_part = if p.download_speed.is_empty() {
            String::new()
        } else {
            format!(" · {}", p.download_speed)
        };
        let eta_part = if p.eta.is_empty() {
            String::new()
        } else {
            format!(" · 剩余 {}", p.eta)
        };
        p.message = format!(
            "正在{}《{}》：{:.1}%{}{}",
            action_zh, app_title, p.percent, speed_part, eta_part
        );
    }
}

/// Start downloading & installing an Epic game in the background (with optional auto-sync to Steam!).
#[cfg(target_os = "linux")]
pub fn start_epic_game_install(
    db: std::sync::Arc<Database>,
    req: EpicInstallGameReq,
) -> CoreResult<EpicActionResult> {
    let valid_app = validate_epic_app_name(&req.app_name)?;
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let cfg = load_epic_config(&db);

    if !epic_legendary_bin_path(&data_dir).is_file() {
        return Err(CoreError::NotFound("请先安装开源 Epic 引擎 (Legendary)".into()));
    }
    if read_legendary_user_identity(&epic_legendary_config_dir(&data_dir)).is_none() {
        return Err(CoreError::InvalidInput("请先登录 Epic 账号后再下载游戏".into()));
    }

    let base_dir = if let Some(ref custom) = req.install_base_dir {
        if !custom.trim().is_empty() {
            validate_epic_install_base_dir(custom, &home)?
        } else {
            cfg.install_base_dir
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or_else(|| default_epic_games_dir(&home))
        }
    } else {
        cfg.install_base_dir
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| default_epic_games_dir(&home))
    };

    // Guard against unmounted microSD/USB paths BEFORE create_dir_all (prevents writing into tmpfs!)
    let removable = discover_removable_media_dirs();
    validate_epic_removable_mount_target(&base_dir, &removable)?;
    std::fs::create_dir_all(&base_dir)?;

    let busy_guard = acquire_game_busy_guard(
        "当前已有 Epic 游戏下载或维护任务正在进行，请等待完成或先暂停当前任务",
    )?;

    let raw_title = load_library_cache(&data_dir)
        .and_then(|c| {
            c.games
                .into_iter()
                .find(|g| g.app_name == valid_app)
                .map(|g| g.app_title)
        })
        .unwrap_or_else(|| valid_app.clone());
    let zh_cache = load_zh_titles_cache(&data_dir);
    let app_title = resolve_cached_or_curated_zh_title(&raw_title, &zh_cache).unwrap_or(raw_title);

    game_cancel_flag().store(false, Ordering::SeqCst);
    {
        let mut p = game_progress_lock().lock();
        *p = EpicGameTaskProgress {
            active: true,
            app_name: valid_app.clone(),
            app_title: app_title.clone(),
            operation: "install".into(),
            stage: "preparing".into(),
            message: format!("正在准备下载《{}》至 {}…", app_title, base_dir.display()),
            ..Default::default()
        };
    }

    let title_for_msg = app_title.clone();
    std::thread::spawn(move || {
        let _guard = busy_guard;
        let download_res = (|| -> CoreResult<()> {
            let mut cmd = build_legendary_command(&data_dir)?;
            cmd.args(["install", valid_app.as_str(), "--platform", "Windows", "--base-path"])
                .arg(&base_dir)
                .arg("--yes");
            if req.with_dlcs {
                cmd.arg("--with-dlcs");
            } else {
                cmd.arg("--skip-dlcs");
            }
            run_streaming_legendary_task(cmd, &valid_app, &app_title, "install")
        })();

        match download_res {
            Ok(()) => {
                // Separate download success from post-install Steam sync so a Steam sync hiccup
                // NEVER misreports a completed multi-GB download as "下载失败".
                let mut synced_steam = false;
                let mut sync_warn: Option<String> = None;
                if req.auto_add_to_steam {
                    {
                        let mut p = game_progress_lock().lock();
                        p.stage = "syncing_steam".into();
                        p.percent = 98.0;
                        p.message =
                            format!("下载完成！正在将《{}》写入 Steam 游戏库与封面图…", app_title);
                    }
                    let sync_req = EpicSteamSyncRequest {
                        app_name: valid_app.clone(),
                        account_id: req.steam_account_id.clone(),
                        proton_tool: req.proton_tool.clone(),
                        restart_steam: req.restart_steam_after_sync,
                        sync_artwork: true,
                    };
                    match sync_epic_game_to_steam(&db, &sync_req) {
                        Ok(_) => synced_steam = true,
                        Err(e) => sync_warn = Some(e.to_string()),
                    }
                }

                let mut p = game_progress_lock().lock();
                p.active = false;
                p.stage = "done".into();
                p.percent = 100.0;
                p.error = None;
                p.completed_steam_sync = synced_steam;
                p.message = if synced_steam {
                    format!(
                        "《{}》已下载完成并添加到 Steam 游戏库，切换游戏模式即可直接打开游玩！",
                        app_title
                    )
                } else if let Some(warn) = sync_warn {
                    format!(
                        "《{}》已下载安装完成，但自动同步至 Steam 失败（{}），请点击卡片「添加到 Steam」重试",
                        app_title, warn
                    )
                } else {
                    format!(
                        "《{}》已下载安装完成，可点击「添加到 Steam」同步至游戏模式",
                        app_title
                    )
                };
            }
            Err(err) => {
                let cancelled = game_cancel_flag().load(Ordering::SeqCst);
                let mut p = game_progress_lock().lock();
                p.active = false;
                p.stage = if cancelled { "cancelled" } else { "error" }.into();
                p.error = if cancelled { None } else { Some(err.to_string()) };
                p.message = if cancelled {
                    format!("已暂停《{}》下载（下次点下载可断点续传）", app_title)
                } else {
                    format!("下载失败：{}", err)
                };
            }
        }
    });

    Ok(EpicActionResult {
        ok: true,
        message: format!("已开始下载安装《{}》", title_for_msg),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn start_epic_game_install(
    _db: std::sync::Arc<Database>,
    req: EpicInstallGameReq,
) -> CoreResult<EpicActionResult> {
    let _ = validate_epic_app_name(&req.app_name)?;
    Err(CoreError::UnsupportedPlatform(
        "下载 Epic 游戏仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Start updating or verifying/repairing an already-installed Epic game in the background.
#[cfg(target_os = "linux")]
pub fn start_epic_game_maintenance(app_name: &str, mode: &str) -> CoreResult<EpicActionResult> {
    let valid_app = validate_epic_app_name(app_name)?;
    if !matches!(mode, "update" | "verify") {
        return Err(CoreError::InvalidInput("维护模式仅支持 update 或 verify".into()));
    }
    let data_dir = resolve_data_dir();
    let installed_map = load_installed_map(&epic_legendary_config_dir(&data_dir));
    let inst = installed_map.get(&valid_app).ok_or_else(|| {
        CoreError::NotFound(format!("游戏 '{}' 当前未安装，无法执行维护操作", valid_app))
    })?;
    let inst_dir = Path::new(&inst.install_path);
    validate_epic_removable_mount_target(inst_dir, &discover_removable_media_dirs())?;
    if !inst_dir.is_dir() {
        return Err(CoreError::NotFound(format!(
            "游戏安装目录不存在（可能已移动或外置存储未挂载）：{}",
            inst.install_path
        )));
    }

    let busy_guard = acquire_game_busy_guard("已有 Epic 下载或维护任务运行中")?;

    let zh_cache = load_zh_titles_cache(&data_dir);
    let app_title = resolve_cached_or_curated_zh_title(&inst.title, &zh_cache)
        .unwrap_or_else(|| inst.title.clone());

    let mode_owned = mode.to_string();
    let label = if mode == "update" { "更新" } else { "校验修复" };

    game_cancel_flag().store(false, Ordering::SeqCst);
    {
        let mut p = game_progress_lock().lock();
        *p = EpicGameTaskProgress {
            active: true,
            app_name: valid_app.clone(),
            app_title: app_title.clone(),
            operation: mode_owned.clone(),
            stage: "preparing".into(),
            message: format!("正在{}《{}》…", label, app_title),
            ..Default::default()
        };
    }

    let title_msg = app_title.clone();
    std::thread::spawn(move || {
        let _guard = busy_guard;
        let work = (|| -> CoreResult<()> {
            let mut cmd = build_legendary_command(&data_dir)?;
            if mode_owned == "update" {
                cmd.args(["install", valid_app.as_str(), "--update-only", "--yes"]);
            } else {
                cmd.args(["install", valid_app.as_str(), "--repair", "--yes"]);
            }
            run_streaming_legendary_task(cmd, &valid_app, &app_title, &mode_owned)
        })();

        match work {
            Ok(()) => {
                let mut p = game_progress_lock().lock();
                p.active = false;
                p.stage = "done".into();
                p.percent = 100.0;
                p.error = None;
                p.message = format!("《{}》{}完成", app_title, label);
            }
            Err(err) => {
                let cancelled = game_cancel_flag().load(Ordering::SeqCst);
                let mut p = game_progress_lock().lock();
                p.active = false;
                p.stage = if cancelled { "cancelled" } else { "error" }.into();
                p.error = if cancelled { None } else { Some(err.to_string()) };
                p.message = if cancelled {
                    format!("已取消《{}》{}", app_title, label)
                } else {
                    format!("{}失败：{}", label, err)
                };
            }
        }
    });

    Ok(EpicActionResult {
        ok: true,
        message: format!("已开始{}《{}》", label, title_msg),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn start_epic_game_maintenance(app_name: &str, _mode: &str) -> CoreResult<EpicActionResult> {
    let _ = validate_epic_app_name(app_name)?;
    Err(CoreError::UnsupportedPlatform(
        "维护 Epic 游戏仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Sync Epic cloud saves for a game using its Steam Proton `compatdata/<appid>/pfx` prefix.
#[cfg(target_os = "linux")]
pub fn sync_epic_game_saves(
    db: &Database,
    app_name: &str,
    account_id: Option<&str>,
) -> CoreResult<EpicActionResult> {
    let valid_app = validate_epic_app_name(app_name)?;
    let data_dir = resolve_data_dir();
    let home = resolve_home_dir();
    let ov = inspect_epic_hub(db, account_id);
    let game = ov
        .games
        .iter()
        .find(|g| g.app_name == valid_app)
        .ok_or_else(|| CoreError::NotFound(format!("未找到游戏 '{}'", valid_app)))?;

    let display_title = game
        .zh_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&game.app_title);

    if !game.installed {
        return Err(CoreError::InvalidInput(format!(
            "《{}》尚未下载安装，无法同步云存档",
            display_title
        )));
    }

    let appid = game.steam_appid_u32.ok_or_else(|| {
        CoreError::InvalidInput(format!(
            "请先将《{}》添加到 Steam 游戏库并启动一次初始化 Proton 前缀，再同步 Epic 云存档（避免误写入 ~/.wine）",
            display_title
        ))
    })?;

    // Probe primary Steam root FIRST, then all discovered Steam libraries for `compatdata/<appid>/pfx`
    let mut candidate_roots: Vec<PathBuf> = Vec::new();
    if let Some(root) = find_primary_steam_root(&home) {
        candidate_roots.push(root);
    }
    for lib in discover_steam_libraries(&home) {
        if !candidate_roots.contains(&lib) {
            candidate_roots.push(lib);
        }
    }

    let pfx_dir = candidate_roots
        .iter()
        .map(|root| {
            root.join("steamapps/compatdata")
                .join(appid.to_string())
                .join("pfx")
        })
        .find(|pfx| pfx.is_dir() && ensure_not_symlink(pfx).is_ok())
        .ok_or_else(|| {
            CoreError::NotFound(format!(
                "尚未检测到《{}》的 Steam Proton 前缀目录（compatdata/{}/pfx）。请先通过 Steam 启动一次该游戏以初始化前缀，再同步 Epic 云存档（避免误同步至 ~/.wine）",
                display_title, appid
            ))
        })?;

    let mut cmd = build_legendary_command(&data_dir)?;
    cmd.args(["sync-saves", valid_app.as_str(), "--yes"]);
    cmd.env("WINEPREFIX", &pfx_dir);

    let out = run_command_with_timeout(cmd, Duration::from_secs(60))
        .map_err(|e| CoreError::CommandFailed(format!("同步云存档超时或失败：{}", e)))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        return Err(CoreError::CommandFailed(format!(
            "同步《{}》云存档失败：{}",
            display_title,
            concise_legendary_error(&stderr, &stdout)
        )));
    }

    Ok(EpicActionResult {
        ok: true,
        message: summarize_cloud_save_sync_output(display_title, &stdout, &stderr),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn sync_epic_game_saves(
    _db: &Database,
    app_name: &str,
    _account_id: Option<&str>,
) -> CoreResult<EpicActionResult> {
    let _ = validate_epic_app_name(app_name)?;
    Err(CoreError::UnsupportedPlatform(
        "同步 Epic 云存档仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Uninstall an Epic game via Legendary and optionally remove its Steam shortcut & Grid artwork.
#[cfg(target_os = "linux")]
pub fn uninstall_epic_game(
    db: &Database,
    app_name: &str,
    remove_steam_shortcut: bool,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<EpicActionResult> {
    let valid_app = validate_epic_app_name(app_name)?;
    let _busy_guard = acquire_game_busy_guard(
        "当前有 Epic 下载或维护任务正在进行，请先等待完成或暂停后再卸载",
    )?;

    let data_dir = resolve_data_dir();
    let mut cmd = build_legendary_command(&data_dir)?;
    cmd.args(["uninstall", valid_app.as_str(), "--yes"]);
    let out = run_command_with_timeout(cmd, Duration::from_secs(120))
        .map_err(|e| CoreError::CommandFailed(format!("卸载游戏超时或失败：{}", e)))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(CoreError::CommandFailed(format!(
            "卸载游戏失败：{}",
            concise_legendary_error(&stderr, &stdout)
        )));
    }

    let mut note = "已卸载游戏文件".to_string();
    if remove_steam_shortcut {
        if let Ok(r) = remove_epic_game_from_steam(db, &valid_app, account_id, restart_steam) {
            note = format!("{}，{}", note, r.message);
        }
    }

    Ok(EpicActionResult {
        ok: true,
        message: note,
    })
}

#[cfg(not(target_os = "linux"))]
pub fn uninstall_epic_game(
    _db: &Database,
    app_name: &str,
    _remove_steam_shortcut: bool,
    _account_id: Option<&str>,
    _restart_steam: bool,
) -> CoreResult<EpicActionResult> {
    let _ = validate_epic_app_name(app_name)?;
    Err(CoreError::UnsupportedPlatform(
        "卸载 Epic 游戏仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

// ==================== Steam Library Integration (Shortcuts + Proton + Grid Covers) ====================

fn select_steam_account(
    steam_root: &Path,
    requested_account_id: Option<&str>,
) -> CoreResult<SteamAccountInfo> {
    let accounts = discover_steam_accounts(steam_root);
    if accounts.is_empty() {
        return Err(CoreError::NotFound(
            "未发现 Steam 账号目录，请先在桌面或游戏模式登录一次 Steam".into(),
        ));
    }
    if let Some(req) = requested_account_id.map(str::trim).filter(|s| !s.is_empty()) {
        accounts
            .into_iter()
            .find(|a| a.account_id == req)
            .ok_or_else(|| CoreError::NotFound(format!("未找到 Steam 账号 ID: {}", req)))
    } else {
        accounts
            .iter()
            .find(|a| a.most_recent)
            .cloned()
            .or_else(|| accounts.into_iter().next())
            .ok_or_else(|| CoreError::NotFound("未找到可用的 Steam 账号".into()))
    }
}

/// Pure testable core: sync an installed Epic game into Steam `shortcuts.vdf`, `config.vdf`
/// (`CompatToolMapping`), and Steam `config/grid/` artwork without touching global host Steam.
#[allow(clippy::too_many_arguments)]
pub fn sync_epic_game_to_steam_with_roots(
    db: &Database,
    home_dir: &Path,
    data_dir: &Path,
    removable_dirs: &[PathBuf],
    steam_libraries: &[PathBuf],
    req: &EpicSteamSyncRequest,
    portrait_art_bytes: Option<&[u8]>,
    landscape_art_bytes: Option<&[u8]>,
    hero_art_bytes: Option<&[u8]>,
    logo_art_bytes: Option<&[u8]>,
) -> CoreResult<EpicSteamSyncResult> {
    let valid_app = validate_epic_app_name(&req.app_name)?;
    let cfg_dir = epic_legendary_config_dir(data_dir);
    let installed_map = load_installed_map(&cfg_dir);
    let inst = installed_map.get(&valid_app).ok_or_else(|| {
        CoreError::NotFound(format!("游戏 '{}' 尚未下载安装，无法添加到 Steam", valid_app))
    })?;

    let exe_path = resolve_installed_epic_executable(&inst.install_path, &inst.executable)
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            CoreError::NotFound(format!(
                "未在安装目录找到游戏可执行文件：{}/{}",
                inst.install_path, inst.executable
            ))
        })?;

    let steam_root = find_primary_steam_root(home_dir)
        .ok_or_else(|| CoreError::NotFound("未检测到 Steam 安装目录".into()))?;
    let account = select_steam_account(&steam_root, req.account_id.as_deref())?;
    let proton_tools = discover_proton_tools(home_dir, Some(&steam_root), steam_libraries);

    let chosen_proton = req
        .proton_tool
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| recommend_epic_proton_tool(&proton_tools));

    let wrapper = ensure_epic_wrapper_script(data_dir)?;
    let launch_options = build_epic_steam_launch_options(
        &wrapper,
        &valid_app,
        Path::new(&inst.install_path),
        removable_dirs,
    )?;

    let mut cfg = load_epic_config(db);
    let shortcuts_path = PathBuf::from(&account.shortcuts_vdf_path);
    let grid_dir = steam_grid_dir_for_shortcuts(&shortcuts_path);

    let zh_cache = load_zh_titles_cache(data_dir);
    let catalog_title = load_library_cache(data_dir)
        .and_then(|c| {
            c.games
                .into_iter()
                .find(|g| g.app_name == valid_app)
                .map(|g| g.app_title)
        })
        .filter(|s| !s.trim().is_empty());
    let base_title = catalog_title.as_deref().unwrap_or(&inst.title);
    let display_title = resolve_cached_or_curated_zh_title(base_title, &zh_cache)
        .or_else(|| resolve_cached_or_curated_zh_title(&inst.title, &zh_cache))
        .unwrap_or_else(|| base_title.to_string());

    let exe_str = exe_path.to_string_lossy().into_owned();
    let existing_shortcuts = read_shortcuts_file(&shortcuts_path).unwrap_or_default();
    let tracked_appid = cfg
        .steam_shortcuts
        .get(&valid_app)
        .filter(|r| r.account_id == account.account_id)
        .map(|r| r.appid_u32)
        .filter(|aid| existing_shortcuts.iter().any(|s| s.appid_u32 == *aid));
    let needle_launch = format!("\"{}\" -- %command%", valid_app);
    let candidate_appid = compute_shortcut_appid(&exe_str, &display_title);

    let matched_existing_appid = tracked_appid.or_else(|| {
        existing_shortcuts
            .iter()
            .find(|s| {
                s.appid_u32 == candidate_appid
                    || s.launch_options.contains(&needle_launch)
                    || (s.exe_unquoted.eq_ignore_ascii_case(&exe_str)
                        && s.app_name.eq_ignore_ascii_case(&display_title))
            })
            .map(|s| s.appid_u32)
    });
    let target_appid_u32 = matched_existing_appid.unwrap_or(candidate_appid);

    // Write Steam Grid artwork FIRST using the deterministic `target_appid_u32` so we can write
    // `shortcuts.vdf` STRICTLY ONCE (preserving the true pre-sync `.lindeck.bak` backup!).
    let mut icon_path_for_vdf: Option<String> = None;
    let mut artwork_files_written = 0usize;
    let write_all_art = |appid: u32, icon_out: &mut Option<String>| -> usize {
        let mut count = 0usize;
        if let Some(ref gd) = grid_dir {
            if let Some(p_bytes) = portrait_art_bytes {
                if detect_steam_grid_image_ext(p_bytes).is_some() {
                    if write_steam_grid_artwork_file(gd, appid, SteamGridSlot::Portrait, p_bytes).is_ok() {
                        count += 1;
                    }
                    if let Ok(icon_p) =
                        write_steam_grid_artwork_file(gd, appid, SteamGridSlot::Icon, p_bytes)
                    {
                        count += 1;
                        *icon_out = Some(icon_p.to_string_lossy().into_owned());
                    }
                }
            }
            if let Some(w_bytes) = landscape_art_bytes {
                if detect_steam_grid_image_ext(w_bytes).is_some()
                    && write_steam_grid_artwork_file(gd, appid, SteamGridSlot::Landscape, w_bytes)
                        .is_ok()
                {
                    count += 1;
                }
            }
            if let Some(h_bytes) = hero_art_bytes.or(landscape_art_bytes) {
                if detect_steam_grid_image_ext(h_bytes).is_some()
                    && write_steam_grid_artwork_file(gd, appid, SteamGridSlot::Hero, h_bytes)
                        .is_ok()
                {
                    count += 1;
                }
            }
            if let Some(l_bytes) = logo_art_bytes {
                if detect_steam_grid_image_ext(l_bytes).is_some()
                    && write_steam_grid_artwork_file(gd, appid, SteamGridSlot::Logo, l_bytes)
                        .is_ok()
                {
                    count += 1;
                }
            }
        }
        count
    };

    if req.sync_artwork {
        artwork_files_written = write_all_art(target_appid_u32, &mut icon_path_for_vdf);
    }

    let params = UpsertShortcutParams {
        existing_appid_u32: matched_existing_appid,
        app_name: display_title.clone(),
        exe: exe_str,
        start_dir: inst.install_path.clone(),
        icon: icon_path_for_vdf,
        launch_options: Some(launch_options),
        allow_desktop_config: true,
        allow_overlay: true,
        tags: vec!["LinDeck".into(), "Epic Games".into()],
    };

    let entry = upsert_shortcut_file(&shortcuts_path, &params)?;

    // Safety fallback if Steam VDF matched a different AppID unexpectedly
    if req.sync_artwork && entry.appid_u32 != target_appid_u32 {
        let mut fallback_icon = None;
        artwork_files_written = write_all_art(entry.appid_u32, &mut fallback_icon);
    }

    // Bind Proton compatibility tool in `config/config.vdf`
    let config_vdf = steam_root.join("config/config.vdf");
    upsert_compat_tool_mapping_file(&config_vdf, entry.appid_u32, &chosen_proton)?;

    // Persist record in SQLite
    cfg.managed_steam_account_id = Some(account.account_id.clone());
    cfg.steam_shortcuts.insert(
        valid_app.clone(),
        EpicSteamShortcutRecord {
            appid_u32: entry.appid_u32,
            account_id: account.account_id,
            proton_tool: chosen_proton.clone(),
            added_at: Utc::now().to_rfc3339(),
            artwork_synced: artwork_files_written > 0,
        },
    );
    save_epic_config(db, &cfg)?;

    let steam_uri = format!("steam://rungameid/{}", entry.rungameid);
    Ok(EpicSteamSyncResult {
        app_name: valid_app,
        app_title: display_title.clone(),
        appid_u32: entry.appid_u32,
        rungameid: entry.rungameid,
        steam_uri,
        proton_tool: chosen_proton.clone(),
        artwork_files_written,
        steam_restarted: false,
        message: format!(
            "已将《{}》添加到 Steam 游戏库（Proton: {}，写入 {} 项封面素材）",
            display_title, chosen_proton, artwork_files_written
        ),
    })
}

/// Load locally cached Steam-compatible (JPEG/PNG) artwork or download fresh JPEG/PNG assets from
/// Epic CDN + Steam CDN fallbacks (`portrait`, `landscape`, `hero`, `logo`).
/// Strictly ignores legacy `.webp` files that Steam Gaming Mode cannot render.
fn load_or_download_artwork_for_steam(
    data_dir: &Path,
    app_name: &str,
) -> (
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
) {
    let covers_dir = epic_covers_dir(data_dir);
    let cfg_dir = epic_legendary_config_dir(data_dir);
    let cache = load_library_cache(data_dir);
    let installed_map = load_installed_map(&cfg_dir);
    let entry = cache.and_then(|c| c.games.into_iter().find(|g| g.app_name == app_name));
    let raw_title = entry
        .as_ref()
        .map(|g| g.app_title.clone())
        .or_else(|| installed_map.get(app_name).map(|i| i.title.clone()))
        .unwrap_or_else(|| app_name.to_string());

    let (meta_tall, meta_wide, meta_logo) =
        load_key_images_from_legendary_meta_file(&cfg_dir, app_name);
    let tall_url = entry
        .as_ref()
        .and_then(|g| g.cover_tall_url.clone())
        .or(meta_tall);
    let wide_url = entry
        .as_ref()
        .and_then(|g| g.cover_wide_url.clone())
        .or(meta_wide);
    let logo_url = entry
        .as_ref()
        .and_then(|g| g.cover_logo_url.clone())
        .or(meta_logo);

    let read_steam_bytes = |path: PathBuf| -> Option<Vec<u8>> {
        let bytes = std::fs::read(&path).ok()?;
        if detect_steam_grid_image_ext(&bytes).is_some() {
            Some(bytes)
        } else {
            None
        }
    };

    let fetch_slot = |suffix: &str, url: Option<&str>| -> Option<Vec<u8>> {
        // Strictly ignore `.webp` on disk so Steam Grid artwork is never dropped!
        if let Some(existing) = find_local_steam_cover_file(&covers_dir, app_name, suffix) {
            if let Some(bytes) = read_steam_bytes(existing) {
                return Some(bytes);
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(u) = url {
                if let Ok(p) = download_and_cache_epic_image(&covers_dir, app_name, suffix, u, true)
                {
                    return read_steam_bytes(p);
                }
            }
            None
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = url;
            None
        }
    };

    #[allow(unused_mut)]
    let mut tall = fetch_slot("tall", tall_url.as_deref());
    #[allow(unused_mut)]
    let mut wide = fetch_slot("wide", wide_url.as_deref());
    #[allow(unused_mut)]
    let mut hero =
        find_local_steam_cover_file(&covers_dir, app_name, "hero").and_then(read_steam_bytes);
    #[allow(unused_mut)]
    let mut logo = fetch_slot("logo", logo_url.as_deref());

    // Steam CDN fallback whenever any key Steam Grid slot (portrait / landscape / hero / logo) is missing
    #[cfg(target_os = "linux")]
    if tall.is_none() || wide.is_none() || hero.is_none() || logo.is_none() {
        let mut zh_cache = load_zh_titles_cache(data_dir);
        let mut steam_appid = lookup_cached_steam_appid(&raw_title, &zh_cache);
        if steam_appid.is_none() {
            if let Some(found) = lookup_steam_appid_online(&raw_title) {
                steam_appid = Some(found);
                let key = normalize_game_title_key(&raw_title);
                let existing_zh = resolve_cached_or_curated_zh_title(&raw_title, &zh_cache);
                zh_cache
                    .entries
                    .entry(key)
                    .and_modify(|e| {
                        e.steam_appid = Some(found);
                        if e.zh_title.is_none() {
                            e.zh_title = existing_zh.clone();
                        }
                    })
                    .or_insert_with(|| crate::core::epic_zh_titles::EpicZhTitleCacheEntry {
                        zh_title: existing_zh.clone(),
                        steam_appid: Some(found),
                        source: if existing_zh.is_some() {
                            "curated".into()
                        } else {
                            "none".into()
                        },
                        checked_at: Utc::now().to_rfc3339(),
                    });
                let _ = save_zh_titles_cache(data_dir, &zh_cache);
            }
        }
        if let Some(aid) = steam_appid {
            if tall.is_none() {
                for url in [
                    format!(
                        "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900_2x.jpg",
                        aid
                    ),
                    format!(
                        "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg",
                        aid
                    ),
                ] {
                    if let Some(bytes) = fetch_slot("tall", Some(&url)) {
                        tall = Some(bytes);
                        break;
                    }
                }
            }
            if wide.is_none() {
                let url = format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/header.jpg",
                    aid
                );
                wide = fetch_slot("wide", Some(&url));
            }
            if hero.is_none() {
                let url = format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_hero.jpg",
                    aid
                );
                hero = fetch_slot("hero", Some(&url));
            }
            if logo.is_none() {
                let url = format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/logo.png",
                    aid
                );
                logo = fetch_slot("logo", Some(&url));
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = &raw_title;

    let final_tall = tall.or_else(|| wide.clone());
    let final_wide = wide.or_else(|| hero.clone()).or_else(|| final_tall.clone());
    let final_hero = hero.or_else(|| final_wide.clone());
    (final_tall, final_wide, final_hero, logo)
}

/// Sync a single installed Epic game to Steam (gracefully shutting down & restarting Steam if requested).
pub fn sync_epic_game_to_steam(
    db: &Database,
    req: &EpicSteamSyncRequest,
) -> CoreResult<EpicSteamSyncResult> {
    let valid_app = validate_epic_app_name(&req.app_name)?;
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let removable = discover_removable_media_dirs();
    let steam_libs = discover_steam_libraries(&home);

    // Fetch cover artwork BEFORE stopping Steam so Steam downtime is minimal (~1s)!
    let (tall, wide, hero, logo) = if req.sync_artwork {
        load_or_download_artwork_for_steam(&data_dir, &valid_app)
    } else {
        (None, None, None, None)
    };

    let mut steam_was_stopped = false;
    if req.restart_steam && is_steam_running(&home) {
        steam_was_stopped = shutdown_steam_gracefully(&home, 10_000)?;
    }

    let mut res = sync_epic_game_to_steam_with_roots(
        db,
        &home,
        &data_dir,
        &removable,
        &steam_libs,
        req,
        tall.as_deref(),
        wide.as_deref(),
        hero.as_deref(),
        logo.as_deref(),
    );

    if steam_was_stopped {
        let _ = relaunch_steam_silent();
        if let Ok(ref mut ok_res) = res {
            ok_res.steam_restarted = true;
            ok_res.message.push_str("，并已重启 Steam 生效");
        }
    }

    res
}

/// Batch-sync ALL installed Epic games into Steam + Grid artwork, restarting Steam only once.
pub fn sync_all_installed_epic_to_steam(
    db: &Database,
    account_id: Option<&str>,
    proton_tool: Option<&str>,
    restart_steam: bool,
) -> CoreResult<EpicBatchSteamSyncResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let removable = discover_removable_media_dirs();
    let steam_libs = discover_steam_libraries(&home);
    let installed_map = load_installed_map(&epic_legendary_config_dir(&data_dir));

    if installed_map.is_empty() {
        return Err(CoreError::NotFound("当前还没有已下载安装的 Epic 游戏".into()));
    }

    // Pre-fetch all covers in parallel (up to 4 workers) while Steam is still running
    type SteamArtQuad = (
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
    );
    let app_names: Vec<String> = installed_map.keys().cloned().collect();
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let artworks_mutex = Mutex::new(HashMap::<String, SteamArtQuad>::with_capacity(
        app_names.len(),
    ));
    let worker_count = app_names.len().min(4).max(1);
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let names_ref = &app_names;
            let idx_ref = &next_idx;
            let map_ref = &artworks_mutex;
            let data_ref = &data_dir;
            scope.spawn(move || loop {
                let idx = idx_ref.fetch_add(1, Ordering::Relaxed);
                let Some(name) = names_ref.get(idx) else {
                    break;
                };
                let art = load_or_download_artwork_for_steam(data_ref, name);
                map_ref.lock().insert(name.clone(), art);
            });
        }
    });
    let artworks = artworks_mutex.into_inner();

    let mut steam_was_stopped = false;
    if restart_steam && is_steam_running(&home) {
        steam_was_stopped = shutdown_steam_gracefully(&home, 10_000)?;
    }

    let mut synced_count = 0usize;
    let mut artwork_files_written = 0usize;
    let mut failed_games = Vec::new();

    for (app_name, rec) in &installed_map {
        let req = EpicSteamSyncRequest {
            app_name: app_name.clone(),
            account_id: account_id.map(ToString::to_string),
            proton_tool: proton_tool.map(ToString::to_string),
            restart_steam: false,
            sync_artwork: true,
        };
        let (tall, wide, hero, logo) = artworks
            .get(app_name)
            .map(|(t, w, h, l)| (t.as_deref(), w.as_deref(), h.as_deref(), l.as_deref()))
            .unwrap_or((None, None, None, None));

        match sync_epic_game_to_steam_with_roots(
            db,
            &home,
            &data_dir,
            &removable,
            &steam_libs,
            &req,
            tall,
            wide,
            hero,
            logo,
        ) {
            Ok(r) => {
                synced_count += 1;
                artwork_files_written += r.artwork_files_written;
            }
            Err(e) => {
                failed_games.push(format!("《{}》：{}", rec.title, e));
            }
        }
    }

    if steam_was_stopped {
        let _ = relaunch_steam_silent();
    }

    Ok(EpicBatchSteamSyncResult {
        synced_count,
        failed_games: failed_games.clone(),
        artwork_files_written,
        steam_restarted: steam_was_stopped,
        message: if failed_games.is_empty() {
            format!(
                "已一键将全部 {} 款已装 Epic 游戏同步到 Steam 游戏库（写入 {} 项封面素材）{}",
                synced_count,
                artwork_files_written,
                if steam_was_stopped { "并重启 Steam 生效" } else { "" }
            )
        } else {
            format!(
                "已同步 {} 款游戏，{} 款失败",
                synced_count,
                failed_games.len()
            )
        },
    })
}

/// Pure testable core: remove an Epic game's Steam shortcut, `CompatToolMapping`, and Grid artwork.
pub fn remove_epic_game_from_steam_with_roots(
    db: &Database,
    home_dir: &Path,
    app_name: &str,
    account_id: Option<&str>,
) -> CoreResult<EpicActionResult> {
    let valid_app = validate_epic_app_name(app_name)?;
    let steam_root = find_primary_steam_root(home_dir)
        .ok_or_else(|| CoreError::NotFound("未检测到 Steam 安装目录".into()))?;
    let account = select_steam_account(&steam_root, account_id)?;
    let shortcuts_path = PathBuf::from(&account.shortcuts_vdf_path);

    let mut cfg = load_epic_config(db);
    let mut target_appid = cfg
        .steam_shortcuts
        .get(&valid_app)
        .filter(|r| r.account_id == account.account_id)
        .map(|r| r.appid_u32);

    if target_appid.is_none() {
        let needle = format!("\"{}\" -- %command%", valid_app);
        if let Ok(list) = read_shortcuts_file(&shortcuts_path) {
            target_appid = list
                .into_iter()
                .find(|s| s.launch_options.contains(&needle))
                .map(|s| s.appid_u32);
        }
    }

    let mut removed_shortcut = false;
    let mut removed_artwork = 0usize;
    if let Some(appid) = target_appid {
        removed_shortcut = remove_shortcut_in_file(&shortcuts_path, appid)?;
        let config_vdf = steam_root.join("config/config.vdf");
        let _ = remove_compat_tool_mapping_file(&config_vdf, appid);
        if let Some(gd) = steam_grid_dir_for_shortcuts(&shortcuts_path) {
            removed_artwork = remove_steam_grid_artwork(&gd, appid).unwrap_or(0);
        }
    }

    cfg.steam_shortcuts.remove(&valid_app);
    save_epic_config(db, &cfg)?;

    Ok(EpicActionResult {
        ok: true,
        message: if removed_shortcut {
            format!("已从 Steam 游戏库移除快捷方式与 {} 项封面素材", removed_artwork)
        } else {
            "已清理 Epic Steam 关联记录（快捷方式此前已不存在）".into()
        },
    })
}

pub fn remove_epic_game_from_steam(
    db: &Database,
    app_name: &str,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<EpicActionResult> {
    let home = resolve_home_dir();
    let mut steam_was_stopped = false;
    if restart_steam && is_steam_running(&home) {
        steam_was_stopped = shutdown_steam_gracefully(&home, 10_000)?;
    }

    let mut res = remove_epic_game_from_steam_with_roots(db, &home, app_name, account_id);

    if steam_was_stopped {
        let _ = relaunch_steam_silent();
        if let Ok(ref mut ok_res) = res {
            ok_res.message.push_str("，并已重启 Steam 生效");
        }
    }
    res
}

/// Launch a synced Epic game directly through Steam (`steam://rungameid/<id>`).
pub fn launch_epic_game_via_steam(
    db: &Database,
    app_name: &str,
    account_id: Option<&str>,
) -> CoreResult<EpicActionResult> {
    let valid_app = validate_epic_app_name(app_name)?;
    let ov = inspect_epic_hub(db, account_id);
    let game = ov
        .games
        .iter()
        .find(|g| g.app_name == valid_app)
        .ok_or_else(|| CoreError::NotFound(format!("未找到 Epic 游戏 '{}'", valid_app)))?;
    let display_title = game
        .zh_title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&game.app_title);
    let rungameid = game.steam_rungameid.ok_or_else(|| {
        CoreError::InvalidInput(format!(
            "《{}》尚未添加到 Steam 游戏库，请先点击「添加到 Steam」",
            display_title
        ))
    })?;
    let uri = launch_steam_rungameid(rungameid)?;
    Ok(EpicActionResult {
        ok: true,
        message: format!("已通过 Steam 启动《{}》（{}）", display_title, uri),
    })
}

// ==================== Settings, Folder Picker & File Manager Reveal ====================

pub fn update_epic_settings(
    db: &Database,
    req: &EpicSettingsUpdateReq,
) -> CoreResult<EpicPersistedConfig> {
    let home = resolve_home_dir();
    let mut cfg = load_epic_config(db);
    if let Some(ref dir) = req.install_base_dir {
        let valid = validate_epic_install_base_dir(dir, &home)?;
        cfg.install_base_dir = Some(valid.to_string_lossy().into_owned());
    }
    if let Some(auto_add) = req.auto_add_to_steam {
        cfg.auto_add_to_steam = auto_add;
    }
    if let Some(ref proton) = req.preferred_proton_tool {
        let trimmed = proton.trim();
        if !trimmed.is_empty() && !trimmed.contains('\0') && !trimmed.contains('\n') {
            cfg.preferred_proton_tool = Some(trimmed.to_string());
        }
    }
    save_epic_config(db, &cfg)?;
    Ok(cfg)
}

#[cfg(target_os = "linux")]
pub fn pick_epic_install_dir(current_dir: Option<&str>) -> CoreResult<Option<String>> {
    let home = resolve_home_dir();
    let start = current_dir
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| {
            let def = default_epic_games_dir(&home);
            if def.is_dir() {
                def
            } else {
                home.clone()
            }
        });

    // Prefer KDE kdialog on SteamOS Desktop Mode, fall back to zenity
    let start_str = start.to_string_lossy().into_owned();
    let picked = if Path::new("/usr/bin/kdialog").is_file() {
        let out = host_command("/usr/bin/kdialog")
            .args([
                "--getexistingdirectory",
                start_str.as_str(),
                "--title",
                "选择 Epic 游戏安装目录（支持内置 SSD 或 microSD 卡）",
            ])
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("打开目录选择器失败：{}", e)))?;
        if !out.status.success() {
            return Ok(None);
        }
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else if Path::new("/usr/bin/zenity").is_file() {
        let filename_arg = format!("--filename={}/", start_str);
        let out = host_command("/usr/bin/zenity")
            .args([
                "--file-selection",
                "--directory",
                "--title=选择 Epic 游戏安装目录",
                filename_arg.as_str(),
            ])
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("打开目录选择器失败：{}", e)))?;
        if !out.status.success() {
            return Ok(None);
        }
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else {
        return Err(CoreError::NotFound(
            "未检测到系统图形目录选择器（kdialog/zenity），请直接选择上方 SSD / microSD 磁盘卡片".into(),
        ));
    };

    if picked.is_empty() {
        return Ok(None);
    }
    let valid = validate_epic_install_base_dir(&picked, &home)?;
    Ok(Some(valid.to_string_lossy().into_owned()))
}

#[cfg(not(target_os = "linux"))]
pub fn pick_epic_install_dir(_current_dir: Option<&str>) -> CoreResult<Option<String>> {
    Err(CoreError::UnsupportedPlatform(
        "选择安装目录仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

#[cfg(target_os = "linux")]
pub fn open_epic_folder(target: &str, app_name: Option<&str>, db: &Database) -> CoreResult<EpicActionResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let cfg = load_epic_config(db);

    let dir = match target {
        "install_base" => match cfg.install_base_dir.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(saved) => validate_epic_install_base_dir(saved, &home)?,
            None => default_epic_games_dir(&home),
        },
        "runtime" => epic_runtime_dir(&data_dir),
        "game" => {
            let valid_app = validate_epic_app_name(app_name.unwrap_or(""))?;
            let inst = load_installed_map(&epic_legendary_config_dir(&data_dir));
            let rec = inst
                .get(&valid_app)
                .ok_or_else(|| CoreError::NotFound("该游戏尚未安装".into()))?;
            validate_epic_install_base_dir(&rec.install_path, &home)?
        }
        _ => return Err(CoreError::InvalidInput("不支持的目录类型".into())),
    };

    if dir.exists() {
        ensure_not_symlink(&dir)?;
    }
    if !dir.is_dir() {
        if target == "install_base" {
            validate_epic_removable_mount_target(&dir, &discover_removable_media_dirs())?;
            std::fs::create_dir_all(&dir)?;
        } else {
            return Err(CoreError::NotFound(format!("目录不存在：{}", dir.display())));
        }
    }

    host_command("xdg-open")
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("打开目录失败：{}", e)))?;

    Ok(EpicActionResult {
        ok: true,
        message: format!("已在文件管理器打开：{}", dir.display()),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn open_epic_folder(
    _target: &str,
    _app_name: Option<&str>,
    _db: &Database,
) -> CoreResult<EpicActionResult> {
    Err(CoreError::UnsupportedPlatform(
        "打开文件管理器仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

// ==================== Pure-Rust Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn extracts_epic_auth_code_from_all_user_paste_formats() {
        let code = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

        // 1. Raw code
        assert_eq!(extract_epic_auth_code(code).unwrap(), code);

        // 2. Quoted / whitespace-padded
        assert_eq!(
            extract_epic_auth_code(&format!("  \"{}\" \n", code)).unwrap(),
            code
        );

        // 3. Full Epic JSON payload
        let full_json = format!(
            r#"{{"redirectUrl":"https://localhost/launcher/authorized?code={}","authorizationCode":"{}","sid":null}}"#,
            code, code
        );
        assert_eq!(extract_epic_auth_code(&full_json).unwrap(), code);

        // 4. Redirect URL only
        let url_only = format!("https://localhost/launcher/authorized?code={}&foo=bar", code);
        assert_eq!(extract_epic_auth_code(&url_only).unwrap(), code);

        // 5. Partial JSON snippet
        let partial = format!(r#""authorizationCode": "{}""#, code);
        assert_eq!(extract_epic_auth_code(&partial).unwrap(), code);

        // 6. Reject empty, too short, and flag/shell injection attempts
        assert!(extract_epic_auth_code("").is_err());
        assert!(extract_epic_auth_code("short123").is_err());
        assert!(extract_epic_auth_code("--delete-all-credentials").is_err());
        assert!(extract_epic_auth_code("a1b2c3d4e5f60718;rm -rf /").is_err());
    }

    #[test]
    fn validates_epic_app_name_and_cdn_and_runtime_urls() {
        assert_eq!(validate_epic_app_name("Sugar").unwrap(), "Sugar");
        assert_eq!(
            validate_epic_app_name("0a2d9f6403244d12969e11da6713137b").unwrap(),
            "0a2d9f6403244d12969e11da6713137b"
        );
        assert!(validate_epic_app_name("-flag").is_err());
        assert!(validate_epic_app_name("../escape").is_err());
        assert!(validate_epic_app_name("bad name").is_err());

        // CDN URL allowlist (including auto percent-encoding spaces in Epic CDN URLs & Steam CDN fallback)
        assert!(validate_epic_cdn_url("https://cdn1.epicgames.com/offer/abc/cover.jpg").is_ok());
        assert_eq!(
            validate_epic_cdn_url("https://cdn1.epicgames.com/offer/My Game Cover.jpg").unwrap(),
            "https://cdn1.epicgames.com/offer/My%20Game%20Cover.jpg"
        );
        assert!(validate_epic_cdn_url("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1850570/header.jpg").is_ok());
        assert!(validate_epic_cdn_url("https://static-assets-prod.epicgames.com/x.png").is_ok());
        assert!(validate_epic_cdn_url("http://cdn1.epicgames.com/insecure.jpg").is_err());
        assert!(validate_epic_cdn_url("https://evil.example.com/cover.jpg").is_err());
        assert!(validate_epic_cdn_url("https://cdn1.epicgames.com:8443/x.jpg").is_err());

        // Runtime URL allowlist
        assert!(validate_epic_runtime_download_url(
            "https://gitcode.com/alltogether/lindeck/releases/download/epic-runtimes/legendary_linux_x86_64"
        )
        .is_ok());
        assert!(validate_epic_runtime_download_url(
            "https://github.com/Heroic-Games-Launcher/legendary/releases/latest/download/legendary_linux_x86_64"
        )
        .is_ok());
        assert!(validate_epic_runtime_download_url("https://evil.org/legendary").is_err());
    }

    #[test]
    fn parses_legendary_list_json_filters_dlcs_and_selects_covers() {
        let sample = r#"
[cli] INFO: Getting game list...
[
  {
    "app_name": "Catnip",
    "app_title": "Control",
    "is_dlc": false,
    "asset_infos": {
      "Windows": {
        "namespace": "calluna",
        "catalog_item_id": "cat123",
        "build_version": "1.30.0"
      }
    },
    "metadata": {
      "developer": "Remedy Entertainment",
      "description": "Supernatural third-person action-adventure.",
      "customAttributes": {
        "CloudSaveFolder": { "type": "STRING", "value": "{AppData}/Remedy/Control" },
        "CanRunOffline": { "type": "STRING", "value": "true" }
      },
      "keyImages": [
        { "type": "DieselGameBox", "url": "https://cdn1.epicgames.com/calluna/wide.jpg" },
        { "type": "DieselGameBoxTall", "url": "https://cdn1.epicgames.com/calluna/tall.jpg" },
        { "type": "DieselGameBoxLogo", "url": "https://cdn1.epicgames.com/calluna/logo.png" }
      ]
    }
  },
  {
    "app_name": "CatnipDLC1",
    "app_title": "Control - The Foundation",
    "is_dlc": true,
    "metadata": {}
  }
]
"#;

        let games = parse_legendary_list_json(sample).unwrap();
        assert_eq!(games.len(), 1);
        let g = &games[0];
        assert_eq!(g.app_name, "Catnip");
        assert_eq!(g.app_title, "Control");
        assert_eq!(g.developer, "Remedy Entertainment");
        assert_eq!(g.build_version, "1.30.0");
        assert!(g.cloud_save_supported);
        assert!(g.can_run_offline);
        assert_eq!(
            g.cover_tall_url.as_deref(),
            Some("https://cdn1.epicgames.com/calluna/tall.jpg")
        );
        assert_eq!(
            g.cover_wide_url.as_deref(),
            Some("https://cdn1.epicgames.com/calluna/wide.jpg")
        );
        assert_eq!(
            g.cover_logo_url.as_deref(),
            Some("https://cdn1.epicgames.com/calluna/logo.png")
        );
    }

    #[test]
    fn parses_legendary_dlmanager_progress_and_size_lines() {
        let p1 = parse_legendary_progress_line(
            "[DLManager] INFO: = Progress: 87.77% (868/989), Running for 00:01:29, ETA: 00:00:12",
        );
        assert!((p1.percent.unwrap() - 87.77).abs() < 0.001);
        assert_eq!(p1.current_item, Some(868));
        assert_eq!(p1.total_items, Some(989));
        assert_eq!(p1.running_for.as_deref(), Some("00:01:29"));
        assert_eq!(p1.eta.as_deref(), Some("00:00:12"));

        let p2 = parse_legendary_progress_line(
            "[DLManager] INFO: - Downloaded: 8144.82 MiB, Written: 10441.39 MiB",
        );
        assert!((p2.downloaded_mib.unwrap() - 8144.82).abs() < 0.01);
        assert!((p2.written_mib.unwrap() - 10441.39).abs() < 0.01);

        let p3 = parse_legendary_progress_line(
            "[DLManager] INFO: + Download - 45.20 MiB/s (raw) / 51.30 MiB/s (decompressed)",
        );
        assert_eq!(p3.download_speed.as_deref(), Some("45.20 MiB/s"));

        let p4 = parse_legendary_progress_line(
            "[cli] INFO: Download size: 12.50 GiB, Install size: 25.00 GiB",
        );
        assert_eq!(p4.download_size_bytes, Some((12.5 * 1024.0 * 1024.0 * 1024.0) as u64));
        assert_eq!(p4.install_size_bytes, Some((25.0 * 1024.0 * 1024.0 * 1024.0) as u64));
    }

    #[test]
    fn builds_safe_epic_launch_options_for_ssd_and_microsd() {
        let wrapper = Path::new("/home/deck/.local/share/lindeck/runtimes/epic/launch-epic-game.sh");
        let mounts = vec![PathBuf::from("/run/media/mmcblk0p1")];

        // Internal SSD game -> no STEAM_COMPAT_MOUNTS needed
        let ssd_opts = build_epic_steam_launch_options(
            wrapper,
            "Catnip",
            Path::new("/home/deck/Games/Epic/Control"),
            &mounts,
        )
        .unwrap();
        assert_eq!(
            ssd_opts,
            "\"/home/deck/.local/share/lindeck/runtimes/epic/launch-epic-game.sh\" \"Catnip\" -- %command%"
        );

        // microSD game -> automatically prepends STEAM_COMPAT_MOUNTS=/run/media/mmcblk0p1
        let sd_opts = build_epic_steam_launch_options(
            wrapper,
            "Catnip",
            Path::new("/run/media/mmcblk0p1/Games/Epic/Control"),
            &mounts,
        )
        .unwrap();
        assert!(sd_opts.starts_with("STEAM_COMPAT_MOUNTS=/run/media/mmcblk0p1 "));
        assert!(sd_opts.contains("\"Catnip\" -- %command%"));
    }

    #[test]
    fn end_to_end_sync_and_remove_epic_game_in_steam_vdf_and_grid_artwork() {
        let root = std::env::temp_dir().join(format!("lindeck_epic_e2e_{}", Uuid::new_v4()));
        let home = root.join("home");
        let data_dir = root.join("data");
        let steam_root = home.join(".local/share/Steam");
        let user_cfg = steam_root.join("userdata/12345678/config");
        let steam_cfg = steam_root.join("config");
        std::fs::create_dir_all(&user_cfg).unwrap();
        std::fs::create_dir_all(&steam_cfg).unwrap();
        std::fs::write(
            steam_cfg.join("config.vdf"),
            "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n",
        )
        .unwrap();

        // Create fake installed Epic game
        let game_dir = home.join("Games/Epic/Control");
        std::fs::create_dir_all(&game_dir).unwrap();
        let exe_file = game_dir.join("Control.exe");
        std::fs::write(&exe_file, b"MZfake_epic_pe").unwrap();

        let leg_cfg = epic_legendary_config_dir(&data_dir);
        std::fs::create_dir_all(&leg_cfg).unwrap();
        let installed_json = serde_json::json!({
            "Catnip": {
                "app_name": "Catnip",
                "title": "Control",
                "install_path": game_dir.to_string_lossy(),
                "executable": "Control.exe",
                "version": "1.30.0",
                "install_size": 42_000_000_000u64,
                "can_run_offline": true,
                "is_dlc": false
            }
        });
        std::fs::write(
            leg_cfg.join("installed.json"),
            serde_json::to_vec_pretty(&installed_json).unwrap(),
        )
        .unwrap();

        let db = Database::open(&data_dir.join("lindeck.db")).unwrap();
        let fake_jpg = [0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
        let fake_hero = [0xFFu8, 0xD8, 0xFF, 0xE1, 0x00, 0x10, b'E', b'x', b'i', b'f'];
        let fake_png = [0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00];

        // Seed an initial shortcuts.vdf so we can prove single-write backup preservation!
        let existing_shortcuts_vdf = user_cfg.join("shortcuts.vdf");
        let seed_shortcut = upsert_shortcut_file(
            &existing_shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Existing Seed Game".into(),
                exe: "/home/deck/seed.exe".into(),
                start_dir: "/home/deck".into(),
                icon: None,
                launch_options: None,
                allow_desktop_config: true,
                allow_overlay: true,
                tags: vec![],
            },
        )
        .unwrap();
        let pre_sync_bytes = std::fs::read(&existing_shortcuts_vdf).unwrap();

        let sync_res = sync_epic_game_to_steam_with_roots(
            &db,
            &home,
            &data_dir,
            &[],
            &[steam_root.clone()],
            &EpicSteamSyncRequest {
                app_name: "Catnip".into(),
                account_id: Some("12345678".into()),
                proton_tool: Some("proton_experimental".into()),
                restart_steam: false,
                sync_artwork: true,
            },
            Some(&fake_jpg),
            Some(&fake_jpg),
            Some(&fake_hero),
            Some(&fake_png),
        )
        .unwrap();

        assert_eq!(sync_res.app_name, "Catnip");
        assert_eq!(sync_res.proton_tool, "proton_experimental");
        assert_eq!(sync_res.artwork_files_written, 5); // portrait + icon + landscape + hero + logo

        // Backup must match exact pre-sync bytes (single atomic VDF write, never clobbered!)
        let bak_path = user_cfg.join("shortcuts.vdf.lindeck.bak");
        assert_eq!(std::fs::read(&bak_path).unwrap(), pre_sync_bytes);

        // Verify shortcuts.vdf preserves seed shortcut AND has Icon set in the single write
        let shortcuts = read_shortcuts_file(&existing_shortcuts_vdf).unwrap();
        assert_eq!(shortcuts.len(), 2);
        let epic_sc = shortcuts
            .iter()
            .find(|s| s.appid_u32 == sync_res.appid_u32)
            .unwrap();
        assert_eq!(epic_sc.app_name, "控制");
        assert!(epic_sc.launch_options.contains("\"Catnip\" -- %command%"));
        assert!(epic_sc.icon.ends_with(&format!("{}_icon.jpg", sync_res.appid_u32)));
        assert!(epic_sc.tags.iter().any(|t| t == "Epic Games"));
        assert!(epic_sc.allow_desktop_config);
        assert!(epic_sc.allow_overlay);

        // Verify CompatToolMapping in config.vdf
        let compat = read_compat_tool_mapping_file(&steam_cfg.join("config.vdf"));
        assert_eq!(
            compat.get(&sync_res.appid_u32).map(|c| c.name.as_str()),
            Some("proton_experimental")
        );

        // Verify Steam Grid artwork files exist (including distinct Hero bytes)
        let grid_dir = user_cfg.join("grid");
        assert!(has_steam_grid_portrait(&grid_dir, sync_res.appid_u32));
        assert_eq!(
            std::fs::read(grid_dir.join(format!("{}_hero.jpg", sync_res.appid_u32))).unwrap(),
            fake_hero
        );
        assert!(grid_dir.join(format!("{}_logo.png", sync_res.appid_u32)).is_file());

        // Verify overview reflects installed + in_steam + artwork_synced + non-empty QR SVG
        let ov = inspect_epic_hub_with_roots(
            &db,
            &home,
            &data_dir,
            &[],
            &[steam_root.clone()],
            false,
            Some("12345678"),
        );
        assert_eq!(ov.installed_count, 1);
        assert_eq!(ov.in_steam_count, 1);
        assert!(ov.games[0].in_steam);
        assert!(ov.games[0].steam_artwork_synced);
        assert!(ov.epic_login_qr_svg.contains("<svg"));

        // Now remove from Steam and verify clean removal of Epic shortcut while preserving seed shortcut
        remove_epic_game_from_steam_with_roots(&db, &home, "Catnip", Some("12345678")).unwrap();
        let after_sc = read_shortcuts_file(&existing_shortcuts_vdf).unwrap();
        assert_eq!(after_sc.len(), 1);
        assert_eq!(after_sc[0].appid_u32, seed_shortcut.appid_u32);
        assert!(!has_steam_grid_portrait(&grid_dir, sync_res.appid_u32));
        let compat_after = read_compat_tool_mapping_file(&steam_cfg.join("config.vdf"));
        assert!(!compat_after.contains_key(&sync_res.appid_u32));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn wrapper_script_isolates_steam_env_sets_timeouts_and_redacts_logs() {
        assert!(EPIC_WRAPPER_SCRIPT.contains("env -u LD_LIBRARY_PATH -u LD_PRELOAD"));
        assert!(EPIC_WRAPPER_SCRIPT.contains("timeout \"${secs}s\""));
        assert!(EPIC_WRAPPER_SCRIPT.contains("run_with_timeout 12"));
        assert!(EPIC_WRAPPER_SCRIPT.contains("BLOCKED_EXACT"));
        assert!(EPIC_WRAPPER_SCRIPT.contains("PRESSURE_VESSEL_"));
        assert!(EPIC_WRAPPER_SCRIPT.contains("last-launch.log"));
        // Must NEVER echo raw EXTRA_ARGS (which contain Epic exchange tokens) into launch log
        assert!(!EPIC_WRAPPER_SCRIPT.contains("EXTRA_ARGS[*]}"));
        assert!(!EPIC_WRAPPER_SCRIPT.contains('\r'));
    }

    #[test]
    fn guards_unmounted_removable_media_and_ignores_webp_for_steam_grid() {
        let mounted = vec![PathBuf::from("/run/media/mmcblk0p1")];
        assert!(validate_epic_removable_mount_target(
            Path::new("/home/deck/Games/Epic"),
            &mounted
        )
        .is_ok());
        assert!(validate_epic_removable_mount_target(
            Path::new("/run/media/mmcblk0p1/Games/Epic"),
            &mounted
        )
        .is_ok());
        // Unmounted microSD card MUST be rejected before create_dir_all
        assert!(validate_epic_removable_mount_target(
            Path::new("/run/media/mmcblk0p1/Games/Epic"),
            &[]
        )
        .is_err());
        assert!(validate_epic_removable_mount_target(
            Path::new("/run/media/deck/SD2/Games/Epic"),
            &mounted
        )
        .is_err());

        // Legacy .webp cache must NEVER be selected as Steam Grid compatible cover
        let root = std::env::temp_dir().join(format!("lindeck_webp_guard_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let webp_path = root.join("Catnip_tall.webp");
        std::fs::write(&webp_path, b"RIFF\x24\x00\x00\x00WEBPVP8 ").unwrap();
        assert!(find_local_cover_file(&root, "Catnip", "tall").is_some());
        assert!(find_local_steam_cover_file(&root, "Catnip", "tall").is_none());

        let jpg_path = root.join("Catnip_tall.jpg");
        std::fs::write(&jpg_path, [0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
        assert_eq!(
            find_local_steam_cover_file(&root, "Catnip", "tall"),
            Some(jpg_path)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_qr_restores_user_json_resets_login_status_and_summarizes_cloud_saves() {
        let svg = render_epic_login_qr_svg(EPIC_OFFICIAL_LOGIN_URL);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("shape-rendering=\"crispEdges\""));
        assert!(svg.contains("<path d=\"M"));

        // Backup & restore user.json preserves identity cleanly
        let root = std::env::temp_dir().join(format!("lindeck_restore_user_{}", Uuid::new_v4()));
        let backup = br#"{"displayName":"DeckTester","account_id":"acc12345","access_token":"tok"}"#;
        restore_user_json_bytes(&root, backup).unwrap();
        let (name, aid) = read_legendary_user_identity(&root).unwrap();
        assert_eq!(name, "DeckTester");
        assert_eq!(aid.as_deref(), Some("acc12345"));
        let _ = std::fs::remove_dir_all(&root);

        // Auto-login status resets cleanly to idle on logout
        set_epic_auto_login_success(&EpicLoginResult {
            display_name: "DeckTester".into(),
            account_id: Some("acc12345".into()),
            library_count: 10,
            installed_count: 2,
            message: "ok".into(),
        });
        assert_eq!(get_epic_auto_login_status().stage, "success");
        reset_epic_auto_login_idle();
        assert_eq!(get_epic_auto_login_status().stage, "idle");
        assert!(get_epic_auto_login_status().display_name.is_none());

        // Cloud save summary parses distinct Legendary outcomes cleanly
        assert!(summarize_cloud_save_sync_output("控制", "", "[cli] INFO: Cloud saves are up to date.")
            .contains("已是最新"));
        assert!(summarize_cloud_save_sync_output("控制", "", "[cli] INFO: Uploading save files...")
            .contains("上传"));
        assert!(summarize_cloud_save_sync_output("控制", "", "[cli] INFO: Downloading save files...")
            .contains("拉取"));
        assert!(summarize_cloud_save_sync_output("控制", "", "[cli] INFO: No cloud saves found.")
            .contains("暂无"));
    }

    #[test]
    fn validates_legendary_elf64_and_python3_zipapp_executables() {
        let root = std::env::temp_dir().join(format!("lindeck_leg_fmt_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();

        // 1. Valid Heroic/Legendary Python 3 ZipApp
        let zipapp = root.join("legendary_zipapp");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"#!/usr/bin/env python3\n");
        payload.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00");
        payload.resize(2048, 0);
        payload.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        std::fs::write(&zipapp, &payload).unwrap();
        assert_eq!(
            validate_legendary_executable_file(&zipapp, 1024, 1024 * 1024).unwrap(),
            payload.len() as u64
        );

        // 2. Valid ELF64 x86_64
        let elf = root.join("legendary_elf");
        let mut elf_bytes = vec![0u8; 2048];
        elf_bytes[0..4].copy_from_slice(b"\x7fELF");
        elf_bytes[4] = 2;
        elf_bytes[5] = 1;
        elf_bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        std::fs::write(&elf, &elf_bytes).unwrap();
        assert_eq!(
            validate_legendary_executable_file(&elf, 1024, 1024 * 1024).unwrap(),
            2048
        );

        // 3. Reject HTML error page & plain bash script without ZipApp magic
        let html = root.join("error.html");
        std::fs::write(&html, b"<!DOCTYPE html><html><body>502 Bad Gateway</body></html>".repeat(50)).unwrap();
        assert!(validate_legendary_executable_file(&html, 64, 1024 * 1024).is_err());

        let plain_sh = root.join("plain.sh");
        std::fs::write(&plain_sh, b"#!/usr/bin/env python3\nprint('not a zipapp')\n".repeat(40)).unwrap();
        assert!(validate_legendary_executable_file(&plain_sh, 64, 1024 * 1024).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_auto_login_callback_url_and_diagnoses_silent_legendary_errors() {
        let code = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            extract_epic_callback_code_from_url(&format!(
                "https://localhost/lindeck-epic-callback?code={}",
                code
            ))
            .as_deref(),
            Some(code)
        );
        assert_eq!(
            extract_epic_callback_code_from_url(&format!(
                "https://localhost/launcher/authorized?code={}",
                code
            ))
            .as_deref(),
            Some(code)
        );
        // Must NOT intercept non-localhost URLs
        assert!(extract_epic_callback_code_from_url(&format!(
            "https://evil.example.com/lindeck-epic-callback?code={}",
            code
        ))
        .is_none());

        // Diagnose expired code (Legendary exit-0 silent failure)
        let expired = diagnose_epic_auth_failure(
            "[EPCAPI] ERROR: Login to EGS API failed with errorCode: errors.com.epicgames.oauth.authorization_code_not_found\n[cli] ERROR: Login attempt failed, please see log for details.",
            "",
        );
        assert!(expired.contains("已过期"));

        // Diagnose network / proxy failure
        let net = diagnose_epic_auth_failure(
            "requests.exceptions.ConnectionError: HTTPSConnectionPool(host='account-public-service-prod03.ol.epicgames.com')",
            "",
        );
        assert!(net.contains("无法连接 Epic 官方认证服务器"));

        // read_legendary_user_identity works even when displayName is null
        let root = std::env::temp_dir().join(format!("lindeck_uid_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("user.json"),
            r#"{"account_id":"abcdef1234567890","displayName":null,"access_token":"secret"}"#,
        )
        .unwrap();
        let (name, aid) = read_legendary_user_identity(&root).unwrap();
        assert!(name.contains("abcdef12"));
        assert_eq!(aid.as_deref(), Some("abcdef1234567890"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn encodes_base64_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
