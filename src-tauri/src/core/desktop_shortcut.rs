use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{ensure_user_writable_path, validate_single_entry_name};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Embedded 128x128 LinDeck PNG icon copied into user XDG icon theme on shortcut creation.
const LINDECK_ICON_PNG: &[u8] = include_bytes!("../../icons/128x128.png");

const LINDECK_DESKTOP_FILENAME: &str = "LinDeck.desktop";
const LINDECK_MENU_FILENAME: &str = "lindeck.desktop";
const LINDECK_ICON_FILENAME: &str = "lindeck.png";

// ==================== Data Models (All Carry #[serde(default)]) ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DesktopShortcutStatus {
    pub is_appimage: bool,
    pub current_exec_path: String,
    pub desktop_file_path: String,
    pub menu_file_path: String,
    pub icon_file_path: String,
    pub desktop_exists: bool,
    pub menu_exists: bool,
    pub desktop_exec_matches: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DesktopShortcutResult {
    pub desktop_path: String,
    pub menu_path: Option<String>,
    pub icon_path: Option<String>,
    pub exec_target: String,
    pub trusted_applied: bool,
    pub message: String,
}

// ==================== Freedesktop Desktop Entry Helpers ====================

fn sanitize_desktop_field(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\0'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Strictly validate and format an executable path for a Freedesktop `Exec=` line.
///
/// Rejects empty values and control characters (`\n`, `\r`, `\0`).
/// Escapes `%` as `%%` (field-code safety) and quotes paths containing whitespace or
/// Freedesktop reserved characters (`"`, `\`, `$`, `` ` ``, etc.) using `\"`, `\\`, `\$`, `` \` ``.
pub fn quote_desktop_exec_path(exec_path: &str) -> CoreResult<String> {
    if exec_path.contains('\n') || exec_path.contains('\r') || exec_path.contains('\0') {
        return Err(CoreError::SecurityViolation(
            "桌面快捷方式 Exec 路径包含非法换行或空字符，已拒绝".into(),
        ));
    }
    let trimmed = exec_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "桌面快捷方式 Exec 路径不能为空".into(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "桌面快捷方式 Exec 路径包含非法控制字符，已拒绝".into(),
        ));
    }

    let needs_quoting = trimmed.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | '\\'
                    | '>'
                    | '<'
                    | '~'
                    | '|'
                    | '&'
                    | ';'
                    | '$'
                    | '*'
                    | '?'
                    | '#'
                    | '('
                    | ')'
                    | '`'
            )
    });

    if !needs_quoting {
        return Ok(trimmed.replace('%', "%%"));
    }

    let mut quoted = String::with_capacity(trimmed.len() + 8);
    quoted.push('"');
    for ch in trimmed.chars() {
        match ch {
            '"' | '\\' | '$' | '`' => {
                quoted.push('\\');
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    Ok(quoted)
}

/// Format a clean UTF-8 Freedesktop `[Desktop Entry]` file.
///
/// Safely quotes `Exec` when `exec_path` contains spaces or special characters
/// and strips any `\n`/`\r`/`\0` characters so entry injection is impossible.
pub fn format_desktop_entry(
    name: &str,
    comment: &str,
    exec_path: &str,
    icon_value: &str,
    categories: &str,
) -> String {
    let safe_name = sanitize_desktop_field(name);
    let safe_comment = sanitize_desktop_field(comment);
    let safe_icon = sanitize_desktop_field(icon_value);
    let safe_categories = sanitize_desktop_field(categories);
    let clean_exec = sanitize_desktop_field(exec_path);
    let quoted_exec = quote_desktop_exec_path(&clean_exec).unwrap_or_default();

    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name={name}\n\
Comment={comment}\n\
Exec={exec}\n\
Icon={icon}\n\
Terminal=false\n\
Categories={categories}\n\
StartupNotify=true\n",
        name = safe_name,
        comment = safe_comment,
        exec = quoted_exec,
        icon = safe_icon,
        categories = safe_categories,
    )
}

/// Extract the primary executable path from the `Exec=` line of a `.desktop` file.
pub fn parse_desktop_exec_path(content: &str) -> Option<String> {
    let mut in_desktop_entry = false;
    let mut seen_any_section = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            seen_any_section = true;
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if seen_any_section && !in_desktop_entry {
            continue;
        }

        if let Some(rest) = line.strip_prefix("Exec=") {
            let value = rest.trim();
            if value.is_empty() {
                return None;
            }
            if let Some(after_open) = value.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = after_open.chars();
                while let Some(ch) = chars.next() {
                    if ch == '\\' {
                        if let Some(next_ch) = chars.next() {
                            out.push(next_ch);
                        } else {
                            out.push('\\');
                        }
                    } else if ch == '"' {
                        break;
                    } else {
                        out.push(ch);
                    }
                }
                return Some(out.replace("%%", "%"));
            } else {
                let first_tok = value.split_whitespace().next()?;
                return Some(first_tok.replace("%%", "%"));
            }
        }
    }

    None
}

fn paths_match_exec(parsed_exec: &str, current_exec: &str) -> bool {
    if parsed_exec == current_exec {
        return true;
    }
    if let (Ok(a), Ok(b)) = (
        std::fs::canonicalize(parsed_exec),
        std::fs::canonicalize(current_exec),
    ) {
        return a == b;
    }
    false
}

/// Resolve user XDG data base directory (`$XDG_DATA_HOME` or `<home>/.local/share`).
fn resolve_xdg_data_base(home_dir: &Path, xdg_data_home: Option<&Path>) -> PathBuf {
    if let Some(xdg) = xdg_data_home {
        if !xdg.as_os_str().is_empty() {
            return xdg.to_path_buf();
        }
    }
    home_dir.join(".local").join("share")
}

/// Resolve `(is_appimage, current_exec_path)` from `$APPIMAGE`, `current_exe()`, or fallback.
fn resolve_current_exec(home_dir: &Path) -> (bool, String) {
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        let trimmed = appimage.trim();
        if !trimmed.is_empty() {
            return (true, trimmed.to_string());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let s = exe.to_string_lossy().into_owned();
        if !s.trim().is_empty() {
            return (false, s);
        }
    }
    let fallback = home_dir
        .join("Applications")
        .join("LinDeck.AppImage")
        .to_string_lossy()
        .into_owned();
    (false, fallback)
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

/// Atomically write bytes to `target` (sibling temp file + rename), setting optional Unix mode.
fn atomic_write_file(target: &Path, bytes: &[u8], _unix_mode: u32) -> CoreResult<()> {
    ensure_not_symlink(target)?;
    let parent = target.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的目标文件路径：{}", target.display()))
    })?;
    std::fs::create_dir_all(parent)?;

    let leaf = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("shortcut");
    let tmp_path = parent.join(format!(".{}.{}.tmp", leaf, uuid::Uuid::new_v4()));

    if let Err(e) = std::fs::write(&tmp_path, bytes) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&tmp_path)?.permissions();
        perms.set_mode(_unix_mode);
        if let Err(e) = std::fs::set_permissions(&tmp_path, perms) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e.into());
        }
    }

    if let Err(e) = std::fs::rename(&tmp_path, target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_desktop_trust_and_refresh(desktop_file: &Path, apps_dir: Option<&Path>) -> bool {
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

    if let Some(dir) = apps_dir {
        let _ = host_command("update-desktop-database").arg(dir).output();
    }
    trusted
}

#[cfg(not(target_os = "linux"))]
fn apply_desktop_trust_and_refresh(_desktop_file: &Path, _apps_dir: Option<&Path>) -> bool {
    false
}

/// Derive a clean human-friendly display name from an `.AppImage` or `.sh` filename.
pub fn derive_app_display_name(file_name: &str) -> String {
    let trimmed = file_name.trim();
    let lower = trimmed.to_lowercase();
    let stripped = if lower.ends_with(".appimage") && trimmed.len() > ".appimage".len() {
        &trimmed[..trimmed.len() - ".appimage".len()]
    } else if lower.ends_with(".sh") && trimmed.len() > ".sh".len() {
        &trimmed[..trimmed.len() - ".sh".len()]
    } else {
        trimmed
    };

    // Iteratively strip trailing architecture / OS / semantic-version tokens (e.g. `-x86_64`, `-0.7.0`, `_linux`)
    const KNOWN_TAG_SUFFIXES: &[&str] = &[
        "-x86_64",
        "_x86_64",
        "-x86-64",
        "_x86-64",
        "-amd64",
        "_amd64",
        "-x64",
        "_x64",
        "-aarch64",
        "_aarch64",
        "-arm64",
        "_arm64",
        "-linux",
        "_linux",
        "-steamos",
        "_steamos",
        "-appimage",
        "_appimage",
    ];

    let mut candidate = stripped.trim().to_string();
    for _ in 0..6 {
        let lower_cand = candidate.to_ascii_lowercase();
        let mut matched_tag = false;
        for tag in KNOWN_TAG_SUFFIXES {
            if lower_cand.ends_with(tag) && candidate.len() > tag.len() {
                let prefix = candidate[..candidate.len() - tag.len()].trim();
                if !prefix.is_empty() {
                    candidate = prefix.to_string();
                    matched_tag = true;
                    break;
                }
            }
        }
        if matched_tag {
            continue;
        }

        let Some(sep_idx) = candidate.rfind(['-', '_']) else {
            break;
        };
        if sep_idx == 0 {
            break;
        }
        let prefix = candidate[..sep_idx].trim();
        let suffix = candidate[sep_idx + 1..].trim();
        if prefix.is_empty() || suffix.is_empty() {
            break;
        }
        let suf_lower = suffix.to_ascii_lowercase();
        let version_core = suf_lower.trim_start_matches('v');
        let is_version = !version_core.is_empty()
            && version_core.chars().next().is_some_and(|c| c.is_ascii_digit())
            && version_core
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.')
            && version_core.contains('.');

        if is_version {
            candidate = prefix.to_string();
        } else {
            break;
        }
    }

    let cleaned = candidate.trim_matches(['-', '_', '.', ' ']);
    if cleaned.is_empty() {
        stripped.trim().to_string()
    } else {
        cleaned.to_string()
    }
}

/// Sanitize a display name into a safe `.desktop` filename stem (without `.desktop` extension).
fn sanitize_desktop_filename_stem(display_name: &str) -> CoreResult<String> {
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

// ==================== Testable `_with_roots` Core Implementations ====================

pub fn get_lindeck_desktop_shortcut_status_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    is_appimage: bool,
    current_exec_path: &str,
) -> DesktopShortcutStatus {
    let data_base = resolve_xdg_data_base(home_dir, xdg_data_home);
    let desktop_file = home_dir.join("Desktop").join(LINDECK_DESKTOP_FILENAME);
    let menu_file = data_base.join("applications").join(LINDECK_MENU_FILENAME);
    let icon_file = data_base
        .join("icons")
        .join("hicolor")
        .join("128x128")
        .join("apps")
        .join(LINDECK_ICON_FILENAME);

    let desktop_exists = std::fs::symlink_metadata(&desktop_file)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);
    let menu_exists = std::fs::symlink_metadata(&menu_file)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);

    let desktop_exec_matches = if desktop_exists {
        std::fs::read_to_string(&desktop_file)
            .ok()
            .and_then(|content| parse_desktop_exec_path(&content))
            .map(|parsed| paths_match_exec(&parsed, current_exec_path))
            .unwrap_or(false)
    } else {
        false
    };

    DesktopShortcutStatus {
        is_appimage,
        current_exec_path: current_exec_path.to_string(),
        desktop_file_path: desktop_file.to_string_lossy().into_owned(),
        menu_file_path: menu_file.to_string_lossy().into_owned(),
        icon_file_path: icon_file.to_string_lossy().into_owned(),
        desktop_exists,
        menu_exists,
        desktop_exec_matches,
    }
}

pub fn create_lindeck_desktop_shortcut_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    exec_path: &str,
    run_desktop_tools: bool,
) -> CoreResult<DesktopShortcutResult> {
    // Reject control chars / invalid Exec before touching disk
    quote_desktop_exec_path(exec_path)?;

    let data_base = resolve_xdg_data_base(home_dir, xdg_data_home);
    let desktop_dir = home_dir.join("Desktop");
    let apps_dir = data_base.join("applications");
    let icons_dir = data_base
        .join("icons")
        .join("hicolor")
        .join("128x128")
        .join("apps");

    let desktop_file = desktop_dir.join(LINDECK_DESKTOP_FILENAME);
    let menu_file = apps_dir.join(LINDECK_MENU_FILENAME);
    let icon_file = icons_dir.join(LINDECK_ICON_FILENAME);

    atomic_write_file(&icon_file, LINDECK_ICON_PNG, 0o644)?;

    let icon_str = icon_file.to_string_lossy().into_owned();
    let desktop_content = format_desktop_entry(
        "LinDeck",
        "SteamOS & Linux 掌机控制中心",
        exec_path,
        &icon_str,
        "System;Utility;",
    );

    atomic_write_file(&desktop_file, desktop_content.as_bytes(), 0o755)?;
    atomic_write_file(&menu_file, desktop_content.as_bytes(), 0o755)?;

    let trusted_applied = if run_desktop_tools {
        apply_desktop_trust_and_refresh(&desktop_file, Some(&apps_dir))
    } else {
        false
    };

    Ok(DesktopShortcutResult {
        desktop_path: desktop_file.to_string_lossy().into_owned(),
        menu_path: Some(menu_file.to_string_lossy().into_owned()),
        icon_path: Some(icon_str),
        exec_target: exec_path.to_string(),
        trusted_applied,
        message: "已创建并刷新 LinDeck 桌面快捷方式与开始菜单图标（已授予可执行权限）".into(),
    })
}

pub fn remove_lindeck_desktop_shortcut_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    run_desktop_tools: bool,
) -> CoreResult<bool> {
    let data_base = resolve_xdg_data_base(home_dir, xdg_data_home);
    let desktop_file = home_dir.join("Desktop").join(LINDECK_DESKTOP_FILENAME);
    let apps_dir = data_base.join("applications");
    let menu_file = apps_dir.join(LINDECK_MENU_FILENAME);

    let mut removed_any = false;
    let mut removed_menu = false;

    for (path, is_menu) in [(&desktop_file, false), (&menu_file, true)] {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(format!(
                    "拒绝删除符号链接快捷方式：{}",
                    path.display()
                )));
            }
            if meta.is_file() {
                std::fs::remove_file(path)?;
                removed_any = true;
                if is_menu {
                    removed_menu = true;
                }
            }
        }
    }

    if run_desktop_tools && removed_menu {
        #[cfg(target_os = "linux")]
        {
            let _ = host_command("update-desktop-database")
                .arg(&apps_dir)
                .output();
        }
    }

    Ok(removed_any)
}

pub fn refresh_lindeck_desktop_shortcut_if_present_with_roots(
    home_dir: &Path,
    xdg_data_home: Option<&Path>,
    exec_path: &str,
    run_desktop_tools: bool,
) -> bool {
    let desktop_file = home_dir.join("Desktop").join(LINDECK_DESKTOP_FILENAME);
    let exists_regular = std::fs::symlink_metadata(&desktop_file)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);
    if !exists_regular {
        return false;
    }
    create_lindeck_desktop_shortcut_with_roots(home_dir, xdg_data_home, exec_path, run_desktop_tools)
        .is_ok()
}

pub fn create_app_desktop_shortcut_with_roots(
    home_dir: &Path,
    target_path: &str,
    display_name: Option<&str>,
    run_desktop_tools: bool,
) -> CoreResult<DesktopShortcutResult> {
    let trimmed = target_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("目标文件路径不能为空".into()));
    }
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('\0') {
        return Err(CoreError::SecurityViolation(
            "目标文件路径包含非法控制字符".into(),
        ));
    }

    // Enforce user-writable path boundary (blocks /usr, /etc, /bin, /sbin, /lib, /root, etc.)
    let resolved = ensure_user_writable_path(trimmed, home_dir, false)?;

    let sym_meta = std::fs::symlink_metadata(&resolved).map_err(|_| {
        CoreError::NotFound(format!("找不到目标文件：{}", resolved.display()))
    })?;
    if sym_meta.file_type().is_symlink() || !sym_meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "仅支持为普通实体文件（非符号链接）创建桌面快捷方式".into(),
        ));
    }

    let file_name = resolved
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CoreError::InvalidInput("目标文件名编码无效".into()))?;
    let lower = file_name.to_ascii_lowercase();
    let is_appimage = lower.ends_with(".appimage");
    let is_sh = lower.ends_with(".sh");
    if !is_appimage && !is_sh {
        return Err(CoreError::InvalidInput(
            "仅支持为 .AppImage 应用或 .sh 脚本创建桌面快捷方式".into(),
        ));
    }

    // Ensure owner execute permission (u+x) on target file so double-click launches cleanly
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&resolved)?.permissions();
        let mode = perms.mode();
        if mode & 0o100 == 0 {
            perms.set_mode(mode | 0o100);
            std::fs::set_permissions(&resolved, perms)?;
        }
    }

    let final_display_name = match display_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => validate_single_entry_name(custom)?,
        None => {
            let derived = derive_app_display_name(file_name);
            validate_single_entry_name(&derived)?
        }
    };
    let safe_stem = sanitize_desktop_filename_stem(&final_display_name)?;

    let exec_target = resolved.to_string_lossy().into_owned();
    quote_desktop_exec_path(&exec_target)?;

    let icon_value = if is_appimage {
        "application-x-executable"
    } else {
        "utilities-terminal"
    };
    let comment = format!("由 LinDeck 创建的桌面快捷方式 ({})", file_name);
    let content = format_desktop_entry(
        &final_display_name,
        &comment,
        &exec_target,
        icon_value,
        "Utility;Application;",
    );

    let desktop_file = home_dir
        .join("Desktop")
        .join(format!("{}.desktop", safe_stem));
    atomic_write_file(&desktop_file, content.as_bytes(), 0o755)?;

    let trusted_applied = if run_desktop_tools {
        apply_desktop_trust_and_refresh(&desktop_file, None)
    } else {
        false
    };

    Ok(DesktopShortcutResult {
        desktop_path: desktop_file.to_string_lossy().into_owned(),
        menu_path: None,
        icon_path: None,
        exec_target,
        trusted_applied,
        message: format!(
            "已将「{}」发送到桌面快捷方式（{}）",
            final_display_name,
            desktop_file
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("shortcut.desktop")
        ),
    })
}

// ==================== Public Production Entry Points ====================

fn read_xdg_data_home_env() -> Option<PathBuf> {
    std::env::var("XDG_DATA_HOME")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn get_lindeck_desktop_shortcut_status() -> DesktopShortcutStatus {
    let home = resolve_home_dir();
    let xdg = read_xdg_data_home_env();
    let (is_appimage, current_exec) = resolve_current_exec(&home);
    get_lindeck_desktop_shortcut_status_with_roots(
        &home,
        xdg.as_deref(),
        is_appimage,
        &current_exec,
    )
}

pub fn create_lindeck_desktop_shortcut() -> CoreResult<DesktopShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        let (_, current_exec) = resolve_current_exec(&home);
        create_lindeck_desktop_shortcut_with_roots(&home, xdg.as_deref(), &current_exec, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "桌面快捷方式创建仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

pub fn remove_lindeck_desktop_shortcut() -> CoreResult<bool> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        remove_lindeck_desktop_shortcut_with_roots(&home, xdg.as_deref(), true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "桌面快捷方式移除仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Silently refresh `~/Desktop/LinDeck.desktop` & icon after in-place AppImage self-update
/// if the user already has a LinDeck desktop shortcut.
pub fn refresh_lindeck_desktop_shortcut_if_present() {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let xdg = read_xdg_data_home_env();
        let (_, current_exec) = resolve_current_exec(&home);
        let _ = refresh_lindeck_desktop_shortcut_if_present_with_roots(
            &home,
            xdg.as_deref(),
            &current_exec,
            true,
        );
    }
}

pub fn create_app_desktop_shortcut(
    target_path: &str,
    display_name: Option<&str>,
) -> CoreResult<DesktopShortcutResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        create_app_desktop_shortcut_with_roots(&home, target_path, display_name, true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (target_path, display_name);
        Err(CoreError::UnsupportedPlatform(
            "发送应用到桌面快捷方式仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Cross-Platform Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn formats_and_escapes_desktop_entry_safely() {
        // Simple path without spaces needs no quotes
        assert_eq!(
            quote_desktop_exec_path("/home/deck/Applications/LinDeck.AppImage").unwrap(),
            "/home/deck/Applications/LinDeck.AppImage"
        );

        // Path with spaces and special Freedesktop chars gets quoted and escaped
        let tricky = r#"/home/deck/My Apps/Run "$1" `ok`\test 100%.AppImage"#;
        let quoted = quote_desktop_exec_path(tricky).unwrap();
        assert!(quoted.starts_with('"') && quoted.ends_with('"'));
        assert!(quoted.contains(r#"\$1"#));
        assert!(quoted.contains(r#"\`ok\`"#));
        assert!(quoted.contains(r#"\\test"#));
        assert!(quoted.contains(r#"\"\$1\""#));
        assert!(quoted.contains("100%%"));

        // Rejects newlines, carriage returns, and NUL bytes
        assert!(quote_desktop_exec_path("/home/deck/a.AppImage\nExec=evil").is_err());
        assert!(quote_desktop_exec_path("/home/deck/a.AppImage\r").is_err());
        assert!(quote_desktop_exec_path("/home/deck/a.AppImage\0").is_err());
        assert!(quote_desktop_exec_path("   ").is_err());

        // Round-trip format_desktop_entry -> parse_desktop_exec_path
        let entry = format_desktop_entry(
            "LinDeck",
            "SteamOS Control Deck",
            tricky,
            "/home/deck/.local/share/icons/hicolor/128x128/apps/lindeck.png",
            "System;Utility;",
        );
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains("Type=Application"));
        assert!(entry.contains("Terminal=false"));
        assert!(entry.contains("StartupNotify=true"));
        assert_eq!(parse_desktop_exec_path(&entry).as_deref(), Some(tricky));
    }

    #[test]
    fn creates_checks_refreshes_and_removes_lindeck_shortcuts_in_temp_root() {
        let base = std::env::temp_dir().join(format!("lindeck_shortcut_test_{}", Uuid::new_v4()));
        let home = base.join("home");
        let xdg = home.join(".local").join("share");
        std::fs::create_dir_all(&home).unwrap();

        let exec_v1 = home
            .join("Applications")
            .join("LinDeck 0.7.0.AppImage")
            .to_string_lossy()
            .into_owned();
        let exec_v2 = home
            .join("Applications")
            .join("LinDeck 0.7.1.AppImage")
            .to_string_lossy()
            .into_owned();

        // Initially absent
        let st0 =
            get_lindeck_desktop_shortcut_status_with_roots(&home, Some(&xdg), true, &exec_v1);
        assert!(!st0.desktop_exists);
        assert!(!st0.menu_exists);
        assert!(!st0.desktop_exec_matches);
        assert!(st0.is_appimage);

        // Refresh does nothing if ~/Desktop/LinDeck.desktop does not exist
        assert!(!refresh_lindeck_desktop_shortcut_if_present_with_roots(
            &home,
            Some(&xdg),
            &exec_v1,
            false
        ));

        // Create desktop + menu + icon
        let created =
            create_lindeck_desktop_shortcut_with_roots(&home, Some(&xdg), &exec_v1, false).unwrap();
        assert!(Path::new(&created.desktop_path).is_file());
        assert!(Path::new(created.menu_path.as_deref().unwrap()).is_file());
        let icon_p = PathBuf::from(created.icon_path.as_deref().unwrap());
        assert!(icon_p.is_file());
        let icon_bytes = std::fs::read(&icon_p).unwrap();
        assert_eq!(&icon_bytes[..8], b"\x89PNG\r\n\x1a\n");

        // Verify status matches exec_v1 and detects mismatch for exec_v2
        let st1 =
            get_lindeck_desktop_shortcut_status_with_roots(&home, Some(&xdg), true, &exec_v1);
        assert!(st1.desktop_exists);
        assert!(st1.menu_exists);
        assert!(st1.desktop_exec_matches);

        let st_mismatch =
            get_lindeck_desktop_shortcut_status_with_roots(&home, Some(&xdg), true, &exec_v2);
        assert!(st_mismatch.desktop_exists);
        assert!(!st_mismatch.desktop_exec_matches);

        // Refresh updates Exec= cleanly when desktop shortcut already exists
        assert!(refresh_lindeck_desktop_shortcut_if_present_with_roots(
            &home,
            Some(&xdg),
            &exec_v2,
            false
        ));
        let st2 =
            get_lindeck_desktop_shortcut_status_with_roots(&home, Some(&xdg), true, &exec_v2);
        assert!(st2.desktop_exec_matches);

        // Remove cleans both .desktop files
        assert!(remove_lindeck_desktop_shortcut_with_roots(&home, Some(&xdg), false).unwrap());
        assert!(!remove_lindeck_desktop_shortcut_with_roots(&home, Some(&xdg), false).unwrap());
        let st3 =
            get_lindeck_desktop_shortcut_status_with_roots(&home, Some(&xdg), true, &exec_v2);
        assert!(!st3.desktop_exists);
        assert!(!st3.menu_exists);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn creates_app_desktop_shortcut_and_blocks_invalid_targets() {
        let base = std::env::temp_dir().join(format!("lindeck_app_sc_test_{}", Uuid::new_v4()));
        let home = base.join("home");
        let apps = home.join("Downloads");
        std::fs::create_dir_all(&apps).unwrap();

        let appimage = apps.join("PrismLauncher-9.2-x86_64.AppImage");
        std::fs::write(&appimage, b"\x7fELFdummy").unwrap();

        let sh_script = apps.join("start_server.sh");
        std::fs::write(&sh_script, b"#!/bin/sh\necho hi\n").unwrap();

        let txt_file = apps.join("readme.txt");
        std::fs::write(&txt_file, b"hello").unwrap();

        // Valid .AppImage creates ~/Desktop/PrismLauncher.desktop
        let res_app = create_app_desktop_shortcut_with_roots(
            &home,
            &appimage.to_string_lossy(),
            None,
            false,
        )
        .unwrap();
        assert!(res_app.desktop_path.ends_with("PrismLauncher.desktop"));
        let content = std::fs::read_to_string(&res_app.desktop_path).unwrap();
        assert!(content.contains("Name=PrismLauncher"));
        assert_eq!(
            parse_desktop_exec_path(&content).as_deref(),
            Some(res_app.exec_target.as_str())
        );

        // Valid .sh with custom display name
        let res_sh = create_app_desktop_shortcut_with_roots(
            &home,
            &sh_script.to_string_lossy(),
            Some("My Tool"),
            false,
        )
        .unwrap();
        assert!(res_sh.desktop_path.ends_with("My Tool.desktop"));

        // Rejects non-.AppImage/.sh files
        assert!(create_app_desktop_shortcut_with_roots(
            &home,
            &txt_file.to_string_lossy(),
            None,
            false
        )
        .is_err());

        // Rejects protected system paths
        assert!(
            create_app_desktop_shortcut_with_roots(&home, "/usr/bin/bash", None, false).is_err()
        );
        assert!(
            create_app_desktop_shortcut_with_roots(&home, "/etc/passwd.sh", None, false).is_err()
        );

        // Rejects path traversal in custom display name
        assert!(create_app_desktop_shortcut_with_roots(
            &home,
            &appimage.to_string_lossy(),
            Some("../evil"),
            false
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn derives_clean_display_names_from_appimage_and_sh() {
        assert_eq!(
            derive_app_display_name("LinDeck-0.7.0-x86_64.AppImage"),
            "LinDeck"
        );
        assert_eq!(
            derive_app_display_name("PrismLauncher-Linux-x86_64-9.2.AppImage"),
            "PrismLauncher"
        );
        assert_eq!(derive_app_display_name("launch_game.sh"), "launch_game");
        assert_eq!(derive_app_display_name("v1.0.AppImage"), "v1.0");
    }
}
