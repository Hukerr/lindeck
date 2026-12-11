use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use crate::core::steam::{discover_steam_libraries, parse_appmanifest_acf};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickPlace {
    pub id: String,
    pub title: String,
    pub windows_hint: String,
    pub path: String,
    /// "home" | "downloads" | "desktop" | "documents" | "microsd" | "steam_common" | "screenshots" | "flatpak" | "apps"
    pub icon: String,
    pub exists: bool,
    pub is_removable: bool,
    pub subtitle: String,
}

impl Default for QuickPlace {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            windows_hint: String::new(),
            path: String::new(),
            icon: "folder".into(),
            exists: false,
            is_removable: false,
            subtitle: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamGameFolders {
    pub appid: u64,
    pub game_name: String,
    pub library_path: String,
    pub is_removable_lib: bool,
    pub install_path: Option<String>,
    pub proton_drive_c_path: Option<String>,
    pub proton_saves_path: Option<String>,
    pub size_on_disk: u64,
}

impl Default for SteamGameFolders {
    fn default() -> Self {
        Self {
            appid: 0,
            game_name: String::new(),
            library_path: String::new(),
            is_removable_lib: false,
            install_path: None,
            proton_drive_c_path: None,
            proton_saves_path: None,
            size_on_disk: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub parent_dir: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_at: String,
    pub modified_ts: i64,
    /// "appimage" | "archive" | "save" | "image" | "video" | "doc" | "executable" | "folder" | "other"
    pub category: String,
    pub extension: String,
    pub location_badge: String,
    pub is_executable: bool,
    pub needs_chmod_x: bool,
}

impl Default for FileEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: String::new(),
            parent_dir: String::new(),
            is_dir: false,
            size_bytes: 0,
            modified_at: String::new(),
            modified_ts: 0,
            category: "other".into(),
            extension: String::new(),
            location_badge: "主目录".into(),
            is_executable: false,
            needs_chmod_x: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileFinderBootstrap {
    pub quick_places: Vec<QuickPlace>,
    pub game_folders: Vec<SteamGameFolders>,
    pub recent_files: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSearchRequest {
    pub query: String,
    /// "all" | "home" | "downloads" | "microsd" | "steam"
    pub scope: String,
    /// "all" | "appimage" | "save" | "archive" | "image" | "video" | "doc" | "large"
    pub category: String,
    pub include_hidden: bool,
    pub min_size_mb: u64,
    pub max_results: usize,
}

impl Default for FileSearchRequest {
    fn default() -> Self {
        Self {
            query: String::new(),
            scope: "all".into(),
            category: "all".into(),
            include_hidden: false,
            min_size_mb: 0,
            max_results: 150,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileSearchResponse {
    pub items: Vec<FileEntry>,
    pub scanned_entries: usize,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

/// Classify a file into a Windows-friendly user category by its filename & extension.
pub fn classify_file_category(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return ("folder".into(), String::new());
    }
    let lower = name.to_lowercase();
    if lower.ends_with(".appimage") {
        return ("appimage".into(), "appimage".into());
    }
    let ext = Path::new(&lower)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();

    let cat = match ext.as_str() {
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" | "deb" | "rpm" | "flatpakref" => "archive",
        "sav" | "save" | "sl2" | "dat" | "srm" | "state" | "ini" | "cfg" | "toml" | "json" | "xml" | "vdf" => "save",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "avif" => "image",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" => "video",
        "pdf" | "txt" | "md" | "doc" | "docx" | "xls" | "xlsx" | "csv" | "ppt" | "pptx" | "epub" => "doc",
        "sh" | "desktop" | "exe" | "msi" | "bin" => "executable",
        _ => "other",
    };
    (cat.into(), ext)
}

/// Produce a friendly Windows-like drive/location badge from a Linux path.
pub fn friendly_location_badge(path: &Path, home_dir: &Path) -> String {
    let s = path.to_string_lossy();
    if s.starts_with("/run/media/") || s.starts_with("/media/") {
        return "microSD / 外置盘".into();
    }
    if let Ok(rel) = path.strip_prefix(home_dir) {
        let first = rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .unwrap_or_default();
        return match first.as_str() {
            "Downloads" => "下载".into(),
            "Desktop" => "桌面".into(),
            "Documents" => "文档".into(),
            "Pictures" => "图片".into(),
            "Videos" => "视频".into(),
            "Applications" => "本地应用".into(),
            ".local" => "Steam / 应用数据".into(),
            ".var" => "Flatpak 数据".into(),
            _ => "主目录".into(),
        };
    }
    "系统路径".into()
}

/// Validate a file path requested for opening / revealing in the desktop file manager.
pub fn validate_open_path(raw: &str) -> CoreResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("Path cannot be empty".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "Control characters are forbidden in file paths".into(),
        ));
    }
    let p = if trimmed == "~" {
        resolve_home_dir()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        resolve_home_dir().join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    if !p.exists() {
        return Err(CoreError::NotFound(format!(
            "Path does not exist: {}",
            p.display()
        )));
    }
    Ok(p)
}

/// Strictly validate an `.AppImage` path before setting the owner execute bit (`u+x`).
/// Rejects symlinks, non-AppImage files, and anything outside `$HOME` or `/run/media` / `/media`.
pub fn validate_chmod_appimage_path(
    target: &Path,
    home_dir: &Path,
    extra_allowed_roots: &[PathBuf],
) -> CoreResult<PathBuf> {
    let meta = std::fs::symlink_metadata(target)
        .map_err(|_| CoreError::NotFound(format!("File does not exist: {}", target.display())))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "Target must be a real non-symlink file".into(),
        ));
    }
    let fname = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !fname.ends_with(".appimage") {
        return Err(CoreError::SecurityViolation(
            "Only .AppImage files may be granted executable permission here".into(),
        ));
    }
    let canon = std::fs::canonicalize(target)?;
    let mut allowed_roots = Vec::new();
    if let Ok(ch) = std::fs::canonicalize(home_dir) {
        allowed_roots.push(ch);
    }
    for root in extra_allowed_roots {
        if let Ok(cr) = std::fs::canonicalize(root) {
            allowed_roots.push(cr);
        }
    }
    for sys_media in [Path::new("/run/media"), Path::new("/media")] {
        if let Ok(cm) = std::fs::canonicalize(sys_media) {
            allowed_roots.push(cm);
        }
    }

    if allowed_roots.iter().any(|r| canon.starts_with(r)) {
        Ok(canon)
    } else {
        Err(CoreError::SecurityViolation(format!(
            "Refusing to chmod file outside user home or removable media: {}",
            canon.display()
        )))
    }
}

/// Discover mounted microSD / USB removable volumes under `/run/media` and `/media`.
pub fn discover_removable_media_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for base in [Path::new("/run/media"), Path::new("/media")] {
        let Ok(entries) = std::fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            // SteamOS mounts directly at `/run/media/mmcblk0p1` OR `/run/media/<user>/<label>`
            let has_direct_content = p.join("steamapps").is_dir()
                || p.file_name()
                    .and_then(|s| s.to_str())
                    .map(|n| n.starts_with("mmcblk") || n.starts_with("sd"))
                    .unwrap_or(false);

            if has_direct_content {
                if let Ok(c) = std::fs::canonicalize(&p) {
                    if seen.insert(c.clone()) {
                        out.push(c);
                    }
                }
            } else if let Ok(sub_entries) = std::fs::read_dir(&p) {
                let mut found_child_dir = false;
                for sub in sub_entries.flatten() {
                    let sp = sub.path();
                    if sp.is_dir() {
                        found_child_dir = true;
                        if let Ok(c) = std::fs::canonicalize(&sp) {
                            if seen.insert(c.clone()) {
                                out.push(c);
                            }
                        }
                    }
                }
                if !found_child_dir {
                    if let Ok(c) = std::fs::canonicalize(&p) {
                        if seen.insert(c.clone()) {
                            out.push(c);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Find Steam screenshots directory inside `~/.local/share/Steam/userdata/<id>/760/remote`.
pub fn find_steam_screenshots_dir(home_dir: &Path) -> Option<PathBuf> {
    let userdata = home_dir.join(".local/share/Steam/userdata");
    let entries = std::fs::read_dir(&userdata).ok()?;
    for entry in entries.flatten() {
        let p = entry.path().join("760/remote");
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

/// Build the Windows-friendly quick places list for Steam Deck / Linux Desktop Mode.
pub fn build_quick_places(
    home_dir: &Path,
    steam_libraries: &[PathBuf],
    removable_dirs: &[PathBuf],
) -> Vec<QuickPlace> {
    let mut places = Vec::new();

    let fixed = [
        (
            "downloads",
            "下载目录",
            "相当于 Windows 的「下载」",
            home_dir.join("Downloads"),
            "downloads",
            "浏览器下载的压缩包、Mod 与 AppImage",
        ),
        (
            "desktop",
            "桌面",
            "相当于 Windows 的「桌面」",
            home_dir.join("Desktop"),
            "desktop",
            "KDE 桌面上的图标与文件",
        ),
        (
            "home",
            "用户主目录",
            "相当于 Windows 的「C:\\Users\\你」",
            home_dir.to_path_buf(),
            "home",
            "所有个人文件与配置的总根目录",
        ),
        (
            "documents",
            "文档",
            "相当于 Windows 的「文档」",
            home_dir.join("Documents"),
            "documents",
            "个人文档与部分原生游戏配置",
        ),
    ];

    for (id, title, hint, p, icon, sub) in fixed {
        places.push(QuickPlace {
            id: id.into(),
            title: title.into(),
            windows_hint: hint.into(),
            path: p.to_string_lossy().into_owned(),
            icon: icon.into(),
            exists: p.exists(),
            is_removable: false,
            subtitle: sub.into(),
        });
    }

    // Removable microSD / USB volumes (like D:\, E:\ in Windows)
    for (idx, rdir) in removable_dirs.iter().enumerate() {
        let vol_name = rdir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("外置卷 {}", idx + 1));
        places.push(QuickPlace {
            id: format!("removable:{}", idx),
            title: format!("外置存储 · {}", vol_name),
            windows_hint: "相当于 Windows 的「D 盘 / E 盘」".into(),
            path: rdir.to_string_lossy().into_owned(),
            icon: "microsd".into(),
            exists: rdir.exists(),
            is_removable: true,
            subtitle: "microSD 卡或外接 U 盘 / 移动硬盘".into(),
        });
    }

    // Steam game install directories (steamapps/common)
    for (idx, lib) in steam_libraries.iter().enumerate() {
        let common = lib.join("steamapps/common");
        let lib_str = lib.to_string_lossy();
        let is_sd = lib_str.starts_with("/run/media/") || lib_str.starts_with("/media/");
        places.push(QuickPlace {
            id: format!("steam_common:{}", idx),
            title: if is_sd {
                "Steam 游戏目录 (SD 卡)".into()
            } else {
                "Steam 游戏目录 (内置盘)".into()
            },
            windows_hint: "相当于 Steam\\steamapps\\common".into(),
            path: common.to_string_lossy().into_owned(),
            icon: "steam_common".into(),
            exists: common.exists(),
            is_removable: is_sd,
            subtitle: "已安装游戏本体文件夹，打 Mod / 替换补丁入口".into(),
        });
    }

    if let Some(shots) = find_steam_screenshots_dir(home_dir) {
        places.push(QuickPlace {
            id: "steam_screenshots".into(),
            title: "Steam 游戏截图".into(),
            windows_hint: "Steam 截图原始目录".into(),
            path: shots.to_string_lossy().into_owned(),
            icon: "screenshots".into(),
            exists: true,
            is_removable: false,
            subtitle: "免翻 6 层隐藏目录，直达所有游戏截图".into(),
        });
    }

    let flatpak_dir = home_dir.join(".var/app");
    if flatpak_dir.exists() {
        places.push(QuickPlace {
            id: "flatpak_apps".into(),
            title: "发现商店应用数据".into(),
            windows_hint: "相当于 Windows 的「AppData」".into(),
            path: flatpak_dir.to_string_lossy().into_owned(),
            icon: "flatpak".into(),
            exists: true,
            is_removable: false,
            subtitle: "Discover 商店安装的软件配置与存档位置".into(),
        });
    }

    let apps_dir = home_dir.join("Applications");
    if apps_dir.exists() {
        places.push(QuickPlace {
            id: "local_apps".into(),
            title: "本地 AppImage 软件".into(),
            windows_hint: "相当于 Windows 绿色软件目录".into(),
            path: apps_dir.to_string_lossy().into_owned(),
            icon: "apps".into(),
            exists: true,
            is_removable: false,
            subtitle: "存放免安装便携 AppImage 工具".into(),
        });
    }

    places
}

/// Map installed Steam games to their install folder and Proton fake Windows `C:\` & saves folder.
pub fn discover_steam_game_folders(libraries: &[PathBuf]) -> Vec<SteamGameFolders> {
    let mut compat_by_appid: HashMap<u64, PathBuf> = HashMap::new();
    for lib in libraries {
        let compat_root = lib.join("steamapps/compatdata");
        if let Ok(entries) = std::fs::read_dir(&compat_root) {
            for entry in entries.flatten() {
                if let Ok(id) = entry.file_name().to_string_lossy().parse::<u64>() {
                    let drive_c = entry.path().join("pfx/drive_c");
                    if drive_c.is_dir() {
                        compat_by_appid.entry(id).or_insert(drive_c);
                    }
                }
            }
        }
    }

    let mut games = Vec::new();
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let lib_str = lib.to_string_lossy().into_owned();
        let is_sd = lib_str.starts_with("/run/media/") || lib_str.starts_with("/media/");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let Some(m) = parse_appmanifest_acf(&content, &lib_str) else {
                continue;
            };
            let lower_name = m.name.to_lowercase();
            if lower_name.starts_with("proton")
                || lower_name.starts_with("steam linux runtime")
                || lower_name.contains("steamworks common redistributables")
            {
                continue;
            }

            let install_path = if !m.install_dir.is_empty() {
                let p = steamapps.join("common").join(&m.install_dir);
                p.exists().then(|| p.to_string_lossy().into_owned())
            } else {
                None
            };

            let drive_c = compat_by_appid.get(&m.appid).cloned();
            let saves_path = drive_c.as_ref().and_then(|dc| {
                let steamuser = dc.join("users/steamuser");
                let docs = steamuser.join("Documents");
                let appdata = steamuser.join("AppData");
                if steamuser.is_dir() {
                    Some(steamuser.to_string_lossy().into_owned())
                } else if docs.is_dir() {
                    Some(docs.to_string_lossy().into_owned())
                } else if appdata.is_dir() {
                    Some(appdata.to_string_lossy().into_owned())
                } else {
                    None
                }
            });

            games.push(SteamGameFolders {
                appid: m.appid,
                game_name: m.name,
                library_path: lib_str.clone(),
                is_removable_lib: is_sd,
                install_path,
                proton_drive_c_path: drive_c.map(|p| p.to_string_lossy().into_owned()),
                proton_saves_path: saves_path,
                size_on_disk: m.size_on_disk,
            });
        }
    }

    games.sort_by(|a, b| b.size_on_disk.cmp(&a.size_on_disk));
    games
}

fn is_file_executable(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

fn build_file_entry(path: &Path, meta: &std::fs::Metadata, home_dir: &Path) -> FileEntry {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let parent_dir = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_dir = meta.is_dir();
    let size_bytes = if is_dir { 0 } else { meta.len() };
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

    let (category, extension) = classify_file_category(&name, is_dir);
    let is_exec = !is_dir && is_file_executable(meta);
    let needs_chmod_x = category == "appimage" && !is_exec;

    FileEntry {
        name,
        path: path.to_string_lossy().into_owned(),
        parent_dir,
        is_dir,
        size_bytes,
        modified_at,
        modified_ts,
        category,
        extension,
        location_badge: friendly_location_badge(path, home_dir),
        is_executable: is_exec,
        needs_chmod_x,
    }
}

/// Directories skipped during general user search for speed & cleanliness.
fn should_skip_dir_name(name: &str, include_hidden: bool) -> bool {
    if matches!(
        name,
        "node_modules" | ".git" | ".cache" | "shadercache" | "__pycache__" | "Trash"
    ) {
        return true;
    }
    if !include_hidden && name.starts_with('.') {
        // Allow browsing into `.local` only when explicitly hidden-enabled or Steam scope
        return true;
    }
    false
}

/// Fast bounded filesystem search across specified roots (no symlinks followed, zero background daemon).
pub fn search_files_in_roots(
    roots: &[PathBuf],
    home_dir: &Path,
    req: &FileSearchRequest,
) -> FileSearchResponse {
    let start = std::time::Instant::now();
    let query_lower = req.query.trim().to_lowercase();
    let query_tokens: Vec<&str> = query_lower.split_whitespace().collect();
    let min_bytes = if req.category == "large" {
        req.min_size_mb.max(100).saturating_mul(1024 * 1024)
    } else {
        req.min_size_mb.saturating_mul(1024 * 1024)
    };
    let max_results = req.max_results.clamp(10, 400);
    const MAX_SCANNED: usize = 60_000;
    const MAX_DEPTH: usize = 8;

    let mut matches = Vec::new();
    let mut scanned = 0usize;
    let mut truncated = false;
    let mut visited_dirs = HashSet::new();

    let mut stack: Vec<(PathBuf, usize)> = roots
        .iter()
        .filter(|r| r.is_dir())
        .map(|r| (r.clone(), 0usize))
        .collect();

    while let Some((dir, depth)) = stack.pop() {
        if scanned >= MAX_SCANNED {
            truncated = true;
            break;
        }
        if let Ok(canon) = std::fs::canonicalize(&dir) {
            if !visited_dirs.insert(canon) {
                continue;
            }
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            scanned += 1;
            if scanned >= MAX_SCANNED {
                truncated = true;
                break;
            }
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().into_owned();
            let is_dir = meta.is_dir();

            if is_dir {
                if depth < MAX_DEPTH && !should_skip_dir_name(&fname, req.include_hidden) {
                    stack.push((p.clone(), depth + 1));
                }
                // Only match directories when user typed a query and category is "all"
                if query_tokens.is_empty() || req.category != "all" || min_bytes > 0 {
                    continue;
                }
            } else if !req.include_hidden && fname.starts_with('.') {
                continue;
            }

            if !is_dir && min_bytes > 0 && meta.len() < min_bytes {
                continue;
            }

            let fname_lower = fname.to_lowercase();
            if !query_tokens.is_empty()
                && !query_tokens.iter().all(|tok| fname_lower.contains(tok))
            {
                continue;
            }

            let (cat, _) = classify_file_category(&fname, is_dir);
            if req.category != "all" && req.category != "large" && cat != req.category {
                continue;
            }

            matches.push(build_file_entry(&p, &meta, home_dir));
            if matches.len() >= max_results * 3 {
                // Gather extra candidates before sorting so top results stay accurate
                truncated = true;
                break;
            }
        }
        if truncated && matches.len() >= max_results * 3 {
            break;
        }
    }

    if req.category == "large" {
        matches.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    } else if !query_tokens.is_empty() {
        // Exact prefix / shorter filename matches first, then most recently modified
        matches.sort_by(|a, b| {
            let a_prefix = a.name.to_lowercase().starts_with(&query_lower);
            let b_prefix = b.name.to_lowercase().starts_with(&query_lower);
            b_prefix
                .cmp(&a_prefix)
                .then_with(|| b.modified_ts.cmp(&a.modified_ts))
        });
    } else {
        matches.sort_by(|a, b| b.modified_ts.cmp(&a.modified_ts));
    }
    matches.truncate(max_results);

    FileSearchResponse {
        items: matches,
        scanned_entries: scanned,
        truncated,
        elapsed_ms: start.elapsed().as_millis() as u64,
    }
}

/// Collect recently modified files across common Windows-equivalent user folders.
pub fn collect_recent_files(home_dir: &Path, limit: usize) -> Vec<FileEntry> {
    let folders = [
        home_dir.join("Downloads"),
        home_dir.join("Desktop"),
        home_dir.join("Documents"),
        home_dir.join("Pictures"),
        home_dir.join("Applications"),
    ];
    let req = FileSearchRequest {
        query: String::new(),
        scope: "home".into(),
        category: "all".into(),
        include_hidden: false,
        min_size_mb: 0,
        max_results: limit.clamp(10, 80),
    };
    search_files_in_roots(&folders, home_dir, &req).items
}

pub fn load_file_finder_bootstrap() -> FileFinderBootstrap {
    let home = resolve_home_dir();
    let libs = discover_steam_libraries(&home);
    let removable = discover_removable_media_dirs();
    let quick_places = build_quick_places(&home, &libs, &removable);
    let game_folders = discover_steam_game_folders(&libs);
    let recent_files = collect_recent_files(&home, 25);

    FileFinderBootstrap {
        quick_places,
        game_folders,
        recent_files,
    }
}

pub fn run_file_search(req: &FileSearchRequest) -> FileSearchResponse {
    let home = resolve_home_dir();
    let libs = discover_steam_libraries(&home);
    let removable = discover_removable_media_dirs();

    let roots: Vec<PathBuf> = match req.scope.as_str() {
        "downloads" => vec![home.join("Downloads")],
        "home" => vec![home.clone()],
        "microsd" => removable,
        "steam" => libs
            .into_iter()
            .map(|l| l.join("steamapps"))
            .filter(|p| p.is_dir())
            .collect(),
        _ => {
            let mut all = vec![home.clone()];
            all.extend(removable);
            all
        }
    };

    search_files_in_roots(&roots, &home, req)
}

/// Open a folder or reveal/highlight a file in KDE Dolphin (like Windows `explorer /select,`).
/// Falls back cleanly to `xdg-open` on non-KDE desktop Linux.
pub fn reveal_path_in_file_manager(raw_path: &str) -> CoreResult<String> {
    let path = validate_open_path(raw_path)?;

    #[cfg(target_os = "linux")]
    {
        if path.is_dir() {
            std::process::Command::new("xdg-open")
                .arg(&path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| CoreError::CommandFailed(format!("xdg-open failed: {}", e)))?;
            return Ok(format!("已打开文件夹：{}", path.display()));
        }

        // On SteamOS / KDE Plasma, `dolphin --select <file>` highlights the exact file!
        let dolphin_try = std::process::Command::new("dolphin")
            .args(["--select"])
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();

        if dolphin_try.is_ok() {
            return Ok(format!("已在 Dolphin 中定位并选中：{}", path.display()));
        }

        let parent = path.parent().unwrap_or(&path);
        std::process::Command::new("xdg-open")
            .arg(parent)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("xdg-open failed: {}", e)))?;
        Ok(format!("已打开所在目录：{}", parent.display()))
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(format!(
            "Opening '{}' in file manager requires Linux desktop",
            path.display()
        )))
    }
}

/// Open a file directly using the desktop default application (`xdg-open`).
pub fn open_path_default(raw_path: &str) -> CoreResult<String> {
    let path = validate_open_path(raw_path)?;

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("xdg-open failed: {}", e)))?;
        Ok(format!("已打开：{}", path.display()))
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(format!(
            "Opening '{}' requires Linux desktop",
            path.display()
        )))
    }
}

/// Grant owner-only execute bit (`u+x`) to a validated `.AppImage` inside `$HOME` or removable media,
/// and optionally launch it immediately.
pub fn make_appimage_executable(raw_path: &str, launch: bool) -> CoreResult<String> {
    let home = resolve_home_dir();
    let canon = validate_chmod_appimage_path(Path::new(raw_path), &home, &[])?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(&canon)?;
        let mut perms = meta.permissions();
        let mode = perms.mode();
        if (mode & 0o100) == 0 {
            perms.set_mode(mode | 0o100);
            std::fs::set_permissions(&canon, perms)?;
        }
        if launch {
            std::process::Command::new(&canon)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| CoreError::CommandFailed(format!("Failed to launch AppImage: {}", e)))?;
            return Ok(format!("已赋予执行权限并启动：{}", canon.display()));
        }
        Ok(format!("已赋予执行权限 (u+x)：{}", canon.display()))
    }

    #[cfg(not(unix))]
    {
        let _ = launch;
        Err(CoreError::UnsupportedPlatform(format!(
            "chmod +x on '{}' requires Linux",
            canon.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn classifies_file_categories_and_friendly_badges() {
        assert_eq!(
            classify_file_category("LinDeck-0.2.0-x86_64.AppImage", false),
            ("appimage".into(), "appimage".into())
        );
        assert_eq!(
            classify_file_category("ER0000.sl2", false),
            ("save".into(), "sl2".into())
        );
        assert_eq!(
            classify_file_category("mod_pack.7z", false),
            ("archive".into(), "7z".into())
        );
        assert_eq!(
            classify_file_category("screenshot.png", false),
            ("image".into(), "png".into())
        );

        let home = PathBuf::from("/home/deck");
        assert_eq!(
            friendly_location_badge(Path::new("/home/deck/Downloads/test.zip"), &home),
            "下载"
        );
        assert_eq!(
            friendly_location_badge(Path::new("/run/media/mmcblk0p1/Games/a.sav"), &home),
            "microSD / 外置盘"
        );
    }

    #[test]
    fn searches_files_filters_categories_and_discovers_steam_game_saves() {
        let root = std::env::temp_dir().join(format!("lindeck_files_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let downloads = home.join("Downloads");
        let lib = home.join(".local/share/Steam");
        let common_elden = lib.join("steamapps/common/ELDEN RING");
        let proton_user = lib.join("steamapps/compatdata/1245620/pfx/drive_c/users/steamuser/Documents");

        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&common_elden).unwrap();
        std::fs::create_dir_all(&proton_user).unwrap();

        let appimg = downloads.join("Tool-x86_64.AppImage");
        std::fs::write(&appimg, vec![1u8; 2048]).unwrap();
        std::fs::write(downloads.join("savegame.sav"), b"save").unwrap();
        std::fs::write(downloads.join("photo.png"), b"png").unwrap();
        std::fs::write(
            lib.join("steamapps/appmanifest_1245620.acf"),
            "\"AppState\" { \"appid\" \"1245620\" \"name\" \"ELDEN RING\" \"installdir\" \"ELDEN RING\" \"SizeOnDisk\" \"68000000000\" }",
        )
        .unwrap();

        // Search AppImages
        let res = search_files_in_roots(
            &[home.clone()],
            &home,
            &FileSearchRequest {
                query: "tool".into(),
                scope: "home".into(),
                category: "appimage".into(),
                include_hidden: false,
                min_size_mb: 0,
                max_results: 50,
            },
        );
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].category, "appimage");
        assert_eq!(res.items[0].location_badge, "下载");

        // Steam game folders mapping (game install dir + Proton fake C: saves)
        let games = discover_steam_game_folders(&[lib.clone()]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].game_name, "ELDEN RING");
        assert!(games[0].install_path.as_deref().unwrap().contains("ELDEN RING"));
        assert!(games[0].proton_drive_c_path.as_deref().unwrap().contains("drive_c"));
        assert!(games[0].proton_saves_path.as_deref().unwrap().contains("steamuser"));

        // Chmod allowlist rejects non-AppImage and outside paths
        assert!(validate_chmod_appimage_path(&appimg, &home, &[]).is_ok());
        assert!(validate_chmod_appimage_path(&downloads.join("savegame.sav"), &home, &[]).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
