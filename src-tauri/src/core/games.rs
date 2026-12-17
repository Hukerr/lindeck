//! Pure-Rust Extensible Game Hub ("游戏专区") Engine.
//!
//! Strictly official & compliant methods ONLY:
//! - Official HoYoPlay CN (`ys.mihoyo.com`), HoYoPlay Global (`genshin.hoyoverse.com`),
//!   official 《云·原神》 (`ys.mihoyo.com/cloud/`), stock Valve Proton / GE-Proton,
//!   and official Steam Non-Steam Shortcuts (`shortcuts.vdf` + `config.vdf`).
//! - ZERO anti-cheat bypasses, patches, modified DLLs, or unofficial launchers.
//! - Strictly pure Rust: ZERO Tauri runtime imports; all serde structs carry `#[serde(default)]`.

use crate::core::desktop_shortcut::DesktopShortcutResult;
use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{
    build_virtual_drives, discover_removable_media_dirs, ensure_user_writable_path,
    validate_single_entry_name,
};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::steam::{compatdata_contains_protected_game_data, discover_steam_libraries};
#[cfg(target_os = "linux")]
use crate::core::updater::{
    concise_curl_stderr, parse_http_redirect_header, split_curl_body_and_http_code,
};
use crate::core::steam_vdf::{
    compute_shortcut_rungameid, detect_sniper_runtime, discover_proton_tools,
    discover_steam_accounts, find_primary_steam_root, is_dwproton_tool_id,
    is_live_steam_env_tainted, is_steam_running, launch_steam_rungameid,
    read_compat_tool_mapping_file, read_shortcuts_file, relaunch_steam_silent,
    remove_compat_tool_mapping_file, retarget_shortcut_file, shutdown_steam_gracefully,
    trigger_steam_install_tool, upsert_compat_tool_mapping_file, upsert_shortcut_file,
    ProtonToolOption, SteamAccountInfo, SteamShortcutEntry, UpsertShortcutParams,
    STEAM_LINUX_RUNTIME_SNIPER_APPID,
};
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use subtle::ConstantTimeEq;

/// Recommended minimum free disk space for 《原神》 installation & unpacking (140 GiB).
pub const GENSHIN_REQUIRED_BYTES: u64 = 140 * 1024 * 1024 * 1024;
pub const GENSHIN_REQUIRED_GB: u64 = 140;

/// Strict HTTPS host allowlist for opening official game download/portal pages.
pub const ALLOWED_OFFICIAL_GAME_HOSTS: &[&str] = &[
    "ys.mihoyo.com",
    "genshin.hoyoverse.com",
    "www.biligame.com",
];

/// Strict HTTPS host allowlist for direct official HoYoPlay / Genshin installer downloads (every hop validated!).
pub const ALLOWED_OFFICIAL_INSTALLER_CDN_HOSTS: &[&str] = &[
    "ys-api.mihoyo.com",
    "api-takumi.mihoyo.com",
    "autopatchcn.yuanshen.com",
    "hyp-webstatic.mihoyo.com",
    "sg-public-api.hoyoverse.com",
    "download-porter.hoyoverse.com",
    "autopatchhk.yuanshen.com",
];

/// Official MiHoYo / HoYoverse download-porter endpoints (HTTP 302 -> signed official CDN `.exe`).
pub const GENSHIN_CN_OFFICIAL_PORTER_URL: &str =
    "https://ys-api.mihoyo.com/event/download_porter/link/ys_cn/official/pc_default";
pub const GENSHIN_GLOBAL_OFFICIAL_PORTER_URL: &str =
    "https://sg-public-api.hoyoverse.com/event/download_porter/link/ys_global/genshinimpactpc/default";

/// Minimum plausible size for official HoYoPlay setup `.exe` (5 MiB) to reject error pages.
#[cfg(target_os = "linux")]
const MIN_OFFICIAL_INSTALLER_BYTES: u64 = 5 * 1024 * 1024;

/// Proton microSD mount launch prefix so SteamOS external mounts (`/run/media/...`) are visible inside Wine/Proton.
pub const PROTON_MICROSD_MOUNT_PREFIX: &str = "STEAM_COMPAT_MOUNTS=/run/media/";

/// Open-source Proton runtime mirror release tag & manifest filename (published to GitCode & GitHub).
pub const PROTON_RUNTIMES_TAG: &str = "proton-runtimes";
pub const PROTON_RUNTIMES_MANIFEST_FILE: &str = "proton-runtimes.json";
pub const PROTON_MIRROR_GITCODE_REPO: &str = "alltogether/lindeck";
pub const PROTON_MIRROR_GITHUB_REPO: &str = "Hukerr/lindeck";

/// Unity 1280x800 borderless window flags so Steam Deck virtual keyboard (`Steam+X`) overlays cleanly even in Desktop Mode.
pub const UNITY_BORDERLESS_1280X800_ARGS: &str =
    "-popupwindow -screen-fullscreen 0 -screen-width 1280 -screen-height 800";

/// Supported Flatpak Chromium-family browsers for 《云·原神》 `--app=` Non-Steam shortcuts.
const CLOUD_FLATPAK_BROWSERS: &[(&str, &str)] = &[
    ("com.google.Chrome", "Google Chrome (Flatpak)"),
    ("com.microsoft.Edge", "Microsoft Edge (Flatpak)"),
    ("org.chromium.Chromium", "Chromium (Flatpak)"),
];

/// Real desktop browsers checked before calling `xdg-open` so SteamOS never silently dumps users into Discover.
#[cfg(target_os = "linux")]
const LINUX_REAL_BROWSER_BINS: &[&str] = &[
    "google-chrome-stable",
    "google-chrome",
    "microsoft-edge-stable",
    "microsoft-edge",
    "firefox",
    "chromium",
    "chromium-browser",
    "brave-browser",
    "vivaldi-stable",
];

#[cfg(target_os = "linux")]
const LINUX_REAL_FLATPAK_BROWSERS: &[&str] = &[
    "org.mozilla.firefox",
    "com.google.Chrome",
    "com.microsoft.Edge",
    "org.chromium.Chromium",
    "com.brave.Browser",
    "app.zen_browser.zen",
];

// ==================== Public Data Models (All Carry #[serde(default)]) ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompatTier {
    #[default]
    StockProtonPlayable,
    StockProtonCaveats,
    NativeSteamAvailable,
    CloudWebAlternative,
    AntiCheatBlockedOnStockProton,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameEdition {
    pub id: String,
    pub label: String,
    pub badge: String,
    pub recommended: bool,
    pub compat_tier: CompatTier,
    pub official_url: String,
    pub expected_exe_names: Vec<String>,
    pub recommended_shortcut_name: String,
    pub disk_required_gb: u64,
    pub network_note: String,
    pub summary: String,
    pub caveats: Vec<String>,
    pub supports_proton_install: bool,
    pub supports_cloud_shortcut: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameRecipe {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub featured: bool,
    pub roadmap_only: bool,
    pub compat_tier: CompatTier,
    pub compat_label: String,
    pub disk_required_gb: u64,
    pub default_edition_id: String,
    pub recommended_proton_order: Vec<String>,
    pub recommended_install_subpath: String,
    pub editions: Vec<GameEdition>,
    pub first_boot_checklist: Vec<String>,
    pub gamepad_checklist: Vec<String>,
    pub caveats: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StorageVolumeCheck {
    pub letter: String,
    pub label: String,
    pub mount_path: String,
    /// "ssd" | "microsd" | "usb"
    pub kind: String,
    pub is_removable: bool,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub meets_genshin_req: bool,
    pub recommended_linux_install_path: String,
    pub recommended_wine_install_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DetectedGameBinary {
    /// "installer" | "launcher" | "game_exe"
    pub kind: String,
    /// "cn-official" | "global" | "generic"
    pub edition_hint: String,
    pub label: String,
    pub file_name: String,
    pub path: String,
    pub parent_dir: String,
    pub size_bytes: u64,
    pub inside_compatdata: bool,
    pub recommended_shortcut_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ManagedGameShortcut {
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub app_name: String,
    pub exe_path: String,
    pub start_dir: String,
    pub launch_options: String,
    pub proton_tool: Option<String>,
    pub has_microsd_mount: bool,
    pub allow_desktop_config: bool,
    pub allow_overlay: bool,
    pub recipe_id: Option<String>,
    pub edition_id: Option<String>,
    pub is_installer_target: bool,
    pub is_cloud_shortcut: bool,
    #[serde(default)]
    pub is_native_linux: bool,
    pub desktop_shortcut_exists: bool,
    pub compatdata_exists: bool,
    pub compatdata_path: Option<String>,
    pub exe_exists: bool,
    pub proton_is_installed: bool,
    pub has_dead_microsd_mount: bool,
    pub needs_auto_repair: bool,
    pub launch_issues: Vec<String>,
    pub tags: Vec<String>,
    pub wine_borderless_applied: bool,
    pub has_borderless_window_args: bool,
    pub needs_dwproton_for_cn_genshin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudBrowserOption {
    pub app_id: String,
    pub display_name: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameHubOverview {
    pub checked_at: String,
    pub steam_root: Option<String>,
    pub steam_running: bool,
    pub accounts: Vec<SteamAccountInfo>,
    pub active_account_id: Option<String>,
    pub proton_tools: Vec<ProtonToolOption>,
    pub recommended_proton_tool: String,
    pub has_any_installed_proton: bool,
    pub has_dwproton_installed: bool,
    pub installed_dwproton_tool_id: Option<String>,
    pub installed_dwproton_display_name: Option<String>,
    pub proton_logs_file_count: u64,
    pub proton_logs_total_bytes: u64,
    pub sniper_runtime_installed: bool,
    pub sniper_entry_point: Option<String>,
    pub has_removable_storage: bool,
    pub storage_volumes: Vec<StorageVolumeCheck>,
    pub any_volume_meets_genshin_req: bool,
    pub recommended_install_volume: Option<String>,
    pub detected_installers: Vec<DetectedGameBinary>,
    pub detected_installations: Vec<DetectedGameBinary>,
    pub managed_shortcuts: Vec<ManagedGameShortcut>,
    pub cloud_browsers: Vec<CloudBrowserOption>,
    pub recipes: Vec<GameRecipe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RegisterNonSteamGameRequest {
    pub exe_path: String,
    pub app_name: String,
    pub proton_tool: String,
    pub account_id: Option<String>,
    pub recipe_id: Option<String>,
    pub edition_id: Option<String>,
    pub enable_microsd_mount: bool,
    pub extra_launch_options: Option<String>,
    pub create_desktop_shortcut: bool,
    pub restart_steam: bool,
}

impl Default for RegisterNonSteamGameRequest {
    fn default() -> Self {
        Self {
            exe_path: String::new(),
            app_name: String::new(),
            proton_tool: "proton_experimental".into(),
            account_id: None,
            recipe_id: None,
            edition_id: None,
            enable_microsd_mount: true,
            extra_launch_options: None,
            create_desktop_shortcut: false,
            restart_steam: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RegisterNonSteamGameResult {
    pub appid_u32: u32,
    pub rungameid: u64,
    pub app_name: String,
    pub exe_path: String,
    pub proton_tool: String,
    pub launch_options: String,
    pub account_id: String,
    pub shortcuts_vdf_path: String,
    pub config_vdf_path: String,
    pub steam_was_running: bool,
    pub steam_restarted: bool,
    pub needs_steam_restart: bool,
    pub desktop_shortcut_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateProtonToolResult {
    pub appid_u32: u32,
    pub proton_tool: String,
    pub config_vdf_path: String,
    pub steam_was_running: bool,
    pub steam_restarted: bool,
    pub needs_steam_restart: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LaunchGameResult {
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudShortcutResult {
    /// "steam_shortcut" | "opened_browser"
    pub mode: String,
    pub browser_app_id: Option<String>,
    pub appid_u32: Option<u32>,
    pub rungameid: Option<u64>,
    pub url: String,
    pub steam_restarted: bool,
    pub needs_steam_restart: bool,
    pub desktop_shortcut_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenOfficialUrlResult {
    pub recipe_id: String,
    pub edition_id: String,
    pub url: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameInstallerDownloadProgress {
    pub active: bool,
    pub recipe_id: String,
    pub edition_id: String,
    pub file_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bps: u64,
    /// "idle" | "resolving" | "downloading" | "verifying" | "done" | "error"
    pub stage: String,
    pub message: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DownloadOfficialInstallerResult {
    pub recipe_id: String,
    pub edition_id: String,
    pub file_name: String,
    pub file_path: String,
    pub size_bytes: u64,
    pub resolved_url: String,
    pub reused_existing: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RepairGameShortcutResult {
    pub appid_u32: u32,
    pub app_name: String,
    pub proton_tool: String,
    pub launch_options: String,
    pub fixed_items: Vec<String>,
    pub prefix_reset: bool,
    pub steam_restarted: bool,
    pub needs_steam_restart: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProtonLaunchAttempt {
    pub tool_id: String,
    pub display_name: String,
    pub used_sniper: bool,
    /// "running" | "exited_ok" | "failed"
    pub status: String,
    pub exit_code: Option<i32>,
    pub diagnosis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartProtonLaunchResult {
    pub appid_u32: u32,
    pub app_name: String,
    pub exe_path: String,
    pub launched: bool,
    pub selected_proton_tool: Option<String>,
    pub selected_proton_name: Option<String>,
    pub used_sniper_runtime: bool,
    pub pid: Option<u32>,
    pub tried_tools: Vec<ProtonLaunchAttempt>,
    pub diagnosis_summary: String,
    pub log_excerpt: String,
    pub log_path: Option<String>,
    pub needs_proton_install: bool,
    pub needs_sniper_install: bool,
    pub recommended_steam_install_appid: Option<u64>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstallSteamRuntimeResult {
    pub appid: u64,
    pub steam_uri: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProtonRuntimePartInfo {
    pub index: usize,
    pub name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub url_gitcode: String,
    pub url_github: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CommunityProtonRuntimeInfo {
    pub id: String,
    pub tool_id: String,
    pub display_name: String,
    pub dir_name: String,
    pub version: String,
    pub upstream_tag: String,
    pub archive_name: String,
    pub total_bytes: u64,
    pub sha256: String,
    pub sha512: String,
    pub upstream_repo: String,
    pub upstream_url: String,
    pub license: String,
    pub fixes_genshin_cn_mhypbase: bool,
    pub summary: String,
    pub parts: Vec<ProtonRuntimePartInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProtonRuntimeManifest {
    pub schema_version: u32,
    pub tag: String,
    pub generated_at: String,
    pub runtimes: Vec<CommunityProtonRuntimeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CommunityProtonInstallProgress {
    pub active: bool,
    pub runtime_id: String,
    pub version: String,
    pub source_used: String,
    pub part_index: usize,
    pub part_count: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bps: u64,
    /// "idle" | "fetching_manifest" | "downloading" | "verifying" | "extracting" | "binding" | "done" | "error"
    pub stage: String,
    pub message: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstallCommunityProtonResult {
    pub runtime_id: String,
    pub tool_id: String,
    pub display_name: String,
    pub version: String,
    pub install_dir: String,
    pub source_used: String,
    pub sha256_verified: bool,
    pub bound_appid_u32: Option<u32>,
    pub steam_restarted: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameCrashDiagnosis {
    pub appid_u32: u32,
    pub found_logs: bool,
    /// "none" | "genshin_cn_mhypbase_crypt32" | "hoyokprotect_c0000355" | "oom" | "x11_session_closed" | "unknown"
    pub detected_issue_code: String,
    pub summary: String,
    pub recommendation: String,
    pub recommend_install_dwproton: bool,
    pub log_files_checked: Vec<String>,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CleanProtonLogsResult {
    pub removed_files: u64,
    pub freed_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ApplyGameDisplayFixResult {
    pub appid_u32: u32,
    pub wine_borderless_written: bool,
    pub borderless_launch_options: Option<String>,
    pub steam_restarted: bool,
    pub message: String,
}

static INSTALLER_DOWNLOAD_PROGRESS: OnceLock<Mutex<GameInstallerDownloadProgress>> =
    OnceLock::new();
static PROTON_INSTALL_PROGRESS: OnceLock<Mutex<CommunityProtonInstallProgress>> = OnceLock::new();

fn installer_progress_lock() -> &'static Mutex<GameInstallerDownloadProgress> {
    INSTALLER_DOWNLOAD_PROGRESS
        .get_or_init(|| Mutex::new(GameInstallerDownloadProgress::default()))
}

fn proton_install_progress_lock() -> &'static Mutex<CommunityProtonInstallProgress> {
    PROTON_INSTALL_PROGRESS
        .get_or_init(|| Mutex::new(CommunityProtonInstallProgress::default()))
}

/// Read current in-flight official game installer download progress.
pub fn get_game_installer_download_progress() -> GameInstallerDownloadProgress {
    installer_progress_lock().lock().clone()
}

/// Read current in-flight community Proton (DW-Proton) mirror install progress.
pub fn get_community_proton_install_progress() -> CommunityProtonInstallProgress {
    proton_install_progress_lock().lock().clone()
}

// ==================== Extensible Recipe-Driven Catalog ====================

/// Build the extensible LinDeck Game Hub catalog (featured 《原神》 + generic Windows importer + honest roadmap).
pub fn build_game_catalog() -> Vec<GameRecipe> {
    vec![
        GameRecipe {
            id: "genshin-impact".into(),
            name: "《原神》".into(),
            subtitle: "官方米哈游启动器 (HoYoPlay) + 原生 Proton 合规游玩引导 · 国服官服首选".into(),
            featured: true,
            roadmap_only: false,
            compat_tier: CompatTier::StockProtonPlayable,
            compat_label: "原生 Proton 可玩（零破解）".into(),
            disk_required_gb: GENSHIN_REQUIRED_GB,
            default_edition_id: "cn-official".into(),
            recommended_proton_order: vec![
                "dwproton".into(),
                "proton_experimental".into(),
                "proton_10".into(),
                "GE-Proton".into(),
                "proton_9".into(),
            ],
            recommended_install_subpath: "Games/GenshinImpact".into(),
            editions: vec![
                GameEdition {
                    id: "cn-official".into(),
                    label: "国服官服 · 天空岛".into(),
                    badge: "推荐 · 国内直连满速".into(),
                    recommended: true,
                    compat_tier: CompatTier::StockProtonPlayable,
                    official_url: "https://ys.mihoyo.com/".into(),
                    expected_exe_names: vec!["launcher.exe".into(), "YuanShen.exe".into()],
                    recommended_shortcut_name: "原神 (国服官服)".into(),
                    disk_required_gb: GENSHIN_REQUIRED_GB,
                    network_note: "国内 Wi-Fi 直连满速下载与登录（官方国内 CDN）".into(),
                    summary: "使用官方米哈游启动器（HoYoPlay 国服版）配合开源 DW-Proton 兼容层运行（已合入上游 Wine crypt32.dll 证书排序修复，彻底根治国服约 1 分钟 mhypbase 闪退；零反作弊绕过）。Steam Deck 1280×800 中画质约 40–55 FPS，低画质可稳 60 FPS。".into(),
                    caveats: vec![
                        "国服《原神》必装开源 DW-Proton：Valve 原版 Proton（含 11 / Experimental / Hotfix）存在上游 Wine crypt32.dll 证书属性排序缺陷，会导致国服 mhypbase 约 1 分钟闪退；点击下方「一键国内直连安装 DW-Proton」即可彻底根治。".into(),
                        "游戏本体约 100–130 GB，安装与解压需预留至少 140 GB 可用空间；安装时务必改到外置路径（如 Z:\\home\\deck\\Games\\GenshinImpact），切勿装在默认 C 盘（compatdata 内）！".into(),
                        "装完后推荐日常直接切到 YuanShen.exe 在【游戏模式】游玩（Steam+X 虚拟键盘与扫码登录均完美兼容，且省下 1 GB 启动器内存）；仅每 6 周大版本更新时切回一次 launcher.exe 更新即可。".into(),
                    ],
                    supports_proton_install: true,
                    supports_cloud_shortcut: false,
                },
                GameEdition {
                    id: "cn-cloud".into(),
                    label: "《云·原神》 · 免 120 GB".into(),
                    badge: "官方云游戏 · 官服通行证".into(),
                    recommended: false,
                    compat_tier: CompatTier::CloudWebAlternative,
                    official_url: "https://ys.mihoyo.com/cloud/".into(),
                    expected_exe_names: vec![],
                    recommended_shortcut_name: "云·原神 (官方云游戏)".into(),
                    disk_required_gb: 1,
                    network_note: "仅支持官服米哈游通行证（不支持 B 服），建议 5GHz Wi-Fi 稳定网络".into(),
                    summary: "内置硬盘与 TF 卡不足 140 GB 时的官方零空间方案：一键将官方《云·原神》网页版注册为 Steam 非 Steam 快捷方式（自动调用 Chrome/Edge Flatpak 应用窗口模式）。".into(),
                    caveats: vec![
                        "官方免费时长规则：首次登录赠 5 小时（300 分钟），每日登录赠 15 分钟（累计上限 600 分钟）；大月卡「珍珠之歌」亦赠 30 天畅玩卡。".into(),
                        "Linux 浏览器原生手柄接口兼容性较弱，建议在 Steam 控制器模板选择键鼠映射；若需原生 XInput 手柄体验，可用下方「通用 Windows 导入」通过 Proton 运行约 100 MB 的官方 Windows 版《云·原神》客户端。".into(),
                    ],
                    supports_proton_install: false,
                    supports_cloud_shortcut: true,
                },
                GameEdition {
                    id: "global".into(),
                    label: "国际服 (Global)".into(),
                    badge: "HoYoPlay Global".into(),
                    recommended: false,
                    compat_tier: CompatTier::StockProtonPlayable,
                    official_url: "https://genshin.hoyoverse.com/".into(),
                    expected_exe_names: vec!["launcher.exe".into(), "GenshinImpact.exe".into()],
                    recommended_shortcut_name: "Genshin Impact (国际服)".into(),
                    disk_required_gb: GENSHIN_REQUIRED_GB,
                    network_note: "国内直连海外节点下载与登录可能较慢，需依赖用户自有合规网络环境".into(),
                    summary: "使用官方 HoYoPlay 国际服启动器与原生 Proton / GE-Proton 运行，同样推荐将游戏安装至外置目录（~/Games 或 microSD 卡）防止前缀删除丢数据。".into(),
                    caveats: vec![
                        "与国服官服账号不互通；安装解压同样需预留 140 GB 空间。".into(),
                        "安装完成后可一键将快捷方式切换为 launcher.exe 或直启 GenshinImpact.exe。".into(),
                    ],
                    supports_proton_install: true,
                    supports_cloud_shortcut: false,
                },
                GameEdition {
                    id: "cn-bilibili".into(),
                    label: "国服 B 服 · 世界树".into(),
                    badge: "原生 Proton 兼容受限".into(),
                    recommended: false,
                    compat_tier: CompatTier::StockProtonCaveats,
                    official_url: "https://www.biligame.com/detail/?id=105667".into(),
                    expected_exe_names: vec![],
                    recommended_shortcut_name: "原神 (B 服)".into(),
                    disk_required_gb: GENSHIN_REQUIRED_GB,
                    network_note: "独立服务器与 B 站账号体系，与官服（天空岛）不互通".into(),
                    summary: "诚实提醒：官方米哈游启动器（国服版）不包含 B 服。B 站官方 PC 客户端依赖 B 站登录 SDK（PCGameSDK.dll）与图形验证码弹窗，在 SteamOS 原生 Proton 下极易登录失败或崩溃。".into(),
                    caveats: vec![
                        "LinDeck 严格遵守官方合规红线，绝不提供、不集成任何 DLL 替换、反作弊绕过或非官方第三方启动器。".into(),
                        "如需稳定游玩 B 服，建议使用官方 Windows 双系统，或在 Windows 电脑运行 B 服客户端并通过 Steam Remote Play / Moonlight 局域网串流到 Steam Deck。".into(),
                    ],
                    supports_proton_install: false,
                    supports_cloud_shortcut: false,
                },
            ],
            first_boot_checklist: vec![
                "【60 帧实机黄金画质】设置 → 图像：帧率改 60、垂直同步关闭（游戏模式由 Gamescope 接管，开双层垂直同步掉帧会直接腰斩锁死 30 帧）、渲染精度 0.8–1.0、抗锯齿选 FSR 2（勿选 TAA 防糊）、阴影质量低、体积雾/动态模糊/泛光关闭、人群密度低。".into(),
                "【大版本更新闭环】日常保持 YuanShen.exe 直启；每 6 周大版本来临时，在「大版本更新中心」可选先更新 DW-Proton，再一键原前缀拉起 launcher.exe 下完更新包（免改游戏模式直启、免重启 Steam），关掉启动器回游戏模式即可开玩新版本。".into(),
                "【着色器编译与防丢 120 GB】刚装完或大版本更新后前 5–10 分钟会编译 Vulkan 着色器（机身偏热属正常，编完即回稳）；切勿将本体装在默认 C 盘（compatdata 内），务必装在外置路径 Z:\\home\\deck\\Games\\GenshinImpact！".into(),
            ],
            gamepad_checklist: vec![
                "【首次进大世界解锁手柄（必看）】《原神》PC 版首次默认锁死键鼠视角并屏蔽所有手柄按键；此时按机身组合键 STEAM + 十字键左 (←)（即 Esc）立刻弹出派蒙菜单并解锁鼠标指针 → 手指点 设置 → 控制 → 控制设备 → 改为「手柄」，以后自动记住！".into(),
                "【游戏模式原生 Xbox 键位】日常务必在【游戏模式】从 Steam 库启动 YuanShen.exe，控制器布局保持默认「游戏手柄与摇杆触控板」即可 100% 映射为 PC 原生手柄，Steam + X 虚拟键盘与扫码登录也最稳定。".into(),
                "【老机子护正面按键过剧情（原生免插件）】对话内先开自动播放；再进 Steam 控制器设置 → 开启背面握把按钮 → 选 R4 绑定确认键 A → 点齿轮设置开启「切换」+「按住以重复（Turbo）」，频率调至 350–500 ms，按一下自动慢速点剧情、再按一下停止。".into(),
                "【桌面模式应急】桌面运行米哈游启动器若顶部被标题栏裁切，点「修复启动器裁切（无边框）」即可一键消除；若右触控板暂不能移动鼠标，按住 STEAM + 右触控板或长按菜单键 ≡ 3 秒恢复。".into(),
            ],
            caveats: vec![
                "米哈游尚未提供官方 Linux 原生版本，重大版本更新偶尔会出现短暂 Proton 回归，可通过一键切换 Proton 版本干净解决。".into(),
            ],
        },
        GameRecipe {
            id: "custom-windows-game".into(),
            name: "通用 Windows 游戏 / 启动器导入".into(),
            subtitle: "任意正版 Windows .exe 安装包或已安装游戏一键接入 Steam + Proton + TF 卡挂载 + 手柄映射".into(),
            featured: false,
            roadmap_only: false,
            compat_tier: CompatTier::StockProtonPlayable,
            compat_label: "通用非 Steam 自动化".into(),
            disk_required_gb: 10,
            default_edition_id: "generic-exe".into(),
            recommended_proton_order: vec![
                "proton_experimental".into(),
                "proton_10".into(),
                "proton_9".into(),
                "GE-Proton".into(),
            ],
            recommended_install_subpath: "Games".into(),
            editions: vec![],
            first_boot_checklist: vec![
                "支持两阶段无缝切换：先导入安装器 .exe 安装到外置目录，再一键切换目标为实际游戏/启动器 .exe，完整保留原 Proton 前缀。".into(),
            ],
            gamepad_checklist: vec![
                "自动写入 AllowDesktopConfig=0 与 AllowOverlay=1，通过 Steam 启动即可在桌面模式与游戏模式均完整启用 Steam Input 手柄。".into(),
            ],
            caveats: vec![
                "带内核级反作弊且未开启 Proton 支持的在线游戏无法通过原生 Proton 运行。".into(),
            ],
        },
        // ==================== Honest Expandable Future Roadmap Matrix ====================
        GameRecipe {
            id: "zzz".into(),
            name: "《绝区零》".into(),
            subtitle: "Zenless Zone Zero · 官方 Steam 版已上线 + 官服可玩".into(),
            featured: false,
            roadmap_only: true,
            compat_tier: CompatTier::NativeSteamAvailable,
            compat_label: "Steam 原生已上线".into(),
            disk_required_gb: 110,
            default_edition_id: "steam-native".into(),
            recommended_proton_order: vec!["proton_experimental".into(), "proton_10".into()],
            recommended_install_subpath: "Games/ZenlessZoneZero".into(),
            editions: vec![],
            first_boot_checklist: vec![],
            gamepad_checklist: vec![],
            caveats: vec![
                "已于 2026 年 6 月随 v3.0 正式登陆 Steam 商店（Steam Deck Playable 认证且支持跨平台存档）；国服官服也可沿用米哈游启动器 + 原生 Proton 方案，后续将作为独立游戏卡片接入。".into(),
            ],
        },
        GameRecipe {
            id: "wuthering-waves".into(),
            name: "《鸣潮》".into(),
            subtitle: "Wuthering Waves · ACE 反作弊兼容波动提示".into(),
            featured: false,
            roadmap_only: true,
            compat_tier: CompatTier::StockProtonCaveats,
            compat_label: "ACE 反作弊易波动".into(),
            disk_required_gb: 80,
            default_edition_id: "caveats".into(),
            recommended_proton_order: vec!["proton_experimental".into(), "proton_10".into()],
            recommended_install_subpath: "Games/WutheringWaves".into(),
            editions: vec![],
            first_boot_checklist: vec![],
            gamepad_checklist: vec![],
            caveats: vec![
                "游戏采用 Anti-Cheat Expert (ACE) 反作弊；即便登陆 Steam，原生 Proton 在版本大更新后仍容易出现兼容中断，特此如实标注以免浪费时间与流量。".into(),
            ],
        },
    ]
}

// ==================== Pure Helpers & Validators ====================

/// Strict HTTPS official URL allowlist validation (prevents spoofed hosts, userinfo `@`, or non-HTTPS schemes).
pub fn validate_official_https_url(url: &str) -> CoreResult<()> {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "仅允许打开受信任的官方 HTTPS 链接：{}",
            trimmed
        )));
    };
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "链接包含非法空白或控制字符".into(),
        ));
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.contains('\\')
    {
        return Err(CoreError::SecurityViolation(format!(
            "官方链接域名格式异常，已拦截：{}",
            trimmed
        )));
    }
    let host_lower = authority.to_ascii_lowercase();
    if ALLOWED_OFFICIAL_GAME_HOSTS.contains(&host_lower.as_str()) {
        Ok(())
    } else {
        Err(CoreError::SecurityViolation(format!(
            "域名 {} 不在官方白名单中，已拒绝打开",
            host_lower
        )))
    }
}

/// Look up and verify the official HTTPS URL for a `(recipe_id, edition_id)` pair.
pub fn resolve_official_url(recipe_id: &str, edition_id: &str) -> CoreResult<String> {
    let catalog = build_game_catalog();
    let recipe = catalog
        .iter()
        .find(|r| r.id == recipe_id)
        .ok_or_else(|| CoreError::NotFound(format!("未找到游戏配置：{}", recipe_id)))?;
    let edition = recipe
        .editions
        .iter()
        .find(|e| e.id == edition_id)
        .ok_or_else(|| {
            CoreError::NotFound(format!(
                "未找到「{}」对应的版本：{}",
                recipe.name, edition_id
            ))
        })?;
    validate_official_https_url(&edition.official_url)?;
    Ok(edition.official_url.clone())
}

/// Strictly validate a user-selected Windows `.exe` path.
/// Rejects system paths (`/usr`, `/etc`, etc.), symlinks, directories, missing files, and non-`.exe` files.
pub fn validate_windows_exe_path(raw_path: &str, home_dir: &Path) -> CoreResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("请输入或选择 .exe 可执行文件路径".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "文件路径包含非法控制字符".into(),
        ));
    }

    let resolved = ensure_user_writable_path(trimmed, home_dir, false)?;
    let meta = std::fs::symlink_metadata(&resolved).map_err(|_| {
        CoreError::NotFound(format!(
            "找不到指定的 .exe 文件：{}",
            resolved.display()
        ))
    })?;
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(
            "拒绝将符号链接注册为非 Steam 游戏可执行文件".into(),
        ));
    }
    if !meta.is_file() {
        return Err(CoreError::InvalidInput(format!(
            "目标路径不是普通文件：{}",
            resolved.display()
        )));
    }

    let is_exe = resolved
        .extension()
        .and_then(|s| s.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !is_exe {
        return Err(CoreError::InvalidInput(
            "仅支持选择 Windows .exe 安装包或游戏主程序".into(),
        ));
    }

    Ok(resolved)
}

/// Build safe Proton `LaunchOptions`, injecting `STEAM_COMPAT_MOUNTS=...` ONLY when microSD
/// mounting is enabled AND real removable mount paths exist (prevents SteamOS pressure-vessel / bwrap
/// instant crash when no microSD card is inserted!).
pub fn build_proton_launch_options_with_mounts(
    extra_launch_options: Option<&str>,
    enable_microsd_mount: bool,
    removable_mounts: &[PathBuf],
) -> CoreResult<String> {
    let extra = extra_launch_options.unwrap_or("").trim();
    if extra.contains('\0') || extra.contains('\n') || extra.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "启动选项包含非法换行或空字符".into(),
        ));
    }

    if !enable_microsd_mount {
        return Ok(extra.to_string());
    }

    let valid_mounts: Vec<String> = removable_mounts
        .iter()
        .map(|p| p.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace) && !s.contains(':'))
        .collect();

    if valid_mounts.is_empty() {
        // No mounted TF card / removable storage: NEVER inject a dead `/run/media/` mount!
        return Ok(extra.to_string());
    }

    let mount_prefix = format!("STEAM_COMPAT_MOUNTS={}", valid_mounts.join(":"));

    if extra.is_empty() {
        return Ok(format!("{} %command%", mount_prefix));
    }
    if extra.contains("STEAM_COMPAT_MOUNTS=") {
        if extra.contains("%command%") {
            return Ok(extra.to_string());
        }
        return Ok(format!("{} %command%", extra));
    }
    if extra.contains("%command%") {
        Ok(format!("{} {}", mount_prefix, extra))
    } else {
        Ok(format!("{} %command% {}", mount_prefix, extra))
    }
}

/// Legacy compatibility helper using the generic `/run/media/` prefix when caller explicitly passes no mount list.
pub fn build_proton_launch_options(
    extra_launch_options: Option<&str>,
    enable_microsd_mount: bool,
) -> CoreResult<String> {
    if enable_microsd_mount {
        build_proton_launch_options_with_mounts(
            extra_launch_options,
            true,
            &[PathBuf::from("/run/media/")],
        )
    } else {
        build_proton_launch_options_with_mounts(extra_launch_options, false, &[])
    }
}

/// Detect & cleanly strip dead `STEAM_COMPAT_MOUNTS=...` entries (e.g. `/run/media/` when no TF card is inserted).
/// Returns `(cleaned_launch_options, was_dead_mount_stripped)`.
pub fn strip_dead_microsd_mount_options(
    launch_options: &str,
    existing_removable_mounts: &[PathBuf],
) -> (String, bool) {
    let trimmed = launch_options.trim();
    if trimmed.is_empty() || !trimmed.contains("STEAM_COMPAT_MOUNTS=") {
        return (trimmed.to_string(), false);
    }

    let mut stripped = false;
    let mut kept_tokens: Vec<String> = Vec::new();

    for token in trimmed.split_whitespace() {
        if let Some(val) = token.strip_prefix("STEAM_COMPAT_MOUNTS=") {
            let parts: Vec<&str> = val.split(':').filter(|s| !s.is_empty()).collect();
            let all_dead = parts.is_empty()
                || parts.iter().all(|part| {
                    let norm = part.trim_end_matches('/');
                    let is_media = norm == "/run/media" || norm.starts_with("/run/media/");
                    if is_media {
                        if existing_removable_mounts.is_empty() {
                            return true;
                        }
                        // If a specific card path was saved, check whether it still matches an active mount
                        if norm != "/run/media" {
                            return !existing_removable_mounts.iter().any(|m| {
                                let ms = m.to_string_lossy();
                                let mn = ms.trim_end_matches('/');
                                mn == norm || norm.starts_with(&format!("{}/", mn))
                            });
                        }
                        false
                    } else {
                        !Path::new(part).is_dir()
                    }
                });

            if all_dead {
                stripped = true;
                continue;
            }

            // If user has active TF cards but LaunchOptions used broad `/run/media/`, tighten to exact existing mounts
            if parts.len() == 1
                && parts[0].trim_end_matches('/') == "/run/media"
                && !existing_removable_mounts.is_empty()
            {
                let exact: Vec<String> = existing_removable_mounts
                    .iter()
                    .map(|p| p.to_string_lossy().trim().to_string())
                    .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace))
                    .collect();
                if !exact.is_empty() {
                    kept_tokens.push(format!("STEAM_COMPAT_MOUNTS={}", exact.join(":")));
                    stripped = true;
                    continue;
                }
            }
        }
        kept_tokens.push(token.to_string());
    }

    if !stripped {
        return (trimmed.to_string(), false);
    }

    // If stripping `STEAM_COMPAT_MOUNTS=...` left only `%command%` (or `%command% <args>` with no env prefix), clean it
    if kept_tokens.len() == 1 && kept_tokens[0] == "%command%" {
        return (String::new(), true);
    }
    if kept_tokens.first().map(String::as_str) == Some("%command%") {
        let rest = kept_tokens[1..].join(" ");
        return (rest, true);
    }
    (kept_tokens.join(" "), true)
}

/// Classify a Proton / Sniper / Wine crash log into an actionable plain-Chinese root cause.
/// Returns `(diagnosis_text, needs_sniper_install, suggest_prefix_reset)`.
pub fn classify_proton_log_failure(
    log_text: &str,
    exit_code: Option<i32>,
    used_sniper: bool,
) -> (String, bool, bool) {
    let lower = log_text.to_ascii_lowercase();

    if lower.contains("/.mount_")
        && (lower.contains("sys.prefix")
            || lower.contains("python")
            || lower.contains("pyshared")
            || lower.contains("encodings"))
    {
        return (
            "检测到旧版 AppImage 泄漏了 PYTHONHOME/PYTHONPATH 导致 Proton 的 Python3 启动失败，请更新至 LinDeck v0.8.3+ 并重启 Steam 即可根治。".into(),
            false,
            false,
        );
    }

    if lower.contains("can't find source path")
        || lower.contains("bwrap:")
        || (lower.contains("steam_compat_mounts") && lower.contains("no such file"))
    {
        return (
            "检测到容器挂载路径不存在（通常是没插 TF 卡但启动项残留了 STEAM_COMPAT_MOUNTS=/run/media/），请点「一键修复配置」自动清理。".into(),
            false,
            false,
        );
    }

    if lower.contains("steamlinuxruntime_sniper")
        || lower.contains("pressure-vessel")
        || lower.contains("libstdc++.so")
        || lower.contains("glibcxx_")
        || (!used_sniper && lower.contains("cannot open shared object file"))
    {
        return (
            "本机缺少或未完成 Steam Linux Runtime 3.0 (sniper) 容器运行时，点击下方「一键安装 Sniper 运行时」通过 Steam 国内源补齐即可。".into(),
            true,
            false,
        );
    }

    if lower.contains("c0000355") || lower.contains("mhypbase") || lower.contains("mhyprot") {
        return (
            "当前 Proton 版本与米哈游反作弊/初始化模块存在兼容回归（c0000355），建议切换 Proton Experimental / Proton 10 / GE-Proton。".into(),
            false,
            false,
        );
    }

    if lower.contains("webview2")
        || lower.contains("edgewebview")
        || lower.contains("msedgewebview2")
        || lower.contains("dxvk")
        || lower.contains("vk_error")
    {
        return (
            "米哈游启动器 WebView2 或 Vulkan 渲染初始化异常，切换 Proton Experimental / Proton 9 / GE-Proton 或重置损坏前缀通常可立刻恢复。".into(),
            false,
            true,
        );
    }

    if lower.contains("no compat data path")
        || lower.contains("wineboot")
        || lower.contains("system.reg")
        || lower.contains("corrupt")
    {
        return (
            "Proton 虚拟 C 盘前缀（compatdata）尚未初始化完成或已损坏，建议勾选「重置损坏前缀」后重新一键修复。".into(),
            false,
            true,
        );
    }

    if lower.contains("permission denied") || lower.contains("eacces") {
        return (
            "可执行文件或兼容层目录缺少访问权限，请确认安装包位于 ~/Downloads 或 ~/Games 普通用户目录下。".into(),
            false,
            false,
        );
    }

    let code_str = exit_code
        .map(|c| format!("（退出码 {}）", c))
        .unwrap_or_default();
    if !used_sniper {
        (
            format!(
                "兼容层启动后提前退出{}，且未检测到 Steam Linux Runtime 3.0 (sniper)；建议先一键安装 Sniper 运行时或切换其他 Proton 版本。",
                code_str
            ),
            true,
            false,
        )
    } else {
        (
            format!(
                "兼容层启动后提前退出{}，请查看下方实时日志或尝试重置损坏前缀 / 安装 Proton Experimental。",
                code_str
            ),
            false,
            true,
        )
    }
}

/// Evaluate live launch health of a managed Non-Steam shortcut so LinDeck proactively flags
/// broken LaunchOptions, uninstalled Proton, missing trailing slash, or missing Exe.
fn evaluate_shortcut_launch_health(
    s: &SteamShortcutEntry,
    is_cloud_shortcut: bool,
    is_native_linux: bool,
    proton_tool: Option<&str>,
    proton_tools: &[ProtonToolOption],
    removable_dirs: &[PathBuf],
    sniper_installed: bool,
) -> (bool, bool, bool, Vec<String>) {
    let exe_exists = !s.exe_unquoted.trim().is_empty() && Path::new(&s.exe_unquoted).is_file();
    if is_cloud_shortcut {
        let mut issues = Vec::new();
        if !exe_exists {
            issues.push("浏览器运行入口不存在，请重新注册云游戏快捷方式".into());
        }
        return (exe_exists, true, false, issues);
    }

    if is_native_linux {
        let mut issues = Vec::new();
        if !exe_exists {
            issues.push(format!("原生 Linux 启动入口不存在：{}", s.exe_unquoted));
        }
        if let Some(tid) = proton_tool.map(str::trim).filter(|t| !t.is_empty()) {
            issues.push(format!(
                "原生 Linux 快捷方式不应绑定 Proton 兼容层（当前残留 {}），请清除 Proton 映射以原生模式启动",
                tid
            ));
        }
        return (exe_exists, true, false, issues);
    }

    let mut issues = Vec::new();
    if !exe_exists {
        issues.push(format!("目标 .exe 文件不存在：{}", s.exe_unquoted));
    }

    let (_, has_dead_mount) = strip_dead_microsd_mount_options(&s.launch_options, removable_dirs);
    if has_dead_mount {
        if removable_dirs.is_empty() {
            issues.push("当前未插 TF 卡，但启动选项包含 STEAM_COMPAT_MOUNTS=/run/media/，会导致 Proton 容器启动失败！".into());
        } else {
            issues.push("启动选项中的 TF 卡挂载路径已失效，建议更新为当前实际挂载点".into());
        }
    }

    if !s.start_dir_unquoted.is_empty() && !s.start_dir_unquoted.ends_with('/') {
        issues.push("起始目录（StartDir）缺少末尾斜杠 /，部分新版 Steam 快捷方式可能无法定位目录".into());
    }

    let proton_is_installed = match proton_tool {
        Some(tid) if !tid.trim().is_empty() => proton_tools
            .iter()
            .any(|t| t.tool_id.eq_ignore_ascii_case(tid) && t.installed),
        _ => false,
    };

    match proton_tool {
        None | Some("") => {
            issues.push("未绑定 Proton 兼容层，Steam 会尝试以原生 Linux 运行 .exe 导致直接打不开！".into());
        }
        Some(tid) if !proton_is_installed => {
            issues.push(format!(
                "已绑定的兼容层 {} 在本机尚未下载完成（缺少 proton 主程序），请一键切换为已装 Proton 或先安装运行时！",
                tid
            ));
        }
        _ => {}
    }

    if !sniper_installed {
        issues.push("未检测到 Steam Linux Runtime 3.0 (sniper) 运行时，Proton 游戏需要该组件才能正常拉起".into());
    }

    (exe_exists, proton_is_installed, has_dead_mount, issues)
}

fn linux_path_to_wine_z_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    if raw.starts_with('/') {
        format!("Z:{}", raw.replace('/', "\\"))
    } else {
        format!("Z:\\{}", raw.replace('/', "\\"))
    }
}

fn is_installer_filename(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    if !lower.ends_with(".exe") {
        return false;
    }
    lower.contains("mihoyolauncher")
        || lower.contains("hoyoplay")
        || (lower.starts_with("ys_") && lower.contains("setup"))
        || (lower.contains("yuanshen") && (lower.contains("setup") || lower.contains("install")))
        || (lower.contains("genshin") && (lower.contains("setup") || lower.contains("install")))
}

fn is_generic_installer_exe_name(exe_path: &str) -> bool {
    let fname = Path::new(exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    is_installer_filename(&fname)
        || fname.contains("setup")
        || fname.contains("installer")
        || fname.contains("_install")
}

fn classify_edition_hint(file_name: &str, full_path: &str) -> String {
    let lower_name = file_name.to_ascii_lowercase();
    let lower_path = full_path.to_ascii_lowercase();
    if lower_name == "genshinimpact.exe"
        || lower_name.contains("global")
        || lower_name.contains("oversea")
        || lower_name.contains("_os_")
        || lower_path.contains("hoyoverse")
    {
        "global".into()
    } else if lower_name == "yuanshen.exe"
        || lower_name.contains("mihoyo")
        || lower_name.starts_with("ys_")
        || lower_name.contains("yuanshen")
        || lower_path.contains("yuanshen")
        || lower_path.contains("mihoyo")
    {
        "cn-official".into()
    } else if lower_name.contains("hoyoplay") || lower_name == "launcher.exe" {
        "cn-official".into()
    } else {
        "generic".into()
    }
}

/// Scan `~/Downloads` (depth 1 + depth 2) for official HoYoPlay / Genshin `.exe` installers.
pub fn scan_downloads_for_installers(home_dir: &Path) -> Vec<DetectedGameBinary> {
    let downloads = home_dir.join("Downloads");
    if !downloads.is_dir() {
        return Vec::new();
    }

    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut dirs_to_check = vec![downloads.clone()];

    if let Ok(entries) = std::fs::read_dir(&downloads) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && !p.file_name().and_then(|s| s.to_str()).unwrap_or("").starts_with('.') {
                dirs_to_check.push(p);
            }
        }
    }

    for dir in dirs_to_check {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !is_installer_filename(&fname) {
                continue;
            }
            let path_str = p.to_string_lossy().into_owned();
            if !seen.insert(path_str.clone()) {
                continue;
            }
            let edition_hint = classify_edition_hint(&fname, &path_str);
            let recommended_shortcut_name = if edition_hint == "global" {
                "Genshin Impact (国际服)".into()
            } else {
                "原神 (国服官服)".into()
            };
            found.push(DetectedGameBinary {
                kind: "installer".into(),
                edition_hint,
                label: format!("检测到官方安装包 · {}", fname),
                file_name: fname,
                path: path_str,
                parent_dir: p
                    .parent()
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                size_bytes: meta.len(),
                inside_compatdata: false,
                recommended_shortcut_name,
            });
        }
    }

    found.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.file_name.cmp(&b.file_name)));
    found
}

fn check_candidate_game_binary(
    path: &Path,
    inside_compatdata: bool,
    seen: &mut HashSet<String>,
    out: &mut Vec<DetectedGameBinary>,
) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return;
    }
    let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
        return;
    };
    let lower = fname.to_ascii_lowercase();
    let (kind, role_label) = match lower.as_str() {
        "launcher.exe" => ("launcher", "官方启动器 (launcher.exe)"),
        "hyp.exe" => ("launcher", "官方启动器核心 (HYP.exe)"),
        "yuanshen.exe" => ("game_exe", "国服官服本体直启 (YuanShen.exe)"),
        "genshinimpact.exe" => ("game_exe", "国际服本体直启 (GenshinImpact.exe)"),
        _ => return,
    };

    let path_str = path.to_string_lossy().into_owned();
    if !seen.insert(path_str.clone()) {
        return;
    }
    let edition_hint = classify_edition_hint(fname, &path_str);
    let recommended_shortcut_name = if edition_hint == "global" {
        "Genshin Impact (国际服)".into()
    } else {
        "原神 (国服官服)".into()
    };

    out.push(DetectedGameBinary {
        kind: kind.into(),
        edition_hint,
        label: if inside_compatdata {
            format!("{} [位于 compatdata 前缀内]", role_label)
        } else {
            role_label.into()
        },
        file_name: fname.to_string(),
        path: path_str,
        parent_dir: path
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size_bytes: meta.len(),
        inside_compatdata,
        recommended_shortcut_name,
    });
}

fn scan_dir_shallow_for_game_exes(
    base: &Path,
    max_depth: usize,
    inside_compatdata: bool,
    seen: &mut HashSet<String>,
    out: &mut Vec<DetectedGameBinary>,
) {
    if !base.is_dir() {
        return;
    }
    let mut stack = vec![(base.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                check_candidate_game_binary(&p, inside_compatdata, seen, out);
            } else if meta.is_dir() && depth < max_depth {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.') {
                    stack.push((p, depth + 1));
                }
            }
        }
    }
}

/// Scan recommended external locations (`~/Games`, `/run/media/*/Games`) and bounded `compatdata/*/pfx/drive_c`
/// HoYoPlay folders for installed `launcher.exe`, `YuanShen.exe`, and `GenshinImpact.exe`.
pub fn scan_installed_genshin_binaries(
    home_dir: &Path,
    removable_dirs: &[PathBuf],
    steam_libraries: &[PathBuf],
) -> Vec<DetectedGameBinary> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    // 1. Recommended external install dirs under $HOME/Games, $HOME/HoYoPlay, and <removable>/Games|HoYoPlay|GenshinImpact
    let mut external_roots = vec![home_dir.join("Games"), home_dir.join("HoYoPlay")];
    for r in removable_dirs {
        external_roots.push(r.join("Games"));
        external_roots.push(r.join("HoYoPlay"));
        external_roots.push(r.join("GenshinImpact"));
    }
    for root in external_roots {
        scan_dir_shallow_for_game_exes(&root, 4, false, &mut seen, &mut out);
    }

    // 2. Bounded known subpaths inside Steam compatdata prefixes (to detect existing installs & warn about deletion trap)
    const KNOWN_DRIVE_C_SUBPATHS: &[&str] = &[
        "Program Files/HoYoPlay",
        "Program Files/HoYoPlay/games",
        "Program Files/Genshin Impact",
        "Program Files/Genshin Impact/Genshin Impact game",
        "Program Files (x86)/HoYoPlay",
        "Program Files/miHoYo Launcher",
        "Program Files (x86)/miHoYo Launcher",
        "Program Files/米哈游launcher",
        "Program Files (x86)/米哈游launcher",
        "Program Files/米哈游启动器",
        "Program Files (x86)/米哈游启动器",
    ];
    for lib in steam_libraries {
        let compat_root = lib.join("steamapps/compatdata");
        let Ok(entries) = std::fs::read_dir(&compat_root) else {
            continue;
        };
        for entry in entries.flatten() {
            let drive_c = entry.path().join("pfx/drive_c");
            if !drive_c.is_dir() {
                continue;
            }
            for sub in KNOWN_DRIVE_C_SUBPATHS {
                let candidate_dir = drive_c.join(sub);
                if candidate_dir.is_dir() {
                    scan_dir_shallow_for_game_exes(&candidate_dir, 3, true, &mut seen, &mut out);
                }
            }
        }
    }

    // Sort: external installs first, launcher.exe prioritized over versioned HYP.exe
    out.sort_by(|a, b| {
        let a_is_hyp = a.file_name.eq_ignore_ascii_case("hyp.exe");
        let b_is_hyp = b.file_name.eq_ignore_ascii_case("hyp.exe");
        a.inside_compatdata
            .cmp(&b.inside_compatdata)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a_is_hyp.cmp(&b_is_hyp))
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

/// Detect installed Chromium-family Flatpak browsers for 《云·原神》 `--app=` shortcuts.
pub fn detect_cloud_browsers_with_roots(
    home_dir: &Path,
    system_flatpak_app_root: &Path,
) -> Vec<CloudBrowserOption> {
    let user_flatpak_root = home_dir.join(".local/share/flatpak/app");
    CLOUD_FLATPAK_BROWSERS
        .iter()
        .map(|&(app_id, display_name)| {
            let installed = system_flatpak_app_root.join(app_id).join("current").is_dir()
                || user_flatpak_root.join(app_id).join("current").is_dir()
                || check_flatpak_cli_installed(app_id);
            CloudBrowserOption {
                app_id: app_id.into(),
                display_name: display_name.into(),
                installed,
            }
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn check_flatpak_cli_installed(app_id: &str) -> bool {
    host_command("flatpak")
        .args(["info", app_id])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn check_flatpak_cli_installed(_app_id: &str) -> bool {
    false
}

pub(crate) fn classify_shortcut_recipe(
    entry: &SteamShortcutEntry,
) -> (Option<String>, Option<String>, bool, bool) {
    let combined = format!(
        "{} {} {}",
        entry.app_name, entry.exe_unquoted, entry.launch_options
    )
    .to_ascii_lowercase();

    let is_cloud = combined.contains("ys.mihoyo.com/cloud")
        || entry.app_name.contains("云·原神")
        || entry.app_name.contains("云原神");
    if is_cloud {
        return (
            Some("genshin-impact".into()),
            Some("cn-cloud".into()),
            true,
            false,
        );
    }

    let has_tag = |needle: &str| entry.tags.iter().any(|t| t.eq_ignore_ascii_case(needle));
    let has_emulator_tag = has_tag("Emulator");
    let has_psp_tag = has_tag("PSP");
    let has_bloodborne_tag = has_tag("Bloodborne");
    let has_native_linux_tag = has_tag("NativeLinux");
    let has_native_port_tag = has_tag("NativePort");

    let exe_lower = entry.exe_unquoted.trim().to_ascii_lowercase();
    let exe_is_windows = exe_lower.ends_with(".exe")
        || exe_lower.ends_with(".msi")
        || exe_lower.ends_with(".bat")
        || exe_lower.ends_with(".cmd");
    let exe_file_name = Path::new(&entry.exe_unquoted)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let launch_lower = entry.launch_options.to_ascii_lowercase();
    let flatpak_targets_ppsspp = !exe_is_windows
        && (exe_file_name == "flatpak" || exe_lower == "/usr/bin/flatpak")
        && launch_lower.contains("org.ppsspp.ppsspp");
    let exe_targets_ppsspp = !exe_is_windows
        && (exe_file_name == "launch-ppsspp.sh"
            || exe_lower.contains("launch-ppsspp.sh")
            || exe_lower.contains("ppsspp")
            || flatpak_targets_ppsspp);
    let exe_targets_bloodborne = !exe_is_windows
        && (exe_file_name == "launch-bloodborne.sh"
            || exe_lower.contains("launch-bloodborne.sh")
            || exe_lower.contains("bloodborne-bbport")
            || exe_lower.contains("bbport"));
    let exe_targets_soh = !exe_is_windows
        && (exe_file_name == "launch-soh.sh"
            || exe_lower.contains("launch-soh.sh")
            || exe_lower.contains("soh.appimage"));
    let exe_targets_devilutionx = !exe_is_windows
        && (exe_file_name == "launch-devilutionx.sh"
            || exe_lower.contains("launch-devilutionx.sh")
            || exe_lower.contains("devilutionx.appimage"));

    let is_native_linux = !exe_is_windows
        && (has_emulator_tag
            || has_psp_tag
            || has_bloodborne_tag
            || has_native_linux_tag
            || has_native_port_tag
            || exe_targets_ppsspp
            || exe_targets_bloodborne
            || exe_targets_soh
            || exe_targets_devilutionx);
    if is_native_linux {
        let is_soh_target = exe_targets_soh || (has_native_port_tag && has_tag("SoH"));
        let is_devilutionx_target =
            exe_targets_devilutionx || (has_native_port_tag && has_tag("DevilutionX"));
        let is_bloodborne_target = !is_soh_target
            && !is_devilutionx_target
            && (has_bloodborne_tag
                || exe_targets_bloodborne
                || combined.contains("bloodborne-bbport")
                || combined.contains("launch-bloodborne.sh"));
        let is_psp_target = !is_soh_target
            && !is_devilutionx_target
            && !is_bloodborne_target
            && (has_psp_tag
                || exe_targets_ppsspp
                || combined.contains("ppsspp")
                || entry.app_name.to_ascii_lowercase().contains("(psp)"));
        let recipe_id = if is_soh_target {
            Some("native-port-soh-oot".to_string())
        } else if is_devilutionx_target {
            Some("native-port-devilutionx".to_string())
        } else if is_bloodborne_target {
            Some("bloodborne-linux".to_string())
        } else if is_psp_target {
            Some("psp-ppsspp".to_string())
        } else if has_emulator_tag {
            Some("emulator".to_string())
        } else {
            None
        };
        let edition_id = if is_soh_target
            || is_devilutionx_target
            || is_bloodborne_target
            || is_psp_target
        {
            Some("native-linux".to_string())
        } else {
            None
        };
        return (recipe_id, edition_id, false, true);
    }

    if has_tag("Epic Games") || launch_lower.contains("launch-epic-game.sh") {
        return (
            Some("epic-games".into()),
            Some("legendary".into()),
            false,
            false,
        );
    }

    let is_genshin = entry.app_name.contains("原神")
        || combined.contains("yuanshen")
        || combined.contains("genshin")
        || combined.contains("hoyoplay")
        || combined.contains("mihoyolauncher");
    if is_genshin {
        let edition = if combined.contains("genshinimpact.exe")
            || entry.app_name.contains("国际服")
            || combined.contains("global")
        {
            "global"
        } else {
            "cn-official"
        };
        return (
            Some("genshin-impact".into()),
            Some(edition.into()),
            false,
            false,
        );
    }

    if entry.tags.iter().any(|t| t.eq_ignore_ascii_case("LinDeck")) {
        return (Some("custom-windows-game".into()), None, false, false);
    }

    (None, None, false, false)
}

fn sanitize_desktop_stem(display_name: &str) -> CoreResult<String> {
    let valid = validate_single_entry_name(display_name)?;
    let cleaned: String = valid
        .chars()
        .map(|c| {
            if matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches(['.', '-']).trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "快捷方式名称在去除非法字符后为空".into(),
        ));
    }
    validate_single_entry_name(trimmed)
}

fn check_desktop_shortcut_exists(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    appid_u32: u32,
    app_name: &str,
) -> bool {
    let data_base = xdg_data_home
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home_dir.join(".local/share"));
    let menu_file = data_base
        .join("applications")
        .join(format!("lindeck-game-{}.desktop", appid_u32));
    if menu_file.is_file() {
        return true;
    }
    if let Ok(stem) = sanitize_desktop_stem(app_name) {
        if home_dir
            .join("Desktop")
            .join(format!("{}.desktop", stem))
            .is_file()
        {
            return true;
        }
    }
    false
}

fn find_compatdata_dir(steam_libraries: &[PathBuf], appid_u32: u32) -> Option<String> {
    let id_str = appid_u32.to_string();
    for lib in steam_libraries {
        let p = lib.join("steamapps/compatdata").join(&id_str);
        if p.is_dir() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    None
}

// ==================== Core Testable `_with_roots` Implementations ====================

/// Inspect the entire Game Hub state given explicit filesystem roots (fully unit-testable).
pub fn inspect_game_hub_with_roots(
    home_dir: &Path,
    removable_dirs: &[PathBuf],
    steam_libraries: &[PathBuf],
    steam_running: bool,
    xdg_data_home: Option<&Path>,
    system_flatpak_app_root: &Path,
) -> GameHubOverview {
    inspect_game_hub_with_roots_for_account(
        home_dir,
        removable_dirs,
        steam_libraries,
        steam_running,
        xdg_data_home,
        system_flatpak_app_root,
        None,
    )
}

/// Inspect the entire Game Hub state for an explicit Steam account ID (falling back to the most recent account).
pub fn inspect_game_hub_with_roots_for_account(
    home_dir: &Path,
    removable_dirs: &[PathBuf],
    steam_libraries: &[PathBuf],
    steam_running: bool,
    xdg_data_home: Option<&Path>,
    system_flatpak_app_root: &Path,
    requested_account_id: Option<&str>,
) -> GameHubOverview {
    let steam_root = find_primary_steam_root(home_dir);
    let accounts = steam_root
        .as_deref()
        .map(discover_steam_accounts)
        .unwrap_or_default();
    let active_account = requested_account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|req| accounts.iter().find(|a| a.account_id == req).cloned())
        .or_else(|| accounts.first().cloned());
    let active_account_id = active_account.as_ref().map(|a| a.account_id.clone());

    let proton_tools = discover_proton_tools(home_dir, steam_root.as_deref(), steam_libraries);
    let has_any_installed_proton = proton_tools.iter().any(|t| t.installed);
    let installed_dwproton = proton_tools.iter().find(|t| {
        t.installed && (is_dwproton_tool_id(&t.tool_id) || is_dwproton_tool_id(&t.display_name))
    });
    let has_dwproton_installed = installed_dwproton.is_some();
    let installed_dwproton_tool_id = installed_dwproton.map(|t| t.tool_id.clone());
    let installed_dwproton_display_name = installed_dwproton.map(|t| t.display_name.clone());
    let (proton_logs_file_count, proton_logs_total_bytes) =
        inspect_proton_logs_usage(home_dir, xdg_data_home);
    let recommended_proton_tool = proton_tools
        .iter()
        .find(|t| t.recommended)
        .or_else(|| proton_tools.first())
        .map(|t| t.tool_id.clone())
        .unwrap_or_else(|| "proton_experimental".into());

    let sniper_entry_path = detect_sniper_runtime(steam_libraries);
    let sniper_runtime_installed = sniper_entry_path.is_some();
    let sniper_entry_point = sniper_entry_path.map(|p| p.to_string_lossy().into_owned());
    let has_removable_storage = !removable_dirs.is_empty();
    let live_steam_env_tainted = steam_running && is_live_steam_env_tainted(home_dir);

    // Build SSD + microSD/USB storage volume checks with Genshin 140 GB threshold
    let virtual_drives = build_virtual_drives(home_dir, removable_dirs);
    let storage_volumes: Vec<StorageVolumeCheck> = virtual_drives
        .into_iter()
        .map(|d| {
            let mount_p = PathBuf::from(&d.path);
            let rec_linux_p = mount_p.join("Games").join("GenshinImpact");
            let rec_wine = linux_path_to_wine_z_path(&rec_linux_p);
            StorageVolumeCheck {
                letter: d.letter,
                label: d.label,
                mount_path: d.path,
                kind: d.kind,
                is_removable: d.is_removable,
                total_bytes: d.total_bytes,
                available_bytes: d.available_bytes,
                meets_genshin_req: d.available_bytes >= GENSHIN_REQUIRED_BYTES,
                recommended_linux_install_path: rec_linux_p.to_string_lossy().into_owned(),
                recommended_wine_install_path: rec_wine,
            }
        })
        .collect();

    let any_volume_meets_genshin_req = storage_volumes.iter().any(|v| v.meets_genshin_req);
    // Prefer the volume with >= 140 GB free space and largest available bytes (microSD or SSD)
    let recommended_install_volume = storage_volumes
        .iter()
        .filter(|v| v.meets_genshin_req)
        .max_by_key(|v| v.available_bytes)
        .or_else(|| storage_volumes.iter().max_by_key(|v| v.available_bytes))
        .map(|v| v.recommended_wine_install_path.clone());

    let detected_installers = scan_downloads_for_installers(home_dir);
    let detected_installations =
        scan_installed_genshin_binaries(home_dir, removable_dirs, steam_libraries);

    // Load shortcuts.vdf for active account + CompatToolMapping from config.vdf
    let compat_map = steam_root
        .as_deref()
        .map(|r| read_compat_tool_mapping_file(&r.join("config/config.vdf")))
        .unwrap_or_default();

    let raw_shortcuts = active_account
        .as_ref()
        .and_then(|a| read_shortcuts_file(Path::new(&a.shortcuts_vdf_path)).ok())
        .unwrap_or_default();

    let mut managed_shortcuts: Vec<ManagedGameShortcut> = raw_shortcuts
        .into_iter()
        .map(|s| {
            let (recipe_id, edition_id, is_cloud_shortcut, is_native_linux) =
                classify_shortcut_recipe(&s);
            let proton_tool = compat_map
                .get(&s.appid_u32)
                .map(|c| c.name.clone())
                .filter(|n| !n.trim().is_empty());
            let has_microsd_mount = s.launch_options.contains("STEAM_COMPAT_MOUNTS=");
            let is_installer_target = !is_cloud_shortcut
                && !is_native_linux
                && is_generic_installer_exe_name(&s.exe_unquoted);
            let compatdata_path = find_compatdata_dir(steam_libraries, s.appid_u32);
            let desktop_shortcut_exists =
                check_desktop_shortcut_exists(home_dir, xdg_data_home, s.appid_u32, &s.app_name);
            let (exe_exists, proton_is_installed, has_dead_microsd_mount, mut launch_issues) =
                evaluate_shortcut_launch_health(
                    &s,
                    is_cloud_shortcut,
                    is_native_linux,
                    proton_tool.as_deref(),
                    &proton_tools,
                    removable_dirs,
                    sniper_runtime_installed,
                );
            if !is_cloud_shortcut && !is_native_linux && live_steam_env_tainted {
                launch_issues.push(
                    "当前运行中的 Steam 进程残留了旧版 AppImage 的 PYTHONHOME 环境变量，会导致在 Steam 内点开始游戏打不开；点「一键自动修复配置」干净重启 Steam 即可恢复！".into(),
                );
            }
            let needs_auto_repair = if is_cloud_shortcut {
                false
            } else if is_native_linux {
                proton_tool.is_some()
            } else {
                has_dead_microsd_mount
                    || live_steam_env_tainted
                    || !proton_is_installed
                    || proton_tool.is_none()
                    || (!s.start_dir_unquoted.is_empty() && !s.start_dir_unquoted.ends_with('/'))
            };
            let wine_borderless_applied = if is_cloud_shortcut || is_native_linux {
                false
            } else {
                compatdata_path
                    .as_deref()
                    .map(|cp| {
                        let user_reg = Path::new(cp).join("pfx/user.reg");
                        std::fs::read(&user_reg)
                            .map(|bytes| {
                                let txt = String::from_utf8_lossy(&bytes);
                                is_wine_x11_decorated_disabled(&txt)
                            })
                            .unwrap_or(false)
                    })
                    .unwrap_or(false)
            };
            let has_borderless_window_args = !is_native_linux
                && s.launch_options.contains("-popupwindow")
                && s.launch_options.contains("-screen-fullscreen 0");
            let needs_dwproton_for_cn_genshin = !is_cloud_shortcut
                && !is_native_linux
                && recipe_id.as_deref() == Some("genshin-impact")
                && edition_id.as_deref() == Some("cn-official")
                && !proton_tool
                    .as_deref()
                    .map(is_dwproton_tool_id)
                    .unwrap_or(false);

            ManagedGameShortcut {
                appid_u32: s.appid_u32,
                rungameid: s.rungameid,
                steam_uri: format!("steam://rungameid/{}", s.rungameid),
                app_name: s.app_name,
                exe_path: s.exe_unquoted,
                start_dir: s.start_dir_unquoted,
                launch_options: s.launch_options,
                proton_tool,
                has_microsd_mount,
                allow_desktop_config: s.allow_desktop_config,
                allow_overlay: s.allow_overlay,
                recipe_id,
                edition_id,
                is_installer_target,
                is_cloud_shortcut,
                is_native_linux,
                desktop_shortcut_exists,
                compatdata_exists: compatdata_path.is_some(),
                compatdata_path,
                exe_exists,
                proton_is_installed,
                has_dead_microsd_mount,
                needs_auto_repair,
                launch_issues,
                tags: s.tags,
                wine_borderless_applied,
                has_borderless_window_args,
                needs_dwproton_for_cn_genshin,
            }
        })
        .collect();

    // Deduplicate by appid_u32 as a final safeguard against duplicate Svelte keyed {#each} crashes
    let mut seen_shortcut_appids: HashSet<u32> = HashSet::new();
    managed_shortcuts.retain(|sc| seen_shortcut_appids.insert(sc.appid_u32));

    // Sort: Genshin Impact shortcuts first, then LinDeck-tagged custom games, then other Non-Steam shortcuts
    managed_shortcuts.sort_by(|a, b| {
        let rank = |s: &ManagedGameShortcut| -> u8 {
            if s.recipe_id.as_deref() == Some("genshin-impact") {
                0
            } else if s.recipe_id.is_some()
                || s.tags.iter().any(|t| t.eq_ignore_ascii_case("LinDeck"))
            {
                1
            } else {
                2
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.app_name.cmp(&b.app_name))
    });

    let cloud_browsers = detect_cloud_browsers_with_roots(home_dir, system_flatpak_app_root);

    GameHubOverview {
        checked_at: Utc::now().to_rfc3339(),
        steam_root: steam_root.map(|p| p.to_string_lossy().into_owned()),
        steam_running,
        accounts,
        active_account_id,
        proton_tools,
        recommended_proton_tool,
        has_any_installed_proton,
        has_dwproton_installed,
        installed_dwproton_tool_id,
        installed_dwproton_display_name,
        proton_logs_file_count,
        proton_logs_total_bytes,
        sniper_runtime_installed,
        sniper_entry_point,
        has_removable_storage,
        storage_volumes,
        any_volume_meets_genshin_req,
        recommended_install_volume,
        detected_installers,
        detected_installations,
        managed_shortcuts,
        cloud_browsers,
        recipes: build_game_catalog(),
    }
}

fn select_account_for_mutation(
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
            "检测到 Steam 正在运行，直接写入 shortcuts.vdf / config.vdf 会在 Steam 退出时被内存覆盖。请勾选「自动重启 Steam 应用配置」或先完全退出 Steam 后再操作。".into(),
        ));
    }
    shutdown_steam_gracefully(home_dir, 10_000)
}

fn finalize_steam_restart(steam_was_running: bool, restart_steam: bool, manage_live_steam: bool) -> (bool, bool) {
    if !manage_live_steam {
        return (false, false);
    }
    if steam_was_running && restart_steam {
        match relaunch_steam_silent() {
            Ok(()) => (true, false),
            Err(_) => (false, true),
        }
    } else {
        (false, false)
    }
}

/// Core testable implementation of `register_non_steam_game` with explicit removable mount roots.
pub fn register_non_steam_game_with_roots_and_mounts(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    removable_mounts: &[PathBuf],
    req: RegisterNonSteamGameRequest,
    manage_live_steam: bool,
) -> CoreResult<RegisterNonSteamGameResult> {
    let resolved_exe = validate_windows_exe_path(&req.exe_path, home_dir)?;
    let start_dir = resolved_exe
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无法解析 .exe 所在父目录".into()))?;

    let app_name = req.app_name.trim();
    if app_name.is_empty() {
        return Err(CoreError::InvalidInput("请输入游戏显示名称".into()));
    }
    let requested_proton = req.proton_tool.trim();
    if requested_proton.is_empty() {
        return Err(CoreError::InvalidInput("请选择要绑定的 Proton 兼容层".into()));
    }

    let launch_options = build_proton_launch_options_with_mounts(
        req.extra_launch_options.as_deref(),
        req.enable_microsd_mount,
        removable_mounts,
    )?;

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let steam_libs = discover_steam_libraries(home_dir);
    let proton_tools = discover_proton_tools(home_dir, Some(&steam_root), &steam_libs);
    // If requested Proton is NOT actually installed on disk while another real Proton IS installed,
    // automatically pick the best actually-installed Proton so Steam never fails silently!
    let requested_is_installed = proton_tools
        .iter()
        .any(|t| t.tool_id.eq_ignore_ascii_case(requested_proton) && t.installed);
    let effective_proton = if requested_is_installed {
        requested_proton.to_string()
    } else if let Some(best_installed) = proton_tools.iter().find(|t| t.installed) {
        best_installed.tool_id.clone()
    } else {
        requested_proton.to_string()
    };

    let account = select_account_for_mutation(&steam_root, req.account_id.as_deref())?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(home_dir, req.restart_steam, manage_live_steam)?;

    let mut tags = vec!["LinDeck".to_string()];
    if req.recipe_id.as_deref() == Some("genshin-impact") {
        tags.push("原神".to_string());
    }

    let exe_str = resolved_exe.to_string_lossy().into_owned();
    let start_dir_str = start_dir.to_string_lossy().into_owned();

    let entry = upsert_shortcut_file(
        &shortcuts_vdf,
        &UpsertShortcutParams {
            existing_appid_u32: None,
            app_name: app_name.to_string(),
            exe: exe_str.clone(),
            start_dir: start_dir_str,
            icon: None,
            launch_options: Some(launch_options.clone()),
            allow_desktop_config: false, // Critical: disable desktop layout so Steam Input Gamepad works!
            allow_overlay: true,
            tags,
        },
    )?;

    upsert_compat_tool_mapping_file(&config_vdf, entry.appid_u32, &effective_proton)?;

    // Readback verification: guarantee both files contain our exact AppID & Proton mapping before restarting Steam
    let verified_shortcuts = read_shortcuts_file(&shortcuts_vdf)?;
    if !verified_shortcuts.iter().any(|s| s.appid_u32 == entry.appid_u32) {
        return Err(CoreError::CommandFailed(
            "写入 shortcuts.vdf 后回读校验未找到目标快捷方式，已中止操作".into(),
        ));
    }
    let verified_compat = read_compat_tool_mapping_file(&config_vdf);
    if verified_compat
        .get(&entry.appid_u32)
        .map(|c| c.name.as_str())
        != Some(effective_proton.as_str())
    {
        return Err(CoreError::CommandFailed(
            "写入 config.vdf 兼容层映射后回读校验不匹配，请关闭 Steam 后重试".into(),
        ));
    }

    let desktop_shortcut_path = if req.create_desktop_shortcut {
        let created = create_game_desktop_shortcut_with_roots(
            home_dir,
            xdg_data_home,
            entry.appid_u32,
            &entry.app_name,
            manage_live_steam,
        )?;
        Some(created.desktop_path)
    } else {
        None
    };

    let (steam_restarted, needs_steam_restart) =
        finalize_steam_restart(steam_was_running, req.restart_steam, manage_live_steam);

    let mount_note = if req.enable_microsd_mount && removable_mounts.is_empty() {
        "（未检测到 TF 卡，已自动跳过 STEAM_COMPAT_MOUNTS 以防启动报错）"
    } else {
        ""
    };
    let proton_note = if effective_proton != requested_proton {
        format!(
            "（原选 {} 未安装，已自动切换为本机已装 {}）",
            requested_proton, effective_proton
        )
    } else {
        String::new()
    };

    let message = if steam_restarted {
        format!(
            "已将「{}」写入 Steam 并绑定 {}{}{}（已自动重启 Steam 生效）",
            entry.app_name, effective_proton, proton_note, mount_note
        )
    } else {
        format!(
            "已将「{}」写入 Steam 并绑定 {}{}{}（已自动备份 .lindeck.bak）",
            entry.app_name, effective_proton, proton_note, mount_note
        )
    };

    Ok(RegisterNonSteamGameResult {
        appid_u32: entry.appid_u32,
        rungameid: entry.rungameid,
        app_name: entry.app_name,
        exe_path: exe_str,
        proton_tool: effective_proton,
        launch_options,
        account_id: account.account_id,
        shortcuts_vdf_path: shortcuts_vdf.to_string_lossy().into_owned(),
        config_vdf_path: config_vdf.to_string_lossy().into_owned(),
        steam_was_running,
        steam_restarted,
        needs_steam_restart,
        desktop_shortcut_path,
        message,
    })
}

/// Core testable implementation of `register_non_steam_game`.
pub fn register_non_steam_game_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    req: RegisterNonSteamGameRequest,
    manage_live_steam: bool,
) -> CoreResult<RegisterNonSteamGameResult> {
    register_non_steam_game_with_roots_and_mounts(home_dir, xdg_data_home, &[], req, manage_live_steam)
}

/// Inspect whether a `compatdata/<appid>` directory contains protected installed game data
/// (delegates to the shared `steam::compatdata_contains_protected_game_data` guard).
pub(crate) fn compatdata_contains_protected_game_binaries(compat_dir: &Path) -> bool {
    compatdata_contains_protected_game_data(compat_dir)
}

/// Core testable implementation of 1-click auto-repair for an existing broken Steam Non-Steam shortcut.
pub fn repair_managed_game_shortcut_with_roots(
    home_dir: &Path,
    removable_mounts: &[PathBuf],
    steam_libraries: &[PathBuf],
    appid_u32: u32,
    preferred_proton: Option<&str>,
    reset_prefix: bool,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<RepairGameShortcutResult> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_account_for_mutation(&steam_root, account_id)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let shortcuts = read_shortcuts_file(&shortcuts_vdf)?;
    let existing = shortcuts
        .into_iter()
        .find(|s| s.appid_u32 == appid_u32)
        .ok_or_else(|| {
            CoreError::NotFound(format!("未在 Steam 快捷方式中找到 AppID {}", appid_u32))
        })?;

    let (_, _, is_cloud_shortcut, is_native_linux) = classify_shortcut_recipe(&existing);

    if !Path::new(&existing.exe_unquoted).is_file() {
        let target_label = if is_native_linux || is_cloud_shortcut {
            "目标启动文件"
        } else {
            "目标 .exe 文件"
        };
        return Err(CoreError::NotFound(format!(
            "{}不存在，请先重新下载或切换目标：{}",
            target_label, existing.exe_unquoted
        )));
    }

    if is_native_linux {
        let compat_map = read_compat_tool_mapping_file(&config_vdf);
        let current_proton = compat_map
            .get(&appid_u32)
            .map(|c| c.name.trim().to_string())
            .filter(|s| !s.is_empty());

        let mut fixed_items: Vec<String> = Vec::new();
        let parent_dir = Path::new(&existing.exe_unquoted)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| existing.start_dir_unquoted.clone());

        let needs_start_dir_fix = !existing.start_dir_unquoted.ends_with('/');
        let needs_desktop_cfg_fix = existing.allow_desktop_config;
        let needs_overlay_fix = !existing.allow_overlay;

        let steam_was_running =
            ensure_steam_safe_for_vdf_write(home_dir, restart_steam, manage_live_steam)?;

        let removed_compat = remove_compat_tool_mapping_file(&config_vdf, appid_u32)?;
        if removed_compat {
            fixed_items.push(format!(
                "已移除原生 Linux 快捷方式残留的 Proton 兼容层映射（{}）",
                current_proton.as_deref().unwrap_or("CompatToolMapping")
            ));
        } else {
            fixed_items.push("已确认原生 Linux 快捷方式未绑定 Proton 兼容层".into());
        }

        let updated = if needs_start_dir_fix || needs_desktop_cfg_fix || needs_overlay_fix {
            if needs_start_dir_fix {
                fixed_items.push("已补齐起始目录（StartDir）末尾斜杠与标准引号格式".into());
            }
            if needs_desktop_cfg_fix {
                fixed_items.push("已关闭桌面键鼠覆盖（AllowDesktopConfig=0）确保手柄生效".into());
            }
            if needs_overlay_fix {
                fixed_items.push("已开启 Steam 覆盖层（AllowOverlay=1）".into());
            }
            upsert_shortcut_file(
                &shortcuts_vdf,
                &UpsertShortcutParams {
                    existing_appid_u32: Some(appid_u32),
                    app_name: existing.app_name.clone(),
                    exe: existing.exe_unquoted.clone(),
                    start_dir: parent_dir,
                    icon: None,
                    launch_options: Some(existing.launch_options.clone()),
                    allow_desktop_config: false,
                    allow_overlay: true,
                    tags: vec!["LinDeck".into()],
                },
            )?
        } else {
            existing.clone()
        };

        let (steam_restarted, needs_steam_restart) =
            finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);

        let message = format!(
            "已完成原生 Linux 快捷方式「{}」修复（{}）",
            updated.app_name,
            fixed_items.join("；")
        );

        return Ok(RepairGameShortcutResult {
            appid_u32: updated.appid_u32,
            app_name: updated.app_name,
            proton_tool: String::new(),
            launch_options: updated.launch_options,
            fixed_items,
            prefix_reset: false,
            steam_restarted,
            needs_steam_restart,
            message,
        });
    }

    let proton_tools = discover_proton_tools(home_dir, Some(&steam_root), steam_libraries);
    let compat_map = read_compat_tool_mapping_file(&config_vdf);
    let current_proton = compat_map
        .get(&appid_u32)
        .map(|c| c.name.trim().to_string())
        .filter(|s| !s.is_empty());

    // Pick the best ACTUALLY-INSTALLED Proton on disk (preferring explicit installed preference -> current if installed -> recommended installed)
    let chosen_proton = preferred_proton
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|tid| {
            proton_tools
                .iter()
                .any(|t| t.tool_id.eq_ignore_ascii_case(tid) && t.installed)
        })
        .map(String::from)
        .or_else(|| {
            current_proton
                .as_deref()
                .filter(|tid| {
                    proton_tools
                        .iter()
                        .any(|t| t.tool_id.eq_ignore_ascii_case(tid) && t.installed)
                })
                .map(String::from)
        })
        .or_else(|| {
            proton_tools
                .iter()
                .find(|t| t.installed)
                .map(|t| t.tool_id.clone())
        })
        .unwrap_or_else(|| {
            preferred_proton
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| current_proton.clone())
                .unwrap_or_else(|| "proton_experimental".into())
        });

    let mut fixed_items: Vec<String> = Vec::new();

    // 1. Clean dead STEAM_COMPAT_MOUNTS=/run/media/ when no TF card exists
    let (cleaned_launch_options, mount_fixed) =
        strip_dead_microsd_mount_options(&existing.launch_options, removable_mounts);
    if mount_fixed {
        if removable_mounts.is_empty() {
            fixed_items.push("已移除失效的 STEAM_COMPAT_MOUNTS=/run/media/（未插 TF 卡会导致容器启动失败）".into());
        } else {
            fixed_items.push("已将 STEAM_COMPAT_MOUNTS 修正为当前实际 TF 卡挂载路径".into());
        }
    }

    // 2. Normalize StartDir to exact parent directory (ensure_quoted_vdf_dir guarantees trailing `/`)
    let parent_dir = Path::new(&existing.exe_unquoted)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| existing.start_dir_unquoted.clone());
    if !existing.start_dir_unquoted.ends_with('/') {
        fixed_items.push("已补齐起始目录（StartDir）末尾斜杠与标准引号格式".into());
    }

    // 3. Check Proton change
    if current_proton.as_deref() != Some(chosen_proton.as_str()) {
        fixed_items.push(format!(
            "已将兼容层从 {} 修正为本机已安装的 {}",
            current_proton.as_deref().unwrap_or("未绑定"),
            chosen_proton
        ));
    } else {
        fixed_items.push(format!("已重新校验并写入兼容层映射（{}）", chosen_proton));
    }

    if existing.allow_desktop_config {
        fixed_items.push("已关闭桌面键鼠覆盖（AllowDesktopConfig=0）确保手柄生效".into());
    }

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(home_dir, restart_steam, manage_live_steam)?;

    // 4. Optional safe Proton prefix reset (STRICT guard: non-Steam AppID only + refuses if YuanShen.exe inside!)
    let mut prefix_reset = false;
    if reset_prefix {
        if appid_u32 < 0x8000_0000 {
            return Err(CoreError::SecurityViolation(
                "出于安全保护，拒绝重置官方 Steam 游戏前缀".into(),
            ));
        }
        if let Some(compat_str) = find_compatdata_dir(steam_libraries, appid_u32) {
            let compat_p = PathBuf::from(&compat_str);
            if compatdata_contains_protected_game_binaries(&compat_p) {
                return Err(CoreError::SecurityViolation(
                    "检测到该 Proton 前缀内部存放有《原神》游戏本体文件，已自动拦截重置以防丢失 120 GB 数据！".into(),
                ));
            }
            if let Ok(meta) = std::fs::symlink_metadata(&compat_p) {
                if !meta.file_type().is_symlink() && meta.is_dir() {
                    std::fs::remove_dir_all(&compat_p)?;
                    prefix_reset = true;
                    fixed_items.push("已安全清除损坏的 Proton 虚拟 C 盘前缀，下次启动将自动重建".into());
                }
            }
        }
    }

    let updated = upsert_shortcut_file(
        &shortcuts_vdf,
        &UpsertShortcutParams {
            existing_appid_u32: Some(appid_u32),
            app_name: existing.app_name.clone(),
            exe: existing.exe_unquoted.clone(),
            start_dir: parent_dir,
            icon: None,
            launch_options: Some(cleaned_launch_options.clone()),
            allow_desktop_config: false,
            allow_overlay: true,
            tags: vec!["LinDeck".into()],
        },
    )?;

    upsert_compat_tool_mapping_file(&config_vdf, updated.appid_u32, &chosen_proton)?;

    let (steam_restarted, needs_steam_restart) =
        finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);

    let message = format!(
        "已完成「{}」一键自动修复（共修正 {} 项：{}）",
        updated.app_name,
        fixed_items.len(),
        fixed_items.join("；")
    );

    Ok(RepairGameShortcutResult {
        appid_u32: updated.appid_u32,
        app_name: updated.app_name,
        proton_tool: chosen_proton,
        launch_options: cleaned_launch_options,
        fixed_items,
        prefix_reset,
        steam_restarted,
        needs_steam_restart,
        message,
    })
}

/// Core testable implementation of `retarget_non_steam_shortcut`.
/// Keeps the EXACT same `appid_u32` & Proton `compatdata` prefix while switching from installer `.exe`
/// to installed `launcher.exe` or `YuanShen.exe`!
pub fn retarget_non_steam_shortcut_with_roots(
    home_dir: &Path,
    appid_u32: u32,
    new_exe_path: &str,
    new_name: Option<&str>,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<RegisterNonSteamGameResult> {
    let resolved_exe = validate_windows_exe_path(new_exe_path, home_dir)?;
    let start_dir = resolved_exe
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无法解析目标 .exe 所在父目录".into()))?;

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_account_for_mutation(&steam_root, account_id)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let config_vdf = steam_root.join("config/config.vdf");

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(home_dir, restart_steam, manage_live_steam)?;

    let exe_str = resolved_exe.to_string_lossy().into_owned();
    let start_dir_str = start_dir.to_string_lossy().into_owned();

    let updated = retarget_shortcut_file(
        &shortcuts_vdf,
        appid_u32,
        &exe_str,
        &start_dir_str,
        new_name,
        None,
    )?;

    let compat_map = read_compat_tool_mapping_file(&config_vdf);
    let current_proton = compat_map
        .get(&appid_u32)
        .map(|c| c.name.clone())
        .unwrap_or_default();

    let (steam_restarted, needs_steam_restart) =
        finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);

    let message = format!(
        "已无损切换「{}」启动目标至 {}（保留原 AppID {} 与 Proton 前缀，无需重新下载）",
        updated.app_name,
        resolved_exe
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("target.exe"),
        updated.appid_u32
    );

    Ok(RegisterNonSteamGameResult {
        appid_u32: updated.appid_u32,
        rungameid: updated.rungameid,
        app_name: updated.app_name,
        exe_path: exe_str,
        proton_tool: current_proton,
        launch_options: updated.launch_options,
        account_id: account.account_id,
        shortcuts_vdf_path: shortcuts_vdf.to_string_lossy().into_owned(),
        config_vdf_path: config_vdf.to_string_lossy().into_owned(),
        steam_was_running,
        steam_restarted,
        needs_steam_restart,
        desktop_shortcut_path: None,
        message,
    })
}

/// Core testable implementation of `update_game_proton_tool`.
pub fn update_game_proton_tool_with_roots(
    home_dir: &Path,
    appid_u32: u32,
    proton_tool_name: &str,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<UpdateProtonToolResult> {
    let tool = proton_tool_name.trim();
    if tool.is_empty() {
        return Err(CoreError::InvalidInput("Proton 兼容层名称不能为空".into()));
    }
    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let config_vdf = steam_root.join("config/config.vdf");

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(home_dir, restart_steam, manage_live_steam)?;

    upsert_compat_tool_mapping_file(&config_vdf, appid_u32, tool)?;

    let (steam_restarted, needs_steam_restart) =
        finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);

    Ok(UpdateProtonToolResult {
        appid_u32,
        proton_tool: tool.to_string(),
        config_vdf_path: config_vdf.to_string_lossy().into_owned(),
        steam_was_running,
        steam_restarted,
        needs_steam_restart,
        message: if steam_restarted {
            format!(
                "已将 AppID {} 的兼容层切换为 {} 并重启 Steam 生效",
                appid_u32, tool
            )
        } else {
            format!("已将 AppID {} 的兼容层更新为 {}", appid_u32, tool)
        },
    })
}

/// Core testable implementation of `register_cloud_web_shortcut`.
pub fn register_cloud_web_shortcut_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    system_flatpak_app_root: &Path,
    recipe_id: &str,
    display_name: &str,
    account_id: Option<&str>,
    restart_steam: bool,
    create_desktop_shortcut: bool,
    manage_live_steam: bool,
) -> CoreResult<CloudShortcutResult> {
    let url = resolve_official_url(recipe_id, "cn-cloud")?;
    let name = if display_name.trim().is_empty() {
        "云·原神 (官方云游戏)"
    } else {
        display_name.trim()
    };

    let browsers = detect_cloud_browsers_with_roots(home_dir, system_flatpak_app_root);
    let installed_browser = browsers.into_iter().find(|b| b.installed);

    let Some(browser) = installed_browser else {
        if manage_live_steam {
            open_url_via_xdg(&url)?;
        }
        return Ok(CloudShortcutResult {
            mode: "opened_browser".into(),
            browser_app_id: None,
            appid_u32: None,
            rungameid: None,
            url,
            steam_restarted: false,
            needs_steam_restart: false,
            desktop_shortcut_path: None,
            message: "未检测到 Chrome / Edge / Chromium Flatpak，已在默认浏览器打开官方《云·原神》页面；如需加入 Steam 库请先在 Discover 安装 Chrome 或 Edge".into(),
        });
    };

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_account_for_mutation(&steam_root, account_id)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);

    let steam_was_running =
        ensure_steam_safe_for_vdf_write(home_dir, restart_steam, manage_live_steam)?;

    // Native Linux Flatpak browser app-mode shortcut (no Proton CompatToolMapping needed!)
    let launch_options = format!("run {} --app={}", browser.app_id, url);
    let entry = upsert_shortcut_file(
        &shortcuts_vdf,
        &UpsertShortcutParams {
            existing_appid_u32: None,
            app_name: name.to_string(),
            exe: "/usr/bin/flatpak".into(),
            start_dir: "/usr/bin".into(),
            icon: None,
            launch_options: Some(launch_options),
            allow_desktop_config: false,
            allow_overlay: true,
            tags: vec!["LinDeck".into(), "CloudGame".into()],
        },
    )?;

    let desktop_shortcut_path = if create_desktop_shortcut {
        let created = create_game_desktop_shortcut_with_roots(
            home_dir,
            xdg_data_home,
            entry.appid_u32,
            &entry.app_name,
            manage_live_steam,
        )?;
        Some(created.desktop_path)
    } else {
        None
    };

    let (steam_restarted, needs_steam_restart) =
        finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);

    Ok(CloudShortcutResult {
        mode: "steam_shortcut".into(),
        browser_app_id: Some(browser.app_id),
        appid_u32: Some(entry.appid_u32),
        rungameid: Some(entry.rungameid),
        url,
        steam_restarted,
        needs_steam_restart,
        desktop_shortcut_path,
        message: format!(
            "已通过 {} 将「{}」注册为 Steam 非 Steam 云游戏快捷方式（免 120 GB 存储）",
            browser.display_name, entry.app_name
        ),
    })
}

fn sanitize_desktop_value(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\0'))
        .collect::<String>()
        .trim()
        .to_string()
}

fn atomic_write_desktop_file(target: &Path, content: &str) -> CoreResult<()> {
    if let Ok(meta) = std::fs::symlink_metadata(target) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接快捷方式：{}",
                target.display()
            )));
        }
    }
    let parent = target.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的快捷方式路径：{}", target.display()))
    })?;
    std::fs::create_dir_all(parent)?;

    let leaf = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("game.desktop");
    let tmp = parent.join(format!(".{}.{}.tmp", leaf, uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::write(&tmp, content.as_bytes()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&tmp)?.permissions();
        perms.set_mode(0o755);
        if let Err(e) = std::fs::set_permissions(&tmp, perms) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
    }

    if let Err(e) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Core testable implementation of `create_game_desktop_shortcut`.
/// Writes both `~/.local/share/applications/lindeck-game-<appid>.desktop` and `~/Desktop/<name>.desktop`
/// with `Exec=steam steam://rungameid/<64bit_id>` and applies `gio set metadata::trusted true` on Linux.
pub fn create_game_desktop_shortcut_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    appid_u32: u32,
    display_name: &str,
    run_desktop_tools: bool,
) -> CoreResult<DesktopShortcutResult> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }
    let safe_name = sanitize_desktop_value(display_name);
    if safe_name.is_empty() {
        return Err(CoreError::InvalidInput("快捷方式名称不能为空".into()));
    }
    let safe_stem = sanitize_desktop_stem(&safe_name)?;
    let rungameid = compute_shortcut_rungameid(appid_u32);
    let exec_line = format!("steam steam://rungameid/{}", rungameid);

    let desktop_content = format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name={name}\n\
Comment=由 LinDeck 创建的非 Steam 游戏快捷方式（通过 Steam Input 启动以启用手柄）\n\
Exec={exec}\n\
Icon=steam\n\
Terminal=false\n\
Categories=Game;\n\
StartupNotify=true\n",
        name = safe_name,
        exec = exec_line,
    );

    let data_base = xdg_data_home
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home_dir.join(".local/share"));
    let apps_dir = data_base.join("applications");
    let menu_file = apps_dir.join(format!("lindeck-game-{}.desktop", appid_u32));
    let desktop_file = home_dir
        .join("Desktop")
        .join(format!("{}.desktop", safe_stem));

    atomic_write_desktop_file(&menu_file, &desktop_content)?;
    atomic_write_desktop_file(&desktop_file, &desktop_content)?;

    let trusted_applied = if run_desktop_tools {
        apply_game_desktop_trust(&desktop_file, &apps_dir)
    } else {
        false
    };

    Ok(DesktopShortcutResult {
        desktop_path: desktop_file.to_string_lossy().into_owned(),
        menu_path: Some(menu_file.to_string_lossy().into_owned()),
        icon_path: None,
        exec_target: exec_line,
        trusted_applied,
        message: format!(
            "已为「{}」生成桌面图标与开始菜单快捷方式（通过 Steam Input 启动，自动启用手柄）",
            safe_name
        ),
    })
}

#[cfg(target_os = "linux")]
fn apply_game_desktop_trust(desktop_file: &Path, apps_dir: &Path) -> bool {
    let trusted = host_command("gio")
        .args([
            "set",
            &desktop_file.to_string_lossy(),
            "metadata::trusted",
            "true",
        ])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let _ = host_command("update-desktop-database").arg(apps_dir).output();
    trusted
}

#[cfg(not(target_os = "linux"))]
fn apply_game_desktop_trust(_desktop_file: &Path, _apps_dir: &Path) -> bool {
    false
}

/// Resolve the official MiHoYo / HoYoverse download-porter endpoint for a given recipe & edition.
pub fn resolve_official_installer_porter_url(
    recipe_id: &str,
    edition_id: &str,
) -> CoreResult<&'static str> {
    match (recipe_id.trim(), edition_id.trim()) {
        ("genshin-impact", "cn-official") => Ok(GENSHIN_CN_OFFICIAL_PORTER_URL),
        ("genshin-impact", "global") => Ok(GENSHIN_GLOBAL_OFFICIAL_PORTER_URL),
        _ => Err(CoreError::InvalidInput(format!(
            "当前版本（{}/{}）暂不支持内置直连下载官方安装包",
            recipe_id, edition_id
        ))),
    }
}

/// Strictly validate an official installer HTTPS-443 CDN URL against `ALLOWED_OFFICIAL_INSTALLER_CDN_HOSTS`.
pub fn validate_official_installer_cdn_url(url: &str) -> CoreResult<()> {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "官方安装器链接包含非法空白或控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝非 HTTPS 官方安装器链接：{}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(format!(
            "官方安装器链接格式非法：{}",
            trimmed
        )));
    }
    let (host, port_opt) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Some(port) = port_opt {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝非 443 端口的官方安装器链接：{}",
                trimmed
            )));
        }
    }
    let host_lower = host.to_ascii_lowercase();
    if !ALLOWED_OFFICIAL_INSTALLER_CDN_HOSTS
        .iter()
        .any(|allowed| *allowed == host_lower)
    {
        return Err(CoreError::SecurityViolation(format!(
            "官方安装器重定向域名不在白名单内：{}",
            host_lower
        )));
    }
    Ok(())
}

/// Extract a sanitized `.exe` filename from a validated official installer CDN URL.
pub fn extract_safe_exe_filename_from_url(url: &str) -> CoreResult<String> {
    validate_official_installer_cdn_url(url)?;
    let no_query = url.trim().split(['?', '#']).next().unwrap_or("");
    let leaf = no_query.rsplit('/').next().unwrap_or("").trim();
    if leaf.is_empty() || !leaf.to_ascii_lowercase().ends_with(".exe") {
        return Err(CoreError::InvalidInput(format!(
            "无法从官方 CDN 地址解析有效的 .exe 文件名：{}",
            url
        )));
    }
    validate_single_entry_name(leaf)
}

/// Parse the last `Location:` redirect header from raw HTTP response headers.
pub fn parse_http_redirect_location(headers_text: &str) -> Option<String> {
    let mut location: Option<String> = None;
    for raw_line in headers_text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("location") {
                let val = value.trim();
                if !val.is_empty() {
                    location = Some(val.to_string());
                }
            }
        }
    }
    location
}

/// Parse `Content-Length:` header value from raw HTTP response headers.
pub fn parse_http_content_length(headers_text: &str) -> Option<u64> {
    let mut found: Option<u64> = None;
    for raw_line in headers_text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(v) = value.trim().parse::<u64>() {
                    if v > 0 {
                        found = Some(v);
                    }
                }
            }
        }
    }
    found
}

/// Verify that a downloaded file starts with Windows PE `MZ` magic bytes and meets minimum size.
pub fn verify_pe_mz_header(path: &Path, min_bytes: u64) -> CoreResult<u64> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "安装器文件非法或为符号链接：{}",
            path.display()
        )));
    }
    let size = meta.len();
    if size < min_bytes {
        return Err(CoreError::InvalidInput(format!(
            "下载文件体积异常（仅 {} 字节），请检查网络后重试",
            size
        )));
    }
    let mut f = std::fs::File::open(path)?;
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic)?;
    if &magic != b"MZ" {
        return Err(CoreError::SecurityViolation(
            "下载文件不是有效的 Windows .exe 安装程序（缺少 PE MZ 文件头）".into(),
        ));
    }
    Ok(size)
}

/// Check if an xdg default-web-browser desktop id is actually SteamOS's Discover / browser-install stub.
pub fn is_discover_or_browser_stub_desktop_id(desktop_id: &str) -> bool {
    let lower = desktop_id.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.contains("discover")
        || lower.contains("firefox-stub")
        || lower.contains("chrome-stub")
        || lower.contains("browser-stub")
        || lower.contains("install-firefox")
}

#[cfg(target_os = "linux")]
fn detect_real_linux_browser(home_dir: &Path) -> Option<(String, Vec<String>)> {
    // 1. Native binaries in standard system paths
    for bin in LINUX_REAL_BROWSER_BINS {
        for dir in ["/usr/bin", "/usr/local/bin", "/bin"] {
            let candidate = Path::new(dir).join(bin);
            if candidate.is_file() {
                return Some((candidate.to_string_lossy().into_owned(), Vec::new()));
            }
        }
    }
    // 2. Installed Flatpak browsers (common on SteamOS Desktop Mode)
    let sys_fp = Path::new("/var/lib/flatpak/app");
    let user_fp = home_dir.join(".local/share/flatpak/app");
    for app_id in LINUX_REAL_FLATPAK_BROWSERS {
        if sys_fp.join(app_id).join("current").is_dir()
            || user_fp.join(app_id).join("current").is_dir()
            || check_flatpak_cli_installed(app_id)
        {
            return Some((
                "flatpak".into(),
                vec!["run".into(), (*app_id).to_string()],
            ));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn open_url_via_xdg(url: &str) -> CoreResult<()> {
    use std::process::Stdio;
    validate_official_https_url(url)?;

    let home = resolve_home_dir();
    let default_handler = host_command("xdg-settings")
        .args(["get", "default-web-browser"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let real_browser = detect_real_linux_browser(&home);

    // If default handler is missing or points to Discover/firefox-stub, NEVER silently launch Discover!
    if is_discover_or_browser_stub_desktop_id(&default_handler) {
        if let Some((cmd, prefix_args)) = real_browser {
            let mut proc = host_command(&cmd);
            proc.args(&prefix_args)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    CoreError::CommandFailed(format!("启动已安装浏览器打开官方页面失败：{}", e))
                })?;
            return Ok(());
        }
        return Err(CoreError::NotFound(
            "当前 SteamOS 尚未安装网页浏览器（直接跳转网址会被系统导向 Discover 商店）。无需装浏览器，请直接点击「一键直接下载官方米哈游启动器」由 LinDeck 直接下载，或点「复制官网链接」！".into(),
        ));
    }

    // Even if default handler looks non-empty, verify a real browser exists when xdg-open might still be stubbed
    if real_browser.is_none() && default_handler.to_ascii_lowercase().contains("firefox") {
        return Err(CoreError::NotFound(
            "检测到 SteamOS 默认 Firefox 快捷方式尚未真正安装浏览器（打开会转入 Discover）。无需装浏览器，请直接点击「一键直接下载官方米哈游启动器」由 LinDeck 直接下载！".into(),
        ));
    }

    host_command("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("调用 xdg-open 打开官方页面失败：{}", e)))?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn open_url_via_xdg(url: &str) -> CoreResult<()> {
    validate_official_https_url(url)?;
    Err(CoreError::UnsupportedPlatform(
        "打开系统默认浏览器仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

fn read_xdg_data_home_env() -> Option<PathBuf> {
    std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

// ==================== Public Production Entry Points ====================

/// Inspect Steam accounts, running state, Proton/GE-Proton tools, storage volumes,
/// detected installers/installations, managed shortcuts, and Game Hub catalog.
pub fn inspect_game_hub() -> GameHubOverview {
    inspect_game_hub_for_account(None)
}

/// Inspect Game Hub state for an explicitly selected Steam `account_id` (or the most recent account if `None`).
pub fn inspect_game_hub_for_account(account_id: Option<&str>) -> GameHubOverview {
    let home = resolve_home_dir();
    let removable = discover_removable_media_dirs();
    let libs = discover_steam_libraries(&home);
    let steam_running = is_steam_running(&home);
    let xdg = read_xdg_data_home_env();
    inspect_game_hub_with_roots_for_account(
        &home,
        &removable,
        &libs,
        steam_running,
        xdg.as_deref(),
        Path::new("/var/lib/flatpak/app"),
        account_id,
    )
}

/// Open an official allowlisted HTTPS portal/download page (guarding against SteamOS Discover stub!).
pub fn open_game_official_url(
    recipe_id: &str,
    edition_id: &str,
) -> CoreResult<OpenOfficialUrlResult> {
    let url = resolve_official_url(recipe_id, edition_id)?;
    open_url_via_xdg(&url)?;
    Ok(OpenOfficialUrlResult {
        recipe_id: recipe_id.to_string(),
        edition_id: edition_id.to_string(),
        url: url.clone(),
        message: format!("已在系统浏览器打开官方页面：{}", url),
    })
}

/// Pure testable step result for official installer HTTP redirect resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallerRedirectStep {
    Redirect(String),
    ResolvedExe(String),
}

/// Evaluate one HTTP response hop during official installer CDN redirect resolution.
pub fn classify_installer_redirect_hop(
    status: u16,
    location: Option<&str>,
    current_url: &str,
) -> CoreResult<InstallerRedirectStep> {
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        let raw_loc = location
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CoreError::CommandFailed(format!(
                    "官方下载地址返回 HTTP {} 但缺少 Location 重定向头",
                    status
                ))
            })?;
        let next_url = resolve_redirect_target_url(current_url, raw_loc)?;
        validate_official_installer_cdn_url(&next_url)?;
        return Ok(InstallerRedirectStep::Redirect(next_url));
    }

    if matches!(status, 200 | 206) {
        validate_official_installer_cdn_url(current_url)?;
        let is_exe = current_url
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .ends_with(".exe");
        if is_exe {
            return Ok(InstallerRedirectStep::ResolvedExe(current_url.to_string()));
        }
        return Err(CoreError::CommandFailed(
            "官方接口未返回有效的 .exe 安装包地址".into(),
        ));
    }

    Err(CoreError::CommandFailed(format!(
        "官方下载地址返回异常 HTTP 状态码 {}",
        status
    )))
}

/// Only reuse an existing `.exe` in `~/Downloads` when remote `HEAD` returned a known `total_bytes > 0`
/// and the local file matches `total_bytes` exactly (never trust partial `.exe` when `HEAD` fails!).
pub fn should_reuse_existing_installer(existing_size: u64, total_bytes: u64) -> bool {
    total_bytes > 0 && existing_size == total_bytes
}

/// Discard stale `.part` file whenever `part_len >= total_bytes` (prevents HTTP 416 loop on equal-size corrupt `.part`).
pub fn should_discard_installer_part(part_len: u64, total_bytes: u64) -> bool {
    total_bytes > 0 && part_len >= total_bytes
}

/// Directly download the official MiHoYo / HoYoverse PC launcher `.exe` into `~/Downloads/`
/// with strict HTTPS-443 hop-by-hop domain allowlist, breakpoint resume, live progress tracking,
/// and Windows PE (`MZ`) header verification — ZERO browser required!
pub fn download_game_official_installer(
    recipe_id: &str,
    edition_id: &str,
) -> CoreResult<DownloadOfficialInstallerResult> {
    let porter_url = resolve_official_installer_porter_url(recipe_id, edition_id)?;
    validate_official_installer_cdn_url(porter_url)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        use std::time::{Duration, Instant};

        {
            let mut p = installer_progress_lock().lock();
            if p.active {
                return Err(CoreError::InvalidInput(
                    "已有官方启动器下载任务正在进行中，请等待完成".into(),
                ));
            }
            *p = GameInstallerDownloadProgress {
                active: true,
                recipe_id: recipe_id.to_string(),
                edition_id: edition_id.to_string(),
                file_name: String::new(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 0.0,
                speed_bps: 0,
                stage: "resolving".into(),
                message: "正在向官方接口解析最新版米哈游启动器下载地址…".into(),
                error: None,
            };
        }

        let finish_err = |err: CoreError| -> CoreError {
            let mut p = installer_progress_lock().lock();
            p.active = false;
            p.stage = "error".into();
            p.error = Some(err.to_string());
            p.message = err.to_string();
            err
        };

        // 1. Resolve official 302 redirect cleanly without blindly following external hosts
        let mut current_url = porter_url.to_string();
        let mut resolved_cdn_url: Option<String> = None;
        for _hop in 0..6 {
            validate_official_installer_cdn_url(&current_url).map_err(&finish_err)?;
            let out = host_command("curl")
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
                    "--connect-timeout",
                    "15",
                    "--max-time",
                    "25",
                    "-A",
                    "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.8",
                    &current_url,
                ])
                .output()
                .map_err(|e| {
                    finish_err(CoreError::CommandFailed(format!(
                        "调用 curl 解析官方下载地址失败：{}",
                        e
                    )))
                })?;

            if !out.status.success() {
                let stderr_s = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
                return Err(finish_err(CoreError::CommandFailed(if stderr_s.is_empty() {
                    format!("解析官方下载地址失败（{}）", out.status)
                } else {
                    format!("解析官方下载地址失败：{}", stderr_s)
                })));
            }

            let headers = String::from_utf8_lossy(&out.stdout);
            let (status, location) = parse_http_redirect_header(&headers);
            match classify_installer_redirect_hop(status, location.as_deref(), &current_url)
                .map_err(&finish_err)?
            {
                InstallerRedirectStep::Redirect(next_url) => {
                    current_url = next_url;
                }
                InstallerRedirectStep::ResolvedExe(final_url) => {
                    resolved_cdn_url = Some(final_url);
                    break;
                }
            }
        }

        let cdn_url = resolved_cdn_url.ok_or_else(|| {
            finish_err(CoreError::CommandFailed(
                "未能从官方接口解析出有效的 .exe 安装包地址，请检查 Wi-Fi 网络连接后重试".into(),
            ))
        })?;
        let file_name = extract_safe_exe_filename_from_url(&cdn_url).map_err(&finish_err)?;

        // 2. Query remote Content-Length via HEAD (validated HTTPS-443 CDN URL)
        let total_bytes = host_command("curl")
            .args([
                "-sS",
                "-I",
                "--max-redirs",
                "0",
                "--proto",
                "=https",
                "--connect-timeout",
                "15",
                "--max-time",
                "20",
                "-A",
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.8",
                &cdn_url,
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse_http_content_length(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(0);

        let home = resolve_home_dir();
        let downloads_dir = home.join("Downloads");
        std::fs::create_dir_all(&downloads_dir).map_err(|e| finish_err(e.into()))?;
        let final_path = downloads_dir.join(&file_name);
        let part_path = downloads_dir.join(format!(".{}.lindeck.part", file_name));

        // Refuse overwriting symlinks
        if let Ok(meta) = std::fs::symlink_metadata(&final_path) {
            if meta.file_type().is_symlink() {
                return Err(finish_err(CoreError::SecurityViolation(format!(
                    "拒绝覆盖符号链接路径：{}",
                    final_path.display()
                ))));
            }
        }
        if let Ok(meta) = std::fs::symlink_metadata(&part_path) {
            if meta.file_type().is_symlink() {
                return Err(finish_err(CoreError::SecurityViolation(format!(
                    "拒绝写入符号链接临时文件：{}",
                    part_path.display()
                ))));
            }
        }

        // 3. Instant reuse if exact intact official installer already exists in ~/Downloads
        if final_path.is_file() {
            if let Ok(existing_size) = verify_pe_mz_header(&final_path, MIN_OFFICIAL_INSTALLER_BYTES)
            {
                if should_reuse_existing_installer(existing_size, total_bytes) {
                    let mut p = installer_progress_lock().lock();
                    p.active = false;
                    p.file_name = file_name.clone();
                    p.downloaded_bytes = existing_size;
                    p.total_bytes = existing_size;
                    p.percent = 100.0;
                    p.speed_bps = 0;
                    p.stage = "done".into();
                    p.message = format!("下载目录已存在完整官方安装包 {}，已直接选用！", file_name);
                    return Ok(DownloadOfficialInstallerResult {
                        recipe_id: recipe_id.to_string(),
                        edition_id: edition_id.to_string(),
                        file_name: file_name.clone(),
                        file_path: final_path.to_string_lossy().into_owned(),
                        size_bytes: existing_size,
                        resolved_url: cdn_url,
                        reused_existing: true,
                        message: format!(
                            "下载目录已存在完整的官方启动器安装包 {}（已自动填入步骤 2）",
                            file_name
                        ),
                    });
                }
            }
        }

        // If stale .part is >= remote total_bytes, discard it before resuming to prevent HTTP 416 loops
        if let Ok(m) = std::fs::metadata(&part_path) {
            if should_discard_installer_part(m.len(), total_bytes) {
                let _ = std::fs::remove_file(&part_path);
            }
        }

        {
            let mut p = installer_progress_lock().lock();
            p.file_name = file_name.clone();
            p.total_bytes = total_bytes;
            p.stage = "downloading".into();
            p.message = format!("正在直连官方 CDN 下载 {}…", file_name);
        }

        // 4. Download via curl with breakpoint resume & live progress polling
        let mut child = host_command("curl")
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--max-redirs",
                "0",
                "--proto",
                "=https",
                "--continue-at",
                "-",
                "--connect-timeout",
                "20",
                "--speed-time",
                "30",
                "--speed-limit",
                "1024",
                "-A",
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.8",
                "-o",
            ])
            .arg(&part_path)
            .arg(&cdn_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                finish_err(CoreError::CommandFailed(format!(
                    "启动 curl 下载官方启动器失败：{}",
                    e
                )))
            })?;

        let started_at = Instant::now();
        let initial_part_bytes = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        let mut last_sample_time = started_at;
        let mut last_sample_bytes = initial_part_bytes;
        let mut smooth_speed_bps: u64 = 0;

        let exit_status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {
                    let now = Instant::now();
                    let cur_bytes = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                    let dt = now.duration_since(last_sample_time).as_secs_f64();
                    if dt >= 0.45 {
                        let delta = cur_bytes.saturating_sub(last_sample_bytes);
                        let inst_speed = (delta as f64 / dt) as u64;
                        smooth_speed_bps = if smooth_speed_bps == 0 {
                            inst_speed
                        } else {
                            (smooth_speed_bps * 2 + inst_speed) / 3
                        };
                        last_sample_time = now;
                        last_sample_bytes = cur_bytes;
                    }
                    let pct = if total_bytes > 0 {
                        ((cur_bytes as f64 / total_bytes as f64) * 100.0).min(99.5)
                    } else {
                        0.0
                    };
                    {
                        let mut p = installer_progress_lock().lock();
                        p.downloaded_bytes = cur_bytes;
                        p.total_bytes = total_bytes;
                        p.percent = pct;
                        p.speed_bps = smooth_speed_bps;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(finish_err(CoreError::CommandFailed(format!(
                        "等待下载进程失败：{}",
                        e
                    ))));
                }
            }
        };

        if !exit_status.success() {
            let mut err_buf = String::new();
            if let Some(mut se) = child.stderr.take() {
                let _ = se.read_to_string(&mut err_buf);
            }
            return Err(finish_err(CoreError::CommandFailed(format!(
                "官方启动器下载中断（再次点击可断点续传）：{}",
                err_buf.trim()
            ))));
        }

        // 5. Verify PE header & total size before atomic rename
        {
            let mut p = installer_progress_lock().lock();
            p.stage = "verifying".into();
            p.percent = 99.8;
            p.message = format!("下载完成，正在校验 {} 完整性…", file_name);
        }

        let final_size = match verify_pe_mz_header(&part_path, MIN_OFFICIAL_INSTALLER_BYTES) {
            Ok(sz) => {
                if total_bytes > 0 && sz != total_bytes {
                    let _ = std::fs::remove_file(&part_path);
                    return Err(finish_err(CoreError::CommandFailed(format!(
                        "下载文件大小不匹配（实际 {} 字节，预期 {} 字节），已清理损坏临时文件，请重试",
                        sz, total_bytes
                    ))));
                }
                sz
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part_path);
                return Err(finish_err(e));
            }
        };

        std::fs::rename(&part_path, &final_path).map_err(|e| finish_err(e.into()))?;

        {
            let mut p = installer_progress_lock().lock();
            p.active = false;
            p.file_name = file_name.clone();
            p.downloaded_bytes = final_size;
            p.total_bytes = final_size;
            p.percent = 100.0;
            p.speed_bps = 0;
            p.stage = "done".into();
            p.message = format!("已下载官方启动器 {} 到下载目录！", file_name);
        }

        Ok(DownloadOfficialInstallerResult {
            recipe_id: recipe_id.to_string(),
            edition_id: edition_id.to_string(),
            file_name: file_name.clone(),
            file_path: final_path.to_string_lossy().into_owned(),
            size_bytes: final_size,
            resolved_url: cdn_url,
            reused_existing: false,
            message: format!(
                "已从官方 CDN 下载 {} 到 ~/Downloads 并自动填入步骤 2！",
                file_name
            ),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "内置官方启动器直连下载仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Open a native KDE (`kdialog`) or GTK (`zenity`) file picker to choose a Windows `.exe` file.
pub fn pick_game_exe_path(start_in_downloads: bool) -> CoreResult<Option<String>> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let preferred = if start_in_downloads {
            home.join("Downloads")
        } else {
            let games = home.join("Games");
            if games.is_dir() {
                games
            } else {
                home.join("Downloads")
            }
        };
        let start_str = if preferred.is_dir() {
            preferred.to_string_lossy().into_owned()
        } else {
            home.to_string_lossy().into_owned()
        };

        let kd = host_command("kdialog")
            .args([
                "--title",
                "选择 Windows .exe 启动器或游戏主程序 - LinDeck",
                "--getopenfilename",
                &start_str,
                "*.exe *.EXE|Windows 可执行程序 (.exe)",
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
                "--title=选择 Windows .exe 启动器或游戏主程序 - LinDeck",
                "--file-filter=Windows 程序 (*.exe) | *.exe *.EXE",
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
            "未检测到系统文件选择器（kdialog / zenity），请直接输入 .exe 路径".into(),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = start_in_downloads;
        Err(CoreError::UnsupportedPlatform(
            "原生文件选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

/// Register a Windows `.exe` (installer or installed game) as a Steam Non-Steam Game with Proton + real microSD mount.
pub fn register_non_steam_game(
    req: RegisterNonSteamGameRequest,
) -> CoreResult<RegisterNonSteamGameResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        let removable = discover_removable_media_dirs();
        register_non_steam_game_with_roots_and_mounts(&home, xdg.as_deref(), &removable, req, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = req;
        Err(CoreError::UnsupportedPlatform(
            "写入 Steam 非 Steam 游戏快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// 1-click auto-repair for an existing Non-Steam game shortcut: strips dead `STEAM_COMPAT_MOUNTS`,
/// normalizes `StartDir/`, re-binds an actually-installed Proton, and optionally resets a damaged prefix
/// (strictly refusing if `YuanShen.exe` / `GenshinImpact.exe` resides inside `compatdata`).
pub fn repair_managed_game_shortcut(
    appid_u32: u32,
    preferred_proton: Option<&str>,
    reset_prefix: bool,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<RepairGameShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let removable = discover_removable_media_dirs();
        let libs = discover_steam_libraries(&home);
        repair_managed_game_shortcut_with_roots(
            &home,
            &removable,
            &libs,
            appid_u32,
            preferred_proton,
            reset_prefix,
            account_id,
            restart_steam,
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (appid_u32, preferred_proton, reset_prefix, account_id, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "一键修复 Steam 非 Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Trigger Steam to install an allowlisted official Valve Proton or Steam Linux Runtime 3.0 (sniper) tool.
pub fn install_steam_runtime_tool(appid: u64) -> CoreResult<InstallSteamRuntimeResult> {
    let uri = trigger_steam_install_tool(appid)?;
    let label = match appid {
        1493710 => "Proton Experimental",
        3658110 => "Proton 10.0",
        4628710 => "Proton 11.0",
        2805730 => "Proton 9.0",
        2180100 => "Proton Hotfix",
        2348590 => "Proton 8.0",
        1887720 => "Proton 7.0",
        STEAM_LINUX_RUNTIME_SNIPER_APPID => "Steam Linux Runtime 3.0 (sniper)",
        _ => "Steam 兼容运行时",
    };
    Ok(InstallSteamRuntimeResult {
        appid,
        steam_uri: uri,
        message: format!(
            "已拉起 Steam 安装 {}（国内走 Steam CDN 满速下载），装完点「刷新扫描」即可立即使用！",
            label
        ),
    })
}

#[cfg(target_os = "linux")]
fn read_bounded_log_tail(path: &Path, max_bytes: usize) -> String {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len == 0 {
        return String::new();
    }
    let start = len.saturating_sub(max_bytes as u64);
    let _ = f.seek(SeekFrom::Start(start));
    let mut buf = Vec::new();
    let _ = f.take(max_bytes as u64).read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf).into_owned();
    // Keep up to the last 24 non-empty lines for clean UI display
    let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = if lines.len() > 24 {
        &lines[lines.len() - 24..]
    } else {
        &lines[..]
    };
    tail.join("\n")
}

/// Pure resolved launch plan for HoYoPlay / 米哈游启动器 (`launcher.exe` / `HYP.exe`),
/// preventing Win32 `2-0 找不到文件` errors caused by cross-prefix `compatdata` mismatches,
/// stale `config.ini` version folders, or missing `HYP.exe` core files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoYoPlayUpdaterLaunchPlan {
    pub effective_exe: PathBuf,
    pub effective_cwd: PathBuf,
    pub effective_compat_dir: PathBuf,
    pub switched_to_owning_prefix: bool,
    pub resolved_direct_hyp_exe: bool,
    pub note: Option<String>,
    pub missing_hyp_error: Option<String>,
}

/// If `path` resides under `<steamlib>/steamapps/compatdata/<id>/pfx/...`, return `<steamlib>/steamapps/compatdata/<id>`.
pub fn extract_compatdata_prefix_from_path(path: &Path) -> Option<PathBuf> {
    let mut acc = PathBuf::new();
    let comps: Vec<_> = path.components().collect();
    for (idx, comp) in comps.iter().enumerate() {
        acc.push(comp.as_os_str());
        if comp
            .as_os_str()
            .to_str()
            .map(|s| s.eq_ignore_ascii_case("compatdata"))
            .unwrap_or(false)
        {
            if let Some(id_comp) = comps.get(idx + 1) {
                let id_str = id_comp.as_os_str().to_string_lossy();
                if !id_str.is_empty() && id_str.chars().all(|c| c.is_ascii_digit()) {
                    let mut prefix = acc.clone();
                    prefix.push(id_comp.as_os_str());
                    return Some(prefix);
                }
            }
        }
    }
    None
}

fn parse_dotted_version_key(name: &str) -> Option<Vec<u64>> {
    let parts: Vec<&str> = name.trim().split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    let mut nums = Vec::with_capacity(parts.len());
    for p in parts {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        nums.push(p.parse::<u64>().ok()?);
    }
    Some(nums)
}

fn find_case_insensitive_file(dir: &Path, target_lower: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                if fname.to_ascii_lowercase() == target_lower {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Find the highest-version valid `HYP.exe` inside a HoYoPlay / 米哈游启动器 directory
/// (checks versioned subfolders like `1.20.1.392/HYP.exe` and direct `HYP.exe`).
pub fn find_hoyoplay_hyp_exe_in_dir(launcher_dir: &Path) -> Option<(Option<String>, PathBuf)> {
    let mut versioned: Vec<(Vec<u64>, String, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(launcher_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            if let Some(ver_key) = parse_dotted_version_key(&dir_name) {
                if let Some(hyp) = find_case_insensitive_file(&p, "hyp.exe") {
                    versioned.push((ver_key, dir_name, hyp));
                }
            }
        }
    }
    versioned.sort_by(|a, b| b.0.cmp(&a.0));
    if let Some((_, ver_name, hyp_path)) = versioned.into_iter().next() {
        return Some((Some(ver_name), hyp_path));
    }
    find_case_insensitive_file(launcher_dir, "hyp.exe").map(|p| (None, p))
}

/// Read configured version from HoYoPlay `config.ini` (`version=` / `cur_version=` / `hyp_version=`).
fn read_hoyoplay_config_ini_version(launcher_dir: &Path) -> Option<String> {
    let cfg = find_case_insensitive_file(launcher_dir, "config.ini")?;
    let raw = std::fs::read_to_string(cfg).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let kl = k.trim().to_ascii_lowercase();
            if matches!(kl.as_str(), "version" | "cur_version" | "hyp_version" | "launcher_version") {
                let val = v.trim().trim_matches('"');
                if !val.is_empty() && parse_dotted_version_key(val).is_some() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

fn find_launcher_exe_inside_prefix(compat_dir: &Path) -> Option<PathBuf> {
    let drive_c = compat_dir.join("pfx/drive_c");
    if !drive_c.is_dir() {
        return None;
    }
    const CANDIDATES: &[&str] = &[
        "Program Files/miHoYo Launcher",
        "Program Files/HoYoPlay",
        "Program Files/米哈游launcher",
        "Program Files/米哈游启动器",
        "Program Files (x86)/miHoYo Launcher",
        "Program Files (x86)/HoYoPlay",
        "Program Files (x86)/米哈游launcher",
        "Program Files (x86)/米哈游启动器",
    ];
    for rel in CANDIDATES {
        let dir = drive_c.join(rel);
        if dir.is_dir() {
            if let Some(exe) = find_case_insensitive_file(&dir, "launcher.exe") {
                return Some(exe);
            }
            if let Some((_, hyp)) = find_hoyoplay_hyp_exe_in_dir(&dir) {
                return Some(hyp);
            }
        }
    }
    None
}

/// Check Wine `user.reg` / `system.reg` for a stale HoYoPlay `HYP.exe` version folder
/// that no longer exists inside `launcher_dir` (e.g. `1.20.1.392\\HYP.exe` missing after update).
fn wine_registry_points_to_missing_hyp_version(
    compat_dir: &Path,
    launcher_dir: &Path,
) -> bool {
    let pfx = compat_dir.join("pfx");
    for reg_name in ["user.reg", "system.reg"] {
        let reg_path = pfx.join(reg_name);
        let Ok(raw) = std::fs::read_to_string(&reg_path) else {
            continue;
        };
        let lower = raw.to_ascii_lowercase();
        if !lower.contains("hyp.exe") && !lower.contains("mihoyo") {
            continue;
        }
        for line in raw.lines() {
            let line_lower = line.to_ascii_lowercase();
            if let Some(pos) = line_lower.find("hyp.exe") {
                let before = &line[..pos];
                // Extract path segment immediately before `\HYP.exe` or `\\HYP.exe`
                let trimmed = before.trim_end_matches(['\\', '/']);
                if let Some(ver_seg) = trimmed.rsplit(['\\', '/']).next() {
                    if parse_dotted_version_key(ver_seg).is_some()
                        && find_case_insensitive_file(&launcher_dir.join(ver_seg), "hyp.exe").is_none()
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Resolve the safe effective executable, working directory, and `compatdata` prefix
/// when launching HoYoPlay / 米哈游启动器 (`launcher.exe` / `HYP.exe`).
pub fn resolve_hoyoplay_updater_launch_plan(
    resolved_exe: &Path,
    default_compat_dir: &Path,
) -> HoYoPlayUpdaterLaunchPlan {
    let mut effective_exe = resolved_exe.to_path_buf();
    let mut effective_compat_dir = default_compat_dir.to_path_buf();
    let mut switched_to_owning_prefix = false;
    let mut resolved_direct_hyp_exe = false;
    let mut notes: Vec<String> = Vec::new();

    // 1. Cross-prefix trap detection: if `resolved_exe` lives inside `compatdata/<other_id>/pfx/drive_c/...`,
    //    launching it under `default_compat_dir` makes `C:\Program Files\...\HYP.exe` return Win32 `2-0 找不到文件`!
    if let Some(owner_prefix) = extract_compatdata_prefix_from_path(&effective_exe) {
        if owner_prefix != default_compat_dir {
            if let Some(local_launcher) = find_launcher_exe_inside_prefix(default_compat_dir) {
                effective_exe = local_launcher;
                notes.push("已自动改用当前原神快捷方式原前缀内的启动器，避免跨前缀报 2-0 找不到文件".into());
            } else {
                effective_compat_dir = owner_prefix;
                switched_to_owning_prefix = true;
                notes.push("已自动切换至启动器所属 compatdata 前缀拉起（修复跨前缀 C:\\Program Files\\...\\HYP.exe 报 2-0 找不到文件）".into());
            }
        }
    }

    let exe_lower = effective_exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut effective_cwd = effective_exe
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    // 2. When launching `launcher.exe`, inspect its directory for versioned `<ver>/HYP.exe` integrity!
    if exe_lower == "launcher.exe" {
        let launcher_dir = effective_cwd.clone();
        let path_lower = launcher_dir.to_string_lossy().to_ascii_lowercase();
        let looks_like_hoyo = path_lower.contains("mihoyo")
            || path_lower.contains("hoyoplay")
            || path_lower.contains("米哈游")
            || find_case_insensitive_file(&launcher_dir, "config.ini").is_some();

        let drive_c_root = effective_compat_dir.join("pfx/drive_c");
        let inside_effective_drive_c = effective_exe.starts_with(&drive_c_root);
        let cfg_version = read_hoyoplay_config_ini_version(&launcher_dir);
        let cfg_version_missing_hyp = cfg_version
            .as_deref()
            .map(|v| find_case_insensitive_file(&launcher_dir.join(v), "hyp.exe").is_none())
            .unwrap_or(false);
        let reg_points_missing_hyp =
            wine_registry_points_to_missing_hyp_version(&effective_compat_dir, &launcher_dir);

        if let Some((found_ver, hyp_path)) = find_hoyoplay_hyp_exe_in_dir(&launcher_dir) {
            // If `launcher.exe` sits outside effective `drive_c`, OR `config.ini` / Wine registry
            // points to a missing/stale version folder (e.g. `1.20.1.392\HYP.exe`), launch the
            // verified existing `<ver>/HYP.exe` directly so `launcher.exe` cannot throw `2-0`!
            if !inside_effective_drive_c || cfg_version_missing_hyp || reg_points_missing_hyp {
                effective_exe = hyp_path;
                if let Some(parent) = effective_exe.parent() {
                    effective_cwd = parent.to_path_buf();
                }
                resolved_direct_hyp_exe = true;
                let ver_tag = found_ver.unwrap_or_else(|| "当前目录".into());
                notes.push(format!(
                    "已自动直连实际存在的启动器核心 {}/HYP.exe（绕过 launcher.exe 过期路径导致的 2-0 找不到文件）",
                    ver_tag
                ));
            }
        } else if looks_like_hoyo {
            let ver_hint = cfg_version
                .map(|v| format!("（配置期望版本目录：{}/HYP.exe）", v))
                .unwrap_or_default();
            return HoYoPlayUpdaterLaunchPlan {
                effective_exe,
                effective_cwd,
                effective_compat_dir,
                switched_to_owning_prefix,
                resolved_direct_hyp_exe,
                note: None,
                missing_hyp_error: Some(format!(
                    "启动器目录「{}」中缺少核心文件 HYP.exe{}，直接运行 launcher.exe 会弹出「2-0 找不到文件」。请点击卡片下方「重跑安装包修复启动器」覆盖修复启动器核心（不会删除 120 GB 原神游戏本体）。",
                    launcher_dir.display(),
                    ver_hint
                )),
            };
        }
    }

    HoYoPlayUpdaterLaunchPlan {
        effective_exe,
        effective_cwd,
        effective_compat_dir,
        switched_to_owning_prefix,
        resolved_direct_hyp_exe,
        note: if notes.is_empty() {
            None
        } else {
            Some(notes.join("；"))
        },
        missing_hyp_error: None,
    }
}

#[cfg(target_os = "linux")]
fn detect_preferred_zh_utf8_locale() -> String {
    let mut cmd = host_command("locale");
    cmd.arg("-a");
    if let Ok(out) = run_command_with_timeout(cmd, std::time::Duration::from_secs(2)) {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let t = line.trim();
                let lower = t.to_ascii_lowercase();
                if lower == "zh_cn.utf8" || lower == "zh_cn.utf-8" {
                    return t.to_string();
                }
            }
        }
    }
    std::env::var("LANG")
        .ok()
        .filter(|s| s.to_ascii_lowercase().contains("utf"))
        .unwrap_or_else(|| "zh_CN.UTF-8".into())
}

#[cfg(target_os = "linux")]
fn launch_exe_in_shortcut_prefix_linux(
    appid_u32: u32,
    override_exe_path: Option<&str>,
    preferred_proton: Option<&str>,
    account_id: Option<&str>,
    auto_fallback: bool,
    sync_compat_mapping: bool,
    ensure_borderless: bool,
) -> CoreResult<SmartProtonLaunchResult> {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let home = resolve_home_dir();
    let steam_root = find_primary_steam_root(&home).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
    let account = select_account_for_mutation(&steam_root, account_id)?;
    let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
    let shortcuts = read_shortcuts_file(&shortcuts_vdf)?;
    let shortcut = shortcuts
        .into_iter()
        .find(|s| s.appid_u32 == appid_u32)
        .ok_or_else(|| {
            CoreError::NotFound(format!("未在 Steam 快捷方式中找到 AppID {}", appid_u32))
        })?;

    let target_exe_raw = override_exe_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(shortcut.exe_unquoted.as_str());
    let resolved_exe = validate_windows_exe_path(target_exe_raw, &home)?;
    let exe_dir = resolved_exe
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无法定位 .exe 所在父目录".into()))?;
    let exe_str = resolved_exe.to_string_lossy().into_owned();
    let exe_leaf = resolved_exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&shortcut.app_name)
        .to_string();
    let display_target = if override_exe_path.is_some() {
        format!("{}（原前缀更新器）", exe_leaf)
    } else {
        shortcut.app_name.clone()
    };

    let steam_libs = discover_steam_libraries(&home);
    let all_protons = discover_proton_tools(&home, Some(&steam_root), &steam_libs);
    let sniper_entry = detect_sniper_runtime(&steam_libs);
    let compat_map = read_compat_tool_mapping_file(&steam_root.join("config/config.vdf"));
    let bound_tool = compat_map
        .get(&appid_u32)
        .map(|c| c.name.trim().to_string())
        .filter(|s| !s.is_empty());

    // Build ordered candidate list of ACTUALLY INSTALLED Protons with verified `<dir>/proton` files
    let mut installed_candidates: Vec<ProtonToolOption> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    let push_if_ready = |cand: &ProtonToolOption,
                         out: &mut Vec<ProtonToolOption>,
                         seen: &mut HashSet<String>| {
        if !cand.installed {
            return;
        }
        let Some(ref dir_s) = cand.install_path else {
            return;
        };
        let proton_bin = Path::new(dir_s).join("proton");
        if let Ok(meta) = std::fs::symlink_metadata(&proton_bin) {
            if !meta.file_type().is_symlink() && meta.is_file() {
                if seen.insert(cand.tool_id.clone()) {
                    out.push(cand.clone());
                }
            }
        }
    };

    if let Some(pref) = preferred_proton.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(t) = all_protons
            .iter()
            .find(|t| t.tool_id.eq_ignore_ascii_case(pref))
        {
            push_if_ready(t, &mut installed_candidates, &mut seen_ids);
        }
    }
    if let Some(ref bt) = bound_tool {
        if let Some(t) = all_protons
            .iter()
            .find(|t| t.tool_id.eq_ignore_ascii_case(bt))
        {
            push_if_ready(t, &mut installed_candidates, &mut seen_ids);
        }
    }
    for t in &all_protons {
        push_if_ready(t, &mut installed_candidates, &mut seen_ids);
    }

    if installed_candidates.is_empty() {
        return Ok(SmartProtonLaunchResult {
            appid_u32,
            app_name: display_target,
            exe_path: exe_str,
            launched: false,
            selected_proton_tool: None,
            selected_proton_name: None,
            used_sniper_runtime: sniper_entry.is_some(),
            pid: None,
            tried_tools: Vec::new(),
            diagnosis_summary: "本机尚未安装任何完整的 Proton 兼容层。建议直接点击「一键国内直连安装开源 DW-Proton」或通过 Steam 安装 Proton Experimental！".into(),
            log_excerpt: String::new(),
            log_path: None,
            needs_proton_install: true,
            needs_sniper_install: sniper_entry.is_none(),
            recommended_steam_install_appid: Some(1493710),
            message: "未检测到本机已安装的 Proton 兼容层，请先安装 DW-Proton 或 Proton Experimental".into(),
        });
    }

    // Prepare exact same Steam compatdata prefix directory & LinDeck Proton diagnostic log directory
    let default_compat_dir = find_compatdata_dir(&steam_libs, appid_u32)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            steam_root
                .join("steamapps/compatdata")
                .join(appid_u32.to_string())
        });

    let updater_plan = if override_exe_path.is_some() {
        resolve_hoyoplay_updater_launch_plan(&resolved_exe, &default_compat_dir)
    } else {
        HoYoPlayUpdaterLaunchPlan {
            effective_exe: resolved_exe.clone(),
            effective_cwd: exe_dir.to_path_buf(),
            effective_compat_dir: default_compat_dir.clone(),
            switched_to_owning_prefix: false,
            resolved_direct_hyp_exe: false,
            note: None,
            missing_hyp_error: None,
        }
    };

    if let Some(missing_msg) = updater_plan.missing_hyp_error {
        return Ok(SmartProtonLaunchResult {
            appid_u32,
            app_name: display_target,
            exe_path: exe_str,
            launched: false,
            selected_proton_tool: None,
            selected_proton_name: None,
            used_sniper_runtime: sniper_entry.is_some(),
            pid: None,
            tried_tools: Vec::new(),
            diagnosis_summary: missing_msg.clone(),
            log_excerpt: String::new(),
            log_path: None,
            needs_proton_install: false,
            needs_sniper_install: false,
            recommended_steam_install_appid: None,
            message: missing_msg,
        });
    }

    let launch_exe = updater_plan.effective_exe;
    let launch_cwd = updater_plan.effective_cwd;
    let compat_dir = updater_plan.effective_compat_dir;
    let plan_note = updater_plan.note;
    let exe_str = launch_exe.to_string_lossy().into_owned();
    std::fs::create_dir_all(&compat_dir)?;

    if ensure_borderless {
        let _ = ensure_wine_borderless_in_prefix(&compat_dir);
    }

    let zh_locale = detect_preferred_zh_utf8_locale();
    let removable_mounts = discover_removable_media_dirs();
    let compat_mounts_env: Option<String> = if !removable_mounts.is_empty() {
        let mut parts: Vec<String> = removable_mounts
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if let Ok(existing) = std::env::var("STEAM_COMPAT_MOUNTS") {
            for seg in existing.split(':').filter(|s| !s.trim().is_empty()) {
                if !parts.iter().any(|p| p == seg) {
                    parts.push(seg.to_string());
                }
            }
        }
        Some(parts.join(":"))
    } else {
        None
    };

    let data_base = read_xdg_data_home_env().unwrap_or_else(|| home.join(".local/share"));
    let log_dir = data_base.join("lindeck/proton-logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let stderr_log_path = log_dir.join(format!("lindeck-launch-{}.log", appid_u32));
    let proton_log_path = log_dir.join(format!("steam-{}.log", appid_u32));

    let max_attempts = if auto_fallback {
        installed_candidates.len().min(3)
    } else {
        1
    };

    let mut tried_tools: Vec<ProtonLaunchAttempt> = Vec::new();
    let mut last_log_excerpt = String::new();
    let mut last_diagnosis = String::new();
    let mut last_needs_sniper = sniper_entry.is_none();
    let rungameid = compute_shortcut_rungameid(appid_u32);

    for cand in installed_candidates.iter().take(max_attempts) {
        let proton_dir = Path::new(cand.install_path.as_deref().unwrap_or_default());
        let proton_bin = proton_dir.join("proton");
        let used_sniper = sniper_entry.is_some();

        // Fresh log file for this attempt
        let log_file_out = std::fs::File::create(&stderr_log_path)?;
        let log_file_err = log_file_out.try_clone()?;

        let mut cmd = if let Some(ref sniper) = sniper_entry {
            let mut c = host_command(sniper);
            c.arg("--verb=waitforexitandrun")
                .arg("--")
                .arg(&proton_bin)
                .arg("waitforexitandrun")
                .arg(&launch_exe);
            c
        } else {
            let mut c = host_command(&proton_bin);
            c.arg("waitforexitandrun").arg(&launch_exe);
            c
        };

        cmd.current_dir(&launch_cwd)
            .env("STEAM_COMPAT_DATA_PATH", &compat_dir)
            .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &steam_root)
            .env("STEAM_COMPAT_APP_ID", appid_u32.to_string())
            .env("SteamAppId", appid_u32.to_string())
            .env("SteamGameId", rungameid.to_string())
            .env("LANG", &zh_locale)
            .env("LC_CTYPE", &zh_locale)
            // Explicitly remove PROTON_LOG so long-running games/launchers NEVER dump tens of MB of Wine debug logs!
            .env_remove("PROTON_LOG")
            .env_remove("PROTON_LOG_DIR")
            .env("WINE_ENABLE_TIMEOUT_FIX", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file_out))
            .stderr(Stdio::from(log_file_err));
        if let Some(ref mounts) = compat_mounts_env {
            cmd.env("STEAM_COMPAT_MOUNTS", mounts);
        }

        let mut child = match cmd.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                let diag = format!("无法启动 {}：{}", cand.display_name, e);
                tried_tools.push(ProtonLaunchAttempt {
                    tool_id: cand.tool_id.clone(),
                    display_name: cand.display_name.clone(),
                    used_sniper,
                    status: "failed".into(),
                    exit_code: None,
                    diagnosis: diag.clone(),
                });
                last_diagnosis = diag;
                continue;
            }
        };

        let child_pid = child.id();
        let monitor_deadline = Instant::now() + Duration::from_millis(3500);
        let mut early_exit: Option<Option<i32>> = None;

        while Instant::now() < monitor_deadline {
            match child.try_wait() {
                Ok(Some(status)) => {
                    early_exit = Some(status.code());
                    break;
                }
                Ok(None) => {
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(_) => break,
            }
        }

        match early_exit {
            None => {
                // Process is STILL ALIVE after 3.5 seconds — GUI window / updater is running!
                tried_tools.push(ProtonLaunchAttempt {
                    tool_id: cand.tool_id.clone(),
                    display_name: cand.display_name.clone(),
                    used_sniper,
                    status: "running".into(),
                    exit_code: None,
                    diagnosis: format!("已通过 {} 成功拉起运行（PID {}）", cand.display_name, child_pid),
                });

                // Best-effort sync winning Proton into config.vdf if requested & Steam is NOT running right now
                if sync_compat_mapping
                    && bound_tool.as_deref() != Some(cand.tool_id.as_str())
                    && !is_steam_running(&home)
                {
                    let _ = upsert_compat_tool_mapping_file(
                        &steam_root.join("config/config.vdf"),
                        appid_u32,
                        &cand.tool_id,
                    );
                }

                let fallback_note = if tried_tools.len() > 1 {
                    format!("（已自动轮换 {} 个兼容层并命中可用版本）", tried_tools.len())
                } else {
                    String::new()
                };

                let plan_suffix = plan_note
                    .as_deref()
                    .map(|n| format!("（{}）", n))
                    .unwrap_or_default();
                let summary = if override_exe_path.is_some() {
                    format!(
                        "已复用前缀通过 {} 拉起「{}」{}{}！更新完成后关闭启动器窗口即可直接切回【游戏模式】游玩新版本，无需修改快捷方式或重启 Steam。",
                        cand.display_name, exe_leaf, fallback_note, plan_suffix
                    )
                } else {
                    format!(
                        "已使用 {} 成功启动「{}」{}！首次初始化虚拟 C 盘与着色器可能需要 15–40 秒，请稍候等待窗口弹出。",
                        cand.display_name, display_target, fallback_note
                    )
                };

                return Ok(SmartProtonLaunchResult {
                    appid_u32,
                    app_name: display_target.clone(),
                    exe_path: exe_str,
                    launched: true,
                    selected_proton_tool: Some(cand.tool_id.clone()),
                    selected_proton_name: Some(cand.display_name.clone()),
                    used_sniper_runtime: used_sniper,
                    pid: Some(child_pid),
                    tried_tools,
                    diagnosis_summary: summary,
                    log_excerpt: String::new(),
                    log_path: Some(stderr_log_path.to_string_lossy().into_owned()),
                    needs_proton_install: false,
                    needs_sniper_install: false,
                    recommended_steam_install_appid: None,
                    message: format!(
                        "已通过 {} 成功拉起「{}」{}",
                        cand.display_name, display_target, fallback_note
                    ),
                });
            }
            Some(Some(0)) => {
                tried_tools.push(ProtonLaunchAttempt {
                    tool_id: cand.tool_id.clone(),
                    display_name: cand.display_name.clone(),
                    used_sniper,
                    status: "exited_ok".into(),
                    exit_code: Some(0),
                    diagnosis: format!("{} 已正常执行并返回退出码 0", cand.display_name),
                });
                return Ok(SmartProtonLaunchResult {
                    appid_u32,
                    app_name: display_target,
                    exe_path: exe_str,
                    launched: true,
                    selected_proton_tool: Some(cand.tool_id.clone()),
                    selected_proton_name: Some(cand.display_name.clone()),
                    used_sniper_runtime: used_sniper,
                    pid: Some(child_pid),
                    tried_tools,
                    diagnosis_summary: format!(
                        "{} 已完成拉起（返回码 0），请留意桌面窗口或任务栏是否已弹出启动器界面。",
                        cand.display_name
                    ),
                    log_excerpt: read_bounded_log_tail(&stderr_log_path, 8192),
                    log_path: Some(stderr_log_path.to_string_lossy().into_owned()),
                    needs_proton_install: false,
                    needs_sniper_install: false,
                    recommended_steam_install_appid: None,
                    message: format!("已通过 {} 完成启动（返回码 0）", cand.display_name),
                });
            }
            Some(code) => {
                let stderr_tail = read_bounded_log_tail(&stderr_log_path, 12_288);
                let proton_tail = read_bounded_log_tail(&proton_log_path, 12_288);
                let combined_log = if !stderr_tail.is_empty() && !proton_tail.is_empty() {
                    format!("{}\n--- PROTON_LOG ---\n{}", stderr_tail, proton_tail)
                } else if !stderr_tail.is_empty() {
                    stderr_tail
                } else {
                    proton_tail
                };

                let (diag, needs_sniper, _suggest_reset) =
                    classify_proton_log_failure(&combined_log, code, used_sniper);
                last_diagnosis = diag.clone();
                last_log_excerpt = combined_log;
                last_needs_sniper = needs_sniper || sniper_entry.is_none();

                tried_tools.push(ProtonLaunchAttempt {
                    tool_id: cand.tool_id.clone(),
                    display_name: cand.display_name.clone(),
                    used_sniper,
                    status: "failed".into(),
                    exit_code: code,
                    diagnosis: diag,
                });
            }
        }
    }

    let rec_appid = if last_needs_sniper {
        Some(STEAM_LINUX_RUNTIME_SNIPER_APPID)
    } else if !all_protons
        .iter()
        .any(|t| t.tool_id == "proton_experimental" && t.installed)
    {
        Some(1493710)
    } else {
        None
    };

    Ok(SmartProtonLaunchResult {
        appid_u32,
        app_name: display_target,
        exe_path: exe_str,
        launched: false,
        selected_proton_tool: None,
        selected_proton_name: None,
        used_sniper_runtime: sniper_entry.is_some(),
        pid: None,
        tried_tools,
        diagnosis_summary: last_diagnosis.clone(),
        log_excerpt: last_log_excerpt,
        log_path: Some(stderr_log_path.to_string_lossy().into_owned()),
        needs_proton_install: rec_appid == Some(1493710),
        needs_sniper_install: last_needs_sniper,
        recommended_steam_install_appid: rec_appid,
        message: format!("已自动轮试本机已装 Proton 但启动失败：{}", last_diagnosis),
    })
}

/// Launch a managed Non-Steam `.exe` directly through Steam's own Proton + Steam Linux Runtime (sniper)
/// sharing the exact same `compatdata/<appid>` prefix, with live crash detection and automatic fallback
/// across installed Proton builds (so the user NEVER has to test Proton versions one by one!).
pub fn launch_game_smart_proton(
    appid_u32: u32,
    preferred_proton: Option<&str>,
    account_id: Option<&str>,
    auto_fallback: bool,
) -> CoreResult<SmartProtonLaunchResult> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }

    #[cfg(target_os = "linux")]
    {
        launch_exe_in_shortcut_prefix_linux(
            appid_u32,
            None,
            preferred_proton,
            account_id,
            auto_fallback,
            true,
            false,
        )
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (preferred_proton, account_id, auto_fallback);
        Err(CoreError::UnsupportedPlatform(
            "LinDeck 智能 Proton 直启与日志诊断仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Temporarily launch an official game updater/launcher `.exe` (such as HoYoPlay `launcher.exe`)
/// INSIDE an existing shortcut's exact `compatdata/<appid>` Proton prefix — WITHOUT modifying
/// `shortcuts.vdf` or restarting Steam! Ideal for major Genshin Impact version updates while keeping
/// Gaming Mode locked to direct `YuanShen.exe` boot.
pub fn launch_game_updater_in_prefix(
    appid_u32: u32,
    updater_exe_path: &str,
    preferred_proton: Option<&str>,
    account_id: Option<&str>,
    ensure_borderless: bool,
) -> CoreResult<SmartProtonLaunchResult> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }
    if updater_exe_path.trim().is_empty() {
        return Err(CoreError::InvalidInput("启动器 .exe 路径不能为空".into()));
    }

    #[cfg(target_os = "linux")]
    {
        launch_exe_in_shortcut_prefix_linux(
            appid_u32,
            Some(updater_exe_path),
            preferred_proton,
            account_id,
            true,
            false,
            ensure_borderless,
        )
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (
            updater_exe_path,
            preferred_proton,
            account_id,
            ensure_borderless,
        );
        Err(CoreError::UnsupportedPlatform(
            "复用原前缀一键拉起官方启动器更新仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Seamlessly retarget an existing Steam Non-Steam shortcut (e.g., installer -> `launcher.exe` / `YuanShen.exe`)
/// while preserving its exact `appid_u32` and Proton `compatdata` prefix.
pub fn retarget_non_steam_shortcut(
    appid_u32: u32,
    new_exe_path: &str,
    new_name: Option<&str>,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<RegisterNonSteamGameResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        retarget_non_steam_shortcut_with_roots(
            &home,
            appid_u32,
            new_exe_path,
            new_name,
            account_id,
            restart_steam,
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (appid_u32, new_exe_path, new_name, account_id, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "切换非 Steam 游戏快捷方式目标仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Switch the bound Proton / GE-Proton version for an existing Steam Non-Steam shortcut.
pub fn update_game_proton_tool(
    appid_u32: u32,
    proton_tool_name: &str,
    restart_steam: bool,
) -> CoreResult<UpdateProtonToolResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        update_game_proton_tool_with_roots(&home, appid_u32, proton_tool_name, restart_steam, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (appid_u32, proton_tool_name, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "切换游戏 Proton 版本仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Launch a managed Steam Non-Steam Game via detached `steam steam://rungameid/<id>`
/// (works in Desktop Mode AND activates Steam Input gamepad mapping!).
pub fn launch_managed_game(appid_u32: u32) -> CoreResult<LaunchGameResult> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }
    let rungameid = compute_shortcut_rungameid(appid_u32);
    let uri = launch_steam_rungameid(rungameid)?;
    Ok(LaunchGameResult {
        appid_u32,
        rungameid,
        steam_uri: uri.clone(),
        message: format!("已通过 Steam Input 启动游戏（{}），手柄映射已激活", uri),
    })
}

/// Register official 《云·原神》 (`--app=https://ys.mihoyo.com/cloud/`) as a Non-Steam shortcut
/// using installed Chrome/Edge/Chromium Flatpak, or open directly in default browser if not installed.
pub fn register_cloud_web_shortcut(
    recipe_id: &str,
    display_name: &str,
    account_id: Option<&str>,
    restart_steam: bool,
    create_desktop_shortcut: bool,
) -> CoreResult<CloudShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        register_cloud_web_shortcut_with_roots(
            &home,
            xdg.as_deref(),
            Path::new("/var/lib/flatpak/app"),
            recipe_id,
            display_name,
            account_id,
            restart_steam,
            create_desktop_shortcut,
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (
            recipe_id,
            display_name,
            account_id,
            restart_steam,
            create_desktop_shortcut,
        );
        Err(CoreError::UnsupportedPlatform(
            "注册《云·原神》Steam 快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Create `~/.local/share/applications/` + `~/Desktop/<name>.desktop` launching `steam steam://rungameid/<id>`.
pub fn create_game_desktop_shortcut(
    appid_u32: u32,
    display_name: &str,
) -> CoreResult<DesktopShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        create_game_desktop_shortcut_with_roots(&home, xdg.as_deref(), appid_u32, display_name, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (appid_u32, display_name);
        Err(CoreError::UnsupportedPlatform(
            "创建游戏桌面快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Proton Log Usage, Cleanup & Genshin Crash Log Forensics ====================

fn inspect_proton_logs_usage(home_dir: &Path, xdg_data_home: Option<&Path>) -> (u64, u64) {
    let data_base = xdg_data_home
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home_dir.join(".local/share"));
    let log_dir = data_base.join("lindeck/proton-logs");
    let Ok(entries) = std::fs::read_dir(&log_dir) else {
        return (0, 0);
    };
    let mut count = 0u64;
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = std::fs::symlink_metadata(&p) {
            if !meta.file_type().is_symlink() && meta.is_file() {
                count += 1;
                total = total.saturating_add(meta.len());
            }
        }
    }
    (count, total)
}

/// Core testable implementation of cleaning LinDeck's `~/.local/share/lindeck/proton-logs/` directory.
pub fn clean_proton_logs_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
) -> CoreResult<CleanProtonLogsResult> {
    let data_base = xdg_data_home
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home_dir.join(".local/share"));
    let log_dir = data_base.join("lindeck/proton-logs");
    if !log_dir.is_dir() {
        return Ok(CleanProtonLogsResult {
            removed_files: 0,
            freed_bytes: 0,
            message: "当前没有可清理的 Proton 调试日志".into(),
        });
    }
    let mut removed_files = 0u64;
    let mut freed_bytes = 0u64;
    for entry in std::fs::read_dir(&log_dir)?.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let sz = meta.len();
        if std::fs::remove_file(&p).is_ok() {
            removed_files += 1;
            freed_bytes = freed_bytes.saturating_add(sz);
        }
    }
    let freed_mb = (freed_bytes as f64) / (1024.0 * 1024.0);
    Ok(CleanProtonLogsResult {
        removed_files,
        freed_bytes,
        message: if removed_files > 0 {
            format!(
                "已清理 {} 个 Proton 调试日志文件，释放 {:.1} MB 空间",
                removed_files, freed_mb
            )
        } else {
            "当前没有可清理的 Proton 调试日志".into()
        },
    })
}

/// Clean bloated Proton debug logs under `$XDG_DATA_HOME/lindeck/proton-logs/`.
pub fn clean_proton_logs() -> CoreResult<CleanProtonLogsResult> {
    let home = resolve_home_dir();
    let xdg = read_xdg_data_home_env();
    clean_proton_logs_with_roots(&home, xdg.as_deref())
}

fn read_file_tail_bounded(path: &Path, max_bytes: usize, max_lines: usize) -> String {
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len == 0 {
        return String::new();
    }
    let start = len.saturating_sub(max_bytes as u64);
    let _ = f.seek(SeekFrom::Start(start));
    let mut buf = Vec::new();
    let _ = f.take(max_bytes as u64).read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = if lines.len() > max_lines {
        &lines[lines.len() - max_lines..]
    } else {
        &lines[..]
    };
    tail.join("\n")
}

/// Classify a Genshin Impact Unity `output_log.txt` / crash tail into `(code, summary, recommendation, recommend_dwproton)`.
pub fn classify_unity_crash_log(text: &str) -> (String, String, String, bool) {
    let lower = text.to_ascii_lowercase();
    if lower.contains("(mhypbase)")
        || lower.contains("mhypbase.dll")
        || (lower.contains("mhypbase") && lower.contains("stacktrace"))
    {
        return (
            "genshin_cn_mhypbase_crypt32".into(),
            "命中《原神》国服专属 Wine crypt32.dll 证书属性排序缺陷（崩溃栈停在 mhypbase.dll，通常在启动约 1 分钟时触发闪退）".into(),
            "Valve 原版 Proton（含 Proton 11 / Experimental / Hotfix）当前均未合入此修复。请直接点击「一键国内直连安装并绑定开源 DW-Proton」，无需任何反作弊绕过即可彻底根治！".into(),
            true,
        );
    }
    if lower.contains("c0000355") || lower.contains("hoyokprotect") || lower.contains("hoyoprotect") {
        return (
            "hoyokprotect_c0000355".into(),
            "检测到 HoYoKProtect 初始化超时或兼容异常（c0000355）".into(),
            "建议一键安装并切换至开源 DW-Proton，并在【游戏模式】从 Steam 库直接启动 YuanShen.exe。".into(),
            true,
        );
    }
    if lower.contains("outofmemory")
        || lower.contains("out of memory")
        || lower.contains("vk_error_out_of_device_memory")
    {
        return (
            "oom".into(),
            "检测到内存或显存不足导致游戏崩溃（OutOfMemory）".into(),
            "建议先关闭桌面模式后台浏览器与米哈游启动器，在【游戏模式】直启 YuanShen.exe，并将画质设为中/低。".into(),
            false,
        );
    }
    if lower.contains("xio:  fatal io error") || lower.contains("xio: fatal io error") {
        return (
            "x11_session_closed".into(),
            "检测到桌面 X11 显示会话断开（通常是在游戏/启动器未退出时直接切换了游戏模式）".into(),
            "请先正常关闭桌面模式中的启动器，再切回【游戏模式】从 Steam 库直接启动。".into(),
            false,
        );
    }
    (
        "unknown".into(),
        "已读取近期日志末尾，未命中已知的 mhypbase / c0000355 / OOM 特征码".into(),
        "若《原神》国服仍出现约 1 分钟定时闪退，优先安装并绑定开源 DW-Proton 并在游戏模式直启 YuanShen.exe。".into(),
        false,
    )
}

/// Core testable implementation of Genshin Unity `output_log.txt` crash log inspection.
pub fn diagnose_genshin_crash_logs_with_roots(
    steam_libraries: &[PathBuf],
    appid_u32: u32,
) -> GameCrashDiagnosis {
    let mut checked: Vec<String> = Vec::new();
    let mut combined = String::new();

    if let Some(compat_str) = find_compatdata_dir(steam_libraries, appid_u32) {
        let base = PathBuf::from(&compat_str)
            .join("pfx/drive_c/users/steamuser/AppData/LocalLow/miHoYo");
        let candidate_files = [
            base.join("原神/output_log.txt"),
            base.join("原神/output_log.txt.last"),
            base.join("Genshin Impact/output_log.txt"),
            base.join("Genshin Impact/output_log.txt.last"),
        ];
        for f in &candidate_files {
            if f.is_file() {
                let tail = read_file_tail_bounded(f, 32_768, 22);
                checked.push(f.to_string_lossy().into_owned());
                if !tail.is_empty() {
                    if !combined.is_empty() {
                        combined.push_str("\n---\n");
                    }
                    combined.push_str(&format!("=== {} ===\n{}", f.display(), tail));
                }
            }
        }
    }

    if checked.is_empty() {
        return GameCrashDiagnosis {
            appid_u32,
            found_logs: false,
            detected_issue_code: "none".into(),
            summary: "暂未在该前缀内找到《原神》Unity 运行日志（output_log.txt）".into(),
            recommendation: "运行一次游戏后即可在此一键抓取崩溃栈；若国服遇到约 1 分钟闪退，建议直接一键安装并绑定开源 DW-Proton。".into(),
            recommend_install_dwproton: false,
            log_files_checked: checked,
            excerpt: String::new(),
        };
    }

    let (code, summary, recommendation, recommend_dw) = classify_unity_crash_log(&combined);
    GameCrashDiagnosis {
        appid_u32,
        found_logs: true,
        detected_issue_code: code,
        summary,
        recommendation,
        recommend_install_dwproton: recommend_dw,
        log_files_checked: checked,
        excerpt: combined,
    }
}

/// Inspect Genshin Impact's Unity `output_log.txt` inside the shortcut's Proton prefix and diagnose crash stacks.
pub fn diagnose_genshin_crash_logs(appid_u32: u32) -> CoreResult<GameCrashDiagnosis> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }
    let home = resolve_home_dir();
    let libs = discover_steam_libraries(&home);
    Ok(diagnose_genshin_crash_logs_with_roots(&libs, appid_u32))
}

// ==================== HoYoPlay Desktop Borderless (user.reg) & Unity 1280x800 Preset ====================

fn is_x11_driver_section_header(trimmed_line: &str) -> bool {
    let lower = trimmed_line.to_ascii_lowercase();
    const HEADER: &str = "[software\\\\wine\\\\x11 driver]";
    if !lower.starts_with(HEADER) {
        return false;
    }
    let rest = &lower[HEADER.len()..];
    rest.is_empty() || rest.starts_with(char::is_whitespace)
}

fn is_decorated_reg_key_line(line_bytes: &[u8]) -> Option<Option<bool>> {
    let s = String::from_utf8_lossy(line_bytes);
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_ascii_lowercase();
    if !lower.starts_with("\"decorated\"=") {
        return None;
    }
    if lower == "\"decorated\"=\"n\"" {
        Some(Some(true))
    } else if lower == "\"decorated\"=\"y\"" {
        Some(Some(false))
    } else {
        Some(None)
    }
}

/// Returns `true` when Wine `user.reg` disables X11 window manager decorations (`"Decorated"="N"`),
/// scanning ALL `[Software\\Wine\\X11 Driver]` sections and ALL `"Decorated"=` keys (last-wins).
pub fn is_wine_x11_decorated_disabled(user_reg_content: &str) -> bool {
    let mut in_x11_driver = false;
    let mut last_disabled: Option<bool> = None;
    for raw_line in user_reg_content.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            in_x11_driver = is_x11_driver_section_header(line);
            continue;
        }
        if in_x11_driver {
            if let Some(val_opt) = is_decorated_reg_key_line(line.as_bytes()) {
                if let Some(disabled) = val_opt {
                    last_disabled = Some(disabled);
                }
            }
        }
    }
    last_disabled.unwrap_or(false)
}

/// Losslessly upsert `"Decorated"="N"` (or `"Y"`) across ALL `[Software\\Wine\\X11 Driver]` sections
/// and ALL duplicate `"Decorated"=` keys inside Wine `user.reg` raw bytes without corrupting non-UTF-8
/// byte sequences, and pre-creating `#arch=win64` + Shell Folders when `user.reg` is empty/uninitialized.
pub fn upsert_wine_x11_decorated_reg_bytes(raw: &[u8], decorated: bool) -> Vec<u8> {
    let target_val = if decorated { "Y" } else { "N" };
    let target_line = format!("\"Decorated\"=\"{}\"", target_val).into_bytes();

    let mut lines: Vec<Vec<u8>> = raw
        .split(|&b| b == b'\n')
        .map(|l| {
            let trimmed = l.strip_suffix(b"\r").unwrap_or(l);
            trimmed.to_vec()
        })
        .collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    // Collect all `[Software\\Wine\\X11 Driver]` section spans `(start_idx, end_idx)`.
    let mut sections: Vec<(usize, usize)> = Vec::new();
    let mut cur_start: Option<usize> = None;
    for (idx, line) in lines.iter().enumerate() {
        let s = String::from_utf8_lossy(line);
        let trimmed = s.trim();
        if trimmed.starts_with('[') {
            if let Some(st) = cur_start.take() {
                sections.push((st, idx));
            }
            if is_x11_driver_section_header(trimmed) {
                cur_start = Some(idx);
            }
        }
    }
    if let Some(st) = cur_start {
        sections.push((st, lines.len()));
    }

    if !sections.is_empty() {
        // Process sections from back to front so insertions/removals don't shift earlier section indices.
        for (start, end) in sections.into_iter().rev() {
            let mut key_indices = Vec::new();
            for idx in (start + 1)..end {
                if is_decorated_reg_key_line(&lines[idx]).is_some() {
                    key_indices.push(idx);
                }
            }
            if let Some(&first_key) = key_indices.first() {
                lines[first_key] = target_line.clone();
                for &dup_idx in key_indices.iter().skip(1).rev() {
                    lines.remove(dup_idx);
                }
            } else {
                let mut insert_pos = start + 1;
                if insert_pos < end {
                    let s = String::from_utf8_lossy(&lines[insert_pos]);
                    if s.trim_start().starts_with('#') {
                        insert_pos += 1;
                    }
                }
                lines.insert(insert_pos, target_line.clone());
            }
        }
    } else {
        let is_uninitialized = lines
            .iter()
            .all(|l| l.iter().all(|b| b.is_ascii_whitespace()));
        if is_uninitialized {
            lines.clear();
            lines.push(b"WINE REGISTRY Version 2".to_vec());
            lines.push(b";; All keys relative to \\\\User\\\\S-1-5-21-0-0-0-1000".to_vec());
            lines.push(Vec::new());
            lines.push(b"#arch=win64".to_vec());
            lines.push(Vec::new());
            lines.push(
                b"[Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Explorer\\\\Shell Folders]"
                    .to_vec(),
            );
            lines.push(b"\"Desktop\"=\"C:\\\\users\\\\steamuser\\\\Desktop\"".to_vec());
            lines.push(b"\"Personal\"=\"C:\\\\users\\\\steamuser\\\\Documents\"".to_vec());
            lines.push(b"\"AppData\"=\"C:\\\\users\\\\steamuser\\\\AppData\\\\Roaming\"".to_vec());
            lines.push(
                b"\"Local AppData\"=\"C:\\\\users\\\\steamuser\\\\AppData\\\\Local\"".to_vec(),
            );
        }
        if lines
            .last()
            .is_some_and(|l| !l.iter().all(|b| b.is_ascii_whitespace()))
        {
            lines.push(Vec::new());
        }
        lines.push(b"[Software\\\\Wine\\\\X11 Driver]".to_vec());
        lines.push(target_line);
    }

    let mut out = Vec::with_capacity(raw.len() + 256);
    for line in &lines {
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

/// Losslessly upsert `"Decorated"="N"` (or `"Y"`) inside `[Software\\Wine\\X11 Driver]` of Wine `user.reg`,
/// fixing KDE Plasma Desktop Mode's redundant 30px titlebar clipping the top of HoYoPlay's 1280x730 frame.
pub fn upsert_wine_x11_decorated_reg(user_reg_content: &str, decorated: bool) -> String {
    let bytes = upsert_wine_x11_decorated_reg_bytes(user_reg_content.as_bytes(), decorated);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Cleanly append or remove Unity 1280x800 borderless window launch flags while preserving any env prefix (`%command%`).
pub fn toggle_unity_borderless_1280x800_args(launch_options: &str, enable: bool) -> String {
    let tokens: Vec<&str> = launch_options.split_whitespace().collect();
    let mut cleaned: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.eq_ignore_ascii_case("-popupwindow") {
            i += 1;
            continue;
        }
        if matches!(
            tok.to_ascii_lowercase().as_str(),
            "-screen-fullscreen" | "-screen-width" | "-screen-height"
        ) {
            i += 2;
            continue;
        }
        cleaned.push(tok.to_string());
        i += 1;
    }

    // If stripping left only bare `%command%`, normalize to empty string
    if cleaned.len() == 1 && cleaned[0] == "%command%" {
        cleaned.clear();
    }

    if !enable {
        return cleaned.join(" ");
    }

    if cleaned.is_empty() {
        UNITY_BORDERLESS_1280X800_ARGS.to_string()
    } else if cleaned.iter().any(|t| t == "%command%") {
        format!("{} {}", cleaned.join(" "), UNITY_BORDERLESS_1280X800_ARGS)
    } else {
        format!("{} {}", cleaned.join(" "), UNITY_BORDERLESS_1280X800_ARGS)
    }
}

/// Ensure `[Software\\Wine\\X11 Driver] "Decorated"="N"` is written atomically into `<compat_dir>/pfx/user.reg`
/// (with `.lindeck.bak` backup & symlink protection, preserving any non-UTF-8 bytes).
/// Returns `Ok(true)` if modified or `Ok(false)` if already applied.
pub fn ensure_wine_borderless_in_prefix(compat_dir: &Path) -> CoreResult<bool> {
    let pfx_dir = compat_dir.join("pfx");
    std::fs::create_dir_all(&pfx_dir)?;
    let user_reg = pfx_dir.join("user.reg");
    let mut existing_file = false;
    if let Ok(meta) = std::fs::symlink_metadata(&user_reg) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接 Wine 注册表：{}",
                user_reg.display()
            )));
        }
        if meta.is_file() {
            existing_file = true;
        }
    }
    let existing_bytes = if existing_file {
        std::fs::read(&user_reg)?
    } else {
        Vec::new()
    };
    let existing_lossy = String::from_utf8_lossy(&existing_bytes);
    if is_wine_x11_decorated_disabled(&existing_lossy) {
        return Ok(false);
    }
    if existing_file && !existing_bytes.is_empty() {
        let bak = pfx_dir.join("user.reg.lindeck.bak");
        if let Ok(bak_meta) = std::fs::symlink_metadata(&bak) {
            if bak_meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(format!(
                    "拒绝写入符号链接备份路径：{}",
                    bak.display()
                )));
            }
        } else {
            let bak_tmp = pfx_dir.join(format!(".user.reg.bak.{}.tmp", uuid::Uuid::new_v4()));
            if std::fs::write(&bak_tmp, &existing_bytes).is_ok() {
                if std::fs::rename(&bak_tmp, &bak).is_err() {
                    let _ = std::fs::remove_file(&bak_tmp);
                }
            } else {
                let _ = std::fs::remove_file(&bak_tmp);
            }
        }
    }
    let updated_bytes = upsert_wine_x11_decorated_reg_bytes(&existing_bytes, false);
    let tmp = pfx_dir.join(format!(".user.reg.{}.tmp", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, &updated_bytes)?;
    if let Err(e) = std::fs::rename(&tmp, &user_reg) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(true)
}

/// Core testable implementation of HoYoPlay borderless `user.reg` patch & optional Unity 1280x800 launch preset.
pub fn apply_game_display_fix_with_roots(
    home_dir: &Path,
    steam_libraries: &[PathBuf],
    appid_u32: u32,
    disable_wine_window_decorations: bool,
    enable_unity_borderless_1280x800: Option<bool>,
    account_id: Option<&str>,
    restart_steam: bool,
    manage_live_steam: bool,
) -> CoreResult<ApplyGameDisplayFixResult> {
    if appid_u32 == 0 {
        return Err(CoreError::InvalidInput("无效的非 Steam 游戏 AppID".into()));
    }
    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;

    let mut wine_borderless_written = false;
    let mut notes: Vec<String> = Vec::new();

    if disable_wine_window_decorations {
        let compat_dir = find_compatdata_dir(steam_libraries, appid_u32)
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                steam_root
                    .join("steamapps/compatdata")
                    .join(appid_u32.to_string())
            });
        ensure_wine_borderless_in_prefix(&compat_dir)?;
        wine_borderless_written = true;
        notes.push("已写入 Wine 无边框规则（Decorated=N，消除桌面模式 KDE 标题栏裁切启动器顶部）".into());
    }

    let mut borderless_launch_options: Option<String> = None;
    let mut steam_restarted = false;

    if let Some(enable_unity_args) = enable_unity_borderless_1280x800 {
        let account = select_account_for_mutation(&steam_root, account_id)?;
        let shortcuts_vdf = PathBuf::from(&account.shortcuts_vdf_path);
        let existing = read_shortcuts_file(&shortcuts_vdf)?
            .into_iter()
            .find(|s| s.appid_u32 == appid_u32)
            .ok_or_else(|| {
                CoreError::NotFound(format!("未在 Steam 快捷方式中找到 AppID {}", appid_u32))
            })?;
        let new_opts = toggle_unity_borderless_1280x800_args(&existing.launch_options, enable_unity_args);

        let steam_was_running =
            ensure_steam_safe_for_vdf_write(home_dir, restart_steam, manage_live_steam)?;
        retarget_shortcut_file(
            &shortcuts_vdf,
            appid_u32,
            &existing.exe_unquoted,
            &existing.start_dir_unquoted,
            None,
            Some(&new_opts),
        )?;
        let (restarted, _) =
            finalize_steam_restart(steam_was_running, restart_steam, manage_live_steam);
        steam_restarted = restarted;
        borderless_launch_options = Some(new_opts);
        notes.push(if enable_unity_args {
            "已启用 Unity 1280×800 无边框窗口启动项（桌面模式下 Steam+X 键盘也能弹在顶层）".into()
        } else {
            "已还原默认全屏启动项（游戏模式原生适配）".into()
        });
    }

    Ok(ApplyGameDisplayFixResult {
        appid_u32,
        wine_borderless_written,
        borderless_launch_options,
        steam_restarted,
        message: if notes.is_empty() {
            "未选择任何显示修复项".into()
        } else {
            notes.join("；")
        },
    })
}

/// Apply HoYoPlay desktop borderless fix (`user.reg` `Decorated=N`) and/or Unity 1280×800 borderless window flags.
pub fn apply_game_display_fix(
    appid_u32: u32,
    disable_wine_window_decorations: bool,
    enable_unity_borderless_1280x800: Option<bool>,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<ApplyGameDisplayFixResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let libs = discover_steam_libraries(&home);
        apply_game_display_fix_with_roots(
            &home,
            &libs,
            appid_u32,
            disable_wine_window_decorations,
            enable_unity_borderless_1280x800,
            account_id,
            restart_steam,
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (
            appid_u32,
            disable_wine_window_decorations,
            enable_unity_borderless_1280x800,
            account_id,
            restart_steam,
        );
        Err(CoreError::UnsupportedPlatform(
            "应用 Wine/Unity 显示修复仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Open-Source Community Proton Mirror Installer (DW-Proton) ====================

/// Strict HTTPS-443 host allowlist validation for LinDeck's GitCode / GitHub Proton runtime mirror.
pub fn validate_proton_mirror_url(url: &str, source: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "Proton 镜像链接包含非法空白或控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "Proton 镜像链接必须使用 HTTPS-443：{}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(
            "Proton 镜像链接域名或凭证格式非法".into(),
        ));
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝非 443 端口的 Proton 镜像链接：{}",
                port
            )));
        }
        h.to_ascii_lowercase()
    } else {
        authority.to_ascii_lowercase()
    };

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
                "不支持的 Proton 镜像源：{}",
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

/// Compute lowercase hex SHA-256 of a file and compare in constant time against `expected_hex`.
pub fn verify_file_sha256_ct(path: &Path, expected_hex: &str) -> CoreResult<String> {
    let expected_norm = expected_hex.trim().to_ascii_lowercase();
    if expected_norm.len() != 64 || !expected_norm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidInput(format!(
            "无效的 SHA-256 校验值格式：{}",
            expected_hex
        )));
    }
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

fn validate_proton_tar_rel_segments(raw: &str, label: &str) -> CoreResult<Vec<String>> {
    if raw.contains('\0') || raw.contains('\n') || raw.contains('\r') || raw.contains('\\') {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层归档{}包含非法控制字符或反斜杠：{}",
            label, raw
        )));
    }
    let mut trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层归档{}路径为空",
            label
        )));
    }
    if trimmed.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层归档{}包含绝对路径：{}",
            label, raw
        )));
    }
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    if trimmed.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层归档{}包含绝对路径：{}",
            label, raw
        )));
    }
    if trimmed.len() >= 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层归档{}包含盘符路径：{}",
            label, raw
        )));
    }
    let mut segs = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(CoreError::SecurityViolation(format!(
                "兼容层归档{}包含非法目录穿越 '..'：{}",
                label, raw
            )));
        }
        segs.push(seg.to_string());
    }
    Ok(segs)
}

fn validate_proton_tar_symlink_syntax(raw_target: &str) -> CoreResult<String> {
    if raw_target.contains('\0')
        || raw_target.contains('\n')
        || raw_target.contains('\r')
        || raw_target.contains('\\')
    {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层符号链接目标包含非法字符或反斜杠：{}",
            raw_target
        )));
    }
    let trimmed = raw_target.trim();
    if trimmed.is_empty() {
        return Err(CoreError::SecurityViolation(
            "兼容层符号链接目标为空".into(),
        ));
    }
    if trimmed.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层符号链接指向绝对路径：{}",
            raw_target
        )));
    }
    if trimmed.len() >= 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层符号链接包含盘符路径：{}",
            raw_target
        )));
    }
    let no_trailing = trimmed.trim_end_matches('/');
    if no_trailing.is_empty()
        || no_trailing == "."
        || no_trailing == ".."
        || no_trailing.ends_with("/.")
        || no_trailing.ends_with("/..")
    {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层符号链接禁止指向 '.' 或 '..' 目录：{}",
            raw_target
        )));
    }
    Ok(trimmed.to_string())
}

fn resolve_proton_tar_segments_with_symlinks(
    start_segs: &[String],
    rel_target: Option<&str>,
    symlink_map: &HashMap<String, String>,
    safe_root: &str,
    self_link_key: Option<&str>,
) -> CoreResult<Vec<String>> {
    use std::collections::VecDeque;

    let mut pending: VecDeque<String> = VecDeque::new();
    for s in start_segs {
        pending.push_back(s.clone());
    }
    if let Some(rel) = rel_target {
        for seg in rel.split('/') {
            pending.push_back(seg.to_string());
        }
    }

    let mut stack: Vec<String> = Vec::new();
    let mut expansions = 0usize;
    let mut active_set: HashSet<String> = HashSet::new();
    if let Some(k) = self_link_key {
        active_set.insert(k.to_string());
    }

    while let Some(seg) = pending.pop_front() {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if stack.len() <= 1 {
                return Err(CoreError::SecurityViolation(format!(
                    "兼容层符号链接或路径解析逃逸根目录 '{}'",
                    safe_root
                )));
            }
            stack.pop();
            continue;
        }

        stack.push(seg);
        let key = stack.join("/");
        if let Some(target_raw) = symlink_map.get(&key) {
            expansions += 1;
            if expansions > 64 || !active_set.insert(key.clone()) {
                return Err(CoreError::SecurityViolation(format!(
                    "兼容层压缩包存在循环或过深符号链接：{}",
                    key
                )));
            }
            // Pop the symlink segment itself so its target is resolved relative to its parent directory.
            stack.pop();
            let target_segs: Vec<String> = target_raw
                .split('/')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            for t_seg in target_segs.into_iter().rev() {
                pending.push_front(t_seg);
            }
        }
    }

    if stack.first().map(String::as_str) != Some(safe_root) {
        return Err(CoreError::SecurityViolation(format!(
            "兼容层路径解析结果脱离顶层目录 '{}'",
            safe_root
        )));
    }
    Ok(stack)
}

fn split_tar_verbose_tail(trimmed_line: &str) -> Option<&str> {
    let first_few: Vec<&str> = trimmed_line.split_whitespace().take(9).collect();
    if first_few.len() < 6 {
        return None;
    }
    let skip_fields = if first_few
        .get(3)
        .is_some_and(|t| t.len() == 10 && t.chars().nth(4) == Some('-'))
    {
        5usize
    } else if first_few.len() >= 9 {
        8usize
    } else {
        5usize
    };

    let mut cursor = trimmed_line;
    for _ in 0..skip_fields {
        cursor = cursor.trim_start();
        if let Some(idx) = cursor.find(char::is_whitespace) {
            cursor = &cursor[idx..];
        } else {
            return None;
        }
    }
    let rest = cursor.trim_start();
    (!rest.is_empty()).then_some(rest)
}

/// Validate `tar --quoting-style=literal -tvJf` verbose listing for Proton runtimes (independent of `archive.rs`).
/// Rejects `p`/`c`/`b` device/FIFO nodes, `..`, leading `/`, `\`, multi-root entries, escaping root-relative
/// hardlinks, and escaping/cyclic symlinks (segment-by-segment 2-pass resolution without pre-folding `..`)
/// while permitting intra-`safe_root` library symlinks (e.g. `.so -> .so.1 -> .so.1.2`, `lib64 -> lib`).
pub fn validate_proton_tar_verbose_listing(listing: &str, expected_root: &str) -> CoreResult<()> {
    let safe_root = validate_single_entry_name(expected_root)?;
    let mut saw_vdf = false;
    let mut saw_proton = false;
    let mut symlink_map: HashMap<String, String> = HashMap::new();
    let mut symlink_defs: Vec<(Vec<String>, String)> = Vec::new();
    let mut all_entry_paths: Vec<Vec<String>> = Vec::new();

    // Pass 1: parse all verbose listing entries, validate raw path syntax, devices, and hardlinks.
    for raw_line in listing.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first_char = trimmed.chars().next().unwrap_or('?');
        if matches!(first_char, 'p' | 'c' | 'b') {
            return Err(CoreError::SecurityViolation(format!(
                "兼容层归档包含非法设备或管道节点（类型 '{}'）：{}",
                first_char, trimmed
            )));
        }
        if !matches!(first_char, '-' | 'd' | 'l' | 'h') {
            return Err(CoreError::SecurityViolation(format!(
                "兼容层归档包含不受支持的条目类型 '{}'：{}",
                first_char, trimmed
            )));
        }
        let raw_tail = split_tar_verbose_tail(trimmed).ok_or_else(|| {
            CoreError::SecurityViolation(format!("无法解析 tar 详细列表行：{}", trimmed))
        })?;

        match first_char {
            'h' => {
                let mut candidates = Vec::new();
                if let Some((l, r)) = raw_tail.split_once(" link to ") {
                    candidates.push((l, r));
                }
                if let Some((l, r)) = raw_tail.rsplit_once(" link to ") {
                    candidates.push((l, r));
                }
                if candidates.is_empty() {
                    if let Some((l, r)) = raw_tail.split_once(" -> ") {
                        candidates.push((l, r));
                    }
                    if let Some((l, r)) = raw_tail.rsplit_once(" -> ") {
                        candidates.push((l, r));
                    }
                }
                if candidates.is_empty() {
                    return Err(CoreError::SecurityViolation(format!(
                        "兼容层硬链接缺少目标路径：{}",
                        trimmed
                    )));
                }
                for (left, right) in candidates {
                    let entry_segs = validate_proton_tar_rel_segments(left, "硬链接")?;
                    let target_segs = validate_proton_tar_rel_segments(right, "硬链接目标")?;
                    if entry_segs.first().map(String::as_str) != Some(safe_root.as_str()) {
                        return Err(CoreError::SecurityViolation(format!(
                            "兼容层硬链接脱离顶层目录 '{}'：{}",
                            safe_root, left
                        )));
                    }
                    if target_segs.first().map(String::as_str) != Some(safe_root.as_str()) {
                        return Err(CoreError::SecurityViolation(format!(
                            "兼容层硬链接目标脱离顶层目录 '{}'：{}",
                            safe_root, right
                        )));
                    }
                    all_entry_paths.push(entry_segs);
                    all_entry_paths.push(target_segs);
                }
            }
            'l' => {
                let mut candidates = Vec::new();
                if let Some((l, r)) = raw_tail.split_once(" -> ") {
                    candidates.push((l, r));
                }
                if let Some((l, r)) = raw_tail.rsplit_once(" -> ") {
                    candidates.push((l, r));
                }
                if candidates.is_empty() {
                    return Err(CoreError::SecurityViolation(format!(
                        "兼容层符号链接缺少目标路径：{}",
                        trimmed
                    )));
                }
                for (idx, (left, right)) in candidates.into_iter().enumerate() {
                    let entry_segs = validate_proton_tar_rel_segments(left, "符号链接")?;
                    if entry_segs.first().map(String::as_str) != Some(safe_root.as_str()) {
                        return Err(CoreError::SecurityViolation(format!(
                            "兼容层符号链接脱离顶层目录 '{}'：{}",
                            safe_root, left
                        )));
                    }
                    if entry_segs.len() < 2 {
                        return Err(CoreError::SecurityViolation(format!(
                            "拒绝顶层目录 '{}' 为符号链接",
                            safe_root
                        )));
                    }
                    let validated_target = validate_proton_tar_symlink_syntax(right)?;
                    // Immediate pure-lexical depth check against parent directory
                    let mut lexical_depth = entry_segs.len() - 1;
                    for seg in validated_target.split('/') {
                        if seg.is_empty() || seg == "." {
                            continue;
                        }
                        if seg == ".." {
                            if lexical_depth <= 1 {
                                return Err(CoreError::SecurityViolation(format!(
                                    "兼容层符号链接逃逸根目录 '{}'：{}",
                                    safe_root, right
                                )));
                            }
                            lexical_depth -= 1;
                        } else {
                            lexical_depth += 1;
                        }
                    }
                    if idx == 0 {
                        let key = entry_segs.join("/");
                        if symlink_map.contains_key(&key) {
                            return Err(CoreError::SecurityViolation(format!(
                                "兼容层压缩包包含重复符号链接定义：{}",
                                key
                            )));
                        }
                        symlink_map.insert(key, validated_target.clone());
                        symlink_defs.push((entry_segs.clone(), validated_target));
                        all_entry_paths.push(entry_segs);
                    }
                }
            }
            '-' | 'd' => {
                let entry_segs = validate_proton_tar_rel_segments(raw_tail, "条目")?;
                if entry_segs.is_empty() {
                    continue;
                }
                if entry_segs[0] != safe_root {
                    return Err(CoreError::SecurityViolation(format!(
                        "压缩包顶层目录 '{}' 与声明目录 '{}' 不一致",
                        entry_segs[0], safe_root
                    )));
                }
                if first_char == '-' && entry_segs.len() == 2 {
                    if entry_segs[1] == "compatibilitytool.vdf" {
                        saw_vdf = true;
                    } else if entry_segs[1] == "proton" {
                        saw_proton = true;
                    }
                }
                all_entry_paths.push(entry_segs);
            }
            _ => {}
        }
    }

    // Pass 2: segment-by-segment resolution across ALL collected symlinks (order-independent!).
    for (entry_segs, raw_target) in &symlink_defs {
        let key = entry_segs.join("/");
        let parent_segs = &entry_segs[..entry_segs.len() - 1];
        let resolved = resolve_proton_tar_segments_with_symlinks(
            parent_segs,
            Some(raw_target.as_str()),
            &symlink_map,
            &safe_root,
            Some(&key),
        )?;
        if resolved == *entry_segs {
            return Err(CoreError::SecurityViolation(format!(
                "兼容层压缩包包含自指符号链接：{}",
                key
            )));
        }
    }

    for entry_segs in &all_entry_paths {
        if entry_segs.len() > 1 {
            for k in 1..entry_segs.len() {
                let ancestor_key = entry_segs[..k].join("/");
                if symlink_map.contains_key(&ancestor_key) {
                    return Err(CoreError::SecurityViolation(format!(
                        "兼容层压缩包条目 '{}' 穿越了符号链接目录 '{}'",
                        entry_segs.join("/"),
                        ancestor_key
                    )));
                }
            }
            let parent_segs = &entry_segs[..entry_segs.len() - 1];
            let _ = resolve_proton_tar_segments_with_symlinks(
                parent_segs,
                None,
                &symlink_map,
                &safe_root,
                None,
            )?;
        }
    }

    if !saw_vdf || !saw_proton {
        return Err(CoreError::InvalidInput(format!(
            "兼容层归档 '{}' 缺少顶层 compatibilitytool.vdf 或 proton 可执行脚本",
            safe_root
        )));
    }
    Ok(())
}

/// Validate `tar -tJf` output entries to prevent absolute paths, backslashes, `..` traversal, or multi-root escapes.
pub fn validate_tar_listing_entries(listing: &str, expected_root: &str) -> CoreResult<()> {
    let safe_root = validate_single_entry_name(expected_root)?;
    let mut saw_vdf = false;
    let mut saw_proton = false;

    for raw_line in listing.lines() {
        let entry = raw_line.trim();
        if entry.is_empty() || entry == "." || entry == "./" {
            continue;
        }
        if entry.starts_with('/') || entry.contains('\\') || entry.contains('\0') {
            return Err(CoreError::SecurityViolation(format!(
                "压缩包包含非法绝对路径或反斜杠：{}",
                entry
            )));
        }
        let norm = entry.trim_start_matches("./");
        let segs: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() || segs.contains(&"..") {
            return Err(CoreError::SecurityViolation(format!(
                "压缩包包含非法目录穿越条目：{}",
                entry
            )));
        }
        if segs[0] != safe_root {
            return Err(CoreError::SecurityViolation(format!(
                "压缩包顶层目录 '{}' 与声明目录 '{}' 不一致",
                segs[0], safe_root
            )));
        }
        if segs.len() == 2 && segs[1] == "compatibilitytool.vdf" {
            saw_vdf = true;
        }
        if segs.len() == 2 && segs[1] == "proton" {
            saw_proton = true;
        }
    }

    if !saw_vdf || !saw_proton {
        return Err(CoreError::InvalidInput(format!(
            "兼容层归档 '{}' 缺少顶层 compatibilitytool.vdf 或 proton 可执行脚本",
            safe_root
        )));
    }
    Ok(())
}

/// Verify each downloaded chunk SHA-256, reassemble into `dest_archive`, and verify the full archive SHA-256 in constant time.
pub fn reassemble_verified_chunks(
    chunks: &[(PathBuf, String)],
    dest_archive: &Path,
    expected_full_sha256: &str,
) -> CoreResult<u64> {
    if chunks.is_empty() {
        return Err(CoreError::InvalidInput("分片列表为空，无法拼装兼容层归档".into()));
    }
    if let Ok(meta) = std::fs::symlink_metadata(dest_archive) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接归档路径：{}",
                dest_archive.display()
            )));
        }
    }
    if let Some(parent) = dest_archive.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp_dest = dest_archive.with_extension("assembling.tmp");
    let mut out = std::fs::File::create(&tmp_dest)?;
    let mut full_hasher = Sha256::new();
    let mut total_written = 0u64;
    let mut buf = vec![0u8; 256 * 1024];

    for (chunk_path, expected_chunk_sha) in chunks {
        verify_file_sha256_ct(chunk_path, expected_chunk_sha)?;
        let mut src = std::fs::File::open(chunk_path)?;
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
    drop(out);

    let actual_full = format!("{:x}", full_hasher.finalize());
    let expected_norm = expected_full_sha256.trim().to_ascii_lowercase();
    if expected_norm.len() != 64
        || !bool::from(actual_full.as_bytes().ct_eq(expected_norm.as_bytes()))
    {
        let _ = std::fs::remove_file(&tmp_dest);
        return Err(CoreError::SecurityViolation(format!(
            "拼装后的完整兼容层归档 SHA-256 校验失败（实际 {}，预期 {}）",
            &actual_full[..16],
            &expected_norm[..expected_norm.len().min(16)]
        )));
    }

    std::fs::rename(&tmp_dest, dest_archive)?;
    Ok(total_written)
}

/// Resolve a `Location` redirect value (either absolute `https://...` or origin-relative `/...`)
/// against `current_url`, rejecting non-HTTPS redirect targets.
pub fn resolve_redirect_target_url(current_url: &str, location: &str) -> CoreResult<String> {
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
        if authority.is_empty() {
            return Err(CoreError::SecurityViolation(
                "无法解析镜像源主机名以拼接相对重定向路径".into(),
            ));
        }
        return Ok(format!("https://{}{}", authority, loc));
    }
    Err(CoreError::SecurityViolation(format!(
        "拒绝非 HTTPS 或非法重定向目标：{}",
        loc
    )))
}

#[cfg(target_os = "linux")]
fn resolve_mirror_redirect_chain(initial_url: &str, source: &str) -> CoreResult<String> {
    let mut current = initial_url.trim().to_string();
    for _ in 0..=5 {
        validate_proton_mirror_url(&current, source)?;
        let mut cmd = host_command("curl");
        if source == "gitcode" {
            cmd.args(["--noproxy", "*"]);
        }
        // NOTE: Must use `GET` with 1-byte range (`-r 0-0`) instead of `HEAD` (`-I`):
        // GitCode's ELB answers `HEAD` with a synthetic `200 OK` (no `Location`), whereas
        // `GET` returns the real `302 Found` -> `https://file-cdn.gitcode.com/...?auth_key=...`
        // (0 bytes transferred), and the final CDN hop honors `-r 0-0` with `206` (1 byte).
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
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.8",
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
            let next_url = resolve_redirect_target_url(&current, &raw_loc)?;
            validate_proton_mirror_url(&next_url, source)?;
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
fn fetch_proton_runtime_manifest() -> CoreResult<(ProtonRuntimeManifest, String)> {
    let sources = [
        (
            "gitcode",
            format!(
                "https://gitcode.com/{}/releases/download/{}/{}",
                PROTON_MIRROR_GITCODE_REPO, PROTON_RUNTIMES_TAG, PROTON_RUNTIMES_MANIFEST_FILE
            ),
        ),
        (
            "github",
            format!(
                "https://github.com/{}/releases/download/{}/{}",
                PROTON_MIRROR_GITHUB_REPO, PROTON_RUNTIMES_TAG, PROTON_RUNTIMES_MANIFEST_FILE
            ),
        ),
    ];

    let mut errors: Vec<String> = Vec::new();
    for (source, url) in &sources {
        let final_url = match resolve_mirror_redirect_chain(url, source) {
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
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.8",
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
                match serde_json::from_str::<ProtonRuntimeManifest>(body) {
                    Ok(manifest) if !manifest.runtimes.is_empty() => {
                        return Ok((manifest, (*source).to_string()));
                    }
                    Ok(_) => errors.push(format!("{}: manifest runtimes 为空", source)),
                    Err(e) => errors.push(format!("{}: 解析 JSON 失败 ({})", source, e)),
                }
            }
            Ok(o) => errors.push(format!(
                "{}: HTTP/curl 失败 ({})",
                source,
                concise_curl_stderr(&String::from_utf8_lossy(&o.stderr))
            )),
            Err(e) => errors.push(format!("{}: 调用 curl 失败 ({})", source, e)),
        }
    }

    Err(CoreError::CommandFailed(format!(
        "无法从 GitCode 或 GitHub 获取开源 Proton 镜像清单（{}）",
        errors.join("；")
    )))
}

/// Download, constant-time SHA-256 verify, safely extract into `<steam_root>/compatibilitytools.d/`,
/// and optionally bind an open-source community Proton build (currently `DW-Proton` with upstream
/// Wine `crypt32.dll` fix for Genshin Impact CN 1-minute `mhypbase` crashes) via GitCode CN mirror
/// with automatic GitHub fallback.
pub fn install_community_proton_runtime(
    runtime_id: &str,
    bind_appid_u32: Option<u32>,
    restart_steam: bool,
) -> CoreResult<InstallCommunityProtonResult> {
    let target_id = if runtime_id.trim().is_empty() {
        "dwproton"
    } else {
        runtime_id.trim()
    };
    if !target_id.eq_ignore_ascii_case("dwproton") {
        return Err(CoreError::InvalidInput(format!(
            "暂不支持的社区 Proton 镜像标识：{}（当前支持 dwproton）",
            target_id
        )));
    }

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        use std::time::{Duration, Instant};

        {
            let mut p = proton_install_progress_lock().lock();
            if p.active {
                return Err(CoreError::InvalidInput(
                    "已有开源 Proton 兼容层安装任务正在进行中，请等待完成".into(),
                ));
            }
            *p = CommunityProtonInstallProgress {
                active: true,
                runtime_id: target_id.to_string(),
                version: String::new(),
                source_used: String::new(),
                part_index: 0,
                part_count: 0,
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 1.0,
                speed_bps: 0,
                stage: "fetching_manifest".into(),
                message: "正在直连国内镜像获取最新开源 DW-Proton 清单…".into(),
                error: None,
            };
        }

        let finish_err = |err: CoreError| -> CoreError {
            let mut p = proton_install_progress_lock().lock();
            p.active = false;
            p.stage = "error".into();
            p.error = Some(err.to_string());
            p.message = err.to_string();
            err
        };

        let home = resolve_home_dir();
        let steam_root = find_primary_steam_root(&home).ok_or_else(|| {
            finish_err(CoreError::NotFound(
                "未检测到本机 Steam 安装目录（~/.local/share/Steam）".into(),
            ))
        })?;

        let (manifest, primary_source) = fetch_proton_runtime_manifest().map_err(&finish_err)?;
        let runtime = manifest
            .runtimes
            .into_iter()
            .find(|r| r.id.eq_ignore_ascii_case(target_id))
            .ok_or_else(|| {
                finish_err(CoreError::NotFound(format!(
                    "镜像清单中未找到 {} 记录",
                    target_id
                )))
            })?;

        let safe_dir_name = validate_single_entry_name(&runtime.dir_name).map_err(&finish_err)?;
        let safe_archive_name =
            validate_single_entry_name(&runtime.archive_name).map_err(&finish_err)?;
        if runtime.parts.is_empty() {
            return Err(finish_err(CoreError::InvalidInput(
                "开源 Proton 镜像分片列表为空".into(),
            )));
        }

        let data_base = read_xdg_data_home_env().unwrap_or_else(|| home.join(".local/share"));
        let cache_dir = data_base
            .join("lindeck/runtime-cache")
            .join(&safe_dir_name);
        std::fs::create_dir_all(&cache_dir).map_err(|e| finish_err(e.into()))?;

        let part_count = runtime.parts.len();
        let total_bytes = runtime.total_bytes.max(1);
        let source_label = if primary_source == "gitcode" {
            "GitCode 国内直连镜像"
        } else {
            "GitHub 官方镜像"
        };

        {
            let mut p = proton_install_progress_lock().lock();
            p.version = runtime.version.clone();
            p.source_used = primary_source.clone();
            p.part_count = part_count;
            p.total_bytes = total_bytes;
            p.stage = "downloading".into();
            p.message = format!(
                "已连接{}，准备下载 DW-Proton {}（共 {} 个分片，支持断点续传）…",
                source_label, runtime.version, part_count
            );
        }

        let mut completed_bytes: u64 = 0;
        let mut verified_chunks: Vec<(PathBuf, String)> = Vec::with_capacity(part_count);
        let mut used_source_final = primary_source.clone();

        for (idx, part) in runtime.parts.iter().enumerate() {
            let safe_part_name = validate_single_entry_name(&part.name).map_err(&finish_err)?;
            let part_path = cache_dir.join(&safe_part_name);

            // Fast resume: if chunk is already downloaded & passes SHA-256, reuse immediately!
            if part_path.is_file() && verify_file_sha256_ct(&part_path, &part.sha256).is_ok() {
                completed_bytes = completed_bytes.saturating_add(part.size_bytes);
                verified_chunks.push((part_path, part.sha256.clone()));
                let mut p = proton_install_progress_lock().lock();
                p.part_index = idx + 1;
                p.downloaded_bytes = completed_bytes.min(total_bytes);
                p.percent = ((completed_bytes as f64 / total_bytes as f64) * 84.0).min(84.0);
                p.message = format!(
                    "已复用本地校验通过的分片 {}/{}…",
                    idx + 1,
                    part_count
                );
                continue;
            }

            // Discard full-size/oversized corrupt stale part before resuming (avoids HTTP 416)
            if let Ok(m) = std::fs::metadata(&part_path) {
                if m.len() >= part.size_bytes {
                    let _ = std::fs::remove_file(&part_path);
                }
            }

            let candidate_sources: Vec<(&str, &str)> = if primary_source == "gitcode" {
                vec![
                    ("gitcode", part.url_gitcode.as_str()),
                    ("github", part.url_github.as_str()),
                ]
            } else {
                vec![
                    ("github", part.url_github.as_str()),
                    ("gitcode", part.url_gitcode.as_str()),
                ]
            };

            let mut part_ok = false;
            let mut last_part_err = String::new();

            for (src_kind, raw_url) in candidate_sources {
                if raw_url.trim().is_empty() {
                    continue;
                }
                let final_url = match resolve_mirror_redirect_chain(raw_url, src_kind) {
                    Ok(u) => u,
                    Err(e) => {
                        last_part_err = e.to_string();
                        continue;
                    }
                };

                {
                    let mut p = proton_install_progress_lock().lock();
                    p.part_index = idx + 1;
                    p.source_used = src_kind.to_string();
                    p.message = format!(
                        "正在从 {} 下载 DW-Proton {}（分片 {}/{}）…",
                        if src_kind == "gitcode" {
                            "GitCode 国内源"
                        } else {
                            "GitHub 国际源"
                        },
                        runtime.version,
                        idx + 1,
                        part_count
                    );
                }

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
                        "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.8",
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

                let mut last_t = Instant::now();
                let mut last_b = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                let mut smooth_bps = 0u64;

                let st = loop {
                    match child.try_wait() {
                        Ok(Some(s)) => break s,
                        Ok(None) => {
                            let now = Instant::now();
                            let cur_part =
                                std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                            let dt = now.duration_since(last_t).as_secs_f64();
                            if dt >= 0.45 {
                                let delta = cur_part.saturating_sub(last_b);
                                let inst = (delta as f64 / dt) as u64;
                                smooth_bps = if smooth_bps == 0 {
                                    inst
                                } else {
                                    (smooth_bps * 2 + inst) / 3
                                };
                                last_t = now;
                                last_b = cur_part;
                            }
                            let cur_total = completed_bytes.saturating_add(cur_part);
                            let pct = ((cur_total as f64 / total_bytes as f64) * 84.0).min(84.0);
                            {
                                let mut p = proton_install_progress_lock().lock();
                                p.downloaded_bytes = cur_total.min(total_bytes);
                                p.percent = pct.max(2.0);
                                p.speed_bps = smooth_bps;
                            }
                            std::thread::sleep(Duration::from_millis(250));
                        }
                        Err(e) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            last_part_err = e.to_string();
                            break std::process::ExitStatus::default();
                        }
                    }
                };

                if !st.success() {
                    let mut err_s = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut err_s);
                    }
                    last_part_err = err_s.trim().to_string();
                    continue;
                }

                match verify_file_sha256_ct(&part_path, &part.sha256) {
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
                    "下载或校验 DW-Proton 分片 {}/{} 失败（再次点击可断点续传）：{}",
                    idx + 1,
                    part_count,
                    last_part_err
                ))));
            }

            completed_bytes = completed_bytes.saturating_add(part.size_bytes);
            verified_chunks.push((part_path, part.sha256.clone()));
        }

        // Reassemble & verify full archive SHA-256 in constant time
        {
            let mut p = proton_install_progress_lock().lock();
            p.stage = "verifying".into();
            p.downloaded_bytes = total_bytes;
            p.percent = 87.0;
            p.speed_bps = 0;
            p.message = "分片下载完成，正在拼装并执行全量 SHA-256 完整性校验…".into();
        }
        let full_archive_path = cache_dir.join(&safe_archive_name);
        reassemble_verified_chunks(&verified_chunks, &full_archive_path, &runtime.sha256)
            .map_err(&finish_err)?;

        // Inspect tar verbose listing against traversal, escaping symlinks/hardlinks, and device nodes before extracting.
        // Force `LC_ALL=C.UTF-8` and `--quoting-style=literal` so GNU tar does not emit
        // octal `\NNN` escapes that would falsely look like backslashes.
        let mut list_out = host_command("tar")
            .env("LC_ALL", "C.UTF-8")
            .args(["--quoting-style=literal", "-tvJf"])
            .arg(&full_archive_path)
            .output()
            .map_err(|e| {
                finish_err(CoreError::CommandFailed(format!(
                    "调用 tar 校验兼容层归档结构失败：{}",
                    e
                )))
            })?;
        if !list_out.status.success() {
            let stderr_s = String::from_utf8_lossy(&list_out.stderr);
            if stderr_s.contains("quoting-style") || stderr_s.contains("unrecognized option") {
                list_out = host_command("tar")
                    .env("LC_ALL", "C.UTF-8")
                    .args(["-tvJf"])
                    .arg(&full_archive_path)
                    .output()
                    .map_err(|e| {
                        finish_err(CoreError::CommandFailed(format!(
                            "调用 tar 校验兼容层归档结构失败：{}",
                            e
                        )))
                    })?;
            }
        }
        if !list_out.status.success() {
            return Err(finish_err(CoreError::CommandFailed(format!(
                "兼容层 tar.xz 归档校验失败：{}",
                String::from_utf8_lossy(&list_out.stderr).trim()
            ))));
        }
        let listing = String::from_utf8_lossy(&list_out.stdout);
        validate_proton_tar_verbose_listing(&listing, &safe_dir_name).map_err(&finish_err)?;

        // Extract cleanly into staging dir inside <steam_root>/compatibilitytools.d/
        {
            let mut p = proton_install_progress_lock().lock();
            p.stage = "extracting".into();
            p.percent = 92.0;
            p.message = format!(
                "SHA-256 校验通过！正在解压 DW-Proton {} 到 Steam 兼容层目录（约 15–30 秒）…",
                runtime.version
            );
        }
        let compat_tools_root = steam_root.join("compatibilitytools.d");
        std::fs::create_dir_all(&compat_tools_root).map_err(|e| finish_err(e.into()))?;
        let stage_dir = compat_tools_root.join(format!(".lindeck-stage-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&stage_dir).map_err(|e| finish_err(e.into()))?;

        let extract_out = host_command("tar")
            .env("LC_ALL", "C.UTF-8")
            .args(["--no-same-owner", "-xJf"])
            .arg(&full_archive_path)
            .arg("-C")
            .arg(&stage_dir)
            .output()
            .map_err(|e| {
                let _ = std::fs::remove_dir_all(&stage_dir);
                finish_err(CoreError::CommandFailed(format!(
                    "解压 DW-Proton 归档失败：{}",
                    e
                )))
            })?;
        if !extract_out.status.success() {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(finish_err(CoreError::CommandFailed(format!(
                "tar 解压 DW-Proton 失败：{}",
                String::from_utf8_lossy(&extract_out.stderr).trim()
            ))));
        }

        let extracted_root = stage_dir.join(&safe_dir_name);
        if !extracted_root.join("compatibilitytool.vdf").is_file()
            || !extracted_root.join("proton").is_file()
        {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(finish_err(CoreError::CommandFailed(
                "解压后的 DW-Proton 目录缺少 compatibilitytool.vdf 或 proton 可执行脚本".into(),
            )));
        }

        let final_install_dir = compat_tools_root.join(&safe_dir_name);
        if let Ok(meta) = std::fs::symlink_metadata(&final_install_dir) {
            if meta.file_type().is_symlink() {
                let _ = std::fs::remove_dir_all(&stage_dir);
                return Err(finish_err(CoreError::SecurityViolation(format!(
                    "拒绝覆盖符号链接兼容层目录：{}",
                    final_install_dir.display()
                ))));
            }
            if meta.is_dir() {
                std::fs::remove_dir_all(&final_install_dir).map_err(|e| {
                    let _ = std::fs::remove_dir_all(&stage_dir);
                    finish_err(e.into())
                })?;
            }
        }
        std::fs::rename(&extracted_root, &final_install_dir).map_err(|e| {
            let _ = std::fs::remove_dir_all(&stage_dir);
            finish_err(e.into())
        })?;
        let _ = std::fs::remove_dir_all(&stage_dir);
        // Clean temporary chunk cache after verified install succeeds
        let _ = std::fs::remove_dir_all(&cache_dir);

        // Optional: automatically bind the newly installed DW-Proton to target Steam shortcut (e.g. Genshin CN)!
        let mut bound_appid = None;
        let mut steam_restarted = false;
        if let Some(appid) = bind_appid_u32.filter(|&id| id != 0) {
            {
                let mut p = proton_install_progress_lock().lock();
                p.stage = "binding".into();
                p.percent = 97.0;
                p.message = format!(
                    "DW-Proton {} 已安装！正在自动绑定至快捷方式并安全重启 Steam…",
                    runtime.version
                );
            }
            match update_game_proton_tool_with_roots(
                &home,
                appid,
                &runtime.tool_id,
                restart_steam,
                true,
            ) {
                Ok(upd) => {
                    bound_appid = Some(appid);
                    steam_restarted = upd.steam_restarted;
                }
                Err(e) => {
                    return Err(finish_err(CoreError::CommandFailed(format!(
                        "DW-Proton {} 已成功安装至 {}，但自动绑定快捷方式时出错：{}",
                        runtime.version,
                        final_install_dir.display(),
                        e
                    ))));
                }
            }
        }

        let done_msg = if bound_appid.is_some() {
            format!(
                "已通过{}安装开源 {}（SHA-256 校验通过）并自动绑定到《原神》{}！现在切回【游戏模式】启动即可告别 1 分钟闪退。",
                if used_source_final == "gitcode" {
                    "GitCode 国内源"
                } else {
                    "GitHub 源"
                },
                runtime.display_name,
                if steam_restarted {
                    "（已安全重启 Steam 生效）"
                } else {
                    ""
                }
            )
        } else {
            format!(
                "已通过{}安装开源 {} 到 compatibilitytools.d（SHA-256 校验通过），重启 Steam 后即可选用！",
                if used_source_final == "gitcode" {
                    "GitCode 国内源"
                } else {
                    "GitHub 源"
                },
                runtime.display_name
            )
        };

        {
            let mut p = proton_install_progress_lock().lock();
            p.active = false;
            p.percent = 100.0;
            p.stage = "done".into();
            p.message = done_msg.clone();
        }

        Ok(InstallCommunityProtonResult {
            runtime_id: runtime.id,
            tool_id: runtime.tool_id,
            display_name: runtime.display_name,
            version: runtime.version,
            install_dir: final_install_dir.to_string_lossy().into_owned(),
            source_used: used_source_final,
            sha256_verified: true,
            bound_appid_u32: bound_appid,
            steam_restarted,
            message: done_msg,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (bind_appid_u32, restart_steam);
        Err(CoreError::UnsupportedPlatform(
            "一键安装社区开源 DW-Proton 兼容层仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Pure-Rust Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::steam_vdf::{parse_compat_tool_mapping, read_shortcuts_file};
    use uuid::Uuid;

    #[test]
    fn enforces_strict_https_allowlist_for_official_game_urls() {
        assert!(validate_official_https_url("https://ys.mihoyo.com/").is_ok());
        assert!(validate_official_https_url("https://ys.mihoyo.com/cloud/").is_ok());
        assert!(validate_official_https_url("https://genshin.hoyoverse.com/").is_ok());
        assert!(validate_official_https_url("https://www.biligame.com/detail/?id=105667").is_ok());

        // Reject HTTP, spoofed subdomains, userinfo traps, and unapproved domains
        assert!(validate_official_https_url("http://ys.mihoyo.com/").is_err());
        assert!(validate_official_https_url("https://ys.mihoyo.com.evil.example/").is_err());
        assert!(validate_official_https_url("https://ys.mihoyo.com@evil.example/").is_err());
        assert!(validate_official_https_url("https://example.com/patch").is_err());

        // Recipe lookup returns exact official URLs
        assert_eq!(
            resolve_official_url("genshin-impact", "cn-official").unwrap(),
            "https://ys.mihoyo.com/"
        );
        assert_eq!(
            resolve_official_url("genshin-impact", "cn-cloud").unwrap(),
            "https://ys.mihoyo.com/cloud/"
        );
        assert_eq!(
            resolve_official_url("genshin-impact", "global").unwrap(),
            "https://genshin.hoyoverse.com/"
        );
    }

    #[test]
    fn builds_microsd_mount_launch_options_safely() {
        assert_eq!(
            build_proton_launch_options(None, true).unwrap(),
            "STEAM_COMPAT_MOUNTS=/run/media/ %command%"
        );
        assert_eq!(
            build_proton_launch_options(Some("MANGOHUD=1 %command%"), true).unwrap(),
            "STEAM_COMPAT_MOUNTS=/run/media/ MANGOHUD=1 %command%"
        );
        assert_eq!(
            build_proton_launch_options(Some("-screen-fullscreen 1"), true).unwrap(),
            "STEAM_COMPAT_MOUNTS=/run/media/ %command% -screen-fullscreen 1"
        );
        assert_eq!(
            build_proton_launch_options(Some("STEAM_COMPAT_MOUNTS=/mnt/games %command%"), true)
                .unwrap(),
            "STEAM_COMPAT_MOUNTS=/mnt/games %command%"
        );
        assert!(build_proton_launch_options(Some("bad\ninjection"), true).is_err());
    }

    #[test]
    fn validates_windows_exe_paths_and_rejects_system_or_non_exe() {
        let root = std::env::temp_dir().join(format!("lindeck_games_exe_{}", Uuid::new_v4()));
        let home = root.join("home");
        let downloads = home.join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();

        let valid_exe = downloads.join("miHoYoLauncher_install.exe");
        let txt_file = downloads.join("readme.txt");
        std::fs::write(&valid_exe, b"MZ").unwrap();
        std::fs::write(&txt_file, b"hello").unwrap();

        assert!(validate_windows_exe_path(&valid_exe.to_string_lossy(), &home).is_ok());
        assert!(validate_windows_exe_path("~/Downloads/miHoYoLauncher_install.exe", &home).is_ok());
        assert!(validate_windows_exe_path(&txt_file.to_string_lossy(), &home).is_err());
        assert!(validate_windows_exe_path("/usr/bin/fake.exe", &home).is_err());
        assert!(validate_windows_exe_path("/etc/passwd", &home).is_err());
        assert!(validate_windows_exe_path("~/Downloads/missing.exe", &home).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn full_two_stage_genshin_registration_retarget_proton_switch_and_desktop_shortcut() {
        let root = std::env::temp_dir().join(format!("lindeck_games_flow_{}", Uuid::new_v4()));
        let home = root.join("home");
        let steam = home.join(".local/share/Steam");
        let downloads = home.join("Downloads");
        let games_dir = home.join("Games/GenshinImpact");
        let flatpak_sys = root.join("flatpak/app");

        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/98765432/config")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/Proton - Experimental")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/SteamLinuxRuntime_sniper")).unwrap();
        std::fs::write(
            steam.join("steamapps/common/Proton - Experimental/proton"),
            "#!/usr/bin/env python3\n",
        )
        .unwrap();
        std::fs::write(
            steam.join("steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point"),
            "#!/bin/sh\n",
        )
        .unwrap();
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&games_dir).unwrap();
        std::fs::create_dir_all(flatpak_sys.join("com.google.Chrome/current")).unwrap();

        std::fs::write(
            steam.join("steamapps/appmanifest_1493710.acf"),
            "\"AppState\" { \"appid\" \"1493710\" \"StateFlags\" \"4\" \"name\" \"Proton Experimental\" \"installdir\" \"Proton - Experimental\" }",
        )
        .unwrap();

        let installer = downloads.join("miHoYoLauncher_install_1.4.0.exe");
        let launcher = games_dir.join("launcher.exe");
        let yuanshen = games_dir.join("YuanShen.exe");
        std::fs::write(&installer, vec![0u8; 2048]).unwrap();
        std::fs::write(&launcher, vec![0u8; 4096]).unwrap();
        std::fs::write(&yuanshen, vec![0u8; 8192]).unwrap();

        // 1. Inspect hub discovers installer, installed binaries, Steam account, Proton, and Chrome Flatpak
        let overview = inspect_game_hub_with_roots(
            &home,
            &[],
            &[steam.clone()],
            false,
            None,
            &flatpak_sys,
        );
        assert_eq!(overview.active_account_id.as_deref(), Some("98765432"));
        assert_eq!(overview.recommended_proton_tool, "proton_experimental");
        assert_eq!(overview.detected_installers.len(), 1);
        assert_eq!(overview.detected_installations.len(), 2);
        assert!(overview
            .cloud_browsers
            .iter()
            .any(|b| b.app_id == "com.google.Chrome" && b.installed));
        assert_eq!(overview.recipes[0].id, "genshin-impact");
        assert_eq!(overview.recipes[0].default_edition_id, "cn-official");

        // 2. Stage 1: Register installer .exe with NO TF card mounted — must NOT inject dead STEAM_COMPAT_MOUNTS!
        let reg = register_non_steam_game_with_roots(
            &home,
            None,
            RegisterNonSteamGameRequest {
                exe_path: installer.to_string_lossy().into_owned(),
                app_name: "原神 (国服官服)".into(),
                proton_tool: "proton_experimental".into(),
                account_id: Some("98765432".into()),
                recipe_id: Some("genshin-impact".into()),
                edition_id: Some("cn-official".into()),
                enable_microsd_mount: true,
                extra_launch_options: None,
                create_desktop_shortcut: true,
                restart_steam: false,
            },
            false,
        )
        .expect("register stage 1");

        assert_eq!(reg.launch_options, "");
        assert!(reg.desktop_shortcut_path.is_some());
        let desktop_content =
            std::fs::read_to_string(reg.desktop_shortcut_path.as_ref().unwrap()).unwrap();
        assert!(desktop_content.contains(&format!("Exec=steam steam://rungameid/{}", reg.rungameid)));

        // 3. Stage 2: Retarget shortcut to installed YuanShen.exe — exact AppID & prefix preserved!
        let retargeted = retarget_non_steam_shortcut_with_roots(
            &home,
            reg.appid_u32,
            &yuanshen.to_string_lossy(),
            None,
            Some("98765432"),
            false,
            false,
        )
        .expect("retarget stage 2");
        assert_eq!(retargeted.appid_u32, reg.appid_u32);
        assert_eq!(retargeted.rungameid, reg.rungameid);

        // 4. Switch Proton tool to proton_10
        let switched = update_game_proton_tool_with_roots(
            &home,
            reg.appid_u32,
            "proton_10",
            false,
            false,
        )
        .expect("switch proton");
        assert_eq!(switched.proton_tool, "proton_10");
        let cfg_text = std::fs::read_to_string(steam.join("config/config.vdf")).unwrap();
        let compat = parse_compat_tool_mapping(&cfg_text);
        assert_eq!(compat.get(&reg.appid_u32).unwrap().name, "proton_10");

        // 5. Register 《云·原神》 web shortcut via detected Chrome Flatpak
        let cloud = register_cloud_web_shortcut_with_roots(
            &home,
            None,
            &flatpak_sys,
            "genshin-impact",
            "云·原神 (官方云游戏)",
            Some("98765432"),
            false,
            true,
            false,
        )
        .expect("register cloud shortcut");
        assert_eq!(cloud.mode, "steam_shortcut");
        assert_eq!(cloud.browser_app_id.as_deref(), Some("com.google.Chrome"));

        let shortcuts = read_shortcuts_file(&steam.join("userdata/98765432/config/shortcuts.vdf"))
            .expect("read final shortcuts");
        assert_eq!(shortcuts.len(), 2);
        assert!(shortcuts
            .iter()
            .any(|s| s.launch_options.contains("--app=https://ys.mihoyo.com/cloud/")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn official_installer_cdn_allowlist_header_parsing_and_browser_stub_guards() {
        assert_eq!(
            resolve_official_installer_porter_url("genshin-impact", "cn-official").unwrap(),
            GENSHIN_CN_OFFICIAL_PORTER_URL
        );
        assert_eq!(
            resolve_official_installer_porter_url("genshin-impact", "global").unwrap(),
            GENSHIN_GLOBAL_OFFICIAL_PORTER_URL
        );
        assert!(resolve_official_installer_porter_url("genshin-impact", "cn-bilibili").is_err());

        let cn_cdn = "https://autopatchcn.yuanshen.com/client_app/download/launcher/20261109/mihoyo/yuanshen_setup_20261027.exe";
        let global_cdn = "https://download-porter.hoyoverse.com/download-porter/2026/11/13/GenshinImpact_install_20261027_hoyoverse.exe";
        assert!(validate_official_installer_cdn_url(cn_cdn).is_ok());
        assert!(validate_official_installer_cdn_url(global_cdn).is_ok());
        assert_eq!(
            extract_safe_exe_filename_from_url(cn_cdn).unwrap(),
            "yuanshen_setup_20261027.exe"
        );
        assert_eq!(
            extract_safe_exe_filename_from_url(global_cdn).unwrap(),
            "GenshinImpact_install_20261027_hoyoverse.exe"
        );

        // Reject HTTP, wrong ports, spoofed hosts, and non-exe URLs
        assert!(validate_official_installer_cdn_url("http://autopatchcn.yuanshen.com/a.exe").is_err());
        assert!(validate_official_installer_cdn_url("https://autopatchcn.yuanshen.com:8443/a.exe").is_err());
        assert!(validate_official_installer_cdn_url("https://autopatchcn.yuanshen.com.evil.test/a.exe").is_err());
        assert!(extract_safe_exe_filename_from_url("https://autopatchcn.yuanshen.com/readme.txt").is_err());

        // Redirect & Content-Length header parsing
        let raw_headers = "HTTP/2 302 \r\ncontent-type: text/html\r\nLocation: https://autopatchcn.yuanshen.com/client_app/yuanshen_setup_20261027.exe\r\nContent-Length: 236005344\r\n\r\n";
        assert_eq!(
            parse_http_redirect_location(raw_headers).as_deref(),
            Some("https://autopatchcn.yuanshen.com/client_app/yuanshen_setup_20261027.exe")
        );
        assert_eq!(parse_http_content_length(raw_headers), Some(236_005_344));

        // Discover/browser-stub detection
        assert!(is_discover_or_browser_stub_desktop_id(""));
        assert!(is_discover_or_browser_stub_desktop_id("org.kde.discover.desktop"));
        assert!(is_discover_or_browser_stub_desktop_id("firefox-stub.desktop"));
        assert!(!is_discover_or_browser_stub_desktop_id("com.google.Chrome.desktop"));
        assert!(!is_discover_or_browser_stub_desktop_id("org.mozilla.firefox.desktop"));

        // PE MZ header verification
        let tmp = std::env::temp_dir().join(format!("lindeck_pe_test_{}.exe", Uuid::new_v4()));
        let mut pe_bytes = vec![0u8; 4096];
        pe_bytes[0] = b'M';
        pe_bytes[1] = b'Z';
        std::fs::write(&tmp, &pe_bytes).unwrap();
        assert_eq!(verify_pe_mz_header(&tmp, 1024).unwrap(), 4096);
        assert!(verify_pe_mz_header(&tmp, 8192).is_err());
        std::fs::write(&tmp, b"<!DOCTYPE html>error page").unwrap();
        assert!(verify_pe_mz_header(&tmp, 8).is_err());
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn strips_dead_mounts_repairs_broken_shortcut_and_classifies_proton_logs() {
        // 1. Dead mount stripping when no TF card exists
        let (cleaned, changed) =
            strip_dead_microsd_mount_options("STEAM_COMPAT_MOUNTS=/run/media/ %command%", &[]);
        assert!(changed);
        assert_eq!(cleaned, "");

        let (cleaned2, changed2) = strip_dead_microsd_mount_options(
            "STEAM_COMPAT_MOUNTS=/run/media/ MANGOHUD=1 %command%",
            &[],
        );
        assert!(changed2);
        assert_eq!(cleaned2, "MANGOHUD=1 %command%");

        // Tightens broad `/run/media/` to exact mounted TF card path when card exists
        let sd = vec![PathBuf::from("/run/media/deck/SD1TB")];
        let (cleaned3, changed3) =
            strip_dead_microsd_mount_options("STEAM_COMPAT_MOUNTS=/run/media/ %command%", &sd);
        assert!(changed3);
        assert_eq!(cleaned3, "STEAM_COMPAT_MOUNTS=/run/media/deck/SD1TB %command%");

        // No-TF-card launch option builder must NOT inject dead `/run/media/`
        assert_eq!(
            build_proton_launch_options_with_mounts(None, true, &[]).unwrap(),
            ""
        );
        assert_eq!(
            build_proton_launch_options_with_mounts(None, true, &sd).unwrap(),
            "STEAM_COMPAT_MOUNTS=/run/media/deck/SD1TB %command%"
        );

        // 2. Crash log forensic classifier
        let (diag_bwrap, need_sniper_1, _) = classify_proton_log_failure(
            "bwrap: Can't find source path /run/media/: No such file or directory",
            Some(1),
            true,
        );
        assert!(diag_bwrap.contains("STEAM_COMPAT_MOUNTS"));
        assert!(!need_sniper_1);

        let (diag_sniper, need_sniper_2, _) = classify_proton_log_failure(
            "error while loading shared libraries: libstdc++.so.6: cannot open shared object file",
            Some(127),
            false,
        );
        assert!(diag_sniper.contains("sniper"));
        assert!(need_sniper_2);

        let (diag_c355, _, _) =
            classify_proton_log_failure("Unhandled exception c0000355 in mhypbase.dll", Some(1), true);
        assert!(diag_c355.contains("c0000355"));

        let (diag_py, _, _) = classify_proton_log_failure(
            "sys.prefix = '/tmp/.mount_LinDecbiBFNK/usr'\nsys.path = ['/tmp/.mount_LinDecbiBFNK/usr/share/pyshared/']",
            Some(1),
            true,
        );
        assert!(diag_py.contains("PYTHONHOME"));
        assert!(crate::core::steam_vdf::environ_bytes_tainted_by_appimage(
            b"HOME=/home/deck\0PYTHONHOME=/tmp/.mount_LinDecABC/usr\0"
        ));
        assert!(!crate::core::steam_vdf::environ_bytes_tainted_by_appimage(
            b"HOME=/home/deck\0PATH=/usr/bin\0"
        ));

        // 3. Full auto-repair of a broken v0.8.1 shortcut (dead mount + uninstalled Proton + missing trailing slash)
        let root = std::env::temp_dir().join(format!("lindeck_repair_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let steam = home.join(".local/share/Steam");
        let downloads = home.join("Downloads");
        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/55555/config")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/Proton 9.0")).unwrap();
        std::fs::write(steam.join("steamapps/common/Proton 9.0/proton"), "#!/bin/sh\n").unwrap();
        std::fs::write(
            steam.join("steamapps/appmanifest_2805730.acf"),
            "\"AppState\" { \"appid\" \"2805730\" \"StateFlags\" \"4\" \"name\" \"Proton 9.0\" \"installdir\" \"Proton 9.0\" }",
        )
        .unwrap();
        std::fs::create_dir_all(&downloads).unwrap();
        let setup_exe = downloads.join("yuanshen_setup_20261027.exe");
        std::fs::write(&setup_exe, b"MZ000000").unwrap();

        // Simulate legacy broken shortcut from v0.8.1
        let shortcut_path = steam.join("userdata/55555/config/shortcuts.vdf");
        let cfg_path = steam.join("config/config.vdf");
        let legacy = upsert_shortcut_file(
            &shortcut_path,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "原神 (国服官服)".into(),
                exe: setup_exe.to_string_lossy().into_owned(),
                start_dir: downloads.to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some("STEAM_COMPAT_MOUNTS=/run/media/ %command%".into()),
                allow_desktop_config: true,
                allow_overlay: true,
                tags: vec!["LinDeck".into()],
            },
        )
        .unwrap();
        upsert_compat_tool_mapping_file(&cfg_path, legacy.appid_u32, "proton_experimental")
            .unwrap();

        // Safety guard: create a compatdata containing YuanShen.exe — reset_prefix MUST refuse!
        let compat_dir = steam
            .join("steamapps/compatdata")
            .join(legacy.appid_u32.to_string());
        std::fs::create_dir_all(compat_dir.join("pfx/drive_c/Program Files/HoYoPlay")).unwrap();
        std::fs::write(
            compat_dir.join("pfx/drive_c/Program Files/HoYoPlay/YuanShen.exe"),
            b"MZ",
        )
        .unwrap();
        assert!(repair_managed_game_shortcut_with_roots(
            &home,
            &[],
            &[steam.clone()],
            legacy.appid_u32,
            None,
            true,
            Some("55555"),
            false,
            false,
        )
        .is_err());

        // Repair without reset_prefix fixes dead mount + switches uninstalled proton_experimental -> installed proton_9!
        let repaired = repair_managed_game_shortcut_with_roots(
            &home,
            &[],
            &[steam.clone()],
            legacy.appid_u32,
            None,
            false,
            Some("55555"),
            false,
            false,
        )
        .expect("repair broken shortcut");
        assert_eq!(repaired.launch_options, "");
        assert_eq!(repaired.proton_tool, "proton_9");
        assert!(!repaired.prefix_reset);
        assert!(repaired.fixed_items.iter().any(|m| m.contains("STEAM_COMPAT_MOUNTS")));
        assert!(repaired.fixed_items.iter().any(|m| m.contains("proton_9")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn validates_proton_mirror_urls_chunks_tar_listings_and_crash_logs() {
        // 1. Strict HTTPS-443 mirror URL allowlist
        assert!(validate_proton_mirror_url(
            "https://gitcode.com/alltogether/lindeck/releases/download/proton-runtimes/proton-runtimes.json",
            "gitcode"
        )
        .is_ok());
        assert!(validate_proton_mirror_url(
            "https://obs.cn-north-4.myhuaweicloud.com/bucket/dwproton.part00",
            "gitcode"
        )
        .is_ok());
        assert!(validate_proton_mirror_url(
            "https://github.com/Hukerr/lindeck/releases/download/proton-runtimes/proton-runtimes.json",
            "github"
        )
        .is_ok());
        assert!(validate_proton_mirror_url(
            "http://gitcode.com/alltogether/lindeck/releases/download/proton-runtimes/a.part00",
            "gitcode"
        )
        .is_err());
        assert!(validate_proton_mirror_url(
            "https://gitcode.com:8443/a.part00",
            "gitcode"
        )
        .is_err());
        assert!(validate_proton_mirror_url(
            "https://file-cdn.gitcode.com/11597715/releases/untagger_abc/proton-runtimes.json?auth_key=123",
            "gitcode"
        )
        .is_ok());
        assert!(validate_proton_mirror_url(
            "https://evil.example.com/a.part00",
            "gitcode"
        )
        .is_err());

        // 1b. Redirect target URL resolution (absolute HTTPS & relative path)
        assert_eq!(
            resolve_redirect_target_url(
                "https://gitcode.com/alltogether/lindeck/releases/download/proton-runtimes/proton-runtimes.json",
                "https://file-cdn.gitcode.com/11597715/releases/proton-runtimes.json?auth_key=1"
            )
            .unwrap(),
            "https://file-cdn.gitcode.com/11597715/releases/proton-runtimes.json?auth_key=1"
        );
        assert_eq!(
            resolve_redirect_target_url(
                "https://gitcode.com/alltogether/lindeck/releases/download/proton-runtimes/proton-runtimes.json",
                "/cdn/proton-runtimes.json"
            )
            .unwrap(),
            "https://gitcode.com/cdn/proton-runtimes.json"
        );
        assert!(resolve_redirect_target_url(
            "https://gitcode.com/a",
            "http://file-cdn.gitcode.com/a"
        )
        .is_err());
        assert!(resolve_redirect_target_url("https://gitcode.com/a", "//evil.example.com/a").is_err());

        // 2. Tar listing path-traversal defense
        let good_listing = "dwproton-11.0-18/\ndwproton-11.0-18/compatibilitytool.vdf\ndwproton-11.0-18/proton\ndwproton-11.0-18/files/bin/wine64\n";
        assert!(validate_tar_listing_entries(good_listing, "dwproton-11.0-18").is_ok());
        assert!(validate_tar_listing_entries(
            "dwproton-11.0-18/compatibilitytool.vdf\ndwproton-11.0-18/../../etc/passwd\n",
            "dwproton-11.0-18"
        )
        .is_err());
        assert!(validate_tar_listing_entries(
            "/etc/passwd\ndwproton-11.0-18/compatibilitytool.vdf\ndwproton-11.0-18/proton\n",
            "dwproton-11.0-18"
        )
        .is_err());
        assert!(validate_tar_listing_entries("dwproton-11.0-18/proton\n", "dwproton-11.0-18").is_err());

        // 3. Chunk reassembly & constant-time SHA-256 verification
        let root = std::env::temp_dir().join(format!("lindeck_dw_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let p0 = root.join("archive.part00");
        let p1 = root.join("archive.part01");
        let b0 = b"hello-dwproton-part-0-";
        let b1 = b"world-dwproton-part-1!";
        std::fs::write(&p0, b0).unwrap();
        std::fs::write(&p1, b1).unwrap();
        let h0 = format!("{:x}", Sha256::digest(b0));
        let h1 = format!("{:x}", Sha256::digest(b1));
        let mut combined_bytes = Vec::new();
        combined_bytes.extend_from_slice(b0);
        combined_bytes.extend_from_slice(b1);
        let h_full = format!("{:x}", Sha256::digest(&combined_bytes));

        let dest = root.join("reassembled.tar.xz");
        let written = reassemble_verified_chunks(
            &[(p0.clone(), h0.clone()), (p1.clone(), h1.clone())],
            &dest,
            &h_full,
        )
        .expect("reassemble valid chunks");
        assert_eq!(written, combined_bytes.len() as u64);
        assert_eq!(std::fs::read(&dest).unwrap(), combined_bytes);
        // Reject tampered expected full hash
        assert!(reassemble_verified_chunks(
            &[(p0, h0), (p1, h1)],
            &root.join("bad.tar.xz"),
            &"0".repeat(64)
        )
        .is_err());

        // 4. Genshin Unity output_log.txt mhypbase forensic detector
        let mhyp_log = "0x00006FFFFC520E03 (mhypbase) (function-name not available)\n========== END OF STACKTRACE ===========\n";
        let (code, summary, _, rec_dw) = classify_unity_crash_log(mhyp_log);
        assert_eq!(code, "genshin_cn_mhypbase_crypt32");
        assert!(summary.contains("crypt32"));
        assert!(rec_dw);

        let steam = root.join("Steam");
        let log_dir = steam.join("steamapps/compatdata/4184067406/pfx/drive_c/users/steamuser/AppData/LocalLow/miHoYo/原神");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::write(log_dir.join("output_log.txt"), mhyp_log).unwrap();
        let diag = diagnose_genshin_crash_logs_with_roots(&[steam.clone()], 4184067406);
        assert!(diag.found_logs);
        assert_eq!(diag.detected_issue_code, "genshin_cn_mhypbase_crypt32");
        assert!(diag.recommend_install_dwproton);

        // 5. Wine user.reg Decorated=N idempotent upsert & Unity 1280x800 launch option toggle
        let sample_reg = "WINE REGISTRY Version 2\n\n[Software\\\\Wine\\\\Direct3D]\n\"MaxVersionGL\"=dword:00040006\n";
        assert!(!is_wine_x11_decorated_disabled(sample_reg));
        let patched_reg = upsert_wine_x11_decorated_reg(sample_reg, false);
        assert!(is_wine_x11_decorated_disabled(&patched_reg));
        assert!(patched_reg.contains("[Software\\\\Wine\\\\Direct3D]"));
        let repatched = upsert_wine_x11_decorated_reg(&patched_reg, true);
        assert!(!is_wine_x11_decorated_disabled(&repatched));

        let with_args = toggle_unity_borderless_1280x800_args("MANGOHUD=1 %command%", true);
        assert!(with_args.contains("-popupwindow"));
        assert!(with_args.contains("-screen-width 1280"));
        assert!(with_args.contains("MANGOHUD=1 %command%"));
        let stripped_args = toggle_unity_borderless_1280x800_args(&with_args, false);
        assert_eq!(stripped_args, "MANGOHUD=1 %command%");

        // 6. Clean Proton debug logs & idempotent prefix borderless helper
        let plogs = root.join("xdg/lindeck/proton-logs");
        std::fs::create_dir_all(&plogs).unwrap();
        std::fs::write(plogs.join("steam-123.log"), vec![b'x'; 2048]).unwrap();
        let cleaned = clean_proton_logs_with_roots(&root, Some(&root.join("xdg"))).unwrap();
        assert_eq!(cleaned.removed_files, 1);
        assert_eq!(cleaned.freed_bytes, 2048);

        let compat_test = root.join("compat_borderless");
        assert!(ensure_wine_borderless_in_prefix(&compat_test).unwrap());
        assert!(!ensure_wine_borderless_in_prefix(&compat_test).unwrap());

        let catalog = build_game_catalog();
        let genshin = catalog.iter().find(|r| r.id == "genshin-impact").unwrap();
        assert!(genshin
            .gamepad_checklist
            .iter()
            .any(|s| s.contains("STEAM + 十字键左")));
        assert!(genshin
            .first_boot_checklist
            .iter()
            .any(|s| s.contains("垂直同步关闭")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn validates_proton_tar_verbose_listing_symlinks_hardlinks_and_devices() {
        // 1. Valid Proton archive with intra-safe_root .so chain and lib64 -> lib symlink
        let valid = "\
drwxr-xr-x 0/0 0 2026-01-01 00:00 dwproton-11.0-18/
-rw-r--r-- 0/0 256 2026-01-01 00:00 dwproton-11.0-18/compatibilitytool.vdf
-rwxr-xr-x 0/0 1024 2026-01-01 00:00 dwproton-11.0-18/proton
drwxr-xr-x 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/lib/
-rwxr-xr-x 0/0 4096 2026-01-01 00:00 dwproton-11.0-18/files/lib/libfoo.so.1.2.3
lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/lib/libfoo.so.1 -> libfoo.so.1.2.3
lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/lib/libfoo.so -> libfoo.so.1
lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/lib64 -> lib
hrwxr-xr-x 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/bin/wine64-link link to dwproton-11.0-18/files/lib/libfoo.so.1.2.3
";
        assert!(validate_proton_tar_verbose_listing(valid, "dwproton-11.0-18").is_ok());

        // 2. Reject FIFO / char / block device nodes
        for dev_line in [
            "prw-r--r-- 0/0 0 2026-01-01 00:00 dwproton-11.0-18/fifo\n",
            "crw-rw-rw- 0/0 1,3 2026-01-01 00:00 dwproton-11.0-18/null\n",
            "brw-rw---- 0/0 8,0 2026-01-01 00:00 dwproton-11.0-18/sda\n",
        ] {
            let listing = format!("{}{}", valid, dev_line);
            assert!(validate_proton_tar_verbose_listing(&listing, "dwproton-11.0-18").is_err());
        }

        // 3. Reject escaping symlink & cyclic symlink
        let escaping_sym = format!(
            "{}lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/evil -> ../../etc/passwd\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&escaping_sym, "dwproton-11.0-18").is_err());

        let cyclic_sym = format!(
            "{}lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/a -> b\nlrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/b -> a\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&cyclic_sym, "dwproton-11.0-18").is_err());

        // 4. Reject escaping root-relative hardlink & multi-root entry
        let escaping_hardlink = format!(
            "{}hrwxr-xr-x 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/h link to other_root/secret\n",
            valid
        );
        assert!(
            validate_proton_tar_verbose_listing(&escaping_hardlink, "dwproton-11.0-18").is_err()
        );

        let multi_root = format!(
            "{}-rw-r--r-- 0/0 10 2026-01-01 00:00 other-dir/evil\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&multi_root, "dwproton-11.0-18").is_err());

        // 5. Reject directory symlink `.`/`..` and entries traversing through a symlink prefix
        let dot_sym = format!(
            "{}lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/sub -> .\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&dot_sym, "dwproton-11.0-18").is_err());

        let traverse_sym = format!(
            "{}-rw-r--r-- 0/0 10 2026-01-01 00:00 dwproton-11.0-18/files/lib64/escape\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&traverse_sym, "dwproton-11.0-18").is_err());

        // 6. Trailing-slash `.`/`..` symlink targets MUST be rejected
        for trailing_dot in [
            "lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/selfdir -> ./\n",
            "lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/sub/up -> ../\n",
            "lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/dotdir -> sub/./\n",
            "lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/files/dotdotdir -> sub/../\n",
        ] {
            let listing = format!("{}{}", valid, trailing_dot);
            assert!(validate_proton_tar_verbose_listing(&listing, "dwproton-11.0-18").is_err());
        }

        // 7. Reject chained symlinks that collapse `..` past an unexpanded symlink (both forward & reverse order)
        let chained_forward = format!(
            "{}lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/a/b/c/link1 -> ../../x\nlrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/a/b/c/link2 -> link1/../../../y\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&chained_forward, "dwproton-11.0-18").is_err());

        let chained_reverse = format!(
            "{}lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/a/b/c/link2 -> link1/../../../y\nlrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/a/b/c/link1 -> ../../x\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&chained_reverse, "dwproton-11.0-18").is_err());

        // Even if link1 points to a sub-alias (not `./`), `../selfdir/../outside` must still be rejected
        let selfdir_combo = format!(
            "{}lrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/selfdir -> ./\nlrwxrwxrwx 0/0 0 2026-01-01 00:00 dwproton-11.0-18/a/sym2 -> ../selfdir/../outside\n",
            valid
        );
        assert!(validate_proton_tar_verbose_listing(&selfdir_combo, "dwproton-11.0-18").is_err());

        // 8. Reject backslash / control characters in validate_proton_mirror_url authority
        assert!(validate_proton_mirror_url("https://gitcode.com\\@evil.example/a", "gitcode").is_err());
        assert!(validate_proton_mirror_url("https://gitcode.com\t/a", "gitcode").is_err());
    }

    #[test]
    fn preserves_non_utf8_user_reg_initializes_prefix_and_fixes_duplicate_x11_sections() {
        let root = std::env::temp_dir().join(format!("lindeck_p109_reg_{}", Uuid::new_v4()));

        // 1. Uninitialized prefix creates #arch=win64, Shell Folders, and Decorated=N
        let compat_uninit = root.join("uninit");
        assert!(ensure_wine_borderless_in_prefix(&compat_uninit).unwrap());
        let created = std::fs::read_to_string(compat_uninit.join("pfx/user.reg")).unwrap();
        assert!(created.contains("#arch=win64"));
        assert!(created.contains("Shell Folders"));
        assert!(is_wine_x11_decorated_disabled(&created));
        assert!(!ensure_wine_borderless_in_prefix(&compat_uninit).unwrap());

        // 2. Non-UTF-8 bytes in user.reg must NOT wipe registry or write 0-byte .lindeck.bak
        let compat_nonutf8 = root.join("nonutf8");
        let pfx = compat_nonutf8.join("pfx");
        std::fs::create_dir_all(&pfx).unwrap();
        let mut raw_reg = Vec::new();
        raw_reg.extend_from_slice(b"WINE REGISTRY Version 2\n#arch=win64\n\n[Software\\\\Custom]\n\"Legacy\"=\"");
        raw_reg.extend_from_slice(&[0xD4, 0xAD, 0xC9, 0xF1]); // Non-UTF-8 GBK bytes
        raw_reg.extend_from_slice(b"\"\n\n[Software\\\\Wine\\\\X11 Driver]\n\"Decorated\"=\"N\"\n\"Decorated\"=\"Y\"\n\n[Software\\\\Wine\\\\X11 Driver] 1700000000\n\"Decorated\"=\"Y\"\n");

        let user_reg_path = pfx.join("user.reg");
        std::fs::write(&user_reg_path, &raw_reg).unwrap();
        assert!(ensure_wine_borderless_in_prefix(&compat_nonutf8).unwrap());

        let bak_bytes = std::fs::read(pfx.join("user.reg.lindeck.bak")).unwrap();
        assert_eq!(bak_bytes, raw_reg);
        let updated_bytes = std::fs::read(&user_reg_path).unwrap();
        // Original non-UTF-8 payload must still be intact byte-for-byte
        assert!(updated_bytes.windows(4).any(|w| w == [0xD4, 0xAD, 0xC9, 0xF1]));
        let updated_lossy = String::from_utf8_lossy(&updated_bytes);
        assert!(is_wine_x11_decorated_disabled(&updated_lossy));
        assert_eq!(updated_lossy.matches("\"Decorated\"=\"N\"").count(), 2);
        assert_eq!(updated_lossy.matches("\"Decorated\"=\"Y\"").count(), 0);
        // Second call is idempotent
        assert!(!ensure_wine_borderless_in_prefix(&compat_nonutf8).unwrap());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn installer_resume_head_failure_and_302_exe_redirect_guards() {
        // Equal-length stale .part MUST be discarded (>=) to prevent HTTP 416 loop
        assert!(should_discard_installer_part(1024, 1024));
        assert!(should_discard_installer_part(2048, 1024));
        assert!(!should_discard_installer_part(512, 1024));
        assert!(!should_discard_installer_part(512, 0));

        // Never reuse existing .exe when HEAD fails (total_bytes == 0)
        assert!(!should_reuse_existing_installer(10_000_000, 0));
        assert!(!should_reuse_existing_installer(5_000_000, 10_000_000));
        assert!(should_reuse_existing_installer(10_000_000, 10_000_000));

        // Do NOT stop early on .exe URL while HTTP status is still 302 redirect
        let step_302 = classify_installer_redirect_hop(
            302,
            Some("https://autopatchcn.yuanshen.com/client_app/final_setup.exe"),
            "https://ys-api.mihoyo.com/event/download_porter/link/ys_cn/official/pc_default",
        )
        .unwrap();
        assert_eq!(
            step_302,
            InstallerRedirectStep::Redirect(
                "https://autopatchcn.yuanshen.com/client_app/final_setup.exe".into()
            )
        );

        let step_302_chain = classify_installer_redirect_hop(
            302,
            Some("https://autopatchhk.yuanshen.com/client_app/cdn2_setup.exe"),
            "https://autopatchcn.yuanshen.com/client_app/final_setup.exe",
        )
        .unwrap();
        assert!(matches!(step_302_chain, InstallerRedirectStep::Redirect(_)));

        // Final 200 / 206 resolves the .exe
        let step_206 = classify_installer_redirect_hop(
            206,
            None,
            "https://autopatchhk.yuanshen.com/client_app/cdn2_setup.exe",
        )
        .unwrap();
        assert_eq!(
            step_206,
            InstallerRedirectStep::ResolvedExe(
                "https://autopatchhk.yuanshen.com/client_app/cdn2_setup.exe".into()
            )
        );
    }

    #[test]
    fn compatdata_guard_scans_users_deep_paths_and_respects_account_selection() {
        let root = std::env::temp_dir().join(format!("lindeck_p108_p121_{}", Uuid::new_v4()));
        let home = root.join("home");
        let steam = home.join(".local/share/Steam");
        let flatpak_sys = root.join("flatpak/app");

        // Deep path inside drive_c/users/ (> depth 5)
        let deep_compat = steam.join("steamapps/compatdata/123456");
        let deep_game_dir = deep_compat.join("pfx/drive_c/users/steamuser/AppData/Local/Games/MyGame/a/b/c");
        std::fs::create_dir_all(&deep_game_dir).unwrap();
        std::fs::write(deep_game_dir.join("StarRail.exe"), b"MZ").unwrap();
        assert!(compatdata_contains_protected_game_binaries(&deep_compat));

        // Account switching: 111111 (most_recent=1) vs 222222 (most_recent=0)
        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/111111/config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/222222/config")).unwrap();
        let id1 = 76_561_197_960_265_728u64 + 111111;
        let id2 = 76_561_197_960_265_728u64 + 222222;
        std::fs::write(
            steam.join("config/loginusers.vdf"),
            format!(
                "\"users\"\n{{\n\t\"{}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"Primary\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t\t\"Timestamp\"\t\t\"1750000000\"\n\t}}\n\t\"{}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"Secondary\"\n\t\t\"MostRecent\"\t\t\"0\"\n\t\t\"Timestamp\"\t\t\"1700000000\"\n\t}}\n}}\n",
                id1, id2
            ),
        )
        .unwrap();
        std::fs::create_dir_all(home.join("Games")).unwrap();
        let exe1 = home.join("Games/GameOne.exe");
        let exe2 = home.join("Games/GameTwo.exe");
        std::fs::write(&exe1, b"MZ").unwrap();
        std::fs::write(&exe2, b"MZ").unwrap();

        upsert_shortcut_file(
            &steam.join("userdata/111111/config/shortcuts.vdf"),
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Game One".into(),
                exe: exe1.to_string_lossy().into_owned(),
                start_dir: home.join("Games").to_string_lossy().into_owned(),
                ..Default::default()
            },
        )
        .unwrap();
        upsert_shortcut_file(
            &steam.join("userdata/222222/config/shortcuts.vdf"),
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Game Two".into(),
                exe: exe2.to_string_lossy().into_owned(),
                start_dir: home.join("Games").to_string_lossy().into_owned(),
                ..Default::default()
            },
        )
        .unwrap();

        let ov_default = inspect_game_hub_with_roots_for_account(
            &home,
            &[],
            &[steam.clone()],
            false,
            None,
            &flatpak_sys,
            None,
        );
        assert_eq!(ov_default.active_account_id.as_deref(), Some("111111"));
        assert_eq!(ov_default.managed_shortcuts.len(), 1);
        assert_eq!(ov_default.managed_shortcuts[0].app_name, "Game One");

        let ov_222 = inspect_game_hub_with_roots_for_account(
            &home,
            &[],
            &[steam.clone()],
            false,
            None,
            &flatpak_sys,
            Some("222222"),
        );
        assert_eq!(ov_222.active_account_id.as_deref(), Some("222222"));
        assert_eq!(ov_222.managed_shortcuts.len(), 1);
        assert_eq!(ov_222.managed_shortcuts[0].app_name, "Game Two");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn native_linux_ppsspp_shortcut_health_classification_and_repair() {
        let root = std::env::temp_dir().join(format!("lindeck_native_psp_{}", Uuid::new_v4()));
        let home = root.join("home");
        let steam = home.join(".local/share/Steam");
        let flatpak_sys = root.join("flatpak/app");
        let emu_dir = home.join(".local/share/lindeck/emulators/ppsspp");
        let wrapper_path = emu_dir.join("launch-ppsspp.sh");

        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/777777/config")).unwrap();
        std::fs::create_dir_all(&emu_dir).unwrap();
        std::fs::write(&wrapper_path, "#!/bin/sh\nexec echo ppsspp \"$@\"\n").unwrap();

        let shortcuts_vdf = steam.join("userdata/777777/config/shortcuts.vdf");
        let config_vdf = steam.join("config/config.vdf");

        // 1. Healthy native Linux PPSSPP console shortcut (no Proton, no Sniper, no microSD)
        let healthy_psp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "PPSSPP · PSP 掌机模式".into(),
                exe: wrapper_path.to_string_lossy().into_owned(),
                start_dir: emu_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some("--fullscreen".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![
                    "LinDeck".into(),
                    "Emulator".into(),
                    "PSP".into(),
                    "NativeLinux".into(),
                ],
            },
        )
        .unwrap();

        // 2. Native Linux PPSSPP per-game shortcut polluted with a stale Proton CompatToolMapping
        let stale_launch_opts =
            "--fullscreen --pause-menu-exit \"/home/deck/Games/PSP/roms/SilentHill.iso\"";
        let stale_psp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Silent Hill Origins (PSP)".into(),
                exe: wrapper_path.to_string_lossy().into_owned(),
                start_dir: emu_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some(stale_launch_opts.into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![
                    "LinDeck".into(),
                    "Emulator".into(),
                    "PSP".into(),
                    "NativeLinux".into(),
                ],
            },
        )
        .unwrap();
        upsert_compat_tool_mapping_file(&config_vdf, stale_psp.appid_u32, "proton_experimental")
            .unwrap();

        // 3. Untagged PPSSPP shortcut (classified via exe_path targeting launch-ppsspp.sh)
        let untagged_psp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "My Portable Emulator".into(),
                exe: wrapper_path.to_string_lossy().into_owned(),
                start_dir: emu_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some("--fullscreen".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![],
            },
        )
        .unwrap();

        // 4. Native Linux shortcut whose executable is missing on disk
        let missing_native = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Missing Native App".into(),
                exe: emu_dir.join("missing-bin.sh").to_string_lossy().into_owned(),
                start_dir: emu_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["NativeLinux".into()],
            },
        )
        .unwrap();

        // 5. Flatpak PPSSPP shortcut (/usr/bin/flatpak-like stub + org.ppsspp.PPSSPP in launch_options)
        let flatpak_stub = root.join("bin/flatpak");
        std::fs::create_dir_all(flatpak_stub.parent().unwrap()).unwrap();
        std::fs::write(&flatpak_stub, "#!/bin/sh\n").unwrap();
        let flatpak_psp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "PPSSPP Flatpak".into(),
                exe: flatpak_stub.to_string_lossy().into_owned(),
                start_dir: flatpak_stub.parent().unwrap().to_string_lossy().into_owned(),
                icon: None,
                launch_options: Some("run org.ppsspp.PPSSPP --fullscreen".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![],
            },
        )
        .unwrap();

        // 6. Windows .exe emulators tagged "Emulator"/"PSP" MUST remain non-native (Proton-managed!)
        let win_dir = home.join("Games/WinEmus");
        std::fs::create_dir_all(&win_dir).unwrap();
        let win_ppsspp_exe = win_dir.join("PPSSPPWindows64.exe");
        let win_cemu_exe = win_dir.join("Cemu.exe");
        std::fs::write(&win_ppsspp_exe, b"MZ").unwrap();
        std::fs::write(&win_cemu_exe, b"MZ").unwrap();
        let win_ppsspp = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "PPSSPP Windows".into(),
                exe: win_ppsspp_exe.to_string_lossy().into_owned(),
                start_dir: win_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["Emulator".into(), "PSP".into()],
            },
        )
        .unwrap();
        upsert_compat_tool_mapping_file(&config_vdf, win_ppsspp.appid_u32, "proton_experimental")
            .unwrap();
        let win_cemu = upsert_shortcut_file(
            &shortcuts_vdf,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "Cemu".into(),
                exe: win_cemu_exe.to_string_lossy().into_owned(),
                start_dir: win_dir.to_string_lossy().into_owned(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["Emulator".into()],
            },
        )
        .unwrap();

        // Inspect with ZERO Proton installed, ZERO Sniper runtime, ZERO removable mounts
        let ov = inspect_game_hub_with_roots_for_account(
            &home,
            &[],
            &[steam.clone()],
            false,
            None,
            &flatpak_sys,
            Some("777777"),
        );
        assert!(!ov.sniper_runtime_installed);

        let sc_healthy = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == healthy_psp.appid_u32)
            .expect("healthy psp shortcut");
        assert!(sc_healthy.is_native_linux);
        assert!(!sc_healthy.is_cloud_shortcut);
        assert_eq!(sc_healthy.recipe_id.as_deref(), Some("psp-ppsspp"));
        assert!(sc_healthy.exe_exists);
        assert!(sc_healthy.proton_tool.is_none());
        assert!(!sc_healthy.needs_auto_repair);
        assert!(sc_healthy.launch_issues.is_empty());

        let sc_stale = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == stale_psp.appid_u32)
            .expect("stale psp shortcut");
        assert!(sc_stale.is_native_linux);
        assert_eq!(sc_stale.recipe_id.as_deref(), Some("psp-ppsspp"));
        assert!(sc_stale.exe_exists);
        assert_eq!(sc_stale.proton_tool.as_deref(), Some("proton_experimental"));
        assert!(sc_stale.needs_auto_repair);
        assert_eq!(sc_stale.launch_issues.len(), 1);
        assert!(sc_stale.launch_issues[0].contains("Proton"));

        let sc_untagged = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == untagged_psp.appid_u32)
            .expect("untagged psp shortcut");
        assert!(sc_untagged.is_native_linux);
        assert_eq!(sc_untagged.recipe_id.as_deref(), Some("psp-ppsspp"));
        assert!(!sc_untagged.needs_auto_repair);
        assert!(sc_untagged.launch_issues.is_empty());

        let sc_missing = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == missing_native.appid_u32)
            .expect("missing native shortcut");
        assert!(sc_missing.is_native_linux);
        assert!(!sc_missing.exe_exists);
        assert!(!sc_missing.needs_auto_repair);
        assert_eq!(sc_missing.launch_issues.len(), 1);
        assert!(sc_missing.launch_issues[0].contains("原生 Linux"));

        let sc_flatpak_psp = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == flatpak_psp.appid_u32)
            .expect("flatpak psp shortcut");
        assert!(sc_flatpak_psp.is_native_linux);
        assert_eq!(sc_flatpak_psp.recipe_id.as_deref(), Some("psp-ppsspp"));
        assert!(sc_flatpak_psp.exe_exists);
        assert!(sc_flatpak_psp.proton_tool.is_none());
        assert!(!sc_flatpak_psp.needs_auto_repair);
        assert!(sc_flatpak_psp.launch_issues.is_empty());

        let sc_win_ppsspp = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == win_ppsspp.appid_u32)
            .expect("windows ppsspp shortcut");
        assert!(!sc_win_ppsspp.is_native_linux);
        assert_ne!(sc_win_ppsspp.recipe_id.as_deref(), Some("psp-ppsspp"));
        assert!(!sc_win_ppsspp
            .launch_issues
            .iter()
            .any(|msg| msg.contains("原生 Linux")));

        let sc_win_cemu = ov
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == win_cemu.appid_u32)
            .expect("windows cemu shortcut");
        assert!(!sc_win_cemu.is_native_linux);
        assert_ne!(sc_win_cemu.recipe_id.as_deref(), Some("psp-ppsspp"));

        // Auto-repair on stale-Proton native Linux shortcut removes CompatToolMapping instead of binding Proton!
        let repaired = repair_managed_game_shortcut_with_roots(
            &home,
            &[],
            &[steam.clone()],
            stale_psp.appid_u32,
            Some("proton_experimental"),
            false,
            Some("777777"),
            false,
            false,
        )
        .expect("repair native linux shortcut");
        assert_eq!(repaired.proton_tool, "");
        assert_eq!(repaired.launch_options, stale_launch_opts);
        assert!(!repaired.prefix_reset);
        assert!(repaired.fixed_items.iter().any(|m| m.contains("Proton")));
        assert!(!read_compat_tool_mapping_file(&config_vdf).contains_key(&stale_psp.appid_u32));

        // Re-inspect confirms repaired shortcut is now 100% healthy
        let ov_after = inspect_game_hub_with_roots_for_account(
            &home,
            &[],
            &[steam.clone()],
            false,
            None,
            &flatpak_sys,
            Some("777777"),
        );
        let sc_after = ov_after
            .managed_shortcuts
            .iter()
            .find(|s| s.appid_u32 == stale_psp.appid_u32)
            .expect("repaired psp shortcut");
        assert!(sc_after.is_native_linux);
        assert!(sc_after.proton_tool.is_none());
        assert!(!sc_after.needs_auto_repair);
        assert!(sc_after.launch_issues.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hoyoplay_updater_plan_fixes_cross_prefix_stale_version_and_missing_hyp() {
        let root = std::env::temp_dir().join(format!("lindeck-hoyo-plan-{}", uuid::Uuid::new_v4().simple()));
        let prefix_a = root.join("steamapps/compatdata/111111");
        let prefix_b = root.join("steamapps/compatdata/222222");

        // Case 1: Cross-prefix trap (launcher lives in prefix_a, shortcut uses prefix_b)
        let launcher_dir_a = prefix_a.join("pfx/drive_c/Program Files/miHoYo Launcher");
        std::fs::create_dir_all(launcher_dir_a.join("1.20.1.392")).unwrap();
        let launcher_a = launcher_dir_a.join("launcher.exe");
        std::fs::write(&launcher_a, b"MZ").unwrap();
        std::fs::write(launcher_dir_a.join("1.20.1.392/HYP.exe"), b"MZ").unwrap();
        std::fs::create_dir_all(prefix_b.join("pfx/drive_c")).unwrap();

        let plan1 = resolve_hoyoplay_updater_launch_plan(&launcher_a, &prefix_b);
        assert!(plan1.missing_hyp_error.is_none());
        assert!(plan1.switched_to_owning_prefix);
        assert_eq!(plan1.effective_compat_dir, prefix_a);

        // Case 2: Stale config.ini points to deleted 1.20.1.392 while 1.21.0.500/HYP.exe exists -> direct HYP.exe!
        std::fs::remove_dir_all(launcher_dir_a.join("1.20.1.392")).unwrap();
        std::fs::create_dir_all(launcher_dir_a.join("1.21.0.500")).unwrap();
        let newer_hyp = launcher_dir_a.join("1.21.0.500/HYP.exe");
        std::fs::write(&newer_hyp, b"MZ").unwrap();
        std::fs::write(launcher_dir_a.join("config.ini"), "version=1.20.1.392\n").unwrap();

        let plan2 = resolve_hoyoplay_updater_launch_plan(&launcher_a, &prefix_a);
        assert!(plan2.missing_hyp_error.is_none());
        assert!(plan2.resolved_direct_hyp_exe);
        assert_eq!(plan2.effective_exe, newer_hyp);
        assert_eq!(plan2.effective_cwd, launcher_dir_a.join("1.21.0.500"));

        // Case 3: Wine user.reg points to stale 1.20.1.392\HYP.EXE even without config.ini -> direct HYP.exe!
        std::fs::remove_file(launcher_dir_a.join("config.ini")).unwrap();
        std::fs::write(
            prefix_a.join("pfx/user.reg"),
            "\"InstallPath\"=\"C:\\\\Program Files\\\\miHoYo Launcher\\\\1.20.1.392\\\\HYP.EXE\"\n",
        )
        .unwrap();
        let plan3 = resolve_hoyoplay_updater_launch_plan(&launcher_a, &prefix_a);
        assert!(plan3.resolved_direct_hyp_exe);
        assert_eq!(plan3.effective_exe, newer_hyp);

        // Case 4: External launcher.exe outside drive_c -> direct HYP.exe
        let ext_dir = root.join("Games/miHoYo Launcher");
        std::fs::create_dir_all(ext_dir.join("1.20.1.392")).unwrap();
        let ext_launcher = ext_dir.join("launcher.exe");
        let ext_hyp = ext_dir.join("1.20.1.392/HYP.exe");
        std::fs::write(&ext_launcher, b"MZ").unwrap();
        std::fs::write(&ext_hyp, b"MZ").unwrap();
        let plan4 = resolve_hoyoplay_updater_launch_plan(&ext_launcher, &prefix_b);
        assert!(plan4.resolved_direct_hyp_exe);
        assert_eq!(plan4.effective_exe, ext_hyp);

        // Case 5: Missing HYP.exe -> fails fast with actionable Chinese diagnosis
        std::fs::remove_dir_all(ext_dir.join("1.20.1.392")).unwrap();
        let plan5 = resolve_hoyoplay_updater_launch_plan(&ext_launcher, &prefix_b);
        assert!(plan5.missing_hyp_error.is_some());
        assert!(plan5.missing_hyp_error.unwrap().contains("HYP.exe"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
