//! The Flathub Moonlight Qt client owns PIN generation, certificates and the stream.
//! LinDeck only supplies typed arguments and reads the result of "list".
use super::{invalid, validate_app, validate_host, Pc};
use crate::core::error::{CoreError, CoreResult};
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::steam_vdf::reap_child_process;
use serde::Serialize;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

pub(super) const FLATPAK: &str = "/usr/bin/flatpak";
pub(super) const APP: &str = "com.moonlight_stream.Moonlight";
const APP_REF: &str = "com.moonlight_stream.Moonlight//stable";
const SOURCE: &str =
    "https://dl.flathub.org/repo/appstream/com.moonlight_stream.Moonlight.flatpakref";

#[derive(Default, Serialize, Debug)]
pub(super) struct Client {
    pub available: bool,
    pub scope: Option<&'static str>,
    pub version: String,
    #[serde(skip)]
    origin: String,
}

#[derive(Serialize, Debug, PartialEq)]
pub(super) struct Found {
    pub name: String,
    pub host: String,
}

fn run(program: &str, args: &[&str], seconds: u64) -> CoreResult<Output> {
    let mut cmd = host_command(program);
    cmd.args(args).env("LC_ALL", "C.UTF-8");
    run_command_with_timeout(cmd, Duration::from_secs(seconds)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::TimedOut {
            CoreError::CommandFailed("操作超时，请检查连接后重试".into())
        } else {
            CoreError::CommandFailed(format!("无法启动 {program}，{error}"))
        }
    })
}

fn flatpak(args: &[&str], seconds: u64) -> CoreResult<String> {
    let output = run(FLATPAK, args, seconds)?;
    if !output.status.success() {
        let hint: String = String::from_utf8_lossy(&output.stderr)
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect();
        return Err(CoreError::CommandFailed(format!(
            "Flatpak 执行失败，请查看网络和软件源。{hint}"
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn installed(text: &str, scope: &'static str) -> Option<Client> {
    text.lines().find_map(|line| {
        let mut fields = line.split('\t').map(str::trim);
        if fields.next()? != APP || fields.next()? != "stable" {
            return None;
        }
        let origin = fields.next()?.to_owned();
        let version = fields.next().unwrap_or_default().to_owned();
        Some(Client {
            available: true,
            scope: Some(scope),
            version,
            origin,
        })
    })
}

pub(super) fn inspect() -> CoreResult<Client> {
    if !Path::new(FLATPAK).is_file() {
        return Ok(Client::default());
    }
    // Prefer the user installation and launch that same scope in both modes.
    for scope in ["--user", "--system"] {
        let text = match flatpak(
            &[
                "list",
                scope,
                "--app",
                "--columns=application,branch,origin,version",
            ],
            8,
        ) {
            Ok(text) => text,
            // Flatpak 1.14 errors on a fresh machine without a system repo.
            Err(_) if scope == "--system" && missing_system_repo() => continue,
            Err(error) => return Err(error),
        };
        if let Some(client) = installed(&text, scope) {
            return Ok(client);
        }
    }
    Ok(Client {
        available: true,
        ..Default::default()
    })
}

fn missing_system_repo() -> bool {
    let root = std::env::var_os("FLATPAK_SYSTEM_DIR").unwrap_or_else(|| "/var/lib/flatpak".into());
    matches!(Path::new(&root).join("repo").try_exists(), Ok(false))
}

impl Client {
    pub(super) fn require(&self) -> CoreResult<&'static str> {
        self.scope
            .ok_or_else(|| invalid("请先安装 Moonlight 稳定版"))
    }

    fn remote(&self) -> CoreResult<&str> {
        if self.origin.starts_with('-')
            || self.origin.is_empty()
            || !self
                .origin
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        {
            return Err(invalid("无法识别 Moonlight 软件源，请在 Discover 中管理"));
        }
        Ok(&self.origin)
    }

    pub fn install(&self) -> CoreResult<()> {
        if !self.available {
            return Err(invalid("系统缺少 Flatpak，请先在桌面模式检查 Discover"));
        }
        if self.scope.is_none() {
            flatpak(
                &[
                    "install",
                    "--user",
                    "--noninteractive",
                    "-y",
                    "--from",
                    SOURCE,
                ],
                900,
            )?;
        }
        Ok(())
    }

    pub fn update_available(&self) -> CoreResult<bool> {
        let text = flatpak(
            &[
                "remote-ls",
                self.require()?,
                "--updates",
                "--app",
                "--columns=application,branch",
                self.remote()?,
            ],
            60,
        )?;
        Ok(text.lines().any(|line| {
            let mut parts = line.split_whitespace();
            parts.next() == Some(APP) && parts.next() == Some("stable")
        }))
    }

    pub fn update(&self, repair: bool) -> CoreResult<()> {
        let scope = self.require()?;
        if repair {
            flatpak(
                &[
                    "install",
                    scope,
                    "--reinstall",
                    "--noninteractive",
                    "-y",
                    "--app",
                    self.remote()?,
                    APP_REF,
                ],
                900,
            )?;
        } else {
            flatpak(
                &["update", scope, "--noninteractive", "-y", "--app", APP_REF],
                900,
            )?;
        }
        Ok(())
    }

    fn invocation(&self) -> CoreResult<Command> {
        let mut cmd = host_command(FLATPAK);
        cmd.args(["run", self.require()?, "--branch=stable", APP]);
        Ok(cmd)
    }

    pub fn open(&self, args: &[String]) -> CoreResult<()> {
        let mut cmd = self.invocation()?;
        cmd.args(args);
        spawn(cmd)
    }

    pub fn apps(&self, host: &str) -> CoreResult<Vec<String>> {
        validate_host(host)?;
        let mut cmd = self.invocation()?;
        // Keep CLI diagnostics predictable without changing the UI or app title encoding.
        cmd.args(["list", host]).env("LC_ALL", "C.UTF-8");
        // Moonlight allows 30 s to find a sleeping computer, then fetches the list.
        let output = run_command_with_timeout(cmd, Duration::from_secs(45)).map_err(|error| {
            let hint = if error.kind() == std::io::ErrorKind::TimedOut {
                "读取超时，请唤醒电脑、确认在同一网络并检查 Windows 防火墙"
            } else {
                "无法启动 Moonlight，请在桌面模式打开客户端或尝试修复"
            };
            CoreError::CommandFailed(hint.into())
        })?;
        if !output.status.success() {
            return Err(CoreError::CommandFailed(
                list_failure_hint(&output.stderr).into(),
            ));
        }
        Ok(parse_apps(&String::from_utf8_lossy(&output.stdout)))
    }
}

pub(super) fn spawn(mut cmd: Command) -> CoreResult<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::sleep(Duration::from_millis(200));
    if let Some(status) = child.try_wait()? {
        if !status.success() {
            return Err(CoreError::CommandFailed(
                "程序启动失败，请先尝试在桌面模式打开或修复".into(),
            ));
        }
    } else {
        reap_child_process(child);
    }
    Ok(())
}

// Moonlight Qt returns the same exit code for an unreachable host and an
// unpaired one. Avoid showing Qt logs, computer names or URLs in the UI.
fn list_failure_hint(stderr: &[u8]) -> &'static str {
    for line in String::from_utf8_lossy(stderr).lines().rev().map(str::trim) {
        if line.starts_with("Failed to connect to ") {
            return "连不上电脑。请确认电脑已开机、地址正确，两端在同一局域网，并检查 Sunshine 或 Apollo 是否正在运行。";
        }
        if line.starts_with("Computer ") && line.contains(" has not been paired.") {
            return "已找到电脑，尚未配对。请先配对，在电脑端输入 Moonlight 显示的 PIN，再读取应用。";
        }
    }
    "读取应用失败。请打开 Moonlight 检查连接和配对状态，再确认电脑端允许访问应用列表。"
}

fn parse_apps(text: &str) -> Vec<String> {
    let mut apps: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        if validate_app(line).is_ok() && !apps.iter().any(|name| name.eq_ignore_ascii_case(line)) {
            apps.push(line.to_owned());
        }
        if apps.len() >= 1024 {
            break;
        }
    }
    apps
}

pub(super) fn stream_args(pc: &Pc, app: &str) -> CoreResult<Vec<String>> {
    validate_host(&pc.host)?;
    validate_app(app)?;
    pc.quality.validate()?;
    if !pc.apps.iter().any(|entry| entry == app) {
        return Err(invalid("请先从这台电脑读取应用，再选择要串流的项目"));
    }
    Ok(vec![
        "stream".into(),
        pc.host.clone(),
        app.into(),
        "--resolution".into(),
        pc.quality.resolution.clone(),
        "--fps".into(),
        pc.quality.fps.to_string(),
        "--bitrate".into(),
        (u32::from(pc.quality.mbps) * 1000).to_string(),
        "--no-quit-after".into(),
    ])
}

// Avahi's parsable format escapes DNS-SD service names as decimal bytes.
fn service_name(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let digits = std::str::from_utf8(bytes.get(i + 1..i + 4)?).ok()?;
            out.push(digits.parse::<u8>().ok()?);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let name = String::from_utf8(out).ok()?;
    Some(name.trim().to_owned())
}

fn parse_services(text: &str) -> Vec<Found> {
    let mut found = Vec::new();
    for line in text.lines() {
        let parts: Vec<_> = line.splitn(10, ';').collect();
        if parts.len() < 9
            || parts[0] != "="
            || parts[2] != "IPv4"
            || parts[4] != "_nvstream._tcp"
            || parts[5] != "local"
        {
            continue;
        }
        let (Ok(ip), Ok(port)) = (parts[7].parse::<Ipv4Addr>(), parts[8].parse::<u16>()) else {
            continue;
        };
        if !ip.is_private() || port != 47989 {
            continue;
        }
        let host = ip.to_string();
        if found.iter().any(|entry: &Found| entry.host == host) {
            continue;
        }
        let name = service_name(parts[3])
            .filter(|name| super::validate_name(name).is_ok())
            .unwrap_or_else(|| host.clone());
        found.push(Found { name, host });
        if found.len() == 32 {
            break;
        }
    }
    found
}

pub(super) fn discover() -> CoreResult<Vec<Found>> {
    let output = run("avahi-browse", &["-rtp", "_nvstream._tcp"], 10).map_err(|_| {
        invalid("本机未能使用 Avahi。可打开 Moonlight 自动发现，或手动填写电脑的 IPv4 地址。")
    })?;
    if !output.status.success() {
        return Err(invalid(
            "局域网发现服务不可用，请打开 Moonlight 或手动填写电脑的 IPv4 地址",
        ));
    }
    Ok(parse_services(&String::from_utf8_lossy(&output.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_non_moonlight_and_non_stable_apps() {
        let sample = format!("{APP}.Debug\tstable\tflathub\t6.2\n{APP}\tbeta\tflathub\t7.0\n");
        assert!(installed(&sample, "--user").is_none());
        // No AppStream metadata yet. Flatpak omits the final tab and version.
        let no_version = installed(&format!("{APP}\tstable\tflathub\n"), "--user").unwrap();
        assert_eq!(no_version.version, "");
        assert_eq!(no_version.require().unwrap(), "--user");
        let row = format!("{sample}{APP}\tstable\tflathub\t6.2.0\n");
        let client = installed(&row, "--system").unwrap();
        assert_eq!(client.version, "6.2.0");
        assert_eq!(client.remote().unwrap(), "flathub");
        assert_eq!(client.scope, Some("--system"));
    }
    #[test]
    fn avahi_only_accepts_resolved_local_stream_services_once() {
        let row = r"=;wifi;IPv4;Gaming\032PC;_nvstream._tcp;local;pc.local;192.168.0.41;47989;";
        let text = [
            row.to_owned(),
            row.replace("wifi", "ethernet"),
            row.replace("0.41;47989", "0.42;47990"),
            row.replace("192.168.", "8.8."),
            row.replace("0.41", "0.43").replace("nvstream", "printer"),
            row.replace("=;", "+;").replace("0.41", "0.44"),
        ]
        .join("\n");
        assert_eq!(
            parse_services(&text),
            vec![Found {
                name: "Gaming PC".into(),
                host: "192.168.0.41".into()
            }]
        );
    }
    #[test]
    fn list_failure_distinguishes_unreachable_from_unpaired_without_exposing_logs() {
        let offline = list_failure_hint(b"Qt Warning: portal\nFailed to connect to 192.168.1.23\n");
        assert!(offline.contains("连不上电脑") && !offline.contains("配对"));
        assert!(!offline.contains("192.168") && !offline.contains("portal"));
        let unpaired = list_failure_hint(
            b"Computer My PC has not been paired. Please open Moonlight to pair before retrieving games list.\n",
        );
        assert!(unpaired.contains("尚未配对") && !unpaired.contains("My PC"));
        assert!(list_failure_hint(b"something else").contains("检查连接"));
    }

    #[test]
    fn list_preserves_spaces_and_localized_titles() {
        assert_eq!(
            parse_apps("Desktop\r\nSteam Big Picture\n\n桌面\n--help\ndesktop\n"),
            ["Desktop", "Steam Big Picture", "桌面"]
        );
    }
}
