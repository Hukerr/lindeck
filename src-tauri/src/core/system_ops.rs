use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
#[cfg(any(target_os = "linux", test))]
use crate::core::host_cmd::host_command;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::run_command_with_timeout;
#[cfg(target_os = "linux")]
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Child, ChildStdin};
#[cfg(target_os = "linux")]
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SshStatus {
    pub unit_name: String,
    pub active: bool,
    pub enabled: bool,
    pub available: bool,
    pub detail: String,
}

impl Default for SshStatus {
    fn default() -> Self {
        Self {
            unit_name: "sshd.service".into(),
            active: false,
            enabled: false,
            available: false,
            detail: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InhibitStatus {
    pub active: bool,
    pub since: Option<String>,
    pub reason: String,
    pub pid: Option<u32>,
}

/// Strict whitelist validator for `pkexec` systemctl commands.
/// NEVER builds a shell command and NEVER interpolates arbitrary user strings.
pub fn validate_pkexec_systemctl_args(
    enable: bool,
    unit_name: &str,
) -> CoreResult<Vec<&'static str>> {
    let fixed_unit: &'static str = match unit_name {
        "sshd.service" => "sshd.service",
        "ssh.service" => "ssh.service",
        "plugin_loader.service" => "plugin_loader.service",
        _ => {
            return Err(CoreError::SecurityViolation(format!(
                "Unit '{}' is not in the privileged allowlist",
                unit_name
            )))
        }
    };
    let fixed_action: &'static str = if enable { "enable" } else { "disable" };
    Ok(vec!["systemctl", fixed_action, "--now", fixed_unit])
}

/// Strict whitelist validator for `pkexec systemctl <start|stop|restart> <unit>`.
/// Delegates unit verification to `validate_pkexec_systemctl_args` so both share one allowlist.
pub fn validate_pkexec_systemctl_action_args(
    action: &str,
    unit_name: &str,
) -> CoreResult<Vec<&'static str>> {
    let validated = validate_pkexec_systemctl_args(true, unit_name)?;
    let fixed_unit = *validated
        .last()
        .ok_or_else(|| CoreError::SecurityViolation("Missing allowlisted systemd unit".into()))?;
    let fixed_action: &'static str = match action.trim() {
        "start" => "start",
        "stop" => "stop",
        "restart" => "restart",
        _ => {
            return Err(CoreError::SecurityViolation(format!(
                "Systemctl action '{}' is not in the allowlist (start|stop|restart)",
                action
            )))
        }
    };
    Ok(vec!["systemctl", fixed_action, fixed_unit])
}

/// Validate a Bento shortcut target before saving or launching.
pub fn validate_bento_target(kind: &str, target: &str) -> CoreResult<String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("Shortcut target cannot be empty".into()));
    }
    if trimmed.contains('\0') || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "Control characters are forbidden in shortcut targets".into(),
        ));
    }

    match kind {
        "directory" | "appimage" | "script" => {
            if !(trimmed.starts_with('/') || trimmed == "~" || trimmed.starts_with("~/")) {
                return Err(CoreError::InvalidInput(
                    "Path must be an absolute Linux path or start with ~/".into(),
                ));
            }
            if kind == "appimage" && !trimmed.to_lowercase().ends_with(".appimage") {
                return Err(CoreError::InvalidInput(
                    "AppImage target must end with .AppImage".into(),
                ));
            }
        }
        "desktop" => {
            // Either an absolute/.desktop file path or a desktop ID like org.kde.konsole.desktop
            let forbidden = ['&', '|', ';', '`', '$', '(', ')', '<', '>'];
            if trimmed.chars().any(|c| forbidden.contains(&c)) {
                return Err(CoreError::SecurityViolation(
                    "Shell metacharacters are forbidden in desktop shortcut target".into(),
                ));
            }
        }
        _ => {
            return Err(CoreError::InvalidInput(format!(
                "Unsupported shortcut kind: {}",
                kind
            )));
        }
    }

    Ok(trimmed.to_string())
}

/// Expand leading `~` to the current user's home directory.
pub fn expand_user_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return resolve_home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return resolve_home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

/// Parse an XDG `.desktop` file's `Exec=` line into `(program, args)` stripping Freedesktop field codes (`%u`, `%F`, etc.).
pub fn parse_desktop_exec(content: &str) -> Option<(String, Vec<String>)> {
    let mut in_entry = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(exec_val) = trimmed.strip_prefix("Exec=") {
            let tokens = split_exec_tokens(exec_val.trim());
            let cleaned: Vec<String> = tokens
                .into_iter()
                .filter(|t| {
                    !matches!(
                        t.as_str(),
                        "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%c" | "%k"
                            | "%v" | "%m"
                    )
                })
                .collect();
            if let Some((prog, args)) = cleaned.split_first() {
                if !prog.is_empty() {
                    return Some((prog.clone(), args.to_vec()));
                }
            }
        }
    }
    None
}

fn split_exec_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escape = false;

    for ch in input.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escape = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Manages a `systemd-inhibit` child process using piped stdin (`cat`).
/// Even if LinDeck exits unexpectedly, closing stdin triggers EOF on `cat` so
/// `systemd-inhibit` releases the idle/sleep lock automatically.
struct ActiveInhibit {
    child: Child,
    _stdin: ChildStdin,
    since: String,
    reason: String,
}

pub struct InhibitManager {
    active: Mutex<Option<ActiveInhibit>>,
}

impl Default for InhibitManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InhibitManager {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(None),
        }
    }

    pub fn status(&self) -> InhibitStatus {
        let mut guard = self.active.lock();
        if let Some(ref mut handle) = *guard {
            if let Ok(Some(_)) = handle.child.try_wait() {
                *guard = None;
                return InhibitStatus::default();
            }
            return InhibitStatus {
                active: true,
                since: Some(handle.since.clone()),
                reason: handle.reason.clone(),
                pid: Some(handle.child.id()),
            };
        }
        InhibitStatus::default()
    }

    pub fn set_enabled(&self, enable: bool, reason: Option<&str>) -> CoreResult<InhibitStatus> {
        if !enable {
            self.release();
            return Ok(InhibitStatus::default());
        }

        #[cfg(target_os = "linux")]
        {
            let mut guard = self.active.lock();
            if let Some(ref mut existing) = *guard {
                if existing.child.try_wait().ok().flatten().is_none() {
                    return Ok(InhibitStatus {
                        active: true,
                        since: Some(existing.since.clone()),
                        reason: existing.reason.clone(),
                        pid: Some(existing.child.id()),
                    });
                }
                *guard = None;
            }

            let why = reason
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("LinDeck temporary keep-awake")
                .to_string();

            let mut child = host_command("systemd-inhibit")
                .args([
                    "--what=idle:sleep",
                    "--who=LinDeck",
                    &format!("--why={}", why),
                    "--mode=block",
                    "cat",
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| CoreError::CommandFailed(format!("Failed to launch systemd-inhibit: {}", e)))?;

            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| CoreError::CommandFailed("Could not attach inhibit pipe".into()))?;
            let pid = child.id();
            let since = Utc::now().to_rfc3339();

            *guard = Some(ActiveInhibit {
                child,
                _stdin: stdin,
                since: since.clone(),
                reason: why.clone(),
            });

            Ok(InhibitStatus {
                active: true,
                since: Some(since),
                reason: why,
                pid: Some(pid),
            })
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = reason;
            Err(CoreError::UnsupportedPlatform(
                "systemd-inhibit is only available on Linux".into(),
            ))
        }
    }

    pub fn release(&self) {
        let mut guard = self.active.lock();
        if let Some(mut handle) = guard.take() {
            drop(handle._stdin);
            let _ = handle.child.kill();
            let _ = handle.child.wait();
        }
    }
}

impl Drop for InhibitManager {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(any(target_os = "linux", test))]
fn build_systemctl_command(args: &[&str]) -> std::process::Command {
    let mut cmd = host_command("systemctl");
    cmd.env("LC_ALL", "C").env("LANG", "C").args(args);
    cmd
}

pub fn query_ssh_status() -> SshStatus {
    #[cfg(target_os = "linux")]
    {
        let unit = detect_ssh_unit_name();
        let active_out = run_command_with_timeout(
            build_systemctl_command(&["is-active", &unit]),
            Duration::from_secs(5),
        );
        let enabled_out = run_command_with_timeout(
            build_systemctl_command(&["is-enabled", &unit]),
            Duration::from_secs(5),
        );

        let (available, active, active_txt) = match active_out {
            Ok(out) => {
                let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
                (true, txt == "active", txt)
            }
            Err(e) => (false, false, e.to_string()),
        };

        let enabled = enabled_out
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
            .unwrap_or(false);

        SshStatus {
            unit_name: unit,
            active,
            enabled,
            available,
            detail: active_txt,
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        SshStatus {
            unit_name: "sshd.service".into(),
            active: false,
            enabled: false,
            available: false,
            detail: "non-Linux host".into(),
        }
    }
}

#[cfg(target_os = "linux")]
fn detect_ssh_unit_name() -> String {
    if let Ok(out) = run_command_with_timeout(
        build_systemctl_command(&["list-unit-files", "sshd.service", "ssh.service", "--no-legend"]),
        Duration::from_secs(5),
    ) {
        let text = String::from_utf8_lossy(&out.stdout);
        if text.lines().any(|l| l.starts_with("sshd.service")) {
            return "sshd.service".into();
        }
        if text.lines().any(|l| l.starts_with("ssh.service")) {
            return "ssh.service".into();
        }
    }
    "sshd.service".into()
}

pub fn set_ssh_enabled(enable: bool) -> CoreResult<SshStatus> {
    #[cfg(target_os = "linux")]
    {
        let unit = detect_ssh_unit_name();
        let args = validate_pkexec_systemctl_args(enable, &unit)?;
        let mut cmd = host_command("pkexec");
        cmd.args(&args);
        let out = run_command_with_timeout(cmd, Duration::from_secs(120))
            .map_err(|e| CoreError::CommandFailed(format!("Failed to invoke pkexec: {}", e)))?;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if stderr.is_empty() {
                "pkexec authorization cancelled or failed".into()
            } else {
                stderr
            }));
        }
        Ok(query_ssh_status())
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = enable;
        Err(CoreError::UnsupportedPlatform(
            "sshd toggle via pkexec is only available on Linux".into(),
        ))
    }
}

pub fn launch_bento_shortcut(kind: &str, target: &str) -> CoreResult<String> {
    let validated = validate_bento_target(kind, target)?;

    #[cfg(target_os = "linux")]
    {
        match kind {
            "directory" => {
                let expanded = expand_user_path(&validated);
                if !expanded.exists() {
                    return Err(CoreError::NotFound(format!(
                        "Directory does not exist: {}",
                        expanded.display()
                    )));
                }
                host_command("xdg-open")
                    .arg(&expanded)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map_err(|e| CoreError::CommandFailed(format!("xdg-open failed: {}", e)))?;
                Ok(format!("Opened {}", expanded.display()))
            }
            "desktop" => {
                if validated.starts_with('/') || validated.starts_with("~/") {
                    let expanded = expand_user_path(&validated);
                    let content = std::fs::read_to_string(&expanded)?;
                    let (prog, args) = parse_desktop_exec(&content).ok_or_else(|| {
                        CoreError::InvalidInput("Missing valid Exec= entry in .desktop file".into())
                    })?;
                    host_command(&prog)
                        .args(&args)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                        .map_err(|e| CoreError::CommandFailed(format!("Failed to launch {}: {}", prog, e)))?;
                    Ok(format!("Launched {}", prog))
                } else {
                    host_command("gtk-launch")
                        .arg(&validated)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                        .map_err(|e| CoreError::CommandFailed(format!("gtk-launch failed: {}", e)))?;
                    Ok(format!("Launched {}", validated))
                }
            }
            "appimage" | "script" => {
                let expanded = expand_user_path(&validated);
                if !expanded.exists() {
                    return Err(CoreError::NotFound(format!(
                        "File does not exist: {}",
                        expanded.display()
                    )));
                }
                host_command(&expanded)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map_err(|e| {
                        CoreError::CommandFailed(format!(
                            "Failed to launch {} (check chmod +x): {}",
                            expanded.display(),
                            e
                        ))
                    })?;
                Ok(format!("Launched {}", expanded.display()))
            }
            _ => Err(CoreError::InvalidInput(format!("Unsupported kind: {}", kind))),
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(format!(
            "Launching '{}' ({}) is only supported on Linux",
            validated, kind
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkexec_systemctl_allowlist_blocks_arbitrary_units() {
        assert_eq!(
            validate_pkexec_systemctl_args(true, "sshd.service").unwrap(),
            vec!["systemctl", "enable", "--now", "sshd.service"]
        );
        assert_eq!(
            validate_pkexec_systemctl_args(false, "ssh.service").unwrap(),
            vec!["systemctl", "disable", "--now", "ssh.service"]
        );
        assert_eq!(
            validate_pkexec_systemctl_args(true, "plugin_loader.service").unwrap(),
            vec!["systemctl", "enable", "--now", "plugin_loader.service"]
        );
        assert_eq!(
            validate_pkexec_systemctl_action_args("restart", "plugin_loader.service").unwrap(),
            vec!["systemctl", "restart", "plugin_loader.service"]
        );
        assert!(validate_pkexec_systemctl_action_args("mask", "plugin_loader.service").is_err());
        assert!(validate_pkexec_systemctl_action_args("restart", "systemd-journald.service").is_err());
        assert!(validate_pkexec_systemctl_args(true, "sshd.service; rm -rf /").is_err());
        assert!(validate_pkexec_systemctl_args(true, "systemd-journald.service").is_err());
    }

    #[test]
    fn validates_bento_targets_safely() {
        assert!(validate_bento_target("directory", "~/Downloads").is_ok());
        assert!(validate_bento_target("appimage", "~/Applications/LinDeck.AppImage").is_ok());
        assert!(validate_bento_target("appimage", "~/Applications/not-an-image.bin").is_err());
        assert!(validate_bento_target("desktop", "org.kde.konsole.desktop").is_ok());
        assert!(validate_bento_target("desktop", "konsole; rm -rf /").is_err());
        assert!(validate_bento_target("script", "relative/path.sh").is_err());
    }

    #[test]
    fn parses_xdg_desktop_exec_and_strips_field_codes() {
        let desktop = r#"
[Desktop Entry]
Type=Application
Name=Konsole
Exec="/usr/bin/konsole" --workdir %f --new-tab %U
"#;
        let (prog, args) = parse_desktop_exec(desktop).expect("parse exec");
        assert_eq!(prog, "/usr/bin/konsole");
        assert_eq!(args, vec!["--workdir", "--new-tab"]);
    }

    #[test]
    fn systemctl_command_forces_c_locale() {
        use std::collections::HashMap;
        use std::ffi::OsStr;
        let cmd = build_systemctl_command(&["is-active", "sshd.service"]);
        let envs: HashMap<&OsStr, Option<&OsStr>> = cmd.get_envs().collect();
        assert_eq!(envs.get(OsStr::new("LC_ALL")).copied(), Some(Some(OsStr::new("C"))));
        assert_eq!(envs.get(OsStr::new("LANG")).copied(), Some(Some(OsStr::new("C"))));
    }
}
