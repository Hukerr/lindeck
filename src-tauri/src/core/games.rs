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
use crate::core::host_cmd::host_command;
use crate::core::steam::discover_steam_libraries;
use crate::core::steam_vdf::{
    compute_shortcut_rungameid, discover_proton_tools, discover_steam_accounts,
    find_primary_steam_root, is_steam_running, launch_steam_rungameid,
    read_compat_tool_mapping_file, read_shortcuts_file, relaunch_steam_silent,
    retarget_shortcut_file, shutdown_steam_gracefully, upsert_compat_tool_mapping_file,
    upsert_shortcut_file, ProtonToolOption, SteamAccountInfo, SteamShortcutEntry,
    UpsertShortcutParams,
};
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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
    pub desktop_shortcut_exists: bool,
    pub compatdata_exists: bool,
    pub compatdata_path: Option<String>,
    pub tags: Vec<String>,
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

static INSTALLER_DOWNLOAD_PROGRESS: OnceLock<Mutex<GameInstallerDownloadProgress>> =
    OnceLock::new();

fn installer_progress_lock() -> &'static Mutex<GameInstallerDownloadProgress> {
    INSTALLER_DOWNLOAD_PROGRESS
        .get_or_init(|| Mutex::new(GameInstallerDownloadProgress::default()))
}

/// Read current in-flight official game installer download progress.
pub fn get_game_installer_download_progress() -> GameInstallerDownloadProgress {
    installer_progress_lock().lock().clone()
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
                "proton_experimental".into(),
                "proton_10".into(),
                "proton_11".into(),
                "proton_9".into(),
                "GE-Proton".into(),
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
                    summary: "使用官方米哈游启动器（HoYoPlay 国服版）配合 Steam 原生 Proton / GE-Proton 直接运行，无需任何反作弊绕过或补丁；Steam Deck 1280×800 中画质约 40–55 FPS，低画质可稳 60 FPS。".into(),
                    caveats: vec![
                        "游戏本体约 100–130 GB，安装与解压需预留至少 140 GB 可用空间。".into(),
                        "安装时务必改到外置路径（如 Z:\\home\\deck\\Games\\GenshinImpact 或 TF 卡 Z:\\run\\media\\<卡名>\\Games\\GenshinImpact），切勿装在默认 C 盘（compatdata 内）！".into(),
                        "大版本更新后若遇 c0000355 或启动器白屏，在下方快捷方式一键切换 Proton Experimental / Proton 10 / GE-Proton 即可。".into(),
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
                "首次启动或大版本更新后，Mesa 会自动编译 Vulkan 着色器，出现 1–3 分钟黑屏或白屏属正常现象，请耐心等待不要强制关闭。".into(),
                "切勿将 120 GB 游戏本体装在 Proton 默认 C:\\Program Files（即 compatdata 前缀内），务必改到外置路径 Z:\\home\\deck\\Games\\GenshinImpact 或 TF 卡 Z:\\run\\media\\<卡名>\\Games\\GenshinImpact！".into(),
                "若更新后遇到 c0000355 报错或启动器白屏，直接在「已托管快捷方式」中一键切换 Proton Experimental / Proton 10 / GE-Proton 即可恢复。".into(),
            ],
            gamepad_checklist: vec![
                "点击 LinDeck「直接启动」或生成的桌面图标，会通过 steam://rungameid/... 拉起 Steam Input 自动激活手柄（已自动写入 AllowDesktopConfig=0）。".into(),
                "在米哈游启动器界面，可直接用触屏点击「开始游戏」，或按住 STEAM 键 + 右触控板临时移动鼠标。".into(),
                "首次进入提瓦特必做：用触屏打开派蒙菜单（或按 STEAM + 左方向键 = Esc）→ 设置 → 控制 → 控制设备 → 切换为「手柄」，并正常退出设置菜单使其持久化保存。".into(),
                "桌面模式应急热键：若进入游戏后仍停留在键鼠模式，长按右侧菜单键 ≡（Start）约 2–3 秒即可在桌面键鼠与手柄模式间瞬间切换。".into(),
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
                "已于 2026 年 6 月随 v3.0 正式登陆 Steam 商店（Steam Deck Playable 认证且支持跨平台存档）；国服官服也可沿用米哈游启动器 + 原生 Proton 方案，后续版本将接入专属引导。".into(),
            ],
        },
        GameRecipe {
            id: "hsr".into(),
            name: "《崩坏：星穹铁道》".into(),
            subtitle: "Honkai: Star Rail · 如实标注原生 Proton 限制".into(),
            featured: false,
            roadmap_only: true,
            compat_tier: CompatTier::AntiCheatBlockedOnStockProton,
            compat_label: "暂不兼容原生 Proton".into(),
            disk_required_gb: 90,
            default_edition_id: "cloud-or-stream".into(),
            recommended_proton_order: vec![],
            recommended_install_subpath: "Games/StarRail".into(),
            editions: vec![],
            first_boot_checklist: vec![],
            gamepad_checklist: vec![],
            caveats: vec![
                "官方反作弊机制当前会阻断 SteamOS 原生 Proton 运行；LinDeck 绝不提供任何反作弊绕过手段。建议通过官方《云·星穹铁道》、Windows 双系统或局域网串流（Steam Remote Play / Moonlight）游玩。".into(),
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
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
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

/// Build safe Proton `LaunchOptions`, guaranteeing `STEAM_COMPAT_MOUNTS=/run/media/ %command%` when enabled.
pub fn build_proton_launch_options(
    extra_launch_options: Option<&str>,
    enable_microsd_mount: bool,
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

    if extra.is_empty() {
        return Ok(format!("{} %command%", PROTON_MICROSD_MOUNT_PREFIX));
    }
    if extra.contains("STEAM_COMPAT_MOUNTS=") {
        if extra.contains("%command%") {
            return Ok(extra.to_string());
        }
        return Ok(format!("{} %command%", extra));
    }
    if extra.contains("%command%") {
        Ok(format!("{} {}", PROTON_MICROSD_MOUNT_PREFIX, extra))
    } else {
        Ok(format!(
            "{} %command% {}",
            PROTON_MICROSD_MOUNT_PREFIX, extra
        ))
    }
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
                    scan_dir_shallow_for_game_exes(&candidate_dir, 2, true, &mut seen, &mut out);
                }
            }
        }
    }

    // Sort: external installs first, launcher.exe / YuanShen.exe prioritized
    out.sort_by(|a, b| {
        a.inside_compatdata
            .cmp(&b.inside_compatdata)
            .then_with(|| a.kind.cmp(&b.kind))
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

fn classify_shortcut_recipe(entry: &SteamShortcutEntry) -> (Option<String>, Option<String>, bool) {
    let combined = format!(
        "{} {} {}",
        entry.app_name, entry.exe_unquoted, entry.launch_options
    )
    .to_ascii_lowercase();

    let is_cloud = combined.contains("ys.mihoyo.com/cloud")
        || entry.app_name.contains("云·原神")
        || entry.app_name.contains("云原神");
    if is_cloud {
        return (Some("genshin-impact".into()), Some("cn-cloud".into()), true);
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
        return (Some("genshin-impact".into()), Some(edition.into()), false);
    }

    if entry.tags.iter().any(|t| t.eq_ignore_ascii_case("LinDeck")) {
        return (Some("custom-windows-game".into()), None, false);
    }

    (None, None, false)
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
    let steam_root = find_primary_steam_root(home_dir);
    let accounts = steam_root
        .as_deref()
        .map(discover_steam_accounts)
        .unwrap_or_default();
    let active_account = accounts.first().cloned();
    let active_account_id = active_account.as_ref().map(|a| a.account_id.clone());

    let proton_tools = discover_proton_tools(home_dir, steam_root.as_deref(), steam_libraries);
    let recommended_proton_tool = proton_tools
        .iter()
        .find(|t| t.recommended)
        .or_else(|| proton_tools.first())
        .map(|t| t.tool_id.clone())
        .unwrap_or_else(|| "proton_experimental".into());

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
            let (recipe_id, edition_id, is_cloud_shortcut) = classify_shortcut_recipe(&s);
            let proton_tool = compat_map
                .get(&s.appid_u32)
                .map(|c| c.name.clone())
                .filter(|n| !n.trim().is_empty());
            let has_microsd_mount = s.launch_options.contains("STEAM_COMPAT_MOUNTS=");
            let is_installer_target =
                !is_cloud_shortcut && is_generic_installer_exe_name(&s.exe_unquoted);
            let compatdata_path = find_compatdata_dir(steam_libraries, s.appid_u32);
            let desktop_shortcut_exists =
                check_desktop_shortcut_exists(home_dir, xdg_data_home, s.appid_u32, &s.app_name);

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
                desktop_shortcut_exists,
                compatdata_exists: compatdata_path.is_some(),
                compatdata_path,
                tags: s.tags,
            }
        })
        .collect();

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
    shutdown_steam_gracefully(home_dir, 8000)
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

/// Core testable implementation of `register_non_steam_game`.
pub fn register_non_steam_game_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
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
    let proton_tool = req.proton_tool.trim();
    if proton_tool.is_empty() {
        return Err(CoreError::InvalidInput("请选择要绑定的 Proton 兼容层".into()));
    }

    let launch_options =
        build_proton_launch_options(req.extra_launch_options.as_deref(), req.enable_microsd_mount)?;

    let steam_root = find_primary_steam_root(home_dir).ok_or_else(|| {
        CoreError::NotFound("未检测到本机 Steam 安装目录（~/.local/share/Steam）".into())
    })?;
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

    upsert_compat_tool_mapping_file(&config_vdf, entry.appid_u32, proton_tool)?;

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

    let message = if steam_restarted {
        format!(
            "已将「{}」写入 Steam 并绑定 {}（已备份原配置并自动重启 Steam 生效）",
            entry.app_name, proton_tool
        )
    } else {
        format!(
            "已将「{}」写入 Steam 并绑定 {}（已自动备份 .lindeck.bak）",
            entry.app_name, proton_tool
        )
    };

    Ok(RegisterNonSteamGameResult {
        appid_u32: entry.appid_u32,
        rungameid: entry.rungameid,
        app_name: entry.app_name,
        exe_path: exe_str,
        proton_tool: proton_tool.to_string(),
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
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝非 HTTPS 官方安装器链接：{}",
            trimmed
        )));
    };
    if rest.contains(['\r', '\n', '\0', ' ']) {
        return Err(CoreError::SecurityViolation(
            "官方安装器链接包含非法空白或控制字符".into(),
        ));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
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
    let home = resolve_home_dir();
    let removable = discover_removable_media_dirs();
    let libs = discover_steam_libraries(&home);
    let steam_running = is_steam_running(&home);
    let xdg = read_xdg_data_home_env();
    inspect_game_hub_with_roots(
        &home,
        &removable,
        &libs,
        steam_running,
        xdg.as_deref(),
        Path::new("/var/lib/flatpak/app"),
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
        for _hop in 0..4 {
            validate_official_installer_cdn_url(&current_url).map_err(&finish_err)?;
            let out = host_command("curl")
                .args([
                    "-sS",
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

            let headers = String::from_utf8_lossy(&out.stdout);
            if let Some(next_loc) = parse_http_redirect_location(&headers) {
                validate_official_installer_cdn_url(&next_loc).map_err(&finish_err)?;
                current_url = next_loc;
                if current_url
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .ends_with(".exe")
                {
                    resolved_cdn_url = Some(current_url.clone());
                    break;
                }
            } else {
                if current_url
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .ends_with(".exe")
                {
                    resolved_cdn_url = Some(current_url.clone());
                }
                break;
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
                if total_bytes == 0 || existing_size == total_bytes {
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

        // If stale .part is larger than remote total_bytes, discard it before resuming
        if total_bytes > 0 {
            if let Ok(m) = std::fs::metadata(&part_path) {
                if m.len() > total_bytes {
                    let _ = std::fs::remove_file(&part_path);
                }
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

/// Register a Windows `.exe` (installer or installed game) as a Steam Non-Steam Game with Proton + microSD mount.
pub fn register_non_steam_game(
    req: RegisterNonSteamGameRequest,
) -> CoreResult<RegisterNonSteamGameResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        register_non_steam_game_with_roots(&home, xdg.as_deref(), req, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = req;
        Err(CoreError::UnsupportedPlatform(
            "写入 Steam 非 Steam 游戏快捷方式仅在 SteamOS / Linux 环境下可用".into(),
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
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&games_dir).unwrap();
        std::fs::create_dir_all(flatpak_sys.join("com.google.Chrome/current")).unwrap();

        std::fs::write(
            steam.join("steamapps/appmanifest_1493710.acf"),
            "\"AppState\" { \"appid\" \"1493710\" \"name\" \"Proton Experimental\" \"installdir\" \"Proton - Experimental\" }",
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

        // 2. Stage 1: Register installer .exe + create Desktop shortcut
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

        assert_eq!(reg.launch_options, "STEAM_COMPAT_MOUNTS=/run/media/ %command%");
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
}
