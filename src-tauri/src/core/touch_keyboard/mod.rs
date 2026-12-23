//! Standalone, non-activating Linux desktop keyboard. The host never receives
//! the typed text. Only bundled assets and window controls cross the pipe.
use super::{env::is_gamescope_session, host_cmd::host_command};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const ASSETS: &[&[u8]] = &[
    include_bytes!("pinyin.py"),
    include_bytes!("keyboard.py"),
    include_bytes!("desktop.py"),
    include_bytes!("portal.py"),
    include_bytes!("panel.py"),
    include_bytes!("pinyin.gz"),
];

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Status,
    Show,
    Stop,
}

#[derive(Serialize)]
pub struct Status {
    running: bool,
    wayland: bool,
    unavailable: Option<&'static str>,
}

struct Session {
    input: ChildStdin,
    waiter: std::thread::JoinHandle<()>,
}
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn send_assets(out: &mut impl Write) -> std::io::Result<()> {
    for asset in ASSETS {
        out.write_all(&(asset.len() as u32).to_le_bytes())?;
        out.write_all(asset)?;
    }
    out.flush()
}

fn handshake(child: &mut Child) -> Result<ChildStdin, String> {
    let mut input = child.stdin.take().ok_or("无法连接触屏键盘")?;
    let output = child.stdout.take().ok_or("无法获取触屏键盘状态")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reply = String::new();
        let _ = send_assets(&mut input);
        let _ = BufReader::new(output).read_line(&mut reply);
        let _ = tx.send((input, reply));
    });
    let (input, reply) = rx
        .recv_timeout(Duration::from_secs(8))
        .map_err(|_| "触屏键盘启动超时，请重新打开")?;
    match reply.trim() {
        "ready" => Ok(input),
        "library" => Err("请检查桌面系统的 GTK 3、Pango 和 X11 运行库".into()),
        "display" => Err("无法连接桌面，请检查 X11 或 XWayland".into()),
        _ => Err("触屏键盘启动失败，请确认桌面环境和 Python 3 可用".into()),
    }
}

fn launch(wayland: bool, authorize: bool) -> Result<Session, String> {
    let mut cmd = host_command("python3");
    cmd.args(["-I", "-S", "-u", "-c", include_str!("launch.py")]);
    if wayland {
        cmd.arg("--wayland");
        if authorize {
            cmd.arg("--authorize");
        }
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法运行 Python 3，请检查系统环境")?;
    match handshake(&mut child) {
        Ok(input) => Ok(Session {
            input,
            waiter: std::thread::spawn(move || {
                let _ = child.wait();
            }),
        }),
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(err)
        }
    }
}

fn unavailable(linux: bool, gamescope: bool, display: bool) -> Option<&'static str> {
    if !linux || gamescope {
        Some("请在 SteamOS 或 Linux 桌面模式打开触屏键盘")
    } else if !display {
        Some("显示浮窗需要 X11 或 XWayland")
    } else {
        None
    }
}

pub fn control(action: Action, authorize: bool) -> Result<Status, String> {
    let wayland = std::env::var("XDG_SESSION_TYPE")
        .map(|s| s.eq_ignore_ascii_case("wayland"))
        .unwrap_or_else(|_| std::env::var_os("WAYLAND_DISPLAY").is_some());
    let unavailable = unavailable(
        cfg!(target_os = "linux"),
        is_gamescope_session(),
        std::env::var_os("DISPLAY").is_some_and(|s| !s.is_empty()),
    );
    let mut slot = SESSION.lock();
    if slot.as_ref().is_some_and(|s| s.waiter.is_finished()) {
        *slot = None;
    }
    match action {
        Action::Status => {}
        Action::Show => {
            if let Some(reason) = unavailable {
                return Err(reason.into());
            }
            if !slot
                .as_mut()
                .is_some_and(|s| s.input.write_all(b"s").is_ok())
            {
                *slot = Some(launch(wayland, authorize)?);
            }
        }
        Action::Stop => {
            // Closing stdin also stops the popup if the parent exits abruptly.
            *slot = None;
        }
    }
    Ok(Status {
        running: slot.is_some(),
        wayland,
        unavailable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktop_with_display_can_start() {
        assert!(unavailable(false, false, true).is_some());
        assert!(unavailable(true, true, true).is_some());
        assert!(unavailable(true, false, false).is_some());
        assert!(unavailable(true, false, true).is_none());
        assert!(serde_json::from_str::<Action>("\"inject\"").is_err());
    }

    #[test]
    fn child_receives_only_fixed_offline_assets() {
        let mut bytes = Vec::new();
        send_assets(&mut bytes).unwrap();
        let mut input = bytes.as_slice();
        for asset in ASSETS {
            let len = u32::from_le_bytes(input[..4].try_into().unwrap()) as usize;
            assert!(len > 0 && len <= 2_000_000);
            assert_eq!(&input[4..4 + len], *asset);
            input = &input[4 + len..];
        }
        assert!(input.is_empty());
        assert!(ASSETS.last().unwrap().starts_with(&[0x1f, 0x8b]));
    }
}
