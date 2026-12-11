use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionMode {
    Desktop,
    Gamescope,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentInfo {
    pub os_name: String,
    pub os_version: String,
    pub is_steamos: bool,
    pub kernel_version: String,
    pub arch: String,
    pub session_mode: SessionMode,
    pub desktop_env: String,
    pub is_wayland: bool,
    pub is_appimage: bool,
    pub data_dir: String,
    pub home_dir: String,
    pub platform: String,
}

impl Default for EnvironmentInfo {
    fn default() -> Self {
        Self {
            os_name: "Linux".into(),
            os_version: String::new(),
            is_steamos: false,
            kernel_version: String::new(),
            arch: std::env::consts::ARCH.into(),
            session_mode: SessionMode::Unknown,
            desktop_env: "Unknown".into(),
            is_wayland: false,
            is_appimage: false,
            data_dir: String::new(),
            home_dir: String::new(),
            platform: std::env::consts::OS.into(),
        }
    }
}

/// Parse `/etc/os-release` key-value lines into `(pretty_name, version, is_steamos)`.
pub fn parse_os_release(content: &str) -> (String, String, bool) {
    let mut id = String::new();
    let mut name = String::new();
    let mut pretty = String::new();
    let mut version = String::new();
    let mut version_id = String::new();
    let mut variant_id = String::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let cleaned = v.trim().trim_matches('"').trim_matches('\'').to_string();
        match k.trim() {
            "ID" => id = cleaned.to_lowercase(),
            "NAME" => name = cleaned,
            "PRETTY_NAME" => pretty = cleaned,
            "VERSION" => version = cleaned,
            "VERSION_ID" => version_id = cleaned,
            "VARIANT_ID" => variant_id = cleaned.to_lowercase(),
            _ => {}
        }
    }

    let is_steamos = id == "steamos"
        || variant_id == "steamdeck"
        || pretty.to_lowercase().contains("steamos");

    let display_name = if !pretty.is_empty() {
        pretty
    } else if !name.is_empty() {
        name
    } else {
        "Linux".to_string()
    };

    let display_version = if !version_id.is_empty() {
        version_id
    } else {
        version
    };

    (display_name, display_version, is_steamos)
}

/// Detect whether the session is Desktop Mode (e.g. KDE Plasma) or Gamescope.
pub fn detect_session_from_env(
    xdg_current_desktop: Option<&str>,
    xdg_session_desktop: Option<&str>,
    gamescope_wayland: Option<&str>,
    steam_gamepadui: Option<&str>,
) -> (SessionMode, String) {
    let desktop_raw = xdg_current_desktop
        .filter(|s| !s.trim().is_empty())
        .or_else(|| xdg_session_desktop.filter(|s| !s.trim().is_empty()))
        .unwrap_or("");
    let desktop_lower = desktop_raw.to_lowercase();

    let in_gamescope = gamescope_wayland.map(|s| !s.trim().is_empty()).unwrap_or(false)
        || steam_gamepadui.map(|s| s == "1" || s.eq_ignore_ascii_case("true")).unwrap_or(false)
        || desktop_lower.contains("gamescope");

    if in_gamescope {
        return (SessionMode::Gamescope, "Gamescope".to_string());
    }

    if !desktop_raw.is_empty() {
        let friendly = if desktop_lower.contains("kde") || desktop_lower.contains("plasma") {
            "KDE Plasma".to_string()
        } else if desktop_lower.contains("gnome") {
            "GNOME".to_string()
        } else if desktop_lower.contains("xfce") {
            "XFCE".to_string()
        } else if desktop_lower.contains("hyprland") {
            "Hyprland".to_string()
        } else if desktop_lower.contains("sway") {
            "Sway".to_string()
        } else {
            desktop_raw.to_string()
        };
        return (SessionMode::Desktop, friendly);
    }

    (SessionMode::Unknown, "Unknown".to_string())
}

/// Resolve persistent user data directory strictly inside user-writable XDG space.
/// Never touches SteamOS read-only root (`/usr`).
pub fn resolve_data_dir_from(
    xdg_data_home: Option<&str>,
    home: Option<&str>,
    app_name: &str,
) -> PathBuf {
    if let Some(xdg) = xdg_data_home.map(str::trim).filter(|s| !s.is_empty()) {
        return Path::new(xdg).join(app_name);
    }
    if let Some(h) = home.map(str::trim).filter(|s| !s.is_empty()) {
        return Path::new(h).join(".local").join("share").join(app_name);
    }
    std::env::temp_dir().join(app_name)
}

pub fn resolve_data_dir() -> PathBuf {
    let xdg = std::env::var("XDG_DATA_HOME").ok();
    let home = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok());
    resolve_data_dir_from(xdg.as_deref(), home.as_deref(), "lindeck")
}

pub fn resolve_home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
}

pub fn is_gamescope_session() -> bool {
    let xdg_cur = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let xdg_ses = std::env::var("XDG_SESSION_DESKTOP").ok();
    let gs = std::env::var("GAMESCOPE_WAYLAND_DISPLAY").ok();
    let ui = std::env::var("SteamGamepadUI").ok();
    let (mode, _) = detect_session_from_env(
        xdg_cur.as_deref(),
        xdg_ses.as_deref(),
        gs.as_deref(),
        ui.as_deref(),
    );
    mode == SessionMode::Gamescope
}

pub fn collect_environment_info() -> EnvironmentInfo {
    let data_dir = resolve_data_dir();
    let home_dir = resolve_home_dir();

    let (os_name, os_version, is_steamos) = {
        #[cfg(target_os = "linux")]
        {
            std::fs::read_to_string("/etc/os-release")
                .map(|c| parse_os_release(&c))
                .unwrap_or_else(|_| ("Linux".into(), String::new(), false))
        }
        #[cfg(not(target_os = "linux"))]
        {
            (
                format!("{} (non-Linux host)", std::env::consts::OS),
                String::new(),
                false,
            )
        }
    };

    let kernel_version = {
        #[cfg(target_os = "linux")]
        {
            std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        }
        #[cfg(not(target_os = "linux"))]
        {
            String::new()
        }
    };

    let xdg_cur = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let xdg_ses = std::env::var("XDG_SESSION_DESKTOP").ok();
    let gs = std::env::var("GAMESCOPE_WAYLAND_DISPLAY").ok();
    let ui = std::env::var("SteamGamepadUI").ok();
    let (session_mode, desktop_env) = detect_session_from_env(
        xdg_cur.as_deref(),
        xdg_ses.as_deref(),
        gs.as_deref(),
        ui.as_deref(),
    );

    let is_wayland = std::env::var("XDG_SESSION_TYPE")
        .map(|s| s.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var("WAYLAND_DISPLAY")
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

    let is_appimage = std::env::var("APPIMAGE")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    EnvironmentInfo {
        os_name,
        os_version,
        is_steamos,
        kernel_version,
        arch: std::env::consts::ARCH.into(),
        session_mode,
        desktop_env,
        is_wayland,
        is_appimage,
        data_dir: data_dir.to_string_lossy().into_owned(),
        home_dir: home_dir.to_string_lossy().into_owned(),
        platform: std::env::consts::OS.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steamos_os_release() {
        let sample = r#"
NAME="SteamOS"
PRETTY_NAME="SteamOS"
VERSION_CODENAME=holo
ID=steamos
ID_LIKE=arch
VARIANT_ID=steamdeck
VERSION_ID=3.6.20
BUILD_ID=20241120.1
"#;
        let (name, ver, is_steamos) = parse_os_release(sample);
        assert_eq!(name, "SteamOS");
        assert_eq!(ver, "3.6.20");
        assert!(is_steamos);
    }

    #[test]
    fn parses_generic_desktop_linux_os_release() {
        let sample = r#"
NAME="Ubuntu"
PRETTY_NAME="Ubuntu 22.04.5 LTS"
ID=ubuntu
VERSION_ID="22.04"
"#;
        let (name, ver, is_steamos) = parse_os_release(sample);
        assert_eq!(name, "Ubuntu 22.04.5 LTS");
        assert_eq!(ver, "22.04");
        assert!(!is_steamos);
    }

    #[test]
    fn detects_kde_vs_gamescope_session() {
        assert_eq!(
            detect_session_from_env(Some("KDE"), Some("plasma"), None, None),
            (SessionMode::Desktop, "KDE Plasma".to_string())
        );
        assert_eq!(
            detect_session_from_env(Some("gamescope"), None, Some("gamescope-0"), Some("1")),
            (SessionMode::Gamescope, "Gamescope".to_string())
        );
        assert_eq!(
            detect_session_from_env(Some("KDE"), None, Some("gamescope-0"), None),
            (SessionMode::Gamescope, "Gamescope".to_string())
        );
    }

    #[test]
    fn resolves_xdg_data_dir_without_root_paths() {
        let p1 = resolve_data_dir_from(Some("/home/deck/.custom-data"), Some("/home/deck"), "lindeck");
        assert_eq!(p1, PathBuf::from("/home/deck/.custom-data").join("lindeck"));

        let p2 = resolve_data_dir_from(None, Some("/home/deck"), "lindeck");
        assert_eq!(p2, PathBuf::from("/home/deck").join(".local").join("share").join("lindeck"));
    }
}
