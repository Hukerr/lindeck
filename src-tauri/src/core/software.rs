//! Software Hub ("软件专区") & Bilibili Dual-Mode Engine.
//!
//! Architecture & Compliance:
//! - Strictly official upstream installers and browser WebApps only (starting with Bilibili
//!   Windows PC official client via Steam Proton + isolated Edge/Chromium Flatpak WebApp).
//! - ZERO redistribution of third-party binaries, proprietary codecs, or trademarked icons.
//! - ZERO UI runtime framework imports; ALL external commands run via
//!   `crate::core::host_cmd::host_command`; ALL serde structs carry `#[serde(default)]`.
//! - Strict HTTPS-443 hop-by-hop host allowlisting, Windows PE (`MZ` + `PE\0\0`) validation,
//!   non-symlink-following deletion, and complete isolation between Windows & WebApp modes.

mod version;

use crate::core::db::Database;
use crate::core::desktop_shortcut::quote_desktop_exec_path;
use crate::core::env::{resolve_data_dir, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::steam::{dir_size_no_symlinks, discover_steam_libraries, parse_appmanifest_acf};
#[cfg(target_os = "linux")]
use crate::core::steam_vdf::reap_child_process;
use crate::core::steam_vdf::{
    atomic_write_with_backup, detect_sniper_runtime, discover_proton_tools,
    find_primary_steam_root, is_dwproton_tool_id, ProtonToolOption,
};
#[cfg(target_os = "linux")]
use crate::core::updater::parse_http_redirect_header;
use crate::core::updater::{concise_curl_stderr, split_curl_body_and_http_code};
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

// ==================== Constants ====================

pub const SOFTWARE_STATE_KV_KEY: &str = "software_state_v1";

pub const BILIBILI_APP_ID: &str = "bilibili";
pub const BILIBILI_VERSION_API_URL: &str = "https://api.bilibili.com/x/web-frontend/getappversion?target=pc_electron&cdn_url=https%3A%2F%2Fdl.hdslb.com%2Fmobile%2Ffixed%2Fbili_win%2Fbili_win-install.exe";
pub const BILIBILI_FALLBACK_INSTALLER_URL: &str =
    "https://dl.hdslb.com/mobile/fixed/bili_win/bili_win-install.exe";
pub const BILIBILI_INSTALLER_FILENAME: &str = "bili_win-install.exe";
pub const BILIBILI_WEB_TARGET_URL: &str = "https://www.bilibili.com/";
pub const BILIBILI_WIN_WM_CLASS: &str = "io.github.hukerr.lindeck.BilibiliWin";
pub const BILIBILI_WEB_WM_CLASS: &str = "io.github.hukerr.lindeck.BilibiliWeb";
pub const BILIBILI_WEBAPP_PROFILE_LEAF: &str = "lindeck-bilibili";

/// Plausible bounds for Bilibili official Windows installer (5 MiB ..= 500 MiB).
pub const MIN_BILIBILI_INSTALLER_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_BILIBILI_INSTALLER_BYTES: u64 = 524_288_000;

/// Maximum `.lnk` shortcut read size for bounded scanning (256 KiB).
const MAX_LNK_READ_BYTES: usize = 256 * 1024;

/// Maximum recursion depth for standard directory `.exe` discovery.
const MAX_EXE_SCAN_DEPTH: usize = 4;

/// Steam Linux Runtime AppIDs referenced by Proton `toolmanifest.vdf`.
pub const SLR_SCOUT_APPID: u64 = 1_070_560;
pub const SLR_SOLDIER_APPID: u64 = 1_391_110;
pub const SLR_SNIPER_APPID: u64 = 1_628_350;

/// Relative cache directories safely purgeable inside an isolated Chromium/Edge profile
/// without touching Cookies, Login Data, Preferences, or Local State.
const WEBAPP_CACHE_SUBDIRS: &[&str] = &[
    "Default/Cache",
    "Default/Code Cache",
    "Default/GPUCache",
    "GrShaderCache",
    "ShaderCache",
    "GraphiteDawnCache",
];

/// Original geometric SVG icon for Windows desktop shortcuts (zero third-party trademarks).
const BILIBILI_WIN_ICON_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 128 128\">\n\
  <defs>\n\
    <linearGradient id=\"bg\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\">\n\
      <stop offset=\"0%\" stop-color=\"#2563EB\"/>\n\
      <stop offset=\"100%\" stop-color=\"#06B6D4\"/>\n\
    </linearGradient>\n\
  </defs>\n\
  <rect x=\"10\" y=\"18\" width=\"108\" height=\"80\" rx=\"18\" fill=\"url(#bg)\"/>\n\
  <rect x=\"22\" y=\"30\" width=\"84\" height=\"56\" rx=\"10\" fill=\"#0F172A\" fill-opacity=\"0.88\"/>\n\
  <polygon points=\"54,44 54,72 80,58\" fill=\"#F8FAFC\"/>\n\
  <rect x=\"42\" y=\"104\" width=\"44\" height=\"8\" rx=\"4\" fill=\"#38BDF8\"/>\n\
</svg>\n";

/// Original geometric SVG icon for WebApp desktop shortcuts (zero third-party trademarks).
const BILIBILI_WEB_ICON_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 128 128\">\n\
  <defs>\n\
    <linearGradient id=\"wbg\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\">\n\
      <stop offset=\"0%\" stop-color=\"#0EA5E9\"/>\n\
      <stop offset=\"100%\" stop-color=\"#10B981\"/>\n\
    </linearGradient>\n\
  </defs>\n\
  <rect x=\"12\" y=\"16\" width=\"104\" height=\"96\" rx=\"18\" fill=\"url(#wbg)\"/>\n\
  <circle cx=\"30\" cy=\"32\" r=\"4\" fill=\"#E0F2FE\"/>\n\
  <circle cx=\"44\" cy=\"32\" r=\"4\" fill=\"#E0F2FE\"/>\n\
  <circle cx=\"58\" cy=\"32\" r=\"4\" fill=\"#E0F2FE\"/>\n\
  <rect x=\"22\" y=\"44\" width=\"84\" height=\"58\" rx=\"10\" fill=\"#0F172A\" fill-opacity=\"0.86\"/>\n\
  <polygon points=\"55,58 55,88 81,73\" fill=\"#F8FAFC\"/>\n\
</svg>\n";

// ==================== Public Enums & IPC Data Models ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SoftwareKind {
    #[default]
    WindowsExe,
    WindowsMsi,
    LinuxAppImage,
    LinuxFlatpak,
    WebApp,
    NativeExecutable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeKind {
    #[default]
    SteamProton,
    UmuProton,
    SystemWine,
    Flatpak,
    ChromiumApp,
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RenderMode {
    #[default]
    Auto,
    DisableVideoDecode,
    DisableGpu,
    WineD3d,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareStateStore {
    pub profiles: BTreeMap<String, SoftwareProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareBrowserOption {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub installed: bool,
    pub recommended: bool,
    pub exec_hint: String,
    pub profile_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareDownloadProgress {
    pub active: bool,
    pub app_id: String,
    pub stage: String,
    pub version: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareHostDiagnostics {
    pub session_type: String,
    pub fcitx5_running: bool,
    pub fcitx5_status: String,
    pub available_zh_locale: Option<String>,
    pub effective_utf8_locale: String,
    pub cjk_sans_font: Option<String>,
    pub cjk_serif_font: Option<String>,
    pub cjk_font_files: Vec<String>,
    pub steamos_immutable: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareStorageSummary {
    pub installer_cache_bytes: u64,
    pub windows_prefix_bytes: u64,
    pub windows_logs_bytes: u64,
    pub windows_backups_bytes: u64,
    pub webapp_profile_bytes: u64,
    pub webapp_cache_bytes: u64,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowsDisplaySettings {
    pub hide_title_bar: bool,
    pub fit_work_area: bool,
    /// None leaves Chromium's normal DPI detection intact, even on an external display.
    pub scale_percent: Option<u8>,
}

impl WindowsDisplaySettings {
    fn scale_flag(self) -> CoreResult<Option<&'static str>> {
        match self.scale_percent {
            None => Ok(None),
            Some(80) => Ok(Some("--force-device-scale-factor=0.8")),
            Some(90) => Ok(Some("--force-device-scale-factor=0.9")),
            Some(100) => Ok(Some("--force-device-scale-factor=1")),
            Some(_) => Err(CoreError::InvalidInput(
                "界面缩放仅支持跟随系统、80%、90% 或 100%".into(),
            )),
        }
    }

    // Run once per desktop launch. The EWMH window manager knows the current
    // monitor's work area (including panels), even after a dock/monitor change.
    fn append_window_setup(self, script: &mut String) {
        if !self.hide_title_bar && !self.fit_work_area {
            return;
        }
        script.push_str(
            r#"if [[ -n "${DISPLAY:-}" && "${XDG_CURRENT_DESKTOP:-}" != *gamescope* ]] && command -v python3 >/dev/null; then
    export LINDECK_BILI_LAUNCH="$$-$RANDOM-$RANDOM"
"#,
        );
        script.push_str(&format!(
            "    python3 -I -S - {} {} >/dev/null 2>&1 <<'LINDECK_BILI_WINDOW' &\n",
            u8::from(self.hide_title_bar),
            u8::from(self.fit_work_area)
        ));
        script.push_str(
            include_str!("software/window.py")
                .replace("\r\n", "\n")
                .trim_end(),
        );
        script.push_str("\nLINDECK_BILI_WINDOW\nfi\n");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SoftwareProfile {
    pub app_id: String,
    pub default_mode: String,
    pub proton_tool_id: Option<String>,
    pub windows_display: WindowsDisplaySettings,
    pub render_mode: RenderMode,
    pub enable_in_process_gpu: bool,
    pub enable_proton_log: bool,
    pub enable_fcitx_xim: bool,
    pub preferred_browser_id: Option<String>,
    pub webapp_experimental_vaapi: bool,
    pub detected_exe_path: Option<String>,
    pub installer_version: Option<String>,
    pub installer_sha256: Option<String>,
    pub installer_path: Option<String>,
    pub last_launch_status: Option<String>,
    pub last_launch_at: Option<String>,
    pub playback_verified: bool,
}

impl Default for SoftwareProfile {
    fn default() -> Self {
        Self {
            app_id: String::new(),
            default_mode: "windows".into(),
            proton_tool_id: None,
            windows_display: WindowsDisplaySettings::default(),
            render_mode: RenderMode::Auto,
            enable_in_process_gpu: false,
            enable_proton_log: false,
            enable_fcitx_xim: true,
            preferred_browser_id: None,
            webapp_experimental_vaapi: false,
            detected_exe_path: None,
            installer_version: None,
            installer_sha256: None,
            installer_path: None,
            last_launch_status: None,
            last_launch_at: None,
            playback_verified: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareWindowsCandidate {
    pub path: String,
    pub file_name: String,
    pub source: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareShortcutInfo {
    pub desktop_path: String,
    pub menu_path: String,
    pub desktop_exists: bool,
    pub menu_exists: bool,
    pub wm_class: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareWindowsModeState {
    pub installer_downloaded: bool,
    pub installer_path: String,
    pub installer_version: Option<String>,
    pub installer_sha256: Option<String>,
    pub installer_size_bytes: u64,
    pub prefix_exists: bool,
    pub prefix_initialized: bool,
    pub prefix_dir: String,
    pub fonts_configured: bool,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub exe_path: Option<String>,
    pub candidates: Vec<SoftwareWindowsCandidate>,
    pub selected_proton_id: Option<String>,
    pub selected_proton_name: Option<String>,
    pub matched_runtime_name: Option<String>,
    pub matched_runtime_installed: bool,
    pub wrapper_path: String,
    pub wrapper_exists: bool,
    pub shortcut: SoftwareShortcutInfo,
    pub logs_dir: String,
    pub latest_log_path: Option<String>,
    pub running_now: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareWebAppModeState {
    pub available: bool,
    pub selected_browser_id: Option<String>,
    pub selected_browser_label: Option<String>,
    pub browser_kind: String,
    pub profile_dir: String,
    pub profile_exists: bool,
    pub target_url: String,
    pub diagnostics_url: String,
    pub shortcut: SoftwareShortcutInfo,
    pub running_now: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareAppOverview {
    pub id: String,
    pub name: String,
    pub english_name: String,
    pub category: String,
    pub official_homepage: String,
    pub summary: String,
    pub official_source_label: String,
    pub roadmap_only: bool,
    pub planned_modes: Vec<String>,
    pub profile: SoftwareProfile,
    pub windows: SoftwareWindowsModeState,
    pub webapp: SoftwareWebAppModeState,
    pub storage: SoftwareStorageSummary,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareHubOverview {
    pub apps: Vec<SoftwareAppOverview>,
    pub proton_tools: Vec<ProtonToolOption>,
    pub browsers: Vec<SoftwareBrowserOption>,
    pub diagnostics: SoftwareHostDiagnostics,
    pub software_root_dir: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareDownloadResult {
    pub app_id: String,
    pub version: Option<String>,
    pub url: String,
    pub file_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub reused_cached: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareProfileUpdateReq {
    pub app_id: String,
    pub default_mode: Option<String>,
    pub proton_tool_id: Option<String>,
    pub windows_display: Option<WindowsDisplaySettings>,
    pub render_mode: Option<RenderMode>,
    pub enable_in_process_gpu: Option<bool>,
    pub enable_proton_log: Option<bool>,
    pub enable_fcitx_xim: Option<bool>,
    pub preferred_browser_id: Option<String>,
    pub webapp_experimental_vaapi: Option<bool>,
    pub detected_exe_path: Option<String>,
    pub playback_verified: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareLaunchResult {
    pub app_id: String,
    pub mode: String,
    pub command_summary: String,
    pub fallback_suggested: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SoftwareActionResult {
    pub app_id: String,
    pub freed_bytes: u64,
    pub affected_path: String,
    pub message: String,
}

// ==================== Config-Driven Software Catalog ====================

#[derive(Debug, Clone, Copy)]
struct SoftwareCatalogSpec {
    id: &'static str,
    name: &'static str,
    english_name: &'static str,
    category: &'static str,
    official_homepage: &'static str,
    summary: &'static str,
    official_source_label: &'static str,
    roadmap_only: bool,
    planned_modes: &'static [&'static str],
    primary_kind: SoftwareKind,
    primary_runtime: RuntimeKind,
}

const SOFTWARE_CATALOG: &[SoftwareCatalogSpec] = &[
    SoftwareCatalogSpec {
        id: BILIBILI_APP_ID,
        name: "哔哩哔哩",
        english_name: "Bilibili",
        category: "影音娱乐",
        official_homepage: "https://app.bilibili.com/",
        summary: "官方 Windows PC 客户端（独立 Steam Proton 前缀 + 中文字体映射 + 渲染降级开关）与 Edge / Chromium 独立窗口 WebApp 双模式并行，支持一键切换、硬解诊断、缓存清理与独立卸载。",
        official_source_label: "Bilibili 官方 CDN (dl.hdslb.com)",
        roadmap_only: false,
        planned_modes: &["windows", "webapp"],
        primary_kind: SoftwareKind::WindowsExe,
        primary_runtime: RuntimeKind::SteamProton,
    },
    SoftwareCatalogSpec {
        id: "qq",
        name: "QQ Linux 官方版",
        english_name: "QQ",
        category: "即时通讯",
        official_homepage: "https://im.qq.com/linuxqq/index.shtml",
        summary: "路线图规划：接入腾讯官方 Linux 原生 AppImage / Flatpak 版本，支持中文输入法环境与独立数据目录。",
        official_source_label: "腾讯 QQ Linux 官方发布页",
        roadmap_only: true,
        planned_modes: &["linux_appimage", "linux_flatpak"],
        primary_kind: SoftwareKind::LinuxAppImage,
        primary_runtime: RuntimeKind::Native,
    },
    SoftwareCatalogSpec {
        id: "wechat",
        name: "微信 Linux 官方版",
        english_name: "WeChat",
        category: "即时通讯",
        official_homepage: "https://linux.weixin.qq.com/",
        summary: "路线图规划：接入微信官方 Linux 原生客户端，支持桌面快捷方式、中文输入法与数据备份。",
        official_source_label: "微信官方 Linux 发布页",
        roadmap_only: true,
        planned_modes: &["linux_appimage", "linux_flatpak"],
        primary_kind: SoftwareKind::LinuxAppImage,
        primary_runtime: RuntimeKind::Native,
    },
    SoftwareCatalogSpec {
        id: "netease-music",
        name: "网易云音乐",
        english_name: "NetEase Cloud Music",
        category: "影音娱乐",
        official_homepage: "https://music.163.com/#/download",
        summary: "路线图规划：支持官方桌面端或独立 WebApp 应用窗口模式，方便桌面及掌机影音体验。",
        official_source_label: "网易云音乐官方下载页",
        roadmap_only: true,
        planned_modes: &["webapp", "windows"],
        primary_kind: SoftwareKind::WebApp,
        primary_runtime: RuntimeKind::ChromiumApp,
    },
    SoftwareCatalogSpec {
        id: "wps",
        name: "WPS Office",
        english_name: "WPS Office",
        category: "办公效率",
        official_homepage: "https://linux.wps.cn/",
        summary: "路线图规划：接入官方 Linux 原生 / Flatpak 办公套件，联动系统 CJK 字体与文档目录。",
        official_source_label: "WPS Office 官方 Linux 页",
        roadmap_only: true,
        planned_modes: &["linux_flatpak", "native"],
        primary_kind: SoftwareKind::LinuxFlatpak,
        primary_runtime: RuntimeKind::Flatpak,
    },
];

fn lookup_catalog_spec(app_id: &str) -> CoreResult<&'static SoftwareCatalogSpec> {
    let trimmed = app_id.trim();
    SOFTWARE_CATALOG
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(trimmed))
        .ok_or_else(|| CoreError::NotFound(format!("未在软件专区目录中找到应用 '{}'", trimmed)))
}

fn ensure_active_catalog_spec(app_id: &str) -> CoreResult<&'static SoftwareCatalogSpec> {
    let spec = lookup_catalog_spec(app_id)?;
    let _ = (spec.primary_kind, spec.primary_runtime);
    if spec.roadmap_only {
        return Err(CoreError::InvalidInput(format!(
            "「{}」目前仅在软件专区路线图展示，暂未开放下载与管理操作",
            spec.name
        )));
    }
    Ok(spec)
}

pub fn default_profile_for_app(app_id: &str) -> SoftwareProfile {
    SoftwareProfile {
        app_id: app_id.to_string(),
        ..Default::default()
    }
}

// ==================== Live Download Progress State ====================

static SOFTWARE_DOWNLOAD_PROGRESS: OnceLock<Mutex<SoftwareDownloadProgress>> = OnceLock::new();

fn download_progress_lock() -> &'static Mutex<SoftwareDownloadProgress> {
    SOFTWARE_DOWNLOAD_PROGRESS.get_or_init(|| {
        Mutex::new(SoftwareDownloadProgress {
            stage: "idle".into(),
            ..Default::default()
        })
    })
}

/// Read current in-flight software installer download progress.
pub fn get_software_download_progress() -> SoftwareDownloadProgress {
    download_progress_lock().lock().clone()
}

#[cfg(target_os = "linux")]
struct DownloadProgressActiveGuard {
    finished: bool,
}

#[cfg(target_os = "linux")]
impl DownloadProgressActiveGuard {
    fn new() -> Self {
        Self { finished: false }
    }

    fn mark_finished(&mut self) {
        self.finished = true;
    }
}

#[cfg(target_os = "linux")]
impl Drop for DownloadProgressActiveGuard {
    fn drop(&mut self) {
        if !self.finished {
            let mut p = download_progress_lock().lock();
            p.active = false;
            if p.stage != "done" && p.stage != "error" {
                p.stage = "error".into();
                if p.message.is_empty() {
                    p.message = "官方安装包下载任务意外中断".into();
                }
            }
        }
    }
}

/// Prevent two tasks in this process from mutating the same managed directory. The
/// progress mutex is for snapshots only and must remain readable throughout a transfer.
struct SoftwareOperation(PathBuf);

impl SoftwareOperation {
    fn active() -> &'static Mutex<HashSet<PathBuf>> {
        static ACTIVE: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
        ACTIVE.get_or_init(Mutex::default)
    }

    fn begin(path: PathBuf) -> CoreResult<Self> {
        if !Self::active().lock().insert(path.clone()) {
            return Err(CoreError::InvalidInput(
                "该目录正在下载、启动或维护中，请等待当前操作完成".into(),
            ));
        }
        Ok(Self(path))
    }
}

impl Drop for SoftwareOperation {
    fn drop(&mut self) {
        Self::active().lock().remove(&self.0);
    }
}

// ==================== Managed Paths & Filesystem Primitives ====================

pub fn software_root_dir_with_data(data_dir: &Path) -> PathBuf {
    data_dir.join("software")
}

pub fn software_app_dir_with_data(data_dir: &Path, app_id: &str) -> PathBuf {
    software_root_dir_with_data(data_dir).join(app_id)
}

fn software_downloads_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("downloads")
}

fn software_prefix_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("prefix")
}

fn software_logs_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("logs")
}

fn software_backups_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("backups")
}

fn software_wrapper_path(app_dir: &Path) -> PathBuf {
    app_dir.join("launch-windows.sh")
}

fn resolve_xdg_data_base(home_dir: &Path, xdg_data_home: Option<&Path>) -> PathBuf {
    if let Some(xdg) = xdg_data_home {
        if !xdg.as_os_str().is_empty() {
            return xdg.to_path_buf();
        }
    }
    home_dir.join(".local").join("share")
}

fn read_xdg_data_home_env() -> Option<PathBuf> {
    std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn read_xdg_config_home_env() -> Option<PathBuf> {
    std::env::var("XDG_CONFIG_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// Parse `XDG_DESKTOP_DIR=...` from `~/.config/user-dirs.dirs` (supporting localized Chinese `桌面`!).
/// Strictly rejects absolute paths outside `home_dir` or containing `..` parent traversal.
pub fn parse_xdg_desktop_dir_from_user_dirs(content: &str, home_dir: &Path) -> Option<PathBuf> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix("XDG_DESKTOP_DIR=") else {
            continue;
        };
        let mut val = rest.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        let val = val.trim();
        if val.is_empty() || val.chars().any(|c| c.is_control()) {
            continue;
        }

        let resolved = if val == "$HOME" || val == "${HOME}" {
            home_dir.to_path_buf()
        } else if let Some(rel) = val
            .strip_prefix("$HOME/")
            .or_else(|| val.strip_prefix("${HOME}/"))
        {
            let rel_path = Path::new(rel);
            if rel_path.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            }) {
                continue;
            }
            home_dir.join(rel_path)
        } else if val.starts_with('/') {
            let p = PathBuf::from(val);
            if p.components().any(|c| matches!(c, Component::ParentDir)) || !p.starts_with(home_dir)
            {
                continue;
            }
            p
        } else {
            continue;
        };

        return Some(resolved);
    }
    None
}

fn ensure_no_symlink_components_under(root: &Path, target: &Path) -> CoreResult<()> {
    let rel = target.strip_prefix(root).map_err(|_| {
        CoreError::SecurityViolation(format!(
            "安全策略拦截：路径 '{}' 不在受管根目录 '{}' 之内",
            target.display(),
            root.display()
        ))
    })?;
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                if let Ok(meta) = std::fs::symlink_metadata(&cur) {
                    if meta.file_type().is_symlink() {
                        return Err(CoreError::SecurityViolation(format!(
                            "安全策略拦截：检测到符号链接目录组件 '{}'",
                            cur.display()
                        )));
                    }
                }
            }
            Component::CurDir => {}
            _ => {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略拦截：路径 '{}' 包含非法相对或根组件",
                    target.display()
                )));
            }
        }
    }
    Ok(())
}

/// Verify that `target` (if it exists) is a real non-symlink directory strictly inside `boundary_root`
/// with no intermediate symlink escapes. Returns `Ok(true)` if `target` exists and is valid,
/// `Ok(false)` if `target` does not exist yet, or `Err(SecurityViolation)` if symlinked/escaped.
fn ensure_contained_non_symlink_dir(target: &Path, boundary_root: &Path) -> CoreResult<bool> {
    ensure_not_symlink(boundary_root)?;
    let meta = match std::fs::symlink_metadata(target) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：拒绝进入符号链接目录 '{}'",
            target.display()
        )));
    }
    if !meta.is_dir() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：预期目录路径 '{}' 不是普通目录",
            target.display()
        )));
    }
    if target.strip_prefix(boundary_root).is_ok() {
        ensure_no_symlink_components_under(boundary_root, target)?;
    }
    let canon_root = std::fs::canonicalize(boundary_root).map_err(|_| {
        CoreError::SecurityViolation(format!("无法解析受管边界目录：{}", boundary_root.display()))
    })?;
    let canon_target = std::fs::canonicalize(target)?;
    if !canon_target.starts_with(&canon_root) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：目录 '{}' 解析后越界于 '{}'",
            canon_target.display(),
            canon_root.display()
        )));
    }
    Ok(true)
}

fn is_safe_desktop_candidate(cand: &Path, home_dir: &Path) -> bool {
    if !cand.starts_with(home_dir) {
        return false;
    }
    if ensure_no_symlink_components_under(home_dir, cand).is_err() {
        return false;
    }
    match std::fs::symlink_metadata(cand) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return false;
            }
            match (std::fs::canonicalize(home_dir), std::fs::canonicalize(cand)) {
                (Ok(canon_home), Ok(canon_cand)) => canon_cand.starts_with(&canon_home),
                _ => false,
            }
        }
        Err(_) => false,
    }
}

/// Resolve the user's real Desktop directory dynamically via `user-dirs.dirs`,
/// supporting both `Desktop` and Chinese `桌面` without hardcoding `/home/deck`,
/// while strictly guarding against symlinks and out-of-home escapes.
pub fn resolve_xdg_desktop_dir(home_dir: &Path, xdg_config_home: Option<&Path>) -> PathBuf {
    let config_base = xdg_config_home
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home_dir.join(".config"));
    let config_base_safe = std::fs::symlink_metadata(&config_base)
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false)
        && (config_base.strip_prefix(home_dir).is_err()
            || ensure_no_symlink_components_under(home_dir, &config_base).is_ok());

    if config_base_safe {
        let user_dirs_path = config_base.join("user-dirs.dirs");
        let user_dirs_regular = std::fs::symlink_metadata(&user_dirs_path)
            .map(|m| !m.file_type().is_symlink() && m.is_file())
            .unwrap_or(false);
        if user_dirs_regular {
            if let Ok(content) = std::fs::read_to_string(&user_dirs_path) {
                if let Some(parsed) = parse_xdg_desktop_dir_from_user_dirs(&content, home_dir) {
                    if is_safe_desktop_candidate(&parsed, home_dir) {
                        return parsed;
                    }
                }
            }
        }
    }

    let zh_desktop = home_dir.join("桌面");
    let en_desktop = home_dir.join("Desktop");
    let zh_ok = std::fs::symlink_metadata(&zh_desktop)
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false)
        && is_safe_desktop_candidate(&zh_desktop, home_dir);
    let en_ok = std::fs::symlink_metadata(&en_desktop)
        .map(|m| !m.file_type().is_symlink() && m.is_dir())
        .unwrap_or(false)
        && is_safe_desktop_candidate(&en_desktop, home_dir);

    if zh_ok && !en_ok {
        zh_desktop
    } else {
        en_desktop
    }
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

fn atomic_write_file_no_backup(target: &Path, bytes: &[u8], unix_mode: u32) -> CoreResult<()> {
    ensure_not_symlink(target)?;
    let parent = target.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的目标文件路径：{}", target.display()))
    })?;
    std::fs::create_dir_all(parent)?;

    let leaf = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("software.tmp");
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
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(unix_mode))?;
        }
        #[cfg(not(unix))]
        let _ = unix_mode;

        std::fs::rename(&tmp_path, target)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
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

/// Iteratively remove `target` (file, symlink, or directory tree) strictly within `allowed_root`
/// WITHOUT EVER following symlinks (crucial for Wine `dosdevices/z:` and font symlinks!).
/// Returns total freed bytes of regular files deleted.
pub fn remove_path_no_follow_symlinks(target: &Path, allowed_root: &Path) -> CoreResult<u64> {
    let meta = match std::fs::symlink_metadata(target) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };

    let canon_root = std::fs::canonicalize(allowed_root).map_err(|_| {
        CoreError::SecurityViolation(format!(
            "安全清理根目录不存在或无法解析：{}",
            allowed_root.display()
        ))
    })?;

    let leaf = target.file_name().ok_or_else(|| {
        CoreError::SecurityViolation(format!("拒绝删除无文件名的路径：{}", target.display()))
    })?;
    if leaf == "." || leaf == ".." {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝删除非法相对路径：{}",
            target.display()
        )));
    }

    let parent = target.parent().ok_or_else(|| {
        CoreError::SecurityViolation(format!("拒绝删除根路径：{}", target.display()))
    })?;
    let canon_parent = std::fs::canonicalize(parent).map_err(|_| {
        CoreError::SecurityViolation(format!(
            "无法解析目标父目录以校验边界：{}",
            target.display()
        ))
    })?;
    if !canon_parent.starts_with(&canon_root) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：目标 '{}' 不在受管目录 '{}' 之内",
            target.display(),
            canon_root.display()
        )));
    }

    if !meta.file_type().is_symlink() {
        let canon_target = std::fs::canonicalize(target)?;
        if canon_target == canon_root || !canon_target.starts_with(&canon_root) {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略拦截：拒绝删除根目录或越界路径 '{}'",
                canon_target.display()
            )));
        }
    }

    if meta.file_type().is_symlink() {
        std::fs::remove_file(target)?;
        return Ok(0);
    }
    if meta.is_file() {
        let len = meta.len();
        std::fs::remove_file(target)?;
        return Ok(len);
    }
    if !meta.is_dir() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝删除非常规文件系统节点：{}",
            target.display()
        )));
    }

    let mut freed_bytes: u64 = 0;
    let mut stack: Vec<(PathBuf, bool)> = vec![(target.to_path_buf(), false)];
    while let Some((dir, visited)) = stack.pop() {
        if visited {
            std::fs::remove_dir(&dir)?;
            continue;
        }
        stack.push((dir.clone(), true));
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let p = entry.path();
            let m = std::fs::symlink_metadata(&p)?;
            if m.file_type().is_symlink() {
                // Remove symlink node ONLY; never follow into target!
                std::fs::remove_file(&p)?;
            } else if m.is_file() {
                freed_bytes = freed_bytes.saturating_add(m.len());
                std::fs::remove_file(&p)?;
            } else if m.is_dir() {
                stack.push((p, false));
            } else {
                let _ = std::fs::remove_file(&p);
            }
        }
    }

    Ok(freed_bytes)
}

// ==================== SQLite State Persistence ====================

fn load_state_store(db: &Database) -> CoreResult<SoftwareStateStore> {
    db.get_kv::<SoftwareStateStore>(SOFTWARE_STATE_KV_KEY)
}

fn load_profile_for_app(db: &Database, app_id: &str) -> CoreResult<SoftwareProfile> {
    let store = load_state_store(db)?;
    Ok(store
        .profiles
        .get(app_id)
        .cloned()
        .map(|mut p| {
            if p.app_id.trim().is_empty() {
                p.app_id = app_id.to_string();
            }
            if !matches!(p.default_mode.as_str(), "windows" | "webapp") {
                p.default_mode = "windows".into();
            }
            p
        })
        .unwrap_or_else(|| default_profile_for_app(app_id)))
}

fn mutate_profile_for_app<F>(db: &Database, app_id: &str, f: F) -> CoreResult<SoftwareProfile>
where
    F: FnOnce(&mut SoftwareProfile) -> CoreResult<()>,
{
    db.update_kv(SOFTWARE_STATE_KV_KEY, |store: &mut SoftwareStateStore| {
        let entry = store
            .profiles
            .entry(app_id.to_string())
            .or_insert_with(|| default_profile_for_app(app_id));
        entry.app_id = app_id.to_string();
        f(entry)?;
        Ok(entry.clone())
    })
}

// ==================== HTTPS-443 Validation, Version API, PE & SHA-256 ====================

/// Validate strict HTTPS port 443 URL structure (no whitespace, control chars, `@` userinfo, or custom ports)
/// and return the normalized lowercase hostname.
pub fn parse_https_443_host(url: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "下载链接包含非法空白或控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "仅允许使用 HTTPS-443 链接：{}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(
            "下载链接包含非法主机名或内嵌凭证 (@)".into(),
        ));
    }

    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝非 443 端口的下载链接（端口 {}）",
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
            "下载链接主机名格式非法：{}",
            host
        )));
    }

    Ok(host)
}

/// Strict HTTPS-443 allowlist check for Bilibili's official desktop version API (`api.bilibili.com`).
pub fn validate_bilibili_version_api_url(url: &str) -> CoreResult<String> {
    let host = parse_https_443_host(url)?;
    if host != "api.bilibili.com" {
        return Err(CoreError::SecurityViolation(format!(
            "主机 '{}' 不在 Bilibili 版本接口白名单 (api.bilibili.com) 内",
            host
        )));
    }
    Ok(host)
}

/// Strict HTTPS-443 allowlist check for Bilibili's official installer CDN hosts
/// (`dl.hdslb.com`, `*.hdslb.com`, `*.bilivideo.com`, `*.bilivideo.cn`).
pub fn validate_bilibili_cdn_url(url: &str) -> CoreResult<String> {
    let host = parse_https_443_host(url)?;
    let allowed = host == "dl.hdslb.com"
        || host.ends_with(".hdslb.com")
        || host.ends_with(".bilivideo.com")
        || host.ends_with(".bilivideo.cn");
    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "域名 '{}' 不在 Bilibili 官方 CDN 白名单 (dl.hdslb.com / *.hdslb.com / *.bilivideo.com / *.bilivideo.cn) 内",
            host
        )));
    }
    Ok(host)
}

/// Safely resolve an absolute `https://` or origin-relative `/...` redirect `Location`.
pub fn resolve_https_redirect_url(current_url: &str, location: &str) -> CoreResult<String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err(CoreError::CommandFailed(
            "HTTP 重定向响应缺少 Location 头".into(),
        ));
    }
    if loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        let rest = current_url.trim().strip_prefix("https://").ok_or_else(|| {
            CoreError::SecurityViolation(format!("源下载链接必须使用 HTTPS：{}", current_url))
        })?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
            return Err(CoreError::SecurityViolation(
                "无法安全解析源主机名以拼接相对重定向路径".into(),
            ));
        }
        return Ok(format!("https://{}{}", authority, loc));
    }
    Err(CoreError::SecurityViolation(format!(
        "拒绝非 HTTPS 或非法重定向目标：{}",
        loc
    )))
}

fn extract_url_query_param(url: &str, key: &str) -> Option<String> {
    let (_, after_q) = url.split_once('?')?;
    let query = after_q.split('#').next().unwrap_or(after_q);
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k.eq_ignore_ascii_case(key) {
            let trimmed = v.trim();
            if !trimmed.is_empty()
                && trimmed.len() <= 64
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Parse Bilibili's official `getappversion` JSON payload and extract `(sole_cdn_url, version)`.
pub fn parse_bilibili_version_api_json(body: &str) -> CoreResult<(String, Option<String>)> {
    let val: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| CoreError::InvalidInput(format!("解析 Bilibili 版本接口 JSON 失败：{}", e)))?;

    if let Some(code) = val.get("code").and_then(|v| v.as_i64()) {
        if code != 0 {
            let msg = val
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("未知接口错误");
            return Err(CoreError::CommandFailed(format!(
                "Bilibili 官方版本接口返回异常 code={}：{}",
                code, msg
            )));
        }
    }

    let data = val
        .get("data")
        .ok_or_else(|| CoreError::InvalidInput("Bilibili 版本接口缺少 data 字段".into()))?;
    let sole_url = data
        .get("sole_cdn_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::InvalidInput("Bilibili 版本接口缺少 data.sole_cdn_url".into()))?;

    validate_bilibili_cdn_url(sole_url)?;

    let version = extract_url_query_param(sole_url, "v").or_else(|| {
        data.get("version")
            .or_else(|| data.get("ver"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(|c| c.is_control()))
            .map(String::from)
    });

    Ok((sole_url.to_string(), version))
}

#[cfg(target_os = "linux")]
fn parse_total_size_from_headers(headers: &str) -> u64 {
    let mut content_range_total: Option<u64> = None;
    let mut content_length: Option<u64> = None;
    for line in headers.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("content-range") {
            if let Some((_, total_str)) = val.rsplit_once('/') {
                if let Ok(total) = total_str.trim().parse::<u64>() {
                    if total > 0 {
                        content_range_total = Some(total);
                    }
                }
            }
        } else if key.eq_ignore_ascii_case("content-length") {
            if let Ok(len) = val.parse::<u64>() {
                if len > 1 {
                    content_length = Some(len);
                }
            }
        }
    }
    content_range_total.or(content_length).unwrap_or(0)
}

/// Validate a Windows PE executable: regular non-symlink file, plausible byte size,
/// DOS header `MZ` magic, valid `e_lfanew` offset, and `PE\0\0` signature.
pub fn validate_windows_pe_binary(path: &Path, min_bytes: u64, max_bytes: u64) -> CoreResult<u64> {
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
            "Windows 安装包体积异常（{} 字节，允许范围 {}..={} 字节）",
            size, min_bytes, max_bytes
        )));
    }

    let mut f = std::fs::File::open(path)?;
    let mut dos_hdr = [0u8; 64];
    f.read_exact(&mut dos_hdr)
        .map_err(|_| CoreError::SecurityViolation("文件头部截断，无法读取 DOS MZ 头".into()))?;
    if &dos_hdr[0..2] != b"MZ" {
        return Err(CoreError::SecurityViolation(
            "文件不是有效的 Windows PE 可执行程序（缺少 MZ 文件头）".into(),
        ));
    }

    let e_lfanew = u32::from_le_bytes([dos_hdr[60], dos_hdr[61], dos_hdr[62], dos_hdr[63]]) as u64;
    if e_lfanew < 64
        || e_lfanew > 16 * 1024 * 1024
        || e_lfanew
            .checked_add(4)
            .map(|end| end > size)
            .unwrap_or(true)
    {
        return Err(CoreError::SecurityViolation(format!(
            "Windows PE 头偏移 e_lfanew=0x{:X} 越界或无效",
            e_lfanew
        )));
    }

    f.seek(SeekFrom::Start(e_lfanew))?;
    let mut pe_sig = [0u8; 4];
    f.read_exact(&mut pe_sig)
        .map_err(|_| CoreError::SecurityViolation("文件在 PE 签名偏移处截断".into()))?;
    if &pe_sig != b"PE\0\0" {
        return Err(CoreError::SecurityViolation(
            "文件不是有效的 Windows PE 可执行程序（缺少 PE\\0\\0 签名）".into(),
        ));
    }

    Ok(size)
}

/// Stream-compute lowercase hex SHA-256 of a regular non-symlink file.
pub fn compute_file_sha256_hex(path: &Path) -> CoreResult<String> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝计算符号链接或非普通文件的 SHA-256：{}",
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

fn read_installer_digest(path: &Path) -> CoreResult<(u64, String)> {
    let size = validate_windows_pe_binary(
        path,
        MIN_BILIBILI_INSTALLER_BYTES,
        MAX_BILIBILI_INSTALLER_BYTES,
    )?;
    Ok((size, compute_file_sha256_hex(path)?))
}

/// SHA-256 here is a local baseline from the HTTPS download, not a publisher signature.
/// Never learn a new digest from a file that was already in the cache.
#[cfg(any(target_os = "linux", test))]
fn verify_cached_installer(path: &Path, profile: &SoftwareProfile) -> CoreResult<(u64, String)> {
    let expected = profile
        .installer_sha256
        .as_deref()
        .ok_or_else(|| CoreError::SecurityViolation("缺少安装包下载记录，请重新下载".into()))?;
    let (size, actual) = read_installer_digest(path)?;
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(CoreError::SecurityViolation(
            "安装包 SHA-256 与下载记录不一致，已阻止运行，请重新下载".into(),
        ));
    }
    Ok((size, actual))
}

#[derive(PartialEq, Eq)]
struct InstallerStamp {
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl InstallerStamp {
    fn read(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            size: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        })
    }
}

/// One in-memory entry for the hub only. Reuse and execution always go through
/// verify_cached_installer, regardless of metadata or the last display result.
#[derive(Default)]
struct InstallerDisplayCache {
    last: Option<(InstallerStamp, String)>,
}

impl InstallerDisplayCache {
    fn matches(&mut self, path: &Path, profile: &SoftwareProfile) -> bool {
        let Some(expected) = profile.installer_sha256.as_deref() else {
            return false;
        };
        let before = InstallerStamp::read(path);
        if let Some((stamp, digest)) = &self.last {
            if before.as_ref() == Some(stamp) {
                return digest.eq_ignore_ascii_case(expected);
            }
        }
        self.last = None;
        let Ok((_, digest)) = read_installer_digest(path) else {
            return false;
        };
        let matches = digest.eq_ignore_ascii_case(expected);
        if let Some(stamp) = before {
            if InstallerStamp::read(path).as_ref() != Some(&stamp) {
                return false;
            }
            self.last = Some((stamp, digest));
        }
        matches
    }
}

#[cfg(any(target_os = "linux", test))]
fn strong_etag(headers: &str) -> Option<&str> {
    let value = headers.lines().rev().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("etag")
            .then(|| value.trim())
    })?;
    let tag = value.strip_prefix('"')?.strip_suffix('"')?;
    (!tag.is_empty() && tag.len() <= 256 && tag.bytes().all(|b| b.is_ascii_graphic() && b != b'"'))
        .then_some(value)
}

/// A failed download can be resumed only for the identical representation and
/// unmodified partial file. Legacy version-only sidecars cannot establish that.
#[cfg(any(target_os = "linux", test))]
fn partial_identity(
    part: &Path,
    version: Option<&str>,
    total: u64,
    etag: Option<&str>,
) -> Option<String> {
    let (version, etag) = (version?, etag?);
    let size = std::fs::symlink_metadata(part).ok()?.len();
    if version.is_empty() || size == 0 || size >= total || total > MAX_BILIBILI_INSTALLER_BYTES {
        return None;
    }
    let sha = compute_file_sha256_hex(part).ok()?;
    serde_json::to_string(&(version, total, etag, size, sha)).ok()
}

#[cfg(any(target_os = "linux", test))]
struct InstallerPartial<'a> {
    path: &'a Path,
    record: &'a Path,
    version: Option<&'a str>,
    total: u64,
}

#[cfg(any(target_os = "linux", test))]
impl InstallerPartial<'_> {
    fn matches(&self, tag: &str) -> bool {
        partial_identity(self.path, self.version, self.total, Some(tag)).is_some_and(|current| {
            std::fs::read_to_string(self.record).is_ok_and(|saved| saved == current)
        })
    }

    fn discard(&self) -> CoreResult<()> {
        for path in [self.path, self.record] {
            if let Err(err) = std::fs::remove_file(path) {
                if err.kind() != std::io::ErrorKind::NotFound {
                    return Err(err.into());
                }
            }
        }
        Ok(())
    }

    fn prepare<'a>(&self, force: bool, probe_tag: Option<&'a str>) -> CoreResult<Option<&'a str>> {
        if !force && probe_tag.is_some_and(|tag| self.matches(tag)) {
            // Keep the original record until the server actually responds.
            return Ok(probe_tag);
        }
        self.discard()?;
        Ok(None)
    }

    fn interrupted(&self, http: u16, resume_tag: Option<&str>, response_tag: Option<&str>) -> bool {
        let keep = match (http, resume_tag) {
            // No HTTP response: never sign new bytes. Only preserve an unchanged, verified partial.
            (0, Some(tag)) => self.matches(tag),
            // Bind a fresh partial to the actual GET, which may hit a different CDN node.
            (200, None) | (206, Some(_)) if resume_tag.is_none() || resume_tag == response_tag => {
                partial_identity(self.path, self.version, self.total, response_tag).is_some_and(
                    |value| {
                        atomic_write_file_no_backup(self.record, value.as_bytes(), 0o600).is_ok()
                    },
                )
            }
            _ => false,
        };
        if !keep {
            let _ = self.discard();
        }
        keep
    }
}

#[cfg(any(target_os = "linux", test))]
fn configure_installer_transfer(cmd: &mut std::process::Command, resume_tag: Option<&str>) {
    cmd.args([
        "--disable",
        "--globoff",
        "--write-out",
        "ETag: %header{etag}\\n%{http_code}",
    ]);
    if let Some(tag) = resume_tag {
        cmd.arg("--header").arg(format!("If-Match: {tag}"));
        cmd.args(["--continue-at", "-"]);
    }
}

fn fetch_bilibili_installer_metadata() -> CoreResult<(String, Option<String>)> {
    validate_bilibili_version_api_url(BILIBILI_VERSION_API_URL)?;

    let mut cmd = host_command("curl");
    cmd.args([
        "--disable",
        "--globoff",
        "--noproxy",
        "*",
        "--silent",
        "--show-error",
        "--max-redirs",
        "0",
        "--max-filesize",
        "1048576",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--http1.1",
        "--connect-timeout",
        "10",
        "--max-time",
        "15",
        "-w",
        "\n%{http_code}",
        "-A",
        "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
        BILIBILI_VERSION_API_URL,
    ]);

    let out = run_command_with_timeout(cmd, std::time::Duration::from_secs(18))
        .map_err(|err| CoreError::CommandFailed(format!("查询哔哩哔哩官方版本失败：{err}")))?;
    if !out.status.success() {
        let reason = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        return Err(CoreError::CommandFailed(format!(
            "查询哔哩哔哩官方版本失败：{reason}"
        )));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let (body, code) = split_curl_body_and_http_code(&raw);
    if code != Some(200) {
        return Err(CoreError::CommandFailed(format!(
            "哔哩哔哩版本接口返回 HTTP {}",
            code.unwrap_or(0)
        )));
    }
    parse_bilibili_version_api_json(body)
}

/// A check never downloads an installer or treats the fallback URL as a version.
pub fn check_software_update(app_id: &str) -> CoreResult<String> {
    ensure_active_catalog_spec(app_id)?;
    let (_, latest) = fetch_bilibili_installer_metadata()?;
    latest
        .filter(|s| version::release(s).is_some())
        .ok_or_else(|| {
            CoreError::CommandFailed("哔哩哔哩官方接口未提供有效版本号，请稍后重试".into())
        })
}

#[cfg(any(target_os = "linux", test))]
fn installer_for_download(
    metadata: CoreResult<(String, Option<String>)>,
    update_target: Option<&str>,
) -> CoreResult<(String, Option<String>)> {
    // A standalone download can use the official fixed URL when the feed is down.
    // An upgrade must still match the release that the user chose.
    let Some(target) = update_target else {
        return Ok(metadata.unwrap_or_else(|_| (BILIBILI_FALLBACK_INSTALLER_URL.into(), None)));
    };
    let (url, remote) = metadata?;
    if remote.as_deref() != Some(target) || version::release(target).is_none() {
        return Err(CoreError::InvalidInput(
            "官方版本已变化或暂时无法确认，请重新检查更新".into(),
        ));
    }
    Ok((url, remote))
}

#[cfg(any(target_os = "linux", test))]
fn matches_upgrade_package(path: &Path, target: &str) -> bool {
    version::release(target).is_some_and(|expected| version::from_exe(path) == Some(expected))
}

#[cfg(any(target_os = "linux", test))]
fn validate_client_update(
    prefix: &Path,
    profile: &SoftwareProfile,
    installer_path: &Path,
    target: &str,
) -> CoreResult<()> {
    let expected = version::release(target)
        .ok_or_else(|| CoreError::InvalidInput("升级目标版本无效，请重新检查更新".into()))?;
    if profile.installer_version.as_deref() != Some(target)
        || version::from_exe(installer_path) != Some(expected)
    {
        return Err(CoreError::InvalidInput(
            "安装包版本与目标版本不一致，请重新检查更新并强制重新下载".into(),
        ));
    }
    let exe = resolve_client_exe(prefix, profile)?;
    let installed = version::from_exe(&exe).ok_or_else(|| {
        CoreError::InvalidInput("无法确认当前客户端版本，请重新扫描主程序".into())
    })?;
    if installed >= expected {
        return Err(CoreError::InvalidInput(
            "当前客户端已是该版本或更高版本，无需升级".into(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn resolve_bilibili_cdn_redirect_chain(
    initial_url: &str,
) -> CoreResult<(String, u64, Option<String>)> {
    let mut current = initial_url.trim().to_string();
    for _hop in 0..=5 {
        validate_bilibili_cdn_url(&current)?;
        let mut cmd = host_command("curl");
        cmd.args([
            "--disable",
            "--globoff",
            "--noproxy",
            "*",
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
        ]);
        let out =
            run_command_with_timeout(cmd, std::time::Duration::from_secs(30)).map_err(|e| {
                CoreError::CommandFailed(format!("解析 Bilibili 官方 CDN 重定向失败：{}", e))
            })?;

        let stderr_str = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        if !out.status.success() {
            return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
                format!("探测 Bilibili 官方下载地址失败（{}）", out.status)
            } else {
                format!("探测 Bilibili 官方下载地址失败：{}", stderr_str)
            }));
        }

        let headers = String::from_utf8_lossy(&out.stdout);
        let (status, location) = parse_http_redirect_header(&headers);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(raw_loc) = location else {
                return Err(CoreError::CommandFailed(format!(
                    "Bilibili 官方 CDN 返回 HTTP {} 但缺少 Location 跳转头",
                    status
                )));
            };
            let next_url = resolve_https_redirect_url(&current, &raw_loc)?;
            validate_bilibili_cdn_url(&next_url)?;
            current = next_url;
            continue;
        }
        if matches!(status, 200 | 206) {
            let total_bytes = parse_total_size_from_headers(&headers);
            return Ok((
                current,
                total_bytes,
                strong_etag(&headers).map(str::to_owned),
            ));
        }
        return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
            format!("Bilibili 官方 CDN 返回异常 HTTP 状态码 {}", status)
        } else {
            format!(
                "Bilibili 官方 CDN 返回异常 HTTP {}（{}）",
                status, stderr_str
            )
        }));
    }

    Err(CoreError::SecurityViolation(
        "Bilibili 官方 CDN 重定向跳数超过安全上限（5 跳）".into(),
    ))
}

// ==================== Proton Selection & toolmanifest.vdf Runtime Matching ====================

fn extract_version_numbers(name: &str) -> Vec<u32> {
    let mut nums = Vec::new();
    let mut cur: Option<u32> = None;
    for ch in name.chars() {
        if let Some(d) = ch.to_digit(10) {
            cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d));
        } else if let Some(n) = cur.take() {
            nums.push(n);
        }
    }
    if let Some(n) = cur {
        nums.push(n);
    }
    nums
}

fn software_proton_baseline_rank(opt: &ProtonToolOption) -> u32 {
    let lower_id = opt.tool_id.to_ascii_lowercase();
    let lower_name = opt.display_name.to_ascii_lowercase();
    match lower_id.as_str() {
        "proton_9" => 10,
        "proton_10" => 12,
        "proton_8" => 14,
        "proton_hotfix" => 16,
        "proton_11" => 18,
        "proton_7" => 20,
        "proton_experimental" => 30,
        _ if lower_id.contains("ge-proton") || lower_name.contains("ge-proton") => 40,
        _ if is_dwproton_tool_id(&opt.tool_id) || is_dwproton_tool_id(&opt.display_name) => 50,
        _ => 60,
    }
}

/// Select the effective Proton tool for Software Hub without EVER auto-rotating away
/// from a user-pinned `proton_tool_id`.
///
/// Default baseline order when unpinned:
/// Valve stable Proton (`proton_9`/`proton_10`/`proton_8`/...) -> `proton_experimental`
/// -> `GE-Proton` -> `DW-Proton` -> any installed Proton.
pub fn select_proton_tool_for_software(
    tools: &[ProtonToolOption],
    pinned_tool_id: Option<&str>,
    steam_libraries: &[PathBuf],
) -> Option<ProtonToolOption> {
    if let Some(pinned) = pinned_tool_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = tools
            .iter()
            .find(|t| t.tool_id.eq_ignore_ascii_case(pinned))
        {
            return Some(found.clone());
        }
        // User pinned a specific Proton that is currently missing: preserve pin, never auto-rotate!
        return Some(ProtonToolOption {
            tool_id: pinned.to_string(),
            display_name: format!("{} (已固定但当前未检测到)", pinned),
            source: "pinned_missing".into(),
            installed: false,
            recommended: false,
            install_path: None,
            steam_appid: None,
            notes: "用户已固定此 Proton 版本；请安装该版本或手动切换到其他已安装 Proton".into(),
        });
    }

    let mut installed: Vec<&ProtonToolOption> = tools.iter().filter(|t| t.installed).collect();
    installed.sort_by(|a, b| {
        software_proton_baseline_rank(a)
            .cmp(&software_proton_baseline_rank(b))
            .then_with(|| {
                extract_version_numbers(&b.tool_id).cmp(&extract_version_numbers(&a.tool_id))
            })
            .then_with(|| a.tool_id.cmp(&b.tool_id))
    });

    // Keep the best unavailable candidate only to explain the missing dependency.
    let preferred = installed.first().copied();
    installed
        .into_iter()
        .find(|tool| {
            tool.install_path.as_deref().is_some_and(|dir| {
                let dir = Path::new(dir);
                let runtime = resolve_proton_runtime(dir, steam_libraries);
                dir.join("proton").is_file()
                    && (runtime.installed || runtime.required_appid.is_none())
            })
        })
        .or(preferred)
        .cloned()
}

/// Tokenize simple VDF text into string/brace tokens while ignoring `//` line comments.
fn tokenize_simple_vdf(content: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        if ch == '{' || ch == '}' {
            tokens.push(ch.to_string());
            continue;
        }
        if ch == '"' {
            let mut s = String::new();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(esc) = chars.next() {
                        match esc {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '"' => s.push('"'),
                            other => s.push(other),
                        }
                    }
                } else if c == '"' {
                    break;
                } else {
                    s.push(c);
                }
            }
            tokens.push(s);
            continue;
        }
        let mut bare = String::from(ch);
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                break;
            }
            bare.push(c);
            chars.next();
        }
        tokens.push(bare);
    }
    tokens
}

/// Parse `"require_tool_appid"` from a Proton `toolmanifest.vdf` file.
pub fn parse_toolmanifest_require_appid(content: &str) -> Option<u64> {
    let tokens = tokenize_simple_vdf(content);
    let mut i = 0usize;
    while i + 1 < tokens.len() {
        if tokens[i].eq_ignore_ascii_case("require_tool_appid") {
            let next = &tokens[i + 1];
            if next != "{" && next != "}" {
                if let Ok(appid) = next.trim().parse::<u64>() {
                    if appid > 0 {
                        return Some(appid);
                    }
                }
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct ResolvedSteamRuntime {
    pub required_appid: Option<u64>,
    pub runtime_name: Option<String>,
    pub entry_point: Option<PathBuf>,
    pub installed: bool,
}

fn known_slr_name(appid: u64) -> String {
    match appid {
        SLR_SCOUT_APPID => "Steam Linux Runtime 1.0 (scout)".into(),
        SLR_SOLDIER_APPID => "Steam Linux Runtime 2.0 (soldier)".into(),
        SLR_SNIPER_APPID => "Steam Linux Runtime 3.0 (sniper)".into(),
        other => format!("Steam Linux Runtime (AppID {})", other),
    }
}

fn find_runtime_entry_point_in_dir(runtime_dir: &Path) -> Option<PathBuf> {
    let v2 = runtime_dir.join("_v2-entry-point");
    if v2.is_file() {
        return Some(v2);
    }
    let run = runtime_dir.join("run");
    if run.is_file() {
        return Some(run);
    }
    None
}

/// Resolve the exact `SteamLinuxRuntime_*` `_v2-entry-point` required by `<proton_dir>/toolmanifest.vdf`.
///
/// Looks up `appmanifest_<appid>.acf` `"installdir"` -> `steamapps/common/<installdir>/_v2-entry-point`
/// across all Steam libraries. Only falls back to `detect_sniper_runtime` when `require_tool_appid`
/// is `1628350` (Sniper) or absent!
pub fn resolve_proton_runtime(
    proton_install_dir: &Path,
    steam_libraries: &[PathBuf],
) -> ResolvedSteamRuntime {
    let manifest_path = proton_install_dir.join("toolmanifest.vdf");
    let required_appid = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|content| parse_toolmanifest_require_appid(&content));

    if let Some(appid) = required_appid {
        let mut fallback_display_name = known_slr_name(appid);

        for lib in steam_libraries {
            let acf_path = lib
                .join("steamapps")
                .join(format!("appmanifest_{}.acf", appid));
            if let Ok(content) = std::fs::read_to_string(&acf_path) {
                if let Some(manifest) = parse_appmanifest_acf(&content, &lib.to_string_lossy()) {
                    if !manifest.name.trim().is_empty() {
                        fallback_display_name = manifest.name.clone();
                    }
                    let dir_name = manifest.install_dir.trim();
                    if !dir_name.is_empty()
                        && !dir_name.contains("..")
                        && !dir_name.starts_with('/')
                        && !dir_name.starts_with('\\')
                    {
                        let rt_dir = lib.join("steamapps").join("common").join(dir_name);
                        if let Some(ep) = find_runtime_entry_point_in_dir(&rt_dir) {
                            return ResolvedSteamRuntime {
                                required_appid: Some(appid),
                                runtime_name: Some(fallback_display_name),
                                entry_point: Some(ep),
                                installed: true,
                            };
                        }
                    }
                }
            }
        }

        // Direct common-folder fallback strictly matched to the declared required_appid
        if appid == SLR_SNIPER_APPID {
            if let Some(ep) = detect_sniper_runtime(steam_libraries) {
                return ResolvedSteamRuntime {
                    required_appid: Some(appid),
                    runtime_name: Some(fallback_display_name),
                    entry_point: Some(ep),
                    installed: true,
                };
            }
        } else if appid == SLR_SOLDIER_APPID {
            for lib in steam_libraries {
                let rt_dir = lib
                    .join("steamapps")
                    .join("common")
                    .join("SteamLinuxRuntime_soldier");
                if let Some(ep) = find_runtime_entry_point_in_dir(&rt_dir) {
                    return ResolvedSteamRuntime {
                        required_appid: Some(appid),
                        runtime_name: Some(fallback_display_name),
                        entry_point: Some(ep),
                        installed: true,
                    };
                }
            }
        } else if appid == SLR_SCOUT_APPID {
            for lib in steam_libraries {
                let rt_dir = lib
                    .join("steamapps")
                    .join("common")
                    .join("SteamLinuxRuntime");
                if let Some(ep) = find_runtime_entry_point_in_dir(&rt_dir) {
                    return ResolvedSteamRuntime {
                        required_appid: Some(appid),
                        runtime_name: Some(fallback_display_name),
                        entry_point: Some(ep),
                        installed: true,
                    };
                }
            }
        }

        return ResolvedSteamRuntime {
            required_appid: Some(appid),
            runtime_name: Some(fallback_display_name),
            entry_point: None,
            installed: false,
        };
    }

    // `require_tool_appid` absent: optional Sniper fallback if present, otherwise direct Proton launch allowed.
    if let Some(ep) = detect_sniper_runtime(steam_libraries) {
        ResolvedSteamRuntime {
            required_appid: None,
            runtime_name: Some(known_slr_name(SLR_SNIPER_APPID)),
            entry_point: Some(ep),
            installed: true,
        }
    } else {
        ResolvedSteamRuntime::default()
    }
}

// ==================== Host Diagnostics, CJK Fonts & Wine Registry Patcher ====================

fn is_safe_locale_token(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '@'))
}

/// Parse `locale -a` output into `(available_zh_locale, effective_utf8_locale)`.
pub fn parse_available_locales(output: &str) -> (Option<String>, String) {
    let mut zh_utf8: Option<String> = None;
    let mut en_utf8: Option<String> = None;
    let mut c_utf8: Option<String> = None;

    for raw in output.lines() {
        let loc = raw.trim();
        if !is_safe_locale_token(loc) {
            continue;
        }
        let lower = loc.to_ascii_lowercase();
        let is_utf8 = lower.ends_with(".utf8") || lower.ends_with(".utf-8");
        if !is_utf8 {
            continue;
        }
        if lower.starts_with("zh_cn.") {
            if zh_utf8.is_none() || loc.ends_with("UTF-8") {
                zh_utf8 = Some(loc.to_string());
            }
        } else if lower.starts_with("en_us.") {
            if en_utf8.is_none() || loc.ends_with("UTF-8") {
                en_utf8 = Some(loc.to_string());
            }
        } else if lower == "c.utf8" || lower == "c.utf-8" {
            if c_utf8.is_none() || loc == "C.UTF-8" {
                c_utf8 = Some(loc.to_string());
            }
        }
    }

    let effective = zh_utf8
        .clone()
        .or(en_utf8)
        .or(c_utf8)
        .unwrap_or_else(|| "C.UTF-8".into());
    (zh_utf8, effective)
}

fn supported_font_file(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        ["ttf", "ttc", "otf", "otc"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    }) && path.is_absolute()
        && path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
}

#[cfg(any(target_os = "linux", test))]
fn parse_cjk_match(line: &str) -> Option<(String, String)> {
    let mut fields = line.trim().split('\t');
    let family = fields.next()?.split(',').next()?.trim();
    let path = Path::new(fields.next()?.trim());
    // fc-match returns an unrelated fallback even if Noto is not installed.
    let supports_zh = fields
        .next()?
        .split('|')
        .any(|lang| matches!(lang, "zh-cn" | "zh-sg" | "zh"));
    (supports_zh && !family.is_empty() && supported_font_file(path))
        .then(|| (family.to_string(), path.to_string_lossy().into_owned()))
}

#[cfg(target_os = "linux")]
fn query_fc_match_family_and_file(pattern: &str) -> Option<(String, String)> {
    let mut cmd = host_command("fc-match");
    cmd.args(["-f", "%{family}\t%{file}\t%{lang}\n", pattern]);
    let out = run_command_with_timeout(cmd, std::time::Duration::from_secs(3)).ok()?;
    if !out.status.success() {
        return None;
    }
    parse_cjk_match(String::from_utf8_lossy(&out.stdout).lines().next()?)
}

/// Collect host session, Fcitx5, UTF-8 locale, CJK font, and SteamOS immutability diagnostics.
pub fn collect_host_diagnostics(_home_dir: &Path) -> SoftwareHostDiagnostics {
    let session_type = std::env::var("XDG_SESSION_TYPE")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if std::env::var("WAYLAND_DISPLAY")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                "wayland".into()
            } else if std::env::var("DISPLAY")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                "x11".into()
            } else {
                "unknown".into()
            }
        });

    #[cfg(target_os = "linux")]
    {
        let mut notes: Vec<String> = Vec::new();

        let steamos_immutable = std::fs::read_to_string("/etc/os-release")
            .map(|c| crate::core::env::parse_os_release(&c).2)
            .unwrap_or(false);

        let (fcitx5_running, fcitx5_status) = crate::core::ime::probe_fcitx5_runtime_status();

        let (available_zh_locale, effective_utf8_locale) = {
            let mut cmd = host_command("locale");
            cmd.arg("-a");
            match run_command_with_timeout(cmd, std::time::Duration::from_secs(3)) {
                Ok(out) if out.status.success() => {
                    parse_available_locales(&String::from_utf8_lossy(&out.stdout))
                }
                _ => (None, "C.UTF-8".into()),
            }
        };

        let sans_match = query_fc_match_family_and_file("Noto Sans CJK SC")
            .or_else(|| query_fc_match_family_and_file("sans-serif:lang=zh-cn"));
        let serif_match = query_fc_match_family_and_file("Noto Serif CJK SC")
            .or_else(|| query_fc_match_family_and_file("serif:lang=zh-cn"));
        let cjk_sans_font = sans_match
            .as_ref()
            .or(serif_match.as_ref())
            .map(|(f, _)| f.clone());
        let cjk_serif_font = serif_match.as_ref().map(|(f, _)| f.clone());
        let mut cjk_font_files: Vec<_> = sans_match
            .into_iter()
            .chain(serif_match)
            .map(|(_, p)| p)
            .collect();
        cjk_font_files.dedup();

        if steamos_immutable {
            notes.push(
                "当前为 SteamOS 只读系统，所有软件前缀、字体软链与启动脚本均写入用户可写目录，不触碰只读系统分区。"
                    .into(),
            );
        }
        if available_zh_locale.is_none() {
            notes.push(format!(
                "宿主机未启用 zh_CN.UTF-8 语言包，启动脚本将自动回退至有效 UTF-8 区域 {}。",
                effective_utf8_locale
            ));
        }
        if !fcitx5_running {
            notes.push(
                "未检测到运行中的 Fcitx5 输入法守护进程；如需在 Windows 客户端输入中文，请先在桌面系统设置启用 Fcitx5。"
                    .into(),
            );
        }
        if cjk_font_files.is_empty() {
            notes.push(
                "宿主机未扫描到中文字体文件（如 Noto Sans CJK SC），建议安装 Noto CJK 字体以避免界面方块乱码。"
                    .into(),
            );
        }

        SoftwareHostDiagnostics {
            session_type,
            fcitx5_running,
            fcitx5_status,
            available_zh_locale,
            effective_utf8_locale,
            cjk_sans_font,
            cjk_serif_font,
            cjk_font_files,
            steamos_immutable,
            notes,
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        SoftwareHostDiagnostics {
            session_type,
            fcitx5_running: false,
            fcitx5_status: "unsupported_os".into(),
            available_zh_locale: None,
            effective_utf8_locale: "C.UTF-8".into(),
            cjk_sans_font: None,
            cjk_serif_font: None,
            cjk_font_files: Vec::new(),
            steamos_immutable: false,
            notes: vec!["当前为非 Linux 环境，仅展示模拟/本地状态。".into()],
        }
    }
}

fn is_wine_font_replacements_header(trimmed_line: &str) -> bool {
    let lower = trimmed_line.to_ascii_lowercase();
    const HEADER: &str = "[software\\\\wine\\\\fonts\\\\replacements]";
    if !lower.starts_with(HEADER) {
        return false;
    }
    let rest = &lower[HEADER.len()..];
    rest.is_empty() || rest.starts_with(char::is_whitespace)
}

fn escape_wine_reg_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' | '\0' => {}
            other => out.push(other),
        }
    }
    out
}

/// Decode a Wine Registry v2 escaped string, including `\\`, `\"`, and UTF-16 `\xH{1,4}`
/// hex code units (with full surrogate-pair assembly via `char::decode_utf16`).
pub fn decode_wine_reg_escaped_str(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut pending_utf16: Vec<u16> = Vec::new();
    let flush_utf16 = |buf: &mut Vec<u16>, dst: &mut String| {
        if buf.is_empty() {
            return;
        }
        for decoded in char::decode_utf16(buf.drain(..)) {
            dst.push(decoded.unwrap_or('\u{FFFD}'));
        }
    };

    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            flush_utf16(&mut pending_utf16, &mut out);
            out.push(ch);
            continue;
        }
        let Some(esc) = chars.next() else {
            flush_utf16(&mut pending_utf16, &mut out);
            out.push('\\');
            break;
        };
        match esc {
            'x' | 'X' => {
                let mut hex = String::with_capacity(4);
                for _ in 0..4 {
                    if let Some(&next_c) = chars.peek() {
                        if next_c.is_ascii_hexdigit() {
                            hex.push(chars.next().unwrap());
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if !hex.is_empty() {
                    if let Ok(unit) = u16::from_str_radix(&hex, 16) {
                        pending_utf16.push(unit);
                        continue;
                    }
                }
                flush_utf16(&mut pending_utf16, &mut out);
                out.push('\\');
                out.push(esc);
                out.push_str(&hex);
            }
            '\\' => {
                flush_utf16(&mut pending_utf16, &mut out);
                out.push('\\');
            }
            '"' => {
                flush_utf16(&mut pending_utf16, &mut out);
                out.push('"');
            }
            'n' => {
                flush_utf16(&mut pending_utf16, &mut out);
                out.push('\n');
            }
            'r' => {
                flush_utf16(&mut pending_utf16, &mut out);
                out.push('\r');
            }
            't' => {
                flush_utf16(&mut pending_utf16, &mut out);
                out.push('\t');
            }
            other => {
                flush_utf16(&mut pending_utf16, &mut out);
                out.push(other);
            }
        }
    }
    flush_utf16(&mut pending_utf16, &mut out);
    out
}

fn parse_wine_reg_key_name(line_bytes: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(line_bytes);
    let trimmed = s.trim_start();
    if !trimmed.starts_with('"') {
        return None;
    }
    let after_open = &trimmed[1..];
    let mut raw_inner = String::new();
    let mut chars = after_open.chars();
    let mut closed = false;
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            raw_inner.push('\\');
            if let Some(esc) = chars.next() {
                raw_inner.push(esc);
            }
        } else if ch == '"' {
            closed = true;
            break;
        } else {
            raw_inner.push(ch);
        }
    }
    if !closed {
        return None;
    }
    let rest = chars.as_str().trim_start();
    if rest.starts_with('=') {
        Some(decode_wine_reg_escaped_str(&raw_inner))
    } else {
        None
    }
}

fn build_cjk_font_replacement_pairs<'a>(
    sans_font: &'a str,
    serif_font: &'a str,
) -> Vec<(&'static str, String)> {
    let sans = if sans_font.trim().is_empty() {
        "Noto Sans CJK SC"
    } else {
        sans_font.trim()
    };
    let serif = if serif_font.trim().is_empty() {
        sans
    } else {
        serif_font.trim()
    };
    vec![
        ("Microsoft YaHei", sans.to_string()),
        ("Microsoft YaHei UI", sans.to_string()),
        ("SimSun", serif.to_string()),
        ("SimHei", sans.to_string()),
        ("微软雅黑", sans.to_string()),
        ("宋体", serif.to_string()),
        ("黑体", sans.to_string()),
    ]
}

/// Check whether `[Software\\Wine\\Fonts\\Replacements]` in `user.reg` already maps core CJK fonts.
pub fn is_wine_cjk_fonts_configured(raw_bytes: &[u8], sans: &str, serif: &str) -> bool {
    let mut expected = build_cjk_font_replacement_pairs(sans, serif);
    let mut in_section = false;
    for line in raw_bytes.split(|&b| b == b'\n') {
        let s = String::from_utf8_lossy(line);
        let trimmed = s.trim();
        if trimmed.starts_with('[') {
            in_section = is_wine_font_replacements_header(trimmed);
        } else if in_section {
            if let Some(key) = parse_wine_reg_key_name(line) {
                if let Some((_, value)) = trimmed.split_once('=') {
                    let actual = unescape_wine_reg_value(value);
                    expected
                        .retain(|(name, font)| !name.eq_ignore_ascii_case(&key) || *font != actual);
                }
            }
        }
    }
    expected.is_empty()
}

fn host_fonts(diag: &SoftwareHostDiagnostics) -> CoreResult<(&str, &str, Vec<PathBuf>)> {
    let sans = diag
        .cjk_sans_font
        .as_deref()
        .filter(|_| !diag.cjk_font_files.is_empty())
        .ok_or_else(|| {
            CoreError::NotFound("未检测到可用的简体中文字体，请检查 Noto CJK 和字体配置".into())
        })?;
    let serif = diag.cjk_serif_font.as_deref().unwrap_or(sans);
    Ok((
        sans,
        serif,
        diag.cjk_font_files.iter().map(PathBuf::from).collect(),
    ))
}

fn font_matches(src: &Path, dest: &Path) -> bool {
    supported_font_file(src)
        && src
            .canonicalize()
            .is_ok_and(|real| dest.canonicalize().is_ok_and(|path| real == path))
}

fn prefix_fonts_ready(prefix: &Path, diag: &SoftwareHostDiagnostics) -> bool {
    let Ok((sans, serif, files)) = host_fonts(diag) else {
        return false;
    };
    let fonts = prefix.join("pfx/drive_c/windows/Fonts");
    ensure_no_symlink_components_under(prefix, &fonts).is_ok()
        && files.iter().all(|src| {
            src.file_name()
                .is_some_and(|leaf| font_matches(src, &fonts.join(leaf)))
        })
        && std::fs::read(prefix.join("pfx/user.reg"))
            .is_ok_and(|bytes| is_wine_cjk_fonts_configured(&bytes, sans, serif))
}

/// Idempotently patch `[Software\\Wine\\Fonts\\Replacements]` in Wine `user.reg` raw bytes,
/// preserving non-UTF-8 byte lines, comments, and all unrelated sections & keys verbatim.
pub fn patch_wine_font_replacements_reg_bytes(
    raw: &[u8],
    sans_font: &str,
    serif_font: &str,
) -> Vec<u8> {
    let replacements = build_cjk_font_replacement_pairs(sans_font, serif_font);
    let formatted_lines: Vec<(&'static str, Vec<u8>)> = replacements
        .iter()
        .map(|(k, v)| {
            let line = format!(
                "\"{}\"=\"{}\"",
                escape_wine_reg_string(k),
                escape_wine_reg_string(v)
            )
            .into_bytes();
            (*k, line)
        })
        .collect();

    let mut lines: Vec<Vec<u8>> = raw
        .split(|&b| b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l).to_vec())
        .collect();
    if raw.ends_with(b"\n") && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    // Locate all `[Software\\Wine\\Fonts\\Replacements]` spans `(start, end)`.
    let mut sections: Vec<(usize, usize)> = Vec::new();
    let mut cur_start: Option<usize> = None;
    for (idx, line) in lines.iter().enumerate() {
        let s = String::from_utf8_lossy(line);
        let trimmed = s.trim();
        if trimmed.starts_with('[') {
            if let Some(st) = cur_start.take() {
                sections.push((st, idx));
            }
            if is_wine_font_replacements_header(trimmed) {
                cur_start = Some(idx);
            }
        }
    }
    if let Some(st) = cur_start {
        sections.push((st, lines.len()));
    }

    if !sections.is_empty() {
        for (start, end) in sections.into_iter().rev() {
            let mut seen_keys: HashSet<String> = HashSet::new();
            let mut to_remove: Vec<usize> = Vec::new();

            for idx in (start + 1)..end {
                let Some(found_key) = parse_wine_reg_key_name(&lines[idx]) else {
                    continue;
                };
                if let Some((canon_key, target_bytes)) = formatted_lines
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&found_key))
                {
                    let norm = canon_key.to_ascii_lowercase();
                    if seen_keys.insert(norm) {
                        lines[idx] = target_bytes.clone();
                    } else {
                        to_remove.push(idx);
                    }
                }
            }

            for &dup_idx in to_remove.iter().rev() {
                lines.remove(dup_idx);
            }
            let adjusted_end = end.saturating_sub(to_remove.len());

            // Insert missing replacement entries right before trailing blank lines of this section
            let mut insert_pos = adjusted_end;
            while insert_pos > start + 1
                && lines[insert_pos - 1]
                    .iter()
                    .all(|b| b.is_ascii_whitespace())
            {
                insert_pos -= 1;
            }
            let mut added = 0usize;
            for (canon_key, target_bytes) in &formatted_lines {
                if !seen_keys.contains(&canon_key.to_ascii_lowercase()) {
                    lines.insert(insert_pos + added, target_bytes.clone());
                    added += 1;
                }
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
        }
        if lines
            .last()
            .is_some_and(|l| !l.iter().all(|b| b.is_ascii_whitespace()))
        {
            lines.push(Vec::new());
        }
        lines.push(b"[Software\\\\Wine\\\\Fonts\\\\Replacements]".to_vec());
        for (_, target_bytes) in &formatted_lines {
            lines.push(target_bytes.clone());
        }
    }

    let mut out = Vec::with_capacity(raw.len() + 384);
    for line in &lines {
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

fn wine_registry_ready(path: &Path) -> bool {
    use std::io::BufRead;
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut lines = std::io::BufReader::new(file.take(64 * 1024)).split(b'\n');
    matches!(lines.next(), Some(Ok(header)) if header.trim_ascii() == b"WINE REGISTRY Version 2")
        && lines
            .map_while(Result::ok)
            .any(|line| line.starts_with(b"[") && line.contains(&b']'))
}

fn prefix_registry_ready(prefix_dir: &Path) -> bool {
    let pfx = prefix_dir.join("pfx");
    ensure_not_symlink(prefix_dir).is_ok()
        && ensure_not_symlink(&pfx).is_ok()
        && ["system.reg", "user.reg"]
            .iter()
            .all(|name| wine_registry_ready(&pfx.join(name)))
}

const WINEBOOT_PENDING: &str = ".lindeck-wineboot-pending";

pub fn is_proton_prefix_initialized(prefix_dir: &Path) -> bool {
    !prefix_dir.join(WINEBOOT_PENDING).exists() && prefix_registry_ready(prefix_dir)
}

/// Ensure a Proton prefix has been legitimately initialized by Valve Proton (`copy_pfx()` ->
/// real `pfx/system.reg` + `pfx/user.reg`) before any Wine registry edit or font mapping runs.
fn ensure_proton_prefix_initialized(
    prefix_dir: &Path,
    env: &ResolvedWindowsLaunchEnv,
) -> CoreResult<()> {
    ensure_not_symlink(prefix_dir)?;
    ensure_not_symlink(&prefix_dir.join("pfx"))?;
    if is_proton_prefix_initialized(prefix_dir) {
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        std::fs::create_dir_all(prefix_dir)?;
        // A failed or interrupted wineboot can leave plausible registry files behind.
        let pending = prefix_dir.join(WINEBOOT_PENDING);
        ensure_not_symlink(&pending)?;
        if !pending.exists() {
            std::fs::File::create_new(&pending)?;
        }
        let mut cmd = if let Some(rt_ep) = &env.runtime.entry_point {
            let mut c = host_command(rt_ep);
            c.arg("--verb=waitforexitandrun")
                .arg("--")
                .arg(&env.proton_bin)
                .arg("waitforexitandrun")
                .arg("wineboot");
            c
        } else {
            let mut c = host_command(&env.proton_bin);
            c.arg("waitforexitandrun").arg("wineboot");
            c
        };

        cmd.env("STEAM_COMPAT_DATA_PATH", prefix_dir)
            .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &env.steam_root)
            .env("STEAM_COMPAT_APP_ID", "0")
            .env("SteamAppId", "0");

        let out =
            run_command_with_timeout(cmd, std::time::Duration::from_secs(90)).map_err(|e| {
                CoreError::CommandFailed(format!(
                    "首次初始化 Proton 兼容前缀失败（wineboot）：{}",
                    e
                ))
            })?;

        if !out.status.success() || !prefix_registry_ready(prefix_dir) {
            let stderr = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
            return Err(CoreError::CommandFailed(format!(
                "Proton 初始化失败（wineboot {}），请检查运行时与前缀注册表。{}",
                out.status, stderr
            )));
        }
        std::fs::remove_file(pending)?;
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = env;
        Err(CoreError::UnsupportedPlatform(
            "初始化 Steam Proton 兼容前缀仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Replace only a dangling symlink. A regular file, live symlink or unreadable
/// target belongs to the user and must never be replaced during font repair.
#[cfg(unix)]
fn link_host_font(src: &Path, dest: &Path) -> CoreResult<bool> {
    use std::os::unix::fs::symlink;
    match std::fs::symlink_metadata(dest) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => symlink(src, dest)?,
        Err(err) => return Err(err.into()),
        Ok(meta) if meta.is_symlink() && !dest.try_exists()? => {
            let tmp = dest.with_file_name(format!(".lindeck-{}.tmp", uuid::Uuid::new_v4()));
            symlink(src, &tmp)?;
            if let Err(err) = std::fs::rename(&tmp, dest) {
                let _ = std::fs::remove_file(&tmp);
                return Err(err.into());
            }
        }
        Ok(_) => return Ok(false),
    }
    Ok(true)
}

/// Apply host CJK font symlinks (non-destructive) and Wine `user.reg` font replacement rules
/// inside an ALREADY-INITIALIZED Proton prefix directory.
///
/// Strictly refuses to synthesize a stub `user.reg` on an uninitialized prefix (which would cause
/// Valve Proton to skip `copy_pfx()` on first boot!).
pub fn apply_cjk_fonts_to_prefix(
    prefix_dir: &Path,
    sans_font: &str,
    serif_font: &str,
    host_font_files: &[PathBuf],
) -> CoreResult<(usize, PathBuf)> {
    ensure_not_symlink(prefix_dir)?;
    let pfx_dir = prefix_dir.join("pfx");
    ensure_not_symlink(&pfx_dir)?;

    if !is_proton_prefix_initialized(prefix_dir) {
        return Err(CoreError::InvalidInput(
            "Proton 兼容前缀尚未完成首次初始化（缺少 pfx/system.reg 或 pfx/user.reg）；禁止提前写入空白 user.reg 以防破坏 Proton 默认前缀复制，请先初始化前缀后再配置中文字体"
                .into(),
        ));
    }

    let fonts_dir = pfx_dir.join("drive_c").join("windows").join("Fonts");
    ensure_no_symlink_components_under(&pfx_dir, &fonts_dir)?;
    std::fs::create_dir_all(&fonts_dir)?;

    if host_font_files.is_empty() {
        return Err(CoreError::NotFound("未找到可映射的中文字体文件".into()));
    }
    #[cfg(unix)]
    let mut linked_count = 0usize;
    #[cfg(not(unix))]
    let linked_count = 0usize;
    for src in host_font_files {
        if !supported_font_file(src) {
            return Err(CoreError::InvalidInput(format!(
                "字体文件缺失或格式不受支持：{}",
                src.display()
            )));
        }
        let leaf = src
            .file_name()
            .ok_or_else(|| CoreError::InvalidInput("字体文件名无效".into()))?;
        let dest = fonts_dir.join(leaf);
        #[cfg(unix)]
        if link_host_font(src, &dest)? {
            linked_count += 1;
        }
        if !font_matches(src, &dest) {
            return Err(CoreError::InvalidInput(format!(
                "字体文件缺失、链接损坏或存在同名文件，保留原文件：{}",
                dest.display()
            )));
        }
    }

    let user_reg_path = pfx_dir.join("user.reg");
    ensure_not_symlink(&user_reg_path)?;
    let existing_bytes = std::fs::read(&user_reg_path)?;
    let updated_bytes =
        patch_wine_font_replacements_reg_bytes(&existing_bytes, sans_font, serif_font);
    if existing_bytes != updated_bytes {
        atomic_write_with_backup(&user_reg_path, &updated_bytes)?;
    }

    Ok((linked_count, user_reg_path))
}

// ==================== 5-Priority Windows .exe Auto-Discovery ====================

/// Returns `true` if a Windows `.exe` basename must be excluded from main-binary discovery.
pub fn is_excluded_windows_exe(file_name: &str) -> bool {
    let lower = file_name.trim().to_ascii_lowercase();
    if !lower.ends_with(".exe") {
        return true;
    }
    matches!(
        lower.as_str(),
        "uninstall.exe"
            | "unins000.exe"
            | "updater.exe"
            | "update.exe"
            | "crashpad_handler.exe"
            | "setup.exe"
            | "elevate.exe"
            | "bili_win-install.exe"
            | "squirrel.exe"
    ) || lower.starts_with("unins")
        || lower.starts_with("卸载")
        || lower.starts_with("uninstall")
        || lower.contains("uninstall")
        || [
            "crashpad",
            "helper",
            "setup",
            "update",
            "installer",
            "crashreport",
        ]
        .iter()
        .any(|part| lower.contains(part))
        || lower.starts_with("bili_win-install")
}

/// Strictly validate that `raw_path` points to an existing regular non-symlink `.exe` strictly
/// inside `prefix_dir` (blocking control chars, `dosdevices/z:` escapes, symlinks, and excluded
/// helper binaries such as `uninstall.exe`/`updater.exe`/`crashpad_handler.exe`/`setup.exe`),
/// returning `(canonical_path, file_name, size_bytes)`.
pub fn validate_exe_path_inside_prefix(
    raw_path: &str,
    prefix_dir: &Path,
) -> CoreResult<(PathBuf, String, u64)> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("Windows 主程序路径不能为空".into()));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "Windows 主程序路径包含非法控制字符，已拦截".into(),
        ));
    }

    ensure_not_symlink(prefix_dir)?;
    let candidate = Path::new(trimmed);
    let meta = std::fs::symlink_metadata(candidate).map_err(|_| {
        CoreError::NotFound(format!("找不到所选可执行文件：{}", candidate.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "仅允许选择真实的普通 .exe 文件（不支持符号链接）".into(),
        ));
    }

    let file_name = candidate
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CoreError::InvalidInput("可执行文件名编码无效".into()))?
        .to_string();
    if !file_name.to_ascii_lowercase().ends_with(".exe") {
        return Err(CoreError::InvalidInput(
            "主程序路径必须指向 Windows .exe 文件".into(),
        ));
    }
    if is_excluded_windows_exe(&file_name) {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝将卸载程序、更新器或辅助工具「{}」设为客户端主程序",
            file_name
        )));
    }

    let canon_prefix = std::fs::canonicalize(prefix_dir).map_err(|_| {
        CoreError::NotFound(format!(
            "独立 Proton 前缀目录不存在：{}",
            prefix_dir.display()
        ))
    })?;
    let canon_exe = std::fs::canonicalize(candidate)?;
    if !canon_exe.starts_with(&canon_prefix) || canon_exe == canon_prefix {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：主程序 '{}' 必须位于独立前缀 '{}' 内部，禁止越界或通过 dosdevices 逃逸",
            canon_exe.display(),
            canon_prefix.display()
        )));
    }

    validate_windows_pe_binary(&canon_exe, 68, u64::MAX)?;
    Ok((canon_exe, file_name, meta.len()))
}

fn validate_exe_inside_prefix(
    candidate: &Path,
    prefix_dir: &Path,
) -> Option<(PathBuf, String, u64)> {
    let raw = candidate.to_str()?;
    validate_exe_path_inside_prefix(raw, prefix_dir).ok()
}

fn resolve_case_insensitive_in_dir(base: &Path, parts: &[&str]) -> Option<PathBuf> {
    let mut cur = base.to_path_buf();
    for part in parts {
        if part.is_empty() || *part == "." {
            continue;
        }
        if *part == ".." {
            return None;
        }
        let direct = cur.join(part);
        if std::fs::symlink_metadata(&direct).is_ok() {
            cur = direct;
            continue;
        }
        let mut matched = None;
        if let Ok(rd) = std::fs::read_dir(&cur) {
            for entry in rd.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(part)
                {
                    matched = Some(entry.path());
                    break;
                }
            }
        }
        cur = matched?;
    }
    Some(cur)
}

fn unescape_wine_reg_value(raw: &str) -> String {
    let mut trimmed = raw.trim();
    if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("str(2):"))
    {
        trimmed = trimmed[7..].trim();
    }
    let inner = if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    decode_wine_reg_escaped_str(inner)
}

fn clean_windows_path_string(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Handle quoted command string like `"C:\Program Files\bilibili\Bilibili.exe" --flag`
    if let Some(after_open) = s.strip_prefix('"') {
        if let Some((quoted, _)) = after_open.split_once('"') {
            s = quoted.to_string();
        }
    }
    // Strip `,0` icon index suffix
    if let Some((before_comma, after_comma)) = s.rsplit_once(',') {
        if !after_comma.is_empty()
            && after_comma
                .trim()
                .trim_start_matches('-')
                .chars()
                .all(|c| c.is_ascii_digit())
        {
            s = before_comma.trim().to_string();
        }
    }
    // Strip trailing arguments after `.exe `
    let lower = s.to_ascii_lowercase();
    if let Some(exe_idx) = lower.find(".exe") {
        s = s[..exe_idx + 4].to_string();
    }
    s.trim().trim_matches('"').to_string()
}

fn resolve_windows_c_path(win_path_raw: &str, drive_c: &Path) -> Option<PathBuf> {
    let cleaned = clean_windows_path_string(win_path_raw);
    let normalized = cleaned.replace('/', "\\");
    let lower = normalized.to_ascii_lowercase();
    let rest = if lower.starts_with("c:\\") {
        &normalized[3..]
    } else {
        return None;
    };
    let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    resolve_case_insensitive_in_dir(drive_c, &parts)
}

fn collect_top_level_exes_in_dir(
    dir: &Path,
    prefix_dir: &Path,
    source: &str,
    out: &mut Vec<SoftwareWindowsCandidate>,
    seen: &mut HashSet<PathBuf>,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut found: Vec<(u8, u64, PathBuf, String)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if let Some((canon, fname, size)) = validate_exe_inside_prefix(&p, prefix_dir) {
            let lower = fname.to_ascii_lowercase();
            let rank = if lower == "bilibili.exe" || fname == "哔哩哔哩.exe" {
                0u8
            } else if lower.contains("bilibili") || fname.contains("哔哩哔哩") {
                1
            } else {
                2
            };
            found.push((rank, size, canon, fname));
        }
    }
    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.3.cmp(&b.3))
    });
    for (_, size, canon, fname) in found {
        if seen.insert(canon.clone()) {
            out.push(SoftwareWindowsCandidate {
                path: canon.to_string_lossy().into_owned(),
                file_name: fname,
                source: source.to_string(),
                size_bytes: size,
            });
        }
    }
}

fn scan_wine_reg_uninstall_for_bilibili(
    reg_path: &Path,
    drive_c: &Path,
    prefix_dir: &Path,
    source: &str,
    out: &mut Vec<SoftwareWindowsCandidate>,
    seen: &mut HashSet<PathBuf>,
) {
    let Ok(bytes) = std::fs::read(reg_path) else {
        return;
    };
    let content = String::from_utf8_lossy(&bytes);

    let mut cur_header = String::new();
    let mut in_uninstall = false;
    let mut display_name = String::new();
    let mut install_location = String::new();
    let mut display_icon = String::new();
    let mut uninstall_string = String::new();

    let flush_block = |header: &str,
                       disp_name: &str,
                       inst_loc: &str,
                       disp_icon: &str,
                       uninst_str: &str,
                       out_vec: &mut Vec<SoftwareWindowsCandidate>,
                       seen_set: &mut HashSet<PathBuf>| {
        let decoded_header = decode_wine_reg_escaped_str(header);
        let combined = format!(
            "{} {} {} {} {}",
            decoded_header, disp_name, inst_loc, disp_icon, uninst_str
        )
        .to_ascii_lowercase();
        if !combined.contains("bilibili") && !combined.contains("哔哩哔哩") {
            return;
        }

        // 1. Direct DisplayIcon `.exe`
        if !disp_icon.is_empty() {
            if let Some(p) = resolve_windows_c_path(disp_icon, drive_c) {
                if let Some((canon, fname, size)) = validate_exe_inside_prefix(&p, prefix_dir) {
                    if seen_set.insert(canon.clone()) {
                        out_vec.push(SoftwareWindowsCandidate {
                            path: canon.to_string_lossy().into_owned(),
                            file_name: fname,
                            source: source.to_string(),
                            size_bytes: size,
                        });
                    }
                }
            }
        }

        // 2. InstallLocation directory scan
        if !inst_loc.is_empty() {
            if let Some(dir) = resolve_windows_c_path(inst_loc, drive_c) {
                if dir.is_dir() {
                    collect_top_level_exes_in_dir(&dir, prefix_dir, source, out_vec, seen_set);
                }
            }
        }

        // 3. Parent directory of UninstallString `.exe`
        if !uninst_str.is_empty() {
            if let Some(uninst_exe) = resolve_windows_c_path(uninst_str, drive_c) {
                if let Some(parent_dir) = uninst_exe.parent() {
                    if parent_dir.is_dir() {
                        collect_top_level_exes_in_dir(
                            parent_dir, prefix_dir, source, out_vec, seen_set,
                        );
                    }
                }
            }
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            if in_uninstall {
                flush_block(
                    &cur_header,
                    &display_name,
                    &install_location,
                    &display_icon,
                    &uninstall_string,
                    out,
                    seen,
                );
            }
            cur_header = line.to_string();
            let lower = line.to_ascii_lowercase();
            in_uninstall = lower.contains("\\currentversion\\uninstall\\")
                || lower.contains("\\\\currentversion\\\\uninstall\\\\");
            display_name.clear();
            install_location.clear();
            display_icon.clear();
            uninstall_string.clear();
            continue;
        }

        if !in_uninstall {
            continue;
        }
        if let Some((raw_k, raw_v)) = line.split_once('=') {
            let k = raw_k.trim().trim_matches('"');
            let v = unescape_wine_reg_value(raw_v);
            if k.eq_ignore_ascii_case("DisplayName") {
                display_name = v;
            } else if k.eq_ignore_ascii_case("InstallLocation") {
                install_location = v;
            } else if k.eq_ignore_ascii_case("DisplayIcon") {
                display_icon = v;
            } else if k.eq_ignore_ascii_case("UninstallString") {
                uninstall_string = v;
            }
        }
    }

    if in_uninstall {
        flush_block(
            &cur_header,
            &display_name,
            &install_location,
            &display_icon,
            &uninstall_string,
            out,
            seen,
        );
    }
}

fn extract_exe_paths_from_text_run(run: &str, out: &mut Vec<String>) {
    let lower = run.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel_idx) = lower[search_from..].find(":\\") {
        let colon_pos = search_from + rel_idx;
        if colon_pos >= 1 {
            let drive_byte = run.as_bytes()[colon_pos - 1];
            if drive_byte.is_ascii_alphabetic() {
                let start = colon_pos - 1;
                if let Some(exe_rel) = lower[start..].find(".exe") {
                    let end = start + exe_rel + 4;
                    let candidate = &run[start..end];
                    if candidate.len() <= 320 && !candidate.chars().any(|c| c.is_control()) {
                        out.push(candidate.to_string());
                    }
                    search_from = end;
                    continue;
                }
            }
        }
        search_from = colon_pos + 2;
    }
}

/// Safely extract candidate Windows `.exe` paths from a `.lnk` file (both ASCII and UTF-16LE runs).
pub fn extract_windows_exe_paths_from_lnk_bytes(bytes: &[u8]) -> Vec<String> {
    let capped = if bytes.len() > MAX_LNK_READ_BYTES {
        &bytes[..MAX_LNK_READ_BYTES]
    } else {
        bytes
    };
    let mut found: Vec<String> = Vec::new();

    // Pass 1: ASCII runs
    let mut ascii_run = String::new();
    for &b in capped {
        if (0x20..=0x7E).contains(&b) && !matches!(b, b'"' | b'<' | b'>' | b'|' | b'*' | b'?') {
            ascii_run.push(b as char);
        } else {
            if ascii_run.len() >= 8 {
                extract_exe_paths_from_text_run(&ascii_run, &mut found);
            }
            ascii_run.clear();
        }
    }
    if ascii_run.len() >= 8 {
        extract_exe_paths_from_text_run(&ascii_run, &mut found);
    }

    // Pass 2: UTF-16LE runs (both even & odd byte offsets, supporting ASCII + BMP CJK paths)
    for offset in [0usize, 1usize] {
        let mut wide_run = String::new();
        let mut i = offset;
        while i + 1 < capped.len() {
            let code = u16::from_le_bytes([capped[i], capped[i + 1]]);
            i += 2;
            let ch_opt = char::from_u32(code as u32).filter(|c| {
                !c.is_control()
                    && !matches!(c, '"' | '<' | '>' | '|' | '*' | '?')
                    && (c.is_ascii() || ('\u{2E80}'..='\u{9FFF}').contains(c))
            });
            if let Some(ch) = ch_opt {
                wide_run.push(ch);
            } else {
                if wide_run.len() >= 8 {
                    extract_exe_paths_from_text_run(&wide_run, &mut found);
                }
                wide_run.clear();
            }
        }
        if wide_run.len() >= 8 {
            extract_exe_paths_from_text_run(&wide_run, &mut found);
        }
    }

    found
}

fn collect_lnk_files_bounded(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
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
        if meta.is_dir() {
            collect_lnk_files_bounded(&p, depth + 1, out);
        } else if meta.is_file() {
            let is_lnk = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
            if is_lnk {
                out.push(p);
            }
        }
    }
}

fn scan_lnk_shortcuts_for_bilibili(
    drive_c: &Path,
    prefix_dir: &Path,
    out: &mut Vec<SoftwareWindowsCandidate>,
    seen: &mut HashSet<PathBuf>,
) {
    let mut lnk_dirs: Vec<PathBuf> = Vec::new();
    let users_dir = drive_c.join("users");
    if let Ok(rd) = std::fs::read_dir(&users_dir) {
        for entry in rd.flatten() {
            let u = entry.path();
            if let Ok(m) = std::fs::symlink_metadata(&u) {
                if !m.file_type().is_symlink() && m.is_dir() {
                    lnk_dirs.push(u.join("Desktop"));
                    lnk_dirs.push(u.join("AppData/Roaming/Microsoft/Windows/Start Menu"));
                }
            }
        }
    }
    lnk_dirs.push(drive_c.join("ProgramData/Microsoft/Windows/Start Menu"));

    let mut lnk_files: Vec<PathBuf> = Vec::new();
    for dir in lnk_dirs {
        if dir.is_dir() {
            collect_lnk_files_bounded(&dir, 0, &mut lnk_files);
        }
    }

    // Prioritize `.lnk` filenames mentioning bilibili / 哔哩哔哩
    lnk_files.sort_by_key(|p| {
        let lower = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if lower.contains("bilibili") || lower.contains("哔哩哔哩") {
            0u8
        } else {
            1
        }
    });

    for lnk in lnk_files {
        let Ok(meta) = std::fs::symlink_metadata(&lnk) else {
            continue;
        };
        if meta.file_type().is_symlink()
            || !meta.is_file()
            || meta.len() > MAX_LNK_READ_BYTES as u64
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(&lnk) else {
            continue;
        };
        let lnk_name_lower = lnk
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let lnk_mentions_bili =
            lnk_name_lower.contains("bilibili") || lnk_name_lower.contains("哔哩哔哩");

        for raw_target in extract_windows_exe_paths_from_lnk_bytes(&bytes) {
            let target_lower = raw_target.to_ascii_lowercase();
            if !lnk_mentions_bili
                && !target_lower.contains("bilibili")
                && !raw_target.contains("哔哩哔哩")
            {
                continue;
            }
            if let Some(resolved) = resolve_windows_c_path(&raw_target, drive_c) {
                if let Some((canon, fname, size)) =
                    validate_exe_inside_prefix(&resolved, prefix_dir)
                {
                    if seen.insert(canon.clone()) {
                        out.push(SoftwareWindowsCandidate {
                            path: canon.to_string_lossy().into_owned(),
                            file_name: fname,
                            source: "shortcut_lnk".into(),
                            size_bytes: size,
                        });
                    }
                }
            }
        }
    }
}

fn scan_standard_dirs_for_bilibili(
    drive_c: &Path,
    prefix_dir: &Path,
    out: &mut Vec<SoftwareWindowsCandidate>,
    seen: &mut HashSet<PathBuf>,
) {
    let roots = [
        drive_c.join("Program Files"),
        drive_c.join("Program Files (x86)"),
        drive_c.join("users/steamuser/AppData/Local"),
        drive_c.join("LinDeck"),
    ];

    let mut stack: Vec<(PathBuf, usize)> = Vec::new();
    for r in roots {
        if let Ok(m) = std::fs::symlink_metadata(&r) {
            if !m.file_type().is_symlink() && m.is_dir() {
                stack.push((r, 0));
            }
        }
    }

    let mut found: Vec<(u8, u64, PathBuf, String)> = Vec::new();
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
            if meta.is_dir() {
                if depth < MAX_EXE_SCAN_DEPTH {
                    stack.push((p, depth + 1));
                }
            } else if meta.is_file() {
                let fname = entry.file_name().to_string_lossy().into_owned();
                let lower = fname.to_ascii_lowercase();
                if (lower.starts_with("bilibili") || fname.starts_with("哔哩哔哩"))
                    && lower.ends_with(".exe")
                {
                    if let Some((canon, clean_name, size)) =
                        validate_exe_inside_prefix(&p, prefix_dir)
                    {
                        let rank = if lower == "bilibili.exe" || fname == "哔哩哔哩.exe" {
                            0u8
                        } else {
                            1
                        };
                        found.push((rank, size, canon, clean_name));
                    }
                }
            }
        }
    }

    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.3.cmp(&b.3))
    });
    for (_, size, canon, fname) in found {
        if seen.insert(canon.clone()) {
            out.push(SoftwareWindowsCandidate {
                path: canon.to_string_lossy().into_owned(),
                file_name: fname,
                source: "standard_dir".into(),
                size_bytes: size,
            });
        }
    }
}

/// 5-Priority auto-discovery for Bilibili Windows main `.exe` inside a Proton prefix:
/// 1. `prefix/pfx/system.reg` Uninstall keys
/// 2. `prefix/pfx/user.reg` Uninstall keys
/// 3. `.lnk` files in Desktop & Start Menu (ASCII + UTF-16LE)
/// 4. Bounded (`depth <= 4`) scan of `Program Files`, `Program Files (x86)`, `AppData/Local`, `LinDeck`
/// 5. Previously saved valid `detected_exe_path` fallback
pub fn discover_bilibili_windows_candidates(
    prefix_dir: &Path,
    saved_exe_path: Option<&str>,
) -> Vec<SoftwareWindowsCandidate> {
    let pfx_dir = prefix_dir.join("pfx");
    let drive_c = pfx_dir.join("drive_c");
    let mut out: Vec<SoftwareWindowsCandidate> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    if drive_c.is_dir() {
        // Priority 1: system.reg Uninstall keys
        scan_wine_reg_uninstall_for_bilibili(
            &pfx_dir.join("system.reg"),
            &drive_c,
            prefix_dir,
            "registry_system",
            &mut out,
            &mut seen,
        );

        // Priority 2: user.reg Uninstall keys
        scan_wine_reg_uninstall_for_bilibili(
            &pfx_dir.join("user.reg"),
            &drive_c,
            prefix_dir,
            "registry_user",
            &mut out,
            &mut seen,
        );

        // Priority 3: Desktop & Start Menu `.lnk` shortcuts
        scan_lnk_shortcuts_for_bilibili(&drive_c, prefix_dir, &mut out, &mut seen);

        // Priority 4: Standard directories (bounded depth <= 4)
        scan_standard_dirs_for_bilibili(&drive_c, prefix_dir, &mut out, &mut seen);
    }

    // Priority 5: Previously selected valid `.exe` inside prefix
    if let Some(saved) = saved_exe_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = Path::new(saved);
        if let Some((canon, fname, size)) = validate_exe_inside_prefix(p, prefix_dir) {
            if seen.insert(canon.clone()) {
                out.push(SoftwareWindowsCandidate {
                    path: canon.to_string_lossy().into_owned(),
                    file_name: fname,
                    source: "saved_profile".into(),
                    size_bytes: size,
                });
            }
        }
    }

    out
}

// ==================== Windows Wrapper Script (`launch-windows.sh`) ====================

/// Strictly escape a string for POSIX single-quoted shell placement (`'...'`, escaping `'` as `'\''`).
/// Rejects NUL and newline/CR control characters so command injection is impossible.
pub fn posix_shell_single_quote(raw: &str) -> CoreResult<String> {
    if raw.chars().any(|c| matches!(c, '\0' | '\r' | '\n')) {
        return Err(CoreError::SecurityViolation(
            "启动脚本参数包含非法换行或空字符，已拦截".into(),
        ));
    }
    let mut out = String::with_capacity(raw.len() + 4);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    Ok(out)
}

/// Compute Chromium/Electron render CLI flags passed to `Bilibili.exe` for the active `RenderMode`.
pub fn build_windows_render_flags(
    render_mode: RenderMode,
    enable_in_process_gpu: bool,
) -> Vec<&'static str> {
    let mut flags: Vec<&'static str> = Vec::new();
    match render_mode {
        RenderMode::Auto => {}
        RenderMode::DisableVideoDecode => flags.push("--disable-accelerated-video-decode"),
        RenderMode::DisableGpu => flags.push("--disable-gpu"),
        RenderMode::WineD3d => {}
    }
    if enable_in_process_gpu {
        flags.push("--in-process-gpu");
    }
    flags
}

#[derive(Debug, Clone)]
pub struct WindowsWrapperSpec {
    pub compat_data_path: PathBuf,
    pub steam_client_install_path: PathBuf,
    pub proton_bin_path: PathBuf,
    pub runtime_entry_point: Option<PathBuf>,
    pub target_exe_path: PathBuf,
    pub logs_dir: PathBuf,
    pub windows_display: WindowsDisplaySettings,
    pub render_mode: RenderMode,
    pub enable_in_process_gpu: bool,
    pub enable_proton_log: bool,
    pub enable_fcitx_xim: bool,
    pub effective_utf8_locale: String,
}

/// Generate a standalone, symlink-safe, POSIX single-quoted `launch-windows.sh` script (strict LF).
pub fn generate_windows_wrapper_script(spec: &WindowsWrapperSpec) -> CoreResult<String> {
    let q_compat = posix_shell_single_quote(&spec.compat_data_path.to_string_lossy())?;
    let q_steam = posix_shell_single_quote(&spec.steam_client_install_path.to_string_lossy())?;
    let q_proton = posix_shell_single_quote(&spec.proton_bin_path.to_string_lossy())?;
    let q_exe = posix_shell_single_quote(&spec.target_exe_path.to_string_lossy())?;
    let q_logs = posix_shell_single_quote(&spec.logs_dir.to_string_lossy())?;

    let mut script = String::with_capacity(1024);
    script.push_str("#!/usr/bin/env bash\n");
    script.push_str(
        "# Managed by LinDeck Software Hub (standalone wrapper, safe to invoke from Desktop)\n",
    );
    script.push_str("set -euo pipefail\n");
    spec.windows_display.append_window_setup(&mut script);
    script.push_str(&format!("export STEAM_COMPAT_DATA_PATH={}\n", q_compat));
    script.push_str(&format!(
        "export STEAM_COMPAT_CLIENT_INSTALL_PATH={}\n",
        q_steam
    ));
    script.push_str("export STEAM_COMPAT_APP_ID='0'\nexport SteamAppId='0'\n");

    if spec.render_mode == RenderMode::WineD3d {
        script.push_str("export PROTON_USE_WINED3D='1'\n");
    }

    if spec.enable_proton_log {
        script.push_str(&format!("mkdir -p {}\n", q_logs));
        script.push_str("export PROTON_LOG='1'\n");
        script.push_str(&format!("export PROTON_LOG_DIR={}\n", q_logs));
    }

    if spec.enable_fcitx_xim {
        let locale = if is_safe_locale_token(&spec.effective_utf8_locale) {
            spec.effective_utf8_locale.trim()
        } else {
            "C.UTF-8"
        };
        let q_locale = posix_shell_single_quote(locale)?;
        script.push_str("export XMODIFIERS='@im=fcitx'\n");
        script.push_str(&format!("export LANG={}\n", q_locale));
        script.push_str(&format!("export LC_CTYPE={}\n", q_locale));
    }

    let mut flags = build_windows_render_flags(spec.render_mode, spec.enable_in_process_gpu);
    flags.extend(spec.windows_display.scale_flag()?);
    let mut quoted_flags = String::new();
    for flag in flags {
        quoted_flags.push(' ');
        quoted_flags.push_str(&posix_shell_single_quote(flag)?);
    }

    if let Some(rt_ep) = &spec.runtime_entry_point {
        let q_rt = posix_shell_single_quote(&rt_ep.to_string_lossy())?;
        script.push_str(&format!(
            "exec {} --verb=waitforexitandrun -- {} waitforexitandrun {}{} \"$@\"\n",
            q_rt, q_proton, q_exe, quoted_flags
        ));
    } else {
        script.push_str(&format!(
            "exec {} waitforexitandrun {}{} \"$@\"\n",
            q_proton, q_exe, quoted_flags
        ));
    }

    Ok(script)
}

const MANAGED_WRAPPER_HEADER: &str = "#!/usr/bin/env bash\n# Managed by LinDeck Software Hub ";

/// Remove the diagnostic argument written by v0.9.6 even if its saved setting is already off.
/// Only rewrite our generated exec lines, never arbitrary paths or user scripts.
pub(crate) fn migrate_legacy_windows_wrapper(data_dir: &Path) -> CoreResult<()> {
    let path = software_wrapper_path(&software_app_dir_with_data(data_dir, BILIBILI_APP_ID));
    ensure_no_symlink_components_under(data_dir, &path)?;
    if !path.is_file() {
        return Ok(());
    }
    let script = std::fs::read_to_string(&path)?;
    if script.starts_with(MANAGED_WRAPPER_HEADER) {
        let mut safe = String::new();
        for line in script.lines() {
            if let Some(exec) = line
                .strip_suffix(" '--no-sandbox' \"$@\"")
                .filter(|s| s.starts_with("exec "))
            {
                safe.push_str(exec);
                safe.push_str(" \"$@\"");
            } else {
                safe.push_str(line);
            }
            safe.push('\n');
        }
        if safe != script {
            atomic_write_file_no_backup(&path, safe.as_bytes(), 0o755)?;
        }
    }
    Ok(())
}

// ==================== Browser Detection & WebApp Command Builder ====================

const FLATPAK_BROWSER_SPECS: &[(&str, &str)] = &[
    ("com.microsoft.Edge", "Microsoft Edge (Flatpak)"),
    ("com.google.Chrome", "Google Chrome (Flatpak)"),
    ("org.chromium.Chromium", "Chromium (Flatpak)"),
];

const NATIVE_BROWSER_SPECS: &[(&str, &str, &str)] = &[
    ("microsoft-edge-stable", "Microsoft Edge (系统原生)", "edge"),
    ("google-chrome-stable", "Google Chrome (系统原生)", "chrome"),
    ("chromium", "Chromium (系统原生)", "chromium"),
];

pub fn flatpak_webapp_profile_dir(home_dir: &Path, flatpak_app_id: &str) -> PathBuf {
    home_dir
        .join(".var")
        .join("app")
        .join(flatpak_app_id)
        .join("config")
        .join(BILIBILI_WEBAPP_PROFILE_LEAF)
}

pub fn native_webapp_profile_dir(data_dir: &Path, browser_slug: &str) -> PathBuf {
    software_app_dir_with_data(data_dir, BILIBILI_APP_ID)
        .join("webapp-profiles")
        .join(browser_slug)
        .join(BILIBILI_WEBAPP_PROFILE_LEAF)
}

#[cfg(target_os = "linux")]
fn check_flatpak_app_installed(app_id: &str, home_dir: &Path, sys_flatpak_root: &Path) -> bool {
    if sys_flatpak_root.join(app_id).join("current").is_dir()
        || home_dir
            .join(".local/share/flatpak/app")
            .join(app_id)
            .join("current")
            .is_dir()
    {
        return true;
    }
    let mut cmd = host_command("flatpak");
    cmd.args(["info", app_id]);
    run_command_with_timeout(cmd, std::time::Duration::from_secs(3))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn resolve_native_browser_bin(bin_name: &str) -> Option<String> {
    for dir in ["/usr/bin", "/usr/local/bin", "/bin"] {
        let cand = Path::new(dir).join(bin_name);
        if cand.is_file() {
            return Some(cand.to_string_lossy().into_owned());
        }
    }
    let mut cmd = host_command("which");
    cmd.arg(bin_name);
    run_command_with_timeout(cmd, std::time::Duration::from_secs(2))
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).is_file())
}

/// Detect installed Flatpak & native Chromium-family browsers (prioritizing `com.microsoft.Edge`).
pub fn detect_software_browsers_with_roots(
    home_dir: &Path,
    data_dir: &Path,
    sys_flatpak_root: &Path,
    probe_host_cli: bool,
) -> Vec<SoftwareBrowserOption> {
    let mut out: Vec<SoftwareBrowserOption> = Vec::new();

    for &(app_id, label) in FLATPAK_BROWSER_SPECS {
        let installed = {
            let fs_ok = sys_flatpak_root.join(app_id).join("current").is_dir()
                || home_dir
                    .join(".local/share/flatpak/app")
                    .join(app_id)
                    .join("current")
                    .is_dir();
            if fs_ok {
                true
            } else if probe_host_cli {
                #[cfg(target_os = "linux")]
                {
                    check_flatpak_app_installed(app_id, home_dir, sys_flatpak_root)
                }
                #[cfg(not(target_os = "linux"))]
                {
                    false
                }
            } else {
                false
            }
        };

        out.push(SoftwareBrowserOption {
            id: app_id.to_string(),
            label: label.to_string(),
            kind: "flatpak".into(),
            installed,
            recommended: false,
            exec_hint: "/usr/bin/flatpak".into(),
            profile_dir: flatpak_webapp_profile_dir(home_dir, app_id)
                .to_string_lossy()
                .into_owned(),
        });
    }

    for &(bin_name, label, slug) in NATIVE_BROWSER_SPECS {
        let resolved_bin = if probe_host_cli {
            #[cfg(target_os = "linux")]
            {
                resolve_native_browser_bin(bin_name)
            }
            #[cfg(not(target_os = "linux"))]
            {
                None
            }
        } else {
            None
        };
        let installed = resolved_bin.is_some();
        out.push(SoftwareBrowserOption {
            id: bin_name.to_string(),
            label: label.to_string(),
            kind: "native".into(),
            installed,
            recommended: false,
            exec_hint: resolved_bin.unwrap_or_else(|| format!("/usr/bin/{}", bin_name)),
            profile_dir: native_webapp_profile_dir(data_dir, slug)
                .to_string_lossy()
                .into_owned(),
        });
    }

    if let Some(first_installed) = out.iter_mut().find(|b| b.installed) {
        first_installed.recommended = true;
    } else if let Some(first) = out.first_mut() {
        first.recommended = true;
    }

    out
}

pub fn select_software_browser(
    browsers: &[SoftwareBrowserOption],
    preferred_id: Option<&str>,
) -> Option<SoftwareBrowserOption> {
    if let Some(pref) = preferred_id.map(str::trim).filter(|s| !s.is_empty()) {
        return browsers
            .iter()
            .find(|b| b.installed && b.id.eq_ignore_ascii_case(pref))
            .cloned();
    }
    browsers.iter().find(|b| b.installed).cloned()
}

fn browser_unavailable_message(preferred_id: Option<&str>) -> String {
    if let Some(id) = preferred_id.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("指定的浏览器「{id}」不可用。请重新安装该浏览器或在网页独立窗口中选择其他浏览器。原有配置会保留。");
    }
    "未检测到可用的 Edge、Chrome 或 Chromium。可在 Discover 中安装 Microsoft Edge Flatpak。".into()
}

pub fn webapp_diagnostics_url_for_browser(browser_id: Option<&str>) -> String {
    if browser_id
        .map(|s| s.to_ascii_lowercase().contains("edge"))
        .unwrap_or(true)
    {
        "edge://media-internals".into()
    } else {
        "chrome://media-internals".into()
    }
}

fn contains_unexpanded_home_placeholder(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.contains("$HOME")
        || trimmed.contains("${HOME}")
        || trimmed.starts_with('~')
        || trimmed.contains("=~")
}

/// Build exact launch `(program, args)` for Bilibili WebApp (`app_mode = true`) or
/// media-internals diagnostics (`app_mode = false`, sharing the exact same `--user-data-dir`).
pub fn build_webapp_launch_args(
    browser: &SoftwareBrowserOption,
    target_url: &str,
    wm_class: &str,
    app_mode: bool,
    experimental_vaapi: bool,
) -> CoreResult<(String, Vec<String>)> {
    let profile_dir = browser.profile_dir.trim();
    if profile_dir.is_empty()
        || contains_unexpanded_home_placeholder(profile_dir)
        || profile_dir.chars().any(|c| c.is_control())
    {
        return Err(CoreError::SecurityViolation(format!(
            "WebApp 隔离配置目录非法：{}",
            profile_dir
        )));
    }
    if target_url.trim().is_empty()
        || target_url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(CoreError::SecurityViolation("WebApp 目标 URL 非法".into()));
    }
    if wm_class.trim().is_empty()
        || wm_class
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(CoreError::SecurityViolation("WebApp WM Class 非法".into()));
    }

    let mut args: Vec<String> = Vec::new();
    let program = if browser.kind == "flatpak" {
        args.push("run".into());
        args.push(browser.id.clone());
        if browser.exec_hint.trim().is_empty() {
            "/usr/bin/flatpak".into()
        } else {
            browser.exec_hint.clone()
        }
    } else {
        if browser.exec_hint.trim().is_empty()
            || contains_unexpanded_home_placeholder(&browser.exec_hint)
        {
            return Err(CoreError::InvalidInput(
                "浏览器可执行文件路径非法或为空".into(),
            ));
        }
        browser.exec_hint.clone()
    };

    args.push(format!("--user-data-dir={}", profile_dir));
    args.push(format!("--class={}", wm_class));

    if experimental_vaapi {
        args.push("--use-gl=angle".into());
        args.push("--use-angle=gl".into());
        args.push("--enable-features=AcceleratedVideoDecodeLinuxGL".into());
    }

    if app_mode {
        args.push(format!("--app={}", target_url.trim()));
    } else {
        args.push(target_url.trim().to_string());
    }

    Ok((program, args))
}

// ==================== Structured Freedesktop `.desktop` Entries ====================

fn sanitize_desktop_value(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\0'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Safely quote `program` and every argument for a Freedesktop `Exec=` line.
/// Rejects `$HOME`, `${HOME}`, leading `~`, and `=~` placeholders so desktop launchers always use explicit absolute paths.
pub fn format_desktop_exec_argv(program: &str, args: &[String]) -> CoreResult<String> {
    let mut parts: Vec<String> = Vec::with_capacity(args.len() + 1);
    for raw in std::iter::once(program).chain(args.iter().map(String::as_str)) {
        let trimmed = raw.trim();
        if contains_unexpanded_home_placeholder(trimmed) {
            return Err(CoreError::SecurityViolation(format!(
                "桌面快捷方式 Exec 参数不允许包含未展开的 $HOME / ${{HOME}} 或 ~：{}",
                trimmed
            )));
        }
        parts.push(quote_desktop_exec_path(trimmed)?);
    }
    Ok(parts.join(" "))
}

/// Format a structured Freedesktop `.desktop` entry with aligned `StartupWMClass`.
pub fn format_software_desktop_entry(
    name: &str,
    comment: &str,
    program: &str,
    args: &[String],
    icon_path: &str,
    wm_class: &str,
) -> CoreResult<String> {
    let exec_line = format_desktop_exec_argv(program, args)?;
    let safe_name = sanitize_desktop_value(name);
    let safe_comment = sanitize_desktop_value(comment);
    let safe_icon = sanitize_desktop_value(icon_path);
    let safe_wm = sanitize_desktop_value(wm_class);
    if safe_wm.is_empty() {
        return Err(CoreError::InvalidInput("StartupWMClass 不能为空".into()));
    }

    Ok(format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name={name}\n\
Comment={comment}\n\
Exec={exec}\n\
Icon={icon}\n\
Terminal=false\n\
Categories=AudioVideo;Video;Network;\n\
StartupNotify=true\n\
StartupWMClass={wm_class}\n",
        name = safe_name,
        comment = safe_comment,
        exec = exec_line,
        icon = safe_icon,
        wm_class = safe_wm,
    ))
}

fn shortcut_paths_for_wm_class(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    xdg_config_home: Option<&Path>,
    wm_class: &str,
) -> (PathBuf, PathBuf, PathBuf) {
    let data_base = resolve_xdg_data_base(home_dir, xdg_data_home);
    let desktop_dir = resolve_xdg_desktop_dir(home_dir, xdg_config_home);
    let filename = format!("{}.desktop", wm_class);
    let menu_path = data_base.join("applications").join(&filename);
    let desktop_path = desktop_dir.join(&filename);
    let icon_path = data_base
        .join("icons")
        .join("hicolor")
        .join("scalable")
        .join("apps")
        .join(format!("{}.svg", wm_class));
    (menu_path, desktop_path, icon_path)
}

fn inspect_shortcut_info_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    xdg_config_home: Option<&Path>,
    wm_class: &str,
) -> SoftwareShortcutInfo {
    let (menu_path, desktop_path, _) =
        shortcut_paths_for_wm_class(home_dir, xdg_data_home, xdg_config_home, wm_class);
    let menu_exists = std::fs::symlink_metadata(&menu_path)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);
    let desktop_exists = std::fs::symlink_metadata(&desktop_path)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);
    SoftwareShortcutInfo {
        desktop_path: desktop_path.to_string_lossy().into_owned(),
        menu_path: menu_path.to_string_lossy().into_owned(),
        desktop_exists,
        menu_exists,
        wm_class: wm_class.to_string(),
    }
}

#[cfg(target_os = "linux")]
fn trust_and_refresh_desktop_entry(desktop_file: Option<&Path>, apps_dir: Option<&Path>) {
    if let Some(df) = desktop_file {
        let df_str = df.to_string_lossy();
        let mut cmd = host_command("gio");
        cmd.args(["set", df_str.as_ref(), "metadata::trusted", "true"]);
        let _ = run_command_with_timeout(cmd, std::time::Duration::from_secs(3));
    }
    if let Some(dir) = apps_dir {
        let mut cmd = host_command("update-desktop-database");
        cmd.arg(dir);
        let _ = run_command_with_timeout(cmd, std::time::Duration::from_secs(3));
    }
}

#[cfg(not(target_os = "linux"))]
fn trust_and_refresh_desktop_entry(_desktop_file: Option<&Path>, _apps_dir: Option<&Path>) {}

// ==================== Running-Process Guard ====================

/// Check whether a raw NUL-delimited `/proc/<pid>/cmdline` (or `environ`) slice mentions `marker`.
pub fn proc_bytes_contain_marker(raw_bytes: &[u8], marker: &str) -> bool {
    if raw_bytes.is_empty() || marker.is_empty() {
        return false;
    }
    let needle = marker.as_bytes();
    raw_bytes.windows(needle.len()).any(|w| w == needle)
}

#[cfg(target_os = "linux")]
fn is_proc_pid_alive(proc_dir: &Path) -> bool {
    let Ok(stat) = std::fs::read_to_string(proc_dir.join("stat")) else {
        return false;
    };
    let Some(rparen) = stat.rfind(')') else {
        return false;
    };
    let Some(state) = stat[rparen + 1..].trim_start().chars().next() else {
        return false;
    };
    state.is_ascii_alphabetic() && !matches!(state, 'Z' | 'X' | 'x')
}

/// Detect whether the specified software mode (`"windows"` or `"webapp"`) currently has a live
/// process referencing its isolated prefix or WebApp profile directory.
#[cfg(target_os = "linux")]
pub fn is_software_mode_running(
    app_dir: &Path,
    webapp_profile_dir: Option<&Path>,
    mode: &str,
) -> bool {
    let my_pid = std::process::id().to_string();
    let mut markers: Vec<String> = Vec::new();
    match mode {
        "windows" => {
            markers.push("software/bilibili/prefix".into());
            let prefix = software_prefix_dir(app_dir);
            markers.push(prefix.to_string_lossy().into_owned());
            if let Ok(canon) = std::fs::canonicalize(&prefix) {
                let s = canon.to_string_lossy().into_owned();
                if !markers.contains(&s) {
                    markers.push(s);
                }
            }
            markers.push(
                software_wrapper_path(app_dir)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        "webapp" => {
            markers.push(BILIBILI_WEBAPP_PROFILE_LEAF.into());
            if let Some(p) = webapp_profile_dir {
                let s = p.to_string_lossy().into_owned();
                if !s.is_empty() && !markers.contains(&s) {
                    markers.push(s);
                }
            }
        }
        _ => return false,
    }

    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(pid_s) = fname.to_str() else {
            continue;
        };
        if pid_s == my_pid || !pid_s.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let pdir = entry.path();
        if !is_proc_pid_alive(&pdir) {
            continue;
        }
        if let Ok(cmdline) = std::fs::read(pdir.join("cmdline")) {
            if markers
                .iter()
                .any(|m| proc_bytes_contain_marker(&cmdline, m))
            {
                return true;
            }
        }
        if mode == "windows" {
            if let Ok(environ) = std::fs::read(pdir.join("environ")) {
                if markers
                    .iter()
                    .any(|m| proc_bytes_contain_marker(&environ, m))
                {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(not(target_os = "linux"))]
pub fn is_software_mode_running(
    _app_dir: &Path,
    _webapp_profile_dir: Option<&Path>,
    _mode: &str,
) -> bool {
    false
}

// ==================== Storage & Profile Boundary Helpers ====================

fn webapp_cache_size_bytes(profile_dir: &Path) -> u64 {
    if !profile_dir.is_dir() {
        return 0;
    }
    WEBAPP_CACHE_SUBDIRS
        .iter()
        .map(|rel| dir_size_no_symlinks(&profile_dir.join(rel)))
        .fold(0u64, |acc, v| acc.saturating_add(v))
}

fn find_latest_log_file(logs_dir: &Path) -> Option<String> {
    let rd = std::fs::read_dir(logs_dir).ok()?;
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if best
            .as_ref()
            .map(|(prev_t, _)| mtime >= *prev_t)
            .unwrap_or(true)
        {
            best = Some((mtime, p));
        }
    }
    best.map(|(_, p)| p.to_string_lossy().into_owned())
}

/// Strictly verify that `profile_dir` is an isolated `lindeck-bilibili` directory under an allowed
/// non-symlink browser config root strictly contained within `home_dir` (Flatpak) or `data_dir` (native)
/// so main browser profiles (e.g. `microsoft-edge/`) and symlink escapes can NEVER be touched.
pub fn validate_isolated_webapp_profile_dir(
    profile_dir: &Path,
    home_dir: &Path,
    data_dir: &Path,
) -> CoreResult<(PathBuf, PathBuf)> {
    if profile_dir.file_name() != Some(OsStr::new(BILIBILI_WEBAPP_PROFILE_LEAF)) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：WebApp 目录名必须严格为 '{}'，拒绝操作 '{}'",
            BILIBILI_WEBAPP_PROFILE_LEAF,
            profile_dir.display()
        )));
    }
    let parent = profile_dir
        .parent()
        .ok_or_else(|| CoreError::SecurityViolation("无效的 WebApp 目录父路径".into()))?;

    let mut allowed_parents: Vec<(PathBuf, &Path)> = FLATPAK_BROWSER_SPECS
        .iter()
        .map(|(id, _)| {
            (
                home_dir.join(".var").join("app").join(id).join("config"),
                home_dir,
            )
        })
        .collect();
    for &(_, _, slug) in NATIVE_BROWSER_SPECS {
        allowed_parents.push((
            software_app_dir_with_data(data_dir, BILIBILI_APP_ID)
                .join("webapp-profiles")
                .join(slug),
            data_dir,
        ));
    }

    let matched = allowed_parents.iter().find(|(cand, _)| {
        if *cand == parent {
            return true;
        }
        match (std::fs::canonicalize(cand), std::fs::canonicalize(parent)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    });

    let Some((allowed_parent, boundary_root)) = matched else {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略拦截：WebApp 配置目录 '{}' 不在受允许的浏览器隔离路径内",
            profile_dir.display()
        )));
    };

    ensure_no_symlink_components_under(boundary_root, allowed_parent)?;
    if std::fs::symlink_metadata(allowed_parent).is_ok() {
        ensure_contained_non_symlink_dir(allowed_parent, boundary_root)?;
    }

    Ok((profile_dir.to_path_buf(), allowed_parent.clone()))
}

fn resolve_active_webapp_profile_path(
    profile: &SoftwareProfile,
    browsers: &[SoftwareBrowserOption],
    home_dir: &Path,
) -> PathBuf {
    if let Some(pref) = profile
        .preferred_browser_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(found) = browsers.iter().find(|b| b.id.eq_ignore_ascii_case(pref)) {
            return PathBuf::from(&found.profile_dir);
        }
        // Never operate on another browser when the pinned ID is unknown.
        return PathBuf::new();
    }
    browsers
        .iter()
        .find(|b| b.installed)
        .or_else(|| browsers.first())
        .map(|b| PathBuf::from(&b.profile_dir))
        .unwrap_or_else(|| flatpak_webapp_profile_dir(home_dir, "com.microsoft.Edge"))
}

// ==================== Internal Reusable Preparation Helpers ====================

struct ResolvedWindowsLaunchEnv {
    steam_root: PathBuf,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    proton_tool: ProtonToolOption,
    proton_bin: PathBuf,
    runtime: ResolvedSteamRuntime,
    diagnostics: SoftwareHostDiagnostics,
}

fn resolve_windows_launch_env_with_roots(
    home_dir: &Path,
    profile: &SoftwareProfile,
) -> CoreResult<ResolvedWindowsLaunchEnv> {
    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound(
            "未检测到本机 Steam 安装目录（~/.local/share/Steam），请先安装并启动一次 Steam".into(),
        )
    })?;
    let steam_libs = discover_steam_libraries(home_dir);
    let proton_tools = discover_proton_tools(home_dir, Some(&steam_root), &steam_libs);
    let selected = select_proton_tool_for_software(
        &proton_tools,
        profile.proton_tool_id.as_deref(),
        &steam_libs,
    )
    .ok_or_else(|| {
        CoreError::NotFound(
            "未检测到已安装的 Steam Proton 兼容层，请在 Steam 中安装 Proton 9/10 或 Proton Experimental"
                .into(),
        )
    })?;

    if !selected.installed {
        return Err(CoreError::NotFound(format!(
            "当前选定的 Proton「{}」尚未安装就绪，请先在 Steam 完成下载或切换其他已安装 Proton",
            selected.display_name
        )));
    }
    let install_dir = selected
        .install_path
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| {
            CoreError::NotFound(format!(
                "无法定位 Proton「{}」的安装目录",
                selected.display_name
            ))
        })?;
    let proton_bin = install_dir.join("proton");
    if !proton_bin.is_file() {
        return Err(CoreError::NotFound(format!(
            "Proton 目录中缺少可执行文件：{}",
            proton_bin.display()
        )));
    }

    let runtime = resolve_proton_runtime(&install_dir, &steam_libs);
    if runtime.required_appid.is_some() && !runtime.installed {
        return Err(CoreError::NotFound(format!(
            "Proton「{}」依赖 {}（AppID {}），但当前 Steam 库中尚未安装该运行时，请先在 Steam 中安装后再试",
            selected.display_name,
            runtime
                .runtime_name
                .as_deref()
                .unwrap_or("Steam Linux Runtime"),
            runtime.required_appid.unwrap_or(0)
        )));
    }

    let diagnostics = collect_host_diagnostics(home_dir);

    Ok(ResolvedWindowsLaunchEnv {
        steam_root,
        proton_tool: selected,
        proton_bin,
        runtime,
        diagnostics,
    })
}

fn resolve_client_exe(prefix_dir: &Path, profile: &SoftwareProfile) -> CoreResult<PathBuf> {
    profile
        .detected_exe_path
        .as_deref()
        .and_then(|s| validate_exe_path_inside_prefix(s, prefix_dir).ok())
        .map(|(path, _, _)| path)
        .or_else(|| {
            discover_bilibili_windows_candidates(prefix_dir, None)
                .first()
                .map(|c| PathBuf::from(&c.path))
        })
        .ok_or_else(|| {
            CoreError::NotFound(
                "尚未找到哔哩哔哩 Windows 主程序，请先完成安装或手动指定 .exe".into(),
            )
        })
}

fn ensure_windows_wrapper_written(
    app_dir: &Path,
    profile: &SoftwareProfile,
    env: &ResolvedWindowsLaunchEnv,
    target_exe: &Path,
) -> CoreResult<PathBuf> {
    let prefix_dir = software_prefix_dir(app_dir);
    let logs_dir = software_logs_dir(app_dir);
    std::fs::create_dir_all(&prefix_dir)?;
    std::fs::create_dir_all(&logs_dir)?;

    let spec = WindowsWrapperSpec {
        compat_data_path: prefix_dir,
        steam_client_install_path: env.steam_root.clone(),
        proton_bin_path: env.proton_bin.clone(),
        runtime_entry_point: env.runtime.entry_point.clone(),
        target_exe_path: target_exe.to_path_buf(),
        logs_dir,
        windows_display: profile.windows_display,
        render_mode: profile.render_mode,
        enable_in_process_gpu: profile.enable_in_process_gpu,
        enable_proton_log: profile.enable_proton_log,
        enable_fcitx_xim: profile.enable_fcitx_xim,
        effective_utf8_locale: env.diagnostics.effective_utf8_locale.clone(),
    };
    let script = generate_windows_wrapper_script(&spec)?;
    let wrapper_path = software_wrapper_path(app_dir);
    atomic_write_file_no_backup(&wrapper_path, script.as_bytes(), 0o755)?;
    Ok(wrapper_path)
}

fn validate_shortcut_parent_dirs_no_symlinks(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    menu_path: &Path,
    desktop_path: &Path,
    icon_path: &Path,
    check_desktop: bool,
) -> CoreResult<()> {
    let data_base = resolve_xdg_data_base(home_dir, xdg_data_home);
    ensure_not_symlink(&data_base)?;
    if data_base.strip_prefix(home_dir).is_ok() {
        ensure_no_symlink_components_under(home_dir, &data_base)?;
    }

    if let Some(apps_dir) = menu_path.parent() {
        ensure_no_symlink_components_under(&data_base, apps_dir)?;
    }
    if let Some(icons_dir) = icon_path.parent() {
        ensure_no_symlink_components_under(&data_base, icons_dir)?;
    }

    if check_desktop {
        let desktop_dir = desktop_path
            .parent()
            .ok_or_else(|| CoreError::SecurityViolation("无效的桌面快捷方式目录".into()))?;
        ensure_no_symlink_components_under(home_dir, desktop_dir)?;
        if std::fs::symlink_metadata(desktop_dir).is_ok() {
            ensure_contained_non_symlink_dir(desktop_dir, home_dir)?;
        }
    }

    Ok(())
}

fn remove_shortcut_files_for_wm_class(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    xdg_config_home: Option<&Path>,
    wm_class: &str,
    run_desktop_tools: bool,
    stale_exec: Option<&str>,
) -> CoreResult<(u64, bool)> {
    let (menu_path, desktop_path, icon_path) =
        shortcut_paths_for_wm_class(home_dir, xdg_data_home, xdg_config_home, wm_class);

    validate_shortcut_parent_dirs_no_symlinks(
        home_dir,
        xdg_data_home,
        &menu_path,
        &desktop_path,
        &icon_path,
        true,
    )?;

    let mut freed: u64 = 0;
    let mut removed_menu = false;
    let mut removed_any = false;
    // Validate the entire set before removing any shortcut or associated app data.
    for path in [&desktop_path, &menu_path, &icon_path] {
        match std::fs::symlink_metadata(path) {
            Ok(m) if !m.is_file() => {
                return Err(CoreError::SecurityViolation(format!(
                    "快捷方式路径不是普通文件，已停止操作：{}",
                    path.display()
                )))
            }
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
    }

    for (path, is_menu) in [
        (&desktop_path, false),
        (&menu_path, true),
        (&icon_path, false),
    ] {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(format!(
                    "拒绝删除符号链接快捷方式：{}",
                    path.display()
                )));
            }
            if meta.is_file() {
                // Rescanning isn't an explicit uninstall. Leave unrelated entries and custom icons alone.
                if let Some(exec) = stale_exec {
                    if meta.len() > 64 * 1024 {
                        continue;
                    }
                    let content = std::fs::read(path)?;
                    if path == &icon_path {
                        if content != BILIBILI_WIN_ICON_SVG.as_bytes() {
                            continue;
                        }
                    } else if !String::from_utf8_lossy(&content)
                        .lines()
                        .any(|line| line == exec)
                    {
                        continue;
                    }
                }
                freed = freed.saturating_add(meta.len());
                std::fs::remove_file(path)?;
                removed_any = true;
                if is_menu {
                    removed_menu = true;
                }
            }
        }
    }

    if run_desktop_tools && removed_menu {
        if let Some(apps_dir) = menu_path.parent() {
            trust_and_refresh_desktop_entry(None, Some(apps_dir));
        }
    }

    Ok((freed, removed_any))
}

/// Remove only the generated Windows script and shortcuts targeting it. A scan
/// must never reset the prefix or remove a user's replacement script.
fn retire_stale_windows_wrapper(home: &Path, data: &Path, wrapper: &Path) -> CoreResult<()> {
    ensure_no_symlink_components_under(data, wrapper)?;
    if !std::fs::read_to_string(wrapper)?.starts_with(MANAGED_WRAPPER_HEADER) {
        return Ok(());
    }
    let real_home = home == resolve_home_dir();
    let config = if real_home {
        read_xdg_config_home_env()
    } else {
        None
    };
    let exec = format!(
        "Exec={}",
        format_desktop_exec_argv(&wrapper.to_string_lossy(), &[])?
    );
    remove_shortcut_files_for_wm_class(
        home,
        data.parent(),
        config.as_deref(),
        BILIBILI_WIN_WM_CLASS,
        real_home && cfg!(target_os = "linux"),
        Some(&exec),
    )?;
    std::fs::remove_file(wrapper)?;
    Ok(())
}

fn check_webapp_target(actual: &Path, expected: Option<&str>) -> CoreResult<()> {
    if actual.as_os_str().is_empty() || expected.map(Path::new) != Some(actual) {
        return Err(CoreError::InvalidInput(
            "浏览器配置目录已变更，请刷新软件专区，核对目标目录后再操作".into(),
        ));
    }
    Ok(())
}

fn validate_browser_profile(
    browser: &SoftwareBrowserOption,
    home: &Path,
    data: &Path,
) -> CoreResult<()> {
    let (path, _) =
        validate_isolated_webapp_profile_dir(Path::new(&browser.profile_dir), home, data)?;
    ensure_not_symlink(&path)
}

// ==================== Testable `_with_roots` Core Operations ====================

pub fn clear_software_cache_with_roots(
    db: &Database,
    app_id: &str,
    target: &str,
    home_dir: &Path,
    data_dir: &Path,
    sys_flatpak_root: &Path,
    probe_host_cli: bool,
    expected_profile_dir: Option<&str>,
) -> CoreResult<SoftwareActionResult> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let software_root = software_root_dir_with_data(data_dir);
    let app_dir = software_app_dir_with_data(data_dir, spec.id);
    let _operation = SoftwareOperation::begin(app_dir.clone())?;
    let profile = load_profile_for_app(db, spec.id)?;
    let browsers =
        detect_software_browsers_with_roots(home_dir, data_dir, sys_flatpak_root, probe_host_cli);
    let webapp_profile = resolve_active_webapp_profile_path(&profile, &browsers, home_dir);

    match target.trim() {
        "installer" => {
            let _operation = SoftwareOperation::begin(software_downloads_dir(&app_dir))?;
            if is_software_mode_running(&app_dir, Some(&webapp_profile), "windows") {
                return Err(CoreError::InvalidInput(
                    "检测到哔哩哔哩 Windows 客户端正在运行，请先退出后再清理安装包缓存".into(),
                ));
            }
            let downloads_dir = software_downloads_dir(&app_dir);
            let mut freed: u64 = 0;
            if ensure_contained_non_symlink_dir(&app_dir, &software_root)?
                && ensure_contained_non_symlink_dir(&downloads_dir, &app_dir)?
            {
                for entry in std::fs::read_dir(&downloads_dir)?.flatten() {
                    freed = freed.saturating_add(remove_path_no_follow_symlinks(
                        &entry.path(),
                        &downloads_dir,
                    )?);
                }
            }
            let _ = mutate_profile_for_app(db, spec.id, |p| {
                p.installer_version = None;
                p.installer_sha256 = None;
                p.installer_path = None;
                Ok(())
            })?;
            Ok(SoftwareActionResult {
                app_id: spec.id.into(),
                freed_bytes: freed,
                affected_path: downloads_dir.to_string_lossy().into_owned(),
                message: format!(
                    "已清理安装包缓存，释放 {:.1} MB 空间",
                    freed as f64 / (1024.0 * 1024.0)
                ),
            })
        }
        "webapp" => {
            check_webapp_target(&webapp_profile, expected_profile_dir)?;
            if is_software_mode_running(&app_dir, Some(&webapp_profile), "webapp") {
                return Err(CoreError::InvalidInput(
                    "检测到哔哩哔哩 WebApp 窗口正在运行，请先关闭后再清理网页缓存".into(),
                ));
            }
            let (validated_profile, allowed_parent) =
                validate_isolated_webapp_profile_dir(&webapp_profile, home_dir, data_dir)?;
            ensure_not_symlink(&validated_profile)?;
            let mut freed: u64 = 0;
            if ensure_contained_non_symlink_dir(&validated_profile, &allowed_parent)? {
                for rel in WEBAPP_CACHE_SUBDIRS {
                    let cache_path = validated_profile.join(rel);
                    if let Some(cache_parent) = cache_path.parent() {
                        if cache_parent != validated_profile {
                            ensure_no_symlink_components_under(&validated_profile, cache_parent)?;
                        }
                    }
                    if std::fs::symlink_metadata(&cache_path).is_ok() {
                        freed = freed.saturating_add(remove_path_no_follow_symlinks(
                            &cache_path,
                            &validated_profile,
                        )?);
                    }
                }
            }
            Ok(SoftwareActionResult {
                app_id: spec.id.into(),
                freed_bytes: freed,
                affected_path: validated_profile.to_string_lossy().into_owned(),
                message: format!(
                    "已安全清理 WebApp 网页缓存（保留登录态与 Cookies），释放 {:.1} MB 空间",
                    freed as f64 / (1024.0 * 1024.0)
                ),
            })
        }
        other => Err(CoreError::InvalidInput(format!(
            "不支持的缓存清理目标 '{}'（仅支持 installer 或 webapp）",
            other
        ))),
    }
}

pub fn reset_software_windows_prefix_with_roots(
    db: &Database,
    app_id: &str,
    confirmed: bool,
    home_dir: &Path,
    data_dir: &Path,
) -> CoreResult<SoftwareActionResult> {
    let spec = ensure_active_catalog_spec(app_id)?;
    if !confirmed {
        return Err(CoreError::InvalidInput(
            "重置 Windows 兼容前缀属于破坏性操作，请先完成二次确认".into(),
        ));
    }

    let software_root = software_root_dir_with_data(data_dir);
    let app_dir = software_app_dir_with_data(data_dir, spec.id);
    let _operation = SoftwareOperation::begin(app_dir.clone())?;
    if is_software_mode_running(&app_dir, None, "windows") {
        return Err(CoreError::InvalidInput(
            "检测到哔哩哔哩 Windows 客户端正在运行，请先退出后再重置前缀".into(),
        ));
    }

    let prefix_dir = software_prefix_dir(&app_dir);
    let wrapper_path = software_wrapper_path(&app_dir);
    let xdg_config = if home_dir == resolve_home_dir() {
        read_xdg_config_home_env()
    } else {
        None
    };
    let (mut freed, _) = remove_shortcut_files_for_wm_class(
        home_dir,
        data_dir.parent(),
        xdg_config.as_deref(),
        BILIBILI_WIN_WM_CLASS,
        cfg!(target_os = "linux") && home_dir == resolve_home_dir(),
        None,
    )?;

    if ensure_contained_non_symlink_dir(&app_dir, &software_root)? {
        if std::fs::symlink_metadata(&prefix_dir).is_ok() {
            freed = freed.saturating_add(remove_path_no_follow_symlinks(&prefix_dir, &app_dir)?);
        }
        if std::fs::symlink_metadata(&wrapper_path).is_ok() {
            freed = freed.saturating_add(remove_path_no_follow_symlinks(&wrapper_path, &app_dir)?);
        }
    }

    let _ = mutate_profile_for_app(db, spec.id, |p| {
        p.detected_exe_path = None;
        p.playback_verified = false;
        Ok(())
    })?;

    Ok(SoftwareActionResult {
        app_id: spec.id.into(),
        freed_bytes: freed,
        affected_path: prefix_dir.to_string_lossy().into_owned(),
        message: format!(
            "已重置哔哩哔哩 Windows 独立前缀并移除启动脚本与快捷方式（WebApp 模式未受影响），释放 {:.1} MB",
            freed as f64 / (1024.0 * 1024.0)
        ),
    })
}

pub fn uninstall_software_mode_with_roots(
    db: &Database,
    app_id: &str,
    mode: &str,
    confirmed: bool,
    home_dir: &Path,
    data_dir: &Path,
    xdg_data_home: Option<&Path>,
    xdg_config_home: Option<&Path>,
    sys_flatpak_root: &Path,
    probe_host_cli: bool,
    run_desktop_tools: bool,
    expected_profile_dir: Option<&str>,
) -> CoreResult<SoftwareActionResult> {
    let spec = ensure_active_catalog_spec(app_id)?;
    if !confirmed {
        return Err(CoreError::InvalidInput(
            "卸载软件模式属于破坏性操作，请先完成二次确认".into(),
        ));
    }

    let software_root = software_root_dir_with_data(data_dir);
    let app_dir = software_app_dir_with_data(data_dir, spec.id);
    let _operation = SoftwareOperation::begin(app_dir.clone())?;
    let profile = load_profile_for_app(db, spec.id)?;
    let browsers =
        detect_software_browsers_with_roots(home_dir, data_dir, sys_flatpak_root, probe_host_cli);
    let webapp_profile = resolve_active_webapp_profile_path(&profile, &browsers, home_dir);

    match mode.trim() {
        "windows" => {
            let _downloads = SoftwareOperation::begin(software_downloads_dir(&app_dir))?;
            if is_software_mode_running(&app_dir, Some(&webapp_profile), "windows") {
                return Err(CoreError::InvalidInput(
                    "检测到哔哩哔哩 Windows 客户端正在运行，请先退出后再卸载".into(),
                ));
            }

            let (mut freed, _) = remove_shortcut_files_for_wm_class(
                home_dir,
                xdg_data_home,
                xdg_config_home,
                BILIBILI_WIN_WM_CLASS,
                run_desktop_tools,
                None,
            )?;
            if ensure_contained_non_symlink_dir(&app_dir, &software_root)? {
                for target in [
                    software_prefix_dir(&app_dir),
                    software_downloads_dir(&app_dir),
                    software_logs_dir(&app_dir),
                    software_wrapper_path(&app_dir),
                ] {
                    if std::fs::symlink_metadata(&target).is_ok() {
                        freed = freed
                            .saturating_add(remove_path_no_follow_symlinks(&target, &app_dir)?);
                    }
                }
            }

            let _ = mutate_profile_for_app(db, spec.id, |p| {
                p.default_mode = "webapp".into();
                p.detected_exe_path = None;
                p.installer_version = None;
                p.installer_sha256 = None;
                p.installer_path = None;
                p.playback_verified = false;
                Ok(())
            })?;

            Ok(SoftwareActionResult {
                app_id: spec.id.into(),
                freed_bytes: freed,
                affected_path: app_dir.to_string_lossy().into_owned(),
                message: format!(
                    "已完整卸载哔哩哔哩 Windows 客户端模式（保留 WebApp 模式与历史备份），释放 {:.1} MB",
                    freed as f64 / (1024.0 * 1024.0)
                ),
            })
        }
        "webapp" => {
            check_webapp_target(&webapp_profile, expected_profile_dir)?;
            if is_software_mode_running(&app_dir, Some(&webapp_profile), "webapp") {
                return Err(CoreError::InvalidInput(
                    "检测到哔哩哔哩 WebApp 窗口正在运行，请先关闭后再卸载".into(),
                ));
            }

            let (validated_profile, allowed_parent) =
                validate_isolated_webapp_profile_dir(&webapp_profile, home_dir, data_dir)?;
            let (mut freed, _) = remove_shortcut_files_for_wm_class(
                home_dir,
                xdg_data_home,
                xdg_config_home,
                BILIBILI_WEB_WM_CLASS,
                run_desktop_tools,
                None,
            )?;
            if std::fs::symlink_metadata(&validated_profile).is_ok() {
                // Unlinks `lindeck-bilibili` itself safely even if symlinked (never follows into external target).
                freed = freed.saturating_add(remove_path_no_follow_symlinks(
                    &validated_profile,
                    &allowed_parent,
                )?);
            }

            Ok(SoftwareActionResult {
                app_id: spec.id.into(),
                freed_bytes: freed,
                affected_path: validated_profile.to_string_lossy().into_owned(),
                message: format!(
                    "已卸载哔哩哔哩 WebApp 隔离配置与快捷方式（不会卸载浏览器或影响浏览器主配置与 Windows 模式），释放 {:.1} MB",
                    freed as f64 / (1024.0 * 1024.0)
                ),
            })
        }
        other => Err(CoreError::InvalidInput(format!(
            "不支持的卸载模式 '{}'（仅支持 windows 或 webapp）",
            other
        ))),
    }
}

pub fn sync_software_shortcut_with_roots(
    db: &Database,
    app_id: &str,
    mode: &str,
    create_desktop: bool,
    home_dir: &Path,
    data_dir: &Path,
    xdg_data_home: Option<&Path>,
    xdg_config_home: Option<&Path>,
    sys_flatpak_root: &Path,
    probe_host_cli: bool,
    run_desktop_tools: bool,
) -> CoreResult<SoftwareShortcutInfo> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let profile = load_profile_for_app(db, spec.id)?;
    let app_dir = software_app_dir_with_data(data_dir, spec.id);

    let (wm_class, name, comment, program, args, svg_bytes) = match mode.trim() {
        "windows" => {
            let prefix_dir = software_prefix_dir(&app_dir);
            let exe_path = resolve_client_exe(&prefix_dir, &profile)?;
            let env = resolve_windows_launch_env_with_roots(home_dir, &profile)?;
            let wrapper_path = ensure_windows_wrapper_written(&app_dir, &profile, &env, &exe_path)?;
            let exe = exe_path.to_string_lossy();
            if profile.detected_exe_path.as_deref() != Some(exe.as_ref()) {
                mutate_profile_for_app(db, spec.id, |p| {
                    p.detected_exe_path = Some(exe.into_owned());
                    Ok(())
                })?;
            }
            (
                BILIBILI_WIN_WM_CLASS,
                "哔哩哔哩 (Windows)",
                "哔哩哔哩官方 Windows PC 客户端（由 LinDeck Proton 独立管理）",
                wrapper_path.to_string_lossy().into_owned(),
                Vec::new(),
                BILIBILI_WIN_ICON_SVG.as_bytes(),
            )
        }
        "webapp" => {
            let browsers = detect_software_browsers_with_roots(
                home_dir,
                data_dir,
                sys_flatpak_root,
                probe_host_cli,
            );
            let browser =
                select_software_browser(&browsers, profile.preferred_browser_id.as_deref())
                    .ok_or_else(|| {
                        CoreError::NotFound(browser_unavailable_message(
                            profile.preferred_browser_id.as_deref(),
                        ))
                    })?;
            validate_browser_profile(&browser, home_dir, data_dir)?;
            let (prog, argv) = build_webapp_launch_args(
                &browser,
                BILIBILI_WEB_TARGET_URL,
                BILIBILI_WEB_WM_CLASS,
                true,
                profile.webapp_experimental_vaapi,
            )?;
            (
                BILIBILI_WEB_WM_CLASS,
                "哔哩哔哩 (WebApp)",
                "哔哩哔哩独立窗口应用（由 LinDeck 隔离配置管理）",
                prog,
                argv,
                BILIBILI_WEB_ICON_SVG.as_bytes(),
            )
        }
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的快捷方式模式 '{}'（仅支持 windows 或 webapp）",
                other
            )));
        }
    };

    let (menu_path, desktop_path, icon_path) =
        shortcut_paths_for_wm_class(home_dir, xdg_data_home, xdg_config_home, wm_class);

    validate_shortcut_parent_dirs_no_symlinks(
        home_dir,
        xdg_data_home,
        &menu_path,
        &desktop_path,
        &icon_path,
        create_desktop,
    )?;

    atomic_write_file_no_backup(&icon_path, svg_bytes, 0o644)?;
    let content = format_software_desktop_entry(
        name,
        comment,
        &program,
        &args,
        &icon_path.to_string_lossy(),
        wm_class,
    )?;

    atomic_write_file_no_backup(&menu_path, content.as_bytes(), 0o755)?;
    if create_desktop {
        atomic_write_file_no_backup(&desktop_path, content.as_bytes(), 0o755)?;
    }

    if run_desktop_tools {
        trust_and_refresh_desktop_entry(
            create_desktop.then_some(desktop_path.as_path()),
            menu_path.parent(),
        );
    }

    Ok(inspect_shortcut_info_with_roots(
        home_dir,
        xdg_data_home,
        xdg_config_home,
        wm_class,
    ))
}

// ==================== Public Production Entry Points ====================

/// Inspect the complete Software Hub state (catalog, Proton tools, browsers, host diagnostics,
/// Bilibili dual-mode status, shortcuts, storage, and actionable warnings).
pub fn inspect_software_hub(db: &Database) -> CoreResult<SoftwareHubOverview> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let xdg_data = read_xdg_data_home_env();
    let xdg_config = read_xdg_config_home_env();

    let software_root = software_root_dir_with_data(&data_dir);
    let (total_bytes, free_bytes) = statvfs_nearest_existing_bytes(&software_root);

    let steam_root = find_primary_steam_root(&home);
    let steam_libs = discover_steam_libraries(&home);
    let proton_tools = discover_proton_tools(&home, steam_root.as_deref(), &steam_libs);
    let browsers = detect_software_browsers_with_roots(
        &home,
        &data_dir,
        Path::new("/var/lib/flatpak/app"),
        true,
    );
    let diagnostics = collect_host_diagnostics(&home);

    let mut apps: Vec<SoftwareAppOverview> = Vec::with_capacity(SOFTWARE_CATALOG.len());

    for spec in SOFTWARE_CATALOG {
        if spec.roadmap_only {
            apps.push(SoftwareAppOverview {
                id: spec.id.into(),
                name: spec.name.into(),
                english_name: spec.english_name.into(),
                category: spec.category.into(),
                official_homepage: spec.official_homepage.into(),
                summary: spec.summary.into(),
                official_source_label: spec.official_source_label.into(),
                roadmap_only: true,
                planned_modes: spec
                    .planned_modes
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
                profile: default_profile_for_app(spec.id),
                windows: SoftwareWindowsModeState::default(),
                webapp: SoftwareWebAppModeState::default(),
                storage: SoftwareStorageSummary::default(),
                warnings: Vec::new(),
            });
            continue;
        }

        let profile = load_profile_for_app(db, spec.id)?;
        let app_dir = software_app_dir_with_data(&data_dir, spec.id);
        let downloads_dir = software_downloads_dir(&app_dir);
        let prefix_dir = software_prefix_dir(&app_dir);
        let logs_dir = software_logs_dir(&app_dir);
        let backups_dir = software_backups_dir(&app_dir);
        let wrapper_path = software_wrapper_path(&app_dir);

        let installer_path = downloads_dir.join(BILIBILI_INSTALLER_FILENAME);
        let installer_size_bytes = std::fs::symlink_metadata(&installer_path)
            .ok()
            .filter(|m| !m.file_type().is_symlink() && m.is_file())
            .map(|m| m.len())
            .unwrap_or(0);
        static DISPLAY_CACHE: Mutex<InstallerDisplayCache> =
            Mutex::new(InstallerDisplayCache { last: None });
        let installer_downloaded = installer_size_bytes > 0
            && ensure_no_symlink_components_under(&data_dir, &downloads_dir).is_ok()
            && DISPLAY_CACHE.lock().matches(&installer_path, &profile);

        let prefix_exists = prefix_dir.is_dir();
        let prefix_initialized = ensure_no_symlink_components_under(&data_dir, &prefix_dir).is_ok()
            && is_proton_prefix_initialized(&prefix_dir);
        let fonts_configured = prefix_initialized && prefix_fonts_ready(&prefix_dir, &diagnostics);

        let candidates =
            discover_bilibili_windows_candidates(&prefix_dir, profile.detected_exe_path.as_deref());
        let resolved_exe_path = profile
            .detected_exe_path
            .as_deref()
            .and_then(|s| validate_exe_path_inside_prefix(s, &prefix_dir).ok())
            .map(|(canon, _, _)| canon.to_string_lossy().into_owned())
            .or_else(|| candidates.first().map(|c| c.path.clone()));
        let installed = resolved_exe_path.is_some();
        let installed_version = resolved_exe_path
            .as_deref()
            .and_then(|path| version::from_exe(Path::new(path)))
            .map(|[major, minor, patch]| format!("{major}.{minor}.{patch}"));

        let selected_proton = select_proton_tool_for_software(
            &proton_tools,
            profile.proton_tool_id.as_deref(),
            &steam_libs,
        );
        let matched_runtime = selected_proton
            .as_ref()
            .and_then(|p| p.install_path.as_deref())
            .map(|dir| resolve_proton_runtime(Path::new(dir), &steam_libs));

        let win_shortcut = inspect_shortcut_info_with_roots(
            &home,
            xdg_data.as_deref(),
            xdg_config.as_deref(),
            BILIBILI_WIN_WM_CLASS,
        );
        let web_shortcut = inspect_shortcut_info_with_roots(
            &home,
            xdg_data.as_deref(),
            xdg_config.as_deref(),
            BILIBILI_WEB_WM_CLASS,
        );

        let selected_browser =
            select_software_browser(&browsers, profile.preferred_browser_id.as_deref());
        let webapp_profile_path = resolve_active_webapp_profile_path(&profile, &browsers, &home);
        let webapp_profile_exists = webapp_profile_path.is_dir();

        let win_running = is_software_mode_running(&app_dir, Some(&webapp_profile_path), "windows");
        let web_running = is_software_mode_running(&app_dir, Some(&webapp_profile_path), "webapp");

        let windows_state = SoftwareWindowsModeState {
            installer_downloaded,
            installer_path: installer_path.to_string_lossy().into_owned(),
            installer_version: profile.installer_version.clone(),
            installer_sha256: profile.installer_sha256.clone(),
            installer_size_bytes,
            prefix_exists,
            prefix_initialized,
            prefix_dir: prefix_dir.to_string_lossy().into_owned(),
            fonts_configured,
            installed,
            installed_version,
            exe_path: resolved_exe_path,
            candidates,
            selected_proton_id: selected_proton.as_ref().map(|p| p.tool_id.clone()),
            selected_proton_name: selected_proton.as_ref().map(|p| p.display_name.clone()),
            matched_runtime_name: matched_runtime
                .as_ref()
                .and_then(|r| r.runtime_name.clone()),
            matched_runtime_installed: matched_runtime
                .as_ref()
                .map(|r| r.installed)
                .unwrap_or(false),
            wrapper_path: wrapper_path.to_string_lossy().into_owned(),
            wrapper_exists: wrapper_path.is_file(),
            shortcut: win_shortcut,
            logs_dir: logs_dir.to_string_lossy().into_owned(),
            latest_log_path: find_latest_log_file(&logs_dir),
            running_now: win_running,
        };

        let webapp_state = SoftwareWebAppModeState {
            available: selected_browser.is_some(),
            selected_browser_id: selected_browser.as_ref().map(|b| b.id.clone()),
            selected_browser_label: selected_browser.as_ref().map(|b| b.label.clone()),
            browser_kind: selected_browser
                .as_ref()
                .map(|b| b.kind.clone())
                .unwrap_or_else(|| "flatpak".into()),
            profile_dir: webapp_profile_path.to_string_lossy().into_owned(),
            profile_exists: webapp_profile_exists,
            target_url: BILIBILI_WEB_TARGET_URL.into(),
            diagnostics_url: webapp_diagnostics_url_for_browser(
                selected_browser.as_ref().map(|b| b.id.as_str()),
            ),
            shortcut: web_shortcut,
            running_now: web_running,
        };

        let storage = SoftwareStorageSummary {
            installer_cache_bytes: dir_size_no_symlinks(&downloads_dir),
            windows_prefix_bytes: dir_size_no_symlinks(&prefix_dir),
            windows_logs_bytes: dir_size_no_symlinks(&logs_dir),
            windows_backups_bytes: dir_size_no_symlinks(&backups_dir),
            webapp_profile_bytes: dir_size_no_symlinks(&webapp_profile_path),
            webapp_cache_bytes: webapp_cache_size_bytes(&webapp_profile_path),
            free_bytes,
            total_bytes,
        };

        let mut warnings: Vec<String> = Vec::new();
        if installer_size_bytes > 0 && !installer_downloaded {
            warnings.push("安装包文件不完整或与本地下载记录不符，请重新下载后再安装。".into());
        }
        if selected_proton
            .as_ref()
            .map(|p| !p.installed)
            .unwrap_or(true)
        {
            warnings.push(match profile.proton_tool_id.as_deref() {
                Some(id) => format!(
                    "已固定的 Proton「{id}」不可用，请安装该版本或在控制台重新选择兼容层。"
                ),
                None => "尚未检测到可用的 Proton，请先在 Steam 中安装 Proton 9/10 或 Proton Experimental。".into(),
            });
        } else if matched_runtime
            .as_ref()
            .is_some_and(|r| r.required_appid.is_some() && !r.installed)
        {
            let rt_name = matched_runtime
                .as_ref()
                .and_then(|r| r.runtime_name.as_deref())
                .unwrap_or("Steam Linux Runtime");
            warnings.push(format!(
                "当前 Proton 依赖的运行容器「{}」尚未安装，请在 Steam 库工具分类中安装该运行时。",
                rt_name
            ));
        }
        if windows_state.installed && !windows_state.fonts_configured {
            warnings.push(
                "尚未确认容器的中文字体文件和替换规则均可用，请检查系统字体并在控制台修复中文字体。"
                    .into(),
            );
        }
        if !webapp_state.available {
            warnings.push(browser_unavailable_message(
                profile.preferred_browser_id.as_deref(),
            ));
        }
        if free_bytes > 0 && free_bytes < 2 * 1024 * 1024 * 1024 {
            warnings.push("当前存储分区剩余空间不足 2 GB，可能影响安装包下载或前缀初始化。".into());
        }

        apps.push(SoftwareAppOverview {
            id: spec.id.into(),
            name: spec.name.into(),
            english_name: spec.english_name.into(),
            category: spec.category.into(),
            official_homepage: spec.official_homepage.into(),
            summary: spec.summary.into(),
            official_source_label: spec.official_source_label.into(),
            roadmap_only: false,
            planned_modes: spec
                .planned_modes
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            profile,
            windows: windows_state,
            webapp: webapp_state,
            storage,
            warnings,
        });
    }

    Ok(SoftwareHubOverview {
        apps,
        proton_tools,
        browsers,
        diagnostics,
        software_root_dir: software_root.to_string_lossy().into_owned(),
        free_bytes,
        total_bytes,
    })
}

/// Download the official Bilibili Windows PC installer (`bili_win-install.exe`) directly from
/// official HTTPS-443 CDN hosts with hop-by-hop redirect validation, breakpoint resume,
/// Windows PE (`MZ` + `PE\0\0`) verification, SHA-256 digesting, and SQLite persistence.
pub fn download_software_installer(
    db: &Database,
    app_id: &str,
    force_redownload: bool,
    update_target: Option<&str>,
) -> CoreResult<SoftwareDownloadResult> {
    let spec = ensure_active_catalog_spec(app_id)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        use std::time::Duration;

        let data_dir = resolve_data_dir();
        let app_dir = software_app_dir_with_data(&data_dir, spec.id);
        let downloads_dir = software_downloads_dir(&app_dir);
        let _operation = SoftwareOperation::begin(downloads_dir.clone())?;

        {
            let mut p = download_progress_lock().lock();
            if p.active {
                return Err(CoreError::InvalidInput(
                    "已有官方安装包下载任务正在进行中，请等待完成".into(),
                ));
            }
            *p = SoftwareDownloadProgress {
                active: true,
                app_id: spec.id.into(),
                stage: "resolving".into(),
                version: None,
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 2.0,
                message: "正在向 Bilibili 官方接口查询最新 PC 客户端版本…".into(),
            };
        }

        let mut active_guard = DownloadProgressActiveGuard::new();

        let finish_err = |err: CoreError| -> CoreError {
            let mut p = download_progress_lock().lock();
            p.active = false;
            p.stage = "error".into();
            p.message = err.to_string();
            err
        };

        if update_target.is_some() && is_software_mode_running(&app_dir, None, "windows") {
            return Err(finish_err(CoreError::InvalidInput(
                "请先退出哔哩哔哩 Windows 客户端和安装程序，再升级".into(),
            )));
        }
        let (api_cdn_url, remote_version) =
            installer_for_download(fetch_bilibili_installer_metadata(), update_target)
                .map_err(&finish_err)?;
        {
            let mut p = download_progress_lock().lock();
            p.version = remote_version.clone();
            p.percent = 5.0;
            p.message = match &remote_version {
                Some(v) => format!("发现官方版本 {}，正在校验 HTTPS CDN 跳转链…", v),
                None => "正在校验 Bilibili 官方 CDN HTTPS 跳转链…".into(),
            };
        }

        let (final_url, total_bytes, etag) =
            resolve_bilibili_cdn_redirect_chain(&api_cdn_url).map_err(&finish_err)?;
        if total_bytes != 0
            && !(MIN_BILIBILI_INSTALLER_BYTES..=MAX_BILIBILI_INSTALLER_BYTES).contains(&total_bytes)
        {
            return Err(finish_err(CoreError::SecurityViolation(
                "官方 CDN 返回的安装包大小超出允许范围".into(),
            )));
        }
        ensure_no_symlink_components_under(&data_dir, &downloads_dir).map_err(&finish_err)?;
        std::fs::create_dir_all(&downloads_dir).map_err(|e| finish_err(e.into()))?;

        let final_path = downloads_dir.join(BILIBILI_INSTALLER_FILENAME);
        let part_path = downloads_dir.join(format!("{}.part", BILIBILI_INSTALLER_FILENAME));
        let part_ver_path = downloads_dir.join(format!("{}.part.ver", BILIBILI_INSTALLER_FILENAME));
        ensure_not_symlink(&final_path).map_err(&finish_err)?;
        ensure_not_symlink(&part_path).map_err(&finish_err)?;
        ensure_not_symlink(&part_ver_path).map_err(&finish_err)?;

        let existing_profile = load_profile_for_app(db, spec.id).map_err(&finish_err)?;

        if !force_redownload
            && remote_version.is_some()
            && remote_version == existing_profile.installer_version
        {
            if let Ok((existing_size, sha256)) =
                verify_cached_installer(&final_path, &existing_profile)
            {
                if (total_bytes == 0 || existing_size == total_bytes)
                    && update_target.map_or(true, |v| matches_upgrade_package(&final_path, v))
                {
                    let final_path_str = final_path.to_string_lossy().into_owned();
                    let done_msg =
                        "版本吻合且 SHA-256 与下载记录一致，已复用本地安装包。".to_string();
                    {
                        let mut p = download_progress_lock().lock();
                        p.active = false;
                        p.stage = "done".into();
                        p.version = remote_version.clone();
                        p.downloaded_bytes = existing_size;
                        p.total_bytes = existing_size;
                        p.percent = 100.0;
                        p.message = done_msg.clone();
                    }
                    active_guard.mark_finished();

                    return Ok(SoftwareDownloadResult {
                        app_id: spec.id.into(),
                        version: remote_version,
                        url: final_url,
                        file_path: final_path_str,
                        sha256,
                        size_bytes: existing_size,
                        reused_cached: true,
                        message: done_msg,
                    });
                }
            }
        }

        let partial = InstallerPartial {
            path: &part_path,
            record: &part_ver_path,
            version: remote_version.as_deref(),
            total: total_bytes,
        };
        let resume_tag = partial
            .prepare(force_redownload, etag.as_deref())
            .map_err(&finish_err)?;

        {
            let mut p = download_progress_lock().lock();
            p.stage = "downloading".into();
            p.total_bytes = total_bytes;
            p.percent = 8.0;
            p.message = "正在直连 Bilibili 官方 CDN 下载客户端安装包…".into();
        }

        let max_filesize_str = MAX_BILIBILI_INSTALLER_BYTES.to_string();
        let mut cmd = host_command("curl");
        configure_installer_transfer(&mut cmd, resume_tag);
        cmd.args([
            "--noproxy",
            "*",
            "--fail",
            "--silent",
            "--show-error",
            "--max-redirs",
            "0",
            "--max-filesize",
            max_filesize_str.as_str(),
            "--proto",
            "=https",
            "--tlsv1.2",
            "--http1.1",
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
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            finish_err(CoreError::CommandFailed(format!(
                "启动 curl 下载官方安装包失败：{}",
                e
            )))
        })?;

        let exit_status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {
                    let cur = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                    let pct = if total_bytes > 0 {
                        ((cur as f64 / total_bytes as f64) * 90.0).clamp(8.0, 92.0)
                    } else {
                        50.0
                    };
                    {
                        let mut p = download_progress_lock().lock();
                        p.downloaded_bytes = cur;
                        p.total_bytes = total_bytes;
                        p.percent = pct;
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

        let mut response = String::new();
        if let Some(mut stdout) = child.stdout.take() {
            let _ = stdout.read_to_string(&mut response);
        }
        let (headers, status) = split_curl_body_and_http_code(&response);
        let http = status.unwrap_or(0);
        let response_tag = strong_etag(headers);
        let valid_response = match resume_tag {
            Some(tag) => http == 206 && response_tag == Some(tag),
            None => http == 200,
        };
        if !exit_status.success() || !valid_response {
            let mut err_s = String::new();
            if let Some(mut se) = child.stderr.take() {
                let _ = se.read_to_string(&mut err_s);
            }
            let can_resume = partial.interrupted(http, resume_tag, response_tag);
            let hint = if can_resume {
                "可重试续传"
            } else {
                "请重新下载"
            };
            return Err(finish_err(CoreError::CommandFailed(format!(
                "官方安装包下载中断（HTTP {:03}，{}，{}）{}",
                http,
                exit_status,
                hint,
                concise_curl_stderr(&err_s)
            ))));
        }

        {
            let mut p = download_progress_lock().lock();
            p.stage = "verifying".into();
            p.percent = 95.0;
            p.message = "下载完成，正在检查 PE 文件并计算本地 SHA-256…".into();
        }

        let verified_size = match validate_windows_pe_binary(
            &part_path,
            MIN_BILIBILI_INSTALLER_BYTES,
            MAX_BILIBILI_INSTALLER_BYTES,
        ) {
            Ok(sz) => {
                if total_bytes > 0 && sz != total_bytes {
                    let _ = partial.discard();
                    return Err(finish_err(CoreError::CommandFailed(format!(
                        "下载文件大小不匹配（实际 {} 字节，预期 {} 字节），已清理损坏分片，请重试",
                        sz, total_bytes
                    ))));
                }
                sz
            }
            Err(e) => {
                let _ = partial.discard();
                return Err(finish_err(e));
            }
        };

        if update_target.is_some_and(|v| !matches_upgrade_package(&part_path, v)) {
            let _ = partial.discard();
            return Err(finish_err(CoreError::InvalidInput(
                "下载的安装包与官方目标版本不一致，已停止升级，请稍后重新检查更新".into(),
            )));
        }
        let sha256 = compute_file_sha256_hex(&part_path).map_err(&finish_err)?;
        ensure_not_symlink(&final_path).map_err(&finish_err)?;
        std::fs::rename(&part_path, &final_path).map_err(|e| finish_err(e.into()))?;
        let _ = std::fs::remove_file(&part_ver_path);

        let final_path_str = final_path.to_string_lossy().into_owned();
        let _ = mutate_profile_for_app(db, spec.id, |p| {
            p.installer_version = remote_version.clone();
            p.installer_sha256 = Some(sha256.clone());
            p.installer_path = Some(final_path_str.clone());
            Ok(())
        })
        .map_err(&finish_err)?;

        let done_msg = format!(
            "已从 Bilibili 官方 CDN 下载（{:.1} MB），已记录本地 SHA-256。",
            verified_size as f64 / (1024.0 * 1024.0)
        );
        {
            let mut p = download_progress_lock().lock();
            p.active = false;
            p.stage = "done".into();
            p.version = remote_version.clone();
            p.downloaded_bytes = verified_size;
            p.total_bytes = verified_size;
            p.percent = 100.0;
            p.message = done_msg.clone();
        }
        active_guard.mark_finished();

        Ok(SoftwareDownloadResult {
            app_id: spec.id.into(),
            version: remote_version,
            url: final_url,
            file_path: final_path_str,
            sha256,
            size_bytes: verified_size,
            reused_cached: false,
            message: done_msg,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, spec, force_redownload, update_target);
        Err(CoreError::UnsupportedPlatform(
            "下载官方 Windows 客户端安装包仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Testable core implementation of `update_software_profile` with explicit `home_dir`/`data_dir` roots.
pub fn update_software_profile_with_roots(
    db: &Database,
    req: SoftwareProfileUpdateReq,
    home_dir: &Path,
    data_dir: &Path,
) -> CoreResult<SoftwareProfile> {
    let spec = ensure_active_catalog_spec(&req.app_id)?;
    let app_dir = software_app_dir_with_data(data_dir, spec.id);
    let prefix_dir = software_prefix_dir(&app_dir);

    let _operation = SoftwareOperation::begin(app_dir.clone())?;
    let refresh_windows = req.proton_tool_id.is_some()
        || req.windows_display.is_some()
        || req.render_mode.is_some()
        || req.enable_in_process_gpu.is_some()
        || req.enable_proton_log.is_some()
        || req.enable_fcitx_xim.is_some()
        || req.detected_exe_path.is_some();
    let refresh_web = req.preferred_browser_id.is_some() || req.webapp_experimental_vaapi.is_some();

    let updated = mutate_profile_for_app(db, spec.id, |p| {
        if let Some(mode) = req.default_mode.as_deref() {
            let trimmed = mode.trim();
            if !matches!(trimmed, "windows" | "webapp") {
                return Err(CoreError::InvalidInput(format!(
                    "不支持的默认启动模式 '{}'（仅支持 windows 或 webapp）",
                    trimmed
                )));
            }
            p.default_mode = trimmed.to_string();
        }
        if let Some(proton_id) = req.proton_tool_id.as_deref() {
            if proton_id.chars().any(|c| c.is_control()) {
                return Err(CoreError::SecurityViolation(
                    "Proton 工具 ID 包含非法控制字符".into(),
                ));
            }
            let trimmed = proton_id.trim();
            p.proton_tool_id = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        if let Some(display) = req.windows_display {
            display.scale_flag()?;
            p.windows_display = display;
        }
        if let Some(rm) = req.render_mode {
            p.render_mode = rm;
        }
        if let Some(v) = req.enable_in_process_gpu {
            p.enable_in_process_gpu = v;
        }
        if let Some(v) = req.enable_proton_log {
            p.enable_proton_log = v;
        }
        if let Some(v) = req.enable_fcitx_xim {
            p.enable_fcitx_xim = v;
        }
        if let Some(browser_id) = req.preferred_browser_id.as_deref() {
            if browser_id.chars().any(|c| c.is_control()) {
                return Err(CoreError::SecurityViolation(
                    "浏览器 ID 包含非法控制字符".into(),
                ));
            }
            let trimmed = browser_id.trim();
            if !trimmed.is_empty()
                && !FLATPAK_BROWSER_SPECS.iter().any(|(id, _)| *id == trimmed)
                && !NATIVE_BROWSER_SPECS.iter().any(|(id, _, _)| *id == trimmed)
            {
                return Err(CoreError::InvalidInput("未知的浏览器，请重新选择".into()));
            }
            p.preferred_browser_id = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        if let Some(v) = req.webapp_experimental_vaapi {
            p.webapp_experimental_vaapi = v;
        }
        if let Some(exe) = req.detected_exe_path.as_deref() {
            if exe.chars().any(|c| c.is_control()) {
                return Err(CoreError::SecurityViolation(
                    "主程序路径包含非法控制字符".into(),
                ));
            }
            let trimmed = exe.trim();
            if trimmed.is_empty() {
                p.detected_exe_path = None;
                p.playback_verified = false;
            } else {
                let (canon_exe, _, _) = validate_exe_path_inside_prefix(trimmed, &prefix_dir)?;
                p.detected_exe_path = Some(canon_exe.to_string_lossy().into_owned());
            }
        }
        if let Some(v) = req.playback_verified {
            p.playback_verified = v;
        }
        Ok(())
    })?;

    let refresh = || -> CoreResult<()> {
        let wrapper = software_wrapper_path(&app_dir);
        if refresh_windows && wrapper.is_file() {
            migrate_legacy_windows_wrapper(data_dir)?;
            match resolve_client_exe(&prefix_dir, &updated) {
                Ok(exe) => {
                    let env = resolve_windows_launch_env_with_roots(home_dir, &updated)?;
                    ensure_windows_wrapper_written(&app_dir, &updated, &env, &exe)?;
                }
                Err(CoreError::NotFound(_)) => {
                    retire_stale_windows_wrapper(home_dir, data_dir, &wrapper)?
                }
                Err(err) => return Err(err),
            }
        }
        if refresh_web {
            let real_home = home_dir == resolve_home_dir();
            let config = if real_home {
                read_xdg_config_home_env()
            } else {
                None
            };
            let current = inspect_shortcut_info_with_roots(
                home_dir,
                data_dir.parent(),
                config.as_deref(),
                BILIBILI_WEB_WM_CLASS,
            );
            if current.menu_exists || current.desktop_exists {
                sync_software_shortcut_with_roots(
                    db,
                    spec.id,
                    "webapp",
                    current.desktop_exists,
                    home_dir,
                    data_dir,
                    data_dir.parent(),
                    config.as_deref(),
                    Path::new("/var/lib/flatpak/app"),
                    real_home,
                    real_home && cfg!(target_os = "linux"),
                )?;
            }
        }
        Ok(())
    };
    refresh().map_err(|err| {
        CoreError::CommandFailed(format!(
            "设置已保存，但无法更新快捷方式。请修复后重新生成快捷方式。{err}"
        ))
    })?;
    Ok(updated)
}

/// Update persistent software profile settings in SQLite (`software_state_v1`) and refresh
/// `launch-windows.sh` if it already exists on disk.
pub fn update_software_profile(
    db: &Database,
    req: SoftwareProfileUpdateReq,
) -> CoreResult<SoftwareProfile> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    update_software_profile_with_roots(db, req, &home, &data_dir)
}

/// Apply host CJK font symlinks and Wine `user.reg` `[Software\\Wine\\Fonts\\Replacements]`
/// into the app's isolated Proton prefix (initializing Proton's `default_pfx` first when needed).
pub fn apply_software_cjk_fonts(db: &Database, app_id: &str) -> CoreResult<SoftwareActionResult> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let app_dir = software_app_dir_with_data(&data_dir, spec.id);
    let prefix_dir = software_prefix_dir(&app_dir);

    let _operation = SoftwareOperation::begin(app_dir.clone())?;
    ensure_no_symlink_components_under(&data_dir, &prefix_dir)?;
    if is_software_mode_running(&app_dir, None, "windows") {
        return Err(CoreError::InvalidInput(
            "请先退出 Windows 客户端和安装程序再配置字体".into(),
        ));
    }
    if !is_proton_prefix_initialized(&prefix_dir) {
        let profile = load_profile_for_app(db, spec.id)?;
        let env = resolve_windows_launch_env_with_roots(&home, &profile)?;
        ensure_proton_prefix_initialized(&prefix_dir, &env)?;
    }

    let diag = collect_host_diagnostics(&home);
    let (sans, serif, font_paths) = host_fonts(&diag)?;

    let (linked, user_reg_path) = apply_cjk_fonts_to_prefix(&prefix_dir, sans, serif, &font_paths)?;

    Ok(SoftwareActionResult {
        app_id: spec.id.into(),
        freed_bytes: 0,
        affected_path: user_reg_path.to_string_lossy().into_owned(),
        message: format!(
            "已完成中文字体映射（新增 {} 个字体软链，微软雅黑/黑体 → {}，宋体 → {}）",
            linked, sans, serif
        ),
    })
}

/// Observe early failures without waiting for the user to exit. A zero exit may
/// hand off to another process (in particular Chromium's single-instance launcher).
#[cfg(any(target_os = "linux", test))]
fn observe_launch(
    mut child: std::process::Child,
    label: &str,
    installer_guard: Option<SoftwareOperation>,
) -> CoreResult<()> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let status = match child.try_wait() {
            Ok(Some(status)) => status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(80));
                continue;
            }
            result => {
                std::thread::spawn(move || {
                    let _guard = installer_guard;
                    let _ = child.wait();
                });
                return result.map(|_| ()).map_err(CoreError::from);
            }
        };
        if !status.success() {
            return Err(CoreError::CommandFailed(format!(
                "{} 启动后立即退出（{}），请检查运行环境或查看日志",
                label, status
            )));
        }
        return Ok(());
    }
}

#[cfg(target_os = "linux")]
fn auto_configure_fonts(prefix: &Path, diag: &SoftwareHostDiagnostics) -> String {
    if prefix_fonts_ready(prefix, diag) {
        return String::new();
    }
    let result = host_fonts(diag)
        .and_then(|(sans, serif, files)| apply_cjk_fonts_to_prefix(prefix, sans, serif, &files));
    match result {
        Ok(_) => String::new(),
        Err(err) => format!("。中文字体未配置成功，{}", err),
    }
}

/// Launch the downloaded official Bilibili Windows installer (`bili_win-install.exe`) inside
/// the isolated Proton prefix via the matched Steam Linux Runtime `_v2-entry-point`.
pub fn launch_software_installer(
    db: &Database,
    app_id: &str,
    update_target: Option<&str>,
) -> CoreResult<SoftwareLaunchResult> {
    let spec = ensure_active_catalog_spec(app_id)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;

        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        let app_dir = software_app_dir_with_data(&data_dir, spec.id);
        let _operation = SoftwareOperation::begin(app_dir.clone())?;
        let _downloads = SoftwareOperation::begin(software_downloads_dir(&app_dir))?;
        ensure_no_symlink_components_under(&data_dir, &software_downloads_dir(&app_dir))?;
        let installer_path = software_downloads_dir(&app_dir).join(BILIBILI_INSTALLER_FILENAME);
        if !installer_path.is_file() {
            return Err(CoreError::NotFound(
                "尚未下载官方安装包，请先点击「一键下载官方 Windows 安装包」".into(),
            ));
        }
        let profile = load_profile_for_app(db, spec.id)?;
        verify_cached_installer(&installer_path, &profile)?;
        let env = resolve_windows_launch_env_with_roots(&home, &profile)?;
        let prefix_dir = software_prefix_dir(&app_dir);
        let logs_dir = software_logs_dir(&app_dir);
        if is_software_mode_running(&app_dir, None, "windows") {
            return Err(CoreError::InvalidInput(
                "请先退出 Windows 客户端和安装程序，再运行安装包".into(),
            ));
        }
        ensure_no_symlink_components_under(&data_dir, &prefix_dir)?;
        if let Some(target) = update_target {
            validate_client_update(&prefix_dir, &profile, &installer_path, target)?;
        } else if let Some(package) = version::from_exe(&installer_path) {
            // Allow reinstalling the same version for repair, but never silently downgrade.
            let installed = resolve_client_exe(&prefix_dir, &profile)
                .ok()
                .and_then(|exe| version::from_exe(&exe));
            if installed.is_some_and(|current| current > package) {
                return Err(CoreError::InvalidInput(
                    "缓存安装包低于当前客户端版本，请重新下载官方安装包".into(),
                ));
            }
        }
        ensure_no_symlink_components_under(&data_dir, &logs_dir)?;
        std::fs::create_dir_all(&prefix_dir)?;
        std::fs::create_dir_all(&logs_dir)?;

        // Ensure Valve Proton initializes `default_pfx` (real `system.reg` + `user.reg`) BEFORE
        // patching CJK font replacements so Proton never skips `copy_pfx()` on first boot!
        ensure_proton_prefix_initialized(&prefix_dir, &env)?;

        let fonts_note = auto_configure_fonts(&prefix_dir, &env.diagnostics);

        let (mut cmd, summary) = if let Some(rt_ep) = &env.runtime.entry_point {
            let mut c = host_command(rt_ep);
            c.arg("--verb=waitforexitandrun")
                .arg("--")
                .arg(&env.proton_bin)
                .arg("waitforexitandrun")
                .arg(&installer_path);
            let s = format!(
                "{} --verb=waitforexitandrun -- {} waitforexitandrun {}",
                rt_ep.display(),
                env.proton_bin.display(),
                installer_path.display()
            );
            (c, s)
        } else {
            let mut c = host_command(&env.proton_bin);
            c.arg("waitforexitandrun").arg(&installer_path);
            let s = format!(
                "{} waitforexitandrun {}",
                env.proton_bin.display(),
                installer_path.display()
            );
            (c, s)
        };

        cmd.env("STEAM_COMPAT_DATA_PATH", &prefix_dir)
            .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &env.steam_root)
            .env("STEAM_COMPAT_APP_ID", "0")
            .env("SteamAppId", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if profile.render_mode == RenderMode::WineD3d {
            cmd.env("PROTON_USE_WINED3D", "1");
        }
        if profile.enable_proton_log {
            cmd.env("PROTON_LOG", "1").env("PROTON_LOG_DIR", &logs_dir);
        }
        if profile.enable_fcitx_xim {
            cmd.env("XMODIFIERS", "@im=fcitx")
                .env("LANG", &env.diagnostics.effective_utf8_locale)
                .env("LC_CTYPE", &env.diagnostics.effective_utf8_locale);
        }

        let child = cmd
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动官方安装包失败：{}", e)))?;
        observe_launch(child, "官方安装程序", Some(_downloads))?;

        let _ = mutate_profile_for_app(db, spec.id, |p| {
            p.last_launch_status = Some("installer_requested".into());
            p.last_launch_at = Some(Utc::now().to_rfc3339());
            Ok(())
        });

        Ok(SoftwareLaunchResult {
            app_id: spec.id.into(),
            mode: "windows_installer".into(),
            command_summary: summary,
            fallback_suggested: false,
            message: match update_target {
                Some(target) => format!(
                    "已启动官方升级向导，请在原安装目录完成 {target} 升级后重新检测版本。{fonts_note}"
                ),
                None => format!(
                    "已向 {} 发送安装请求，请按向导完成安装后点击「重新扫描主程序」{fonts_note}",
                    env.proton_tool.display_name
                ),
            },
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, spec, update_target);
        Err(CoreError::UnsupportedPlatform(
            "通过 Steam Proton 运行官方安装程序仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Rescan the isolated Proton prefix using 5-priority discovery to locate `Bilibili.exe`
/// and auto-update `detected_exe_path` if missing or stale.
pub fn rescan_software_windows_exe(
    db: &Database,
    app_id: &str,
) -> CoreResult<Vec<SoftwareWindowsCandidate>> {
    rescan_software_windows_exe_with_roots(db, app_id, &resolve_home_dir(), &resolve_data_dir())
}

fn rescan_software_windows_exe_with_roots(
    db: &Database,
    app_id: &str,
    home: &Path,
    data_dir: &Path,
) -> CoreResult<Vec<SoftwareWindowsCandidate>> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let app_dir = software_app_dir_with_data(data_dir, spec.id);
    ensure_no_symlink_components_under(data_dir, &app_dir)?;
    let prefix_dir = software_prefix_dir(&app_dir);
    let profile = load_profile_for_app(db, spec.id)?;

    let candidates =
        discover_bilibili_windows_candidates(&prefix_dir, profile.detected_exe_path.as_deref());

    let current_valid = profile
        .detected_exe_path
        .as_deref()
        .map(Path::new)
        .is_some_and(|p| validate_exe_inside_prefix(p, &prefix_dir).is_some());

    if !current_valid {
        let best = candidates.first().map(|c| c.path.clone());
        // v0.9.7 could clear the database before failing to remove the stale wrapper.
        if best != profile.detected_exe_path || software_wrapper_path(&app_dir).is_file() {
            update_software_profile_with_roots(
                db,
                SoftwareProfileUpdateReq {
                    app_id: spec.id.to_string(),
                    detected_exe_path: Some(best.unwrap_or_default()),
                    ..Default::default()
                },
                home,
                data_dir,
            )?;
        }
    }

    Ok(candidates)
}

/// Open a native KDE (`kdialog`) or GTK (`zenity`) file picker starting inside `prefix/pfx/drive_c`
/// so the user can manually choose a Windows `.exe` binary.
pub fn pick_software_exe_path(db: &Database, app_id: &str) -> CoreResult<Option<String>> {
    let spec = ensure_active_catalog_spec(app_id)?;

    #[cfg(target_os = "linux")]
    {
        let data_dir = resolve_data_dir();
        let app_dir = software_app_dir_with_data(&data_dir, spec.id);
        let prefix_dir = software_prefix_dir(&app_dir);
        let drive_c = prefix_dir.join("pfx").join("drive_c");
        let start_dir = if drive_c.is_dir() {
            drive_c
        } else if prefix_dir.is_dir() {
            prefix_dir.clone()
        } else {
            resolve_home_dir()
        };
        let start_str = start_dir.to_string_lossy().into_owned();

        let mut picked_path: Option<String> = None;

        let kd = host_command("kdialog")
            .args([
                "--title",
                "选择哔哩哔哩 Windows 主程序 (.exe) - LinDeck",
                "--getopenfilename",
                &start_str,
                "*.exe *.EXE|Windows 可执行程序 (.exe)",
            ])
            .output();
        match kd {
            Ok(out) if out.status.success() => {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    picked_path = Some(s);
                }
            }
            Ok(out) if out.status.code() == Some(1) => return Ok(None),
            _ => {
                let zn = host_command("zenity")
                    .args([
                        "--file-selection",
                        "--title=选择哔哩哔哩 Windows 主程序 (.exe) - LinDeck",
                        "--file-filter=Windows 可执行程序 (*.exe) | *.exe *.EXE",
                        &format!("--filename={}/", start_str.trim_end_matches('/')),
                    ])
                    .output();
                match zn {
                    Ok(out) if out.status.success() => {
                        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !s.is_empty() {
                            picked_path = Some(s);
                        }
                    }
                    Ok(out) if out.status.code() == Some(1) => return Ok(None),
                    _ => {
                        return Err(CoreError::UnsupportedPlatform(
                            "未检测到系统文件选择器（kdialog / zenity），请先安装或重试自动扫描"
                                .into(),
                        ));
                    }
                }
            }
        }

        let Some(chosen) = picked_path else {
            return Ok(None);
        };

        let (canon_exe, _, _) = validate_exe_path_inside_prefix(&chosen, &prefix_dir)?;
        let canon_str = canon_exe.to_string_lossy().into_owned();

        update_software_profile(
            db,
            SoftwareProfileUpdateReq {
                app_id: spec.id.to_string(),
                detected_exe_path: Some(canon_str.clone()),
                ..Default::default()
            },
        )?;

        Ok(Some(canon_str))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, spec);
        Err(CoreError::UnsupportedPlatform(
            "原生文件选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

/// Regenerate `launch-windows.sh` with the latest profile settings and launch the installed
/// Windows Bilibili client detached (with background child reaping).
pub fn launch_software_windows(
    db: &Database,
    app_id: &str,
    diagnostic_no_sandbox: bool,
) -> CoreResult<SoftwareLaunchResult> {
    let spec = ensure_active_catalog_spec(app_id)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;

        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        let app_dir = software_app_dir_with_data(&data_dir, spec.id);
        let _operation = SoftwareOperation::begin(app_dir.clone())?;
        let prefix_dir = software_prefix_dir(&app_dir);

        let mut profile = load_profile_for_app(db, spec.id)?;
        let exe_path = resolve_client_exe(&prefix_dir, &profile)?;

        let exe_str = exe_path.to_string_lossy().into_owned();
        if profile.detected_exe_path.as_deref() != Some(exe_str.as_str()) {
            profile = mutate_profile_for_app(db, spec.id, |p| {
                p.detected_exe_path = Some(exe_str.clone());
                Ok(())
            })?;
        }

        let env = resolve_windows_launch_env_with_roots(&home, &profile)?;

        ensure_no_symlink_components_under(&data_dir, &prefix_dir)?;
        let already_running = is_software_mode_running(&app_dir, None, "windows");
        if already_running && diagnostic_no_sandbox {
            return Err(CoreError::InvalidInput(
                "请先退出正在运行的 Windows 客户端，再进行单次诊断".into(),
            ));
        }
        let fonts_note = if already_running {
            String::new()
        } else {
            ensure_proton_prefix_initialized(&prefix_dir, &env)?;
            auto_configure_fonts(&prefix_dir, &env.diagnostics)
        };

        let wrapper_path = ensure_windows_wrapper_written(&app_dir, &profile, &env, &exe_path)?;

        // The standalone desktop wrapper is always safe. Only this invocation receives the flag.
        let mut command = host_command(&wrapper_path);
        if diagnostic_no_sandbox {
            command.arg("--no-sandbox");
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                CoreError::CommandFailed(format!(
                    "执行独立启动脚本 {} 失败：{}",
                    wrapper_path.display(),
                    e
                ))
            })?;
        observe_launch(child, "Windows 客户端", None)?;

        let _ = mutate_profile_for_app(db, spec.id, |p| {
            p.last_launch_status = Some("windows_requested".into());
            p.last_launch_at = Some(Utc::now().to_rfc3339());
            Ok(())
        });

        let diagnostic_note = if diagnostic_no_sandbox {
            "（本次关闭沙盒，测试后请完全退出）"
        } else {
            ""
        };

        Ok(SoftwareLaunchResult {
            app_id: spec.id.into(),
            mode: "windows".into(),
            command_summary: wrapper_path.to_string_lossy().into_owned(),
            fallback_suggested: false,
            message: format!(
                "已向 {} 发送 Windows 客户端启动请求{diagnostic_note}，请在客户端确认播放{fonts_note}",
                env.proton_tool.display_name
            ),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, spec, diagnostic_no_sandbox);
        Err(CoreError::UnsupportedPlatform(
            "启动 Windows 客户端模式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Launch Bilibili in an isolated Edge / Chrome / Chromium independent `--app=` window.
pub fn launch_software_webapp(db: &Database, app_id: &str) -> CoreResult<SoftwareLaunchResult> {
    let spec = ensure_active_catalog_spec(app_id)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;

        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        let _operation = SoftwareOperation::begin(software_app_dir_with_data(&data_dir, spec.id))?;
        let profile = load_profile_for_app(db, spec.id)?;
        let browsers = detect_software_browsers_with_roots(
            &home,
            &data_dir,
            Path::new("/var/lib/flatpak/app"),
            true,
        );
        let browser = select_software_browser(&browsers, profile.preferred_browser_id.as_deref())
            .ok_or_else(|| {
            CoreError::NotFound(browser_unavailable_message(
                profile.preferred_browser_id.as_deref(),
            ))
        })?;

        validate_browser_profile(&browser, &home, &data_dir)?;
        std::fs::create_dir_all(&browser.profile_dir)?;
        let (program, args) = build_webapp_launch_args(
            &browser,
            BILIBILI_WEB_TARGET_URL,
            BILIBILI_WEB_WM_CLASS,
            true,
            profile.webapp_experimental_vaapi,
        )?;

        let child = host_command(&program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动 WebApp 窗口失败：{}", e)))?;
        observe_launch(child, "WebApp", None)?;

        let _ = mutate_profile_for_app(db, spec.id, |p| {
            p.last_launch_status = Some("webapp_requested".into());
            p.last_launch_at = Some(Utc::now().to_rfc3339());
            Ok(())
        });

        let summary = format!("{} {}", program, args.join(" "));
        Ok(SoftwareLaunchResult {
            app_id: spec.id.into(),
            mode: "webapp".into(),
            command_summary: summary,
            fallback_suggested: false,
            message: format!("已向 {} 发送哔哩哔哩独立窗口启动请求", browser.label),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, spec);
        Err(CoreError::UnsupportedPlatform(
            "启动 WebApp 独立窗口模式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Launch a normal browser window sharing the EXACT SAME `--user-data-dir` to `edge://media-internals`
/// (or `chrome://media-internals`) so the user can inspect hardware video decoding status.
pub fn launch_software_webapp_diagnostics(
    db: &Database,
    app_id: &str,
) -> CoreResult<SoftwareLaunchResult> {
    let spec = ensure_active_catalog_spec(app_id)?;

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;

        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        let _operation = SoftwareOperation::begin(software_app_dir_with_data(&data_dir, spec.id))?;
        let profile = load_profile_for_app(db, spec.id)?;
        let browsers = detect_software_browsers_with_roots(
            &home,
            &data_dir,
            Path::new("/var/lib/flatpak/app"),
            true,
        );
        let browser = select_software_browser(&browsers, profile.preferred_browser_id.as_deref())
            .ok_or_else(|| {
            CoreError::NotFound(browser_unavailable_message(
                profile.preferred_browser_id.as_deref(),
            ))
        })?;

        validate_browser_profile(&browser, &home, &data_dir)?;
        std::fs::create_dir_all(&browser.profile_dir)?;
        let diag_url = webapp_diagnostics_url_for_browser(Some(&browser.id));
        let (program, args) = build_webapp_launch_args(
            &browser,
            &diag_url,
            BILIBILI_WEB_WM_CLASS,
            false,
            profile.webapp_experimental_vaapi,
        )?;

        let child = host_command(&program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动硬解诊断窗口失败：{}", e)))?;
        observe_launch(child, "硬解诊断窗口", None)?;

        let summary = format!("{} {}", program, args.join(" "));
        Ok(SoftwareLaunchResult {
            app_id: spec.id.into(),
            mode: "webapp_diagnostics".into(),
            command_summary: summary,
            fallback_suggested: false,
            message: format!(
                "已请求 {} 在隔离配置中打开硬解诊断页 {}",
                browser.label, diag_url
            ),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, spec);
        Err(CoreError::UnsupportedPlatform(
            "打开 WebApp 硬解诊断窗口仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Create or update structured `.desktop` shortcuts in `~/.local/share/applications/` and optionally
/// on the user's localized Desktop directory (plus scalable SVG icon & `gio` trust).
pub fn sync_software_shortcut(
    db: &Database,
    app_id: &str,
    mode: &str,
    create_desktop: bool,
) -> CoreResult<SoftwareShortcutInfo> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let data_dir = resolve_data_dir();
        let xdg_data = read_xdg_data_home_env();
        let xdg_config = read_xdg_config_home_env();
        let spec = ensure_active_catalog_spec(app_id)?;
        let _operation = SoftwareOperation::begin(software_app_dir_with_data(&data_dir, spec.id))?;
        sync_software_shortcut_with_roots(
            db,
            app_id,
            mode,
            create_desktop,
            &home,
            &data_dir,
            xdg_data.as_deref(),
            xdg_config.as_deref(),
            Path::new("/var/lib/flatpak/app"),
            true,
            true,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, app_id, mode, create_desktop);
        Err(CoreError::UnsupportedPlatform(
            "创建桌面与应用菜单快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Remove `.desktop` shortcuts (and SVG icon) for the specified mode (`"windows"` or `"webapp"`).
pub fn remove_software_shortcut(
    db: &Database,
    app_id: &str,
    mode: &str,
) -> CoreResult<SoftwareActionResult> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let wm_class = match mode.trim() {
        "windows" => BILIBILI_WIN_WM_CLASS,
        "webapp" => BILIBILI_WEB_WM_CLASS,
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的快捷方式模式 '{}'（仅支持 windows 或 webapp）",
                other
            )));
        }
    };

    let home = resolve_home_dir();
    let xdg_data = read_xdg_data_home_env();
    let xdg_config = read_xdg_config_home_env();
    let (menu_path, _, _) =
        shortcut_paths_for_wm_class(&home, xdg_data.as_deref(), xdg_config.as_deref(), wm_class);

    let _ = db;
    let _operation =
        SoftwareOperation::begin(software_app_dir_with_data(&resolve_data_dir(), spec.id))?;
    let (freed, removed_any) = remove_shortcut_files_for_wm_class(
        &home,
        xdg_data.as_deref(),
        xdg_config.as_deref(),
        wm_class,
        cfg!(target_os = "linux"),
        None,
    )?;

    Ok(SoftwareActionResult {
        app_id: spec.id.into(),
        freed_bytes: freed,
        affected_path: menu_path.to_string_lossy().into_owned(),
        message: if removed_any {
            format!("已移除 {} 模式桌面与开始菜单快捷方式", mode)
        } else {
            format!("当前未找到 {} 模式的快捷方式文件", mode)
        },
    })
}

/// Clear installer cache (`"installer"`) or isolated WebApp cache subdirectories (`"webapp"`).
pub fn clear_software_cache(
    db: &Database,
    app_id: &str,
    target: &str,
    expected_profile_dir: Option<&str>,
) -> CoreResult<SoftwareActionResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    clear_software_cache_with_roots(
        db,
        app_id,
        target,
        &home,
        &data_dir,
        Path::new("/var/lib/flatpak/app"),
        cfg!(target_os = "linux"),
        expected_profile_dir,
    )
}

/// Backup `system.reg`, `user.reg`, and `profile.json` into `backups/prefix-<timestamp>/`.
pub fn backup_software_prefix(db: &Database, app_id: &str) -> CoreResult<SoftwareActionResult> {
    backup_software_prefix_with_data(db, app_id, &resolve_data_dir())
}

fn backup_software_prefix_with_data(
    db: &Database,
    app_id: &str,
    data_dir: &Path,
) -> CoreResult<SoftwareActionResult> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let app_dir = software_app_dir_with_data(data_dir, spec.id);
    let _operation = SoftwareOperation::begin(app_dir.clone())?;
    let prefix = software_prefix_dir(&app_dir);
    ensure_no_symlink_components_under(data_dir, &prefix)?;
    if !is_proton_prefix_initialized(&prefix) || is_software_mode_running(&app_dir, None, "windows")
    {
        return Err(CoreError::InvalidInput(
            "备份需要已初始化且已退出的 Windows 前缀".into(),
        ));
    }
    let backups_root = software_backups_dir(&app_dir);
    ensure_no_symlink_components_under(data_dir, &backups_root)?;
    std::fs::create_dir_all(&backups_root)?;
    let profile = load_profile_for_app(db, spec.id)?;
    let profile_json = serde_json::to_vec_pretty(&profile)?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S-%f").to_string();
    let backup_dir = backups_root.join(format!("prefix-{}", stamp));
    let staging = backups_root.join(format!(".prefix-{}.tmp", stamp));
    std::fs::create_dir(&staging)?;
    let save = || -> CoreResult<()> {
        for name in ["system.reg", "user.reg"] {
            let source = prefix.join("pfx").join(name);
            ensure_not_symlink(&source)?;
            std::fs::copy(source, staging.join(name))?;
        }
        atomic_write_file_no_backup(&staging.join("profile.json"), &profile_json, 0o600)?;
        std::fs::rename(&staging, &backup_dir)?;
        Ok(())
    };
    if let Err(err) = save() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }

    Ok(SoftwareActionResult {
        app_id: spec.id.into(),
        freed_bytes: 0,
        affected_path: backup_dir.to_string_lossy().into_owned(),
        message: format!(
            "已备份 system.reg、user.reg 和 profile.json 至 {}",
            backup_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("backups")
        ),
    })
}

/// Reset ONLY the isolated Windows Proton prefix (`prefix/` + `launch-windows.sh`),
/// leaving WebApp mode, installer cache, and backups 100% untouched.
pub fn reset_software_windows_prefix(
    db: &Database,
    app_id: &str,
    confirmed: bool,
) -> CoreResult<SoftwareActionResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    reset_software_windows_prefix_with_roots(db, app_id, confirmed, &home, &data_dir)
}

/// Independently uninstall ONLY `"windows"` OR ONLY `"webapp"` mode after explicit confirmation.
pub fn uninstall_software_mode(
    db: &Database,
    app_id: &str,
    mode: &str,
    confirmed: bool,
    expected_profile_dir: Option<&str>,
) -> CoreResult<SoftwareActionResult> {
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let xdg_data = read_xdg_data_home_env();
    let xdg_config = read_xdg_config_home_env();
    uninstall_software_mode_with_roots(
        db,
        app_id,
        mode,
        confirmed,
        &home,
        &data_dir,
        xdg_data.as_deref(),
        xdg_config.as_deref(),
        Path::new("/var/lib/flatpak/app"),
        cfg!(target_os = "linux"),
        cfg!(target_os = "linux"),
        expected_profile_dir,
    )
}

/// Open a managed software folder (`"root" | "prefix" | "downloads" | "logs" | "backups" | "webapp"`)
/// via `xdg-open` detached and reaped.
pub fn open_software_folder(db: &Database, app_id: &str, kind: &str) -> CoreResult<String> {
    let spec = ensure_active_catalog_spec(app_id)?;
    let home = resolve_home_dir();
    let data_dir = resolve_data_dir();
    let app_dir = software_app_dir_with_data(&data_dir, spec.id);

    let target_dir = match kind.trim() {
        "root" => app_dir,
        "prefix" => {
            let prefix = software_prefix_dir(&app_dir);
            ensure_no_symlink_components_under(&data_dir, &prefix)?;
            if !prefix.is_dir() {
                return Err(CoreError::NotFound(
                    "尚未创建 Windows 前缀，请先运行安装程序".into(),
                ));
            }
            prefix
        }
        "downloads" => software_downloads_dir(&app_dir),
        "logs" => software_logs_dir(&app_dir),
        "backups" => software_backups_dir(&app_dir),
        "webapp" => {
            let profile = load_profile_for_app(db, spec.id)?;
            let browsers = detect_software_browsers_with_roots(
                &home,
                &data_dir,
                Path::new("/var/lib/flatpak/app"),
                cfg!(target_os = "linux"),
            );
            resolve_active_webapp_profile_path(&profile, &browsers, &home)
        }
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的目录类型 '{}'（仅支持 root / prefix / downloads / logs / backups / webapp）",
                other
            )));
        }
    };

    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        std::fs::create_dir_all(&target_dir)?;
        let target_str = target_dir.to_string_lossy().into_owned();
        let child = host_command("xdg-open")
            .arg(&target_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("调用 xdg-open 打开目录失败：{}", e)))?;
        reap_child_process(child);
        Ok(target_str)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = target_dir;
        Err(CoreError::UnsupportedPlatform(
            "打开本地目录仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

// ==================== Comprehensive Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_sw_{}_{}", label, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn build_synthetic_pe(total_size: usize, pe_offset: u32) -> Vec<u8> {
        let mut buf = vec![0u8; total_size];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[60..64].copy_from_slice(&pe_offset.to_le_bytes());
        let off = pe_offset as usize;
        buf[off..off + 4].copy_from_slice(b"PE\0\0");
        buf
    }

    #[test]
    fn launch_detects_immediate_failure_but_accepts_clean_handoff() {
        for code in [7, 0] {
            #[cfg(windows)]
            let child = crate::core::host_cmd::host_command("cmd.exe")
                .args(["/D", "/C", &format!("exit {code}")])
                .spawn()
                .unwrap();
            #[cfg(not(windows))]
            let child = crate::core::host_cmd::host_command("sh")
                .args(["-c", &format!("exit {code}")])
                .spawn()
                .unwrap();
            assert_eq!(observe_launch(child, "测试启动", None).is_ok(), code == 0);
        }
    }

    #[test]
    fn registry_unescape_handles_literal_multibyte_paths() {
        for raw in [
            r#""C:\\哔哩哔哩\\客户端.exe""#,
            r#"STR(2):"C:\\哔哩哔哩\\客户端.exe""#,
        ] {
            assert_eq!(unescape_wine_reg_value(raw), r"C:\哔哩哔哩\客户端.exe");
        }
        assert_eq!(unescape_wine_reg_value("哔哩哔哩"), "哔哩哔哩");
    }

    #[test]
    fn installer_requires_a_matching_download_digest_even_for_same_size_pe() {
        let root = make_temp_dir("installer");
        let path = root.join(BILIBILI_INSTALLER_FILENAME);
        let mut bytes = build_synthetic_pe(MIN_BILIBILI_INSTALLER_BYTES as usize, 128);
        std::fs::write(&path, &bytes).unwrap();
        let mut profile = default_profile_for_app(BILIBILI_APP_ID);
        assert!(verify_cached_installer(&path, &profile).is_err());
        profile.installer_sha256 = Some(compute_file_sha256_hex(&path).unwrap());
        assert!(verify_cached_installer(&path, &profile).is_ok());
        bytes[1024] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(verify_cached_installer(&path, &profile).is_err());
        bytes.fill(0);
        std::fs::write(&path, &bytes).unwrap();
        profile.installer_sha256 = Some(compute_file_sha256_hex(&path).unwrap());
        assert!(verify_cached_installer(&path, &profile).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hub_digest_cache_is_display_only_and_checks_file_and_profile_changes() {
        let root = make_temp_dir("display_digest");
        let path = root.join(BILIBILI_INSTALLER_FILENAME);
        let mut bytes = build_synthetic_pe(MIN_BILIBILI_INSTALLER_BYTES as usize, 128);
        std::fs::write(&path, &bytes).unwrap();
        let mut profile = default_profile_for_app(BILIBILI_APP_ID);
        let mut cache = InstallerDisplayCache::default();
        assert!(!cache.matches(&path, &profile));
        let digest = compute_file_sha256_hex(&path).unwrap();
        profile.installer_sha256 = Some(digest.clone());
        assert!(cache.matches(&path, &profile));
        assert!(cache.matches(&path, &profile));
        profile.installer_sha256 = Some("0".repeat(64));
        assert!(!cache.matches(&path, &profile));
        profile.installer_sha256 = Some(digest.clone());

        bytes[1024] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
            .unwrap();
        assert!(
            !cache.matches(&path, &profile),
            "same size, different timestamp"
        );
        // Simulate an undetectable metadata collision. Only display can hit the
        // cached digest. Neither reuse nor execution can use it.
        cache.last = Some((InstallerStamp::read(&path).unwrap(), digest));
        assert!(cache.matches(&path, &profile));
        assert!(verify_cached_installer(&path, &profile).is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(!cache.matches(&path, &profile));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_verified_resumes_send_if_match_and_keep_intact_partials_on_http_000() {
        let root = make_temp_dir("resume");
        let partial = InstallerPartial {
            path: &root.join("installer.part"),
            record: &root.join("installer.part.ver"),
            version: Some("1.0"),
            total: 100,
        };
        let args = |resume| {
            let mut cmd = crate::core::host_cmd::host_command("curl");
            configure_installer_transfer(&mut cmd, resume);
            cmd.get_args()
                .map(|s| s.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let probe = Some("\"probe\"");
        let actual = Some("\"actual\"");
        let first = partial.prepare(false, probe).unwrap();
        assert_eq!(first, None);
        assert!(!args(first)
            .iter()
            .any(|a| a.contains("If-Match") || a == "--continue-at"));
        std::fs::write(partial.path, b"first").unwrap();
        assert!(partial.interrupted(200, first, actual));
        assert!(partial.matches(actual.unwrap()));
        assert!(!partial.matches(probe.unwrap()));
        let saved = std::fs::read(partial.record).unwrap();

        let resume = partial.prepare(false, actual).unwrap();
        assert_eq!(resume, actual);
        assert!(args(resume).contains(&"If-Match: \"actual\"".to_string()));
        assert!(args(resume).contains(&"--continue-at".to_string()));
        assert!(partial.interrupted(0, resume, None));
        assert_eq!(std::fs::read(partial.path).unwrap(), b"first");
        assert_eq!(std::fs::read(partial.record).unwrap(), saved);
        assert_eq!(partial.prepare(false, actual).unwrap(), actual);
        std::fs::write(partial.path, b"first-more").unwrap();
        assert!(partial.interrupted(206, resume, actual));
        assert!(partial.matches(actual.unwrap()));
        let forced = partial.prepare(true, actual).unwrap();
        assert_eq!(forced, None);
        assert!(!args(forced)
            .iter()
            .any(|a| a.contains("If-Match") || a == "--continue-at"));
        assert!(!partial.path.exists() && !partial.record.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn never_resume_changed_bytes_or_unconfirmed_responses() {
        let root = make_temp_dir("bad_resume");
        let partial = InstallerPartial {
            path: &root.join("installer.part"),
            record: &root.join("installer.part.ver"),
            version: Some("1.0"),
            total: 100,
        };
        let tag = Some("\"a\"");
        for (code, response) in [(0, None), (412, None), (206, Some("\"b\"")), (200, tag)] {
            std::fs::write(partial.path, b"first").unwrap();
            assert!(partial.interrupted(200, None, tag));
            let resume = partial.prepare(false, tag).unwrap();
            if code == 0 {
                std::fs::write(partial.path, b"other").unwrap();
            }
            assert!(!partial.interrupted(code, resume, response));
            assert!(!partial.path.exists() && !partial.record.exists());
        }
        std::fs::write(partial.path, b"first").unwrap();
        assert!(!partial.interrupted(200, None, None));
        assert!(!partial.path.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn partial_download_requires_strong_identity_and_blocks_cleanup() {
        let root = make_temp_dir("partial");
        let db = Database::open(&root.join("db")).unwrap();
        let dir = software_downloads_dir(&software_app_dir_with_data(&root, BILIBILI_APP_ID));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("bili_win-install.exe.part");
        std::fs::write(&part, b"first").unwrap();
        assert_eq!(strong_etag("ETag: W/\"weak\""), None);
        let tag = strong_etag("HTTP/1.1 206\r\nETag: \"strong\"\r\n");
        let current = || partial_identity(&part, Some("1.0"), 100, tag);
        let original = current().unwrap();
        assert!(partial_identity(&part, None, 100, tag).is_none());
        assert!(partial_identity(&part, Some("1.0"), 100, None).is_none());
        std::fs::write(&part, b"other").unwrap();
        assert_ne!(current().unwrap(), original);

        let guard = SoftwareOperation::begin(dir).unwrap();
        let clear = || {
            clear_software_cache_with_roots(
                &db,
                BILIBILI_APP_ID,
                "installer",
                &root,
                &root,
                &root,
                false,
                None,
            )
        };
        assert!(clear().is_err());
        assert!(uninstall_software_mode_with_roots(
            &db,
            BILIBILI_APP_ID,
            "windows",
            true,
            &root,
            &root,
            None,
            None,
            &root,
            false,
            false,
            None,
        )
        .is_err());
        assert!(part.exists());
        drop(guard);
        clear().unwrap();
        assert!(!part.exists());
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    // Tiny PE containing only the resource tree used by the Windows product version.
    fn client_pe(major: u16, minor: u16, patch: u16) -> Vec<u8> {
        let mut pe = build_synthetic_pe(1024, 128);
        pe[134..136].copy_from_slice(&1u16.to_le_bytes());
        let section = &mut pe[152..192];
        section[..8].copy_from_slice(b".rsrc\0\0\0");
        section[12..16].copy_from_slice(&0x1000u32.to_le_bytes());
        section[16..20].copy_from_slice(&512u32.to_le_bytes());
        section[20..24].copy_from_slice(&512u32.to_le_bytes());

        let data = &mut pe[512..];
        for (dir, id, next) in [
            (0, 16u32, 0x80000018u32),
            (24, 1, 0x80000030),
            (48, 1033, 72),
        ] {
            data[dir + 14] = 1;
            data[dir + 16..dir + 20].copy_from_slice(&id.to_le_bytes());
            data[dir + 20..dir + 24].copy_from_slice(&next.to_le_bytes());
        }
        data[72..76].copy_from_slice(&0x1060u32.to_le_bytes());
        data[76] = 92;
        let block = &mut data[96..];
        block[0] = 92;
        block[2] = 52;
        for (i, ch) in "VS_VERSION_INFO".bytes().enumerate() {
            block[6 + 2 * i] = ch;
        }
        block[40..44].copy_from_slice(&0xfeef04bdu32.to_le_bytes());
        block[56..58].copy_from_slice(&minor.to_le_bytes());
        block[58..60].copy_from_slice(&major.to_le_bytes());
        block[60..62].copy_from_slice(&5347u16.to_le_bytes());
        block[62..64].copy_from_slice(&patch.to_le_bytes());
        pe
    }

    #[test]
    fn reads_product_version_without_using_the_cached_installer_version() {
        let dir = make_temp_dir("product_version");
        let path = dir.join("哔哩哔哩.exe");
        let mut bytes = client_pe(1, 21, 2);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(version::from_exe(&path), Some([1, 21, 2]));
        assert_eq!(version::release("v1.21.2.5347"), version::from_exe(&path));
        assert!(version::release("1.9.9") < version::release("1.10.0"));
        for invalid in ["", "1.2", "1.21.2-beta", "1.21.2.x", "65536.1.2", "0.0.0"] {
            assert_eq!(version::release(invalid), None);
        }
        // Corrupt the directory entry, the version key, the data length and the section size.
        for offset in [512 + 20, 512 + 96 + 6, 512 + 76, 152 + 16] {
            let mut damaged = bytes.clone();
            damaged[offset..offset + 4].fill(0xff);
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(version::from_exe(&path), None);
        }
        bytes.truncate(600);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(version::from_exe(&path), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn update_requires_the_selected_official_release_even_if_fallback_is_available() {
        let offline = || Err(CoreError::CommandFailed("offline".into()));
        let feed = |v: &str| Ok(("https://dl.hdslb.com/a.exe".into(), Some(v.to_owned())));
        let selected = Some("1.21.2");
        assert_eq!(
            installer_for_download(offline(), None).unwrap(),
            (BILIBILI_FALLBACK_INSTALLER_URL.into(), None)
        );
        assert!(installer_for_download(offline(), selected).is_err());
        assert!(installer_for_download(feed("1.21.3"), selected).is_err());
        assert!(installer_for_download(feed("unknown"), Some("unknown")).is_err());
        assert!(installer_for_download(feed("1.21.2"), selected).is_ok());
        assert!(check_software_update("unknown").is_err());
    }

    #[test]
    fn upgrade_rechecks_the_installed_exe_and_cached_package_before_launch() {
        let dir = make_temp_dir("upgrade");
        let prefix = dir.join("prefix");
        std::fs::create_dir_all(&prefix).unwrap();
        let client = prefix.join("哔哩哔哩.exe");
        let installer = dir.join(BILIBILI_INSTALLER_FILENAME);
        let mut profile = default_profile_for_app(BILIBILI_APP_ID);
        profile.detected_exe_path = Some(client.to_string_lossy().into_owned());
        let target = "1.21.2";
        let check = |p: &SoftwareProfile| validate_client_update(&prefix, p, &installer, target);
        std::fs::write(&client, client_pe(1, 9, 0)).unwrap();
        std::fs::write(&installer, client_pe(1, 21, 2)).unwrap();
        assert!(check(&profile).is_err());
        profile.installer_version = Some(target.into());
        assert!(check(&profile).is_ok());
        assert!(matches_upgrade_package(&installer, target));
        assert!(!matches_upgrade_package(&client, target));
        // Launching or cancelling the installer does not change the detected version.
        assert_eq!(version::from_exe(&client), Some([1, 9, 0]));
        std::fs::write(&installer, client_pe(1, 21, 1)).unwrap();
        assert!(check(&profile).is_err());
        std::fs::write(&installer, client_pe(1, 21, 2)).unwrap();
        for local in [
            client_pe(1, 21, 2),
            client_pe(1, 22, 0),
            build_synthetic_pe(1024, 128),
        ] {
            std::fs::write(&client, local).unwrap();
            assert!(check(&profile).is_err());
        }
        std::fs::remove_file(&client).unwrap();
        assert!(check(&profile).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Queries the public Bilibili PC version feed without downloading an installer"]
    fn live_bilibili_client_update_check() {
        let latest = check_software_update(BILIBILI_APP_ID).expect("official release");
        println!("Bilibili PC release: {latest}");
        assert!(version::release(&latest).is_some());
    }

    #[test]
    fn validates_bilibili_version_api_json_and_https_443_allowlist() {
        let sample_json = r#"{
            "code": 0,
            "message": "0",
            "data": {
                "sole_cdn_url": "https://dl.hdslb.com/mobile/fixed/bili_win/bili_win-install.exe?v=1.16.2"
            }
        }"#;
        let (url, ver) = parse_bilibili_version_api_json(sample_json).expect("valid api json");
        assert_eq!(
            url,
            "https://dl.hdslb.com/mobile/fixed/bili_win/bili_win-install.exe?v=1.16.2"
        );
        assert_eq!(ver.as_deref(), Some("1.16.2"));

        // Allowlisted HTTPS-443 hosts
        assert!(validate_bilibili_version_api_url(BILIBILI_VERSION_API_URL).is_ok());
        assert!(validate_bilibili_cdn_url("https://dl.hdslb.com/a/bili_win-install.exe").is_ok());
        assert!(validate_bilibili_cdn_url("https://dl.hdslb.com:443/a/b.exe").is_ok());
        assert!(validate_bilibili_cdn_url("https://s1.hdslb.com/x.exe").is_ok());
        assert!(validate_bilibili_cdn_url("https://upos-sz-mirror.bilivideo.com/x.exe").is_ok());
        assert!(validate_bilibili_cdn_url("https://cdn.bilivideo.cn/x.exe").is_ok());

        // Reject http://, @ userinfo, custom ports, spoofed suffix, non-Bilibili hosts
        assert!(validate_bilibili_cdn_url("http://dl.hdslb.com/a/b.exe").is_err());
        assert!(validate_bilibili_cdn_url("https://user@dl.hdslb.com/a/b.exe").is_err());
        assert!(validate_bilibili_cdn_url("https://dl.hdslb.com@evil.com/a/b.exe").is_err());
        assert!(validate_bilibili_cdn_url("https://dl.hdslb.com:8443/a/b.exe").is_err());
        assert!(validate_bilibili_cdn_url("https://evilhdslb.com/a/b.exe").is_err());
        assert!(validate_bilibili_cdn_url("https://example.com/bili_win-install.exe").is_err());

        // Reject API JSON pointing to an untrusted host
        let evil_json =
            r#"{"code":0,"data":{"sole_cdn_url":"https://evil.example.com/fake.exe?v=1.0"}}"#;
        assert!(parse_bilibili_version_api_json(evil_json).is_err());
    }

    #[test]
    fn validates_windows_pe_mz_and_pe_signature() {
        let dir = make_temp_dir("pe");

        // Valid synthetic PE
        let good_pe = dir.join("valid.exe");
        std::fs::write(&good_pe, build_synthetic_pe(4096, 0x80)).expect("write pe");
        let sz = validate_windows_pe_binary(&good_pe, 1024, 1024 * 1024).expect("valid pe");
        assert_eq!(sz, 4096);

        // Reject undersized PE
        assert!(validate_windows_pe_binary(
            &good_pe,
            MIN_BILIBILI_INSTALLER_BYTES,
            MAX_BILIBILI_INSTALLER_BYTES
        )
        .is_err());

        // Reject Linux ELF binary
        let elf = dir.join("fake.elf");
        let mut elf_bytes = vec![0u8; 4096];
        elf_bytes[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        std::fs::write(&elf, &elf_bytes).expect("write elf");
        assert!(validate_windows_pe_binary(&elf, 1024, 1024 * 1024).is_err());

        // Reject truncated file (< 64 bytes)
        let trunc = dir.join("trunc.exe");
        std::fs::write(&trunc, b"MZ\x90\x00").expect("write trunc");
        assert!(validate_windows_pe_binary(&trunc, 1, 1024 * 1024).is_err());

        // Reject MZ with corrupt PE signature at e_lfanew
        let bad_sig = dir.join("bad_sig.exe");
        let mut bad = build_synthetic_pe(4096, 0x80);
        bad[0x80..0x84].copy_from_slice(b"NE\0\0");
        std::fs::write(&bad_sig, &bad).expect("write bad_sig");
        assert!(validate_windows_pe_binary(&bad_sig, 1024, 1024 * 1024).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn automatic_proton_skips_missing_required_runtime_but_honors_pins() {
        let root = make_temp_dir("proton_priority");
        let tools = ["proton_9", "proton_10"].map(|id| {
            let dir = root.join(id);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("proton"), "").unwrap();
            ProtonToolOption {
                tool_id: id.into(),
                install_path: Some(dir.to_string_lossy().into_owned()),
                installed: true,
                ..Default::default()
            }
        });
        assert!(!resolve_proton_runtime(&root, &[]).installed);
        std::fs::write(
            root.join("proton_9/toolmanifest.vdf"),
            r#""manifest" { "require_tool_appid" "1391110" }"#,
        )
        .unwrap();
        let auto = select_proton_tool_for_software(&tools, None, &[]).unwrap();
        assert_eq!(auto.tool_id, "proton_10");
        let pinned = select_proton_tool_for_software(&tools, Some("proton_9"), &[]).unwrap();
        assert_eq!(pinned.tool_id, "proton_9");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parses_toolmanifest_and_resolves_soldier_sniper_and_slr4_runtimes() {
        let root = make_temp_dir("runtime");
        let lib = root.join("steam_lib");
        let steamapps = lib.join("steamapps");
        std::fs::create_dir_all(&steamapps).unwrap();

        // Install Soldier (1391110), Sniper (1628350), and custom SLR4 (2999999)
        for (appid, name, folder) in [
            (
                SLR_SOLDIER_APPID,
                "Steam Linux Runtime 2.0 (soldier)",
                "SteamLinuxRuntime_soldier",
            ),
            (
                SLR_SNIPER_APPID,
                "Steam Linux Runtime 3.0 (sniper)",
                "SteamLinuxRuntime_sniper",
            ),
            (
                2_999_999u64,
                "Steam Linux Runtime 4.0 (slr4)",
                "SteamLinuxRuntime_slr4",
            ),
        ] {
            let acf = format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{folder}\"\n}}\n"
            );
            std::fs::write(steamapps.join(format!("appmanifest_{}.acf", appid)), acf).unwrap();
            let ep = steamapps
                .join("common")
                .join(folder)
                .join("_v2-entry-point");
            std::fs::create_dir_all(ep.parent().unwrap()).unwrap();
            std::fs::write(&ep, b"#!/bin/sh\n").unwrap();
        }

        // Case 1: Soldier Proton
        let p_soldier = root.join("proton_soldier");
        std::fs::create_dir_all(&p_soldier).unwrap();
        std::fs::write(
            p_soldier.join("toolmanifest.vdf"),
            "\"manifest\"\n{\n  \"version\" \"2\"\n  \"require_tool_appid\" \"1391110\"\n}\n",
        )
        .unwrap();
        let rt_soldier = resolve_proton_runtime(&p_soldier, &[lib.clone()]);
        assert!(rt_soldier.installed);
        assert_eq!(rt_soldier.required_appid, Some(SLR_SOLDIER_APPID));
        assert!(rt_soldier
            .entry_point
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .contains("SteamLinuxRuntime_soldier"));

        // Case 2: Sniper Proton
        let p_sniper = root.join("proton_sniper");
        std::fs::create_dir_all(&p_sniper).unwrap();
        std::fs::write(
            p_sniper.join("toolmanifest.vdf"),
            "\"manifest\"\n{\n  \"require_tool_appid\" \"1628350\"\n}\n",
        )
        .unwrap();
        let rt_sniper = resolve_proton_runtime(&p_sniper, &[lib.clone()]);
        assert!(rt_sniper.installed);
        assert_eq!(rt_sniper.required_appid, Some(SLR_SNIPER_APPID));
        assert!(rt_sniper
            .entry_point
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .contains("SteamLinuxRuntime_sniper"));

        // Case 3: Future SLR4 Proton
        let p_slr4 = root.join("proton_slr4");
        std::fs::create_dir_all(&p_slr4).unwrap();
        std::fs::write(
            p_slr4.join("toolmanifest.vdf"),
            "\"manifest\"\n{\n  \"require_tool_appid\" \"2999999\"\n}\n",
        )
        .unwrap();
        let rt_slr4 = resolve_proton_runtime(&p_slr4, &[lib.clone()]);
        assert!(rt_slr4.installed);
        assert_eq!(rt_slr4.required_appid, Some(2_999_999));
        assert!(rt_slr4
            .entry_point
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .contains("SteamLinuxRuntime_slr4"));

        // Case 4: Missing required runtime must NOT silently fall back to Sniper!
        let p_missing = root.join("proton_missing_rt");
        std::fs::create_dir_all(&p_missing).unwrap();
        std::fs::write(
            p_missing.join("toolmanifest.vdf"),
            "\"manifest\"\n{\n  \"require_tool_appid\" \"9876543\"\n}\n",
        )
        .unwrap();
        let rt_missing = resolve_proton_runtime(&p_missing, &[lib.clone()]);
        assert!(!rt_missing.installed);
        assert!(rt_missing.entry_point.is_none());

        // Case 5: Pinned proton_tool_id NEVER auto-rotates away even when higher-priority Proton exists
        let tools = vec![
            ProtonToolOption {
                tool_id: "proton_9".into(),
                display_name: "Proton 9.0".into(),
                installed: true,
                ..Default::default()
            },
            ProtonToolOption {
                tool_id: "GE-Proton9-25".into(),
                display_name: "GE-Proton9-25".into(),
                installed: true,
                ..Default::default()
            },
        ];
        assert_eq!(
            select_proton_tool_for_software(&tools, None, &[])
                .unwrap()
                .tool_id,
            "proton_9"
        );
        assert_eq!(
            select_proton_tool_for_software(&tools, Some("GE-Proton9-25"), &[])
                .unwrap()
                .tool_id,
            "GE-Proton9-25"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn patches_wine_user_reg_cjk_fonts_idempotently_and_preserves_unrelated_bytes() {
        let mut original = Vec::new();
        original.extend_from_slice(b"WINE REGISTRY Version 2\n");
        original.extend_from_slice(b";; Custom user comment\n");
        original.extend_from_slice(b"[Software\\\\Example\\\\KeepMe] 1700000001\n");
        original.extend_from_slice(b"\"RawNonUtf8\"=\"");
        original.extend_from_slice(&[0xC4, 0xE3, 0xBA, 0xC3]); // GBK bytes
        original.extend_from_slice(b"\"\n\n");
        original.extend_from_slice(b"[Software\\\\Wine\\\\Fonts\\\\Replacements] 1700000002\n");
        original.extend_from_slice(b"#time=1da000000000000\n");
        original.extend_from_slice(b"\"Tahoma\"=\"Liberation Sans\"\n");
        original.extend_from_slice(b"\"Microsoft YaHei\"=\"OldFont\"\n");

        let pass1 = patch_wine_font_replacements_reg_bytes(
            &original,
            "Noto Sans CJK SC",
            "Noto Serif CJK SC",
        );
        assert!(is_wine_cjk_fonts_configured(
            &pass1,
            "Noto Sans CJK SC",
            "Noto Serif CJK SC"
        ));
        let s1 = String::from_utf8_lossy(&pass1);
        assert!(s1.contains(";; Custom user comment"));
        assert!(s1.contains("\"Tahoma\"=\"Liberation Sans\""));
        assert!(s1.contains("\"Microsoft YaHei\"=\"Noto Sans CJK SC\""));
        assert!(s1.contains("\"Microsoft YaHei UI\"=\"Noto Sans CJK SC\""));
        assert!(s1.contains("\"SimSun\"=\"Noto Serif CJK SC\""));
        assert!(s1.contains("\"SimHei\"=\"Noto Sans CJK SC\""));
        assert!(s1.contains("\"微软雅黑\"=\"Noto Sans CJK SC\""));
        assert!(s1.contains("\"宋体\"=\"Noto Serif CJK SC\""));
        assert!(s1.contains("\"黑体\"=\"Noto Sans CJK SC\""));
        assert!(!s1.contains("OldFont"));
        // Verify raw non-UTF-8 bytes are preserved byte-for-byte
        assert!(pass1.windows(4).any(|w| w == [0xC4, 0xE3, 0xBA, 0xC3]));

        // Idempotency: second run produces identical bytes
        let pass2 =
            patch_wine_font_replacements_reg_bytes(&pass1, "Noto Sans CJK SC", "Noto Serif CJK SC");
        assert_eq!(pass1, pass2);
    }

    #[test]
    fn discovers_bilibili_exe_with_5_priorities_and_excludes_helpers() {
        let dir = make_temp_dir("discover");
        let prefix = dir.join("prefix");
        let pfx = prefix.join("pfx");
        let drive_c = pfx.join("drive_c");

        let prog_bili = drive_c.join("Program Files/bilibili");
        let local_bili = drive_c.join("users/steamuser/AppData/Local/Programs/bilibili");
        let desktop = drive_c.join("users/steamuser/Desktop");
        std::fs::create_dir_all(&prog_bili).unwrap();
        std::fs::create_dir_all(&local_bili).unwrap();
        std::fs::create_dir_all(&desktop).unwrap();

        let main_exe = prog_bili.join("Bilibili.exe");
        let local_exe = local_bili.join("bilibili-client.exe");
        std::fs::write(&main_exe, build_synthetic_pe(2048, 128)).unwrap();
        std::fs::write(&local_exe, build_synthetic_pe(1024, 128)).unwrap();

        // Excluded helper executables must NEVER be returned
        for excluded in [
            "uninstall.exe",
            "卸载哔哩哔哩.exe",
            "unins000.exe",
            "updater.exe",
            "update.exe",
            "crashpad_handler.exe",
            "setup.exe",
            "elevate.exe",
            "bili_win-install.exe",
            "BilibiliHelper.exe",
            "Bilibili-setup-v1.exe",
            "BilibiliUpdate.exe",
        ] {
            assert!(is_excluded_windows_exe(excluded));
            std::fs::write(prog_bili.join(excluded), build_synthetic_pe(512, 128)).unwrap();
        }

        // Priority 1: system.reg Uninstall block
        let sys_reg = concat!(
            "WINE REGISTRY Version 2\n",
            "[Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Uninstall\\\\bilibili]\n",
            "\"DisplayName\"=\"哔哩哔哩\"\n",
            "\"InstallLocation\"=\"C:\\\\Program Files\\\\bilibili\"\n",
            "\"DisplayIcon\"=\"C:\\\\Program Files\\\\bilibili\\\\Bilibili.exe,0\"\n",
            "\"UninstallString\"=\"C:\\\\Program Files\\\\bilibili\\\\uninstall.exe\"\n",
        );
        std::fs::write(pfx.join("system.reg"), sys_reg).unwrap();

        // Priority 3: Synthetic `.lnk` containing UTF-16LE path to local_exe
        let lnk_target =
            "C:\\users\\steamuser\\AppData\\Local\\Programs\\bilibili\\bilibili-client.exe";
        let mut lnk_bytes = vec![0x4C, 0x00, 0x00, 0x00, 0x00, 0x00];
        for cu in lnk_target.encode_utf16() {
            lnk_bytes.extend_from_slice(&cu.to_le_bytes());
        }
        lnk_bytes.extend_from_slice(&[0x00, 0x00]);
        std::fs::write(desktop.join("哔哩哔哩.lnk"), &lnk_bytes).unwrap();

        let candidates = discover_bilibili_windows_candidates(&prefix, None);
        assert!(candidates.len() >= 2);
        assert_eq!(candidates[0].file_name, "Bilibili.exe");
        assert_eq!(candidates[0].source, "registry_system");
        assert!(candidates
            .iter()
            .any(|c| c.file_name == "bilibili-client.exe" && c.source == "shortcut_lnk"));

        for c in &candidates {
            assert!(
                !is_excluded_windows_exe(&c.file_name),
                "excluded binary leaked: {}",
                c.file_name
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn generates_launch_windows_sh_for_all_render_modes_and_opt_in_flags() {
        let base_spec = |mode: RenderMode| {
            WindowsWrapperSpec {
            compat_data_path: PathBuf::from("/home/deck/.local/share/lindeck/software/bilibili/prefix"),
            steam_client_install_path: PathBuf::from("/home/deck/.local/share/Steam"),
            proton_bin_path: PathBuf::from("/home/deck/.local/share/Steam/steamapps/common/Proton 9.0 (Beta)/proton"),
            runtime_entry_point: Some(PathBuf::from(
                "/home/deck/.local/share/Steam/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point",
            )),
            target_exe_path: PathBuf::from(
                "/home/deck/.local/share/lindeck/software/bilibili/prefix/pfx/drive_c/Program Files/bilibili/Bilibili.exe",
            ),
            logs_dir: PathBuf::from("/home/deck/.local/share/lindeck/software/bilibili/logs"),
            windows_display: WindowsDisplaySettings::default(),
            render_mode: mode,
            enable_in_process_gpu: false,
            enable_proton_log: false,
            enable_fcitx_xim: true,
            effective_utf8_locale: "zh_CN.UTF-8".into(),
        }
        };

        // 1. Auto mode: clean baseline — NO --no-sandbox, NO --disable-gpu, NO PROTON_USE_WINED3D, NO PROTON_LOG, NO GTK/QT_IM_MODULE!
        let auto_sh = generate_windows_wrapper_script(&base_spec(RenderMode::Auto)).unwrap();
        assert!(!auto_sh.contains('\r'));
        assert!(auto_sh.starts_with("#!/usr/bin/env bash\n"));
        assert!(auto_sh.contains("export XMODIFIERS='@im=fcitx'\n"));
        assert!(auto_sh.contains("export LANG='zh_CN.UTF-8'\n"));
        assert!(auto_sh.contains("export LC_CTYPE='zh_CN.UTF-8'\n"));
        assert!(!auto_sh.contains("GTK_IM_MODULE"));
        assert!(!auto_sh.contains("QT_IM_MODULE"));
        assert!(!auto_sh.contains("--no-sandbox"));
        assert!(!auto_sh.contains("--disable-gpu"));
        assert!(!auto_sh.contains("--disable-accelerated-video-decode"));
        assert!(!auto_sh.contains("--in-process-gpu"));
        assert!(!auto_sh.contains("PROTON_USE_WINED3D"));
        assert!(!auto_sh.contains("PROTON_LOG"));

        for (hide, fit, scale, factor, args) in [
            (true, false, Some(80), Some("0.8"), Some("1 0")),
            (false, true, None, None, Some("0 1")),
            (false, false, Some(100), Some("1"), None),
            (true, true, Some(90), Some("0.9"), Some("1 1")),
        ] {
            let mut spec = base_spec(RenderMode::Auto);
            spec.windows_display = WindowsDisplaySettings {
                hide_title_bar: hide,
                fit_work_area: fit,
                scale_percent: scale,
            };
            let script = generate_windows_wrapper_script(&spec).unwrap();
            assert_eq!(
                script.contains("force-device-scale-factor"),
                factor.is_some()
            );
            if let Some(factor) = factor {
                assert!(
                    script.ends_with(&format!("'--force-device-scale-factor={factor}' \"$@\"\n"))
                );
            }
            assert_eq!(script.contains("LINDECK_BILI_LAUNCH"), args.is_some());
            if let Some(args) = args {
                assert!(script.contains(&format!("python3 -I -S - {args} ")));
                assert!(script.contains("\nLINDECK_BILI_WINDOW\nfi\n"));
                assert!(!script.contains('\r'));
            }
        }
        assert!(auto_sh.contains("--verb=waitforexitandrun -- '/home/deck/.local/share/Steam/steamapps/common/Proton 9.0 (Beta)/proton' waitforexitandrun"));

        // 2. DisableVideoDecode
        let vd_sh =
            generate_windows_wrapper_script(&base_spec(RenderMode::DisableVideoDecode)).unwrap();
        assert!(vd_sh.contains("'--disable-accelerated-video-decode'"));
        assert!(!vd_sh.contains("--disable-gpu"));

        // 3. DisableGpu
        let dg_sh = generate_windows_wrapper_script(&base_spec(RenderMode::DisableGpu)).unwrap();
        assert!(dg_sh.contains("'--disable-gpu'"));

        // 4. WineD3d + opt-in PROTON_LOG + --in-process-gpu + disabled fcitx
        let mut opt_spec = base_spec(RenderMode::WineD3d);
        opt_spec.enable_in_process_gpu = true;
        opt_spec.enable_proton_log = true;
        opt_spec.enable_fcitx_xim = false;
        let wined3d_sh = generate_windows_wrapper_script(&opt_spec).unwrap();
        assert!(wined3d_sh.contains("export PROTON_USE_WINED3D='1'\n"));
        assert!(wined3d_sh.contains("export PROTON_LOG='1'\n"));
        assert!(wined3d_sh.contains("export PROTON_LOG_DIR="));
        assert!(wined3d_sh.contains("'--in-process-gpu'"));
        assert!(!wined3d_sh.contains("--no-sandbox"));
        assert!(!wined3d_sh.contains("XMODIFIERS"));
    }

    #[test]
    fn windows_display_settings_refresh_and_restore_existing_shortcuts() {
        let home = make_temp_dir("windows_display");
        let data = home.join(".local/share/lindeck");
        let db = Database::open(&data.join("lindeck.db")).unwrap();
        let steamapps = home.join(".local/share/Steam/steamapps");
        let proton = steamapps.join("common/Proton 9/proton");
        std::fs::create_dir_all(proton.parent().unwrap()).unwrap();
        std::fs::write(&proton, b"#!/bin/sh\n").unwrap();
        std::fs::write(
            steamapps.join("appmanifest_2805730.acf"),
            "\"AppState\"\n{\n\"appid\" \"2805730\"\n\"name\" \"Proton 9\"\n\"installdir\" \"Proton 9\"\n}\n",
        )
        .unwrap();
        let app = software_app_dir_with_data(&data, BILIBILI_APP_ID);
        let exe = software_prefix_dir(&app).join("pfx/drive_c/Program Files/bilibili/哔哩哔哩.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, build_synthetic_pe(1024, 128)).unwrap();
        let update = |display| {
            update_software_profile_with_roots(
                &db,
                SoftwareProfileUpdateReq {
                    app_id: BILIBILI_APP_ID.into(),
                    windows_display: Some(display),
                    ..Default::default()
                },
                &home,
                &data,
            )
        };
        mutate_profile_for_app(&db, BILIBILI_APP_ID, |p| {
            p.detected_exe_path = Some(exe.to_string_lossy().into_owned());
            p.proton_tool_id = Some("proton_9".into());
            p.render_mode = RenderMode::DisableGpu;
            p.default_mode = "webapp".into();
            p.webapp_experimental_vaapi = true;
            Ok(())
        })
        .unwrap();
        let shortcut = sync_software_shortcut_with_roots(
            &db,
            BILIBILI_APP_ID,
            "windows",
            true,
            &home,
            &data,
            None,
            None,
            &home.join("flatpak"),
            false,
            false,
        )
        .unwrap();
        let desktop = std::fs::read_to_string(&shortcut.desktop_path).unwrap();
        assert!(desktop.contains("launch-windows.sh"));
        let script = || std::fs::read_to_string(software_wrapper_path(&app)).unwrap();
        let original = script();
        assert!(!original.contains("LINDECK_BILI_LAUNCH"));
        assert!(!original.contains("force-device-scale-factor"));
        let handheld = WindowsDisplaySettings {
            hide_title_bar: true,
            fit_work_area: true,
            scale_percent: Some(90),
        };
        update(handheld).unwrap();
        let saved = script();
        assert!(saved.contains("python3 -I -S - 1 1"));
        assert!(saved.contains("'--disable-gpu' '--force-device-scale-factor=0.9' \"$@\""));
        assert!(!saved.contains('\r'));
        assert!(!saved.contains("--no-sandbox"));
        assert!(update(WindowsDisplaySettings {
            scale_percent: Some(81),
            ..handheld
        })
        .is_err());
        assert_eq!(script(), saved);
        assert_eq!(
            load_profile_for_app(&db, BILIBILI_APP_ID)
                .unwrap()
                .windows_display,
            handheld
        );

        let reset = update(WindowsDisplaySettings::default()).unwrap();
        assert_eq!(script(), original);
        assert_eq!(reset.default_mode, "webapp");
        assert!(reset.webapp_experimental_vaapi);
        assert_eq!(reset.render_mode, RenderMode::DisableGpu);
        assert_eq!(
            std::fs::read_to_string(&shortcut.desktop_path).unwrap(),
            desktop
        );
        drop(db);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn generates_edge_flatpak_desktop_entry_and_parses_zh_xdg_desktop() {
        let edge = SoftwareBrowserOption {
            id: "com.microsoft.Edge".into(),
            label: "Microsoft Edge (Flatpak)".into(),
            kind: "flatpak".into(),
            installed: true,
            recommended: true,
            exec_hint: "/usr/bin/flatpak".into(),
            profile_dir: "/home/tester/.var/app/com.microsoft.Edge/config/lindeck-bilibili".into(),
        };

        // Standard WebApp args
        let (prog, args) = build_webapp_launch_args(
            &edge,
            BILIBILI_WEB_TARGET_URL,
            BILIBILI_WEB_WM_CLASS,
            true,
            false,
        )
        .unwrap();
        assert_eq!(prog, "/usr/bin/flatpak");
        assert_eq!(
            args,
            vec![
                "run",
                "com.microsoft.Edge",
                "--user-data-dir=/home/tester/.var/app/com.microsoft.Edge/config/lindeck-bilibili",
                "--class=io.github.hukerr.lindeck.BilibiliWeb",
                "--app=https://www.bilibili.com/",
            ]
        );

        // Experimental VA-API flag order
        let (_, vaapi_args) = build_webapp_launch_args(
            &edge,
            BILIBILI_WEB_TARGET_URL,
            BILIBILI_WEB_WM_CLASS,
            true,
            true,
        )
        .unwrap();
        assert_eq!(
            vaapi_args,
            vec![
                "run",
                "com.microsoft.Edge",
                "--user-data-dir=/home/tester/.var/app/com.microsoft.Edge/config/lindeck-bilibili",
                "--class=io.github.hukerr.lindeck.BilibiliWeb",
                "--use-gl=angle",
                "--use-angle=gl",
                "--enable-features=AcceleratedVideoDecodeLinuxGL",
                "--app=https://www.bilibili.com/",
            ]
        );

        // Diagnostics URL & normal window (no `--app=`, same `--user-data-dir`)
        assert_eq!(
            webapp_diagnostics_url_for_browser(Some("com.microsoft.Edge")),
            "edge://media-internals"
        );
        assert_eq!(
            webapp_diagnostics_url_for_browser(Some("com.google.Chrome")),
            "chrome://media-internals"
        );
        let (_, diag_args) = build_webapp_launch_args(
            &edge,
            "edge://media-internals",
            BILIBILI_WEB_WM_CLASS,
            false,
            false,
        )
        .unwrap();
        assert!(diag_args.contains(
            &"--user-data-dir=/home/tester/.var/app/com.microsoft.Edge/config/lindeck-bilibili"
                .to_string()
        ));
        assert_eq!(diag_args.last().unwrap(), "edge://media-internals");

        // `.desktop` formatting: aligned StartupWMClass == --class == filename stem, zero $HOME or ~
        let entry = format_software_desktop_entry(
            "哔哩哔哩 (WebApp)",
            "哔哩哔哩独立窗口",
            &prog,
            &args,
            "/home/tester/.local/share/icons/hicolor/scalable/apps/io.github.hukerr.lindeck.BilibiliWeb.svg",
            BILIBILI_WEB_WM_CLASS,
        )
        .unwrap();
        assert!(!entry.contains("$HOME"));
        assert!(!entry.contains('~'));
        assert!(entry.contains("StartupWMClass=io.github.hukerr.lindeck.BilibiliWeb\n"));
        assert!(entry.contains("--class=io.github.hukerr.lindeck.BilibiliWeb"));
        assert!(entry.contains("Exec=/usr/bin/flatpak run com.microsoft.Edge --user-data-dir=/home/tester/.var/app/com.microsoft.Edge/config/lindeck-bilibili --class=io.github.hukerr.lindeck.BilibiliWeb --app=https://www.bilibili.com/\n"));

        // Localized Chinese XDG desktop parsing + end-to-end sync_software_shortcut_with_roots
        let user_dirs = "XDG_DESKTOP_DIR=\"$HOME/桌面\"\nXDG_DOWNLOAD_DIR=\"$HOME/下载\"\n";
        let home = Path::new("/home/tester");
        let parsed_desktop =
            parse_xdg_desktop_dir_from_user_dirs(user_dirs, home).expect("parse zh desktop");
        assert_eq!(parsed_desktop, home.join("桌面"));

        let root = make_temp_dir("shortcut_sync");
        let thome = root.join("home");
        let tdata = thome.join(".local/share/lindeck");
        let txdg_data = thome.join(".local/share");
        let txdg_cfg = thome.join(".config");
        let tsys_fp = root.join("flatpak/app");
        std::fs::create_dir_all(&txdg_cfg).unwrap();
        std::fs::write(txdg_cfg.join("user-dirs.dirs"), user_dirs).unwrap();
        std::fs::create_dir_all(tsys_fp.join("com.microsoft.Edge/current")).unwrap();
        let db = Database::open(&tdata.join("lindeck.db")).expect("open db");

        let sc_info = sync_software_shortcut_with_roots(
            &db,
            BILIBILI_APP_ID,
            "webapp",
            true,
            &thome,
            &tdata,
            Some(&txdg_data),
            Some(&txdg_cfg),
            &tsys_fp,
            false,
            false,
        )
        .expect("sync webapp shortcut");
        assert!(sc_info.menu_exists);
        assert!(sc_info.desktop_exists);
        assert_eq!(sc_info.wm_class, BILIBILI_WEB_WM_CLASS);
        assert!(sc_info.desktop_path.contains("桌面"));
        let disk_desktop = std::fs::read_to_string(&sc_info.desktop_path).unwrap();
        assert!(!disk_desktop.contains('\r'));
        assert!(!disk_desktop.contains("$HOME"));
        assert!(!disk_desktop.contains('~'));
        assert!(disk_desktop.contains("StartupWMClass=io.github.hukerr.lindeck.BilibiliWeb\n"));
        assert!(disk_desktop.contains("--class=io.github.hukerr.lindeck.BilibiliWeb"));
        assert!(disk_desktop.contains("--app=https://www.bilibili.com/"));

        std::fs::create_dir_all(thome.join(".local/share/flatpak/app/com.google.Chrome/current"))
            .unwrap();
        update_software_profile_with_roots(
            &db,
            SoftwareProfileUpdateReq {
                app_id: BILIBILI_APP_ID.into(),
                preferred_browser_id: Some("com.google.Chrome".into()),
                webapp_experimental_vaapi: Some(true),
                ..Default::default()
            },
            &thome,
            &tdata,
        )
        .unwrap();
        for path in [&sc_info.menu_path, &sc_info.desktop_path] {
            let entry = std::fs::read_to_string(path).unwrap();
            assert!(entry.contains("com.google.Chrome"));
            assert!(entry.contains("AcceleratedVideoDecodeLinuxGL"));
            assert!(!entry.contains("com.microsoft.Edge"));
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_pinned_browser_never_deletes_another_profile() {
        let root = make_temp_dir("pinned_edge");
        let data = root.join(".local/share/lindeck");
        let db = Database::open(&data.join("lindeck.db")).unwrap();
        let sys = root.join("flatpak");
        std::fs::create_dir_all(sys.join("com.google.Chrome/current")).unwrap();
        let chrome = flatpak_webapp_profile_dir(&root, "com.google.Chrome");
        let edge = flatpak_webapp_profile_dir(&root, "com.microsoft.Edge");
        for path in [&chrome, &edge] {
            std::fs::create_dir_all(path).unwrap();
            std::fs::write(path.join("Cookies"), b"test").unwrap();
        }
        mutate_profile_for_app(&db, BILIBILI_APP_ID, |p| {
            p.preferred_browser_id = Some("com.microsoft.Edge".into());
            Ok(())
        })
        .unwrap();
        let browsers = detect_software_browsers_with_roots(&root, &data, &sys, false);
        assert!(select_software_browser(&browsers, Some("com.microsoft.Edge")).is_none());
        let error = sync_software_shortcut_with_roots(
            &db,
            BILIBILI_APP_ID,
            "webapp",
            false,
            &root,
            &data,
            None,
            None,
            &sys,
            false,
            false,
        )
        .unwrap_err();
        assert!(error.to_string().contains("com.microsoft.Edge"));
        let uninstall = |expected: &Path| {
            uninstall_software_mode_with_roots(
                &db,
                BILIBILI_APP_ID,
                "webapp",
                true,
                &root,
                &data,
                None,
                None,
                &sys,
                false,
                false,
                expected.to_str(),
            )
        };
        assert!(uninstall(&chrome).is_err());
        assert!(edge.is_dir() && chrome.is_dir());
        uninstall(&edge).unwrap();
        assert!(!edge.exists());
        assert!(chrome.join("Cookies").is_file());
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rescan_missing_client_retires_only_generated_windows_launchers_without_proton() {
        let home = make_temp_dir("rescan");
        let data = home.join(".local/share/lindeck");
        let db = Database::open(&data.join("lindeck.db")).unwrap();
        let app = software_app_dir_with_data(&data, BILIBILI_APP_ID);
        let prefix = software_prefix_dir(&app);
        let exe = prefix.join("pfx/drive_c/Program Files/Bilibili/Bilibili.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, build_synthetic_pe(1024, 128)).unwrap();
        let scan = || rescan_software_windows_exe_with_roots(&db, BILIBILI_APP_ID, &home, &data);
        assert!(!scan().unwrap().is_empty());
        assert!(load_profile_for_app(&db, BILIBILI_APP_ID)
            .unwrap()
            .detected_exe_path
            .is_some());
        let wrapper = software_wrapper_path(&app);
        let (menu, desktop, icon) =
            shortcut_paths_for_wm_class(&home, None, None, BILIBILI_WIN_WM_CLASS);
        let (web, _, _) = shortcut_paths_for_wm_class(&home, None, None, BILIBILI_WEB_WM_CLASS);
        let entry = format_software_desktop_entry(
            "Bilibili",
            "test",
            &wrapper.to_string_lossy(),
            &[],
            &icon.to_string_lossy(),
            BILIBILI_WIN_WM_CLASS,
        )
        .unwrap();
        let script = format!("{MANAGED_WRAPPER_HEADER}(test)\n");
        atomic_write_file_no_backup(&wrapper, script.as_bytes(), 0o755).unwrap();
        for path in [&menu, &desktop] {
            atomic_write_file_no_backup(path, entry.as_bytes(), 0o755).unwrap();
        }
        atomic_write_file_no_backup(&icon, BILIBILI_WIN_ICON_SVG.as_bytes(), 0o644).unwrap();
        atomic_write_file_no_backup(&web, b"web", 0o755).unwrap();
        std::fs::remove_file(&exe).unwrap();
        assert!(scan().unwrap().is_empty());
        assert!(load_profile_for_app(&db, BILIBILI_APP_ID)
            .unwrap()
            .detected_exe_path
            .is_none());
        assert!([&menu, &desktop, &icon, &wrapper]
            .iter()
            .all(|p| !p.exists()));
        assert!(prefix.is_dir() && web.is_file());

        // Interrupted v0.9.7 cleanup, with an already cleared profile and custom files.
        std::fs::write(&wrapper, &script).unwrap();
        std::fs::write(&desktop, b"Exec=custom").unwrap();
        std::fs::write(&icon, b"custom").unwrap();
        assert!(scan().unwrap().is_empty());
        assert!(!wrapper.exists() && desktop.is_file() && icon.is_file());
        std::fs::write(&wrapper, b"custom").unwrap();
        assert!(scan().unwrap().is_empty());
        assert_eq!(std::fs::read(&wrapper).unwrap(), b"custom");
        drop(db);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn migrate_unsafe_wrapper_and_remove_stale_launchers_on_reset() {
        let home = make_temp_dir("legacy_wrapper");
        let data = home.join(".local/share/lindeck");
        let db = Database::open(&data.join("lindeck.db")).unwrap();
        let app = software_app_dir_with_data(&data, BILIBILI_APP_ID);
        let wrapper = software_wrapper_path(&app);
        let (menu, desktop, icon) =
            shortcut_paths_for_wm_class(&home, None, None, BILIBILI_WIN_WM_CLASS);
        for path in [&menu, &desktop, &icon, &wrapper] {
            atomic_write_file_no_backup(path, b"test", 0o755).unwrap();
        }
        std::fs::write(&wrapper, "#!/usr/bin/env bash\n# Managed by LinDeck Software Hub (legacy)\nexec 'x' '--disable-gpu' '--no-sandbox' \"$@\"\n").unwrap();
        migrate_legacy_windows_wrapper(&data).unwrap();
        let script = std::fs::read_to_string(&wrapper).unwrap();
        assert!(!script.contains("--no-sandbox"));
        assert!(script.contains("'--disable-gpu' \"$@\""));
        reset_software_windows_prefix_with_roots(&db, BILIBILI_APP_ID, true, &home, &data).unwrap();
        assert!([menu, desktop, icon, wrapper].iter().all(|p| !p.exists()));
        drop(db);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn safe_delete_and_independent_uninstall_never_touch_main_browser_or_other_mode() {
        let root = make_temp_dir("isolation");
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let xdg_data = home.join(".local/share");
        let xdg_config = home.join(".config");
        let sys_fp = root.join("flatpak/app");
        let db = Database::open(&data.join("lindeck.db")).expect("open db");

        // Simulate installed Microsoft Edge Flatpak + main Edge profile (MUST NEVER BE TOUCHED!)
        std::fs::create_dir_all(sys_fp.join("com.microsoft.Edge/current")).unwrap();
        let edge_cfg = home.join(".var/app/com.microsoft.Edge/config");
        let main_edge_cookies = edge_cfg.join("microsoft-edge/Default/Cookies");
        std::fs::create_dir_all(main_edge_cookies.parent().unwrap()).unwrap();
        std::fs::write(&main_edge_cookies, b"USER_MAIN_EDGE_COOKIES").unwrap();

        // Simulate isolated WebApp `lindeck-bilibili` profile with Cookies + cache subdirs
        let bili_web_profile = edge_cfg.join(BILIBILI_WEBAPP_PROFILE_LEAF);
        let bili_web_cookies = bili_web_profile.join("Default/Cookies");
        std::fs::create_dir_all(bili_web_cookies.parent().unwrap()).unwrap();
        std::fs::write(&bili_web_cookies, b"BILI_LOGIN_COOKIES").unwrap();
        for rel in WEBAPP_CACHE_SUBDIRS {
            let cdir = bili_web_profile.join(rel);
            std::fs::create_dir_all(&cdir).unwrap();
            std::fs::write(cdir.join("blob.bin"), vec![1u8; 4096]).unwrap();
        }

        // Simulate Windows mode files + shortcuts
        let app_dir = software_app_dir_with_data(&data, BILIBILI_APP_ID);
        let prefix_file = software_prefix_dir(&app_dir).join("pfx/drive_c/Bilibili.exe");
        std::fs::create_dir_all(prefix_file.parent().unwrap()).unwrap();
        std::fs::write(&prefix_file, vec![2u8; 8192]).unwrap();
        let dl_file = software_downloads_dir(&app_dir).join(BILIBILI_INSTALLER_FILENAME);
        std::fs::create_dir_all(dl_file.parent().unwrap()).unwrap();
        std::fs::write(&dl_file, vec![3u8; 2048]).unwrap();
        std::fs::write(software_wrapper_path(&app_dir), b"#!/usr/bin/env bash\n").unwrap();

        // Create external victim target to verify symlink-non-following deletion on Unix
        let external_victim = root.join("external_victim");
        std::fs::create_dir_all(&external_victim).unwrap();
        let victim_file = external_victim.join("precious.txt");
        std::fs::write(&victim_file, b"DO_NOT_DELETE").unwrap();
        #[cfg(unix)]
        {
            let dosdevices = software_prefix_dir(&app_dir).join("pfx/dosdevices");
            std::fs::create_dir_all(&dosdevices).unwrap();
            std::os::unix::fs::symlink(&external_victim, dosdevices.join("z:")).unwrap();
        }

        // 1. Clear WebApp cache: deletes all 6 cache subdirs, keeps Cookies & main Edge profile & Windows prefix
        let cache_res = clear_software_cache_with_roots(
            &db,
            BILIBILI_APP_ID,
            "webapp",
            &home,
            &data,
            &sys_fp,
            false,
            bili_web_profile.to_str(),
        )
        .expect("clear webapp cache");
        assert_eq!(
            cache_res.freed_bytes,
            (WEBAPP_CACHE_SUBDIRS.len() as u64) * 4096
        );
        assert!(bili_web_cookies.is_file());
        assert!(main_edge_cookies.is_file());
        assert!(prefix_file.is_file());

        // 2. Unconfirmed reset/uninstall must be rejected
        assert!(reset_software_windows_prefix_with_roots(
            &db,
            BILIBILI_APP_ID,
            false,
            &home,
            &data
        )
        .is_err());
        assert!(uninstall_software_mode_with_roots(
            &db,
            BILIBILI_APP_ID,
            "webapp",
            false,
            &home,
            &data,
            Some(&xdg_data),
            Some(&xdg_config),
            &sys_fp,
            false,
            false,
            bili_web_profile.to_str(),
        )
        .is_err());

        // 3. Uninstall Windows mode: removes prefix/downloads/wrapper without following symlinks, leaves WebApp intact!
        let win_uninst = uninstall_software_mode_with_roots(
            &db,
            BILIBILI_APP_ID,
            "windows",
            true,
            &home,
            &data,
            Some(&xdg_data),
            Some(&xdg_config),
            &sys_fp,
            false,
            false,
            None,
        )
        .expect("uninstall windows");
        assert!(win_uninst.freed_bytes >= 8192 + 2048);
        assert!(!software_prefix_dir(&app_dir).exists());
        assert!(!software_wrapper_path(&app_dir).exists());
        assert!(
            victim_file.is_file(),
            "external symlink target MUST remain untouched"
        );
        assert!(
            bili_web_cookies.is_file(),
            "WebApp profile MUST remain untouched"
        );
        assert!(
            main_edge_cookies.is_file(),
            "Main Edge profile MUST remain untouched"
        );

        // 4. Uninstall WebApp mode: removes ONLY `lindeck-bilibili/`, NEVER touches `microsoft-edge/`!
        let _web_uninst = uninstall_software_mode_with_roots(
            &db,
            BILIBILI_APP_ID,
            "webapp",
            true,
            &home,
            &data,
            Some(&xdg_data),
            Some(&xdg_config),
            &sys_fp,
            false,
            false,
            bili_web_profile.to_str(),
        )
        .expect("uninstall webapp");
        assert!(!bili_web_profile.exists());
        assert!(
            main_edge_cookies.is_file(),
            "Main Edge profile outside lindeck-bilibili MUST NEVER be touched"
        );

        // 5. Reject attempting to validate main Edge profile as isolated WebApp dir
        assert!(validate_isolated_webapp_profile_dir(
            &edge_cfg.join("microsoft-edge"),
            &home,
            &data
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn persists_software_profile_in_sqlite_with_serde_default_defaults() {
        let root = make_temp_dir("sqlite");
        let db = Database::open(&root.join("lindeck.db")).expect("open db");

        // Verify partial JSON deserializes with exact bilibili defaults
        let partial: SoftwareProfile =
            serde_json::from_str(r#"{"app_id":"bilibili"}"#).expect("partial profile");
        assert_eq!(partial.default_mode, "windows");
        assert_eq!(partial.render_mode, RenderMode::Auto);
        assert_eq!(partial.windows_display, WindowsDisplaySettings::default());
        assert!(!partial.enable_in_process_gpu);
        assert!(!partial.enable_proton_log);
        assert!(partial.enable_fcitx_xim);
        assert!(!partial.webapp_experimental_vaapi);

        let updated = update_software_profile_with_roots(
            &db,
            SoftwareProfileUpdateReq {
                app_id: BILIBILI_APP_ID.into(),
                default_mode: Some("webapp".into()),
                proton_tool_id: Some("proton_9".into()),
                render_mode: Some(RenderMode::DisableVideoDecode),
                enable_proton_log: Some(true),
                playback_verified: Some(true),
                ..Default::default()
            },
            &root,
            &root.join(".local/share/lindeck"),
        )
        .expect("update profile");
        assert_eq!(updated.default_mode, "webapp");
        assert_eq!(updated.proton_tool_id.as_deref(), Some("proton_9"));
        assert_eq!(updated.render_mode, RenderMode::DisableVideoDecode);
        assert!(updated.enable_proton_log);
        assert!(updated.playback_verified);

        let reloaded = load_profile_for_app(&db, BILIBILI_APP_ID).expect("reload");
        assert_eq!(reloaded.default_mode, "webapp");
        assert_eq!(reloaded.proton_tool_id.as_deref(), Some("proton_9"));
        assert_eq!(reloaded.render_mode, RenderMode::DisableVideoDecode);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prefix_backup_requires_both_registries_and_commits_complete_snapshot() {
        let root = make_temp_dir("backup");
        let db = Database::open(&root.join("lindeck.db")).unwrap();
        let app = software_app_dir_with_data(&root, BILIBILI_APP_ID);
        let pfx = software_prefix_dir(&app).join("pfx");
        let backup = || backup_software_prefix_with_data(&db, BILIBILI_APP_ID, &root);
        std::fs::create_dir_all(&pfx).unwrap();
        assert!(backup().is_err());
        let user = b"WINE REGISTRY Version 2\n[Software]\n";
        let system = b"WINE REGISTRY Version 2\n[System]\n";
        std::fs::write(pfx.join("user.reg"), user).unwrap();
        assert!(backup().is_err());
        assert!(!software_backups_dir(&app).exists());
        std::fs::write(pfx.join("system.reg"), system).unwrap();
        let path = PathBuf::from(backup().unwrap().affected_path);
        assert_eq!(std::fs::read(path.join("user.reg")).unwrap(), user);
        assert_eq!(std::fs::read(path.join("system.reg")).unwrap(), system);
        let profile: SoftwareProfile =
            serde_json::from_slice(&std::fs::read(path.join("profile.json")).unwrap()).unwrap();
        assert_eq!(profile.app_id, BILIBILI_APP_ID);
        assert_eq!(
            std::fs::read_dir(software_backups_dir(&app))
                .unwrap()
                .count(),
            1
        );
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cjk_font_detection_rejects_bitmap_fonts_and_accepts_portable_outline_formats() {
        let root = make_temp_dir("font_formats");
        for ext in ["ttf", "TTC", "OTF", "otc", "pcf.gz", "pcf", "woff", "txt"] {
            let path = root.join(format!("CJK.{ext}"));
            std::fs::write(&path, b"font").unwrap();
            let line = format!("CJK\t{}\tzh-cn", path.display());
            assert_eq!(
                parse_cjk_match(&line).is_some(),
                matches!(ext, "ttf" | "TTC" | "OTF" | "otc")
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn font_repair_replaces_dangling_links_but_never_live_links_or_regular_files() {
        use std::os::unix::fs::symlink;
        let root = make_temp_dir("font_repair");
        let prefix = root.join("prefix");
        let fonts = prefix.join("pfx/drive_c/windows/Fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        for reg in ["pfx/user.reg", "pfx/system.reg"] {
            std::fs::write(prefix.join(reg), b"WINE REGISTRY Version 2\n[Software]\n").unwrap();
        }
        let src = root.join("Noto.ttc");
        let dest = fonts.join("Noto.ttc");
        let old = root.join("old.ttc");
        std::fs::write(&src, b"new").unwrap();
        symlink(&old, &dest).unwrap();
        let repair =
            || apply_cjk_fonts_to_prefix(&prefix, "Noto", "Noto", std::slice::from_ref(&src));
        assert_eq!(repair().unwrap().0, 1);
        assert_eq!(std::fs::read_link(&dest).unwrap(), src);
        assert!(is_wine_cjk_fonts_configured(
            &std::fs::read(prefix.join("pfx/user.reg")).unwrap(),
            "Noto",
            "Noto"
        ));
        assert_eq!(repair().unwrap().0, 0);
        std::fs::remove_file(&dest).unwrap();
        std::fs::write(&old, b"keep").unwrap();
        symlink(&old, &dest).unwrap();
        assert!(repair().is_err());
        assert_eq!(std::fs::read_link(&dest).unwrap(), old);
        std::fs::remove_file(&dest).unwrap();
        std::fs::write(&dest, b"custom").unwrap();
        assert!(repair().is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"custom");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_cjk_font_patch_on_uninitialized_prefix_and_patches_initialized_prefix() {
        let root = make_temp_dir("prefix_init_guard");
        let prefix = root.join("prefix");

        // 1. Uninitialized prefix (no pfx/system.reg or pfx/user.reg): MUST fail & MUST NOT synthesize stub user.reg!
        assert!(!is_proton_prefix_initialized(&prefix));
        assert!(
            apply_cjk_fonts_to_prefix(&prefix, "Noto Sans CJK SC", "Noto Serif CJK SC", &[],)
                .is_err()
        );
        assert!(
            !prefix.join("pfx/user.reg").exists(),
            "MUST NEVER synthesize stub user.reg before Proton copy_pfx()"
        );

        // 2. Partial prefix with user.reg only (missing system.reg): MUST also fail!
        std::fs::create_dir_all(prefix.join("pfx")).unwrap();
        std::fs::write(
            prefix.join("pfx/user.reg"),
            b"WINE REGISTRY Version 2\n[Software]\n",
        )
        .unwrap();
        assert!(!is_proton_prefix_initialized(&prefix));
        assert!(
            apply_cjk_fonts_to_prefix(&prefix, "Noto Sans CJK SC", "Noto Serif CJK SC", &[],)
                .is_err()
        );

        // 3. Initialized prefix (both system.reg & user.reg exist): MUST succeed cleanly and create backup!
        for bytes in ["", "bad registry", "WINE REGISTRY Version 2\n"] {
            std::fs::write(prefix.join("pfx/system.reg"), bytes).unwrap();
            assert!(!is_proton_prefix_initialized(&prefix));
        }
        std::fs::write(
            prefix.join("pfx/system.reg"),
            b"WINE REGISTRY Version 2\n[System]\n",
        )
        .unwrap();
        std::fs::write(prefix.join(WINEBOOT_PENDING), "").unwrap();
        assert!(!is_proton_prefix_initialized(&prefix));
        std::fs::remove_file(prefix.join(WINEBOOT_PENDING)).unwrap();
        assert!(is_proton_prefix_initialized(&prefix));
        let fonts = prefix.join("pfx/drive_c/windows/Fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        let test_font = fonts.join("Test.ttc");
        std::fs::write(&test_font, b"font").unwrap();
        let line = format!(
            "Noto Sans CJK SC,Alias\t{}\tja|zh-cn|zh-tw",
            test_font.display()
        );
        assert!(parse_cjk_match(&line).is_some());
        assert!(parse_cjk_match(&line.replace("zh-cn", "en")).is_none());
        assert!(apply_cjk_fonts_to_prefix(&prefix, "Sans", "Serif", &[]).is_err());
        let (_linked, reg_path) = apply_cjk_fonts_to_prefix(
            &prefix,
            "Noto Sans CJK SC",
            "Noto Serif CJK SC",
            std::slice::from_ref(&test_font),
        )
        .expect("initialized prefix font patch");
        let patched = std::fs::read(&reg_path).unwrap();
        assert!(is_wine_cjk_fonts_configured(
            &patched,
            "Noto Sans CJK SC",
            "Noto Serif CJK SC"
        ));
        assert!(prefix.join("pfx/user.reg.lindeck.bak").is_file());
        let diag = SoftwareHostDiagnostics {
            cjk_sans_font: Some("Noto Sans CJK SC".into()),
            cjk_serif_font: Some("Noto Serif CJK SC".into()),
            cjk_font_files: vec![test_font.to_string_lossy().into_owned()],
            ..Default::default()
        };
        assert!(prefix_fonts_ready(&prefix, &diag));
        assert!(!is_wine_cjk_fonts_configured(
            &patched,
            "New Sans",
            "New Serif"
        ));
        std::fs::remove_file(test_font).unwrap();
        assert!(!prefix_fonts_ready(&prefix, &diag));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn decodes_wine_hex_utf16_escapes_for_cjk_fonts_and_chinese_bilibili_exe() {
        // 1. Wine-flushed `\xXXXX` CJK font replacement keys (`\x5fae\x8f6f\x96c5\x9ed1` = 微软雅黑)
        let wine_flushed_reg = concat!(
            "WINE REGISTRY Version 2\n",
            "[Software\\\\Wine\\\\Fonts\\\\Replacements] 1700000100\n",
            "\"Microsoft YaHei\"=\"OldFont\"\n",
            "\"SimSun\"=\"OldSerif\"\n",
            "\"\\x5fae\\x8f6f\\x96c5\\x9ed1\"=\"OldFont\"\n",
            "\"\\x5b8b\\x4f53\"=\"OldSerif\"\n",
            "\"\\x9ed1\\x4f53\"=\"OldFont\"\n",
        );
        assert!(!is_wine_cjk_fonts_configured(
            wine_flushed_reg.as_bytes(),
            "Noto Sans CJK SC",
            "Noto Serif CJK SC"
        ));
        let patched = patch_wine_font_replacements_reg_bytes(
            wine_flushed_reg.as_bytes(),
            "Noto Sans CJK SC",
            "Noto Serif CJK SC",
        );
        let patched_str = String::from_utf8_lossy(&patched);
        assert!(!patched_str.contains("\\x5fae\\x8f6f\\x96c5\\x9ed1"));
        assert!(!patched_str.contains("OldFont"));
        // Verify ZERO duplicate keys for 微软雅黑 / 宋体 / 黑体
        assert_eq!(patched_str.matches("\"微软雅黑\"=").count(), 1);
        assert_eq!(patched_str.matches("\"宋体\"=").count(), 1);
        assert_eq!(patched_str.matches("\"黑体\"=").count(), 1);
        // Second run must be byte-for-byte identical
        let patched2 = patch_wine_font_replacements_reg_bytes(
            &patched,
            "Noto Sans CJK SC",
            "Noto Serif CJK SC",
        );
        assert_eq!(patched, patched2);

        // Surrogate pair decoding check (U+1F600 = \xd83d\xde00)
        assert_eq!(decode_wine_reg_escaped_str("\\xd83d\\xde00"), "😀");

        // 2. Registry `\x54d4\x54e9\x54d4\x54e9.exe` (哔哩哔哩.exe) with `str(2):` + Priority 4 standard-dir discovery
        let root = make_temp_dir("wine_hex_exe");
        let prefix = root.join("prefix");
        let pfx = prefix.join("pfx");
        let drive_c = pfx.join("drive_c");

        let reg_dir = drive_c.join("Program Files/哔哩哔哩");
        let std_dir = drive_c.join("users/steamuser/AppData/Local/BiliOther");
        std::fs::create_dir_all(&reg_dir).unwrap();
        std::fs::create_dir_all(&std_dir).unwrap();
        std::fs::write(reg_dir.join("哔哩哔哩.exe"), build_synthetic_pe(2048, 128)).unwrap();
        std::fs::write(std_dir.join("哔哩哔哩.exe"), build_synthetic_pe(1024, 128)).unwrap();

        let sys_reg = concat!(
            "WINE REGISTRY Version 2\n",
            "[Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Uninstall\\\\\\x54d4\\x54e9\\x54d4\\x54e9]\n",
            "\"DisplayName\"=\"\\x54d4\\x54e9\\x54d4\\x54e9\"\n",
            "\"DisplayIcon\"=str(2):\"C:\\\\Program Files\\\\\\x54d4\\x54e9\\x54d4\\x54e9\\\\\\x54d4\\x54e9\\x54d4\\x54e9.exe,0\"\n",
        );
        std::fs::write(pfx.join("system.reg"), sys_reg).unwrap();

        let found = discover_bilibili_windows_candidates(&prefix, None);
        assert!(
            found
                .iter()
                .any(|c| c.file_name == "哔哩哔哩.exe" && c.source == "registry_system"),
            "expected registry_system discovery for \\x54d4\\x54e9\\x54d4\\x54e9.exe, got {:?}",
            found
        );
        assert!(
            found
                .iter()
                .any(|c| c.file_name == "哔哩哔哩.exe" && c.source == "standard_dir"),
            "expected Priority 4 standard_dir discovery for 哔哩哔哩.exe, got {:?}",
            found
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_exe_boundary_xdg_desktop_boundary_placeholders_and_no_core_audit_duplication() {
        let root = make_temp_dir("sec_audit_fixes");
        let home = root.join("home");
        let data = home.join(".local/share/lindeck");
        let xdg_cfg = home.join(".config");
        let sys_fp = root.join("flatpak/app");
        let db = Database::open(&data.join("lindeck.db")).expect("open db");

        // 1. XDG_DESKTOP_DIR="/etc/evil" MUST be rejected & fall back under home_dir
        let evil_user_dirs = "XDG_DESKTOP_DIR=\"/etc/evil\"\n";
        assert!(parse_xdg_desktop_dir_from_user_dirs(evil_user_dirs, &home).is_none());
        std::fs::create_dir_all(&xdg_cfg).unwrap();
        std::fs::write(xdg_cfg.join("user-dirs.dirs"), evil_user_dirs).unwrap();
        let resolved_desktop = resolve_xdg_desktop_dir(&home, Some(&xdg_cfg));
        assert_eq!(resolved_desktop, home.join("Desktop"));

        // 2. Desktop `Exec=` and WebApp placeholder guards reject `$HOME`, `${HOME}`, `~`, `=~`
        for bad_arg in [
            "$HOME/bin/run",
            "${HOME}/bin/run",
            "~/bin/run",
            "--user-data-dir=~/edge-profile",
            "--user-data-dir=${HOME}/edge-profile",
        ] {
            assert!(
                format_desktop_exec_argv("/usr/bin/flatpak", &[bad_arg.to_string()]).is_err(),
                "expected placeholder rejection for {}",
                bad_arg
            );
        }
        let bad_browser = SoftwareBrowserOption {
            id: "com.microsoft.Edge".into(),
            label: "Edge".into(),
            kind: "flatpak".into(),
            installed: true,
            recommended: true,
            exec_hint: "/usr/bin/flatpak".into(),
            profile_dir: "${HOME}/.var/app/com.microsoft.Edge/config/lindeck-bilibili".into(),
        };
        assert!(build_webapp_launch_args(
            &bad_browser,
            BILIBILI_WEB_TARGET_URL,
            BILIBILI_WEB_WM_CLASS,
            true,
            false
        )
        .is_err());

        // 3. `update_software_profile_with_roots` rejects uninstall.exe, control chars, and out-of-prefix .exe
        let app_dir = software_app_dir_with_data(&data, BILIBILI_APP_ID);
        let prefix_dir = software_prefix_dir(&app_dir);
        let bili_dir = prefix_dir.join("pfx/drive_c/Program Files/bilibili");
        std::fs::create_dir_all(&bili_dir).unwrap();
        let real_exe = bili_dir.join("Bilibili.exe");
        let uninst_exe = bili_dir.join("uninstall.exe");
        let external_exe = root.join("OutsideApp.exe");
        std::fs::write(&real_exe, build_synthetic_pe(1024, 128)).unwrap();
        std::fs::write(&uninst_exe, build_synthetic_pe(512, 128)).unwrap();
        std::fs::write(&external_exe, build_synthetic_pe(512, 128)).unwrap();

        assert!(update_software_profile_with_roots(
            &db,
            SoftwareProfileUpdateReq {
                app_id: BILIBILI_APP_ID.into(),
                detected_exe_path: Some(uninst_exe.to_string_lossy().into_owned()),
                ..Default::default()
            },
            &home,
            &data,
        )
        .is_err());
        assert!(update_software_profile_with_roots(
            &db,
            SoftwareProfileUpdateReq {
                app_id: BILIBILI_APP_ID.into(),
                detected_exe_path: Some(external_exe.to_string_lossy().into_owned()),
                ..Default::default()
            },
            &home,
            &data,
        )
        .is_err());
        assert!(update_software_profile_with_roots(
            &db,
            SoftwareProfileUpdateReq {
                app_id: BILIBILI_APP_ID.into(),
                detected_exe_path: Some(format!("{}\n", real_exe.display())),
                ..Default::default()
            },
            &home,
            &data,
        )
        .is_err());
        let ok_prof = update_software_profile_with_roots(
            &db,
            SoftwareProfileUpdateReq {
                app_id: BILIBILI_APP_ID.into(),
                detected_exe_path: Some(real_exe.to_string_lossy().into_owned()),
                ..Default::default()
            },
            &home,
            &data,
        )
        .expect("valid in-prefix Bilibili.exe");
        assert_eq!(
            ok_prof.detected_exe_path.as_deref(),
            Some(
                std::fs::canonicalize(&real_exe)
                    .unwrap()
                    .to_string_lossy()
                    .as_ref()
            )
        );

        // 4. Symlinked `lindeck-bilibili` -> external dir MUST be rejected by `clear_software_cache("webapp")`
        //    leaving external target 100% untouched!
        std::fs::create_dir_all(sys_fp.join("com.microsoft.Edge/current")).unwrap();
        let edge_cfg = home.join(".var/app/com.microsoft.Edge/config");
        std::fs::create_dir_all(&edge_cfg).unwrap();
        let ext_target = root.join("external_cache_victim");
        let ext_cache_file = ext_target.join("Default/Cache/keep.bin");
        std::fs::create_dir_all(ext_cache_file.parent().unwrap()).unwrap();
        std::fs::write(&ext_cache_file, b"MUST_NOT_BE_CLEARED").unwrap();

        #[cfg(unix)]
        {
            let link_profile = edge_cfg.join(BILIBILI_WEBAPP_PROFILE_LEAF);
            std::os::unix::fs::symlink(&ext_target, &link_profile).unwrap();
            assert!(
                clear_software_cache_with_roots(
                    &db,
                    BILIBILI_APP_ID,
                    "webapp",
                    &home,
                    &data,
                    &sys_fp,
                    false,
                    link_profile.to_str(),
                )
                .is_err(),
                "clear_software_cache must reject symlinked lindeck-bilibili"
            );
            assert!(
                ext_cache_file.is_file(),
                "external symlink target MUST remain untouched after rejected cache clear"
            );
            // Uninstall WebApp still safely unlinks the symlink itself without touching external target
            let xdg_data = home.join(".local/share");
            let uninst_res = uninstall_software_mode_with_roots(
                &db,
                BILIBILI_APP_ID,
                "webapp",
                true,
                &home,
                &data,
                Some(&xdg_data),
                Some(&xdg_cfg),
                &sys_fp,
                false,
                false,
                link_profile.to_str(),
            )
            .expect("uninstall webapp safely unlinks symlink");
            assert_eq!(uninst_res.freed_bytes, 0);
            assert!(std::fs::symlink_metadata(&link_profile).is_err());
            assert!(
                ext_cache_file.is_file(),
                "external target MUST remain untouched after unlinking symlink"
            );
        }

        // 5. Verify core operations do NOT write duplicate `audit_log` rows (commands.rs is sole audit boundary)
        let _ = clear_software_cache_with_roots(
            &db,
            BILIBILI_APP_ID,
            "installer",
            &home,
            &data,
            &sys_fp,
            false,
            None,
        )
        .expect("clear installer");
        let _ = reset_software_windows_prefix_with_roots(&db, BILIBILI_APP_ID, true, &home, &data)
            .expect("reset prefix");
        let audit_rows = db.list_audit(Some("software"), 50).expect("list audit");
        assert!(
            audit_rows.is_empty(),
            "core/software.rs must NOT insert duplicate audit rows; found {:?}",
            audit_rows.len()
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
