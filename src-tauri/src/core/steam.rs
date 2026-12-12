use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Safety threshold: refuse automatic deletion/reset of any `compatdata/<appid>` prefix >= 10 GiB.
pub const PROTECTED_COMPATDATA_MAX_AUTO_RESET_BYTES: u64 = 10 * 1024 * 1024 * 1024;
const PROTECTED_COMPATDATA_WALK_MAX_DEPTH: usize = 32;
const PROTECTED_PAK_MIN_BYTES: u64 = 100 * 1024 * 1024;

/// Known Steam runtime / Proton AppIDs that must NEVER be flagged as orphaned or deleted.
const PROTECTED_STEAM_APPIDS: &[u64] = &[
    0,
    228980,  // Steamworks Common Redistributables
    858280,  // Proton 3.7
    961940,  // Proton 3.16
    1054830, // Proton 4.2
    1070560, // Steam Linux Runtime 1.0 (scout)
    1113280, // Proton 4.11
    1161040, // Proton BattlEye Runtime
    1245040, // Proton 5.0
    1391110, // Steam Linux Runtime 2.0 (soldier)
    1420170, // Proton 5.13
    1493710, // Proton Experimental
    1580130, // Proton 6.3
    1628350, // Steam Linux Runtime 3.0 (sniper)
    1826330, // Proton EasyAntiCheat Runtime
    1887720, // Proton 7.0
    2180100, // Proton Hotfix
    2348590, // Proton 8.0
    2805730, // Proton 9.0
    3658110, // Proton 10.0
    4628710, // Proton 11.0
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamAppManifest {
    pub appid: u64,
    pub name: String,
    pub install_dir: String,
    pub size_on_disk: u64,
    pub library_path: String,
}

impl Default for SteamAppManifest {
    fn default() -> Self {
        Self {
            appid: 0,
            name: String::new(),
            install_dir: String::new(),
            size_on_disk: 0,
            library_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamLibraryInfo {
    pub path: String,
    pub is_removable: bool,
    pub installed_games: usize,
    pub shadercache_bytes: u64,
    pub compatdata_bytes: u64,
}

impl Default for SteamLibraryInfo {
    fn default() -> Self {
        Self {
            path: String::new(),
            is_removable: false,
            installed_games: 0,
            shadercache_bytes: 0,
            compatdata_bytes: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamCleanupEntry {
    pub appid: u64,
    pub game_name: String,
    pub library_path: String,
    pub is_removable_lib: bool,
    pub installed: bool,
    pub protected_runtime: bool,
    pub is_orphaned_compatdata: bool,
    pub shadercache_bytes: u64,
    pub shadercache_path: Option<String>,
    pub compatdata_bytes: u64,
    pub compatdata_path: Option<String>,
    pub total_bytes: u64,
}

impl Default for SteamCleanupEntry {
    fn default() -> Self {
        Self {
            appid: 0,
            game_name: String::new(),
            library_path: String::new(),
            is_removable_lib: false,
            installed: false,
            protected_runtime: false,
            is_orphaned_compatdata: false,
            shadercache_bytes: 0,
            shadercache_path: None,
            compatdata_bytes: 0,
            compatdata_path: None,
            total_bytes: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemCacheItem {
    pub id: String,
    pub label: String,
    pub category: String, // "user_cache" | "flatpak_cache"
    pub path: String,
    pub size_bytes: u64,
    pub description: String,
}

impl Default for SystemCacheItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            category: "user_cache".into(),
            path: String::new(),
            size_bytes: 0,
            description: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstalledGameSize {
    pub appid: u64,
    pub game_name: String,
    pub library_path: String,
    pub is_removable_lib: bool,
    pub install_dir_path: Option<String>,
    pub game_bytes: u64,
    pub shadercache_bytes: u64,
    pub compatdata_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StorageSteamScan {
    pub libraries: Vec<SteamLibraryInfo>,
    pub entries: Vec<SteamCleanupEntry>,
    pub cache_items: Vec<SystemCacheItem>,
    pub installed_games: Vec<InstalledGameSize>,
    pub total_games_bytes: u64,
    pub total_shadercache_bytes: u64,
    pub total_compatdata_bytes: u64,
    pub orphaned_compatdata_bytes: u64,
    pub orphaned_compatdata_count: usize,
    pub total_user_cache_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CleanupResult {
    pub target_path: String,
    pub freed_bytes: u64,
    pub kind: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BatchCleanupResult {
    pub cleaned_count: usize,
    pub failed_count: usize,
    pub total_freed_bytes: u64,
    pub cleaned_labels: Vec<String>,
    pub errors: Vec<String>,
}

pub fn is_protected_steam_appid(appid: u64, name: Option<&str>) -> bool {
    if PROTECTED_STEAM_APPIDS.contains(&appid) {
        return true;
    }
    if let Some(n) = name {
        let lower = n.to_lowercase();
        if lower.starts_with("proton ")
            || lower == "proton"
            || lower.starts_with("steam linux runtime")
            || lower.contains("steamworks common redistributables")
        {
            return true;
        }
    }
    false
}

/// Tokenize Valve KeyValues (VDF/ACF) into quoted strings and `{` / `}` braces.
fn tokenize_vdf(content: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            continue;
        }
        // Skip // line comments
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
        // Unquoted bareword token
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

/// Parse Steam `libraryfolders.vdf` (both modern nested `"path"` and legacy `"1" "/path"` formats).
pub fn parse_libraryfolders_vdf(content: &str) -> Vec<String> {
    let tokens = tokenize_vdf(content);
    let mut paths = Vec::new();
    let mut seen = HashSet::new();

    let mut i = 0;
    let mut depth = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "{" {
            depth += 1;
            i += 1;
            continue;
        }
        if tok == "}" {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }

        // Modern format: inside library entry block (depth >= 2): "path" "/run/media/mmcblk0p1"
        if tok.eq_ignore_ascii_case("path") && i + 1 < tokens.len() {
            let next = &tokens[i + 1];
            if next != "{" && next != "}" && !next.trim().is_empty() {
                let normalized = next.replace("\\\\", "/");
                if seen.insert(normalized.clone()) {
                    paths.push(normalized);
                }
                i += 2;
                continue;
            }
        }

        // Legacy format: inside top-level libraryfolders block (depth == 1): "1" "/run/media/..."
        if depth == 1
            && tok.chars().all(|c| c.is_ascii_digit())
            && !tok.is_empty()
            && i + 1 < tokens.len()
        {
            let next = &tokens[i + 1];
            if next != "{" && next != "}" && (next.starts_with('/') || next.contains(":\\")) {
                let normalized = next.replace("\\\\", "/");
                if seen.insert(normalized.clone()) {
                    paths.push(normalized);
                }
                i += 2;
                continue;
            }
        }

        i += 1;
    }

    paths
}

/// Parse a Steam `appmanifest_<appid>.acf` file.
pub fn parse_appmanifest_acf(content: &str, library_path: &str) -> Option<SteamAppManifest> {
    let tokens = tokenize_vdf(content);
    let mut appid: Option<u64> = None;
    let mut name = String::new();
    let mut install_dir = String::new();
    let mut size_on_disk: u64 = 0;

    let mut i = 0;
    let mut depth = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "{" {
            depth += 1;
            i += 1;
            continue;
        }
        if tok == "}" {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }

        // Top-level AppState keys live at depth == 1
        if depth == 1 && i + 1 < tokens.len() && tokens[i + 1] != "{" && tokens[i + 1] != "}" {
            let val = &tokens[i + 1];
            match tok.to_lowercase().as_str() {
                "appid" => appid = val.parse::<u64>().ok(),
                "name" => name = val.clone(),
                "installdir" => install_dir = val.clone(),
                "sizeondisk" => size_on_disk = val.parse::<u64>().unwrap_or(0),
                _ => {}
            }
            i += 2;
            continue;
        }

        i += 1;
    }

    let id = appid?;
    if name.trim().is_empty() {
        name = if !install_dir.is_empty() {
            install_dir.clone()
        } else {
            format!("AppID {}", id)
        };
    }

    Some(SteamAppManifest {
        appid: id,
        name,
        install_dir,
        size_on_disk,
        library_path: library_path.to_string(),
    })
}

/// Parse all `"apps" { "<appid>" "<bytes>" }` AppIDs across ALL library blocks in `libraryfolders.vdf`
/// (including currently unmounted `/run/media/...` microSD libraries).
pub fn parse_libraryfolders_apps_vdf(content: &str) -> HashSet<u64> {
    let tokens = tokenize_vdf(content);
    let mut apps = HashSet::new();
    let mut block_stack: Vec<String> = Vec::new();
    let mut pending_key: Option<String> = None;

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "{" {
            block_stack.push(pending_key.take().unwrap_or_default());
            i += 1;
            continue;
        }
        if tok == "}" {
            pending_key = None;
            block_stack.pop();
            i += 1;
            continue;
        }

        let in_apps_block = block_stack.len() >= 2
            && block_stack
                .last()
                .is_some_and(|k| k.eq_ignore_ascii_case("apps"));

        if i + 1 < tokens.len() {
            let next = &tokens[i + 1];
            if next == "{" {
                pending_key = Some(tok.clone());
                i += 1;
                continue;
            }
            if next != "}" {
                if in_apps_block && !tok.is_empty() && tok.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(appid) = tok.parse::<u64>() {
                        apps.insert(appid);
                    }
                }
                pending_key = None;
                i += 2;
                continue;
            }
        }

        pending_key = None;
        i += 1;
    }

    apps
}

fn is_protected_game_exe_name(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "yuanshen.exe"
            | "genshinimpact.exe"
            | "starrail.exe"
            | "honkaistarrail.exe"
            | "zenlesszonezero.exe"
            | "bh3.exe"
            | "wuthering waves.exe"
            | "client-win64-shipping.exe"
            | "naraka.exe"
            | "endfield.exe"
    ) || lower_name.ends_with("-win64-shipping.exe")
}

/// Inspect whether a `compatdata/<appid>` directory contains protected installed game binaries/data
/// (including inside `drive_c/users`, without a depth-5 cap, recognizing broader game signatures and
/// large `.pck`/`.pak` archives) OR exceeds the 10 GiB large-size safety threshold.
pub fn compatdata_contains_protected_game_data(compat_dir: &Path) -> bool {
    compatdata_contains_protected_game_data_with_max_bytes(
        compat_dir,
        PROTECTED_COMPATDATA_MAX_AUTO_RESET_BYTES,
    )
}

pub(crate) fn compatdata_contains_protected_game_data_with_max_bytes(
    compat_dir: &Path,
    max_auto_reset_bytes: u64,
) -> bool {
    let Ok(root_meta) = std::fs::symlink_metadata(compat_dir) else {
        return false;
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return false;
    }

    let mut stack = vec![(compat_dir.to_path_buf(), 0usize)];
    let mut total_bytes: u64 = 0;
    let mut saw_launcher_exe = false;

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
                let len = meta.len();
                total_bytes = total_bytes.saturating_add(len);
                if total_bytes >= max_auto_reset_bytes {
                    return true;
                }

                let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if is_protected_game_exe_name(&lower) {
                    return true;
                }
                if (lower.ends_with(".pck") || lower.ends_with(".pak"))
                    && len >= PROTECTED_PAK_MIN_BYTES
                {
                    return true;
                }
                if lower == "launcher.exe" {
                    saw_launcher_exe = true;
                }
                if saw_launcher_exe && total_bytes >= PROTECTED_PAK_MIN_BYTES {
                    return true;
                }
            } else if meta.is_dir() && depth < PROTECTED_COMPATDATA_WALK_MAX_DEPTH {
                stack.push((p, depth + 1));
            }
        }
    }

    false
}

/// Recursively compute directory size while NEVER following symlinks (prevents cycles & cross-mount escapes).
pub fn dir_size_no_symlinks(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }

    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_file() {
                total = total.saturating_add(m.len());
            } else if m.is_dir() {
                stack.push(p);
            }
        }
    }
    total
}

/// Discover Steam library roots from default user locations and `libraryfolders.vdf`, deduplicated by canonical path.
pub fn discover_steam_libraries(home_dir: &Path) -> Vec<PathBuf> {
    let candidates = [
        home_dir.join(".local/share/Steam"),
        home_dir.join(".steam/steam"),
        home_dir.join(".steam/root"),
        home_dir.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];

    let mut discovered = Vec::new();
    let mut seen_canon = HashSet::new();

    let mut add_if_valid = |p: PathBuf| {
        if p.join("steamapps").is_dir() {
            if let Ok(canon) = std::fs::canonicalize(&p) {
                if seen_canon.insert(canon.clone()) {
                    discovered.push(canon);
                }
            }
        }
    };

    for cand in &candidates {
        add_if_valid(cand.clone());
        let vdf_path = cand.join("steamapps/libraryfolders.vdf");
        if let Ok(content) = std::fs::read_to_string(&vdf_path) {
            for lib_str in parse_libraryfolders_vdf(&content) {
                add_if_valid(PathBuf::from(lib_str));
            }
        }
    }

    discovered
}

fn is_removable_library_path(lib_str: &str) -> bool {
    lib_str.starts_with("/run/media/") || lib_str.starts_with("/media/")
}

fn resolve_game_install_dir(library_path: &str, install_dir: &str) -> Option<String> {
    let trimmed = install_dir.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
    {
        return None;
    }
    let candidate = Path::new(library_path)
        .join("steamapps")
        .join("common")
        .join(trimmed);
    candidate
        .exists()
        .then(|| candidate.to_string_lossy().into_owned())
}

fn resolve_cache_root(home_dir: &Path) -> PathBuf {
    std::env::var("XDG_CACHE_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir.join(".cache"))
}

fn collect_active_steam_app_sources(
    libraries: &[PathBuf],
    home_dir: Option<&Path>,
) -> (HashSet<u64>, HashMap<u64, String>) {
    let mut candidate_roots: Vec<PathBuf> = libraries.to_vec();
    if let Some(home) = home_dir {
        candidate_roots.push(home.join(".local/share/Steam"));
        candidate_roots.push(home.join(".steam/steam"));
        candidate_roots.push(home.join(".steam/root"));
        candidate_roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
    }

    let mut seen_roots: HashSet<PathBuf> = HashSet::new();
    let mut libraryfolders_apps: HashSet<u64> = HashSet::new();
    let mut shortcut_apps: HashMap<u64, String> = HashMap::new();

    for root in candidate_roots {
        let canon = std::fs::canonicalize(&root).unwrap_or(root);
        if !seen_roots.insert(canon.clone()) {
            continue;
        }

        for vdf_rel in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            let vdf_path = canon.join(vdf_rel);
            if let Ok(content) = std::fs::read_to_string(&vdf_path) {
                libraryfolders_apps.extend(parse_libraryfolders_apps_vdf(&content));
            }
        }

        let userdata_dir = canon.join("userdata");
        if let Ok(entries) = std::fs::read_dir(&userdata_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if let Ok(meta) = std::fs::symlink_metadata(&p) {
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        continue;
                    }
                } else {
                    continue;
                }
                let sc_path = p.join("config/shortcuts.vdf");
                if let Ok(shortcuts) = crate::core::steam_vdf::read_shortcuts_file(&sc_path) {
                    for sc in shortcuts {
                        let appid = sc.appid_u32 as u64;
                        let name = sc.app_name.trim().to_string();
                        shortcut_apps
                            .entry(appid)
                            .and_modify(|existing| {
                                if existing.trim().is_empty() && !name.is_empty() {
                                    *existing = name.clone();
                                }
                            })
                            .or_insert(name);
                    }
                }
            }
        }
    }

    (libraryfolders_apps, shortcut_apps)
}

/// Scan Steam libraries for installed games, `shadercache`, and `compatdata` (including orphaned Proton prefixes).
pub fn scan_steam_libraries_from_roots(libraries: &[PathBuf]) -> StorageSteamScan {
    scan_steam_libraries_with_context(libraries, None)
}

/// Scan Steam libraries while merging `libraryfolders.vdf` `"apps"` records and `userdata/*/config/shortcuts.vdf`
/// non-Steam game AppIDs so active non-Steam prefixes and unmounted microSD games are never marked orphaned.
pub fn scan_steam_libraries_with_context(
    libraries: &[PathBuf],
    home_dir: Option<&Path>,
) -> StorageSteamScan {
    let mut installed_map: HashMap<u64, SteamAppManifest> = HashMap::new();
    let mut lib_infos = Vec::new();
    let (libraryfolders_apps, shortcut_apps) =
        collect_active_steam_app_sources(libraries, home_dir);

    // First pass: collect all installed app manifests across ALL libraries (including microSD).
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let mut count_in_lib = 0usize;
        if let Ok(entries) = std::fs::read_dir(&steamapps) {
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().into_owned();
                if fname.starts_with("appmanifest_") && fname.ends_with(".acf") {
                    if let Ok(content) = std::fs::read_to_string(entry.path()) {
                        if let Some(manifest) =
                            parse_appmanifest_acf(&content, &lib.to_string_lossy())
                        {
                            installed_map.insert(manifest.appid, manifest);
                            count_in_lib += 1;
                        }
                    }
                }
            }
        }

        let lib_str = lib.to_string_lossy().into_owned();
        let is_removable = is_removable_library_path(&lib_str);
        lib_infos.push(SteamLibraryInfo {
            path: lib_str,
            is_removable,
            installed_games: count_in_lib,
            shadercache_bytes: 0,
            compatdata_bytes: 0,
        });
    }

    // Second pass: scan shadercache & compatdata per library and key by (library_idx, appid).
    let mut per_lib_app: BTreeMap<(usize, u64), SteamCleanupEntry> = BTreeMap::new();

    for (idx, lib) in libraries.iter().enumerate() {
        let lib_str = lib.to_string_lossy().into_owned();
        let is_removable_lib = is_removable_library_path(&lib_str);

        for (sub_kind, dir_name) in [("shader", "shadercache"), ("compat", "compatdata")] {
            let parent = lib.join("steamapps").join(dir_name);
            let Ok(entries) = std::fs::read_dir(&parent) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().into_owned();
                let Ok(appid) = fname.parse::<u64>() else {
                    continue;
                };
                let bytes = dir_size_no_symlinks(&p);
                let manifest = installed_map.get(&appid);
                let shortcut_name = shortcut_apps.get(&appid);
                let in_libraryfolders = libraryfolders_apps.contains(&appid);
                let installed =
                    manifest.is_some() || shortcut_name.is_some() || in_libraryfolders;
                let protected_runtime =
                    is_protected_steam_appid(appid, manifest.map(|m| m.name.as_str()));
                let game_name = if let Some(m) = manifest {
                    m.name.clone()
                } else if let Some(sc_name) = shortcut_name {
                    if sc_name.trim().is_empty() {
                        format!("非 Steam 快捷方式 (AppID {})", appid)
                    } else {
                        format!("{} (非 Steam 游戏)", sc_name.trim())
                    }
                } else if in_libraryfolders {
                    format!("未挂载外置盘游戏 (AppID {})", appid)
                } else if protected_runtime {
                    format!("Steam 运行时组件 (AppID {})", appid)
                } else {
                    format!("已卸载游戏 (AppID {})", appid)
                };

                let item = per_lib_app.entry((idx, appid)).or_insert_with(|| SteamCleanupEntry {
                    appid,
                    game_name,
                    library_path: lib_str.clone(),
                    is_removable_lib,
                    installed,
                    protected_runtime,
                    is_orphaned_compatdata: false,
                    shadercache_bytes: 0,
                    shadercache_path: None,
                    compatdata_bytes: 0,
                    compatdata_path: None,
                    total_bytes: 0,
                });

                if sub_kind == "shader" {
                    item.shadercache_bytes = bytes;
                    item.shadercache_path = Some(p.to_string_lossy().into_owned());
                    lib_infos[idx].shadercache_bytes =
                        lib_infos[idx].shadercache_bytes.saturating_add(bytes);
                } else {
                    item.compatdata_bytes = bytes;
                    item.compatdata_path = Some(p.to_string_lossy().into_owned());
                    lib_infos[idx].compatdata_bytes =
                        lib_infos[idx].compatdata_bytes.saturating_add(bytes);
                }
            }
        }
    }

    let mut entries: Vec<SteamCleanupEntry> = per_lib_app
        .into_values()
        .map(|mut e| {
            e.total_bytes = e.shadercache_bytes.saturating_add(e.compatdata_bytes);
            e.is_orphaned_compatdata =
                !e.installed && !e.protected_runtime && e.compatdata_path.is_some();
            e
        })
        .collect();

    // Sort orphaned prefixes first (by size desc), then remaining entries by total size desc.
    entries.sort_by(|a, b| {
        b.is_orphaned_compatdata
            .cmp(&a.is_orphaned_compatdata)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
    });

    // Aggregate shadercache & compatdata per appid across all discovered libraries
    // (handles Steam Deck setups where a game lives on microSD while shader/compat live on SSD).
    let mut shader_by_appid: HashMap<u64, u64> = HashMap::new();
    let mut compat_by_appid: HashMap<u64, u64> = HashMap::new();
    for entry in &entries {
        let shader_acc = shader_by_appid.entry(entry.appid).or_insert(0);
        *shader_acc = shader_acc.saturating_add(entry.shadercache_bytes);
        let compat_acc = compat_by_appid.entry(entry.appid).or_insert(0);
        *compat_acc = compat_acc.saturating_add(entry.compatdata_bytes);
    }

    let mut installed_games: Vec<InstalledGameSize> = installed_map
        .values()
        .filter(|m| !is_protected_steam_appid(m.appid, Some(&m.name)))
        .map(|m| {
            let game_bytes = m.size_on_disk;
            let shadercache_bytes = shader_by_appid.get(&m.appid).copied().unwrap_or(0);
            let compatdata_bytes = compat_by_appid.get(&m.appid).copied().unwrap_or(0);
            let total_bytes = game_bytes
                .saturating_add(shadercache_bytes)
                .saturating_add(compatdata_bytes);
            InstalledGameSize {
                appid: m.appid,
                game_name: m.name.clone(),
                library_path: m.library_path.clone(),
                is_removable_lib: is_removable_library_path(&m.library_path),
                install_dir_path: resolve_game_install_dir(&m.library_path, &m.install_dir),
                game_bytes,
                shadercache_bytes,
                compatdata_bytes,
                total_bytes,
            }
        })
        .collect();

    installed_games.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.game_bytes.cmp(&a.game_bytes))
            .then_with(|| a.appid.cmp(&b.appid))
    });

    let total_games_bytes: u64 = installed_games
        .iter()
        .fold(0u64, |acc, g| acc.saturating_add(g.game_bytes));

    let total_shadercache_bytes = entries.iter().map(|e| e.shadercache_bytes).sum();
    let total_compatdata_bytes = entries.iter().map(|e| e.compatdata_bytes).sum();
    let orphaned_compatdata_bytes = entries
        .iter()
        .filter(|e| e.is_orphaned_compatdata)
        .map(|e| e.compatdata_bytes)
        .sum();
    let orphaned_compatdata_count = entries.iter().filter(|e| e.is_orphaned_compatdata).count();

    StorageSteamScan {
        libraries: lib_infos,
        entries,
        cache_items: Vec::new(),
        installed_games,
        total_games_bytes,
        total_shadercache_bytes,
        total_compatdata_bytes,
        orphaned_compatdata_bytes,
        orphaned_compatdata_count,
        total_user_cache_bytes: 0,
    }
}

/// Allowlisted user cache subdirectories under `~/.cache`.
const USER_CACHE_ALLOWLIST: &[(&str, &str, &str)] = &[
    (
        "mesa_shader_cache",
        "Mesa 着色器缓存",
        "AMD/Intel Mesa 图形驱动着色器缓存，清理后游戏会按需重新编译",
    ),
    (
        "mesa_shader_cache_db",
        "Mesa 着色器数据库",
        "Mesa 单文件着色器缓存库（SteamOS 3.5+ 默认启用）",
    ),
    (
        "radv_builtin_shaders",
        "RADV 内置着色器",
        "AMD RADV Vulkan 驱动内置管线缓存",
    ),
    (
        "thumbnails",
        "KDE 缩略图缓存",
        "Dolphin 文件管理器生成的图片与视频缩略图",
    ),
    (
        "flatpak",
        "Flatpak 临时缓存",
        "Flatpak 应用下载与索引临时缓存，不影响已安装应用",
    ),
    (
        "fontconfig",
        "字体索引缓存",
        "Fontconfig 字体缓存，删除后系统会自动重建",
    ),
    ("pip", "Python pip 缓存", "本地 pip 安装包下载缓存"),
];

pub fn scan_user_caches(home_dir: &Path) -> Vec<SystemCacheItem> {
    let cache_root = resolve_cache_root(home_dir);
    scan_user_caches_with_roots(home_dir, &cache_root)
}

pub fn scan_user_caches_with_roots(home_dir: &Path, cache_root: &Path) -> Vec<SystemCacheItem> {
    let mut items = Vec::new();

    for (subdir, label, desc) in USER_CACHE_ALLOWLIST {
        let p = cache_root.join(subdir);
        if let Ok(meta) = std::fs::symlink_metadata(&p) {
            if !meta.file_type().is_symlink() && meta.is_dir() {
                let sz = dir_size_no_symlinks(&p);
                if sz > 0 {
                    items.push(SystemCacheItem {
                        id: format!("user_cache:{}", subdir),
                        label: (*label).into(),
                        category: "user_cache".into(),
                        path: p.to_string_lossy().into_owned(),
                        size_bytes: sz,
                        description: (*desc).into(),
                    });
                }
            }
        }
    }

    // Flatpak per-app caches: ~/.var/app/<app_id>/cache
    let flatpak_root = home_dir.join(".var").join("app");
    if let Ok(entries) = std::fs::read_dir(&flatpak_root) {
        for entry in entries.flatten() {
            let app_id = entry.file_name().to_string_lossy().into_owned();
            let cache_dir = entry.path().join("cache");
            if let Ok(meta) = std::fs::symlink_metadata(&cache_dir) {
                if !meta.file_type().is_symlink() && meta.is_dir() {
                    let sz = dir_size_no_symlinks(&cache_dir);
                    if sz >= 1024 * 1024 {
                        items.push(SystemCacheItem {
                            id: format!("flatpak_cache:{}", app_id),
                            label: format!("Flatpak · {}", app_id),
                            category: "flatpak_cache".into(),
                            path: cache_dir.to_string_lossy().into_owned(),
                            size_bytes: sz,
                            description: "Flatpak 应用运行缓存，不影响用户配置与存档".into(),
                        });
                    }
                }
            }
        }
    }

    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    items
}

pub fn scan_storage_and_steam() -> StorageSteamScan {
    let home = resolve_home_dir();
    let libs = discover_steam_libraries(&home);
    let mut scan = scan_steam_libraries_with_context(&libs, Some(&home));
    let caches = scan_user_caches(&home);
    scan.total_user_cache_bytes = caches.iter().map(|c| c.size_bytes).sum();
    scan.cache_items = caches;
    scan
}

/// Strictly validate a Steam cleanup path against discovered library roots.
/// Enforces:
/// 1. Target is NOT a symlink
/// 2. Target canonical path is a direct child of `<lib>/steamapps/{shadercache|compatdata}`
/// 3. Directory name is a numeric AppID and NOT a protected Steam runtime AppID
pub fn validate_steam_cleanup_path(
    target: &Path,
    allowed_libraries: &[PathBuf],
    expected_kind: &str,
) -> CoreResult<(PathBuf, u64)> {
    let folder_name = match expected_kind {
        "shadercache" => "shadercache",
        "compatdata" => "compatdata",
        _ => {
            return Err(CoreError::SecurityViolation(format!(
                "Invalid Steam cleanup kind: {}",
                expected_kind
            )))
        }
    };

    let meta = std::fs::symlink_metadata(target)
        .map_err(|_| CoreError::NotFound(format!("Path does not exist: {}", target.display())))?;
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(
            "Refusing to delete symlink target".into(),
        ));
    }
    if !meta.is_dir() {
        return Err(CoreError::SecurityViolation(
            "Cleanup target must be a directory".into(),
        ));
    }

    let canon_target = std::fs::canonicalize(target)?;
    if canon_target.starts_with(Path::new("/usr")) {
        return Err(CoreError::SecurityViolation(
            "Refusing to modify system paths under /usr".into(),
        ));
    }
    let leaf = canon_target
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CoreError::SecurityViolation("Invalid target leaf name".into()))?;
    let appid = leaf.parse::<u64>().map_err(|_| {
        CoreError::SecurityViolation(format!(
            "Target directory '{}' is not a numeric Steam AppID",
            leaf
        ))
    })?;

    if is_protected_steam_appid(appid, None) {
        return Err(CoreError::SecurityViolation(format!(
            "Refusing to delete protected Steam runtime AppID {}",
            appid
        )));
    }

    let parent = canon_target
        .parent()
        .ok_or_else(|| CoreError::SecurityViolation("Target has no parent directory".into()))?;

    for lib in allowed_libraries {
        let allowed_parent = lib.join("steamapps").join(folder_name);
        if let Ok(canon_parent) = std::fs::canonicalize(&allowed_parent) {
            if parent == canon_parent {
                return Ok((canon_target, appid));
            }
        }
    }

    Err(CoreError::SecurityViolation(format!(
        "Path '{}' is outside allowlisted Steam {} directories",
        canon_target.display(),
        folder_name
    )))
}

/// Strictly validate a user/Flatpak cache cleanup path against `$HOME/.cache` allowlist and `~/.var/app/*/cache`.
pub fn validate_cache_cleanup_path(
    target: &Path,
    home_dir: &Path,
    cache_root: &Path,
) -> CoreResult<PathBuf> {
    let meta = std::fs::symlink_metadata(target)
        .map_err(|_| CoreError::NotFound(format!("Cache path not found: {}", target.display())))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(CoreError::SecurityViolation(
            "Cache cleanup target must be a real non-symlink directory".into(),
        ));
    }
    let canon_target = std::fs::canonicalize(target)?;
    if canon_target.starts_with(Path::new("/usr")) {
        return Err(CoreError::SecurityViolation(
            "Refusing to modify system paths under /usr".into(),
        ));
    }

    if let Ok(canon_cache_root) = std::fs::canonicalize(cache_root) {
        for (subdir, _, _) in USER_CACHE_ALLOWLIST {
            let allowed = canon_cache_root.join(subdir);
            if canon_target == allowed {
                return Ok(canon_target);
            }
        }
    }

    let flatpak_root = home_dir.join(".var/app");
    if let Ok(canon_fp) = std::fs::canonicalize(&flatpak_root) {
        if canon_target.file_name().and_then(|s| s.to_str()) == Some("cache") {
            if let Some(app_dir) = canon_target.parent() {
                if app_dir.parent() == Some(canon_fp.as_path()) {
                    return Ok(canon_target);
                }
            }
        }
    }

    Err(CoreError::SecurityViolation(format!(
        "Path '{}' is not an allowlisted cache directory",
        canon_target.display()
    )))
}

pub fn clean_steam_target(target_path: &str, kind: &str) -> CoreResult<CleanupResult> {
    let home = resolve_home_dir();
    let libs = discover_steam_libraries(&home);
    clean_steam_target_with_roots(Path::new(target_path), &libs, kind)
}

pub fn clean_steam_target_with_roots(
    target: &Path,
    allowed_libraries: &[PathBuf],
    kind: &str,
) -> CoreResult<CleanupResult> {
    let (canon_target, appid) = validate_steam_cleanup_path(target, allowed_libraries, kind)?;
    if kind == "compatdata" && compatdata_contains_protected_game_data(&canon_target) {
        return Err(CoreError::SecurityViolation(format!(
            "检测到 compatdata/{} 内包含受保护的游戏主程序/大型数据（或体积超过 10 GiB），已拦截删除以防数据丢失",
            appid
        )));
    }
    let freed_bytes = dir_size_no_symlinks(&canon_target);
    std::fs::remove_dir_all(&canon_target)?;
    Ok(CleanupResult {
        target_path: canon_target.to_string_lossy().into_owned(),
        freed_bytes,
        kind: kind.to_string(),
        label: format!("Steam {} · AppID {}", kind, appid),
    })
}

pub fn clean_cache_target(target_path: &str) -> CoreResult<CleanupResult> {
    let home = resolve_home_dir();
    let cache_root = resolve_cache_root(&home);
    clean_cache_target_with_roots(Path::new(target_path), &home, &cache_root)
}

pub fn clean_cache_target_with_roots(
    target: &Path,
    home_dir: &Path,
    cache_root: &Path,
) -> CoreResult<CleanupResult> {
    let canon_target = validate_cache_cleanup_path(target, home_dir, cache_root)?;
    let freed_bytes = dir_size_no_symlinks(&canon_target);

    // Clear directory contents while preserving the top-level cache directory itself.
    for entry in std::fs::read_dir(&canon_target)?.flatten() {
        let p = entry.path();
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            if m.file_type().is_symlink() || m.is_file() {
                let _ = std::fs::remove_file(&p);
            } else if m.is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            }
        }
    }

    let label = canon_target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "cache".into());

    Ok(CleanupResult {
        target_path: canon_target.to_string_lossy().into_owned(),
        freed_bytes,
        kind: "cache".into(),
        label,
    })
}

/// Safely clean all orphaned Proton compatdata prefixes across all discovered Steam libraries.
/// Every deletion passes strict `validate_steam_cleanup_path` and `compatdata_contains_protected_game_data`
/// checks and NEVER touches installed games, active non-Steam shortcuts, unmounted microSD games, or protected runtimes.
pub fn clean_all_orphaned_compatdata() -> CoreResult<BatchCleanupResult> {
    let home = resolve_home_dir();
    let libs = discover_steam_libraries(&home);
    clean_all_orphaned_compatdata_with_context(&libs, Some(&home))
}

pub fn clean_all_orphaned_compatdata_with_roots(
    libraries: &[PathBuf],
) -> CoreResult<BatchCleanupResult> {
    clean_all_orphaned_compatdata_with_context(libraries, None)
}

pub fn clean_all_orphaned_compatdata_with_context(
    libraries: &[PathBuf],
    home_dir: Option<&Path>,
) -> CoreResult<BatchCleanupResult> {
    let scan = scan_steam_libraries_with_context(libraries, home_dir);
    let mut result = BatchCleanupResult::default();

    for entry in scan
        .entries
        .into_iter()
        .filter(|e| e.is_orphaned_compatdata && !e.installed && !e.protected_runtime)
    {
        let Some(compat_path) = entry.compatdata_path else {
            continue;
        };
        let target = Path::new(&compat_path);
        if compatdata_contains_protected_game_data(target) {
            result.failed_count += 1;
            result.errors.push(format!(
                "AppID {} ({}): 检测到受保护的游戏文件或超过 10 GiB 阈值，已拦截删除",
                entry.appid, compat_path
            ));
            continue;
        }
        match clean_steam_target_with_roots(target, libraries, "compatdata") {
            Ok(cleaned) => {
                result.cleaned_count += 1;
                result.total_freed_bytes = result
                    .total_freed_bytes
                    .saturating_add(cleaned.freed_bytes);
                let label = if entry.game_name.contains(&entry.appid.to_string()) {
                    entry.game_name
                } else {
                    format!("{} (AppID {})", entry.game_name, entry.appid)
                };
                result.cleaned_labels.push(label);
            }
            Err(err) => {
                result.failed_count += 1;
                result
                    .errors
                    .push(format!("AppID {} ({}): {}", entry.appid, compat_path, err));
            }
        }
    }

    Ok(result)
}

/// Safely empty all allowlisted `~/.cache/*` and `~/.var/app/*/cache` directories.
/// Every deletion passes strict `validate_cache_cleanup_path` checks.
pub fn clean_all_allowlisted_caches() -> CoreResult<BatchCleanupResult> {
    let home = resolve_home_dir();
    let cache_root = resolve_cache_root(&home);
    clean_all_allowlisted_caches_with_roots(&home, &cache_root)
}

pub fn clean_all_allowlisted_caches_with_roots(
    home_dir: &Path,
    cache_root: &Path,
) -> CoreResult<BatchCleanupResult> {
    let items = scan_user_caches_with_roots(home_dir, cache_root);
    let mut result = BatchCleanupResult::default();

    for item in items {
        match clean_cache_target_with_roots(Path::new(&item.path), home_dir, cache_root) {
            Ok(cleaned) => {
                result.cleaned_count += 1;
                result.total_freed_bytes = result
                    .total_freed_bytes
                    .saturating_add(cleaned.freed_bytes);
                result.cleaned_labels.push(item.label);
            }
            Err(err) => {
                result.failed_count += 1;
                result
                    .errors
                    .push(format!("{} ({}): {}", item.label, item.path, err));
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn parses_modern_and_legacy_libraryfolders_vdf() {
        let modern = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "/home/deck/.local/share/Steam"
        "label"     ""
        "totalsize" "512110190592"
        "apps"
        {
            "1091500"   "71234567890"
        }
    }
    "1"
    {
        "path"      "/run/media/mmcblk0p1"
        "label"     "SD512"
    }
}
"#;
        let libs = parse_libraryfolders_vdf(modern);
        assert_eq!(
            libs,
            vec!["/home/deck/.local/share/Steam", "/run/media/mmcblk0p1"]
        );

        let legacy = r#"
"LibraryFolders"
{
    "TimeNextStatsReport" "1700000000"
    "1" "/run/media/deck/SDCard"
}
"#;
        let libs_legacy = parse_libraryfolders_vdf(legacy);
        assert_eq!(libs_legacy, vec!["/run/media/deck/SDCard"]);
    }

    #[test]
    fn parses_appmanifest_acf() {
        let acf = r#"
"AppState"
{
    "appid"         "1245620"
    "Universe"      "1"
    "name"          "ELDEN RING"
    "StateFlags"    "4"
    "installdir"    "ELDEN RING"
    "SizeOnDisk"    "68543210000"
}
"#;
        let m = parse_appmanifest_acf(acf, "/run/media/mmcblk0p1").expect("parse acf");
        assert_eq!(m.appid, 1245620);
        assert_eq!(m.name, "ELDEN RING");
        assert_eq!(m.size_on_disk, 68_543_210_000);
    }

    #[test]
    fn scans_orphaned_proton_prefixes_and_enforces_cleanup_whitelist() {
        let root = std::env::temp_dir().join(format!("lindeck_steam_test_{}", Uuid::new_v4()));
        let lib = root.join("steam_lib");
        let steamapps = lib.join("steamapps");
        std::fs::create_dir_all(steamapps.join("shadercache/1245620")).unwrap();
        std::fs::create_dir_all(steamapps.join("compatdata/1245620")).unwrap();
        std::fs::create_dir_all(steamapps.join("compatdata/999999")).unwrap();
        std::fs::create_dir_all(steamapps.join("compatdata/1493710")).unwrap(); // Proton Experimental

        std::fs::write(
            steamapps.join("appmanifest_1245620.acf"),
            "\"AppState\" { \"appid\" \"1245620\" \"name\" \"ELDEN RING\" \"SizeOnDisk\" \"100\" }",
        )
        .unwrap();
        std::fs::write(steamapps.join("shadercache/1245620/cache.bin"), vec![1u8; 4096]).unwrap();
        std::fs::write(steamapps.join("compatdata/1245620/pfx.bin"), vec![2u8; 2048]).unwrap();
        std::fs::write(steamapps.join("compatdata/999999/orphan.bin"), vec![3u8; 8192]).unwrap();
        std::fs::write(steamapps.join("compatdata/1493710/proton.bin"), vec![4u8; 1024]).unwrap();

        let scan = scan_steam_libraries_from_roots(&[lib.clone()]);
        assert_eq!(scan.orphaned_compatdata_count, 1);
        assert_eq!(scan.orphaned_compatdata_bytes, 8192);
        // Orphaned prefix should be sorted first
        assert_eq!(scan.entries[0].appid, 999999);
        assert!(scan.entries[0].is_orphaned_compatdata);

        // Protected Proton runtime MUST NOT be flagged orphaned or allowed to delete
        assert!(is_protected_steam_appid(3658110, None)); // Proton 10.0
        assert!(is_protected_steam_appid(4628710, None)); // Proton 11.0
        let proton = scan.entries.iter().find(|e| e.appid == 1493710).unwrap();
        assert!(proton.protected_runtime);
        assert!(!proton.is_orphaned_compatdata);
        assert!(
            clean_steam_target_with_roots(
                &steamapps.join("compatdata/1493710"),
                &[lib.clone()],
                "compatdata"
            )
            .is_err()
        );

        // Arbitrary outside path MUST be rejected
        assert!(
            clean_steam_target_with_roots(&root, &[lib.clone()], "compatdata").is_err()
        );

        // Orphaned compatdata cleanup succeeds and frees exact bytes
        let res = clean_steam_target_with_roots(
            &steamapps.join("compatdata/999999"),
            &[lib.clone()],
            "compatdata",
        )
        .expect("clean orphan");
        assert_eq!(res.freed_bytes, 8192);
        assert!(!steamapps.join("compatdata/999999").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_user_cache_allowlist() {
        let root = std::env::temp_dir().join(format!("lindeck_cache_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let cache = home.join(".cache");
        let mesa = cache.join("mesa_shader_cache");
        let secret = cache.join("not_allowlisted");
        std::fs::create_dir_all(&mesa).unwrap();
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::write(mesa.join("shader.bin"), vec![7u8; 3000]).unwrap();
        std::fs::write(secret.join("keep.txt"), b"keep").unwrap();

        assert!(clean_cache_target_with_roots(&secret, &home, &cache).is_err());
        let cleaned = clean_cache_target_with_roots(&mesa, &home, &cache).expect("clean mesa");
        assert_eq!(cleaned.freed_bytes, 3000);
        assert!(mesa.exists()); // Directory kept, contents emptied
        assert_eq!(dir_size_no_symlinks(&mesa), 0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn aggregates_installed_game_sizes_and_skips_runtimes() {
        let root = std::env::temp_dir().join(format!("lindeck_games_test_{}", Uuid::new_v4()));
        let lib_ssd = root.join("ssd_steam");
        let lib_sd = root.join("sd_steam");
        let sa_ssd = lib_ssd.join("steamapps");
        let sa_sd = lib_sd.join("steamapps");

        std::fs::create_dir_all(sa_ssd.join("common/Hades")).unwrap();
        std::fs::create_dir_all(sa_ssd.join("shadercache/1245620")).unwrap();
        std::fs::create_dir_all(sa_ssd.join("compatdata/1245620")).unwrap();
        std::fs::create_dir_all(sa_ssd.join("shadercache/1145360")).unwrap();
        std::fs::create_dir_all(sa_sd.join("common/ELDEN RING")).unwrap();
        std::fs::create_dir_all(sa_sd.join("compatdata/1145360")).unwrap();

        // Game 1 on SD with shader/compat residing on SSD (classic Steam Deck layout)
        std::fs::write(
            sa_sd.join("appmanifest_1245620.acf"),
            r#""AppState" { "appid" "1245620" "name" "ELDEN RING" "installdir" "ELDEN RING" "SizeOnDisk" "60000000" }"#,
        )
        .unwrap();
        // Game 2 on SSD with smaller footprint
        std::fs::write(
            sa_ssd.join("appmanifest_1145360.acf"),
            r#""AppState" { "appid" "1145360" "name" "Hades" "installdir" "Hades" "SizeOnDisk" "15000000" }"#,
        )
        .unwrap();
        // Protected runtimes MUST be excluded from installed_games & total_games_bytes
        std::fs::write(
            sa_ssd.join("appmanifest_1493710.acf"),
            r#""AppState" { "appid" "1493710" "name" "Proton Experimental" "installdir" "Proton - Experimental" "SizeOnDisk" "1200000000" }"#,
        )
        .unwrap();
        std::fs::write(
            sa_ssd.join("appmanifest_1628350.acf"),
            r#""AppState" { "appid" "1628350" "name" "Steam Linux Runtime 3.0 (sniper)" "installdir" "SteamLinuxRuntime_sniper" "SizeOnDisk" "800000000" }"#,
        )
        .unwrap();

        std::fs::write(sa_ssd.join("shadercache/1245620/s.bin"), vec![1u8; 4096]).unwrap();
        std::fs::write(sa_ssd.join("compatdata/1245620/c.bin"), vec![2u8; 2048]).unwrap();
        std::fs::write(sa_ssd.join("shadercache/1145360/s.bin"), vec![3u8; 1024]).unwrap();
        std::fs::write(sa_sd.join("compatdata/1145360/c.bin"), vec![4u8; 512]).unwrap();

        let scan = scan_steam_libraries_from_roots(&[lib_ssd.clone(), lib_sd.clone()]);
        assert_eq!(scan.installed_games.len(), 2);
        assert_eq!(scan.total_games_bytes, 75_000_000);

        // Sorted descending by total_bytes
        assert_eq!(scan.installed_games[0].appid, 1245620);
        assert_eq!(scan.installed_games[0].game_name, "ELDEN RING");
        assert_eq!(scan.installed_games[0].game_bytes, 60_000_000);
        assert_eq!(scan.installed_games[0].shadercache_bytes, 4096);
        assert_eq!(scan.installed_games[0].compatdata_bytes, 2048);
        assert_eq!(scan.installed_games[0].total_bytes, 60_000_000 + 4096 + 2048);
        assert!(scan.installed_games[0].install_dir_path.is_some());

        assert_eq!(scan.installed_games[1].appid, 1145360);
        assert_eq!(scan.installed_games[1].game_bytes, 15_000_000);
        assert_eq!(scan.installed_games[1].shadercache_bytes, 1024);
        assert_eq!(scan.installed_games[1].compatdata_bytes, 512);
        assert_eq!(scan.installed_games[1].total_bytes, 15_000_000 + 1024 + 512);
        assert!(scan.installed_games[1].install_dir_path.is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn batch_cleans_orphaned_compatdata_preserving_installed_and_runtimes() {
        let root = std::env::temp_dir().join(format!("lindeck_batch_orphan_{}", Uuid::new_v4()));
        let lib = root.join("steam_lib");
        let steamapps = lib.join("steamapps");

        std::fs::create_dir_all(steamapps.join("compatdata/1245620")).unwrap();
        std::fs::create_dir_all(steamapps.join("shadercache/1245620")).unwrap();
        std::fs::create_dir_all(steamapps.join("compatdata/1493710")).unwrap(); // Proton Experimental
        std::fs::create_dir_all(steamapps.join("compatdata/1628350")).unwrap(); // Steam Linux Runtime sniper
        std::fs::create_dir_all(steamapps.join("compatdata/999991")).unwrap();  // Orphan 1
        std::fs::create_dir_all(steamapps.join("compatdata/999992")).unwrap();  // Orphan 2
        std::fs::create_dir_all(steamapps.join("shadercache/999992")).unwrap();

        std::fs::write(
            steamapps.join("appmanifest_1245620.acf"),
            r#""AppState" { "appid" "1245620" "name" "ELDEN RING" "SizeOnDisk" "50000" }"#,
        )
        .unwrap();
        std::fs::write(steamapps.join("compatdata/1245620/save.bin"), vec![1u8; 2048]).unwrap();
        std::fs::write(steamapps.join("shadercache/1245620/s.bin"), vec![1u8; 4096]).unwrap();
        std::fs::write(steamapps.join("compatdata/1493710/proton.bin"), vec![2u8; 1024]).unwrap();
        std::fs::write(steamapps.join("compatdata/1628350/sniper.bin"), vec![3u8; 512]).unwrap();
        std::fs::write(steamapps.join("compatdata/999991/orphan1.bin"), vec![4u8; 8192]).unwrap();
        std::fs::write(steamapps.join("compatdata/999992/orphan2.bin"), vec![5u8; 4096]).unwrap();
        std::fs::write(steamapps.join("shadercache/999992/s.bin"), vec![6u8; 1024]).unwrap();

        let res = clean_all_orphaned_compatdata_with_roots(&[lib.clone()])
            .expect("batch clean orphaned compatdata");
        assert_eq!(res.cleaned_count, 2);
        assert_eq!(res.failed_count, 0);
        assert_eq!(res.total_freed_bytes, 8192 + 4096);
        assert_eq!(res.cleaned_labels.len(), 2);
        assert!(res.errors.is_empty());

        // Orphaned compatdata removed
        assert!(!steamapps.join("compatdata/999991").exists());
        assert!(!steamapps.join("compatdata/999992").exists());

        // Installed game & protected Proton runtimes MUST remain completely untouched
        assert!(steamapps.join("compatdata/1245620/save.bin").exists());
        assert!(steamapps.join("shadercache/1245620/s.bin").exists());
        assert!(steamapps.join("compatdata/1493710/proton.bin").exists());
        assert!(steamapps.join("compatdata/1628350/sniper.bin").exists());

        // Subsequent scan reports zero orphaned compatdata
        let post = scan_steam_libraries_from_roots(&[lib.clone()]);
        assert_eq!(post.orphaned_compatdata_count, 0);
        assert_eq!(post.orphaned_compatdata_bytes, 0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn batch_cleans_all_allowlisted_caches_preserving_non_allowlisted() {
        let root = std::env::temp_dir().join(format!("lindeck_batch_cache_{}", Uuid::new_v4()));
        let home = root.join("home");
        let cache = home.join(".cache");
        let mesa = cache.join("mesa_shader_cache");
        let thumbs = cache.join("thumbnails");
        let secret = cache.join("custom_user_data");
        let fp_cache = home.join(".var").join("app").join("org.mozilla.firefox").join("cache");
        let fp_config = home.join(".var").join("app").join("org.mozilla.firefox").join("config");

        std::fs::create_dir_all(&mesa).unwrap();
        std::fs::create_dir_all(&thumbs).unwrap();
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::create_dir_all(&fp_cache).unwrap();
        std::fs::create_dir_all(&fp_config).unwrap();

        std::fs::write(mesa.join("shader.bin"), vec![1u8; 3000]).unwrap();
        std::fs::write(thumbs.join("thumb.png"), vec![2u8; 1500]).unwrap();
        std::fs::write(secret.join("keep.txt"), b"must keep").unwrap();
        std::fs::write(fp_cache.join("blob.bin"), vec![3u8; 1_100_000]).unwrap();
        std::fs::write(fp_config.join("prefs.js"), b"user prefs").unwrap();

        let res = clean_all_allowlisted_caches_with_roots(&home, &cache)
            .expect("batch clean allowlisted caches");
        assert_eq!(res.cleaned_count, 3);
        assert_eq!(res.failed_count, 0);
        assert_eq!(res.total_freed_bytes, 3000 + 1500 + 1_100_000);
        assert!(res.errors.is_empty());

        // Allowlisted dirs emptied but top-level directories preserved
        assert!(mesa.exists() && dir_size_no_symlinks(&mesa) == 0);
        assert!(thumbs.exists() && dir_size_no_symlinks(&thumbs) == 0);
        assert!(fp_cache.exists() && dir_size_no_symlinks(&fp_cache) == 0);

        // Non-allowlisted cache & Flatpak config untouched
        assert!(secret.join("keep.txt").exists());
        assert!(fp_config.join("prefs.js").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merges_shortcuts_and_libraryfolders_apps_and_enforces_compatdata_deletion_guard() {
        use crate::core::steam_vdf::{upsert_shortcut_file, UpsertShortcutParams};

        let root = std::env::temp_dir().join(format!("lindeck_p001_test_{}", Uuid::new_v4()));
        let steam = root.join(".local/share/Steam");
        let steamapps = steam.join("steamapps");
        std::fs::create_dir_all(steam.join("userdata/123456/config")).unwrap();
        std::fs::create_dir_all(steamapps.join("compatdata/5550001")).unwrap(); // Unmounted microSD game in libraryfolders.vdf
        std::fs::create_dir_all(steamapps.join("compatdata/7770001/pfx/drive_c/users/steamuser/Games/Genshin"))
            .unwrap(); // Orphaned by VDF, but contains protected YuanShen.exe in users/
        std::fs::create_dir_all(steamapps.join("compatdata/8880001/pfx/drive_c/big"))
            .unwrap(); // Orphaned by VDF, but exceeds 10 GiB size guard (sparse file)
        std::fs::create_dir_all(steamapps.join("compatdata/9990001")).unwrap(); // Truly orphaned small prefix

        // Register a Non-Steam shortcut (e.g. Genshin Impact)
        let sc = upsert_shortcut_file(
            &steam.join("userdata/123456/config/shortcuts.vdf"),
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "原神 (国服官服)".into(),
                exe: "/home/deck/Games/GenshinImpact/YuanShen.exe".into(),
                start_dir: "/home/deck/Games/GenshinImpact".into(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into()],
            },
        )
        .unwrap();
        std::fs::create_dir_all(steamapps.join(format!("compatdata/{}", sc.appid_u32))).unwrap();
        std::fs::write(
            steamapps.join(format!("compatdata/{}/pfx.reg", sc.appid_u32)),
            vec![1u8; 1024],
        )
        .unwrap();

        // Write libraryfolders.vdf with an unmounted microSD library containing AppID 5550001
        let libvdf = r#"
"libraryfolders"
{
    "0"
    {
        "path" "/home/deck/.local/share/Steam"
        "apps"
        {
            "228980" "1000"
        }
    }
    "1"
    {
        "path" "/run/media/mmcblk0p1"
        "apps"
        {
            "5550001" "98765432100"
        }
    }
}
"#;
        std::fs::write(steamapps.join("libraryfolders.vdf"), libvdf).unwrap();
        let parsed_apps = parse_libraryfolders_apps_vdf(libvdf);
        assert!(parsed_apps.contains(&228980));
        assert!(parsed_apps.contains(&5550001));

        std::fs::write(steamapps.join("compatdata/5550001/save.dat"), vec![2u8; 512]).unwrap();
        std::fs::write(
            steamapps.join("compatdata/7770001/pfx/drive_c/users/steamuser/Games/Genshin/YuanShen.exe"),
            b"MZ",
        )
        .unwrap();
        // Create 10 GiB + 1 byte sparse file in 8880001 (takes 0 real disk blocks on NTFS/ext4)
        let sparse_f =
            std::fs::File::create(steamapps.join("compatdata/8880001/pfx/drive_c/big/blob.bin"))
                .unwrap();
        sparse_f
            .set_len(PROTECTED_COMPATDATA_MAX_AUTO_RESET_BYTES + 1)
            .unwrap();
        drop(sparse_f);
        std::fs::write(steamapps.join("compatdata/9990001/junk.tmp"), vec![3u8; 256]).unwrap();

        let scan = scan_steam_libraries_from_roots(&[steam.clone()]);
        let sc_entry = scan
            .entries
            .iter()
            .find(|e| e.appid == sc.appid_u32 as u64)
            .unwrap();
        assert!(sc_entry.installed);
        assert!(!sc_entry.is_orphaned_compatdata);
        assert!(sc_entry.game_name.contains("原神"));

        let sd_entry = scan.entries.iter().find(|e| e.appid == 5550001).unwrap();
        assert!(sd_entry.installed);
        assert!(!sd_entry.is_orphaned_compatdata);
        assert!(sd_entry.game_name.contains("未挂载外置盘游戏"));

        // Direct deletion of protected game data (7770001) or >10 GiB prefix (8880001) MUST return SecurityViolation
        let err_exe = clean_steam_target_with_roots(
            &steamapps.join("compatdata/7770001"),
            &[steam.clone()],
            "compatdata",
        )
        .unwrap_err();
        assert!(matches!(err_exe, CoreError::SecurityViolation(_)));
        assert!(steamapps.join("compatdata/7770001").exists());

        let err_big = clean_steam_target_with_roots(
            &steamapps.join("compatdata/8880001"),
            &[steam.clone()],
            "compatdata",
        )
        .unwrap_err();
        assert!(matches!(err_big, CoreError::SecurityViolation(_)));
        assert!(steamapps.join("compatdata/8880001").exists());

        // Batch orphan cleanup deletes ONLY 9990001, refusing 7770001 & 8880001 and never touching sc or 5550001
        let batch = clean_all_orphaned_compatdata_with_roots(&[steam.clone()]).unwrap();
        assert_eq!(batch.cleaned_count, 1);
        assert_eq!(batch.failed_count, 2);
        assert!(!steamapps.join("compatdata/9990001").exists());
        assert!(steamapps.join(format!("compatdata/{}", sc.appid_u32)).exists());
        assert!(steamapps.join("compatdata/5550001").exists());
        assert!(steamapps.join("compatdata/7770001").exists());
        assert!(steamapps.join("compatdata/8880001").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
