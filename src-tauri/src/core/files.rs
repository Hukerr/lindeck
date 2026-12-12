use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use crate::core::steam::{discover_steam_libraries, parse_appmanifest_acf};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const FORBIDDEN_SYSTEM_PREFIXES: &[&str] = &[
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/etc",
    "/boot",
    "/proc",
    "/sys",
    "/dev",
    "/var/lib",
    "/root",
];

const MAX_PREVIEW_BYTES: usize = 65_536;
const MAX_COPY_DEPTH: usize = 64;

/// Build a host `Command` stripped of AppImage-injected library/plugin environment variables
/// (including `QML2_IMPORT_PATH` & `OPENSSL_CONF`) by delegating to `core::host_cmd::host_command`,
/// so KDE Dolphin, `xdg-open`, and launched `.AppImage`s never crash from mismatched bundled libs.
#[cfg(any(unix, test))]
fn clean_host_command(program: &str) -> std::process::Command {
    crate::core::host_cmd::host_command(program)
}

#[cfg(target_os = "linux")]
fn statvfs_path_bytes(path: &Path) -> Option<(u64, u64)> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let cpath = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut buf: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut buf) };
    if rc != 0 {
        return None;
    }
    let frsize = if buf.f_frsize > 0 {
        buf.f_frsize as u64
    } else {
        buf.f_bsize as u64
    };
    let total = (buf.f_blocks as u64).saturating_mul(frsize);
    let avail = (buf.f_bavail as u64).saturating_mul(frsize);
    Some((total, avail))
}

#[cfg(not(target_os = "linux"))]
fn statvfs_path_bytes(_path: &Path) -> Option<(u64, u64)> {
    None
}

// ==================== Existing File Finder Models (Preserved for Compatibility) ====================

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

// ==================== Built-in Windows-Style File Explorer Models ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VirtualDrive {
    pub letter: String,
    pub label: String,
    pub subtitle: String,
    pub path: String,
    /// "ssd" | "microsd" | "usb"
    pub kind: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub usage_pct: f64,
    pub is_removable: bool,
}

impl Default for VirtualDrive {
    fn default() -> Self {
        Self {
            letter: "C:".into(),
            label: "用户主盘 (内置 SSD)".into(),
            subtitle: String::new(),
            path: String::new(),
            kind: "ssd".into(),
            total_bytes: 0,
            used_bytes: 0,
            available_bytes: 0,
            usage_pct: 0.0,
            is_removable: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BreadcrumbSegment {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DirectoryListing {
    pub current_path: String,
    pub display_path: String,
    pub parent_path: Option<String>,
    pub can_go_up: bool,
    pub breadcrumbs: Vec<BreadcrumbSegment>,
    pub entries: Vec<FileEntry>,
    pub folder_count: usize,
    pub file_count: usize,
    pub total_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FileOpResult {
    /// "copy" | "move"
    pub operation: String,
    pub succeeded: Vec<FileEntry>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TrashResult {
    pub trashed_count: usize,
    pub trashed_paths: Vec<String>,
    pub trash_dir: String,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TextFilePreview {
    pub path: String,
    pub name: String,
    pub extension: String,
    pub content: String,
    pub size_bytes: u64,
    pub truncated: bool,
    pub line_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EntryProperties {
    pub name: String,
    pub path: String,
    pub parent_dir: String,
    pub windows_display_path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
    pub category: String,
    pub extension: String,
    pub type_label: String,
    pub size_bytes: u64,
    pub contained_files: usize,
    pub contained_folders: usize,
    pub scan_truncated: bool,
    pub modified_at: String,
    pub created_at: Option<String>,
    pub is_executable: bool,
    pub can_toggle_executable: bool,
    pub permissions_octal: String,
    pub permissions_human: String,
    pub is_archive: bool,
    pub archive_format: Option<String>,
}

// ==================== Classification, Path Helpers & Safety Guards ====================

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
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" | "tgz" | "txz" | "tbz2"
        | "tzst" | "deb" | "rpm" | "flatpakref" => "archive",
        "sav" | "save" | "sl2" | "dat" | "srm" | "state" | "ini" | "cfg" | "conf" | "toml"
        | "json" | "xml" | "vdf" | "acf" | "yaml" | "yml" => "save",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "avif" => "image",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" => "video",
        "pdf" | "txt" | "md" | "log" | "doc" | "docx" | "xls" | "xlsx" | "csv" | "ppt" | "pptx"
        | "epub" => "doc",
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
            "Music" => "音乐".into(),
            "Applications" => "本地应用".into(),
            ".local" => "Steam / 应用数据".into(),
            ".var" => "Flatpak 数据".into(),
            _ => "主目录".into(),
        };
    }
    "系统路径".into()
}

/// Expand leading `~` or `~/` using an explicit home directory without touching filesystem.
fn expand_tilde_path(raw: &str, home_dir: &Path) -> CoreResult<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("Path cannot be empty".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "Control characters are forbidden in file paths".into(),
        ));
    }
    if trimmed == "~" {
        Ok(home_dir.to_path_buf())
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        Ok(home_dir.join(rest))
    } else {
        Ok(PathBuf::from(trimmed))
    }
}

/// Lexically collapse `.` and `..` components so paths like `/usr/../etc/passwd` cannot disguise themselves.
fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    // Do not pop past root
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

fn posix_slash_string(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    if raw.len() > 1 {
        raw.trim_end_matches('/').to_string()
    } else {
        raw
    }
}

fn is_forbidden_system_path_str(posix: &str) -> bool {
    if posix.is_empty() || posix == "/" {
        return true;
    }
    for prefix in FORBIDDEN_SYSTEM_PREFIXES {
        if posix == *prefix || posix.starts_with(&format!("{}/", prefix)) {
            return true;
        }
    }
    false
}

/// Resolve canonical path of an existing path, or canonicalize its nearest existing ancestor + trailing components.
fn canonicalize_best_effort(path: &Path, follow_leaf_symlink: bool) -> PathBuf {
    if follow_leaf_symlink {
        if let Ok(c) = std::fs::canonicalize(path) {
            return c;
        }
    } else if let Ok(meta) = std::fs::symlink_metadata(path) {
        if !meta.file_type().is_symlink() {
            if let Ok(c) = std::fs::canonicalize(path) {
                return c;
            }
        }
    }

    let mut tail = Vec::new();
    let mut cursor = path;
    while let Some(name) = cursor.file_name() {
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            break;
        };
        if let Ok(canon_parent) = std::fs::canonicalize(parent) {
            let mut full = canon_parent;
            for seg in tail.into_iter().rev() {
                full.push(seg);
            }
            return full;
        }
        cursor = parent;
    }
    normalize_lexical_path(path)
}

/// Strictly verify a path is safe for user write/rename/move/delete operations.
///
/// Blocks `/`, `/usr`, `/bin`, `/sbin`, `/lib`, `/lib64`, `/etc`, `/boot`, `/proc`, `/sys`, `/dev`,
/// `/var/lib`, `/root`, and refuses deleting/renaming/moving `$HOME` itself or direct root children
/// when `allow_home_root == false`.
pub fn ensure_user_writable_path(
    raw_path: &str,
    home_dir: &Path,
    allow_home_root: bool,
) -> CoreResult<PathBuf> {
    let expanded = expand_tilde_path(raw_path, home_dir)?;
    let normalized = normalize_lexical_path(&expanded);
    let lexical_str = posix_slash_string(&normalized);

    if is_forbidden_system_path_str(&lexical_str) {
        return Err(CoreError::SecurityViolation(format!(
            "禁止修改受保护的系统路径：{}",
            normalized.display()
        )));
    }

    // Refuse operations targeting direct children of POSIX root `/` (e.g. deleting `/home` or `/tmp`)
    if !allow_home_root {
        if let Some(parent) = normalized.parent() {
            if posix_slash_string(parent) == "/" {
                return Err(CoreError::SecurityViolation(format!(
                    "禁止直接修改根目录下的系统顶层目录：{}",
                    normalized.display()
                )));
            }
        }
    }

    let resolved = canonicalize_best_effort(&normalized, allow_home_root);
    let resolved_str = posix_slash_string(&resolved);
    if is_forbidden_system_path_str(&resolved_str) {
        return Err(CoreError::SecurityViolation(format!(
            "目标指向受保护的系统路径，操作已拦截：{}",
            resolved.display()
        )));
    }

    if !allow_home_root {
        let home_norm = normalize_lexical_path(home_dir);
        let home_canon = std::fs::canonicalize(home_dir).unwrap_or_else(|_| home_norm.clone());
        if normalized == home_norm
            || resolved == home_canon
            || lexical_str == posix_slash_string(&home_norm)
            || resolved_str == posix_slash_string(&home_canon)
        {
            return Err(CoreError::SecurityViolation(
                "禁止删除、移动或重命名用户主目录 ($HOME)".into(),
            ));
        }

        // Prevent deleting or renaming mounted removable drive roots (e.g. /run/media/mmcblk0p1)
        for removable in discover_removable_media_dirs() {
            if resolved == removable || normalized == removable {
                return Err(CoreError::SecurityViolation(format!(
                    "禁止删除或重命名外置存储挂载根目录：{}",
                    resolved.display()
                )));
            }
        }
    }

    Ok(resolved)
}

/// Validate a single file or folder name for mkdir / rename / archive creation (rejects empty, `/`, `\`, `..`, NUL).
pub(crate) fn validate_single_entry_name(name: &str) -> CoreResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("名称不能为空".into()));
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains("..") {
        return Err(CoreError::InvalidInput("名称不能包含相对路径 '..'".into()));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
    {
        return Err(CoreError::InvalidInput(
            "名称不能包含路径分隔符 (/、\\) 或控制字符".into(),
        ));
    }
    if trimmed.len() > 255 {
        return Err(CoreError::InvalidInput("名称过长（上限 255 字节）".into()));
    }
    Ok(trimmed.to_string())
}

/// Validate a file path requested for opening / revealing in the desktop file manager.
pub fn validate_open_path(raw: &str) -> CoreResult<PathBuf> {
    let home = resolve_home_dir();
    let p = expand_tilde_path(raw, &home)?;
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

// ==================== Virtual Drives & Windows Breadcrumbs ====================

/// Pure helper to construct Windows-style virtual drives (`C:` SSD, `D:`/`E:` microSD/USB).
pub fn build_virtual_drives(home_dir: &Path, removable_dirs: &[PathBuf]) -> Vec<VirtualDrive> {
    let mut drives = Vec::new();

    let (home_total, home_avail) = statvfs_path_bytes(home_dir).unwrap_or((0, 0));
    let home_used = home_total.saturating_sub(home_avail);
    let home_pct = if home_total > 0 {
        (((home_used as f64 / home_total as f64) * 100.0).clamp(0.0, 100.0) * 10.0).round() / 10.0
    } else {
        0.0
    };

    drives.push(VirtualDrive {
        letter: "C:".into(),
        label: "用户主盘 (内置 SSD)".into(),
        subtitle: "内置存储 · 相当于 Windows C 盘".into(),
        path: home_dir.to_string_lossy().into_owned(),
        kind: "ssd".into(),
        total_bytes: home_total,
        used_bytes: home_used,
        available_bytes: home_avail,
        usage_pct: home_pct,
        is_removable: false,
    });

    for (idx, rdir) in removable_dirs.iter().enumerate() {
        if idx >= 23 {
            break;
        }
        let letter_char = (b'D' + idx as u8) as char;
        let vol_name = rdir
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("外置卷 {}", idx + 1));
        let is_microsd = vol_name.starts_with("mmcblk")
            || vol_name.to_lowercase().contains("sd")
            || rdir.to_string_lossy().contains("mmcblk");

        let (total, avail) = statvfs_path_bytes(rdir).unwrap_or((0, 0));
        let used = total.saturating_sub(avail);
        let pct = if total > 0 {
            (((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) * 10.0).round() / 10.0
        } else {
            0.0
        };

        drives.push(VirtualDrive {
            letter: format!("{}:", letter_char),
            label: if is_microsd {
                format!("microSD 卡 ({})", vol_name)
            } else {
                format!("外置存储 ({})", vol_name)
            },
            subtitle: if is_microsd {
                "microSD 扩展卡 · 外置盘".into()
            } else {
                "外接 U 盘 / 移动硬盘".into()
            },
            path: rdir.to_string_lossy().into_owned(),
            kind: if is_microsd {
                "microsd".into()
            } else {
                "usb".into()
            },
            total_bytes: total,
            used_bytes: used,
            available_bytes: avail,
            usage_pct: pct,
            is_removable: true,
        });
    }

    drives
}

/// List Windows-style virtual drives (`C:` mapped to `$HOME`, `D:`/`E:` mapped to removable media).
pub fn list_virtual_drives() -> Vec<VirtualDrive> {
    let home = resolve_home_dir();
    let removable = discover_removable_media_dirs();
    build_virtual_drives(&home, &removable)
}

/// Join a single path segment onto `base` while preserving POSIX `/` style even when tested on Windows.
fn join_path_preserving_style(base: &str, seg: &str) -> String {
    if base.starts_with('/') && !base.contains('\\') {
        if base == "/" {
            format!("/{}", seg)
        } else {
            format!("{}/{}", base.trim_end_matches('/'), seg)
        }
    } else {
        PathBuf::from(base)
            .join(seg)
            .to_string_lossy()
            .into_owned()
    }
}

fn friendly_home_child_label(name: &str) -> String {
    match name {
        "Downloads" => "下载".into(),
        "Desktop" => "桌面".into(),
        "Documents" => "文档".into(),
        "Pictures" => "图片".into(),
        "Videos" => "视频".into(),
        "Music" => "音乐".into(),
        "Applications" => "本地软件".into(),
        _ => name.to_string(),
    }
}

/// Translate a Linux path into Windows-style clickable breadcrumb segments.
///
/// Examples:
/// - `/home/deck/Downloads/Mods` -> `[C: 用户主盘, 下载, Mods]`
/// - `/run/media/mmcblk0p1/Games` -> `[D: mmcblk0p1, Games]`
pub fn build_windows_breadcrumbs(
    path: &Path,
    home_dir: &Path,
    drives: &[VirtualDrive],
) -> Vec<BreadcrumbSegment> {
    let norm_path = normalize_lexical_path(path);
    let norm_home = normalize_lexical_path(home_dir);

    // 1. Check removable drives first (longest prefix wins)
    let best_removable = drives
        .iter()
        .filter(|d| d.is_removable && !d.path.is_empty())
        .filter_map(|d| {
            let dp = normalize_lexical_path(Path::new(&d.path));
            let dp_len = dp.as_os_str().len();
            let rel = norm_path.strip_prefix(&dp).ok()?;
            Some((d, dp_len, rel))
        })
        .max_by_key(|(_, dp_len, _)| *dp_len);

    if let Some((drive, _, rel)) = best_removable {
        let short_name = Path::new(&drive.path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| drive.label.clone());
        let mut cur = drive.path.clone();
        let mut out = vec![BreadcrumbSegment {
            label: format!("{} {}", drive.letter, short_name),
            path: cur.clone(),
        }];
        for comp in rel.components() {
            if let Component::Normal(seg) = comp {
                let s = seg.to_string_lossy().into_owned();
                cur = join_path_preserving_style(&cur, &s);
                out.push(BreadcrumbSegment {
                    label: s,
                    path: cur.clone(),
                });
            }
        }
        return out;
    }

    // 2. Check user home drive (`C:`)
    if let Ok(rel) = norm_path.strip_prefix(&norm_home) {
        let home_letter = drives
            .iter()
            .find(|d| !d.is_removable)
            .map(|d| d.letter.as_str())
            .unwrap_or("C:");
        let home_str = home_dir.to_string_lossy().into_owned();
        let mut cur = home_str.clone();
        let mut out = vec![BreadcrumbSegment {
            label: format!("{} 用户主盘", home_letter),
            path: cur.clone(),
        }];
        for (idx, comp) in rel.components().enumerate() {
            if let Component::Normal(seg) = comp {
                let raw_seg = seg.to_string_lossy().into_owned();
                cur = join_path_preserving_style(&cur, &raw_seg);
                let label = if idx == 0 {
                    friendly_home_child_label(&raw_seg)
                } else {
                    raw_seg
                };
                out.push(BreadcrumbSegment {
                    label,
                    path: cur.clone(),
                });
            }
        }
        return out;
    }

    // 3. Fallback for system / external paths (e.g. `/tmp/foo` or `/`)
    let mut out = Vec::new();
    let mut acc = PathBuf::new();
    let is_posix = path.to_string_lossy().starts_with('/') && !path.to_string_lossy().contains('\\');
    let mut posix_cur = String::new();

    for comp in norm_path.components() {
        match comp {
            Component::Prefix(pre) => {
                acc.push(pre.as_os_str());
            }
            Component::RootDir => {
                if is_posix {
                    posix_cur = "/".into();
                    out.push(BreadcrumbSegment {
                        label: "根目录 (/)".into(),
                        path: "/".into(),
                    });
                } else {
                    acc.push(comp.as_os_str());
                    let s = acc.to_string_lossy().into_owned();
                    out.push(BreadcrumbSegment {
                        label: s.clone(),
                        path: s,
                    });
                }
            }
            Component::Normal(seg) => {
                let s = seg.to_string_lossy().into_owned();
                if is_posix {
                    posix_cur = join_path_preserving_style(&posix_cur, &s);
                    out.push(BreadcrumbSegment {
                        label: s,
                        path: posix_cur.clone(),
                    });
                } else {
                    acc.push(seg);
                    out.push(BreadcrumbSegment {
                        label: s,
                        path: acc.to_string_lossy().into_owned(),
                    });
                }
            }
            _ => {}
        }
    }

    if out.is_empty() {
        let fallback = path.to_string_lossy().into_owned();
        out.push(BreadcrumbSegment {
            label: fallback.clone(),
            path: fallback,
        });
    }

    out
}

// ==================== Built-in Directory Listing & File Operations ====================

/// Testable directory lister accepting explicit `home_dir` and `drives`.
pub fn list_directory_contents_with_context(
    raw_path: &str,
    home_dir: &Path,
    drives: &[VirtualDrive],
    include_hidden: bool,
    sort_by: &str,
    sort_desc: bool,
) -> CoreResult<DirectoryListing> {
    let trimmed = raw_path.trim();
    let target = if trimmed.is_empty() {
        home_dir.to_path_buf()
    } else {
        expand_tilde_path(trimmed, home_dir)?
    };

    if !target.exists() {
        return Err(CoreError::NotFound(format!(
            "目录不存在：{}",
            target.display()
        )));
    }
    if !target.is_dir() {
        return Err(CoreError::InvalidInput(format!(
            "目标不是文件夹：{}",
            target.display()
        )));
    }

    let dir = std::fs::canonicalize(&target).unwrap_or(target);
    let home_for_match = std::fs::canonicalize(home_dir).unwrap_or_else(|_| home_dir.to_path_buf());
    let read_iter = std::fs::read_dir(&dir)?;

    let mut entries = Vec::new();
    let mut folder_count = 0usize;
    let mut file_count = 0usize;
    let mut total_size_bytes = 0u64;

    for item in read_iter.flatten() {
        let fname = item.file_name().to_string_lossy().into_owned();
        if !include_hidden && fname.starts_with('.') {
            continue;
        }
        let p = item.path();
        let Ok(sym_meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };

        // Follow valid symlinks gracefully while skipping broken links and ancestor symlink loops
        let meta = if sym_meta.file_type().is_symlink() {
            let Ok(target_meta) = std::fs::metadata(&p) else {
                continue;
            };
            if target_meta.is_dir() {
                let Ok(target_canon) = std::fs::canonicalize(&p) else {
                    continue;
                };
                if dir == target_canon || dir.starts_with(&target_canon) {
                    continue;
                }
            }
            target_meta
        } else {
            sym_meta
        };

        let entry = build_file_entry(&p, &meta, &home_for_match);
        if entry.is_dir {
            folder_count += 1;
        } else {
            file_count += 1;
            total_size_bytes = total_size_bytes.saturating_add(entry.size_bytes);
        }
        entries.push(entry);
    }

    let sort_key = sort_by.trim().to_lowercase();
    entries.sort_by(|a, b| {
        // Folders always come before files (Windows Explorer convention)
        let dir_ord = b.is_dir.cmp(&a.is_dir);
        if dir_ord != std::cmp::Ordering::Equal {
            return dir_ord;
        }
        let inner = match sort_key.as_str() {
            "size" => a
                .size_bytes
                .cmp(&b.size_bytes)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            "modified" => a
                .modified_ts
                .cmp(&b.modified_ts)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            "type" => a
                .extension
                .to_lowercase()
                .cmp(&b.extension.to_lowercase())
                .then_with(|| a.category.cmp(&b.category))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            _ => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name)),
        };
        if sort_desc {
            inner.reverse()
        } else {
            inner
        }
    });

    let parent_path = dir
        .parent()
        .filter(|p| *p != dir.as_path())
        .map(|p| p.to_string_lossy().into_owned());
    let can_go_up = parent_path.is_some();

    let breadcrumbs = build_windows_breadcrumbs(&dir, &home_for_match, drives);
    let display_path = breadcrumbs
        .iter()
        .map(|b| b.label.as_str())
        .collect::<Vec<_>>()
        .join(" › ");

    Ok(DirectoryListing {
        current_path: dir.to_string_lossy().into_owned(),
        display_path,
        parent_path,
        can_go_up,
        breadcrumbs,
        entries,
        folder_count,
        file_count,
        total_size_bytes,
    })
}

/// List immediate folders and files in a directory with Windows-style breadcrumbs and sorting.
pub fn list_directory_contents(
    raw_path: &str,
    include_hidden: bool,
    sort_by: &str,
    sort_desc: bool,
) -> CoreResult<DirectoryListing> {
    let home = resolve_home_dir();
    let removable = discover_removable_media_dirs();
    let drives = build_virtual_drives(&home, &removable);
    list_directory_contents_with_context(raw_path, &home, &drives, include_hidden, sort_by, sort_desc)
}

/// Testable helper for creating a directory inside a validated user-writable parent folder.
pub fn create_directory_in_with_home(
    parent_dir: &str,
    folder_name: &str,
    home_dir: &Path,
) -> CoreResult<FileEntry> {
    let clean_name = validate_single_entry_name(folder_name)?;
    let parent = ensure_user_writable_path(parent_dir, home_dir, true)?;
    if !parent.exists() {
        return Err(CoreError::NotFound(format!(
            "父目录不存在：{}",
            parent.display()
        )));
    }
    if !parent.is_dir() {
        return Err(CoreError::InvalidInput(format!(
            "父路径不是文件夹：{}",
            parent.display()
        )));
    }
    let target = parent.join(&clean_name);
    if target.exists() || std::fs::symlink_metadata(&target).is_ok() {
        return Err(CoreError::InvalidInput(format!(
            "同名文件或文件夹已存在：{}",
            clean_name
        )));
    }
    std::fs::create_dir(&target)?;
    let meta = std::fs::metadata(&target)?;
    Ok(build_file_entry(&target, &meta, home_dir))
}

/// Create a new subfolder inside `parent_dir` with strict name & system-path validation.
pub fn create_directory_in(parent_dir: &str, folder_name: &str) -> CoreResult<FileEntry> {
    let home = resolve_home_dir();
    create_directory_in_with_home(parent_dir, folder_name, &home)
}

fn is_same_filesystem_entry(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// Testable helper for safely renaming a file or folder.
pub fn rename_entry_safe_with_home(
    target_path: &str,
    new_name: &str,
    home_dir: &Path,
) -> CoreResult<FileEntry> {
    let clean_name = validate_single_entry_name(new_name)?;
    let target = ensure_user_writable_path(target_path, home_dir, false)?;
    let target_meta = std::fs::symlink_metadata(&target).map_err(|_| {
        CoreError::NotFound(format!(
            "要重命名的目标不存在：{}",
            target.display()
        ))
    })?;
    let parent = target.parent().ok_or_else(|| {
        CoreError::SecurityViolation("无法确定父目录，已拒绝重命名".into())
    })?;
    let dest = parent.join(&clean_name);
    ensure_user_writable_path(&dest.to_string_lossy(), home_dir, false)?;

    if dest == target {
        return Ok(build_file_entry(&target, &target_meta, home_dir));
    }

    // Only allow case-only renames when `target` and `dest` are the exact same inode (e.g. FAT/exFAT);
    // on case-sensitive filesystems (ext4/btrfs), refuse clobbering a distinct file!
    let same_name_ci = target
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case(&clean_name))
        .unwrap_or(false);
    if let Ok(dest_meta) = std::fs::symlink_metadata(&dest) {
        if !(same_name_ci && is_same_filesystem_entry(&target_meta, &dest_meta)) {
            return Err(CoreError::InvalidInput(format!(
                "目标名称已存在：{}",
                clean_name
            )));
        }
    }

    std::fs::rename(&target, &dest)?;
    let meta = std::fs::symlink_metadata(&dest).and_then(|sym| {
        if sym.file_type().is_symlink() {
            Ok(sym)
        } else {
            Ok(std::fs::metadata(&dest).unwrap_or(sym))
        }
    })?;
    Ok(build_file_entry(&dest, &meta, home_dir))
}

/// Rename a file or folder safely within its parent directory.
pub fn rename_entry_safe(target_path: &str, new_name: &str) -> CoreResult<FileEntry> {
    let home = resolve_home_dir();
    rename_entry_safe_with_home(target_path, new_name, &home)
}

/// Split filename into `(stem, ext_with_dot)` for Windows-style collision naming `file (1).ext`.
fn split_collision_name(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return (name.to_string(), String::new());
    }
    // Preserve dotfiles without extension like `.bashrc`
    if let Some(dot_idx) = name.rfind('.') {
        if dot_idx > 0 && dot_idx + 1 < name.len() {
            return (name[..dot_idx].to_string(), name[dot_idx..].to_string());
        }
    }
    (name.to_string(), String::new())
}

fn resolve_non_colliding_path(dest_dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let direct = dest_dir.join(name);
    if !direct.exists() && std::fs::symlink_metadata(&direct).is_err() {
        return direct;
    }
    let (stem, ext) = split_collision_name(name, is_dir);
    for n in 1..=9999usize {
        let candidate = dest_dir.join(format!("{} ({}){}", stem, n, ext));
        if !candidate.exists() && std::fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    dest_dir.join(format!("{} ({}){}", stem, Utc::now().timestamp(), ext))
}

fn is_cross_device_error(err: &std::io::Error) -> bool {
    if err.kind() == std::io::ErrorKind::CrossesDevices {
        return true;
    }
    #[cfg(unix)]
    {
        if err.raw_os_error() == Some(libc::EXDEV) {
            return true;
        }
    }
    false
}

fn cleanup_partial_target(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        let _ = std::fs::remove_file(path);
    } else {
        let _ = std::fs::remove_dir_all(path);
    }
}

/// Recursively copy a regular file or directory tree.
/// When `preserve_symlinks` is `true` (cross-device move/trash), symlinks are recreated as symlinks
/// instead of being skipped or dereferenced.
fn copy_entry_recursive(
    src: &Path,
    dst: &Path,
    depth: usize,
    preserve_symlinks: bool,
) -> CoreResult<u64> {
    if depth > MAX_COPY_DEPTH {
        return Err(CoreError::InvalidInput("目录嵌套层数过深，已中止复制".into()));
    }
    let meta = std::fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        if preserve_symlinks {
            #[cfg(unix)]
            {
                let link_target = std::fs::read_link(src)?;
                std::os::unix::fs::symlink(&link_target, dst)?;
                return Ok(0);
            }
            #[cfg(not(unix))]
            {
                return Ok(0);
            }
        }
        // Regular copy does not duplicate symlinks to prevent symlink loops/escapes
        return Ok(0);
    }
    if meta.is_file() {
        let bytes = std::fs::copy(src, dst)?;
        return Ok(bytes);
    }
    if meta.is_dir() {
        std::fs::create_dir_all(dst)?;
        let mut total = 0u64;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            total = total.saturating_add(copy_entry_recursive(
                &child_src,
                &child_dst,
                depth + 1,
                preserve_symlinks,
            )?);
        }
        return Ok(total);
    }
    Ok(0)
}

fn move_with_cross_device_fallback<F>(
    src: &Path,
    target: &Path,
    is_real_dir: bool,
    size_est: u64,
    rename_fn: F,
) -> CoreResult<u64>
where
    F: FnOnce(&Path, &Path) -> std::io::Result<()>,
{
    match rename_fn(src, target) {
        Ok(()) => Ok(size_est),
        Err(e) if is_cross_device_error(&e) => {
            // Cross-filesystem move fallback (e.g. SSD <-> microSD): copy (preserving symlinks) + remove
            let copied = match copy_entry_recursive(src, target, 0, true) {
                Ok(n) => n,
                Err(ce) => {
                    cleanup_partial_target(target);
                    return Err(ce);
                }
            };
            let rm_res = if is_real_dir {
                std::fs::remove_dir_all(src)
            } else {
                std::fs::remove_file(src)
            };
            if let Err(re) = rm_res {
                cleanup_partial_target(target);
                return Err(CoreError::Io(re));
            }
            Ok(copied)
        }
        Err(e) => Err(CoreError::Io(e)),
    }
}

fn dir_size_quick(path: &Path, depth: usize) -> u64 {
    if depth > MAX_COPY_DEPTH {
        return 0;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if meta.is_dir() {
        let Ok(rd) = std::fs::read_dir(path) else {
            return 0;
        };
        let mut total = 0u64;
        for e in rd.flatten() {
            total = total.saturating_add(dir_size_quick(&e.path(), depth + 1));
        }
        return total;
    }
    0
}

/// Testable helper for copy/move with collision renaming, cross-FS fallback, and self-move guard.
pub fn copy_or_move_entries_with_home(
    sources: &[String],
    dest_dir: &str,
    is_move: bool,
    home_dir: &Path,
) -> CoreResult<FileOpResult> {
    if sources.is_empty() {
        return Err(CoreError::InvalidInput("未选择任何源文件或文件夹".into()));
    }

    let dest = ensure_user_writable_path(dest_dir, home_dir, true)?;
    if !dest.exists() || !dest.is_dir() {
        return Err(CoreError::NotFound(format!(
            "目标文件夹不存在：{}",
            dest.display()
        )));
    }
    let dest_canon = std::fs::canonicalize(&dest).unwrap_or(dest);

    let mut validated_sources = Vec::with_capacity(sources.len());
    for raw_src in sources {
        let src_path = if is_move {
            // ensure_user_writable_path with allow_home_root=false canonicalizes parent() ONLY,
            // never dereferencing a leaf symlink.
            ensure_user_writable_path(raw_src, home_dir, false)?
        } else {
            let expanded = expand_tilde_path(raw_src, home_dir)?;
            let norm = normalize_lexical_path(&expanded);
            if !norm.exists() && std::fs::symlink_metadata(&norm).is_err() {
                return Err(CoreError::NotFound(format!(
                    "源文件不存在：{}",
                    norm.display()
                )));
            }
            let norm_meta = std::fs::symlink_metadata(&norm).map_err(|_| {
                CoreError::NotFound(format!("源文件不存在：{}", norm.display()))
            })?;
            if norm_meta.file_type().is_symlink() {
                canonicalize_best_effort(&norm, false)
            } else {
                std::fs::canonicalize(&norm).unwrap_or(norm)
            }
        };

        let meta = std::fs::symlink_metadata(&src_path).map_err(|_| {
            CoreError::NotFound(format!("源文件不存在：{}", src_path.display()))
        })?;
        let is_symlink = meta.file_type().is_symlink();
        let is_real_dir = !is_symlink && meta.is_dir();

        // When moving a leaf symlink, NEVER call fs::canonicalize(&src_path) on the leaf!
        let src_effective = if is_move || is_symlink {
            src_path.clone()
        } else {
            std::fs::canonicalize(&src_path).unwrap_or_else(|_| src_path.clone())
        };

        // Block copying or moving a real directory into itself or any of its descendants
        if is_real_dir
            && (dest_canon == src_effective || dest_canon.starts_with(&src_effective))
        {
            return Err(CoreError::InvalidInput(format!(
                "不能将文件夹「{}」{}到自身或其子目录中",
                src_effective
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| src_effective.display().to_string()),
                if is_move { "移动" } else { "复制" }
            )));
        }

        validated_sources.push((src_effective, meta, is_real_dir));
    }

    let mut res = FileOpResult {
        operation: if is_move { "move".into() } else { "copy".into() },
        succeeded: Vec::new(),
        skipped: Vec::new(),
        errors: Vec::new(),
        total_bytes: 0,
    };

    for (src, meta, is_real_dir) in validated_sources {
        let Some(fname) = src.file_name().map(|s| s.to_string_lossy().into_owned()) else {
            res.errors.push(format!("无效路径：{}", src.display()));
            continue;
        };

        // Moving into the exact same parent directory is a clean no-op
        if is_move {
            if let Some(src_parent) = src.parent() {
                let src_parent_canon =
                    std::fs::canonicalize(src_parent).unwrap_or_else(|_| src_parent.to_path_buf());
                if src_parent_canon == dest_canon {
                    res.skipped.push(fname);
                    continue;
                }
            }
        }

        let target = resolve_non_colliding_path(&dest_canon, &fname, is_real_dir);
        let op_res: CoreResult<u64> = if is_move {
            let size_est = if is_real_dir {
                dir_size_quick(&src, 0)
            } else if meta.file_type().is_symlink() {
                0
            } else {
                meta.len()
            };
            move_with_cross_device_fallback(&src, &target, is_real_dir, size_est, |s, d| {
                std::fs::rename(s, d)
            })
        } else {
            copy_entry_recursive(&src, &target, 0, false).map_err(|e| {
                cleanup_partial_target(&target);
                e
            })
        };

        match op_res {
            Ok(bytes) => {
                res.total_bytes = res.total_bytes.saturating_add(bytes);
                if let Ok(sym_meta) = std::fs::symlink_metadata(&target) {
                    let entry_meta = if sym_meta.file_type().is_symlink() {
                        sym_meta
                    } else {
                        std::fs::metadata(&target).unwrap_or(sym_meta)
                    };
                    res.succeeded.push(build_file_entry(&target, &entry_meta, home_dir));
                }
            }
            Err(e) => {
                res.errors.push(format!("{}：{}", fname, e));
            }
        }
    }

    Ok(res)
}

/// Copy or move files & directories into `dest_dir`.
/// Supports recursive folders, cross-filesystem moves (SSD <-> microSD), automatic collision
/// renaming (`file (1).ext`), and blocks self/descendant moves.
pub fn copy_or_move_entries(
    sources: &[String],
    dest_dir: &str,
    is_move: bool,
) -> CoreResult<FileOpResult> {
    let home = resolve_home_dir();
    copy_or_move_entries_with_home(sources, dest_dir, is_move, &home)
}

/// Percent-encode a path string per Freedesktop XDG Trash specification (RFC 3986 unreserved + `/`).
fn xdg_trash_encode_path(path_str: &str) -> String {
    let mut out = String::with_capacity(path_str.len() + 16);
    for &b in path_str.as_bytes() {
        let is_safe = b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~');
        if is_safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Allocate a unique filename inside `trash/files` and its matching `.trashinfo` file atomically.
fn reserve_trash_slot(
    trash_files: &Path,
    trash_info: &Path,
    orig_name: &str,
    is_dir: bool,
    info_content: &str,
) -> CoreResult<(PathBuf, PathBuf)> {
    let (stem, ext) = split_collision_name(orig_name, is_dir);
    for attempt in 0..=9999usize {
        let candidate_name = if attempt == 0 {
            orig_name.to_string()
        } else {
            format!("{} ({}){}", stem, attempt, ext)
        };
        let dest_file = trash_files.join(&candidate_name);
        let info_file = trash_info.join(format!("{}.trashinfo", candidate_name));

        if dest_file.exists() || std::fs::symlink_metadata(&dest_file).is_ok() {
            continue;
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_file)
        {
            Ok(mut f) => {
                f.write_all(info_content.as_bytes())?;
                return Ok((dest_file, info_file));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(CoreError::Io(e)),
        }
    }
    Err(CoreError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "无法在回收站中分配唯一文件名",
    )))
}

/// Testable helper for moving files/folders safely into a Freedesktop XDG Trash directory.
pub fn trash_entries_with_roots(
    paths: &[String],
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
) -> CoreResult<TrashResult> {
    if paths.is_empty() {
        return Err(CoreError::InvalidInput("未选择要移入回收站的项目".into()));
    }

    let trash_root = match xdg_data_home {
        Some(xdg) if !xdg.as_os_str().is_empty() => xdg.join("Trash"),
        _ => home_dir.join(".local/share/Trash"),
    };
    let trash_files = trash_root.join("files");
    let trash_info = trash_root.join("info");
    std::fs::create_dir_all(&trash_files)?;
    std::fs::create_dir_all(&trash_info)?;
    let trash_canon = std::fs::canonicalize(&trash_root).unwrap_or_else(|_| trash_root.clone());

    // Validate EVERY requested path upfront before touching disk
    let mut validated = Vec::with_capacity(paths.len());
    for raw in paths {
        let target = ensure_user_writable_path(raw, home_dir, false)?;
        let meta = std::fs::symlink_metadata(&target).map_err(|_| {
            CoreError::NotFound(format!("找不到要删除的项目：{}", target.display()))
        })?;
        if target == trash_canon || trash_canon.starts_with(&target) {
            return Err(CoreError::SecurityViolation(
                "禁止将回收站本身或其上级目录移入回收站".into(),
            ));
        }
        validated.push((target, meta));
    }

    let mut result = TrashResult {
        trashed_count: 0,
        trashed_paths: Vec::new(),
        trash_dir: trash_root.to_string_lossy().into_owned(),
        errors: Vec::new(),
    };

    for (target, meta) in validated {
        let Some(orig_name) = target.file_name().map(|s| s.to_string_lossy().into_owned()) else {
            result
                .errors
                .push(format!("无效路径：{}", target.display()));
            continue;
        };

        let deletion_date = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let encoded_path = xdg_trash_encode_path(&target.to_string_lossy());
        let info_content = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            encoded_path, deletion_date
        );

        let is_real_dir = !meta.file_type().is_symlink() && meta.is_dir();
        let (dest_file, info_file) =
            reserve_trash_slot(&trash_files, &trash_info, &orig_name, is_real_dir, &info_content)?;

        let moved = move_with_cross_device_fallback(&target, &dest_file, is_real_dir, 0, |s, d| {
            std::fs::rename(s, d)
        })
        .map(|_| ());

        match moved {
            Ok(()) => {
                result.trashed_count += 1;
                result
                    .trashed_paths
                    .push(target.to_string_lossy().into_owned());
            }
            Err(e) => {
                // Clean up orphaned .trashinfo & partial target on failure
                cleanup_partial_target(&dest_file);
                let _ = std::fs::remove_file(&info_file);
                result.errors.push(format!("{}：{}", orig_name, e));
            }
        }
    }

    Ok(result)
}

/// Move files or folders safely to the Freedesktop XDG Trash (like Windows Recycle Bin).
pub fn trash_entries_safe(paths: &[String]) -> CoreResult<TrashResult> {
    let home = resolve_home_dir();
    let xdg_owned = std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    trash_entries_with_roots(paths, &home, xdg_owned.as_deref())
}

fn is_previewable_text_filename(name: &str) -> (bool, String) {
    let lower = name.to_lowercase();
    if matches!(
        lower.as_str(),
        "readme"
            | "license"
            | "makefile"
            | "dockerfile"
            | ".bashrc"
            | ".profile"
            | ".zshrc"
            | ".bash_profile"
            | ".gitconfig"
    ) {
        return (true, "txt".into());
    }
    let ext = Path::new(&lower)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();

    let allowed = matches!(
        ext.as_str(),
        "txt"
            | "ini"
            | "cfg"
            | "conf"
            | "json"
            | "toml"
            | "md"
            | "markdown"
            | "log"
            | "sh"
            | "bash"
            | "zsh"
            | "desktop"
            | "vdf"
            | "acf"
            | "yaml"
            | "yml"
            | "xml"
            | "csv"
            | "env"
            | "properties"
            | "service"
            | "rules"
            | "list"
            | "rc"
    );
    (allowed, ext)
}

fn looks_like_binary(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    if bytes.contains(&0u8) {
        return true;
    }
    let control_count = bytes
        .iter()
        .filter(|&&b| b < 0x09 || (b > 0x0d && b < 0x20))
        .count();
    control_count.saturating_mul(100) > bytes.len().saturating_mul(15)
}

/// Safely read up to 64 KB UTF-8 lossy preview of a text/config file, rejecting binary files cleanly.
pub fn read_text_file_preview(raw_path: &str, max_bytes: usize) -> CoreResult<TextFilePreview> {
    let path = validate_open_path(raw_path)?;
    let meta = std::fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(CoreError::InvalidInput("仅支持预览普通文本文件，无法预览文件夹".into()));
    }

    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let (allowed, extension) = is_previewable_text_filename(&name);
    if !allowed {
        return Err(CoreError::InvalidInput(
            "不支持该文件格式的文本预览（仅支持 .txt/.ini/.cfg/.json/.toml/.md/.log/.sh/.desktop/.vdf/.acf/.yaml/.yml/.xml 等文本与配置文件）"
                .into(),
        ));
    }

    let limit = if max_bytes == 0 {
        MAX_PREVIEW_BYTES
    } else {
        max_bytes.clamp(512, MAX_PREVIEW_BYTES)
    };

    let file = std::fs::File::open(&path)?;
    let mut buf = Vec::with_capacity(limit.min(meta.len() as usize) + 1);
    file.take((limit + 1) as u64).read_to_end(&mut buf)?;

    let truncated = buf.len() > limit;
    if truncated {
        buf.truncate(limit);
    }

    if looks_like_binary(&buf) {
        return Err(CoreError::InvalidInput(
            "检测到二进制内容，已拒绝以纯文本预览".into(),
        ));
    }

    let content = String::from_utf8_lossy(&buf).into_owned();
    let line_count = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };

    Ok(TextFilePreview {
        path: path.to_string_lossy().into_owned(),
        name,
        extension,
        content,
        size_bytes: meta.len(),
        truncated,
        line_count,
    })
}

fn format_unix_mode_strings(mode: u32) -> (String, String) {
    let perm = mode & 0o777;
    let octal = format!("{:04o}", perm);
    let mut human = String::with_capacity(9);
    for shift in [6, 3, 0] {
        let bits = (perm >> shift) & 0o7;
        human.push(if bits & 4 != 0 { 'r' } else { '-' });
        human.push(if bits & 2 != 0 { 'w' } else { '-' });
        human.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    (octal, human)
}

fn scan_dir_properties(
    dir: &Path,
    depth: usize,
    total_bytes: &mut u64,
    files: &mut usize,
    folders: &mut usize,
    visited: &mut usize,
    truncated: &mut bool,
) {
    const MAX_PROP_ENTRIES: usize = 25_000;
    const MAX_PROP_DEPTH: usize = 24;
    if depth > MAX_PROP_DEPTH || *visited >= MAX_PROP_ENTRIES {
        *truncated = true;
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if *visited >= MAX_PROP_ENTRIES {
            *truncated = true;
            return;
        }
        *visited += 1;
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            *files += 1;
            continue;
        }
        if meta.is_dir() {
            *folders += 1;
            scan_dir_properties(&p, depth + 1, total_bytes, files, folders, visited, truncated);
        } else {
            *files += 1;
            *total_bytes = total_bytes.saturating_add(meta.len());
        }
    }
}

/// Inspect Windows-style properties for a file or folder (including real computed folder size,
/// virtual Windows display path, permissions, archive format, and executable flag).
pub fn get_entry_properties_with_home(raw_path: &str, home_dir: &Path) -> CoreResult<EntryProperties> {
    let p = expand_tilde_path(raw_path, home_dir)?;
    let sym_meta = std::fs::symlink_metadata(&p)
        .map_err(|_| CoreError::NotFound(format!("找不到项目：{}", p.display())))?;
    let is_symlink = sym_meta.file_type().is_symlink();
    let symlink_target = if is_symlink {
        std::fs::read_link(&p)
            .ok()
            .map(|t| t.to_string_lossy().into_owned())
    } else {
        None
    };

    let meta = std::fs::metadata(&p).unwrap_or(sym_meta);
    let is_dir = meta.is_dir();
    let name = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned());
    let parent_dir = p
        .parent()
        .map(|pp| pp.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".into());

    let (category, extension) = classify_file_category(&name, is_dir);
    let archive_fmt = if !is_dir {
        crate::core::archive::detect_archive_format(&name).map(|f| f.label().to_string())
    } else {
        None
    };

    let type_label = if is_dir {
        "文件夹".to_string()
    } else if let Some(ref fmt) = archive_fmt {
        format!("{} 压缩包", fmt)
    } else if category == "appimage" {
        "AppImage 便携程序".to_string()
    } else if !extension.is_empty() {
        format!("{} 文件", extension.to_uppercase())
    } else {
        "文件".to_string()
    };

    let (size_bytes, contained_files, contained_folders, scan_truncated) = if is_dir && !is_symlink {
        let mut total = 0u64;
        let mut files = 0usize;
        let mut folders = 0usize;
        let mut visited = 0usize;
        let mut truncated = false;
        scan_dir_properties(
            &p,
            0,
            &mut total,
            &mut files,
            &mut folders,
            &mut visited,
            &mut truncated,
        );
        (total, files, folders, truncated)
    } else {
        (if is_dir { 0 } else { meta.len() }, 0, 0, false)
    };

    let modified_at = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| DateTime::<Utc>::from_timestamp(d.as_secs() as i64, 0))
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default();

    let created_at = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| DateTime::<Utc>::from_timestamp(d.as_secs() as i64, 0))
        .map(|dt| dt.to_rfc3339());

    let (is_executable, permissions_octal, permissions_human) = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode();
            let (oct, hum) = format_unix_mode_strings(mode);
            ((mode & 0o111) != 0, oct, hum)
        }
        #[cfg(not(unix))]
        {
            let _ = format_unix_mode_strings;
            (false, "0644".to_string(), "rw-r--r--".to_string())
        }
    };

    let drives = build_virtual_drives(home_dir, &discover_removable_media_dirs());
    let crumbs = build_windows_breadcrumbs(&p, home_dir, &drives);
    let windows_display_path = crumbs
        .iter()
        .map(|c| c.label.as_str())
        .collect::<Vec<_>>()
        .join(" › ");

    let can_toggle_executable = !is_dir
        && !is_symlink
        && matches!(
            category.as_str(),
            "appimage" | "executable"
        );

    Ok(EntryProperties {
        name,
        path: p.to_string_lossy().into_owned(),
        parent_dir,
        windows_display_path,
        is_dir,
        is_symlink,
        symlink_target,
        category,
        extension,
        type_label,
        size_bytes,
        contained_files,
        contained_folders,
        scan_truncated,
        modified_at,
        created_at,
        is_executable,
        can_toggle_executable,
        permissions_octal,
        permissions_human,
        is_archive: archive_fmt.is_some(),
        archive_format: archive_fmt,
    })
}

pub fn get_entry_properties(raw_path: &str) -> CoreResult<EntryProperties> {
    let home = resolve_home_dir();
    get_entry_properties_with_home(raw_path, &home)
}

/// Safely toggle owner executable permission (`u+x` / `u-x`) on a user-writable real file
/// (used in the Properties dialog for `.AppImage` / `.sh` scripts).
pub fn set_entry_executable(raw_path: &str, executable: bool) -> CoreResult<EntryProperties> {
    let home = resolve_home_dir();
    let target = ensure_user_writable_path(raw_path, &home, false)?;
    let meta = std::fs::symlink_metadata(&target)
        .map_err(|_| CoreError::NotFound(format!("找不到文件：{}", target.display())))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "仅允许修改普通真实文件的可执行权限".into(),
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = meta.permissions();
        let mode = perms.mode();
        let next_mode = if executable {
            mode | 0o100
        } else {
            mode & !0o111
        };
        perms.set_mode(next_mode);
        std::fs::set_permissions(&target, perms)?;
    }

    #[cfg(not(unix))]
    {
        let _ = executable;
    }

    get_entry_properties_with_home(&target.to_string_lossy(), &home)
}

// ==================== Quick Places, Steam Game Folders & Search ====================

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
        (
            "pictures",
            "图片",
            "相当于 Windows 的「图片」",
            home_dir.join("Pictures"),
            "pictures",
            "屏幕截图与本地图片目录",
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

    let mut by_appid: HashMap<u64, SteamGameFolders> = HashMap::new();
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

            let cand = SteamGameFolders {
                appid: m.appid,
                game_name: m.name,
                library_path: lib_str.clone(),
                is_removable_lib: is_sd,
                install_path,
                proton_drive_c_path: drive_c.map(|p| p.to_string_lossy().into_owned()),
                proton_saves_path: saves_path,
                size_on_disk: m.size_on_disk,
            };

            match by_appid.get(&m.appid) {
                Some(existing) => {
                    let cand_rank = (
                        cand.install_path.is_some(),
                        cand.size_on_disk,
                        !cand.is_removable_lib,
                    );
                    let existing_rank = (
                        existing.install_path.is_some(),
                        existing.size_on_disk,
                        !existing.is_removable_lib,
                    );
                    if cand_rank > existing_rank {
                        by_appid.insert(m.appid, cand);
                    }
                }
                None => {
                    by_appid.insert(m.appid, cand);
                }
            }
        }
    }

    let mut games: Vec<SteamGameFolders> = by_appid.into_values().collect();
    games.sort_by(|a, b| b.size_on_disk.cmp(&a.size_on_disk).then_with(|| a.appid.cmp(&b.appid)));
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

// ==================== Host Integration (AppImage-Safe Clean Environment) ====================

/// Open a folder or reveal/highlight a file in KDE Dolphin (like Windows `explorer /select,`).
/// Uses a cleaned host environment so running inside an AppImage never crashes Dolphin/xdg-open.
pub fn reveal_path_in_file_manager(raw_path: &str) -> CoreResult<String> {
    let path = validate_open_path(raw_path)?;

    #[cfg(target_os = "linux")]
    {
        if path.is_dir() {
            clean_host_command("xdg-open")
                .arg(&path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| CoreError::CommandFailed(format!("xdg-open failed: {}", e)))?;
            return Ok(format!("已打开文件夹：{}", path.display()));
        }

        // On SteamOS / KDE Plasma, `dolphin --select <file>` highlights the exact file!
        let dolphin_try = clean_host_command("dolphin")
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
        clean_host_command("xdg-open")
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

/// Open a file directly using the desktop default application (`xdg-open`) with clean host env.
pub fn open_path_default(raw_path: &str) -> CoreResult<String> {
    let path = validate_open_path(raw_path)?;

    #[cfg(target_os = "linux")]
    {
        clean_host_command("xdg-open")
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
/// and optionally launch it immediately with a clean host environment.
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
            clean_host_command(&canon.to_string_lossy())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| {
                    CoreError::CommandFailed(format!("Failed to launch AppImage: {}", e))
                })?;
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

// ==================== Comprehensive Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn clean_host_command_strips_appimage_env_vars() {
        let cmd = clean_host_command("dolphin");
        let envs: HashMap<_, _> = cmd.get_envs().collect();
        for key in crate::core::host_cmd::SANITIZED_ENV_VARS {
            let entry = envs.get(std::ffi::OsStr::new(key));
            assert!(
                entry.is_some(),
                "expected clean_host_command to explicitly handle {}",
                key
            );
        }
        assert!(envs.contains_key(std::ffi::OsStr::new("QML2_IMPORT_PATH")));
        assert!(envs.contains_key(std::ffi::OsStr::new("OPENSSL_CONF")));
    }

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
    fn builds_virtual_drives_and_windows_breadcrumbs() {
        let home = PathBuf::from("/home/deck");
        let removable = vec![
            PathBuf::from("/run/media/mmcblk0p1"),
            PathBuf::from("/run/media/deck/USB_BACKUP"),
        ];
        let drives = build_virtual_drives(&home, &removable);
        assert_eq!(drives.len(), 3);
        assert_eq!(drives[0].letter, "C:");
        assert!(!drives[0].is_removable);
        assert_eq!(drives[0].kind, "ssd");
        assert_eq!(drives[1].letter, "D:");
        assert!(drives[1].is_removable);
        assert_eq!(drives[1].kind, "microsd");
        assert_eq!(drives[2].letter, "E:");
        assert!(drives[2].is_removable);
        assert_eq!(drives[2].kind, "usb");

        let home_crumbs = build_windows_breadcrumbs(
            Path::new("/home/deck/Downloads/Mods"),
            &home,
            &drives,
        );
        assert_eq!(
            home_crumbs
                .iter()
                .map(|c| c.label.as_str())
                .collect::<Vec<_>>(),
            vec!["C: 用户主盘", "下载", "Mods"]
        );
        assert_eq!(home_crumbs[1].path, "/home/deck/Downloads");
        assert_eq!(home_crumbs[2].path, "/home/deck/Downloads/Mods");

        let sd_crumbs = build_windows_breadcrumbs(
            Path::new("/run/media/mmcblk0p1/Games"),
            &home,
            &drives,
        );
        assert_eq!(
            sd_crumbs
                .iter()
                .map(|c| c.label.as_str())
                .collect::<Vec<_>>(),
            vec!["D: mmcblk0p1", "Games"]
        );
        assert_eq!(sd_crumbs[0].path, "/run/media/mmcblk0p1");
        assert_eq!(sd_crumbs[1].path, "/run/media/mmcblk0p1/Games");
    }

    #[test]
    fn lists_directory_with_folders_first_sorting_and_hidden_filter() {
        let root = std::env::temp_dir().join(format!("lindeck_list_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let work = home.join("Downloads");
        std::fs::create_dir_all(work.join("ZetaFolder")).unwrap();
        std::fs::create_dir_all(work.join("AlphaFolder")).unwrap();
        std::fs::create_dir_all(work.join(".hidden_dir")).unwrap();
        std::fs::write(work.join("small.txt"), b"hi").unwrap();
        std::fs::write(work.join("big.zip"), vec![0u8; 4096]).unwrap();
        std::fs::write(work.join(".secret"), b"hidden").unwrap();

        let drives = build_virtual_drives(&home, &[]);

        // Hidden excluded, sorted by name ascending (folders first)
        let listing = list_directory_contents_with_context(
            &work.to_string_lossy(),
            &home,
            &drives,
            false,
            "name",
            false,
        )
        .unwrap();
        assert_eq!(listing.folder_count, 2);
        assert_eq!(listing.file_count, 2);
        assert_eq!(listing.total_size_bytes, 4098);
        assert!(listing.can_go_up);
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["AlphaFolder", "ZetaFolder", "big.zip", "small.txt"]);

        // Hidden included, sorted by size descending (folders still first!)
        let listing_size_desc = list_directory_contents_with_context(
            &work.to_string_lossy(),
            &home,
            &drives,
            true,
            "size",
            true,
        )
        .unwrap();
        assert_eq!(listing_size_desc.folder_count, 3);
        assert_eq!(listing_size_desc.file_count, 3);
        assert!(listing_size_desc.entries[0].is_dir);
        assert!(listing_size_desc.entries[2].is_dir);
        assert!(!listing_size_desc.entries[3].is_dir);
        assert_eq!(listing_size_desc.entries[3].name, "big.zip");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mkdir_rename_copy_move_collision_and_self_move_guard() {
        let root = std::env::temp_dir().join(format!("lindeck_ops_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let work = home.join("Downloads");
        std::fs::create_dir_all(&work).unwrap();

        // mkdir valid + invalid names
        let created = create_directory_in_with_home(&work.to_string_lossy(), "Mods", &home).unwrap();
        assert!(created.is_dir);
        assert_eq!(created.name, "Mods");
        assert!(create_directory_in_with_home(&work.to_string_lossy(), "", &home).is_err());
        assert!(create_directory_in_with_home(&work.to_string_lossy(), "a/b", &home).is_err());
        assert!(create_directory_in_with_home(&work.to_string_lossy(), "a\\b", &home).is_err());
        assert!(create_directory_in_with_home(&work.to_string_lossy(), "..", &home).is_err());
        assert!(create_directory_in_with_home(&work.to_string_lossy(), "x\0y", &home).is_err());

        // rename file & reject duplicate / bad names
        let note = work.join("note.txt");
        std::fs::write(&note, b"hello deck").unwrap();
        let renamed =
            rename_entry_safe_with_home(&note.to_string_lossy(), "guide.txt", &home).unwrap();
        assert_eq!(renamed.name, "guide.txt");
        assert!(!note.exists());
        assert!(Path::new(&renamed.path).exists());

        // copy file twice into Mods -> collision auto-rename `guide (1).txt`
        let mods_dir = work.join("Mods");
        let cp1 = copy_or_move_entries_with_home(
            &[renamed.path.clone()],
            &mods_dir.to_string_lossy(),
            false,
            &home,
        )
        .unwrap();
        assert_eq!(cp1.succeeded.len(), 1);
        assert_eq!(cp1.succeeded[0].name, "guide.txt");

        let cp2 = copy_or_move_entries_with_home(
            &[renamed.path.clone()],
            &mods_dir.to_string_lossy(),
            false,
            &home,
        )
        .unwrap();
        assert_eq!(cp2.succeeded.len(), 1);
        assert_eq!(cp2.succeeded[0].name, "guide (1).txt");

        // Block moving a folder into itself or a child directory
        let nested = mods_dir.join("Nested");
        std::fs::create_dir_all(&nested).unwrap();
        assert!(copy_or_move_entries_with_home(
            &[mods_dir.to_string_lossy().into_owned()],
            &mods_dir.to_string_lossy(),
            true,
            &home,
        )
        .is_err());
        assert!(copy_or_move_entries_with_home(
            &[mods_dir.to_string_lossy().into_owned()],
            &nested.to_string_lossy(),
            true,
            &home,
        )
        .is_err());

        // Move folder cleanly into a sibling target
        let dest_archive = work.join("Archive");
        std::fs::create_dir_all(&dest_archive).unwrap();
        let mv = copy_or_move_entries_with_home(
            &[mods_dir.to_string_lossy().into_owned()],
            &dest_archive.to_string_lossy(),
            true,
            &home,
        )
        .unwrap();
        assert_eq!(mv.succeeded.len(), 1);
        assert!(!mods_dir.exists());
        assert!(dest_archive.join("Mods/guide (1).txt").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_writes_compliant_xdg_trashinfo_and_moves_files() {
        let root = std::env::temp_dir().join(format!("lindeck_trash_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let xdg_data = root.join("xdg_data");
        let downloads = home.join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();

        let target = downloads.join("My Save File.ini");
        std::fs::write(&target, b"[Game]\nfps=60\n").unwrap();

        let res = trash_entries_with_roots(
            &[target.to_string_lossy().into_owned()],
            &home,
            Some(&xdg_data),
        )
        .unwrap();

        assert_eq!(res.trashed_count, 1);
        assert!(!target.exists());

        let trashed_file = xdg_data.join("Trash/files/My Save File.ini");
        let trashinfo_file = xdg_data.join("Trash/info/My Save File.ini.trashinfo");
        assert!(trashed_file.exists());
        assert!(trashinfo_file.exists());

        let info_txt = std::fs::read_to_string(&trashinfo_file).unwrap();
        assert!(info_txt.starts_with("[Trash Info]\n"));
        assert!(info_txt.contains("Path="));
        assert!(info_txt.contains("My%20Save%20File.ini"));
        assert!(info_txt.contains("DeletionDate="));

        // Refuse trashing $HOME itself
        assert!(trash_entries_with_roots(
            &[home.to_string_lossy().into_owned()],
            &home,
            Some(&xdg_data),
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn system_path_guard_blocks_all_protected_roots() {
        let home = PathBuf::from("/home/deck");
        for forbidden in [
            "/",
            "/usr",
            "/usr/bin/bash",
            "/bin/sh",
            "/sbin/init",
            "/lib/libc.so",
            "/etc/fstab",
            "/boot/efi",
            "/proc/cpuinfo",
            "/sys/class/power_supply",
            "/dev/nvme0n1",
            "/usr/../etc/passwd",
        ] {
            assert!(
                ensure_user_writable_path(forbidden, &home, true).is_err(),
                "expected forbidden system path '{}' to be rejected",
                forbidden
            );
            assert!(
                ensure_user_writable_path(forbidden, &home, false).is_err(),
                "expected forbidden system path '{}' to be rejected",
                forbidden
            );
        }

        // $HOME allowed as parent/destination dir, rejected as deletion/rename target
        assert!(ensure_user_writable_path("/home/deck", &home, true).is_ok());
        assert!(ensure_user_writable_path("/home/deck", &home, false).is_err());
    }

    #[test]
    fn text_preview_reads_config_caps_size_and_rejects_binary() {
        let root = std::env::temp_dir().join(format!("lindeck_preview_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();

        let ini = root.join("Engine.ini");
        std::fs::write(&ini, "[/Script/Engine.RendererSettings]\nr.VSync=1\n").unwrap();
        let preview = read_text_file_preview(&ini.to_string_lossy(), 65_536).unwrap();
        assert_eq!(preview.name, "Engine.ini");
        assert_eq!(preview.extension, "ini");
        assert!(!preview.truncated);
        assert_eq!(preview.line_count, 2);
        assert!(preview.content.contains("r.VSync=1"));

        // Truncates large log files cleanly
        let big_log = root.join("steam.log");
        let long_text = "A".repeat(70_000);
        std::fs::write(&big_log, &long_text).unwrap();
        let trunc = read_text_file_preview(&big_log.to_string_lossy(), 100_000).unwrap();
        assert!(trunc.truncated);
        assert_eq!(trunc.content.len(), MAX_PREVIEW_BYTES);

        // Rejects binary extension and NUL-byte disguised .txt file
        let bin_ext = root.join("game.AppImage");
        std::fs::write(&bin_ext, b"\x7fELF\x02\x01\x01\x00").unwrap();
        assert!(read_text_file_preview(&bin_ext.to_string_lossy(), 4096).is_err());

        let disguised = root.join("fake.txt");
        std::fs::write(&disguised, b"hello\x00world\x00binary").unwrap();
        assert!(read_text_file_preview(&disguised.to_string_lossy(), 4096).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn searches_files_filters_categories_and_discovers_steam_game_saves() {
        let root = std::env::temp_dir().join(format!("lindeck_files_test_{}", Uuid::new_v4()));
        let home = root.join("home");
        let downloads = home.join("Downloads");
        let lib = home.join(".local/share/Steam");
        let common_elden = lib.join("steamapps/common/ELDEN RING");
        let proton_user =
            lib.join("steamapps/compatdata/1245620/pfx/drive_c/users/steamuser/Documents");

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
        assert!(games[0]
            .install_path
            .as_deref()
            .unwrap()
            .contains("ELDEN RING"));
        assert!(games[0]
            .proton_drive_c_path
            .as_deref()
            .unwrap()
            .contains("drive_c"));
        assert!(games[0]
            .proton_saves_path
            .as_deref()
            .unwrap()
            .contains("steamuser"));

        // Chmod allowlist rejects non-AppImage and outside paths
        assert!(validate_chmod_appimage_path(&appimg, &home, &[]).is_ok());
        assert!(
            validate_chmod_appimage_path(&downloads.join("savegame.sav"), &home, &[]).is_err()
        );

        // Properties dialog backend calculates folder size & detects archives
        let zip_file = downloads.join("ModPack.tar.gz");
        std::fs::write(&zip_file, vec![0u8; 4096]).unwrap();
        let zip_props = get_entry_properties_with_home(&zip_file.to_string_lossy(), &home).unwrap();
        assert!(zip_props.is_archive);
        assert_eq!(zip_props.archive_format.as_deref(), Some("TAR.GZ"));
        assert_eq!(zip_props.size_bytes, 4096);

        let dir_props = get_entry_properties_with_home(&downloads.to_string_lossy(), &home).unwrap();
        assert!(dir_props.is_dir);
        assert_eq!(dir_props.contained_files, 4);
        assert!(dir_props.size_bytes >= 2048 + 4 + 3 + 4096);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deduplicates_steam_game_folders_across_dual_libraries() {
        let root = std::env::temp_dir().join(format!("lindeck_dedup_games_{}", Uuid::new_v4()));
        let ssd_lib = root.join("ssd_steam");
        let sd_lib = root.join("run/media/mmcblk0p1");
        std::fs::create_dir_all(ssd_lib.join("steamapps/common/EldenRing")).unwrap();
        std::fs::create_dir_all(sd_lib.join("steamapps/common")).unwrap();

        // Both libraries have appmanifest_1245620.acf, but SSD has existing install_path
        let acf = "\"AppState\" { \"appid\" \"1245620\" \"name\" \"ELDEN RING\" \"installdir\" \"EldenRing\" \"SizeOnDisk\" \"50000000000\" }";
        std::fs::write(ssd_lib.join("steamapps/appmanifest_1245620.acf"), acf).unwrap();
        std::fs::write(sd_lib.join("steamapps/appmanifest_1245620.acf"), acf).unwrap();

        let games = discover_steam_game_folders(&[sd_lib.clone(), ssd_lib.clone()]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].appid, 1245620);
        assert!(games[0].install_path.is_some());
        assert_eq!(games[0].library_path, ssd_lib.to_string_lossy());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn moving_leaf_symlink_never_dereferences_or_clobbers_target() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!("lindeck_symlink_move_{}", Uuid::new_v4()));
        let home = root.join("home");
        let src_dir = home.join("Downloads");
        let dst_dir = home.join("Archive");
        let real_dir = home.join("Documents/RealFolder");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::create_dir_all(&real_dir).unwrap();

        let real_file = home.join("Documents/real.txt");
        std::fs::write(&real_file, b"keep_me").unwrap();
        std::fs::write(real_dir.join("inside.txt"), b"inside").unwrap();

        let file_link = src_dir.join("link_to_file");
        let dir_link = src_dir.join("link_to_dir");
        symlink(&real_file, &file_link).unwrap();
        symlink(&real_dir, &dir_link).unwrap();

        let res = copy_or_move_entries_with_home(
            &[
                file_link.to_string_lossy().into_owned(),
                dir_link.to_string_lossy().into_owned(),
            ],
            &dst_dir.to_string_lossy(),
            true,
            &home,
        )
        .unwrap();

        assert!(res.errors.is_empty(), "unexpected errors: {:?}", res.errors);
        assert_eq!(res.succeeded.len(), 2);
        // Both moved entries must remain symlinks with is_dir = false
        assert!(res.succeeded.iter().all(|e| !e.is_dir));
        assert!(std::fs::symlink_metadata(&file_link).is_err());
        assert!(std::fs::symlink_metadata(&dir_link).is_err());
        assert!(std::fs::symlink_metadata(dst_dir.join("link_to_file"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(std::fs::symlink_metadata(dst_dir.join("link_to_dir"))
            .unwrap()
            .file_type()
            .is_symlink());
        // Original real targets remain completely untouched
        assert!(real_file.exists());
        assert!(real_dir.join("inside.txt").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn case_only_rename_does_not_clobber_distinct_inode_on_case_sensitive_fs() {
        let root = std::env::temp_dir().join(format!("lindeck_case_rename_{}", Uuid::new_v4()));
        let home = root.join("home");
        let work = home.join("Downloads");
        std::fs::create_dir_all(&work).unwrap();

        let upper = work.join("Save.ini");
        let lower = work.join("save.ini");
        std::fs::write(&upper, b"UPPER").unwrap();
        std::fs::write(&lower, b"lower").unwrap();

        // Only if filesystem actually created two distinct files (case-sensitive like ext4/tmpfs)
        let m_upper = std::fs::symlink_metadata(&upper).unwrap();
        let m_lower = std::fs::symlink_metadata(&lower).unwrap();
        if !is_same_filesystem_entry(&m_upper, &m_lower) {
            let err = rename_entry_safe_with_home(&upper.to_string_lossy(), "save.ini", &home);
            assert!(err.is_err(), "case-only rename must not clobber distinct file");
            assert_eq!(std::fs::read(&lower).unwrap(), b"lower");
            assert_eq!(std::fs::read(&upper).unwrap(), b"UPPER");
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cross_device_move_fallback_preserves_symlinks_and_rejects_non_exdev_errors() {
        let root = std::env::temp_dir().join(format!("lindeck_exdev_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();

        let src_file = root.join("src.txt");
        let dst_file = root.join("dst.txt");
        std::fs::write(&src_file, b"payload").unwrap();

        // Non-EXDEV error (e.g. PermissionDenied) must NOT trigger copy+remove fallback!
        let non_exdev = move_with_cross_device_fallback(&src_file, &dst_file, false, 7, |_, _| {
            Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"))
        });
        assert!(non_exdev.is_err());
        assert!(src_file.exists());
        assert!(!dst_file.exists());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let real_target = root.join("real_target.txt");
            std::fs::write(&real_target, b"real").unwrap();
            let src_link = root.join("src_link");
            let dst_link = root.join("dst_link");
            symlink(&real_target, &src_link).unwrap();

            let exdev_res = move_with_cross_device_fallback(&src_link, &dst_link, false, 0, |_, _| {
                Err(std::io::Error::from_raw_os_error(libc::EXDEV))
            });
            assert!(exdev_res.is_ok());
            assert!(std::fs::symlink_metadata(&src_link).is_err());
            let dst_meta = std::fs::symlink_metadata(&dst_link).unwrap();
            assert!(dst_meta.file_type().is_symlink());
            assert_eq!(std::fs::read_link(&dst_link).unwrap(), real_target);
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
