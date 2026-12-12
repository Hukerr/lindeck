//! Pure-Rust Foolproof Steam Deck Mod Manager core (ZERO Tauri runtime imports).
//!
//! Shares canonical registry & lockfile contract with the `LinDeck 助手` Decky plugin
//! (`decky-companion/py_modules/mod_worker.py`):
//! - Registry: `$XDG_DATA_HOME/lindeck/mods/registry.json` (fallback `~/.local/share/lindeck/mods/registry.json`)
//! - Lockfile: `$XDG_DATA_HOME/lindeck/mods/registry.lock` (`libc::flock` on Unix)
//! - Staging:  `<library_root>/.lindeck-mods-staging/<appid>/<mod_id>/`
//! - Backups:  `<library_root>/.lindeck-mods-backups/<appid>/`

use crate::core::archive::{
    detect_archive_format, extract_archive_windows_style, list_archive_entry_paths_untruncated,
    read_archive_member_bytes, strip_archive_extension,
};
use crate::core::env::{resolve_data_dir, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{
    discover_steam_game_folders, ensure_user_writable_path, SteamGameFolders,
};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use crate::core::steam::{discover_steam_libraries, is_protected_steam_appid};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;
use uuid::Uuid;

pub const MOD_REGISTRY_SCHEMA_VERSION: u32 = 1;
const MAX_ARCHIVE_SCAN_ENTRIES: usize = 20_000;
const MAX_MEMBER_PEEK_BYTES: usize = 128 * 1024;
const MAX_DOWNLOAD_CANDIDATES: usize = 60;
const MAX_PREVIEW_FILES: usize = 80;
const MAX_MOD_FOLDER_DEPTH: usize = 32;

/// Known Windows proxy/hook DLL stems that require `WINEDLLOVERRIDES="<dll>=n,b"` under Proton.
const KNOWN_PROXY_DLLS: &[&str] = &[
    "dinput8",
    "winhttp",
    "version",
    "winmm",
    "dxgi",
    "dwmapi",
    "xinput1_3",
    "bink2w64",
    "dsound",
    "dbghelp",
];

/// Top-level structural game directories that must NOT be stripped as junk archive wrappers.
const STRUCTURAL_ROOT_DIRS: &[&str] = &[
    "archive",
    "r6",
    "red4ext",
    "bin",
    "engine",
    "content",
    "paks",
    "~mods",
    "mods",
    "natives",
    "nativepc",
    "reframework",
    "bepinex",
    "data",
    "skse",
    "f4se",
    "sfse",
    "nvse",
    "ue4ss",
    "plugins",
    "parts",
    "chr",
    "param",
    "event",
    "map",
    "msg",
    "sfx",
    "sound",
    "lml",
    "modules",
    "left4dead2",
    "b1",
    "pal",
    "sb",
    "phoenix",
    "end",
    "sandfall",
    "fsd",
    "oblivionremastered",
];

/// Allowlisted external mod source domains for safe browser opening.
const ALLOWED_EXTERNAL_HOSTS: &[&str] = &[
    "steamcommunity.com",
    "www.nexusmods.com",
    "nexusmods.com",
    "thunderstore.io",
    "www.curseforge.com",
    "curseforge.com",
    "modrinth.com",
    "gamebanana.com",
    "smapi.io",
    "www.xiaoheihe.cn",
    "xiaoheihe.cn",
    "www.bilibili.com",
    "bbs.nga.cn",
    "bbs.3dmgame.com",
    "flathub.org",
];

// ==================== Shared Registry v1 Contract (Rust <-> Decky Python) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModRegistry {
    pub schema_version: u32,
    pub updated_at: String,
    pub games: BTreeMap<String, ManagedModGame>,
}

impl Default for ModRegistry {
    fn default() -> Self {
        Self {
            schema_version: MOD_REGISTRY_SCHEMA_VERSION,
            updated_at: String::new(),
            games: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ManagedModGame {
    pub appid: String,
    pub name: String,
    pub install_path: String,
    pub proton_drive_c: Option<String>,
    pub library_root: String,
    pub engine: String,
    pub mods: Vec<ManagedModEntry>,
    pub deployed_files: BTreeMap<String, DeployedFileRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ManagedModEntry {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub mod_type: String,
    pub target_root: String,
    pub target_rel_dir: String,
    pub staging_dir: String,
    pub files: Vec<StagedModFile>,
    pub dll_overrides: Vec<String>,
    pub source_archive: String,
    pub installed_at: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct StagedModFile {
    pub rel_path: String,
    pub sha256: String,
    #[serde(alias = "size_bytes")]
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DeployedFileRecord {
    pub owner_mod_id: String,
    pub backup_rel_path: Option<String>,
    /// `"hardlink"` | `"copy"`
    pub method: String,
}

// ==================== API View & Request/Response Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LaunchOptionRecommendation {
    pub appid: String,
    pub required: bool,
    pub dll_overrides: Vec<String>,
    pub extra_args: Vec<String>,
    pub recommended_string: String,
    pub current_steam_launch_options: Option<String>,
    pub is_configured_in_steam: bool,
    pub missing_items: Vec<String>,
    pub guide_steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModItemView {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub mod_type: String,
    pub target_root: String,
    pub target_rel_dir: String,
    pub target_full_dir: String,
    pub staging_dir: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub dll_overrides: Vec<String>,
    pub source_archive: String,
    pub installed_at: String,
    pub notes: String,
    pub conflict_file_count: usize,
    pub conflicting_mod_names: Vec<String>,
    pub deploy_method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModdableGameView {
    pub appid: String,
    pub name: String,
    pub cn_name: Option<String>,
    pub install_path: String,
    pub proton_drive_c: Option<String>,
    pub library_root: String,
    pub is_removable_lib: bool,
    pub engine: String,
    pub engine_label: String,
    pub ue_subdir: Option<String>,
    pub default_mod_rel_dir: String,
    pub default_mod_full_dir: String,
    pub is_running: bool,
    pub workshop_supported: bool,
    pub workshop_url: Option<String>,
    pub mods: Vec<ModItemView>,
    pub total_mods: usize,
    pub enabled_mods: usize,
    pub conflict_count: usize,
    pub recommended_launch_options: LaunchOptionRecommendation,
    pub disk_size_bytes: u64,
    pub staging_bytes: u64,
    pub missing_proton_prefix: bool,
    pub sd_card_unmounted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModManagerOverview {
    pub games: Vec<ModdableGameView>,
    pub total_games: usize,
    pub total_mods: usize,
    pub enabled_mods: usize,
    pub registry_path: String,
    pub decky_companion_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DownloadModCandidate {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub modified_ts: i64,
    pub quick_hint: String,
    pub guessed_game_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModInspectionWarning {
    /// `"danger"` | `"warn"` | `"info"`
    pub level: String,
    pub code: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModMatchCandidate {
    pub appid: String,
    pub game_name: String,
    pub cn_name: Option<String>,
    pub engine: String,
    pub engine_label: String,
    pub install_path: String,
    pub proton_drive_c: Option<String>,
    pub library_root: String,
    pub score: u32,
    /// `"high"` | `"medium"` | `"manual"`
    pub confidence: String,
    pub match_reason: String,
    pub mod_type: String,
    pub target_root: String,
    pub target_rel_dir: String,
    pub target_preview_path: String,
    pub missing_proton_prefix: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModSourceInspection {
    pub source_path: String,
    pub source_name: String,
    /// `"archive"` | `"file"` | `"folder"`
    pub source_kind: String,
    pub suggested_mod_name: String,
    pub detected_ecosystem: String,
    pub mod_type: String,
    pub strip_prefix: Option<String>,
    pub file_count: usize,
    pub total_bytes: u64,
    pub preview_files: Vec<String>,
    pub detected_dll_overrides: Vec<String>,
    pub detected_extra_launch_args: Vec<String>,
    pub candidates: Vec<ModMatchCandidate>,
    pub warnings: Vec<ModInspectionWarning>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstallModRequest {
    pub source_path: String,
    pub appid: String,
    pub mod_name: String,
    pub mod_type: String,
    pub target_root: String,
    pub target_rel_dir: String,
    pub strip_prefix: Option<String>,
    pub dll_overrides: Vec<String>,
    pub enable_after_install: bool,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModInstallResult {
    pub appid: String,
    pub mod_entry: ManagedModEntry,
    pub deployed_count: usize,
    pub hardlink_count: usize,
    pub copy_count: usize,
    pub backup_count: usize,
    pub staged_only_game_running: bool,
    pub recommended_launch_options: LaunchOptionRecommendation,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModToggleResult {
    pub appid: String,
    pub mod_id: String,
    pub enabled: bool,
    pub priority: i32,
    pub deployed_count: usize,
    pub restored_backup_count: usize,
    pub hardlink_count: usize,
    pub copy_count: usize,
    pub recommended_launch_options: LaunchOptionRecommendation,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModUninstallResult {
    pub appid: String,
    pub mod_id: String,
    pub mod_name: String,
    pub restored_backup_count: usize,
    pub freed_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorkshopQuickLink {
    pub appid: String,
    pub game_name: String,
    pub cn_name: Option<String>,
    pub workshop_url: String,
    pub web_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModSourceGuideItem {
    pub id: String,
    pub name: String,
    pub badge: String,
    pub category: String,
    pub url: String,
    pub summary: String,
    pub best_for: String,
    pub tips: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LegitimateModSourcesReport {
    pub workshop_games: Vec<WorkshopQuickLink>,
    pub sources: Vec<ModSourceGuideItem>,
    pub safety_rules: Vec<String>,
}

// ==================== Curated Game Profile Catalog (~46 Top Steam Deck Games) ====================

#[derive(Debug, Clone, Copy)]
struct KnownGameProfile {
    appid: u64,
    cn_name: &'static str,
    engine: &'static str,
    ue_subdir: Option<&'static str>,
    default_mod_rel_dir: &'static str,
    proton_mod_rel_dir: Option<&'static str>,
    extra_launch_args: &'static [&'static str],
    workshop_supported: bool,
    aliases: &'static [&'static str],
}

const KNOWN_GAME_PROFILES: &[KnownGameProfile] = &[
    KnownGameProfile {
        appid: 2358720,
        cn_name: "黑神话：悟空",
        engine: "unreal",
        ue_subdir: Some("b1"),
        default_mod_rel_dir: "b1/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &["-fileopenlog"],
        workshop_supported: false,
        aliases: &["黑神话", "悟空", "wukong", "blackmyth", "black myth", "b1"],
    },
    KnownGameProfile {
        appid: 1091500,
        cn_name: "赛博朋克 2077",
        engine: "cyberpunk",
        ue_subdir: None,
        default_mod_rel_dir: "archive/pc/mod",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["赛博朋克", "2077", "cyberpunk", "cp2077", "cet", "red4ext"],
    },
    KnownGameProfile {
        appid: 413150,
        cn_name: "星露谷物语",
        engine: "stardew",
        ue_subdir: None,
        default_mod_rel_dir: "Mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["星露谷", "stardew", "smapi", "contentpatcher"],
    },
    KnownGameProfile {
        appid: 1086940,
        cn_name: "博德之门 3",
        engine: "bg3",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: Some(
            "users/steamuser/AppData/Local/Larian Studios/Baldur's Gate 3/Mods",
        ),
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["博德之门", "博德", "bg3", "baldurs", "baldur"],
    },
    KnownGameProfile {
        appid: 1245620,
        cn_name: "艾尔登法环",
        engine: "elden_ring",
        ue_subdir: None,
        default_mod_rel_dir: "Game/ModEngine2/mod",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["老头环", "艾尔登", "法环", "elden", "eldenring", "modengine2"],
    },
    KnownGameProfile {
        appid: 2246340,
        cn_name: "怪物猎人：荒野",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["荒野", "怪猎荒野", "怪物猎人荒野", "mhwilds", "wilds"],
    },
    KnownGameProfile {
        appid: 1446780,
        cn_name: "怪物猎人：崛起",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["崛起", "怪猎崛起", "曙光", "mhr", "mhrise", "sunbreak"],
    },
    KnownGameProfile {
        appid: 582010,
        cn_name: "怪物猎人：世界",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "nativePC",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["怪猎世界", "冰原", "怪物猎人世界", "mhw", "mhworld", "iceborne"],
    },
    KnownGameProfile {
        appid: 2050650,
        cn_name: "生化危机 4 重制版",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["生化4", "生化危机4", "里昂", "阿什莉", "艾达", "re4", "re4r"],
    },
    KnownGameProfile {
        appid: 883710,
        cn_name: "生化危机 2 重制版",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["生化2", "生化危机2", "克莱尔", "re2", "re2r"],
    },
    KnownGameProfile {
        appid: 952060,
        cn_name: "生化危机 3 重制版",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["生化3", "生化危机3", "吉尔", "re3", "re3r"],
    },
    KnownGameProfile {
        appid: 1196590,
        cn_name: "生化危机 8：村庄",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["生化8", "生化危机8", "村庄", "re8", "village"],
    },
    KnownGameProfile {
        appid: 2054970,
        cn_name: "龙之信条 2",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["龙之信条", "龙信", "dd2", "dogma"],
    },
    KnownGameProfile {
        appid: 601150,
        cn_name: "鬼泣 5",
        engine: "re_engine",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["鬼泣", "鬼泣5", "维吉尔", "但丁", "dmc5"],
    },
    KnownGameProfile {
        appid: 1623730,
        cn_name: "幻兽帕鲁",
        engine: "unreal",
        ue_subdir: Some("Pal"),
        default_mod_rel_dir: "Pal/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["帕鲁", "幻兽帕鲁", "palworld", "pal"],
    },
    KnownGameProfile {
        appid: 3489700,
        cn_name: "剑星",
        engine: "unreal",
        ue_subdir: Some("SB"),
        default_mod_rel_dir: "SB/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &["-fileopenlog"],
        workshop_supported: false,
        aliases: &["剑星", "伊芙", "stellarblade", "stellar blade", "sb"],
    },
    KnownGameProfile {
        appid: 990080,
        cn_name: "霍格沃茨之遗",
        engine: "unreal",
        ue_subdir: Some("Phoenix"),
        default_mod_rel_dir: "Phoenix/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["霍格沃茨", "哈利波特", "hogwarts", "phoenix"],
    },
    KnownGameProfile {
        appid: 1462040,
        cn_name: "最终幻想 7 重制版",
        engine: "unreal",
        ue_subdir: Some("End"),
        default_mod_rel_dir: "End/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["最终幻想7", "ff7r", "ff7remake", "蒂法", "爱丽丝"],
    },
    KnownGameProfile {
        appid: 2909400,
        cn_name: "最终幻想 7 重生",
        engine: "unreal",
        ue_subdir: Some("End"),
        default_mod_rel_dir: "End/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["ff7重生", "最终幻想7重生", "rebirth", "ff7rb"],
    },
    KnownGameProfile {
        appid: 1903340,
        cn_name: "光与影：33号远征队",
        engine: "unreal",
        ue_subdir: Some("Sandfall"),
        default_mod_rel_dir: "Sandfall/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["33号远征队", "远征队", "光与影", "expedition33", "sandfall"],
    },
    KnownGameProfile {
        appid: 2623190,
        cn_name: "上古卷轴 4：湮灭重制版",
        engine: "unreal",
        ue_subdir: Some("OblivionRemastered"),
        default_mod_rel_dir: "OblivionRemastered/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["湮灭", "老滚4", "上古卷轴4", "oblivion"],
    },
    KnownGameProfile {
        appid: 548430,
        cn_name: "深岩银河",
        engine: "unreal",
        ue_subdir: Some("FSD"),
        default_mod_rel_dir: "FSD/Content/Paks/~mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["深岩银河", "drg", "deeprock", "fsd"],
    },
    KnownGameProfile {
        appid: 2379780,
        cn_name: "小丑牌",
        engine: "balatro",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: Some("users/steamuser/AppData/Roaming/Balatro/Mods"),
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["小丑牌", "balatro", "steamodded", "smods", "lovely"],
    },
    KnownGameProfile {
        appid: 489830,
        cn_name: "上古卷轴 5：天际重制版",
        engine: "creation",
        ue_subdir: None,
        default_mod_rel_dir: "Data",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["上古卷轴", "老滚", "老滚5", "天际", "skyrim", "skse"],
    },
    KnownGameProfile {
        appid: 377160,
        cn_name: "辐射 4",
        engine: "creation",
        ue_subdir: None,
        default_mod_rel_dir: "Data",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["辐射4", "辐射", "fallout4", "fo4", "f4se"],
    },
    KnownGameProfile {
        appid: 22380,
        cn_name: "辐射：新维加斯",
        engine: "creation",
        ue_subdir: None,
        default_mod_rel_dir: "Data",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["新维加斯", "fnv", "falloutnv", "nvse"],
    },
    KnownGameProfile {
        appid: 1716740,
        cn_name: "星空",
        engine: "creation",
        ue_subdir: None,
        default_mod_rel_dir: "Data",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["星空", "starfield", "sfse"],
    },
    KnownGameProfile {
        appid: 367520,
        cn_name: "空洞骑士",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "BepInEx/plugins",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["空洞骑士", "空洞", "hollowknight", "hollow knight"],
    },
    KnownGameProfile {
        appid: 1030300,
        cn_name: "空洞骑士：丝之歌",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "BepInEx/plugins",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["丝之歌", "silksong"],
    },
    KnownGameProfile {
        appid: 632360,
        cn_name: "雨中冒险 2",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "BepInEx/plugins",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["雨中冒险", "ror2", "riskofrain"],
    },
    KnownGameProfile {
        appid: 892970,
        cn_name: "英灵神殿",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "BepInEx/plugins",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["英灵神殿", "valheim"],
    },
    KnownGameProfile {
        appid: 1966720,
        cn_name: "致命公司",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "BepInEx/plugins",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["致命公司", "lethalcompany", "lethal company"],
    },
    KnownGameProfile {
        appid: 1366540,
        cn_name: "戴森球计划",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "BepInEx/plugins",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["戴森球", "dsp", "dysonsphere"],
    },
    KnownGameProfile {
        appid: 1145360,
        cn_name: "哈迪斯",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "Content/Mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["哈迪斯", "hades"],
    },
    KnownGameProfile {
        appid: 1145350,
        cn_name: "哈迪斯 2",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "Content/Mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["哈迪斯2", "hades2", "hades ii"],
    },
    KnownGameProfile {
        appid: 292030,
        cn_name: "巫师 3：狂猎",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["巫师3", "巫师", "witcher3", "witcher"],
    },
    KnownGameProfile {
        appid: 1174180,
        cn_name: "荒野大镖客 2",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "lml",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["大镖客", "荒野大镖客", "rdr2"],
    },
    KnownGameProfile {
        appid: 294100,
        cn_name: "环世界",
        engine: "unity",
        ue_subdir: None,
        default_mod_rel_dir: "Mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["环世界", "边缘世界", "rimworld"],
    },
    KnownGameProfile {
        appid: 322330,
        cn_name: "饥荒联机版",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["饥荒", "dst", "dontstarve"],
    },
    KnownGameProfile {
        appid: 105600,
        cn_name: "泰拉瑞亚",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["泰拉瑞亚", "terraria", "tmodloader"],
    },
    KnownGameProfile {
        appid: 646570,
        cn_name: "杀戮尖塔",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["杀戮尖塔", "尖塔", "slaythespire"],
    },
    KnownGameProfile {
        appid: 289070,
        cn_name: "文明 6",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["文明6", "civ6", "civilization"],
    },
    KnownGameProfile {
        appid: 550,
        cn_name: "求生之路 2",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "left4dead2/addons",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["求生之路", "l4d2", "left4dead"],
    },
    KnownGameProfile {
        appid: 261550,
        cn_name: "骑马与砍杀 2：霸主",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "Modules",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: true,
        aliases: &["骑砍", "骑马与砍杀", "bannerlord"],
    },
    KnownGameProfile {
        appid: 814380,
        cn_name: "只狼：影逝二度",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "mods",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["只狼", "sekiro"],
    },
    KnownGameProfile {
        appid: 1817070,
        cn_name: "漫威蜘蛛侠重制版",
        engine: "generic",
        ue_subdir: None,
        default_mod_rel_dir: "",
        proton_mod_rel_dir: None,
        extra_launch_args: &[],
        workshop_supported: false,
        aliases: &["蜘蛛侠", "spiderman"],
    },
];

fn find_known_profile(appid: u64) -> Option<&'static KnownGameProfile> {
    KNOWN_GAME_PROFILES.iter().find(|p| p.appid == appid)
}

pub fn engine_display_label(engine: &str) -> &'static str {
    match engine {
        "unreal" => "虚幻引擎 (UE4/5)",
        "unity" => "Unity / BepInEx",
        "re_engine" => "Capcom RE 引擎",
        "creation" => "Bethesda Creation",
        "stardew" => "星露谷 SMAPI",
        "bg3" => "博德之门 3 (LSPK)",
        "cyberpunk" => "REDengine 4 (2077)",
        "elden_ring" => "FromSoftware (ME2)",
        "balatro" => "Balatro (Lovely/SMODS)",
        _ => "通用 Steam 游戏",
    }
}

// ==================== Registry Persistence & Advisory Lock (`flock`) ====================

/// Resolve canonical mods metadata directory (`$XDG_DATA_HOME/lindeck/mods`, fallback `~/.local/share/lindeck/mods`).
pub fn resolve_mods_data_dir() -> PathBuf {
    resolve_data_dir().join("mods")
}

pub fn resolve_registry_path(mods_data_dir: &Path) -> PathBuf {
    mods_data_dir.join("registry.json")
}

pub fn resolve_staging_root(library_root: &str, mods_data_dir: &Path, appid: &str) -> PathBuf {
    let trimmed = library_root.trim();
    if !trimmed.is_empty() {
        PathBuf::from(trimmed)
            .join(".lindeck-mods-staging")
            .join(appid)
    } else {
        mods_data_dir.join("staging").join(appid)
    }
}

pub fn resolve_backup_root(library_root: &str, mods_data_dir: &Path, appid: &str) -> PathBuf {
    let trimmed = library_root.trim();
    if !trimmed.is_empty() {
        PathBuf::from(trimmed)
            .join(".lindeck-mods-backups")
            .join(appid)
    } else {
        mods_data_dir.join("backups").join(appid)
    }
}

struct RegistryFileLock {
    #[cfg(unix)]
    file: fs::File,
    #[cfg(not(unix))]
    _file: Option<fs::File>,
}

impl RegistryFileLock {
    fn acquire(mods_data_dir: &Path) -> CoreResult<Self> {
        fs::create_dir_all(mods_data_dir)?;
        let lock_path = mods_data_dir.join("registry.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)?;

        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
            if rc != 0 {
                return Err(CoreError::Io(std::io::Error::last_os_error()));
            }
            Ok(Self { file })
        }

        #[cfg(not(unix))]
        {
            Ok(Self { _file: Some(file) })
        }
    }
}

impl Drop for RegistryFileLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            unsafe {
                let _ = libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
            }
        }
    }
}

pub fn load_registry_from(mods_data_dir: &Path) -> CoreResult<ModRegistry> {
    let path = resolve_registry_path(mods_data_dir);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return Ok(ModRegistry::default());
    };
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(
            "拒绝读取符号链接 registry.json".into(),
        ));
    }
    let content = fs::read_to_string(&path)?;
    if content.trim().is_empty() {
        return Ok(ModRegistry::default());
    }
    let mut reg: ModRegistry = serde_json::from_str(&content)?;
    if reg.schema_version == 0 {
        reg.schema_version = MOD_REGISTRY_SCHEMA_VERSION;
    }
    Ok(reg)
}

pub fn save_registry_atomic(mods_data_dir: &Path, registry: &mut ModRegistry) -> CoreResult<()> {
    fs::create_dir_all(mods_data_dir)?;
    registry.schema_version = MOD_REGISTRY_SCHEMA_VERSION;
    registry.updated_at = Utc::now().to_rfc3339();

    let final_path = resolve_registry_path(mods_data_dir);
    if let Ok(meta) = fs::symlink_metadata(&final_path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(
                "拒绝覆盖符号链接 registry.json".into(),
            ));
        }
    }
    let tmp_path = mods_data_dir.join(format!(".registry.json.tmp.{}", Uuid::new_v4()));
    let json = serde_json::to_string_pretty(registry)?;

    {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
    }

    if let Err(e) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io(e));
    }
    Ok(())
}

// ==================== Path Validation, Hashing & Security Helpers ====================

/// Strictly validate a relative mod file or target subdir path (rejects `..`, leading `/`,
/// Windows drive letters, NUL/control chars).
pub fn validate_relative_mod_path(raw: &str) -> CoreResult<String> {
    let cleaned = raw.trim().replace('\\', "/");
    if cleaned.is_empty() {
        return Ok(String::new());
    }
    if cleaned.contains('\0') || cleaned.contains('\n') || cleaned.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "模组路径包含非法控制字符，操作已拦截".into(),
        ));
    }
    let mut rel = cleaned.as_str();
    while let Some(rest) = rel.strip_prefix("./") {
        rel = rest;
    }
    if rel.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "禁止绝对路径作为模组相对路径：{}",
            raw
        )));
    }
    if rel.len() >= 2 && rel.as_bytes()[0].is_ascii_alphabetic() && rel.as_bytes()[1] == b':' {
        return Err(CoreError::SecurityViolation(format!(
            "禁止带盘符的路径作为模组相对路径：{}",
            raw
        )));
    }

    let mut normalized_parts = Vec::new();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(CoreError::SecurityViolation(format!(
                "检测到路径穿越 '..'，已拒绝模组操作：{}",
                raw
            )));
        }
        normalized_parts.push(seg);
    }

    Ok(normalized_parts.join("/"))
}

fn validate_appid(appid: &str) -> CoreResult<String> {
    let trimmed = appid.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_digit()) || trimmed.len() > 16 {
        return Err(CoreError::InvalidInput(format!(
            "无效的 Steam AppID：{}",
            appid
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_mod_id(mod_id: &str) -> CoreResult<String> {
    let trimmed = mod_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(CoreError::InvalidInput(format!(
            "无效的模组 ID：{}",
            mod_id
        )));
    }
    Ok(trimmed.to_string())
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn sha256_file_hex(path: &Path) -> CoreResult<(String, u64)> {
    let mut f = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((format!("{:x}", hasher.finalize()), total))
}

fn sanitize_folder_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "Mod".into()
    } else {
        trimmed
    }
}

/// Ensure every existing component from `base` through `rel` is NOT a symlink escaping `base`,
/// and optionally reject a leaf symlink at `target`.
fn ensure_no_escaping_symlink_under_checked(
    base: &Path,
    target: &Path,
    reject_leaf_symlink: bool,
) -> CoreResult<()> {
    let base_canon = fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    let Ok(rel) = target.strip_prefix(base) else {
        return Err(CoreError::SecurityViolation(format!(
            "目标路径越界逃逸根目录：{}",
            target.display()
        )));
    };
    let comps: Vec<Component> = rel.components().collect();
    let mut cursor = base.to_path_buf();
    for (idx, comp) in comps.iter().enumerate() {
        let is_last = idx + 1 == comps.len();
        match comp {
            Component::Normal(seg) => {
                cursor.push(seg);
                if let Ok(meta) = fs::symlink_metadata(&cursor) {
                    if meta.file_type().is_symlink() {
                        if is_last && reject_leaf_symlink {
                            return Err(CoreError::SecurityViolation(format!(
                                "拒绝操作符号链接目标：{}",
                                cursor.display()
                            )));
                        }
                        let resolved = fs::canonicalize(&cursor).map_err(|_| {
                            CoreError::SecurityViolation(format!(
                                "检测到无法解析的符号链接，已阻止写入：{}",
                                cursor.display()
                            ))
                        })?;
                        if !resolved.starts_with(&base_canon) {
                            return Err(CoreError::SecurityViolation(format!(
                                "检测到逃逸游戏目录的符号链接，已阻止写入：{}",
                                cursor.display()
                            )));
                        }
                    }
                }
            }
            Component::ParentDir => {
                return Err(CoreError::SecurityViolation(
                    "检测到路径穿越组件 '..'".into(),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn ensure_no_escaping_symlink_under(base: &Path, target: &Path) -> CoreResult<()> {
    ensure_no_escaping_symlink_under_checked(base, target, true)
}

/// Resolve a Windows-authored relative path inside `root` with Linux case-insensitive segment folding
/// so `Data/textures/foo.dds` matches an existing `Data/Textures` folder on case-sensitive `ext4`.
fn resolve_case_folded_target_path(root: &Path, rel_path: &str) -> PathBuf {
    let mut current = root.to_path_buf();
    let segments: Vec<&str> = rel_path.split('/').filter(|s| !s.is_empty()).collect();

    for (idx, seg) in segments.iter().enumerate() {
        let exact = current.join(seg);
        if fs::symlink_metadata(&exact).is_ok() {
            current = exact;
            continue;
        }
        // Only try case-insensitive lookup if parent directory currently exists
        let mut matched: Option<PathBuf> = None;
        if current.is_dir() {
            let want_lower = seg.to_lowercase();
            let want_dir = idx + 1 < segments.len();
            if let Ok(rd) = fs::read_dir(&current) {
                for entry in rd.flatten() {
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    if fname.to_lowercase() == want_lower {
                        let cand = entry.path();
                        let is_symlink = fs::symlink_metadata(&cand)
                            .map(|m| m.file_type().is_symlink())
                            .unwrap_or(false);
                        if !want_dir || cand.is_dir() || is_symlink {
                            matched = Some(cand);
                            break;
                        }
                    }
                }
            }
        }
        current = matched.unwrap_or(exact);
    }

    current
}

fn join_rel_paths(a: &str, b: &str) -> String {
    let a = a.trim_matches('/');
    let b = b.trim_matches('/');
    if a.is_empty() {
        b.to_string()
    } else if b.is_empty() {
        a.to_string()
    } else {
        format!("{}/{}", a, b)
    }
}

fn posix_join_display(root: &str, rel: &str) -> String {
    let r = root.trim_end_matches(['/', '\\']);
    let rel_clean = rel.trim_matches('/');
    if rel_clean.is_empty() {
        r.to_string()
    } else if r.is_empty() {
        rel_clean.to_string()
    } else {
        format!("{}/{}", r, rel_clean)
    }
}

fn is_junk_entry(rel_path: &str) -> bool {
    let lower = rel_path.replace('\\', "/").to_lowercase();
    for seg in lower.split('/') {
        if seg == "__macosx"
            || seg == ".ds_store"
            || seg == "thumbs.db"
            || seg == "desktop.ini"
            || seg.starts_with("._")
        {
            return true;
        }
    }
    false
}

/// Detect known Windows hook/proxy DLL stems from a list of relative file paths.
pub fn detect_dll_overrides_from_paths(paths: &[String]) -> Vec<String> {
    let mut found = BTreeSet::new();
    for p in paths {
        let lower = p.replace('\\', "/").to_lowercase();
        let fname = lower.rsplit('/').next().unwrap_or(&lower);
        if let Some(stem) = fname.strip_suffix(".dll") {
            if KNOWN_PROXY_DLLS.contains(&stem) {
                found.insert(stem.to_string());
            }
        }
    }
    found.into_iter().collect()
}

// ==================== Running-Game Guard (`/proc`) ====================

/// Pure helper checking whether a `/proc/<pid>/environ` or `/proc/<pid>/cmdline` buffer
/// belongs to Steam `appid`.
pub fn proc_bytes_indicate_appid_running(
    environ_bytes: &[u8],
    cmdline_bytes: &[u8],
    appid: &str,
) -> bool {
    let target_steam = format!("SteamAppId={}", appid);
    let target_compat = format!("STEAM_COMPAT_APP_ID={}", appid);
    for entry in environ_bytes.split(|&b| b == 0) {
        if let Ok(s) = std::str::from_utf8(entry) {
            if s == target_steam || s == target_compat {
                return true;
            }
        }
    }
    let target_reaper = format!("AppId={}", appid);
    for arg in cmdline_bytes.split(|&b| b == 0) {
        if let Ok(s) = std::str::from_utf8(arg) {
            if s == target_reaper {
                return true;
            }
        }
    }
    false
}

/// Detect whether Steam game `appid` is currently running by scanning `/proc/<pid>/{environ,cmdline}`.
pub fn is_game_running(appid: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        let Ok(entries) = fs::read_dir("/proc") else {
            return false;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(name_str) = fname.to_str() else {
                continue;
            };
            if !name_str.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let pid_dir = entry.path();
            let env_bytes = fs::read(pid_dir.join("environ")).unwrap_or_default();
            let cmd_bytes = fs::read(pid_dir.join("cmdline")).unwrap_or_default();
            if proc_bytes_indicate_appid_running(&env_bytes, &cmd_bytes, appid) {
                return true;
            }
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = appid;
        false
    }
}

// ==================== Steam `localconfig.vdf` Read-Only `WINEDLLOVERRIDES` Verifier ====================

fn tokenize_vdf_simple(content: &str) -> Vec<String> {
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
        let mut s = String::from(ch);
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                break;
            }
            s.push(c);
            chars.next();
        }
        tokens.push(s);
    }
    tokens
}

/// Read-only parser extracting `LaunchOptions` for `appid` from Steam's `localconfig.vdf`.
pub fn extract_launch_options_from_localconfig_vdf(content: &str, appid: &str) -> Option<String> {
    let tokens = tokenize_vdf_simple(content);
    let mut stack: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "}" {
            stack.pop();
            i += 1;
            continue;
        }
        if tok == "{" {
            stack.push(String::new());
            i += 1;
            continue;
        }
        if i + 1 < tokens.len() {
            let next = &tokens[i + 1];
            if next == "{" {
                stack.push(tok.to_lowercase());
                i += 2;
                continue;
            }
            if next != "}" {
                // Key-value pair inside current section stack
                let len = stack.len();
                let in_target_app = len >= 2
                    && stack[len - 1] == appid
                    && stack[len - 2] == "apps";
                if in_target_app && tok.eq_ignore_ascii_case("LaunchOptions") {
                    return Some(next.clone());
                }
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    None
}

fn find_steam_launch_options_readonly(home_dir: &Path, appid: &str) -> Option<String> {
    let userdata_candidates = [
        home_dir.join(".local/share/Steam/userdata"),
        home_dir.join(".steam/steam/userdata"),
        home_dir.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/userdata"),
    ];
    for userdata in &userdata_candidates {
        let Ok(entries) = fs::read_dir(userdata) else {
            continue;
        };
        for entry in entries.flatten() {
            let vdf = entry.path().join("config/localconfig.vdf");
            if let Ok(content) = fs::read_to_string(&vdf) {
                if let Some(opts) = extract_launch_options_from_localconfig_vdf(&content, appid) {
                    return Some(opts);
                }
            }
        }
    }
    None
}

/// Format an exact Steam Launch Options string combining `WINEDLLOVERRIDES` and extra game args.
pub fn format_recommended_launch_options(dll_overrides: &[String], extra_args: &[String]) -> String {
    let mut dlls: BTreeSet<String> = BTreeSet::new();
    for d in dll_overrides {
        let clean = d.trim().to_lowercase();
        let stem = clean.strip_suffix(".dll").unwrap_or(&clean).trim();
        if !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            dlls.insert(stem.to_string());
        }
    }
    let mut extras: Vec<String> = Vec::new();
    for arg in extra_args {
        let clean = arg.trim();
        if !clean.is_empty() && !extras.iter().any(|x| x == clean) {
            extras.push(clean.to_string());
        }
    }

    if dlls.is_empty() && extras.is_empty() {
        return String::new();
    }

    let mut parts = Vec::new();
    if !dlls.is_empty() {
        let joined = dlls.into_iter().collect::<Vec<_>>().join(",");
        parts.push(format!("WINEDLLOVERRIDES=\"{}=n,b\"", joined));
    }
    parts.push("%command%".to_string());
    for arg in extras {
        parts.push(arg);
    }
    parts.join(" ")
}

/// Parse configured DLL override stems from an existing Steam `LaunchOptions` string.
pub fn parse_configured_dll_overrides(launch_options: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let Some(pos) = launch_options.find("WINEDLLOVERRIDES=") else {
        return found;
    };
    let rest = &launch_options[pos + "WINEDLLOVERRIDES=".len()..];
    let val = if let Some(after_q) = rest.strip_prefix('"') {
        after_q.split('"').next().unwrap_or("")
    } else if let Some(after_q) = rest.strip_prefix('\'') {
        after_q.split('\'').next().unwrap_or("")
    } else {
        rest.split_whitespace().next().unwrap_or("")
    };

    // Format can be: `dinput8,winhttp=n,b;version=n,b`
    for segment in val.split(';') {
        let names_part = segment.split('=').next().unwrap_or("");
        for raw_name in names_part.split(',') {
            let clean = raw_name.trim().to_lowercase();
            let stem = clean.strip_suffix(".dll").unwrap_or(&clean).trim();
            if !stem.is_empty() {
                found.insert(stem.to_string());
            }
        }
    }
    found
}

pub fn build_launch_option_recommendation(
    appid: &str,
    dll_overrides: &[String],
    extra_args: &[String],
    current_steam_launch_options: Option<String>,
) -> LaunchOptionRecommendation {
    let mut norm_dlls: BTreeSet<String> = BTreeSet::new();
    for d in dll_overrides {
        let clean = d.trim().to_lowercase();
        let stem = clean.strip_suffix(".dll").unwrap_or(&clean).trim();
        if !stem.is_empty() {
            norm_dlls.insert(stem.to_string());
        }
    }
    let dll_vec: Vec<String> = norm_dlls.into_iter().collect();

    let mut extra_vec: Vec<String> = Vec::new();
    for a in extra_args {
        let clean = a.trim();
        if !clean.is_empty() && !extra_vec.iter().any(|x| x == clean) {
            extra_vec.push(clean.to_string());
        }
    }

    let recommended_string = format_recommended_launch_options(&dll_vec, &extra_vec);
    let required = !recommended_string.is_empty();

    let mut missing = Vec::new();
    if required {
        let cur = current_steam_launch_options.as_deref().unwrap_or("");
        let configured_dlls = parse_configured_dll_overrides(cur);
        for d in &dll_vec {
            if !configured_dlls.contains(d) {
                missing.push(format!("{}.dll", d));
            }
        }
        for arg in &extra_vec {
            if !cur.split_whitespace().any(|tok| tok == arg) {
                missing.push(arg.clone());
            }
        }
    }

    let is_configured_in_steam = !required || missing.is_empty();
    let guide_steps = if required {
        vec![
            "点击上方「一键复制启动项」按钮".into(),
            "在 Steam 游戏库右键该游戏 → 属性 → 通用 → 启动选项".into(),
            "粘贴启动项并关闭窗口（重启游戏即可生效，Proton 升级也不会丢失）".into(),
        ]
    } else {
        Vec::new()
    };

    LaunchOptionRecommendation {
        appid: appid.to_string(),
        required,
        dll_overrides: dll_vec,
        extra_args: extra_vec,
        recommended_string,
        current_steam_launch_options,
        is_configured_in_steam,
        missing_items: missing,
        guide_steps,
    }
}

// ==================== Dynamic Engine Probe & Game Discovery ====================

#[derive(Debug, Clone)]
struct ProbedInstalledGame {
    appid: String,
    appid_num: u64,
    name: String,
    cn_name: Option<String>,
    install_path: String,
    proton_drive_c: Option<String>,
    library_root: String,
    is_removable_lib: bool,
    engine: String,
    ue_subdir: Option<String>,
    default_mod_rel_dir: String,
    proton_mod_rel_dir: Option<String>,
    extra_launch_args: Vec<String>,
    workshop_supported: bool,
    disk_size_bytes: u64,
}

/// Dynamically inspect an installed game directory to determine engine & UE `<Sub>/Content/Paks`.
pub fn probe_game_engine(install_dir: &Path, appid: u64) -> (String, Option<String>, String) {
    if let Some(prof) = find_known_profile(appid) {
        return (
            prof.engine.to_string(),
            prof.ue_subdir.map(|s| s.to_string()),
            prof.default_mod_rel_dir.to_string(),
        );
    }

    // 1. Unreal Engine 4/5 dynamic probe: `<install>/<Sub>/Content/Paks/*.pak`
    if let Ok(entries) = fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let sub_name = entry.file_name().to_string_lossy().into_owned();
            if sub_name.eq_ignore_ascii_case("engine") || sub_name.starts_with('.') {
                continue;
            }
            let paks_dir = p.join("Content").join("Paks");
            if paks_dir.is_dir() {
                let has_pak = fs::read_dir(&paks_dir)
                    .ok()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .to_lowercase()
                            .ends_with(".pak")
                    });
                if has_pak {
                    let mod_rel = format!("{}/Content/Paks/~mods", sub_name);
                    return ("unreal".into(), Some(sub_name), mod_rel);
                }
            }
        }
    }

    // 2. Capcom RE Engine: `re_chunk_000.pak`
    if install_dir.join("re_chunk_000.pak").is_file() {
        return ("re_engine".into(), None, String::new());
    }

    // 3. Cyberpunk 2077
    if install_dir.join("archive/pc/content").is_dir()
        || install_dir.join("bin/x64/Cyberpunk2077.exe").is_file()
    {
        return ("cyberpunk".into(), None, "archive/pc/mod".into());
    }

    // 4. Stardew Valley
    if install_dir.join("Stardew Valley.dll").is_file()
        || install_dir.join("StardewValley").is_file()
    {
        return ("stardew".into(), None, "Mods".into());
    }

    // 5. Baldur's Gate 3
    if install_dir.join("bin/bg3.exe").is_file() || install_dir.join("bin/bg3_dx11.exe").is_file() {
        return ("bg3".into(), None, String::new());
    }

    // 6. Balatro
    if install_dir.join("Balatro.exe").is_file() {
        return ("balatro".into(), None, String::new());
    }

    // 7. Elden Ring
    if install_dir.join("Game/eldenring.exe").is_file() {
        return ("elden_ring".into(), None, "Game/ModEngine2/mod".into());
    }

    // 8. Bethesda Creation Engine: `Data/*.esm`
    let data_dir = install_dir.join("Data");
    if data_dir.is_dir() {
        let has_esm = fs::read_dir(&data_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .ends_with(".esm")
            });
        if has_esm {
            return ("creation".into(), None, "Data".into());
        }
    }

    // 9. Unity: `UnityPlayer.dll` / `GameAssembly.dll` / `*_Data/Managed`
    if install_dir.join("UnityPlayer.dll").is_file()
        || install_dir.join("GameAssembly.dll").is_file()
    {
        return ("unity".into(), None, "BepInEx/plugins".into());
    }
    if let Ok(entries) = fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.ends_with("_Data") && entry.path().join("Managed").is_dir() {
                return ("unity".into(), None, "BepInEx/plugins".into());
            }
        }
    }

    ("generic".into(), None, String::new())
}

fn build_probed_games(game_folders: Vec<SteamGameFolders>) -> Vec<ProbedInstalledGame> {
    let mut out: Vec<ProbedInstalledGame> = Vec::new();
    let mut idx_by_appid: HashMap<u64, usize> = HashMap::new();

    for g in game_folders {
        if is_protected_steam_appid(g.appid, Some(&g.game_name)) {
            continue;
        }
        let Some(install_path) = g.install_path.filter(|p| !p.trim().is_empty()) else {
            continue;
        };
        let profile = find_known_profile(g.appid);
        let (engine, ue_subdir, default_mod_rel_dir) =
            probe_game_engine(Path::new(&install_path), g.appid);

        let candidate = ProbedInstalledGame {
            appid: g.appid.to_string(),
            appid_num: g.appid,
            name: g.game_name,
            cn_name: profile.map(|p| p.cn_name.to_string()),
            install_path,
            proton_drive_c: g.proton_drive_c_path,
            library_root: g.library_path,
            is_removable_lib: g.is_removable_lib,
            engine,
            ue_subdir,
            default_mod_rel_dir,
            proton_mod_rel_dir: profile.and_then(|p| p.proton_mod_rel_dir.map(|s| s.to_string())),
            extra_launch_args: profile
                .map(|p| p.extra_launch_args.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default(),
            workshop_supported: profile.map(|p| p.workshop_supported).unwrap_or(false),
            disk_size_bytes: g.size_on_disk,
        };

        if let Some(&existing_idx) = idx_by_appid.get(&g.appid) {
            let existing = &out[existing_idx];
            let cand_rank = (
                Path::new(&candidate.install_path).is_dir(),
                candidate.disk_size_bytes,
                !candidate.is_removable_lib,
            );
            let cur_rank = (
                Path::new(&existing.install_path).is_dir(),
                existing.disk_size_bytes,
                !existing.is_removable_lib,
            );
            if cand_rank > cur_rank {
                out[existing_idx] = candidate;
            }
        } else {
            idx_by_appid.insert(g.appid, out.len());
            out.push(candidate);
        }
    }
    out
}

fn discover_probed_games(home_dir: &Path) -> Vec<ProbedInstalledGame> {
    let libs = discover_steam_libraries(home_dir);
    let folders = discover_steam_game_folders(&libs);
    build_probed_games(folders)
}

/// Compute per-mod file conflict statistics among currently enabled mods for a game.
fn compute_mod_conflicts(game: &ManagedModGame) -> HashMap<String, (usize, Vec<String>)> {
    // Map normalized target path -> list of enabled mod indices claiming it
    let mut claims: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, m) in game.mods.iter().enumerate() {
        if !m.enabled {
            continue;
        }
        let target_root_clean = m.target_root.replace('\\', "/");
        let target_rel_clean = m.target_rel_dir.replace('\\', "/");
        for f in &m.files {
            let f_rel_clean = f.rel_path.replace('\\', "/");
            let rel_full = join_rel_paths(&target_rel_clean, &f_rel_clean);
            let key = posix_join_display(&target_root_clean, &rel_full).to_lowercase();
            claims.entry(key).or_default().push(idx);
        }
    }

    let mut per_mod_count: HashMap<String, usize> = HashMap::new();
    let mut per_mod_peers: HashMap<String, BTreeSet<String>> = HashMap::new();

    for claimants in claims.values() {
        if claimants.len() <= 1 {
            continue;
        }
        for &idx in claimants {
            let my_id = &game.mods[idx].id;
            *per_mod_count.entry(my_id.clone()).or_insert(0) += 1;
            for &other_idx in claimants {
                if other_idx != idx {
                    per_mod_peers
                        .entry(my_id.clone())
                        .or_default()
                        .insert(game.mods[other_idx].name.clone());
                }
            }
        }
    }

    let mut out = HashMap::new();
    for (id, count) in per_mod_count {
        let peers = per_mod_peers
            .remove(&id)
            .map(|s| s.into_iter().collect())
            .unwrap_or_default();
        out.insert(id, (count, peers));
    }
    out
}

fn collect_enabled_launch_requirements(
    game_entry: Option<&ManagedModGame>,
    appid: &str,
) -> (Vec<String>, Vec<String>) {
    let mut dlls: BTreeSet<String> = BTreeSet::new();
    let mut extra_args: Vec<String> = Vec::new();
    let appid_num = appid.parse::<u64>().unwrap_or(0);
    let profile = find_known_profile(appid_num);

    if let Some(g) = game_entry {
        let mut has_enabled_ue_pak = false;
        for m in &g.mods {
            if !m.enabled {
                continue;
            }
            for d in &m.dll_overrides {
                let clean = d.trim().to_lowercase();
                let stem = clean.strip_suffix(".dll").unwrap_or(&clean).trim();
                if !stem.is_empty() {
                    dlls.insert(stem.to_string());
                }
            }
            if m.mod_type == "ue_pak"
                || m.files
                    .iter()
                    .any(|f| f.rel_path.to_lowercase().ends_with(".pak"))
            {
                has_enabled_ue_pak = true;
            }
        }
        if has_enabled_ue_pak {
            if let Some(p) = profile {
                for arg in p.extra_launch_args {
                    if !extra_args.iter().any(|x| x == arg) {
                        extra_args.push(arg.to_string());
                    }
                }
            }
        }
    }

    (dlls.into_iter().collect(), extra_args)
}

fn build_mod_item_views(game: &ManagedModGame) -> Vec<ModItemView> {
    let conflicts = compute_mod_conflicts(game);

    // Determine primary deploy method per mod from deployed_files
    let mut method_by_mod: HashMap<&str, &str> = HashMap::new();
    for rec in game.deployed_files.values() {
        method_by_mod.entry(&rec.owner_mod_id).or_insert(&rec.method);
    }

    let mut items: Vec<ModItemView> = game
        .mods
        .iter()
        .map(|m| {
            let (conflict_file_count, conflicting_mod_names) =
                conflicts.get(&m.id).cloned().unwrap_or((0, Vec::new()));
            let total_bytes: u64 = m.files.iter().map(|f| f.size).sum();
            let deploy_method = if !m.enabled {
                "staged".to_string()
            } else {
                method_by_mod
                    .get(m.id.as_str())
                    .copied()
                    .unwrap_or("hardlink")
                    .to_string()
            };
            ModItemView {
                id: m.id.clone(),
                name: m.name.clone(),
                enabled: m.enabled,
                priority: m.priority,
                mod_type: m.mod_type.clone(),
                target_root: m.target_root.clone(),
                target_rel_dir: m.target_rel_dir.clone(),
                target_full_dir: posix_join_display(&m.target_root, &m.target_rel_dir),
                staging_dir: m.staging_dir.clone(),
                file_count: m.files.len(),
                total_bytes,
                dll_overrides: m.dll_overrides.clone(),
                source_archive: m.source_archive.clone(),
                installed_at: m.installed_at.clone(),
                notes: m.notes.clone(),
                conflict_file_count,
                conflicting_mod_names,
                deploy_method,
            }
        })
        .collect();

    // Highest priority first for intuitive load-order view
    items.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| b.installed_at.cmp(&a.installed_at))
            .then_with(|| a.name.cmp(&b.name))
    });
    items
}

fn scan_moddable_games_with_context(
    home_dir: &Path,
    mods_data_dir: &Path,
    probed: Vec<ProbedInstalledGame>,
) -> CoreResult<ModManagerOverview> {
    let registry = load_registry_from(mods_data_dir)?;
    let mut seen_appids = HashSet::new();
    let mut games_out = Vec::new();

    for pg in probed {
        if !seen_appids.insert(pg.appid.clone()) {
            continue;
        }
        let reg_game = registry.games.get(&pg.appid);
        let mods_view = reg_game.map(build_mod_item_views).unwrap_or_default();
        let total_mods = mods_view.len();
        let enabled_mods = mods_view.iter().filter(|m| m.enabled).count();
        let conflict_count = mods_view
            .iter()
            .filter(|m| m.conflict_file_count > 0)
            .count();
        let staging_bytes: u64 = mods_view.iter().map(|m| m.total_bytes).sum();

        let (dlls, extras) = collect_enabled_launch_requirements(reg_game, &pg.appid);
        let current_opts = find_steam_launch_options_readonly(home_dir, &pg.appid);
        let recommended_launch_options =
            build_launch_option_recommendation(&pg.appid, &dlls, &extras, current_opts);

        let default_mod_full_dir = if let Some(ref p_rel) = pg.proton_mod_rel_dir {
            if let Some(ref dc) = pg.proton_drive_c {
                posix_join_display(dc, p_rel)
            } else {
                posix_join_display(&pg.install_path, &pg.default_mod_rel_dir)
            }
        } else {
            posix_join_display(&pg.install_path, &pg.default_mod_rel_dir)
        };

        let missing_proton_prefix =
            pg.proton_mod_rel_dir.is_some() && pg.proton_drive_c.is_none();

        let workshop_url = pg
            .workshop_supported
            .then(|| format!("steam://url/SteamWorkshopPage/{}", pg.appid));

        games_out.push(ModdableGameView {
            appid: pg.appid.clone(),
            name: pg.name,
            cn_name: pg.cn_name,
            install_path: pg.install_path,
            proton_drive_c: pg.proton_drive_c,
            library_root: pg.library_root,
            is_removable_lib: pg.is_removable_lib,
            engine_label: engine_display_label(&pg.engine).to_string(),
            engine: pg.engine,
            ue_subdir: pg.ue_subdir,
            default_mod_rel_dir: pg
                .proton_mod_rel_dir
                .unwrap_or(pg.default_mod_rel_dir),
            default_mod_full_dir,
            is_running: is_game_running(&pg.appid),
            workshop_supported: pg.workshop_supported,
            workshop_url,
            mods: mods_view,
            total_mods,
            enabled_mods,
            conflict_count,
            recommended_launch_options,
            disk_size_bytes: pg.disk_size_bytes,
            staging_bytes,
            missing_proton_prefix,
            sd_card_unmounted: false,
        });
    }

    // Preserve registered games whose microSD card is temporarily unmounted (hot-swap safety!)
    for (appid, reg_game) in &registry.games {
        if seen_appids.contains(appid) || reg_game.mods.is_empty() {
            continue;
        }
        let appid_num = appid.parse::<u64>().unwrap_or(0);
        let profile = find_known_profile(appid_num);
        let mods_view = build_mod_item_views(reg_game);
        let total_mods = mods_view.len();
        let enabled_mods = mods_view.iter().filter(|m| m.enabled).count();
        let conflict_count = mods_view
            .iter()
            .filter(|m| m.conflict_file_count > 0)
            .count();
        let staging_bytes: u64 = mods_view.iter().map(|m| m.total_bytes).sum();
        let (dlls, extras) = collect_enabled_launch_requirements(Some(reg_game), appid);
        let current_opts = find_steam_launch_options_readonly(home_dir, appid);
        let recommended_launch_options =
            build_launch_option_recommendation(appid, &dlls, &extras, current_opts);

        let is_sd = reg_game.library_root.starts_with("/run/media/")
            || reg_game.library_root.starts_with("/media/");
        let sd_card_unmounted = is_sd && !Path::new(&reg_game.install_path).exists();

        games_out.push(ModdableGameView {
            appid: appid.clone(),
            name: reg_game.name.clone(),
            cn_name: profile.map(|p| p.cn_name.to_string()),
            install_path: reg_game.install_path.clone(),
            proton_drive_c: reg_game.proton_drive_c.clone(),
            library_root: reg_game.library_root.clone(),
            is_removable_lib: is_sd,
            engine_label: engine_display_label(&reg_game.engine).to_string(),
            engine: reg_game.engine.clone(),
            ue_subdir: profile.and_then(|p| p.ue_subdir.map(|s| s.to_string())),
            default_mod_rel_dir: profile
                .map(|p| p.default_mod_rel_dir.to_string())
                .unwrap_or_default(),
            default_mod_full_dir: reg_game.install_path.clone(),
            is_running: is_game_running(appid),
            workshop_supported: profile.map(|p| p.workshop_supported).unwrap_or(false),
            workshop_url: profile
                .filter(|p| p.workshop_supported)
                .map(|p| format!("steam://url/SteamWorkshopPage/{}", p.appid)),
            mods: mods_view,
            total_mods,
            enabled_mods,
            conflict_count,
            recommended_launch_options,
            disk_size_bytes: 0,
            staging_bytes,
            missing_proton_prefix: false,
            sd_card_unmounted,
        });
    }

    // Sort: games with installed mods first (by enabled desc, total desc), then by disk size desc
    games_out.sort_by(|a, b| {
        (b.total_mods > 0)
            .cmp(&(a.total_mods > 0))
            .then_with(|| b.enabled_mods.cmp(&a.enabled_mods))
            .then_with(|| b.total_mods.cmp(&a.total_mods))
            .then_with(|| b.disk_size_bytes.cmp(&a.disk_size_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });

    let total_games = games_out.len();
    let total_mods: usize = games_out.iter().map(|g| g.total_mods).sum();
    let enabled_mods: usize = games_out.iter().map(|g| g.enabled_mods).sum();
    let decky_companion_installed = home_dir
        .join("homebrew/plugins/LinDeckCompanion/plugin.json")
        .is_file();

    Ok(ModManagerOverview {
        games: games_out,
        total_games,
        total_mods,
        enabled_mods,
        registry_path: resolve_registry_path(mods_data_dir)
            .to_string_lossy()
            .into_owned(),
        decky_companion_installed,
    })
}

/// Scan all Steam libraries (SSD + microSD), probe installed game engines, and merge with LinDeck's mod registry.
pub fn scan_moddable_games() -> CoreResult<ModManagerOverview> {
    let home = resolve_home_dir();
    let mods_data_dir = resolve_mods_data_dir();
    let probed = discover_probed_games(&home);
    scan_moddable_games_with_context(&home, &mods_data_dir, probed)
}

// ==================== Downloads Scanner (`~/Downloads`, depth <= 2) ====================

fn quick_guess_game_hint(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    for prof in KNOWN_GAME_PROFILES {
        for alias in prof.aliases {
            if alias.len() >= 2 && lower.contains(&alias.to_lowercase()) {
                return Some(prof.cn_name.to_string());
            }
        }
    }
    None
}

fn dir_looks_like_extracted_mod(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    for entry in rd.flatten().take(40) {
        let fname = entry.file_name().to_string_lossy().to_lowercase();
        if matches!(
            fname.as_str(),
            "manifest.json"
                | "modinfo.ini"
                | "info.json"
                | "bepinex"
                | "natives"
                | "nativepc"
                | "reframework"
                | "archive"
                | "r6"
                | "red4ext"
                | "ue4ss"
                | "~mods"
                | "b1"
                | "pal"
                | "sb"
        ) || fname.ends_with(".pak")
            || fname.ends_with(".archive")
            || fname.ends_with(".esp")
            || fname.ends_with(".esm")
        {
            return true;
        }
    }
    false
}

pub fn scan_download_mod_candidates_in(downloads_dir: &Path) -> Vec<DownloadModCandidate> {
    if !downloads_dir.is_dir() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(downloads_dir.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }

            let (modified_ts, modified_at) = meta
                .modified()
                .ok()
                .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
                .map(|dur| {
                    let ts = dur.as_secs() as i64;
                    let iso = DateTime::<Utc>::from_timestamp(ts, 0)
                        .map(|dt| dt.to_rfc3339())
                        .unwrap_or_default();
                    (ts, iso)
                })
                .unwrap_or((0, String::new()));

            if meta.is_dir() {
                if depth == 0 && dir_looks_like_extracted_mod(&p) {
                    out.push(DownloadModCandidate {
                        path: p.to_string_lossy().into_owned(),
                        name: name.clone(),
                        is_dir: true,
                        extension: String::new(),
                        size_bytes: 0,
                        modified_at,
                        modified_ts,
                        quick_hint: "已解压模组文件夹".into(),
                        guessed_game_hint: quick_guess_game_hint(&name),
                    });
                }
                if depth < 1 {
                    stack.push((p, depth + 1));
                }
                continue;
            }

            let lower = name.to_lowercase();
            let ext = Path::new(&lower)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();

            let quick_hint = if lower.ends_with(".zip")
                || lower.ends_with(".7z")
                || lower.ends_with(".rar")
                || lower.ends_with(".tar.gz")
                || lower.ends_with(".tgz")
            {
                format!("{} 模组压缩包", ext.to_uppercase())
            } else if ext == "pak" {
                "单文件 PAK 模组".into()
            } else if ext == "archive" {
                "赛博朋克 Archive 模组".into()
            } else if ext == "dll" {
                "插件 / Hook DLL".into()
            } else if matches!(ext.as_str(), "esp" | "esm" | "esl") {
                "Bethesda 插件文件".into()
            } else {
                continue;
            };

            out.push(DownloadModCandidate {
                path: p.to_string_lossy().into_owned(),
                name: name.clone(),
                is_dir: false,
                extension: ext,
                size_bytes: meta.len(),
                modified_at,
                modified_ts,
                quick_hint,
                guessed_game_hint: quick_guess_game_hint(&name),
            });
        }
    }

    out.sort_by(|a, b| {
        b.modified_ts
            .cmp(&a.modified_ts)
            .then_with(|| a.name.cmp(&b.name))
    });
    out.truncate(MAX_DOWNLOAD_CANDIDATES);
    out
}

/// Scan `~/Downloads` (depth <= 2) for recent `.zip`/`.7z`/`.rar`/`.pak`/`.dll` mod files and extracted mod folders.
pub fn scan_download_mod_candidates() -> CoreResult<Vec<DownloadModCandidate>> {
    let home = resolve_home_dir();
    Ok(scan_download_mod_candidates_in(&home.join("Downloads")))
}

// ==================== Wrapper Stripping & Payload Auto-Detection Engine ====================

/// Detect a redundant single top-level wrapper folder (e.g. `MyMod_v1.2/...`) that should be stripped,
/// while preserving meaningful structural directories (`b1`, `archive`, `natives`, `BepInEx`, `Data`, etc.).
pub fn detect_redundant_wrapper_prefix(raw_files: &[String]) -> Option<String> {
    let clean_files: Vec<String> = raw_files
        .iter()
        .filter_map(|p| {
            let s = p.trim().replace('\\', "/");
            let s = s.trim_start_matches("./").trim_end_matches('/').to_string();
            if s.is_empty() || is_junk_entry(&s) {
                None
            } else {
                Some(s)
            }
        })
        .collect();

    if clean_files.is_empty() {
        return None;
    }

    let mut stripped_segments: Vec<String> = Vec::new();
    let mut current = clean_files;

    // Strip at most 2 layers of junk wrapper directories
    for _ in 0..2 {
        let mut roots: BTreeSet<String> = BTreeSet::new();
        let mut all_have_child = true;
        for f in &current {
            let mut split = f.splitn(2, '/');
            let first = split.next().unwrap_or("");
            let rest = split.next();
            if first.is_empty() || rest.is_none() {
                all_have_child = false;
                break;
            }
            roots.insert(first.to_string());
        }
        if !all_have_child || roots.len() != 1 {
            break;
        }
        let only_root = roots.into_iter().next().unwrap();
        let lower_root = only_root.to_lowercase();
        if STRUCTURAL_ROOT_DIRS.contains(&lower_root.as_str()) {
            break;
        }
        // Check if children contain Stardew `manifest.json` directly inside `only_root`!
        // For Stardew Valley, `ModName/manifest.json` IS the mod folder, NOT a junk wrapper!
        let direct_manifest = current.iter().any(|f| {
            f.strip_prefix(&format!("{}/", only_root))
                .map(|r| r.eq_ignore_ascii_case("manifest.json"))
                .unwrap_or(false)
        });
        if direct_manifest {
            break;
        }
        let prefix = format!("{}/", only_root);
        current = current
            .into_iter()
            .filter_map(|f| f.strip_prefix(&prefix).map(|r| r.to_string()))
            .collect();
        stripped_segments.push(only_root);
    }

    if stripped_segments.is_empty() {
        None
    } else {
        Some(stripped_segments.join("/"))
    }
}

/// Apply an optional strip prefix and filter junk entries (`__MACOSX`, `.DS_Store`, `Thumbs.db`).
pub fn apply_strip_prefix(raw_files: &[String], strip_prefix: Option<&str>) -> Vec<String> {
    let prefix_norm = strip_prefix
        .map(|s| s.trim().replace('\\', "/").trim_matches('/').to_string())
        .filter(|s| !s.is_empty());

    let mut out = Vec::new();
    for raw in raw_files {
        let clean = raw
            .trim()
            .replace('\\', "/")
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_string();
        if clean.is_empty() || is_junk_entry(&clean) {
            continue;
        }
        let stripped = if let Some(ref pre) = prefix_norm {
            let pre_slash = format!("{}/", pre);
            if let Some(rest) = clean.strip_prefix(&pre_slash) {
                rest.to_string()
            } else if clean.to_lowercase().starts_with(&pre_slash.to_lowercase()) {
                clean[pre_slash.len()..].to_string()
            } else {
                clean
            }
        } else {
            clean
        };
        if !stripped.is_empty() {
            out.push(stripped);
        }
    }
    out
}

#[derive(Debug, Default)]
struct PayloadSignals {
    is_stardew_manifest: bool,
    stardew_mod_name: Option<String>,
    stardew_manifest_at_root: bool,
    is_thunderstore_manifest: bool,
    thunderstore_deps_text: String,
    is_bg3_lspk: bool,
    is_bg3_info: bool,
    bg3_pak_prefix_to_flatten: Option<String>,
    has_fomod: bool,
    bethesda_masters: Vec<String>,
    modinfo_text: String,
    has_exe_or_script: Vec<String>,
    detected_dlls: Vec<String>,
}

fn parse_tes4_masters(bytes: &[u8]) -> Vec<String> {
    let mut masters = Vec::new();
    if bytes.len() < 16 || &bytes[..4] != b"TES4" {
        return masters;
    }
    let hay = String::from_utf8_lossy(bytes);
    for known in [
        "Skyrim.esm",
        "Fallout4.esm",
        "FalloutNV.esm",
        "Starfield.esm",
        "Oblivion.esm",
    ] {
        if hay.contains(known) {
            masters.push(known.to_string());
        }
    }
    masters
}

fn collect_signals_from_peeks(
    normalized_files: &[String],
    raw_by_normalized: &HashMap<String, String>,
    mut peek_member: impl FnMut(&str, usize) -> Option<Vec<u8>>,
) -> PayloadSignals {
    let mut sig = PayloadSignals::default();
    sig.detected_dlls = detect_dll_overrides_from_paths(normalized_files);

    let mut peeked_pak = false;
    let mut peeked_esp = false;
    let mut peeked_manifest = false;
    let mut peeked_modinfo = false;
    let mut peeked_info_json = false;

    for norm in normalized_files {
        let lower = norm.to_lowercase();
        let raw_path = raw_by_normalized.get(norm).map(String::as_str).unwrap_or(norm);

        if lower.ends_with("fomod/moduleconfig.xml") {
            sig.has_fomod = true;
        }

        let fname = lower.rsplit('/').next().unwrap_or(&lower);
        if fname.ends_with(".exe")
            || fname.ends_with(".msi")
            || fname.ends_with(".bat")
            || fname.ends_with(".cmd")
            || fname.ends_with(".vbs")
        {
            sig.has_exe_or_script.push(norm.clone());
        }

        if !peeked_pak && lower.ends_with(".pak") {
            peeked_pak = true;
            if let Some(bytes) = peek_member(raw_path, 64) {
                if bytes.len() >= 4 && &bytes[..4] == b"LSPK" {
                    sig.is_bg3_lspk = true;
                    if let Some((parent, _)) = norm.rsplit_once('/') {
                        sig.bg3_pak_prefix_to_flatten = Some(parent.to_string());
                    }
                }
            }
        }

        if !peeked_esp
            && (lower.ends_with(".esp") || lower.ends_with(".esm") || lower.ends_with(".esl"))
        {
            peeked_esp = true;
            if let Some(bytes) = peek_member(raw_path, 2048) {
                sig.bethesda_masters = parse_tes4_masters(&bytes);
            }
        }

        if !peeked_manifest && fname == "manifest.json" {
            peeked_manifest = true;
            if let Some(bytes) = peek_member(raw_path, 64 * 1024) {
                let text = String::from_utf8_lossy(&bytes);
                let has_unique_id = text.contains("\"UniqueID\"");
                let has_smapi_key = text.contains("\"EntryDll\"")
                    || text.contains("\"ContentPackFor\"")
                    || text.contains("\"MinimumApiVersion\"");
                if has_unique_id && has_smapi_key {
                    sig.is_stardew_manifest = true;
                    sig.stardew_manifest_at_root = !norm.contains('/');
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                        if let Some(n) = val.get("Name").and_then(|v| v.as_str()) {
                            let clean = n.trim();
                            if !clean.is_empty() {
                                sig.stardew_mod_name = Some(clean.to_string());
                            }
                        }
                    }
                } else if text.contains("\"dependencies\"")
                    && (text.contains("\"website_url\"") || text.contains("\"version_number\""))
                {
                    sig.is_thunderstore_manifest = true;
                    sig.thunderstore_deps_text = text.to_lowercase();
                }
            }
        }

        if !peeked_modinfo && fname == "modinfo.ini" {
            peeked_modinfo = true;
            if let Some(bytes) = peek_member(raw_path, 16 * 1024) {
                sig.modinfo_text = String::from_utf8_lossy(&bytes).to_lowercase();
            }
        }

        if !peeked_info_json && (fname == "info.json" || fname == "meta.lsx") {
            peeked_info_json = true;
            if let Some(bytes) = peek_member(raw_path, 32 * 1024) {
                let text = String::from_utf8_lossy(&bytes);
                if (text.contains("\"Mods\"") && text.contains("\"UUID\""))
                    || text.contains("Baldur")
                    || text.contains("GustavDev")
                {
                    sig.is_bg3_info = true;
                }
            }
        }
    }

    sig
}

fn game_keyword_match_score(game: &ProbedInstalledGame, haystack_lower: &str) -> u32 {
    if haystack_lower.contains(&game.appid) {
        return 30;
    }
    if let Some(prof) = find_known_profile(game.appid_num) {
        for alias in prof.aliases {
            if alias.len() >= 2 && haystack_lower.contains(&alias.to_lowercase()) {
                return 28;
            }
        }
    }
    let name_lower = game.name.to_lowercase();
    let compact_name: String = name_lower
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    if compact_name.len() >= 4 && haystack_lower.contains(&compact_name) {
        return 24;
    }
    let install_folder = Path::new(&game.install_path)
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if install_folder.len() >= 4 && haystack_lower.contains(&install_folder) {
        return 22;
    }
    0
}

fn confidence_from_score(score: u32) -> &'static str {
    if score >= 85 {
        "high"
    } else if score >= 55 {
        "medium"
    } else {
        "manual"
    }
}

/// Core pure-Rust deterministic inspection engine (fully unit-testable without real archives or SteamOS).
fn inspect_mod_entries_against_games(
    source_path: &str,
    source_name: &str,
    source_kind: &str,
    raw_file_paths: &[String],
    total_bytes: u64,
    installed_games: &[ProbedInstalledGame],
    peek_member: impl FnMut(&str, usize) -> Option<Vec<u8>>,
) -> ModSourceInspection {
    let suggested_base_name = if source_kind == "archive" {
        strip_archive_extension(source_name)
    } else {
        Path::new(source_name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| source_name.to_string())
    };

    let mut strip_prefix = detect_redundant_wrapper_prefix(raw_file_paths);
    let mut normalized = apply_strip_prefix(raw_file_paths, strip_prefix.as_deref());

    // Build mapping normalized -> raw for member byte peeking
    let mut raw_by_norm: HashMap<String, String> = HashMap::new();
    for raw in raw_file_paths {
        let single = apply_strip_prefix(std::slice::from_ref(raw), strip_prefix.as_deref());
        if let Some(n) = single.into_iter().next() {
            raw_by_norm.entry(n).or_insert_with(|| raw.clone());
        }
    }

    let signals = collect_signals_from_peeks(&normalized, &raw_by_norm, peek_member);
    let suggested_mod_name = signals
        .stardew_mod_name
        .clone()
        .unwrap_or(suggested_base_name);

    let lower_files: Vec<String> = normalized.iter().map(|f| f.to_lowercase()).collect();
    let haystack_lower = format!(
        "{} {} {} {}",
        source_name.to_lowercase(),
        signals.modinfo_text,
        signals.thunderstore_deps_text,
        lower_files.iter().take(20).cloned().collect::<Vec<_>>().join(" ")
    );

    // Inspect structural markers
    let has_cyberpunk_tree = lower_files.iter().any(|f| {
        f.starts_with("archive/pc/mod/")
            || f.starts_with("r6/scripts/")
            || f.starts_with("r6/tweaks/")
            || f.starts_with("red4ext/")
            || f.starts_with("bin/x64/plugins/cyber_engine_tweaks/")
    });
    let has_bare_archive = lower_files.iter().any(|f| f.ends_with(".archive"));
    let has_mhw_nativepc = lower_files
        .iter()
        .any(|f| f.starts_with("nativepc/") || f.contains("/nativepc/"));
    let has_re_stm = lower_files
        .iter()
        .any(|f| f.starts_with("natives/stm/") || f.contains("/natives/stm/"));
    let has_re_x64 = lower_files
        .iter()
        .any(|f| f.starts_with("natives/x64/") || f.contains("/natives/x64/"));
    let has_reframework = lower_files
        .iter()
        .any(|f| f.starts_with("reframework/") || f.contains("/reframework/"))
        || signals.detected_dlls.iter().any(|d| d == "dinput8");
    let has_ue4ss = lower_files
        .iter()
        .any(|f| f.starts_with("ue4ss/") || f.ends_with("ue4ss-settings.ini"));
    let has_pak = lower_files
        .iter()
        .any(|f| f.ends_with(".pak") || f.ends_with(".utoc") || f.ends_with(".ucas"));
    let has_bepinex_tree = lower_files
        .iter()
        .any(|f| f.starts_with("bepinex/") || f.ends_with("doorstop_config.ini"));
    let has_bethesda_ext = lower_files.iter().any(|f| {
        f.ends_with(".esp")
            || f.ends_with(".esm")
            || f.ends_with(".esl")
            || f.ends_with(".ba2")
            || f.ends_with(".bsa")
            || f.starts_with("skse/")
            || f.starts_with("f4se/")
            || f.starts_with("sfse/")
            || f.starts_with("data/")
    });
    let has_elden_ring_markers = lower_files.iter().any(|f| {
        f == "regulation.bin"
            || f.ends_with("/regulation.bin")
            || f.ends_with("modengine2_launcher.exe")
            || f.ends_with("config_eldenring.toml")
            || f.starts_with("parts/")
            || f.starts_with("chr/")
            || f.starts_with("param/")
    });
    let has_balatro_markers = lower_files
        .iter()
        .any(|f| f.ends_with("lovely.toml") || f.contains("steamodded") || f.contains("smods"))
        || (lower_files.iter().any(|f| f.ends_with(".lua"))
            && (haystack_lower.contains("balatro") || haystack_lower.contains("小丑牌")));

    // Determine primary ecosystem & mod_type
    let (detected_ecosystem, mod_type) = if signals.is_stardew_manifest {
        ("stardew", "stardew_smapi")
    } else if signals.is_bg3_lspk || signals.is_bg3_info {
        ("bg3", "bg3_pak")
    } else if has_cyberpunk_tree {
        ("cyberpunk", "cyberpunk_root")
    } else if has_bare_archive {
        ("cyberpunk", "cyberpunk_archive")
    } else if has_mhw_nativepc {
        ("re_engine", "mhw_nativepc")
    } else if has_re_stm || has_re_x64 || (has_reframework && !has_elden_ring_markers && !has_pak) {
        if has_reframework && !has_re_stm && !has_re_x64 {
            ("re_engine", "reframework")
        } else {
            ("re_engine", "re_natives")
        }
    } else if has_ue4ss {
        ("unreal", "ue4ss")
    } else if has_pak && !signals.is_bg3_lspk {
        ("unreal", "ue_pak")
    } else if has_bepinex_tree || signals.is_thunderstore_manifest {
        ("unity", "unity_bepinex")
    } else if has_balatro_markers {
        if signals
            .detected_dlls
            .iter()
            .any(|d| d == "version" || d == "winmm")
        {
            ("balatro", "balatro_lovely")
        } else {
            ("balatro", "balatro_smods")
        }
    } else if has_bethesda_ext || !signals.bethesda_masters.is_empty() || signals.has_fomod {
        ("creation", "bethesda_data")
    } else if has_elden_ring_markers {
        ("elden_ring", "elden_ring_me2")
    } else {
        ("generic", "generic")
    };

    // Smart ecosystem-specific deduplication of strip_prefix (`~mods/~mods`, `Data/Data`, BG3 flatten)
    if detected_ecosystem == "bg3" {
        if let Some(ref flat_pre) = signals.bg3_pak_prefix_to_flatten {
            let combined = match strip_prefix {
                Some(ref existing) => format!("{}/{}", existing, flat_pre),
                None => flat_pre.clone(),
            };
            strip_prefix = Some(combined);
            normalized = apply_strip_prefix(raw_file_paths, strip_prefix.as_deref());
        }
    } else if mod_type == "ue_pak" {
        // Strip leading `~mods/` if all files are under `~mods/` so we never create `~mods/~mods/`
        if !normalized.is_empty()
            && normalized
                .iter()
                .all(|f| f.to_lowercase().starts_with("~mods/"))
        {
            let first_seg = normalized[0].split('/').next().unwrap_or("~mods");
            let combined = match strip_prefix {
                Some(ref existing) => format!("{}/{}", existing, first_seg),
                None => first_seg.to_string(),
            };
            strip_prefix = Some(combined);
            normalized = apply_strip_prefix(raw_file_paths, strip_prefix.as_deref());
        }
    } else if mod_type == "bethesda_data"
        && !normalized.is_empty()
        && normalized
            .iter()
            .all(|f| f.to_lowercase().starts_with("data/"))
    {
        let first_seg = normalized[0].split('/').next().unwrap_or("Data");
        let combined = match strip_prefix {
            Some(ref existing) => format!("{}/{}", existing, first_seg),
            None => first_seg.to_string(),
        };
        strip_prefix = Some(combined);
        normalized = apply_strip_prefix(raw_file_paths, strip_prefix.as_deref());
    }

    // Score every installed Steam game against detected ecosystem
    let installed_ue_count = installed_games
        .iter()
        .filter(|g| g.engine == "unreal")
        .count();
    let installed_re_count = installed_games
        .iter()
        .filter(|g| g.engine == "re_engine" && g.appid_num != 582010)
        .count();
    let installed_unity_count = installed_games
        .iter()
        .filter(|g| g.engine == "unity")
        .count();
    let installed_creation_count = installed_games
        .iter()
        .filter(|g| g.engine == "creation")
        .count();

    let mut candidates: Vec<ModMatchCandidate> = Vec::new();

    for game in installed_games {
        let kw_boost = game_keyword_match_score(game, &haystack_lower);
        let mut score: u32 = 0;
        let mut reason = String::new();
        let mut target_root = game.install_path.clone();
        let mut target_rel_dir = game.default_mod_rel_dir.clone();
        let mut missing_proton = false;

        match detected_ecosystem {
            "stardew" => {
                if game.appid_num == 413150 || game.engine == "stardew" {
                    score = 99;
                    reason = "检测到 SMAPI manifest.json（星露谷物语模组清单）".into();
                    target_rel_dir = if signals.stardew_manifest_at_root {
                        format!("Mods/{}", sanitize_folder_name(&suggested_mod_name))
                    } else {
                        "Mods".into()
                    };
                }
            }
            "bg3" => {
                if game.appid_num == 1086940 || game.engine == "bg3" {
                    score = 98;
                    reason = if signals.is_bg3_lspk {
                        "检测到 Larian LSPK 魔数头（确定为博德之门 3 .pak 模组，已自动区分虚幻引擎）"
                            .into()
                    } else {
                        "检测到博德之门 3 info.json / meta.lsx 清单".into()
                    };
                    if let Some(ref dc) = game.proton_drive_c {
                        target_root = dc.clone();
                        target_rel_dir =
                            "users/steamuser/AppData/Local/Larian Studios/Baldur's Gate 3/Mods"
                                .into();
                    } else {
                        missing_proton = true;
                        target_rel_dir =
                            "users/steamuser/AppData/Local/Larian Studios/Baldur's Gate 3/Mods"
                                .into();
                    }
                }
            }
            "cyberpunk" => {
                if game.appid_num == 1091500 || game.engine == "cyberpunk" {
                    score = 98;
                    reason = if has_cyberpunk_tree {
                        "检测到赛博朋克 2077 目录结构（archive/r6/red4ext/CET）".into()
                    } else {
                        "检测到赛博朋克 .archive 模组文件，将自动放入 archive/pc/mod/".into()
                    };
                    target_rel_dir = if has_cyberpunk_tree {
                        String::new()
                    } else {
                        "archive/pc/mod".into()
                    };
                }
            }
            "re_engine" => {
                if mod_type == "mhw_nativepc" {
                    if game.appid_num == 582010 {
                        score = 98;
                        reason = "检测到 nativePC 目录（怪物猎人：世界专属结构）".into();
                        target_rel_dir = String::new();
                    }
                } else if game.engine == "re_engine" && game.appid_num != 582010 {
                    let stm_games = [2246340, 1446780, 2050650, 2054970, 1196590];
                    let x64_games = [883710, 952060, 601150];
                    let arch_compatible = if has_re_stm {
                        stm_games.contains(&game.appid_num)
                    } else if has_re_x64 {
                        x64_games.contains(&game.appid_num)
                    } else {
                        true
                    };
                    if arch_compatible {
                        let base = if installed_re_count == 1 { 86 } else { 58 };
                        score = (base + kw_boost).min(96);
                        reason = if kw_boost > 0 {
                            format!("检测到 RE 引擎模组结构并匹配游戏关键字（{}）", game.name)
                        } else if has_re_stm {
                            "检测到 RE 引擎 natives/STM 散装模组结构".into()
                        } else if has_re_x64 {
                            "检测到 RE 引擎 natives/x64 散装模组结构".into()
                        } else {
                            "检测到 REFramework / dinput8 插件结构".into()
                        };
                        target_rel_dir = String::new();
                    }
                }
            }
            "unreal" => {
                if game.engine == "unreal" {
                    let sub_exact_match = game.ue_subdir.as_deref().is_some_and(|sub| {
                        let pat = format!("{}/content/paks/", sub.to_lowercase());
                        let pat2 = format!("{}/binaries/", sub.to_lowercase());
                        lower_files
                            .iter()
                            .any(|f| f.starts_with(&pat) || f.starts_with(&pat2))
                    });
                    if sub_exact_match {
                        score = 96;
                        reason = format!(
                            "包内精确匹配虚幻引擎子目录 {}/Content/Paks",
                            game.ue_subdir.as_deref().unwrap_or("")
                        );
                        target_rel_dir = String::new();
                    } else if mod_type == "ue4ss" {
                        let base = if installed_ue_count == 1 { 82 } else { 54 };
                        score = (base + kw_boost).min(94);
                        reason = "检测到 UE4SS 脚本框架，将部署至 Binaries/Win64".into();
                        if let Some(ref sub) = game.ue_subdir {
                            target_rel_dir = format!("{}/Binaries/Win64", sub);
                        }
                    } else {
                        let base = if installed_ue_count == 1 { 80 } else { 50 };
                        score = (base + kw_boost).min(94);
                        reason = if kw_boost > 0 {
                            format!(
                                "检测到虚幻引擎 .pak/.utoc 模组并匹配「{}」关键字",
                                game.cn_name.as_deref().unwrap_or(&game.name)
                            )
                        } else if installed_ue_count == 1 {
                            "检测到虚幻引擎 .pak 模组（当前仅安装了 1 款虚幻游戏）".into()
                        } else {
                            "检测到虚幻引擎 .pak 模组，请从已装虚幻游戏中核对目标".into()
                        };
                        // If archive already has `<Sub>/Content/Paks` or `Content/Paks`, route cleanly
                        if lower_files.iter().any(|f| f.starts_with("content/paks/")) {
                            if let Some(ref sub) = game.ue_subdir {
                                target_rel_dir = sub.clone();
                            }
                        }
                    }
                }
            }
            "unity" => {
                if game.engine == "unity" {
                    let base = if installed_unity_count == 1 { 78 } else { 50 };
                    score = (base + kw_boost).min(94);
                    reason = if signals.is_thunderstore_manifest && kw_boost > 0 {
                        "检测到 Thunderstore 清单并精准匹配已装 Unity 游戏".into()
                    } else if has_bepinex_tree {
                        "检测到 BepInEx 框架/插件结构".into()
                    } else {
                        "检测到 Unity 模组结构".into()
                    };
                    target_rel_dir = if has_bepinex_tree {
                        String::new()
                    } else {
                        "BepInEx/plugins".into()
                    };
                }
            }
            "balatro" => {
                if game.appid_num == 2379780 || game.engine == "balatro" {
                    score = 94;
                    if mod_type == "balatro_lovely" {
                        reason = "检测到 Balatro Lovely 注入器 DLL，将部署至游戏根目录".into();
                        target_rel_dir = String::new();
                    } else {
                        reason = "检测到 Balatro / Steamodded Lua 模组".into();
                        if let Some(ref dc) = game.proton_drive_c {
                            target_root = dc.clone();
                            target_rel_dir = format!(
                                "users/steamuser/AppData/Roaming/Balatro/Mods/{}",
                                sanitize_folder_name(&suggested_mod_name)
                            );
                        } else {
                            missing_proton = true;
                            target_rel_dir = format!(
                                "users/steamuser/AppData/Roaming/Balatro/Mods/{}",
                                sanitize_folder_name(&suggested_mod_name)
                            );
                        }
                    }
                }
            }
            "creation" => {
                if game.engine == "creation" {
                    let master_match = (game.appid_num == 489830
                        && (signals
                            .bethesda_masters
                            .iter()
                            .any(|m| m.eq_ignore_ascii_case("Skyrim.esm"))
                            || lower_files.iter().any(|f| f.starts_with("skse/"))))
                        || (game.appid_num == 377160
                            && (signals
                                .bethesda_masters
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case("Fallout4.esm"))
                                || lower_files.iter().any(|f| f.starts_with("f4se/"))))
                        || (game.appid_num == 22380
                            && signals
                                .bethesda_masters
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case("FalloutNV.esm")))
                        || (game.appid_num == 1716740
                            && (signals
                                .bethesda_masters
                                .iter()
                                .any(|m| m.eq_ignore_ascii_case("Starfield.esm"))
                                || lower_files.iter().any(|f| f.starts_with("sfse/"))));

                    if master_match {
                        score = 96;
                        reason = "通过 TES4 主文件头 (MAST) / Script Extender 精准匹配游戏".into();
                    } else {
                        let base = if installed_creation_count == 1 { 80 } else { 52 };
                        score = (base + kw_boost).min(90);
                        reason = "检测到 Bethesda Data / ESP 插件结构".into();
                    }
                    if signals.has_fomod {
                        score = score.min(50);
                        reason = "含交互式 FOMOD 选项，建议改用 Limo 或手动选择子目录".into();
                    }
                    target_rel_dir = "Data".into();
                }
            }
            "elden_ring" => {
                if game.appid_num == 1245620 || game.engine == "elden_ring" {
                    score = 94;
                    reason = "检测到艾尔登法环资源/ModEngine2 结构，将安全隔离至 ModEngine2/mod/"
                        .into();
                    target_rel_dir = "Game/ModEngine2/mod".into();
                }
            }
            _ => {
                if kw_boost > 0 {
                    score = (44 + kw_boost).min(72);
                    reason = format!(
                        "文件名与已装游戏「{}」关键字匹配（请核对部署目录）",
                        game.cn_name.as_deref().unwrap_or(&game.name)
                    );
                }
            }
        }

        if score > 0 {
            candidates.push(ModMatchCandidate {
                appid: game.appid.clone(),
                game_name: game.name.clone(),
                cn_name: game.cn_name.clone(),
                engine: game.engine.clone(),
                engine_label: engine_display_label(&game.engine).to_string(),
                install_path: game.install_path.clone(),
                proton_drive_c: game.proton_drive_c.clone(),
                library_root: game.library_root.clone(),
                score,
                confidence: confidence_from_score(score).to_string(),
                match_reason: reason,
                mod_type: mod_type.to_string(),
                target_preview_path: posix_join_display(&target_root, &target_rel_dir),
                target_root,
                target_rel_dir,
                missing_proton_prefix: missing_proton,
            });
        }
    }

    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.game_name.cmp(&b.game_name))
    });

    let mut seen_candidate_appids: HashSet<String> = HashSet::new();
    candidates.retain(|c| seen_candidate_appids.insert(c.appid.clone()));

    // Enforce Top-2 tie rule: if top 2 are within 10 pts (and top < 95), require manual confirmation
    if candidates.len() >= 2
        && candidates[0].score < 95
        && candidates[0].score.saturating_sub(candidates[1].score) <= 10
    {
        candidates[0].confidence = "manual".into();
        candidates[1].confidence = "manual".into();
    }

    // If no candidate matched, offer all installed games as manual-pick fallback
    if candidates.is_empty() {
        let mut seen_fallback_appids: HashSet<String> = HashSet::new();
        for game in installed_games {
            if !seen_fallback_appids.insert(game.appid.clone()) {
                continue;
            }
            let target_root = game.install_path.clone();
            let target_rel_dir = game.default_mod_rel_dir.clone();
            candidates.push(ModMatchCandidate {
                appid: game.appid.clone(),
                game_name: game.name.clone(),
                cn_name: game.cn_name.clone(),
                engine: game.engine.clone(),
                engine_label: engine_display_label(&game.engine).to_string(),
                install_path: game.install_path.clone(),
                proton_drive_c: game.proton_drive_c.clone(),
                library_root: game.library_root.clone(),
                score: 20,
                confidence: "manual".into(),
                match_reason: "未命中自动特征，请手动选择目标游戏与部署目录".into(),
                mod_type: mod_type.to_string(),
                target_preview_path: posix_join_display(&target_root, &target_rel_dir),
                target_root,
                target_rel_dir,
                missing_proton_prefix: false,
            });
            if candidates.len() >= 20 {
                break;
            }
        }
    }

    // Collect extra launch args & structured safety warnings
    let mut detected_extra_launch_args: Vec<String> = Vec::new();
    let mut warnings: Vec<ModInspectionWarning> = Vec::new();

    if let Some(top) = candidates.first() {
        if mod_type == "ue_pak" {
            if let Some(pg) = installed_games.iter().find(|g| g.appid == top.appid) {
                for a in &pg.extra_launch_args {
                    if !detected_extra_launch_args.iter().any(|x| x == a) {
                        detected_extra_launch_args.push(a.clone());
                    }
                }
            }
        }
        if top.missing_proton_prefix {
            warnings.push(ModInspectionWarning {
                level: "warn".into(),
                code: "missing_proton_prefix".into(),
                title: "尚未初始化 Proton 兼容目录".into(),
                detail: "该模组需部署至 Proton drive_c，请先在 Steam 中启动一次该游戏（进入主菜单后退出），再刷新导入。".into(),
            });
        }
        if detected_ecosystem == "stardew" {
            let smapi_bin = Path::new(&top.install_path).join("StardewModdingAPI");
            let smapi_exe = Path::new(&top.install_path).join("StardewModdingAPI.exe");
            if !smapi_bin.exists() && !smapi_exe.exists() {
                warnings.push(ModInspectionWarning {
                    level: "warn".into(),
                    code: "smapi_missing".into(),
                    title: "未检测到 SMAPI 模组加载器".into(),
                    detail: "星露谷物语需先安装 SMAPI (smapi.io) 才能加载模组，文件仍可先安全暂存至 Mods/。".into(),
                });
            }
        }
    } else {
        warnings.push(ModInspectionWarning {
            level: "warn".into(),
            code: "no_installed_match".into(),
            title: "未检测到已安装的对应 Steam 游戏".into(),
            detail: "请确认游戏已安装且外置 microSD 卡已正确挂载。".into(),
        });
    }

    if !signals.has_exe_or_script.is_empty() {
        let preview = signals
            .has_exe_or_script
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(ModInspectionWarning {
            level: "danger".into(),
            code: "bundled_executable".into(),
            title: "检测到可执行文件（防捆绑/恶意程序提醒）".into(),
            detail: format!(
                "包内包含可执行文件（{}）。LinDeck 绝不会自动运行任何 .exe/.bat 程序；若来自非官方搬运站，请高度警惕捆绑广告或木马！",
                preview
            ),
        });
    }

    if signals.has_fomod {
        warnings.push(ModInspectionWarning {
            level: "warn".into(),
            code: "fomod_detected".into(),
            title: "检测到 FOMOD 交互式安装包".into(),
            detail: "该模组包含多分支配置（fomod/ModuleConfig.xml）。为避免误混入冲突分支，百款以上大型上古卷轴/辐射排序推荐使用 Discover 商店的 Limo 管理器，或手动解压选择需要的子目录。".into(),
        });
    }

    if detected_ecosystem == "elden_ring" {
        warnings.push(ModInspectionWarning {
            level: "warn".into(),
            code: "eac_offline_warning".into(),
            title: "反作弊离线安全提醒 (EAC)".into(),
            detail: "LinDeck 仅将文件隔离部署至 ModEngine2/mod/，绝不修改官方 eldenring.exe 或绕过反作弊。游玩模组请务必通过 ModEngine2 离线模式启动，切勿携带模组连线！".into(),
        });
    }

    if detected_ecosystem == "bg3" {
        warnings.push(ModInspectionWarning {
            level: "info".into(),
            code: "bg3_modsettings_note".into(),
            title: "博德之门 3 启用提示".into(),
            detail: "已自动将 .pak 扁平部署至 Larian Mods 目录。进入游戏后请在 7/8 号补丁内置「模组管理器」中勾选启用。".into(),
        });
    }

    if detected_ecosystem == "re_engine" && mod_type == "re_natives" {
        if let Some(top) = candidates.first() {
            if !Path::new(&top.install_path).join("dinput8.dll").exists() {
                warnings.push(ModInspectionWarning {
                    level: "info".into(),
                    code: "reframework_missing".into(),
                    title: "提示：散装 natives/ 模组需配合 REFramework".into(),
                    detail: "无需 Windows Fluffy！请先安装 REFramework (dinput8.dll) 并在游戏内开启 Loose File Loader 即可生效。".into(),
                });
            }
        }
    }

    if !signals.detected_dlls.is_empty() || !detected_extra_launch_args.is_empty() {
        let preview_cmd = format_recommended_launch_options(
            &signals.detected_dlls,
            &detected_extra_launch_args,
        );
        warnings.push(ModInspectionWarning {
            level: "info".into(),
            code: "launch_options_needed".into(),
            title: "需在 Steam 启动选项中添加 Proton 参数".into(),
            detail: format!("安装完成后请在 Steam 属性 → 启动选项粘贴：{}", preview_cmd),
        });
    }

    let file_count = normalized.len();
    let preview_files: Vec<String> = normalized.into_iter().take(MAX_PREVIEW_FILES).collect();

    ModSourceInspection {
        source_path: source_path.to_string(),
        source_name: source_name.to_string(),
        source_kind: source_kind.to_string(),
        suggested_mod_name,
        detected_ecosystem: detected_ecosystem.to_string(),
        mod_type: mod_type.to_string(),
        strip_prefix,
        file_count,
        total_bytes,
        preview_files,
        detected_dll_overrides: signals.detected_dlls,
        detected_extra_launch_args,
        candidates,
        warnings,
    }
}

fn walk_folder_files_bounded(
    root: &Path,
    max_entries: usize,
) -> CoreResult<(Vec<String>, u64)> {
    let mut files = Vec::new();
    let mut total_bytes = 0u64;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        if files.len() >= max_entries {
            break;
        }
        if depth > MAX_MOD_FOLDER_DEPTH {
            continue;
        }
        let entries = fs::read_dir(&dir)?;
        for entry in entries.flatten() {
            if files.len() >= max_entries {
                break;
            }
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push((p, depth + 1));
            } else if meta.is_file() {
                if let Ok(rel) = p.strip_prefix(root) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    let safe = validate_relative_mod_path(&rel_str)?;
                    if !safe.is_empty() && !is_junk_entry(&safe) {
                        total_bytes = total_bytes.saturating_add(meta.len());
                        files.push(safe);
                    }
                }
            }
        }
    }

    files.sort();
    Ok((files, total_bytes))
}

fn inspect_mod_source_with_games(
    source_path: &str,
    installed_games: &[ProbedInstalledGame],
) -> CoreResult<ModSourceInspection> {
    let trimmed = source_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("请先选择模组压缩包、文件或文件夹".into()));
    }
    let path = PathBuf::from(trimmed);
    let meta = fs::symlink_metadata(&path)
        .map_err(|_| CoreError::NotFound(format!("找不到指定的模组来源：{}", path.display())))?;
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(
            "安全策略拒绝直接导入符号链接来源".into(),
        ));
    }

    let source_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mod".into());

    if meta.is_dir() {
        let (files, total_bytes) = walk_folder_files_bounded(&path, MAX_ARCHIVE_SCAN_ENTRIES)?;
        if files.is_empty() {
            return Err(CoreError::InvalidInput("该文件夹内没有可导入的模组文件".into()));
        }
        let root_clone = path.clone();
        return Ok(inspect_mod_entries_against_games(
            trimmed,
            &source_name,
            "folder",
            &files,
            total_bytes,
            installed_games,
            move |rel, limit| {
                let target = root_clone.join(rel);
                let f = fs::File::open(target).ok()?;
                let mut buf = Vec::new();
                f.take(limit as u64).read_to_end(&mut buf).ok()?;
                Some(buf)
            },
        ));
    }

    if !meta.is_file() {
        return Err(CoreError::InvalidInput("来源必须是普通文件或文件夹".into()));
    }

    if detect_archive_format(&source_name).is_some() {
        let entries = list_archive_entry_paths_untruncated(&path, MAX_ARCHIVE_SCAN_ENTRIES)?;
        let file_entries: Vec<String> = entries
            .into_iter()
            .filter(|e| !e.ends_with('/') && !is_junk_entry(e))
            .collect();
        if file_entries.is_empty() {
            return Err(CoreError::InvalidInput("压缩包内没有可导入的普通文件".into()));
        }
        let archive_clone = path.clone();
        return Ok(inspect_mod_entries_against_games(
            trimmed,
            &source_name,
            "archive",
            &file_entries,
            meta.len(),
            installed_games,
            move |member, limit| {
                read_archive_member_bytes(&archive_clone, member, limit.min(MAX_MEMBER_PEEK_BYTES))
                    .ok()
            },
        ));
    }

    // Loose single file (.pak, .dll, .archive, .esp, .esm, .esl, etc.)
    let single_files = vec![source_name.clone()];
    let file_clone = path.clone();
    Ok(inspect_mod_entries_against_games(
        trimmed,
        &source_name,
        "file",
        &single_files,
        meta.len(),
        installed_games,
        move |_member, limit| {
            let f = fs::File::open(&file_clone).ok()?;
            let mut buf = Vec::new();
            f.take(limit as u64).read_to_end(&mut buf).ok()?;
            Some(buf)
        },
    ))
}

/// Inspect a mod archive (`.zip`/`.7z`/`.rar`/`.tar.*`), loose `.pak`/`.dll` file, or extracted folder
/// and rank matching installed Steam games with confidence badges & warnings.
pub fn inspect_mod_source(source_path: &str) -> CoreResult<ModSourceInspection> {
    let home = resolve_home_dir();
    let probed = discover_probed_games(&home);
    inspect_mod_source_with_games(source_path, &probed)
}

// ==================== Atomic Deployment, Hardlink/Copy & Reconciliation Engine ====================

#[derive(Debug, Default)]
struct ReconcileStats {
    deployed_count: usize,
    hardlink_count: usize,
    copy_count: usize,
    backup_count: usize,
    restored_backup_count: usize,
}

fn atomic_copy_file(src: &Path, dst: &Path) -> CoreResult<()> {
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝复制符号链接源文件：{}",
            src.display()
        )));
    }
    if let Ok(dst_meta) = fs::symlink_metadata(dst) {
        if dst_meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接目标：{}",
                dst.display()
            )));
        }
        if dst_meta.is_dir() {
            return Err(CoreError::InvalidInput(format!(
                "目标已存在同名目录，已拒绝覆盖：{}",
                dst.display()
            )));
        }
    }
    let parent = dst
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无法定位目标父目录".into()))?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".lindeck_mod_tmp_{}", Uuid::new_v4()));
    let copy_res = (|| -> CoreResult<()> {
        let mut reader = fs::File::open(src)?;
        let mut writer = fs::File::create(&tmp)?;
        std::io::copy(&mut reader, &mut writer)?;
        writer.sync_all()?;
        Ok(())
    })();
    if let Err(e) = copy_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, dst) {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::Io(e));
    }
    Ok(())
}

fn deploy_file_hardlink_or_copy(src: &Path, dst: &Path) -> CoreResult<&'static str> {
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝部署符号链接源文件：{}",
            src.display()
        )));
    }
    if let Ok(meta) = fs::symlink_metadata(dst) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接目标：{}",
                dst.display()
            )));
        }
        if meta.is_dir() {
            return Err(CoreError::InvalidInput(format!(
                "部署目标已存在同名目录，已拒绝覆盖：{}",
                dst.display()
            )));
        }
    }

    let parent = dst
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无法定位目标父目录".into()))?;
    fs::create_dir_all(parent)?;

    let tmp = parent.join(format!(".lindeck_mod_tmp_{}", Uuid::new_v4()));
    if fs::hard_link(src, &tmp).is_ok() {
        if let Err(e) = fs::rename(&tmp, dst) {
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Io(e));
        }
        return Ok("hardlink");
    }
    let _ = fs::remove_file(&tmp);

    let copy_res = (|| -> CoreResult<()> {
        let mut reader = fs::File::open(src)?;
        let mut writer = fs::File::create(&tmp)?;
        std::io::copy(&mut reader, &mut writer)?;
        writer.sync_all()?;
        Ok(())
    })();
    if let Err(e) = copy_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, dst) {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::Io(e));
    }
    Ok("copy")
}

fn is_same_inode(src: &Path, dst: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let (Ok(sm), Ok(dm)) = (fs::symlink_metadata(src), fs::symlink_metadata(dst)) else {
            return false;
        };
        if sm.file_type().is_symlink()
            || dm.file_type().is_symlink()
            || !sm.is_file()
            || !dm.is_file()
        {
            return false;
        }
        sm.ino() != 0 && sm.ino() == dm.ino() && sm.dev() == dm.dev()
    }
    #[cfg(not(unix))]
    {
        let _ = (src, dst);
        false
    }
}

fn is_deployed_file_up_to_date(
    staged_src: &Path,
    target_path: &Path,
    expected_sha256: &str,
    prev_method: &str,
) -> bool {
    let Ok(dst_meta) = fs::symlink_metadata(target_path) else {
        return false;
    };
    if dst_meta.file_type().is_symlink() || !dst_meta.is_file() {
        return false;
    }
    let Ok(src_meta) = fs::symlink_metadata(staged_src) else {
        return false;
    };
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return false;
    }
    if dst_meta.len() != src_meta.len() {
        return false;
    }
    if is_same_inode(staged_src, target_path) {
        return true;
    }
    #[cfg(unix)]
    if prev_method == "hardlink" {
        return false;
    }
    #[cfg(not(unix))]
    let _ = prev_method;

    let Ok((dst_sha, _)) = sha256_file_hex(target_path) else {
        return false;
    };
    let Ok((src_sha, _)) = sha256_file_hex(staged_src) else {
        return false;
    };
    if dst_sha != src_sha {
        return false;
    }
    let expected = expected_sha256.trim().to_lowercase();
    if !expected.is_empty() && dst_sha != expected {
        return false;
    }
    true
}

fn prune_empty_parent_dirs(start_file: &Path, stop_roots: &[PathBuf]) {
    let mut cur = start_file.parent().map(Path::to_path_buf);
    while let Some(dir) = cur {
        if stop_roots.iter().any(|r| r == &dir) {
            break;
        }
        // Only remove if empty; fs::remove_dir refuses non-empty dirs safely
        if fs::remove_dir(&dir).is_err() {
            break;
        }
        cur = dir.parent().map(Path::to_path_buf);
    }
}

struct DesiredDeploySpec {
    owner_mod_id: String,
    staged_src: PathBuf,
    validated_root: PathBuf,
    target_path: PathBuf,
    expected_sha256: String,
}

/// Idempotent, atomic, conflict-aware mod reconciler for one game:
/// - Phase 0: Validate all desired and obsolete paths (including leaf symlink rejection & case-folding).
/// - Phase 1: Capture ALL missing `.orig` vanilla backups FIRST and persist backup refs against
///            `pre_mutation_mods` in `registry.json` BEFORE mutating any target file.
/// - Phase 2: Restore obsolete `.orig` backups via `atomic_copy_file` (keeping `.orig` on disk)
///            and deploy desired winners atomically.
/// - Phase 3: Atomically persist final `registry.json` (`save_registry_atomic`).
/// - Phase 4: Unlink restored `.orig` files only AFTER final `save_registry_atomic` succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReconcileHookPoint {
    BeforePhase2Deploy,
    BeforePhase3Save,
}

fn reconcile_game_mods_atomic(
    registry: &mut ModRegistry,
    appid: &str,
    pre_mutation_mods: Vec<ManagedModEntry>,
    home_dir: &Path,
    mods_data_dir: &Path,
) -> CoreResult<ReconcileStats> {
    reconcile_game_mods_atomic_with_hook(
        registry,
        appid,
        pre_mutation_mods,
        home_dir,
        mods_data_dir,
        &mut |_, _| Ok(()),
    )
}

fn reconcile_game_mods_atomic_with_hook(
    registry: &mut ModRegistry,
    appid: &str,
    pre_mutation_mods: Vec<ManagedModEntry>,
    home_dir: &Path,
    mods_data_dir: &Path,
    hook: &mut dyn FnMut(ReconcileHookPoint, Option<&Path>) -> CoreResult<()>,
) -> CoreResult<ReconcileStats> {
    let mut stats = ReconcileStats::default();

    let (
        library_root,
        install_path,
        proton_drive_c,
        post_mutation_mods,
        old_deployed,
    ) = {
        let game = registry
            .games
            .get(appid)
            .ok_or_else(|| CoreError::NotFound(format!("未找到 AppID {} 的模组记录", appid)))?;
        (
            game.library_root.clone(),
            game.install_path.clone(),
            game.proton_drive_c.clone(),
            game.mods.clone(),
            game.deployed_files.clone(),
        )
    };

    let backup_dir = resolve_backup_root(&library_root, mods_data_dir, appid);
    if let Ok(meta) = fs::symlink_metadata(&backup_dir) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝使用符号链接备份目录：{}",
                backup_dir.display()
            )));
        }
    }

    // Collect stop roots so empty-dir pruning NEVER touches game root or proton drive_c
    let mut stop_roots: Vec<PathBuf> = Vec::new();
    if !install_path.is_empty() {
        stop_roots.push(PathBuf::from(&install_path));
        if let Ok(c) = fs::canonicalize(&install_path) {
            stop_roots.push(c);
        }
    }
    if let Some(ref dc) = proton_drive_c {
        if !dc.is_empty() {
            stop_roots.push(PathBuf::from(dc));
            if let Ok(c) = fs::canonicalize(dc) {
                stop_roots.push(c);
            }
        }
    }
    for m in &pre_mutation_mods {
        if !m.target_root.trim().is_empty() {
            let tr = PathBuf::from(&m.target_root);
            stop_roots.push(tr.clone());
            if let Ok(c) = fs::canonicalize(&tr) {
                stop_roots.push(c);
            }
        }
    }

    // Order enabled mods ascending by (priority, installed_at, id) so highest priority overwrites last
    let mut enabled_indices: Vec<usize> = post_mutation_mods
        .iter()
        .enumerate()
        .filter(|(_, m)| m.enabled)
        .map(|(i, _)| i)
        .collect();
    enabled_indices.sort_by(|&a, &b| {
        let ma = &post_mutation_mods[a];
        let mb = &post_mutation_mods[b];
        ma.priority
            .cmp(&mb.priority)
            .then_with(|| ma.installed_at.cmp(&mb.installed_at))
            .then_with(|| ma.id.cmp(&mb.id))
    });

    let existing_case_map: HashMap<String, String> = old_deployed
        .keys()
        .map(|k| (k.to_lowercase(), k.clone()))
        .collect();
    let mut desired_case_key_to_abs: HashMap<String, String> = HashMap::new();
    let mut desired: BTreeMap<String, DesiredDeploySpec> = BTreeMap::new();

    for idx in enabled_indices {
        let m = &post_mutation_mods[idx];
        if let Ok(meta) = fs::symlink_metadata(&m.target_root) {
            if meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(format!(
                    "拒绝向符号链接目标根目录部署：{}",
                    m.target_root
                )));
            }
        }
        let staging_root = Path::new(&m.staging_dir);
        let staging_meta = fs::symlink_metadata(staging_root).map_err(|_| {
            CoreError::NotFound(format!(
                "模组暂存目录缺失或不可用：{}（请确认存储盘已挂载）",
                m.staging_dir
            ))
        })?;
        if staging_meta.file_type().is_symlink() || !staging_meta.is_dir() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝从符号链接或无效暂存目录部署：{}",
                m.staging_dir
            )));
        }

        let validated_root = ensure_user_writable_path(&m.target_root, home_dir, false)?;
        stop_roots.push(validated_root.clone());
        let rel_dir = validate_relative_mod_path(&m.target_rel_dir)?;
        if !rel_dir.is_empty() {
            let deploy_base = resolve_case_folded_target_path(&validated_root, &rel_dir);
            ensure_no_escaping_symlink_under_checked(&validated_root, &deploy_base, true)?;
        }

        for f in &m.files {
            let safe_rel = validate_relative_mod_path(&f.rel_path)?;
            if safe_rel.is_empty() {
                continue;
            }
            let combined_rel = join_rel_paths(&rel_dir, &safe_rel);
            let staged_src = staging_root.join(&safe_rel);
            let src_meta = fs::symlink_metadata(&staged_src).map_err(|_| {
                CoreError::NotFound(format!(
                    "暂存模组文件缺失：{}（请确认存储盘已挂载或重新导入）",
                    staged_src.display()
                ))
            })?;
            if src_meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(format!(
                    "拒绝部署符号链接暂存文件：{}",
                    staged_src.display()
                )));
            }
            if !src_meta.is_file() {
                return Err(CoreError::NotFound(format!(
                    "暂存模组文件缺失：{}（请确认存储盘已挂载或重新导入）",
                    staged_src.display()
                )));
            }

            let mut target_path = resolve_case_folded_target_path(&validated_root, &combined_rel);
            ensure_no_escaping_symlink_under_checked(&validated_root, &target_path, true)?;

            let mut target_key = target_path.to_string_lossy().into_owned();
            let lower_key = target_key.to_lowercase();
            if let Some(mapped) = desired_case_key_to_abs.get(&lower_key) {
                target_key = mapped.clone();
                target_path = PathBuf::from(&target_key);
            } else if let Some(mapped) = existing_case_map.get(&lower_key) {
                target_key = mapped.clone();
                target_path = PathBuf::from(&target_key);
            } else {
                desired_case_key_to_abs.insert(lower_key, target_key.clone());
            }

            if let Ok(dst_meta) = fs::symlink_metadata(&target_path) {
                if dst_meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "拒绝覆盖符号链接目标：{}",
                        target_path.display()
                    )));
                }
                if dst_meta.is_dir() {
                    return Err(CoreError::InvalidInput(format!(
                        "部署目标已存在同名目录，已拒绝覆盖：{}",
                        target_path.display()
                    )));
                }
            }

            desired.insert(
                target_key,
                DesiredDeploySpec {
                    owner_mod_id: m.id.clone(),
                    staged_src,
                    validated_root: validated_root.clone(),
                    target_path,
                    expected_sha256: f.sha256.clone(),
                },
            );
        }
    }

    // Validate all obsolete targets & backup files BEFORE any disk mutation
    let obsolete_keys: Vec<String> = old_deployed
        .keys()
        .filter(|k| !desired.contains_key(*k))
        .cloned()
        .collect();

    let resolved_allowed_roots: Vec<PathBuf> = stop_roots
        .iter()
        .filter_map(|r| fs::canonicalize(r).ok())
        .collect();

    for key in &obsolete_keys {
        let target_path = PathBuf::from(key);
        let _ = ensure_user_writable_path(key, home_dir, false)?;
        if !resolved_allowed_roots.is_empty() {
            if let Some(parent) = target_path.parent() {
                if let Ok(parent_res) = fs::canonicalize(parent) {
                    if !resolved_allowed_roots.iter().any(|r| parent_res.starts_with(r)) {
                        return Err(CoreError::SecurityViolation(format!(
                            "拒绝清理超出游戏目录边界的文件：{}",
                            key
                        )));
                    }
                }
            }
        }
        if let Ok(meta) = fs::symlink_metadata(&target_path) {
            if meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(format!(
                    "拒绝操作符号链接目标文件：{}",
                    target_path.display()
                )));
            }
        }
        if let Some(rec) = old_deployed.get(key) {
            if let Some(ref bak_rel) = rec.backup_rel_path {
                let safe_bak = validate_relative_mod_path(bak_rel)?;
                let bak_path = backup_dir.join(&safe_bak);
                if let Ok(bmeta) = fs::symlink_metadata(&bak_path) {
                    if bmeta.file_type().is_symlink() {
                        return Err(CoreError::SecurityViolation(format!(
                            "拒绝读取符号链接备份文件：{}",
                            bak_path.display()
                        )));
                    }
                }
            }
        }
    }

    // Phase 1: Capture ALL missing `.orig` vanilla backups FIRST before touching/removing/overwriting any target,
    // and record ALL desired entries without a prior `deployed_files` record (including brand-new files with
    // `backup_rel_path: None`) in `working_deployed` + checkpoint `registry.json` BEFORE Phase 2 mutates any target.
    let mut newly_captured_entries: Vec<(String, Option<String>)> = Vec::new();
    for (target_key, spec) in &desired {
        let prev = old_deployed.get(target_key);
        if prev.is_none() {
            let mut captured_backup: Option<String> = None;
            if let Ok(meta) = fs::symlink_metadata(&spec.target_path) {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "拒绝备份或覆盖符号链接目标：{}",
                        spec.target_path.display()
                    )));
                }
                if meta.is_file() {
                    fs::create_dir_all(&backup_dir)?;
                    let bak_rel = format!("{}.orig", sha256_bytes_hex(target_key.as_bytes()));
                    let bak_full = backup_dir.join(&bak_rel);
                    if let Ok(bmeta) = fs::symlink_metadata(&bak_full) {
                        if bmeta.file_type().is_symlink() {
                            return Err(CoreError::SecurityViolation(format!(
                                "拒绝覆盖符号链接备份文件：{}",
                                bak_full.display()
                            )));
                        }
                    }
                    if !bak_full.exists() {
                        atomic_copy_file(&spec.target_path, &bak_full)?;
                        stats.backup_count += 1;
                    }
                    captured_backup = Some(bak_rel);
                }
            }
            newly_captured_entries.push((target_key.clone(), captured_backup));
        }
    }

    // Persist Phase-1 checkpoint (`.orig` backup refs AND brand-new target entries) against pre_mutation_mods
    // BEFORE mutating any target files
    let mut working_deployed = old_deployed;
    if !newly_captured_entries.is_empty() {
        for (target_key, bak_rel) in &newly_captured_entries {
            working_deployed.insert(
                target_key.clone(),
                DeployedFileRecord {
                    owner_mod_id: String::new(),
                    backup_rel_path: bak_rel.clone(),
                    method: "backup_pending".into(),
                },
            );
        }
        if let Some(game) = registry.games.get_mut(appid) {
            game.mods = pre_mutation_mods.clone();
            game.deployed_files = working_deployed.clone();
        }
        if let Err(e) = save_registry_atomic(mods_data_dir, registry) {
            if let Some(game) = registry.games.get_mut(appid) {
                game.mods = post_mutation_mods;
            }
            return Err(e);
        }
        if let Some(game) = registry.games.get_mut(appid) {
            game.mods = post_mutation_mods.clone();
        }
    }

    // Phase 2: Restore/remove obsolete files (keeping `.orig` on disk) and deploy winning files atomically
    let mut restored_backups_to_unlink: Vec<PathBuf> = Vec::new();
    let mut new_deployed: BTreeMap<String, DeployedFileRecord> = BTreeMap::new();

    for key in &obsolete_keys {
        if let Some(rec) = working_deployed.get(key) {
            let target_path = PathBuf::from(key);
            if let Some(ref bak_rel) = rec.backup_rel_path {
                let safe_bak = validate_relative_mod_path(bak_rel)?;
                let bak_path = backup_dir.join(&safe_bak);
                if bak_path.is_file() {
                    atomic_copy_file(&bak_path, &target_path)?;
                    restored_backups_to_unlink.push(bak_path);
                    stats.restored_backup_count += 1;
                } else if let Ok(meta) = fs::symlink_metadata(&target_path) {
                    if !meta.is_dir() && !meta.file_type().is_symlink() {
                        fs::remove_file(&target_path)?;
                    }
                }
            } else {
                if let Ok(meta) = fs::symlink_metadata(&target_path) {
                    if !meta.is_dir() && !meta.file_type().is_symlink() {
                        fs::remove_file(&target_path)?;
                    }
                }
                prune_empty_parent_dirs(&target_path, &stop_roots);
            }
        }
    }

    for (target_key, spec) in desired {
        ensure_no_escaping_symlink_under_checked(&spec.validated_root, &spec.target_path, true)?;
        let prev = working_deployed.get(&target_key);
        let backup_rel_path = prev.and_then(|r| r.backup_rel_path.clone());

        if let Some(prev_rec) = prev {
            if !prev_rec.owner_mod_id.is_empty()
                && prev_rec.owner_mod_id == spec.owner_mod_id
                && is_deployed_file_up_to_date(
                    &spec.staged_src,
                    &spec.target_path,
                    &spec.expected_sha256,
                    &prev_rec.method,
                )
            {
                stats.deployed_count += 1;
                if prev_rec.method == "hardlink" {
                    stats.hardlink_count += 1;
                } else {
                    stats.copy_count += 1;
                }
                new_deployed.insert(
                    target_key,
                    DeployedFileRecord {
                        owner_mod_id: spec.owner_mod_id,
                        backup_rel_path,
                        method: prev_rec.method.clone(),
                    },
                );
                continue;
            }
        }

        hook(ReconcileHookPoint::BeforePhase2Deploy, Some(&spec.target_path))?;
        let method = deploy_file_hardlink_or_copy(&spec.staged_src, &spec.target_path)?;
        stats.deployed_count += 1;
        if method == "hardlink" {
            stats.hardlink_count += 1;
        } else {
            stats.copy_count += 1;
        }

        new_deployed.insert(
            target_key,
            DeployedFileRecord {
                owner_mod_id: spec.owner_mod_id,
                backup_rel_path,
                method: method.to_string(),
            },
        );
    }

    // Phase 3: Save final registry.json atomically before unlinking any restored `.orig` backups
    if let Err(e) = hook(ReconcileHookPoint::BeforePhase3Save, None) {
        if let Some(game) = registry.games.get_mut(appid) {
            game.mods = pre_mutation_mods;
            game.deployed_files = working_deployed;
        }
        return Err(e);
    }
    if let Some(game) = registry.games.get_mut(appid) {
        game.mods = post_mutation_mods;
        game.deployed_files = new_deployed;
    }
    if let Err(e) = save_registry_atomic(mods_data_dir, registry) {
        if let Some(game) = registry.games.get_mut(appid) {
            game.mods = pre_mutation_mods;
            game.deployed_files = working_deployed;
        }
        return Err(e);
    }

    // Phase 4: Unlink restored `.orig` backups only after final save_registry_atomic succeeds
    for bak_path in restored_backups_to_unlink {
        let _ = fs::remove_file(&bak_path);
    }

    Ok(stats)
}

// ==================== Install, Toggle, Reorder & Uninstall Operations ====================

fn copy_normalized_tree_to_staging(
    src_root: &Path,
    staging_dir: &Path,
    strip_prefix: Option<&str>,
) -> CoreResult<Vec<StagedModFile>> {
    let (raw_files, _) = walk_folder_files_bounded(src_root, MAX_ARCHIVE_SCAN_ENTRIES)?;
    if raw_files.is_empty() {
        return Err(CoreError::InvalidInput("解压后未发现可安装的模组文件".into()));
    }

    let prefix_norm = strip_prefix
        .map(|s| s.trim().replace('\\', "/").trim_matches('/').to_string())
        .filter(|s| !s.is_empty());

    fs::create_dir_all(staging_dir)?;
    let mut staged_files = Vec::new();
    let mut seen_rel = HashSet::new();

    for raw_rel in raw_files {
        if is_junk_entry(&raw_rel) {
            continue;
        }
        let target_rel = if let Some(ref pre) = prefix_norm {
            let pre_slash = format!("{}/", pre);
            if let Some(rest) = raw_rel.strip_prefix(&pre_slash) {
                rest.to_string()
            } else if raw_rel.to_lowercase().starts_with(&pre_slash.to_lowercase()) {
                raw_rel[pre_slash.len()..].to_string()
            } else {
                raw_rel.clone()
            }
        } else {
            raw_rel.clone()
        };

        let safe_rel = validate_relative_mod_path(&target_rel)?;
        if safe_rel.is_empty() || !seen_rel.insert(safe_rel.clone()) {
            continue;
        }

        let src_file = src_root.join(&raw_rel);
        let dst_file = staging_dir.join(&safe_rel);
        ensure_no_escaping_symlink_under(staging_dir, &dst_file)?;
        atomic_copy_file(&src_file, &dst_file)?;
        let (sha256, size) = sha256_file_hex(&dst_file)?;
        staged_files.push(StagedModFile {
            rel_path: safe_rel,
            sha256,
            size,
        });
    }

    if staged_files.is_empty() {
        return Err(CoreError::InvalidInput("清理包装目录后没有剩余有效文件".into()));
    }

    Ok(staged_files)
}

fn install_mod_with_context(
    req: InstallModRequest,
    home_dir: &Path,
    mods_data_dir: &Path,
    probed_games: &[ProbedInstalledGame],
    game_running_override: Option<bool>,
) -> CoreResult<ModInstallResult> {
    let appid = validate_appid(&req.appid)?;
    let source_trimmed = req.source_path.trim();
    if source_trimmed.is_empty() {
        return Err(CoreError::InvalidInput("模组来源路径不能为空".into()));
    }
    let source_path = PathBuf::from(source_trimmed);
    let src_meta = fs::symlink_metadata(&source_path)
        .map_err(|_| CoreError::NotFound(format!("找不到模组来源：{}", source_path.display())))?;
    if src_meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(
            "安全策略拒绝安装符号链接来源".into(),
        ));
    }

    let validated_target_root = ensure_user_writable_path(&req.target_root, home_dir, false)?;
    let safe_target_rel = validate_relative_mod_path(&req.target_rel_dir)?;

    let probed_game = probed_games.iter().find(|g| g.appid == appid);
    let library_root = probed_game
        .map(|g| g.library_root.clone())
        .unwrap_or_else(|| {
            // Infer library root if target_root lives under <lib>/steamapps/...
            let s = validated_target_root.to_string_lossy().replace('\\', "/");
            if let Some(idx) = s.find("/steamapps/") {
                s[..idx].to_string()
            } else {
                String::new()
            }
        });

    let _lock = RegistryFileLock::acquire(mods_data_dir)?;
    let mut registry = load_registry_from(mods_data_dir)?;

    let mod_id = format!("mod_{}", Uuid::new_v4().simple());
    let staging_parent = resolve_staging_root(&library_root, mods_data_dir, &appid);
    let staging_dir = staging_parent.join(&mod_id);
    fs::create_dir_all(&staging_parent)?;

    let source_name = source_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mod".into());

    // Stage normalized payload into `<library_root>/.lindeck-mods-staging/<appid>/<mod_id>/`
    let staged_res: CoreResult<Vec<StagedModFile>> = if src_meta.is_dir() {
        copy_normalized_tree_to_staging(&source_path, &staging_dir, req.strip_prefix.as_deref())
    } else if detect_archive_format(&source_name).is_some() {
        let temp_extract = staging_parent.join(format!(".extract_tmp_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&temp_extract)?;
        let extract_out = extract_archive_windows_style(
            source_trimmed,
            "custom",
            Some(&temp_extract.to_string_lossy()),
            false,
        );
        let stage_result = match extract_out {
            Ok(_) => copy_normalized_tree_to_staging(
                &temp_extract,
                &staging_dir,
                req.strip_prefix.as_deref(),
            ),
            Err(e) => Err(e),
        };
        let _ = fs::remove_dir_all(&temp_extract);
        stage_result
    } else {
        // Single loose file (.pak / .dll / .archive / .esp)
        let safe_name = validate_relative_mod_path(&source_name)?;
        if safe_name.is_empty() {
            Err(CoreError::InvalidInput("无效的源文件名".into()))
        } else {
            fs::create_dir_all(&staging_dir)?;
            let dst = staging_dir.join(&safe_name);
            atomic_copy_file(&source_path, &dst)?;
            let (sha256, size) = sha256_file_hex(&dst)?;
            Ok(vec![StagedModFile {
                rel_path: safe_name,
                sha256,
                size,
            }])
        }
    };

    let staged_files = match staged_res {
        Ok(files) => files,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(e);
        }
    };

    // Union caller-provided dll_overrides with auto-detected proxy DLLs from staged files
    let staged_rel_paths: Vec<String> = staged_files.iter().map(|f| f.rel_path.clone()).collect();
    let mut dll_set: BTreeSet<String> = detect_dll_overrides_from_paths(&staged_rel_paths)
        .into_iter()
        .collect();
    for d in &req.dll_overrides {
        let clean = d.trim().to_lowercase();
        let stem = clean.strip_suffix(".dll").unwrap_or(&clean).trim();
        if !stem.is_empty() {
            dll_set.insert(stem.to_string());
        }
    }
    let dll_overrides: Vec<String> = dll_set.into_iter().collect();

    let running = game_running_override.unwrap_or_else(|| is_game_running(&appid));
    let staged_only_game_running = running && req.enable_after_install;
    let effective_enabled = req.enable_after_install && !running;

    let game_entry = registry
        .games
        .entry(appid.clone())
        .or_insert_with(|| ManagedModGame {
            appid: appid.clone(),
            name: probed_game
                .map(|g| g.name.clone())
                .unwrap_or_else(|| format!("AppID {}", appid)),
            install_path: probed_game
                .map(|g| g.install_path.clone())
                .unwrap_or_else(|| validated_target_root.to_string_lossy().into_owned()),
            proton_drive_c: probed_game.and_then(|g| g.proton_drive_c.clone()),
            library_root: library_root.clone(),
            engine: probed_game
                .map(|g| g.engine.clone())
                .unwrap_or_else(|| "generic".into()),
            mods: Vec::new(),
            deployed_files: BTreeMap::new(),
        });

    // Keep metadata fresh when re-discovered
    if let Some(pg) = probed_game {
        game_entry.name = pg.name.clone();
        game_entry.install_path = pg.install_path.clone();
        game_entry.proton_drive_c = pg.proton_drive_c.clone();
        game_entry.library_root = pg.library_root.clone();
        game_entry.engine = pg.engine.clone();
    }

    let next_priority = game_entry
        .mods
        .iter()
        .map(|m| m.priority)
        .max()
        .map(|p| p.saturating_add(10))
        .unwrap_or(100);

    let clean_mod_name = if req.mod_name.trim().is_empty() {
        strip_archive_extension(&source_name)
    } else {
        req.mod_name.trim().to_string()
    };

    let mod_entry = ManagedModEntry {
        id: mod_id.clone(),
        name: clean_mod_name.clone(),
        enabled: effective_enabled,
        priority: next_priority,
        mod_type: if req.mod_type.trim().is_empty() {
            "generic".into()
        } else {
            req.mod_type.trim().to_string()
        },
        target_root: validated_target_root.to_string_lossy().into_owned(),
        target_rel_dir: safe_target_rel,
        staging_dir: staging_dir.to_string_lossy().into_owned(),
        files: staged_files,
        dll_overrides,
        source_archive: source_name,
        installed_at: Utc::now().to_rfc3339(),
        notes: req.notes.trim().to_string(),
    };

    let pre_mutation_mods = game_entry.mods.clone();
    game_entry.mods.push(mod_entry.clone());

    let stats = if effective_enabled {
        match reconcile_game_mods_atomic(
            &mut registry,
            &appid,
            pre_mutation_mods,
            home_dir,
            mods_data_dir,
        ) {
            Ok(s) => s,
            Err(e) => {
                // Roll back staged entry on deploy failure
                if let Some(g) = registry.games.get_mut(&appid) {
                    g.mods.retain(|m| m.id != mod_id);
                }
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(e);
            }
        }
    } else {
        save_registry_atomic(mods_data_dir, &mut registry)?;
        ReconcileStats::default()
    };

    let (req_dlls, req_extras) =
        collect_enabled_launch_requirements(registry.games.get(&appid), &appid);
    let current_opts = find_steam_launch_options_readonly(home_dir, &appid);
    let recommended_launch_options =
        build_launch_option_recommendation(&appid, &req_dlls, &req_extras, current_opts);

    let message = if staged_only_game_running {
        format!(
            "检测到游戏正在运行：已将「{}」安全暂存至隔离区（暂未启用），请退出游戏后再一键开启",
            clean_mod_name
        )
    } else if effective_enabled {
        format!(
            "已安全安装并启用「{}」（部署 {} 个文件，硬链接 {} / 复制 {}，备份原版 {}）",
            clean_mod_name,
            stats.deployed_count,
            stats.hardlink_count,
            stats.copy_count,
            stats.backup_count
        )
    } else {
        format!("已安全暂存「{}」（未启用，随时可在游戏列表或游戏模式一键开启）", clean_mod_name)
    };

    Ok(ModInstallResult {
        appid,
        mod_entry,
        deployed_count: stats.deployed_count,
        hardlink_count: stats.hardlink_count,
        copy_count: stats.copy_count,
        backup_count: stats.backup_count,
        staged_only_game_running,
        recommended_launch_options,
        message,
    })
}

/// Validate target paths, stage normalized payload, update `registry.json`, and reconcile game mods atomically.
pub fn install_mod_from_source(req: InstallModRequest) -> CoreResult<ModInstallResult> {
    let home = resolve_home_dir();
    let mods_data_dir = resolve_mods_data_dir();
    let probed = discover_probed_games(&home);
    install_mod_with_context(req, &home, &mods_data_dir, &probed, None)
}

fn set_mod_enabled_with_context(
    appid_raw: &str,
    mod_id_raw: &str,
    enabled: bool,
    home_dir: &Path,
    mods_data_dir: &Path,
    game_running_override: Option<bool>,
) -> CoreResult<ModToggleResult> {
    let appid = validate_appid(appid_raw)?;
    let mod_id = validate_mod_id(mod_id_raw)?;

    if game_running_override.unwrap_or_else(|| is_game_running(&appid)) {
        return Err(CoreError::InvalidInput(
            "游戏正在运行中，请先退出游戏后再切换模组开关，以防文件损坏".into(),
        ));
    }

    let _lock = RegistryFileLock::acquire(mods_data_dir)?;
    let mut registry = load_registry_from(mods_data_dir)?;
    let (mod_name, priority, pre_mutation_mods) = {
        let game = registry
            .games
            .get_mut(&appid)
            .ok_or_else(|| CoreError::NotFound(format!("未找到 AppID {} 的模组记录", appid)))?;
        let pre_mods = game.mods.clone();
        let entry = game
            .mods
            .iter_mut()
            .find(|m| m.id == mod_id)
            .ok_or_else(|| CoreError::NotFound(format!("未找到模组 ID：{}", mod_id)))?;
        entry.enabled = enabled;
        (entry.name.clone(), entry.priority, pre_mods)
    };

    let stats = reconcile_game_mods_atomic(
        &mut registry,
        &appid,
        pre_mutation_mods,
        home_dir,
        mods_data_dir,
    )?;
    let (req_dlls, req_extras) =
        collect_enabled_launch_requirements(registry.games.get(&appid), &appid);
    let current_opts = find_steam_launch_options_readonly(home_dir, &appid);
    let recommended_launch_options =
        build_launch_option_recommendation(&appid, &req_dlls, &req_extras, current_opts);

    let message = if enabled {
        format!(
            "已启用「{}」（部署 {} 个文件：硬链接 {} / 复制 {}）",
            mod_name, stats.deployed_count, stats.hardlink_count, stats.copy_count
        )
    } else if stats.restored_backup_count > 0 {
        format!(
            "已停用「{}」，并无损还原了 {} 个原版游戏文件",
            mod_name, stats.restored_backup_count
        )
    } else {
        format!("已停用「{}」并清理已部署模组文件", mod_name)
    };

    Ok(ModToggleResult {
        appid,
        mod_id,
        enabled,
        priority,
        deployed_count: stats.deployed_count,
        restored_backup_count: stats.restored_backup_count,
        hardlink_count: stats.hardlink_count,
        copy_count: stats.copy_count,
        recommended_launch_options,
        message,
    })
}

/// Enable or disable an installed mod cleanly with running-game guard, hardlink/copy deploy, and backup restore.
pub fn set_mod_enabled(appid: &str, mod_id: &str, enabled: bool) -> CoreResult<ModToggleResult> {
    let home = resolve_home_dir();
    let mods_data_dir = resolve_mods_data_dir();
    set_mod_enabled_with_context(appid, mod_id, enabled, &home, &mods_data_dir, None)
}

fn set_mod_priority_with_context(
    appid_raw: &str,
    mod_id_raw: &str,
    priority: i32,
    home_dir: &Path,
    mods_data_dir: &Path,
    game_running_override: Option<bool>,
) -> CoreResult<ModToggleResult> {
    let appid = validate_appid(appid_raw)?;
    let mod_id = validate_mod_id(mod_id_raw)?;

    if game_running_override.unwrap_or_else(|| is_game_running(&appid)) {
        return Err(CoreError::InvalidInput(
            "游戏正在运行中，请先退出游戏后再调整模组优先级".into(),
        ));
    }

    let _lock = RegistryFileLock::acquire(mods_data_dir)?;
    let mut registry = load_registry_from(mods_data_dir)?;
    let (mod_name, enabled, pre_mutation_mods) = {
        let game = registry
            .games
            .get_mut(&appid)
            .ok_or_else(|| CoreError::NotFound(format!("未找到 AppID {} 的模组记录", appid)))?;
        let pre_mods = game.mods.clone();
        let entry = game
            .mods
            .iter_mut()
            .find(|m| m.id == mod_id)
            .ok_or_else(|| CoreError::NotFound(format!("未找到模组 ID：{}", mod_id)))?;
        entry.priority = priority;
        (entry.name.clone(), entry.enabled, pre_mods)
    };

    let stats = reconcile_game_mods_atomic(
        &mut registry,
        &appid,
        pre_mutation_mods,
        home_dir,
        mods_data_dir,
    )?;
    let (req_dlls, req_extras) =
        collect_enabled_launch_requirements(registry.games.get(&appid), &appid);
    let current_opts = find_steam_launch_options_readonly(home_dir, &appid);
    let recommended_launch_options =
        build_launch_option_recommendation(&appid, &req_dlls, &req_extras, current_opts);

    Ok(ModToggleResult {
        appid,
        mod_id,
        enabled,
        priority,
        deployed_count: stats.deployed_count,
        restored_backup_count: stats.restored_backup_count,
        hardlink_count: stats.hardlink_count,
        copy_count: stats.copy_count,
        recommended_launch_options,
        message: format!("已将「{}」优先级调整为 {} 并重新裁决覆盖关系", mod_name, priority),
    })
}

/// Update mod load-order priority (higher wins conflicts) and re-reconcile deployed files.
pub fn set_mod_priority(appid: &str, mod_id: &str, priority: i32) -> CoreResult<ModToggleResult> {
    let home = resolve_home_dir();
    let mods_data_dir = resolve_mods_data_dir();
    set_mod_priority_with_context(appid, mod_id, priority, &home, &mods_data_dir, None)
}

fn uninstall_mod_with_context(
    appid_raw: &str,
    mod_id_raw: &str,
    home_dir: &Path,
    mods_data_dir: &Path,
    game_running_override: Option<bool>,
) -> CoreResult<ModUninstallResult> {
    let appid = validate_appid(appid_raw)?;
    let mod_id = validate_mod_id(mod_id_raw)?;

    if game_running_override.unwrap_or_else(|| is_game_running(&appid)) {
        return Err(CoreError::InvalidInput(
            "游戏正在运行中，请先退出游戏后再卸载模组".into(),
        ));
    }

    let _lock = RegistryFileLock::acquire(mods_data_dir)?;
    let mut registry = load_registry_from(mods_data_dir)?;
    let (mod_name, staging_dir_str, freed_bytes, library_root, pre_mutation_mods) = {
        let game = registry
            .games
            .get_mut(&appid)
            .ok_or_else(|| CoreError::NotFound(format!("未找到 AppID {} 的模组记录", appid)))?;
        let pre_mods = game.mods.clone();
        let pos = game
            .mods
            .iter()
            .position(|m| m.id == mod_id)
            .ok_or_else(|| CoreError::NotFound(format!("未找到模组 ID：{}", mod_id)))?;
        let removed = game.mods.remove(pos);
        let freed: u64 = removed.files.iter().map(|f| f.size).sum();
        (
            removed.name,
            removed.staging_dir,
            freed,
            game.library_root.clone(),
            pre_mods,
        )
    };

    // Reconcile with mod removed -> restores vanilla backups, saves registry.json, then unlinks `.orig`
    let stats = reconcile_game_mods_atomic(
        &mut registry,
        &appid,
        pre_mutation_mods,
        home_dir,
        mods_data_dir,
    )?;

    // Strictly verify staging_dir is inside `.lindeck-mods-staging` or `<mods_data_dir>/staging`
    // and delete ONLY after final save_registry_atomic succeeded
    let staging_path = PathBuf::from(&staging_dir_str);
    let expected_parent_a = resolve_staging_root(&library_root, mods_data_dir, &appid);
    let expected_parent_b = mods_data_dir.join("staging").join(&appid);
    if staging_path.exists() {
        let meta = fs::symlink_metadata(&staging_path)?;
        if !meta.file_type().is_symlink() && meta.is_dir() {
            let staging_canon = fs::canonicalize(&staging_path).unwrap_or(staging_path.clone());
            let allowed_a = fs::canonicalize(&expected_parent_a)
                .map(|p| staging_canon.starts_with(&p) && staging_canon != p)
                .unwrap_or(false);
            let allowed_b = fs::canonicalize(&expected_parent_b)
                .map(|p| staging_canon.starts_with(&p) && staging_canon != p)
                .unwrap_or(false);
            if allowed_a || allowed_b {
                let _ = fs::remove_dir_all(&staging_canon);
            }
        }
    }

    Ok(ModUninstallResult {
        appid,
        mod_id,
        mod_name: mod_name.clone(),
        restored_backup_count: stats.restored_backup_count,
        freed_bytes,
        message: if stats.restored_backup_count > 0 {
            format!(
                "已彻底卸载「{}」，并还原 {} 个原版文件",
                mod_name, stats.restored_backup_count
            )
        } else {
            format!("已彻底卸载「{}」并清理暂存文件", mod_name)
        },
    })
}

/// Disable mod, restore vanilla backups, remove staging directory, and clean registry entry.
pub fn uninstall_mod(appid: &str, mod_id: &str) -> CoreResult<ModUninstallResult> {
    let home = resolve_home_dir();
    let mods_data_dir = resolve_mods_data_dir();
    uninstall_mod_with_context(appid, mod_id, &home, &mods_data_dir, None)
}

/// Merge all enabled mods' `dll_overrides` and extra launch args into an exact Steam launch-option string
/// and verify read-only against Steam's `localconfig.vdf`.
pub fn get_recommended_launch_options(appid_raw: &str) -> CoreResult<LaunchOptionRecommendation> {
    let appid = validate_appid(appid_raw)?;
    let home = resolve_home_dir();
    let mods_data_dir = resolve_mods_data_dir();
    let registry = load_registry_from(&mods_data_dir)?;
    let game = registry.games.get(&appid);
    let (dlls, extras) = collect_enabled_launch_requirements(game, &appid);
    let current = find_steam_launch_options_readonly(&home, &appid);
    Ok(build_launch_option_recommendation(&appid, &dlls, &extras, current))
}

// ==================== Legitimate Mod Sources Guide & Safe Picker/URL Helpers ====================

fn build_workshop_quick_links(probed: Vec<ProbedInstalledGame>) -> Vec<WorkshopQuickLink> {
    let mut seen_appids: HashSet<String> = HashSet::new();
    probed
        .into_iter()
        .filter(|g| g.workshop_supported && seen_appids.insert(g.appid.clone()))
        .map(|g| WorkshopQuickLink {
            workshop_url: format!("steam://url/SteamWorkshopPage/{}", g.appid),
            web_url: format!("https://steamcommunity.com/app/{}/workshop/", g.appid),
            appid: g.appid,
            game_name: g.name,
            cn_name: g.cn_name,
        })
        .collect()
}

/// Return curated legitimate mod sources + 1-click Steam Workshop links for user's installed games.
pub fn get_legitimate_mod_sources() -> CoreResult<LegitimateModSourcesReport> {
    let home = resolve_home_dir();
    let probed = discover_probed_games(&home);
    let workshop_games = build_workshop_quick_links(probed);

    let sources = vec![
        ModSourceGuideItem {
            id: "steam_workshop".into(),
            name: "Steam 创意工坊 (Steam Workshop)".into(),
            badge: "最省心首选".into(),
            category: "official".into(),
            url: "https://steamcommunity.com/workshop/".into(),
            summary: "Valve 官方模组平台，点「订阅」自动下载并跟随游戏版本自动更新，完全兼容 SteamOS 与云同步。".into(),
            best_for: "巫师 3、环世界、饥荒、泰拉瑞亚、求生之路 2、文明 6、杀戮尖塔、骑马与砍杀 2 等".into(),
            tips: "凡是支持创意工坊的游戏，优先直接用创意工坊，无需手动导入压缩包！".into(),
        },
        ModSourceGuideItem {
            id: "nexus_mods".into(),
            name: "Nexus Mods (N 网)".into(),
            badge: "单机大作最全".into(),
            category: "international".into(),
            url: "https://www.nexusmods.com/".into(),
            summary: "全球最大单机游戏 Mod 社区，版本清晰、更新日志与依赖说明规范，适合 Manual Download 下载压缩包后用 LinDeck 一键自动识别导入。".into(),
            best_for: "黑神话：悟空、赛博朋克 2077、博德之门 3、星露谷、怪猎、生化危机、老头环、帕鲁、剑星".into(),
            tips: "在网页端选择「Manual Download → Slow Download」下载到 ~/Downloads，再回到 LinDeck「导入与自动识别」点一下即可！".into(),
        },
        ModSourceGuideItem {
            id: "thunderstore".into(),
            name: "Thunderstore".into(),
            badge: "Unity / 联机首选".into(),
            category: "international".into(),
            url: "https://thunderstore.io/".into(),
            summary: "专精 Unity / BepInEx 游戏的开源模组平台，提供标准 manifest.json 依赖描述。".into(),
            best_for: "雨中冒险 2、英灵神殿、致命公司、戴森球计划、幻兽帕鲁等".into(),
            tips: "单个模组可直接用 LinDeck 导入；如果要和朋友同步上百个联机整合包，推荐搭配 Discover 的 r2modman。".into(),
        },
        ModSourceGuideItem {
            id: "modrinth_curseforge".into(),
            name: "Modrinth & CurseForge".into(),
            badge: "沙盒与独立佳作".into(),
            category: "international".into(),
            url: "https://modrinth.com/".into(),
            summary: "沙盒类与独立游戏主流正版模组库，开放透明、审核严格。".into(),
            best_for: "Minecraft、方舟、Sims、各类沙盒与独立游戏".into(),
            tips: "优先下载纯净 .zip / .jar / .pak 文件，远离第三方不明打包器。".into(),
        },
        ModSourceGuideItem {
            id: "gamebanana".into(),
            name: "GameBanana".into(),
            badge: "外观与动作社区".into(),
            category: "international".into(),
            url: "https://gamebanana.com/".into(),
            summary: "老牌动作、格斗与独立游戏外观替换、角色模型与音效模组社区。".into(),
            best_for: "格斗游戏、空洞骑士、女神异闻录、各类独立动作游戏".into(),
            tips: "下载后留意压缩包内层级，LinDeck 会自动剥离套娃目录并展示文件预览。".into(),
        },
        ModSourceGuideItem {
            id: "cn_guides".into(),
            name: "国内玩家攻略与汉化交流（小黑盒 / B站 / NGA / 3DM 论坛）".into(),
            badge: "中文教程参考".into(),
            category: "community".into(),
            url: "https://www.bilibili.com/".into(),
            summary: "适合查阅 Steam Deck 专属参数教程、国产大作 Mod 推荐与避坑指南。".into(),
            best_for: "黑神话：悟空、剑星、怪猎荒野、星露谷中文整合攻略".into(),
            tips: "警惕部分网站所谓的「高速下载器 .exe」或付费倒卖开源 Mod！真正的 Mod 几乎都是 .zip/.7z/.rar/.pak 压缩包。".into(),
        },
        ModSourceGuideItem {
            id: "limo_advanced".into(),
            name: "进阶工具推荐：Limo (Discover Flatpak)".into(),
            badge: "百款老滚/辐射专用".into(),
            category: "advanced".into(),
            url: "https://flathub.org/apps/io.github.limo_app.limo".into(),
            summary: "面向重度 Bethesda 玩家的原生 Linux 管理器，完整支持 FOMOD 交互安装器与 LOOT 自动排序。".into(),
            best_for: "需要安装 100+ 复杂 FOMOD 与插件排序的上古卷轴 5 / 辐射 4".into(),
            tips: "日常几十款以内普通模组与掌机一键开关用 LinDeck 最顺手；超大型老滚整合包可交给 Limo。".into(),
        },
    ];

    let safety_rules = vec![
        "只下载 .zip / .7z / .rar / .pak / .archive 等模组文件包，切勿运行不明来源的「高速下载器.exe」或「一键安装器.exe」。".into(),
        "LinDeck 采用「隔离暂存 + 原始文件自动备份」机制，绝不修改只读系统目录，关闭或卸载模组可无损还原原版文件。".into(),
        "带有 EAC / BattlEye 等在线反作弊的游戏（如艾尔登法环），使用模组时请务必保持离线模式，避免账号封禁风险。".into(),
        "所有需要 Proxy DLL（如 dinput8 / winhttp / dwmapi / version）的模组，请按提示把 WINEDLLOVERRIDES 复制到 Steam 启动选项。".into(),
    ];

    Ok(LegitimateModSourcesReport {
        workshop_games,
        sources,
        safety_rules,
    })
}

/// Strictly validate an external mod-guide URL against our allowlist before opening.
pub fn validate_external_mod_url(url: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r')
    {
        return Err(CoreError::InvalidInput("链接格式无效".into()));
    }
    if let Some(rest) = trimmed.strip_prefix("steam://url/SteamWorkshopPage/") {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) && rest.len() <= 16 {
            return Ok(trimmed.to_string());
        }
        return Err(CoreError::SecurityViolation("无效的 Steam 创意工坊链接".into()));
    }
    if let Some(after_https) = trimmed.strip_prefix("https://") {
        let host = after_https
            .split('/')
            .next()
            .unwrap_or("")
            .to_lowercase();
        if ALLOWED_EXTERNAL_HOSTS.contains(&host.as_str()) {
            return Ok(trimmed.to_string());
        }
    }
    Err(CoreError::SecurityViolation(format!(
        "仅允许打开内置正版模组白名单站点：{}",
        trimmed
    )))
}

/// Open an allowlisted external mod source URL or `steam://url/SteamWorkshopPage/<appid>` via `xdg-open`.
pub fn open_mod_external_url(url: &str) -> CoreResult<String> {
    let safe_url = validate_external_mod_url(url)?;
    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        host_command("xdg-open")
            .arg(&safe_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(format!("已调用系统浏览器/Steam 打开：{}", safe_url))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = safe_url;
        Err(CoreError::UnsupportedPlatform(
            "外部链接跳转仅在 SteamOS / Linux 桌面环境下支持".into(),
        ))
    }
}

/// Open a native KDE (`kdialog`) or GTK (`zenity`) file/folder picker starting at `~/Downloads`.
pub fn pick_mod_source_path(pick_folder: bool) -> CoreResult<Option<String>> {
    #[cfg(target_os = "linux")]
    {
        let start_dir = resolve_home_dir().join("Downloads");
        let start_str = if start_dir.is_dir() {
            start_dir.to_string_lossy().into_owned()
        } else {
            resolve_home_dir().to_string_lossy().into_owned()
        };

        // Prefer KDE kdialog (native on SteamOS Desktop Mode)
        let mut kd = host_command("kdialog");
        if pick_folder {
            kd.args([
                "--title",
                "选择已解压的模组文件夹 - LinDeck",
                "--getexistingdirectory",
                &start_str,
            ]);
        } else {
            kd.args([
                "--title",
                "选择模组压缩包或文件 - LinDeck",
                "--getopenfilename",
                &start_str,
                "*.zip *.7z *.rar *.tar.gz *.pak *.dll *.archive *.esp *.esm|模组文件与压缩包",
            ]);
        }
        if let Ok(out) = kd.output() {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            // Exit code 1 means user clicked Cancel in kdialog
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        // Fallback to zenity
        let mut zn = host_command("zenity");
        zn.arg("--file-selection");
        if pick_folder {
            zn.arg("--directory");
            zn.args(["--title=选择已解压的模组文件夹 - LinDeck"]);
        } else {
            zn.args(["--title=选择模组压缩包或文件 - LinDeck"]);
        }
        zn.arg(format!("--filename={}/", start_str.trim_end_matches('/')));
        if let Ok(out) = zn.output() {
            if out.status.success() {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!picked.is_empty()).then_some(picked));
            }
            if out.status.code() == Some(1) {
                return Ok(None);
            }
        }

        Err(CoreError::UnsupportedPlatform(
            "未检测到系统文件选择器（kdialog / zenity），请直接粘贴路径或从下载列表点击导入".into(),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = pick_folder;
        Err(CoreError::UnsupportedPlatform(
            "原生文件选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

// ==================== Pure-Rust Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_installed_games() -> Vec<ProbedInstalledGame> {
        vec![
            ProbedInstalledGame {
                appid: "2358720".into(),
                appid_num: 2358720,
                name: "Black Myth: Wukong".into(),
                cn_name: Some("黑神话：悟空".into()),
                install_path: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong".into(),
                proton_drive_c: Some(
                    "/home/deck/.local/share/Steam/steamapps/compatdata/2358720/pfx/drive_c".into(),
                ),
                library_root: "/home/deck/.local/share/Steam".into(),
                is_removable_lib: false,
                engine: "unreal".into(),
                ue_subdir: Some("b1".into()),
                default_mod_rel_dir: "b1/Content/Paks/~mods".into(),
                proton_mod_rel_dir: None,
                extra_launch_args: vec!["-fileopenlog".into()],
                workshop_supported: false,
                disk_size_bytes: 128_000_000_000,
            },
            ProbedInstalledGame {
                appid: "1091500".into(),
                appid_num: 1091500,
                name: "Cyberpunk 2077".into(),
                cn_name: Some("赛博朋克 2077".into()),
                install_path: "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077".into(),
                proton_drive_c: Some(
                    "/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c".into(),
                ),
                library_root: "/home/deck/.local/share/Steam".into(),
                is_removable_lib: false,
                engine: "cyberpunk".into(),
                ue_subdir: None,
                default_mod_rel_dir: "archive/pc/mod".into(),
                proton_mod_rel_dir: None,
                extra_launch_args: vec![],
                workshop_supported: false,
                disk_size_bytes: 72_000_000_000,
            },
            ProbedInstalledGame {
                appid: "413150".into(),
                appid_num: 413150,
                name: "Stardew Valley".into(),
                cn_name: Some("星露谷物语".into()),
                install_path: "/home/deck/.local/share/Steam/steamapps/common/Stardew Valley".into(),
                proton_drive_c: None,
                library_root: "/home/deck/.local/share/Steam".into(),
                is_removable_lib: false,
                engine: "stardew".into(),
                ue_subdir: None,
                default_mod_rel_dir: "Mods".into(),
                proton_mod_rel_dir: None,
                extra_launch_args: vec![],
                workshop_supported: false,
                disk_size_bytes: 1_200_000_000,
            },
            ProbedInstalledGame {
                appid: "1086940".into(),
                appid_num: 1086940,
                name: "Baldur's Gate 3".into(),
                cn_name: Some("博德之门 3".into()),
                install_path: "/run/media/mmcblk0p1/steamapps/common/Baldurs Gate 3".into(),
                proton_drive_c: Some(
                    "/home/deck/.local/share/Steam/steamapps/compatdata/1086940/pfx/drive_c".into(),
                ),
                library_root: "/run/media/mmcblk0p1".into(),
                is_removable_lib: true,
                engine: "bg3".into(),
                ue_subdir: None,
                default_mod_rel_dir: String::new(),
                proton_mod_rel_dir: Some(
                    "users/steamuser/AppData/Local/Larian Studios/Baldur's Gate 3/Mods".into(),
                ),
                extra_launch_args: vec![],
                workshop_supported: false,
                disk_size_bytes: 142_000_000_000,
            },
            ProbedInstalledGame {
                appid: "2050650".into(),
                appid_num: 2050650,
                name: "Resident Evil 4".into(),
                cn_name: Some("生化危机 4 重制版".into()),
                install_path: "/run/media/mmcblk0p1/steamapps/common/RESIDENT EVIL 4 BIOHAZARD RE4".into(),
                proton_drive_c: None,
                library_root: "/run/media/mmcblk0p1".into(),
                is_removable_lib: true,
                engine: "re_engine".into(),
                ue_subdir: None,
                default_mod_rel_dir: String::new(),
                proton_mod_rel_dir: None,
                extra_launch_args: vec![],
                workshop_supported: false,
                disk_size_bytes: 60_000_000_000,
            },
            ProbedInstalledGame {
                appid: "632360".into(),
                appid_num: 632360,
                name: "Risk of Rain 2".into(),
                cn_name: Some("雨中冒险 2".into()),
                install_path: "/home/deck/.local/share/Steam/steamapps/common/Risk of Rain 2".into(),
                proton_drive_c: None,
                library_root: "/home/deck/.local/share/Steam".into(),
                is_removable_lib: false,
                engine: "unity".into(),
                ue_subdir: None,
                default_mod_rel_dir: "BepInEx/plugins".into(),
                proton_mod_rel_dir: None,
                extra_launch_args: vec![],
                workshop_supported: false,
                disk_size_bytes: 4_500_000_000,
            },
        ]
    }

    #[test]
    fn strips_junk_wrappers_while_preserving_structural_dirs() {
        let wrapped = vec![
            "__MACOSX/._README.txt".into(),
            "CoolMod_v2/b1/Content/Paks/~mods/NoFog_P.pak".into(),
            "CoolMod_v2/b1/Content/Paks/~mods/NoFog_P.utoc".into(),
            "CoolMod_v2/.DS_Store".into(),
        ];
        let pre = detect_redundant_wrapper_prefix(&wrapped);
        assert_eq!(pre.as_deref(), Some("CoolMod_v2"));
        let cleaned = apply_strip_prefix(&wrapped, pre.as_deref());
        assert_eq!(
            cleaned,
            vec![
                "b1/Content/Paks/~mods/NoFog_P.pak",
                "b1/Content/Paks/~mods/NoFog_P.utoc"
            ]
        );

        // Must NOT strip structural `archive/` or Stardew `MyMod/manifest.json`
        let cp = vec!["archive/pc/mod/cool.archive".into()];
        assert_eq!(detect_redundant_wrapper_prefix(&cp), None);

        let stardew = vec!["TractorMod/manifest.json".into(), "TractorMod/TractorMod.dll".into()];
        assert_eq!(detect_redundant_wrapper_prefix(&stardew), None);
    }

    #[test]
    fn detects_ue5_wukong_and_deduplicates_mods_folder() {
        let games = sample_installed_games();
        let entries = vec![
            "Wukong_NoFog/~mods/NoFog_P.pak".into(),
            "Wukong_NoFog/~mods/NoFog_P.utoc".into(),
            "Wukong_NoFog/~mods/NoFog_P.ucas".into(),
        ];
        let res = inspect_mod_entries_against_games(
            "/home/deck/Downloads/黑神话去雾Mod.zip",
            "黑神话去雾Mod.zip",
            "archive",
            &entries,
            2048,
            &games,
            |_, _| Some(b"\x00\x01\x02\x03UEPAK".to_vec()),
        );
        assert_eq!(res.detected_ecosystem, "unreal");
        assert_eq!(res.mod_type, "ue_pak");
        assert_eq!(res.strip_prefix.as_deref(), Some("Wukong_NoFog/~mods"));
        assert_eq!(res.preview_files[0], "NoFog_P.pak");
        assert_eq!(res.candidates[0].appid, "2358720");
        assert_eq!(res.candidates[0].confidence, "high");
        assert_eq!(res.candidates[0].target_rel_dir, "b1/Content/Paks/~mods");
        assert!(res.detected_extra_launch_args.contains(&"-fileopenlog".to_string()));
    }

    #[test]
    fn distinguishes_bg3_lspk_pak_from_unreal_pak() {
        let games = sample_installed_games();
        let entries = vec!["NestedDir/ImprovedUI.pak".into()];
        let res = inspect_mod_entries_against_games(
            "/home/deck/Downloads/ImprovedUI.zip",
            "ImprovedUI.zip",
            "archive",
            &entries,
            1024,
            &games,
            |_, _| Some(b"LSPK\x12\x00\x00\x00".to_vec()),
        );
        assert_eq!(res.detected_ecosystem, "bg3");
        assert_eq!(res.candidates[0].appid, "1086940");
        assert_eq!(res.candidates[0].confidence, "high");
        assert!(res.candidates[0].target_preview_path.contains("Baldur's Gate 3/Mods"));
        // Flattened so .pak does not nest inside subfolder
        assert_eq!(res.preview_files, vec!["ImprovedUI.pak"]);
    }

    #[test]
    fn detects_cyberpunk_re_stardew_and_bepinex() {
        let games = sample_installed_games();

        // Cyberpunk 2077
        let cp = inspect_mod_entries_against_games(
            "/tmp/cet.zip",
            "cet.zip",
            "archive",
            &[
                "bin/x64/version.dll".into(),
                "bin/x64/plugins/cyber_engine_tweaks/init.lua".into(),
            ],
            500,
            &games,
            |_, _| None,
        );
        assert_eq!(cp.detected_ecosystem, "cyberpunk");
        assert_eq!(cp.candidates[0].appid, "1091500");
        assert_eq!(cp.candidates[0].confidence, "high");
        assert_eq!(cp.detected_dll_overrides, vec!["version"]);

        // RE Engine (RE4R)
        let re = inspect_mod_entries_against_games(
            "/tmp/re4_leon.zip",
            "re4_leon.zip",
            "archive",
            &["natives/STM/character/leon.mesh".into(), "modinfo.ini".into()],
            500,
            &games,
            |m, _| {
                if m.ends_with("modinfo.ini") {
                    Some(b"name=RE4 Leon Jacket".to_vec())
                } else {
                    None
                }
            },
        );
        assert_eq!(re.detected_ecosystem, "re_engine");
        assert_eq!(re.candidates[0].appid, "2050650");
        assert_eq!(re.candidates[0].confidence, "high");

        // Stardew SMAPI
        let sv = inspect_mod_entries_against_games(
            "/tmp/tractor.zip",
            "tractor.zip",
            "archive",
            &["TractorMod/manifest.json".into(), "TractorMod/TractorMod.dll".into()],
            500,
            &games,
            |m, _| {
                if m.ends_with("manifest.json") {
                    Some(br#"{"Name":"Tractor Mod","UniqueID":"Pathoschild.TractorMod","EntryDll":"TractorMod.dll"}"#.to_vec())
                } else {
                    None
                }
            },
        );
        assert_eq!(sv.detected_ecosystem, "stardew");
        assert_eq!(sv.candidates[0].appid, "413150");
        assert_eq!(sv.candidates[0].confidence, "high");
        assert_eq!(sv.candidates[0].target_rel_dir, "Mods");

        // Unity / BepInEx + Thunderstore
        let uni = inspect_mod_entries_against_games(
            "/tmp/ror2_bep.zip",
            "ror2_bep.zip",
            "archive",
            &["manifest.json".into(), "BepInEx/plugins/ItemStats.dll".into(), "winhttp.dll".into()],
            500,
            &games,
            |m, _| {
                if m.ends_with("manifest.json") {
                    Some(br#"{"version_number":"1.0.0","website_url":"https://thunderstore.io","dependencies":["bbepis-BepInExPack-5.4.2100","RiskofRain2-HookGenPatcher"]}"#.to_vec())
                } else {
                    None
                }
            },
        );
        assert_eq!(uni.detected_ecosystem, "unity");
        assert_eq!(uni.candidates[0].appid, "632360");
        assert_eq!(uni.candidates[0].confidence, "high");
        assert_eq!(uni.detected_dll_overrides, vec!["winhttp"]);
    }

    #[test]
    fn flags_bundled_exe_and_fomod_warnings() {
        let games = sample_installed_games();
        let res = inspect_mod_entries_against_games(
            "/tmp/sus_fomod.zip",
            "sus_fomod.zip",
            "archive",
            &[
                "fomod/ModuleConfig.xml".into(),
                "InstallHelper.exe".into(),
                "Data/Cool.esp".into(),
            ],
            100,
            &games,
            |_, _| None,
        );
        assert!(res.warnings.iter().any(|w| w.code == "bundled_executable" && w.level == "danger"));
        assert!(res.warnings.iter().any(|w| w.code == "fomod_detected"));
    }

    #[test]
    fn formats_and_verifies_winedlloverrides_and_localconfig_vdf() {
        let rec = format_recommended_launch_options(
            &["winmm.dll".into(), "version".into(), "winmm".into()],
            &["-fileopenlog".into()],
        );
        assert_eq!(rec, r#"WINEDLLOVERRIDES="version,winmm=n,b" %command% -fileopenlog"#);

        let vdf = r#"
"UserLocalConfigStore"
{
    "Software"
    {
        "Valve"
        {
            "Steam"
            {
                "apps"
                {
                    "2358720"
                    {
                        "LaunchOptions"		"WINEDLLOVERRIDES=\"dwmapi=n,b\" %command% -fileopenlog"
                    }
                }
            }
        }
    }
}
"#;
        let opts = extract_launch_options_from_localconfig_vdf(vdf, "2358720");
        assert_eq!(
            opts.as_deref(),
            Some(r#"WINEDLLOVERRIDES="dwmapi=n,b" %command% -fileopenlog"#)
        );
        let check_ok = build_launch_option_recommendation(
            "2358720",
            &["dwmapi".into()],
            &["-fileopenlog".into()],
            opts.clone(),
        );
        assert!(check_ok.is_configured_in_steam);
        assert!(check_ok.missing_items.is_empty());

        let check_missing = build_launch_option_recommendation(
            "2358720",
            &["dwmapi".into(), "dinput8".into()],
            &["-fileopenlog".into()],
            opts,
        );
        assert!(!check_missing.is_configured_in_steam);
        assert_eq!(check_missing.missing_items, vec!["dinput8.dll"]);
    }

    #[test]
    fn detects_running_game_from_proc_bytes() {
        let env = b"HOME=/home/deck\0SteamAppId=2358720\0DISPLAY=:0\0";
        assert!(proc_bytes_indicate_appid_running(env, b"", "2358720"));
        assert!(!proc_bytes_indicate_appid_running(env, b"", "1091500"));

        let cmd = b"reaper\0SteamLaunch\0AppId=1091500\0--\0/game\0";
        assert!(proc_bytes_indicate_appid_running(b"", cmd, "1091500"));
    }

    #[test]
    fn rejects_path_traversal_and_system_paths() {
        assert!(matches!(
            validate_relative_mod_path("../evil.pak"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            validate_relative_mod_path("/etc/passwd"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            validate_relative_mod_path("C:\\Windows\\foo.dll"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            validate_external_mod_url("https://evil.example.com/payload.exe"),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(validate_external_mod_url("steam://url/SteamWorkshopPage/292030").is_ok());
        assert!(validate_external_mod_url("https://www.nexusmods.com/").is_ok());
    }

    #[test]
    fn full_lifecycle_stage_deploy_backup_conflict_priority_disable_and_uninstall() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_lifecycle_{}", Uuid::new_v4()));
        let home = root.join("home");
        let mods_data = home.join(".local/share/lindeck/mods");
        let steam_lib = home.join(".local/share/Steam");
        let game_dir = steam_lib.join("steamapps/common/TestGame");
        let paks_dir = game_dir.join("b1/Content/Paks/~mods");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&mods_data).unwrap();

        // Pre-existing vanilla file that will be overwritten and must be backed up & restored!
        let vanilla_file = paks_dir.join("shared.pak");
        fs::write(&vanilla_file, b"VANILLA_ORIGINAL_CONTENT").unwrap();

        // Prepare Mod A source folder
        let src_a = root.join("src_mod_a");
        fs::create_dir_all(&src_a).unwrap();
        fs::write(src_a.join("shared.pak"), b"MOD_A_PAYLOAD").unwrap();
        fs::write(src_a.join("only_a.pak"), b"MOD_A_EXTRA").unwrap();

        // Prepare Mod B source folder (conflicts on shared.pak)
        let src_b = root.join("src_mod_b");
        fs::create_dir_all(&src_b).unwrap();
        fs::write(src_b.join("shared.pak"), b"MOD_B_PAYLOAD_LONGER").unwrap();

        let probed = vec![ProbedInstalledGame {
            appid: "2358720".into(),
            appid_num: 2358720,
            name: "Black Myth: Wukong".into(),
            cn_name: Some("黑神话：悟空".into()),
            install_path: game_dir.to_string_lossy().into_owned(),
            proton_drive_c: None,
            library_root: steam_lib.to_string_lossy().into_owned(),
            is_removable_lib: false,
            engine: "unreal".into(),
            ue_subdir: Some("b1".into()),
            default_mod_rel_dir: "b1/Content/Paks/~mods".into(),
            proton_mod_rel_dir: None,
            extra_launch_args: vec!["-fileopenlog".into()],
            workshop_supported: false,
            disk_size_bytes: 1000,
        }];

        // 1. Install Mod A (priority 100) -> backs up vanilla and deploys Mod A
        let res_a = install_mod_with_context(
            InstallModRequest {
                source_path: src_a.to_string_lossy().into_owned(),
                appid: "2358720".into(),
                mod_name: "Mod A".into(),
                mod_type: "ue_pak".into(),
                target_root: game_dir.to_string_lossy().into_owned(),
                target_rel_dir: "b1/Content/Paks/~mods".into(),
                strip_prefix: None,
                dll_overrides: vec![],
                enable_after_install: true,
                notes: String::new(),
            },
            &home,
            &mods_data,
            &probed,
            Some(false),
        )
        .unwrap();
        assert_eq!(res_a.backup_count, 1);
        assert_eq!(fs::read(&vanilla_file).unwrap(), b"MOD_A_PAYLOAD");
        assert!(paks_dir.join("only_a.pak").is_file());

        // 2. Install Mod B (priority 110) -> wins conflict on shared.pak WITHOUT clobbering vanilla backup!
        let res_b = install_mod_with_context(
            InstallModRequest {
                source_path: src_b.to_string_lossy().into_owned(),
                appid: "2358720".into(),
                mod_name: "Mod B".into(),
                mod_type: "ue_pak".into(),
                target_root: game_dir.to_string_lossy().into_owned(),
                target_rel_dir: "b1/Content/Paks/~mods".into(),
                strip_prefix: None,
                dll_overrides: vec![],
                enable_after_install: true,
                notes: String::new(),
            },
            &home,
            &mods_data,
            &probed,
            Some(false),
        )
        .unwrap();
        assert_eq!(res_b.backup_count, 0);
        assert_eq!(fs::read(&vanilla_file).unwrap(), b"MOD_B_PAYLOAD_LONGER");

        // 3. Raise Mod A priority to 200 -> Mod A now wins conflict!
        set_mod_priority_with_context(
            "2358720",
            &res_a.mod_entry.id,
            200,
            &home,
            &mods_data,
            Some(false),
        )
        .unwrap();
        assert_eq!(fs::read(&vanilla_file).unwrap(), b"MOD_A_PAYLOAD");

        // 4. Reject toggling while game is running
        assert!(set_mod_enabled_with_context(
            "2358720",
            &res_a.mod_entry.id,
            false,
            &home,
            &mods_data,
            Some(true),
        )
        .is_err());

        // 5. Disable Mod A -> Mod B takes over shared.pak, only_a.pak removed
        set_mod_enabled_with_context(
            "2358720",
            &res_a.mod_entry.id,
            false,
            &home,
            &mods_data,
            Some(false),
        )
        .unwrap();
        assert_eq!(fs::read(&vanilla_file).unwrap(), b"MOD_B_PAYLOAD_LONGER");
        assert!(!paks_dir.join("only_a.pak").exists());

        // 6. Uninstall Mod B -> NO enabled mod claims shared.pak -> vanilla backup restored!
        let un_b = uninstall_mod_with_context(
            "2358720",
            &res_b.mod_entry.id,
            &home,
            &mods_data,
            Some(false),
        )
        .unwrap();
        assert_eq!(un_b.restored_backup_count, 1);
        assert_eq!(fs::read(&vanilla_file).unwrap(), b"VANILLA_ORIGINAL_CONTENT");
        assert!(!Path::new(&res_b.mod_entry.staging_dir).exists());

        // 7. Uninstall Mod A -> staging deleted and registry clean
        uninstall_mod_with_context(
            "2358720",
            &res_a.mod_entry.id,
            &home,
            &mods_data,
            Some(false),
        )
        .unwrap();
        let final_reg = load_registry_from(&mods_data).unwrap();
        assert!(final_reg.games["2358720"].mods.is_empty());
        assert!(final_reg.games["2358720"].deployed_files.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn probes_unlisted_ue_game_and_detects_tes4_and_elden_ring() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_probe_{}", Uuid::new_v4()));
        let ue_game = root.join("CustomUEGame");
        fs::create_dir_all(ue_game.join("MyProj/Content/Paks")).unwrap();
        fs::write(ue_game.join("MyProj/Content/Paks/pakchunk0-Windows.pak"), b"UEPAK").unwrap();

        let (engine, sub, mod_rel) = probe_game_engine(&ue_game, 9999999);
        assert_eq!(engine, "unreal");
        assert_eq!(sub.as_deref(), Some("MyProj"));
        assert_eq!(mod_rel, "MyProj/Content/Paks/~mods");

        // TES4 master detection
        let mut tes4_header = b"TES4\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00MAST".to_vec();
        tes4_header.extend_from_slice(b"\x0b\x00Skyrim.esm\x00");
        assert_eq!(parse_tes4_masters(&tes4_header), vec!["Skyrim.esm"]);

        // Elden Ring EAC offline warning
        let er_games = vec![ProbedInstalledGame {
            appid: "1245620".into(),
            appid_num: 1245620,
            name: "ELDEN RING".into(),
            cn_name: Some("艾尔登法环".into()),
            install_path: "/run/media/mmcblk0p1/steamapps/common/ELDEN RING".into(),
            proton_drive_c: None,
            library_root: "/run/media/mmcblk0p1".into(),
            is_removable_lib: true,
            engine: "elden_ring".into(),
            ue_subdir: None,
            default_mod_rel_dir: "Game/ModEngine2/mod".into(),
            proton_mod_rel_dir: None,
            extra_launch_args: vec![],
            workshop_supported: false,
            disk_size_bytes: 68_000_000_000,
        }];
        let er = inspect_mod_entries_against_games(
            "/tmp/er_overhaul.zip",
            "er_overhaul.zip",
            "archive",
            &["regulation.bin".into(), "parts/wp_a_0100.partsbnd.dcx".into()],
            2048,
            &er_games,
            |_, _| None,
        );
        assert_eq!(er.detected_ecosystem, "elden_ring");
        assert_eq!(er.candidates[0].appid, "1245620");
        assert_eq!(er.candidates[0].target_rel_dir, "Game/ModEngine2/mod");
        assert!(er.warnings.iter().any(|w| w.code == "eac_offline_warning"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deduplicates_probed_games_candidates_and_workshop_links_by_appid() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_dedup_{}", Uuid::new_v4()));
        let ssd_install = root.join("ssd/steamapps/common/Witcher3");
        let sd_install = root.join("sd/steamapps/common/Witcher3");
        let ue_ssd = root.join("ssd/steamapps/common/Wukong");
        let ue_sd = root.join("sd/steamapps/common/Wukong");
        fs::create_dir_all(&ssd_install).unwrap();
        fs::create_dir_all(&sd_install).unwrap();
        fs::create_dir_all(&ue_ssd).unwrap();
        fs::create_dir_all(&ue_sd).unwrap();

        let folders = vec![
            SteamGameFolders {
                appid: 292030,
                game_name: "The Witcher 3".into(),
                library_path: root.join("sd").to_string_lossy().into_owned(),
                is_removable_lib: true,
                install_path: Some(sd_install.to_string_lossy().into_owned()),
                proton_drive_c_path: None,
                proton_saves_path: None,
                size_on_disk: 50_000,
            },
            SteamGameFolders {
                appid: 292030,
                game_name: "The Witcher 3".into(),
                library_path: root.join("ssd").to_string_lossy().into_owned(),
                is_removable_lib: false,
                install_path: Some(ssd_install.to_string_lossy().into_owned()),
                proton_drive_c_path: None,
                proton_saves_path: None,
                size_on_disk: 50_000,
            },
            SteamGameFolders {
                appid: 2358720,
                game_name: "Black Myth: Wukong".into(),
                library_path: root.join("ssd").to_string_lossy().into_owned(),
                is_removable_lib: false,
                install_path: Some(ue_ssd.to_string_lossy().into_owned()),
                proton_drive_c_path: None,
                proton_saves_path: None,
                size_on_disk: 100_000,
            },
            SteamGameFolders {
                appid: 2358720,
                game_name: "Black Myth: Wukong".into(),
                library_path: root.join("sd").to_string_lossy().into_owned(),
                is_removable_lib: true,
                install_path: Some(ue_sd.to_string_lossy().into_owned()),
                proton_drive_c_path: None,
                proton_saves_path: None,
                size_on_disk: 90_000,
            },
        ];

        // 1. build_probed_games deduplicates by appid and prefers larger/non-removable install
        let probed = build_probed_games(folders);
        assert_eq!(probed.len(), 2);
        let witcher = probed.iter().find(|g| g.appid == "292030").unwrap();
        assert!(!witcher.is_removable_lib);

        // 2. Duplicate games passed directly to inspect_mod_entries_against_games -> matched & fallback deduped
        let dup_games = vec![probed[0].clone(), probed[0].clone(), probed[1].clone(), probed[1].clone()];
        let matched = inspect_mod_entries_against_games(
            "/tmp/wukong.zip",
            "wukong.zip",
            "archive",
            &["NoFog_P.pak".into()],
            512,
            &dup_games,
            |_, _| Some(b"\x00\x01\x02\x03UEPAK".to_vec()),
        );
        assert_eq!(matched.candidates.len(), 1);
        assert_eq!(matched.candidates[0].appid, "2358720");

        let fallback = inspect_mod_entries_against_games(
            "/tmp/unknown.zip",
            "unknown.zip",
            "archive",
            &["readme.txt".into()],
            128,
            &dup_games,
            |_, _| None,
        );
        assert_eq!(fallback.candidates.len(), 2);

        // 3. workshop_games deduplicated by appid
        let workshop = build_workshop_quick_links(dup_games);
        assert_eq!(workshop.len(), 1);
        assert_eq!(workshop[0].appid, "292030");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn walk_folder_files_bounded_continues_past_overly_deep_branch() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_depth_{}", Uuid::new_v4()));
        let mut deep = root.join("a_deep_branch");
        for i in 0..36 {
            deep = deep.join(format!("d{}", i));
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("too_deep.pak"), b"DEEP").unwrap();

        let sibling = root.join("z_sibling");
        fs::create_dir_all(&sibling).unwrap();
        fs::write(sibling.join("valid.pak"), b"SIBLING").unwrap();

        let (files, total_bytes) = walk_folder_files_bounded(&root, 1000).unwrap();
        assert_eq!(files, vec!["z_sibling/valid.pak"]);
        assert_eq!(total_bytes, 7);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deploy_file_hardlink_or_copy_preserves_existing_dst_when_src_missing() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_deploy_atomic_{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let dst = root.join("target.pak");
        fs::write(&dst, b"EXISTING_TARGET_DATA").unwrap();
        let missing_src = root.join("does_not_exist.pak");

        let err = deploy_file_hardlink_or_copy(&missing_src, &dst);
        assert!(err.is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"EXISTING_TARGET_DATA");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn atomic_reconcile_persists_phase1_checkpoint_and_keeps_orig_backups_across_failures() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_atomic_{}", Uuid::new_v4()));
        let home = root.join("home");
        let mods_data = home.join(".local/share/lindeck/mods");
        let steam_lib = home.join(".local/share/Steam");
        let game_dir = steam_lib.join("steamapps/common/TestGame");
        let paks_dir = game_dir.join("Paks");
        let staging = steam_lib.join(".lindeck-mods-staging/2358720/mod_a");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&mods_data).unwrap();
        fs::create_dir_all(&staging).unwrap();

        let file1 = paks_dir.join("01_first.pak");
        let file2 = paks_dir.join("02_second.pak");
        fs::write(&file1, b"VANILLA_ONE").unwrap();
        fs::write(&file2, b"VANILLA_TWO").unwrap();

        let src1 = staging.join("01_first.pak");
        let src2 = staging.join("02_second.pak");
        fs::write(&src1, b"MOD_ONE").unwrap();
        fs::write(&src2, b"MOD_TWO").unwrap();

        let mod_entry = ManagedModEntry {
            id: "mod_a".into(),
            name: "Mod A".into(),
            enabled: false,
            priority: 100,
            mod_type: "ue_pak".into(),
            target_root: game_dir.to_string_lossy().into_owned(),
            target_rel_dir: "Paks".into(),
            staging_dir: staging.to_string_lossy().into_owned(),
            files: vec![
                StagedModFile {
                    rel_path: "01_first.pak".into(),
                    sha256: sha256_bytes_hex(b"MOD_ONE"),
                    size: 7,
                },
                StagedModFile {
                    rel_path: "02_second.pak".into(),
                    sha256: sha256_bytes_hex(b"MOD_TWO"),
                    size: 7,
                },
            ],
            dll_overrides: vec![],
            source_archive: "a.zip".into(),
            installed_at: "2026-12-12T00:00:00Z".into(),
            notes: String::new(),
        };

        let mut reg = ModRegistry::default();
        reg.games.insert(
            "2358720".into(),
            ManagedModGame {
                appid: "2358720".into(),
                name: "Test".into(),
                install_path: game_dir.to_string_lossy().into_owned(),
                proton_drive_c: None,
                library_root: steam_lib.to_string_lossy().into_owned(),
                engine: "unreal".into(),
                mods: vec![mod_entry],
                deployed_files: BTreeMap::new(),
            },
        );
        save_registry_atomic(&mods_data, &mut reg).unwrap();

        // Simulate failure mid-Phase-2 AFTER Phase-1 backups & checkpoint, and AFTER file1 was overwritten
        let pre_mods = reg.games["2358720"].mods.clone();
        reg.games.get_mut("2358720").unwrap().mods[0].enabled = true;
        let mut deploy_calls = 0usize;
        let res = reconcile_game_mods_atomic_with_hook(
            &mut reg,
            "2358720",
            pre_mods.clone(),
            &home,
            &mods_data,
            &mut |point, _path| {
                if point == ReconcileHookPoint::BeforePhase2Deploy {
                    deploy_calls += 1;
                    if deploy_calls == 2 {
                        return Err(CoreError::InvalidInput("simulated mid-deploy failure".into()));
                    }
                }
                Ok(())
            },
        );
        assert!(res.is_err());

        // Phase-1 checkpoint on disk MUST still have `enabled = false` AND both `.orig` backup refs!
        let disk_reg = load_registry_from(&mods_data).unwrap();
        let disk_game = &disk_reg.games["2358720"];
        assert!(!disk_game.mods[0].enabled);
        assert_eq!(disk_game.deployed_files.len(), 2);
        assert!(disk_game
            .deployed_files
            .values()
            .all(|r| r.backup_rel_path.is_some()));

        let backup_dir = resolve_backup_root(&disk_game.library_root, &mods_data, "2358720");
        let orig_count = fs::read_dir(&backup_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".orig"))
            .count();
        assert_eq!(orig_count, 2);

        // Recovery: re-reconciling against pre_mutation_mods (`enabled = false`) restores VANILLA_ONE!
        let mut recovery_reg = load_registry_from(&mods_data).unwrap();
        let rec_pre = recovery_reg.games["2358720"].mods.clone();
        // Simulate Phase-3 save failure AFTER restoring `.orig` -> `.orig` MUST NOT be unlinked!
        let fail_save = reconcile_game_mods_atomic_with_hook(
            &mut recovery_reg,
            "2358720",
            rec_pre.clone(),
            &home,
            &mods_data,
            &mut |point, _| {
                if point == ReconcileHookPoint::BeforePhase3Save {
                    return Err(CoreError::InvalidInput("simulated save failure".into()));
                }
                Ok(())
            },
        );
        assert!(fail_save.is_err());
        assert_eq!(fs::read(&file1).unwrap(), b"VANILLA_ONE");
        assert_eq!(fs::read(&file2).unwrap(), b"VANILLA_TWO");
        let orig_still_present = fs::read_dir(&backup_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".orig"))
            .count();
        assert_eq!(orig_still_present, 2);

        // Final clean reconcile -> unlinks `.orig` only after save_registry_atomic succeeds
        let mut final_reg = load_registry_from(&mods_data).unwrap();
        let final_pre = final_reg.games["2358720"].mods.clone();
        reconcile_game_mods_atomic(&mut final_reg, "2358720", final_pre, &home, &mods_data).unwrap();
        assert_eq!(fs::read(&file1).unwrap(), b"VANILLA_ONE");
        let orig_after = fs::read_dir(&backup_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".orig"))
            .count();
        assert_eq!(orig_after, 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn atomic_reconcile_brand_new_files_fail_mid_deploy_never_creates_fake_orig_on_retry() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_p1_11_new_{}", Uuid::new_v4()));
        let home = root.join("home");
        let mods_data = home.join(".local/share/lindeck/mods");
        let steam_lib = home.join(".local/share/Steam");
        let game_dir = steam_lib.join("steamapps/common/TestGame");
        let paks_dir = game_dir.join("Paks");
        let staging = steam_lib.join(".lindeck-mods-staging/2358720/mod_d");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&mods_data).unwrap();
        fs::create_dir_all(&staging).unwrap();

        // Neither new_a.pak nor new_b.pak exists on disk initially
        let new_a_dst = paks_dir.join("new_a.pak");
        let new_b_dst = paks_dir.join("new_b.pak");
        let existing_dst = paks_dir.join("existing_vanilla.pak");
        fs::write(&existing_dst, b"VANILLA_EXISTING").unwrap();

        fs::write(staging.join("new_a.pak"), b"NEW_A").unwrap();
        fs::write(staging.join("new_b.pak"), b"NEW_B").unwrap();
        fs::write(staging.join("existing_vanilla.pak"), b"MOD_EXISTING").unwrap();

        let mod_d = ManagedModEntry {
            id: "mod_d".into(),
            name: "Mod D".into(),
            enabled: false,
            priority: 100,
            mod_type: "ue_pak".into(),
            target_root: game_dir.to_string_lossy().into_owned(),
            target_rel_dir: "Paks".into(),
            staging_dir: staging.to_string_lossy().into_owned(),
            files: vec![
                StagedModFile {
                    rel_path: "existing_vanilla.pak".into(),
                    sha256: sha256_bytes_hex(b"MOD_EXISTING"),
                    size: 12,
                },
                StagedModFile {
                    rel_path: "new_a.pak".into(),
                    sha256: sha256_bytes_hex(b"NEW_A"),
                    size: 5,
                },
                StagedModFile {
                    rel_path: "new_b.pak".into(),
                    sha256: sha256_bytes_hex(b"NEW_B"),
                    size: 5,
                },
            ],
            dll_overrides: vec![],
            source_archive: "d.zip".into(),
            installed_at: "2026-12-12T00:00:00Z".into(),
            notes: String::new(),
        };

        let mut reg = ModRegistry::default();
        reg.games.insert(
            "2358720".into(),
            ManagedModGame {
                appid: "2358720".into(),
                name: "Test".into(),
                install_path: game_dir.to_string_lossy().into_owned(),
                proton_drive_c: None,
                library_root: steam_lib.to_string_lossy().into_owned(),
                engine: "unreal".into(),
                mods: vec![mod_d],
                deployed_files: BTreeMap::new(),
            },
        );
        save_registry_atomic(&mods_data, &mut reg).unwrap();

        // 1. Enable Mod D, allow existing_vanilla.pak and new_a.pak to deploy, then fail on new_b.pak
        let pre_mods = reg.games["2358720"].mods.clone();
        reg.games.get_mut("2358720").unwrap().mods[0].enabled = true;
        let fail_res = reconcile_game_mods_atomic_with_hook(
            &mut reg,
            "2358720",
            pre_mods,
            &home,
            &mods_data,
            &mut |point, path| {
                if point == ReconcileHookPoint::BeforePhase2Deploy {
                    if let Some(p) = path {
                        if p.file_name().and_then(|n| n.to_str()) == Some("new_b.pak") {
                            return Err(CoreError::InvalidInput("simulated ENOSPC on new_b.pak".into()));
                        }
                    }
                }
                Ok(())
            },
        );
        assert!(fail_res.is_err());
        assert_eq!(fs::read(&new_a_dst).unwrap(), b"NEW_A");
        assert!(!new_b_dst.exists());

        // Phase-1 checkpoint MUST have persisted enabled=false AND all 3 deployed_files entries:
        // existing_vanilla.pak with Some(.orig), new_a.pak & new_b.pak with None
        let disk_reg = load_registry_from(&mods_data).unwrap();
        let disk_game = &disk_reg.games["2358720"];
        assert!(!disk_game.mods[0].enabled);
        assert_eq!(disk_game.deployed_files.len(), 3);
        let new_a_rec = disk_game
            .deployed_files
            .iter()
            .find(|(k, _)| k.ends_with("new_a.pak"))
            .map(|(_, v)| v)
            .unwrap();
        assert_eq!(new_a_rec.backup_rel_path, None);
        let new_b_rec = disk_game
            .deployed_files
            .iter()
            .find(|(k, _)| k.ends_with("new_b.pak"))
            .map(|(_, v)| v)
            .unwrap();
        assert_eq!(new_b_rec.backup_rel_path, None);
        let existing_rec = disk_game
            .deployed_files
            .iter()
            .find(|(k, _)| k.ends_with("existing_vanilla.pak"))
            .map(|(_, v)| v)
            .unwrap();
        assert!(existing_rec.backup_rel_path.is_some());

        let backup_dir = resolve_backup_root(&disk_game.library_root, &mods_data, "2358720");
        let orig_count = fs::read_dir(&backup_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".orig"))
            .count();
        assert_eq!(orig_count, 1);

        // 2. Retry enabling Mod D -> MUST NOT back up partially deployed new_a.pak as `.orig`,
        // and MUST preserve existing_vanilla.pak's `.orig` backup!
        let mut retry_reg = load_registry_from(&mods_data).unwrap();
        let retry_pre = retry_reg.games["2358720"].mods.clone();
        retry_reg.games.get_mut("2358720").unwrap().mods[0].enabled = true;
        reconcile_game_mods_atomic(&mut retry_reg, "2358720", retry_pre, &home, &mods_data).unwrap();

        assert_eq!(fs::read(&new_a_dst).unwrap(), b"NEW_A");
        assert_eq!(fs::read(&new_b_dst).unwrap(), b"NEW_B");
        assert_eq!(fs::read(&existing_dst).unwrap(), b"MOD_EXISTING");
        let orig_count_after_retry = fs::read_dir(&backup_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".orig"))
            .count();
        assert_eq!(orig_count_after_retry, 1);

        // 3. Disable Mod D -> new_a.pak and new_b.pak MUST be deleted (not restored from fake `.orig`),
        // while existing_vanilla.pak MUST be restored to VANILLA_EXISTING!
        let mut disable_reg = load_registry_from(&mods_data).unwrap();
        let disable_pre = disable_reg.games["2358720"].mods.clone();
        disable_reg.games.get_mut("2358720").unwrap().mods[0].enabled = false;
        reconcile_game_mods_atomic(&mut disable_reg, "2358720", disable_pre, &home, &mods_data).unwrap();

        assert!(!new_a_dst.exists());
        assert!(!new_b_dst.exists());
        assert_eq!(fs::read(&existing_dst).unwrap(), b"VANILLA_EXISTING");
        assert!(disable_reg.games["2358720"].deployed_files.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reconcile_deduplicates_case_conflicts_and_verifies_sha256_on_copy_fast_path() {
        let root = std::env::temp_dir().join(format!("lindeck_mods_p1_12_{}", Uuid::new_v4()));
        let home = root.join("home");
        let mods_data = home.join(".local/share/lindeck/mods");
        let steam_lib = home.join(".local/share/Steam");
        let game_dir = steam_lib.join("steamapps/common/TestGame");
        let paks_dir = game_dir.join("Data");
        let staging_a = steam_lib.join(".lindeck-mods-staging/2358720/mod_a");
        let staging_b = steam_lib.join(".lindeck-mods-staging/2358720/mod_b");
        fs::create_dir_all(&paks_dir).unwrap();
        fs::create_dir_all(&mods_data).unwrap();
        fs::create_dir_all(staging_a.join("Sub")).unwrap();
        fs::create_dir_all(staging_b.join("sub")).unwrap();

        fs::write(staging_a.join("Sub/Foo.pak"), b"AAAA").unwrap();
        fs::write(staging_b.join("sub/foo.pak"), b"BBBB").unwrap();

        let mod_a = ManagedModEntry {
            id: "mod_a".into(),
            name: "Mod A".into(),
            enabled: true,
            priority: 10,
            mod_type: "generic".into(),
            target_root: game_dir.to_string_lossy().into_owned(),
            target_rel_dir: "Data".into(),
            staging_dir: staging_a.to_string_lossy().into_owned(),
            files: vec![StagedModFile {
                rel_path: "Sub/Foo.pak".into(),
                sha256: sha256_bytes_hex(b"AAAA"),
                size: 4,
            }],
            dll_overrides: vec![],
            source_archive: "a.zip".into(),
            installed_at: "2026-12-12T00:00:00Z".into(),
            notes: String::new(),
        };
        let mod_b = ManagedModEntry {
            id: "mod_b".into(),
            name: "Mod B".into(),
            enabled: true,
            priority: 20,
            mod_type: "generic".into(),
            target_root: game_dir.to_string_lossy().into_owned(),
            target_rel_dir: "data".into(),
            staging_dir: staging_b.to_string_lossy().into_owned(),
            files: vec![StagedModFile {
                rel_path: "sub/foo.pak".into(),
                sha256: sha256_bytes_hex(b"BBBB"),
                size: 4,
            }],
            dll_overrides: vec![],
            source_archive: "b.zip".into(),
            installed_at: "2026-12-12T00:01:00Z".into(),
            notes: String::new(),
        };

        let mut reg = ModRegistry::default();
        reg.games.insert(
            "2358720".into(),
            ManagedModGame {
                appid: "2358720".into(),
                name: "Test".into(),
                install_path: game_dir.to_string_lossy().into_owned(),
                proton_drive_c: None,
                library_root: steam_lib.to_string_lossy().into_owned(),
                engine: "generic".into(),
                mods: vec![mod_a, mod_b],
                deployed_files: BTreeMap::new(),
            },
        );

        let conflicts = compute_mod_conflicts(&reg.games["2358720"]);
        assert_eq!(conflicts["mod_a"].0, 1);
        assert_eq!(conflicts["mod_b"].0, 1);

        let pre = reg.games["2358720"].mods.clone();
        reconcile_game_mods_atomic(&mut reg, "2358720", pre, &home, &mods_data).unwrap();
        assert_eq!(reg.games["2358720"].deployed_files.len(), 1);
        let (deployed_key, rec) = reg.games["2358720"].deployed_files.iter().next().unwrap();
        assert_eq!(rec.owner_mod_id, "mod_b");
        assert_eq!(fs::read(deployed_key).unwrap(), b"BBBB");

        // Break hardlink and tamper deployed copy with same-length content ("XXXX" == 4 bytes)
        // and mark method="copy" -> fast-path MUST NOT skip based on meta.len() alone; SHA-256 mismatch forces redeploy!
        let deployed_key_owned = deployed_key.clone();
        reg.games
            .get_mut("2358720")
            .unwrap()
            .deployed_files
            .get_mut(&deployed_key_owned)
            .unwrap()
            .method = "copy".into();
        fs::remove_file(&deployed_key_owned).unwrap();
        fs::write(&deployed_key_owned, b"XXXX").unwrap();
        assert_eq!(fs::read(staging_b.join("sub/foo.pak")).unwrap(), b"BBBB");

        let pre2 = reg.games["2358720"].mods.clone();
        reconcile_game_mods_atomic(&mut reg, "2358720", pre2, &home, &mods_data).unwrap();
        assert_eq!(fs::read(&deployed_key_owned).unwrap(), b"BBBB");

        // Leaf symlink rejection check (Unix / Windows with symlink privileges)
        #[cfg(unix)]
        {
            let _ = fs::remove_file(&deployed_key_owned);
            std::os::unix::fs::symlink(staging_a.join("Sub/Foo.pak"), &deployed_key_owned).unwrap();
            let pre3 = reg.games["2358720"].mods.clone();
            let sym_err = reconcile_game_mods_atomic(&mut reg, "2358720", pre3, &home, &mods_data);
            assert!(matches!(sym_err, Err(CoreError::SecurityViolation(_))));
        }

        let _ = fs::remove_dir_all(&root);
    }
}
