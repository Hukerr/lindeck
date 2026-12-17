//! Steam's desktop on-screen keyboard uses an IBus engine named "pinyin".
//! A working Fcitx5/Rime desktop alone does not establish that this engine exists.
//! See https://github.com/ValveSoftware/steam-for-linux/issues/13350 .
use super::db::Database;
use super::error::{CoreError, CoreResult};
use super::ime::ImeActionResult;
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct SteamKeyboardReport {
    state: &'static str,
    message: &'static str,
    ibus_present: bool,
    pinyin_installed: bool,
    pinyin_registered: bool,
    fcitx_owns_ibus: bool,
    ibus_frontend: Option<bool>,
    can_restore: bool,
    action: &'static str,
}

fn unsupported() -> SteamKeyboardReport {
    SteamKeyboardReport {
        state: "unsupported",
        message: "请在 SteamOS 的 KDE 桌面模式中以普通用户检查 Steam + X 中文键盘。",
        action: "none",
        ..Default::default()
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct Facts {
    ibus: bool,
    pinyin: bool,
    // None = could not read the registry; an empty response isn't proof of a missing engine.
    registry: Option<bool>,
    native_running: Option<bool>,
    fcitx_owns: bool,
    frontend: Option<bool>,
    managed: bool,
}

#[cfg(any(target_os = "linux", test))]
fn parse_engines(names: &str) -> Option<bool> {
    let mut names = names
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    names.peek()?;
    Some(names.any(|s| s == "pinyin"))
}

// Controller1.GetAddons returns a(sssibb). Only the final boolean describes
// whether this addon is enabled; the preceding one is "configurable".
#[cfg(any(target_os = "linux", test))]
fn frontend_enabled(reply: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(reply).ok()?;
    if value["type"] != "a(sssibb)" {
        return None;
    }
    let rows = value["data"][0].as_array()?;
    rows.iter().find(|row| row[0] == "ibusfrontend")?[5].as_bool()
}

#[cfg(any(target_os = "linux", test))]
fn evaluate(f: Facts) -> SteamKeyboardReport {
    let (state, action, message) = if f.registry == Some(true) {
        (
            "ready",
            "none",
            "当前会话能找到 Steam 所需的 pinyin 引擎。请在 Steam 键盘里实际试打。",
        )
    } else if !f.ibus || !f.pinyin {
        ("missing", "none", "未找到系统 IBus 或它的 pinyin 组件。请先在当前稳定通道检查 SteamOS 更新。重新部署雾凇词库不能补齐系统引擎。")
    } else if f.fcitx_owns && f.frontend == Some(false) {
        ("relogin", "none", "兼容接口已设为停用，但当前会话仍由 Fcitx5 接管。请保存工作，切回游戏模式再返回桌面复检。")
    } else if f.fcitx_owns && f.frontend == Some(true) && f.registry.is_none() {
        ("conflict", "isolate", "Fcitx5 正在提供 IBus 兼容接口，系统拼音已安装但未能列出引擎。可分开使用，让桌面继续使用 Fcitx5，让 Steam 连接系统 IBus。")
    } else if f.registry == Some(false) {
        ("unknown", "none", "IBus 能列出引擎，但没有名为 pinyin 的项目。libpinyin 和 Rime 是其他引擎。请先重新进入桌面并检查稳定版更新。")
    } else if f.native_running == Some(false) && !f.fcitx_owns {
        (
            "inactive",
            "start",
            "系统拼音已安装，未发现当前用户的 ibus-daemon。可仅在本次桌面会话启动系统 IBus。",
        )
    } else {
        (
            "unknown",
            "none",
            "未能确认 IBus 引擎状态。请保存工作、重新进入桌面再试，不必切换预览通道。",
        )
    };
    SteamKeyboardReport {
        state,
        action,
        message,
        ibus_present: f.ibus || f.registry.is_some(),
        pinyin_installed: f.pinyin || f.registry == Some(true),
        pinyin_registered: f.registry == Some(true),
        fcitx_owns_ibus: f.fcitx_owns,
        ibus_frontend: f.frontend,
        can_restore: f.managed && f.frontend == Some(false),
    }
}

#[cfg(target_os = "linux")]
mod desktop {
    use super::*;
    use crate::core::host_cmd::{host_command, run_command_with_timeout};
    use std::{path::Path, time::Duration};

    const OVERRIDE: &str = "steam_keyboard_disabled_ibusfrontend_v1";
    const FCITX: &str = "org.fcitx.Fcitx5";
    const IBUS: &str = "org.freedesktop.IBus";
    const DAEMON: &str = "/usr/bin/ibus-daemon";
    const TOOL: &str = "/usr/bin/ibus";

    fn available() -> bool {
        let kde = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"]
            .iter()
            .any(|name| {
                let value = std::env::var(name).unwrap_or_default().to_ascii_lowercase();
                value.contains("kde") || value.contains("plasma")
            });
        kde && !crate::core::env::is_gamescope_session()
            && unsafe { libc::geteuid() } != 0
            && std::fs::read_to_string("/etc/os-release")
                .is_ok_and(|s| crate::core::env::parse_os_release(&s).2)
    }

    fn output(bin: &str, args: &[&str]) -> Option<std::process::Output> {
        let mut cmd = host_command(bin);
        cmd.args(args);
        run_command_with_timeout(cmd, Duration::from_secs(3)).ok()
    }

    fn bus(
        service: &str,
        path: &str,
        interface: &str,
        method: &str,
        params: &[&str],
    ) -> Option<String> {
        let mut args = vec![
            "--user",
            "--auto-start=no",
            "--no-pager",
            "--json=short",
            "call",
            service,
            path,
            interface,
            method,
        ];
        args.extend_from_slice(params);
        let out = output("/usr/bin/busctl", &args)?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn bus_owner(service: &str) -> Option<u64> {
        let reply = bus(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            &["s", service],
        )?;
        serde_json::from_str::<serde_json::Value>(&reply).ok()?["data"][0]
            .as_u64()
            .filter(|&n| n > 0)
    }

    fn controller(method: &str, args: &[&str]) -> Option<String> {
        bus(
            FCITX,
            "/controller",
            "org.fcitx.Fcitx.Controller1",
            method,
            args,
        )
    }

    fn get_frontend() -> Option<bool> {
        frontend_enabled(&controller("GetAddons", &[])?)
    }

    fn registry() -> Option<bool> {
        let out = output(TOOL, &["list-engine", "--name-only"])?;
        if !out.status.success() {
            return None;
        }
        parse_engines(&String::from_utf8_lossy(&out.stdout))
    }

    fn native_daemon_running() -> Option<bool> {
        let uid = unsafe { libc::geteuid() }.to_string();
        match output("/usr/bin/pgrep", &["-u", &uid, "-x", "ibus-daemon"])?
            .status
            .code()?
        {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }

    pub(super) fn inspect(db: &Database) -> CoreResult<SteamKeyboardReport> {
        if !available() {
            return Ok(unsupported());
        }
        let managed = db.get_kv::<bool>(OVERRIDE)?;
        let ibus = Path::new(DAEMON).is_file() && Path::new(TOOL).is_file();
        let pinyin = [
            "/usr/lib/ibus/ibus-engine-pinyin",
            "/usr/libexec/ibus-engine-pinyin",
        ]
        .iter()
        .any(|file| Path::new(file).is_file());
        let (registry, fcitx_owns, frontend, native_running) = std::thread::scope(|scope| {
            let engines = scope.spawn(|| if ibus { registry() } else { None });
            let daemon = scope.spawn(native_daemon_running);
            // Match local DBus service owners, including a Flatpak's shared proxy.
            // The presence of Fcitx5 or org.freedesktop.IBus by itself proves nothing.
            let owner = bus_owner(FCITX);
            let fcitx_owns = owner.is_some() && owner == bus_owner(IBUS);
            let frontend = owner.and_then(|_| get_frontend());
            (
                engines.join().ok().flatten(),
                fcitx_owns,
                frontend,
                daemon.join().ok().flatten(),
            )
        });
        Ok(evaluate(Facts {
            ibus,
            pinyin,
            registry,
            native_running,
            fcitx_owns,
            frontend,
            managed,
        }))
    }

    pub(super) fn configure(db: &Database, action: &str) -> CoreResult<ImeActionResult> {
        static LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _lock = LOCK
            .try_lock()
            .ok_or_else(|| CoreError::InvalidInput("正在处理 Steam 软键盘，请稍候".into()))?;
        if crate::core::ime::get_ime_task_progress().active {
            return Err(CoreError::InvalidInput(
                "请等桌面输入法安装完成后再检查".into(),
            ));
        }
        let report = inspect(db)?;
        if !report.accepts(action) {
            return Err(CoreError::InvalidInput(
                "键盘状态不匹配，请重新检查后按检测结果操作".into(),
            ));
        }
        if action == "start" {
            // A temporary daemon only, no --replace, no XIM and no autostart edits.
            let panel = if Path::new("/usr/lib/kimpanel-ibus-panel").is_file() {
                "--panel=/usr/lib/kimpanel-ibus-panel"
            } else {
                "--panel=disable"
            };
            // Do not hold the app's pipes open for the life of the desktop session.
            let mut cmd = host_command(DAEMON);
            cmd.args([panel, "--emoji-extension=disable"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut child = cmd.spawn()?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            let mut registered = false;
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(350));
                if registry() == Some(true) {
                    registered = true;
                    break;
                }
            }
            return Ok(ImeActionResult {
                ok: registered,
                message: if registered {
                    "系统 IBus 拼音已注册。请关闭再打开 Steam + X 试打，如仍无效请重启 Steam。"
                } else {
                    "已请求启动系统 IBus，但复检未确认 pinyin 可用。请重新进入桌面再检查。"
                }
                .into(),
                detail: None,
            });
        }

        // Change only this one addon through the running controller. KWin owns
        // the Wayland socket, so never stop or respawn Fcitx here.
        let restore = action == "restore";
        if !restore {
            // Record intent before the IPC so the user can undo an applied change
            // even when the call times out after saving the configuration.
            db.set_kv(OVERRIDE, &true)?;
        }
        let _ = controller(
            "SetAddonsState",
            &[
                "a(sb)",
                "1",
                "ibusfrontend",
                if restore { "true" } else { "false" },
            ],
        );
        let observed = get_frontend();
        if observed != Some(restore) {
            if !restore && observed == Some(true) {
                // The addon did not change. A future manual disable is not ours to undo.
                db.set_kv(OVERRIDE, &false)?;
            }
            return Err(CoreError::CommandFailed(
                "未确认 Fcitx5 兼容接口修改成功。请在 Fcitx5 高级设置中核对「IBus 前端」。".into(),
            ));
        }
        if restore {
            db.set_kv(OVERRIDE, &false)?;
        }
        Ok(ImeActionResult {
            ok: true,
            message: if restore {
                "已还原 Fcitx5 的 IBus 兼容接口设置。"
            } else {
                "已将 Fcitx5 的 IBus 兼容接口设为停用，桌面 Rime 和 KWin 保持不变。"
            }
            .into(),
            detail: None,
        })
    }
}

#[cfg(any(target_os = "linux", test))]
impl SteamKeyboardReport {
    fn accepts(&self, action: &str) -> bool {
        match action {
            "restore" => self.can_restore,
            "isolate" | "start" => self.action == action,
            _ => false,
        }
    }
}

pub fn inspect(db: &Database) -> CoreResult<SteamKeyboardReport> {
    #[cfg(target_os = "linux")]
    {
        desktop::inspect(db)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = db;
        Ok(unsupported())
    }
}

pub fn configure(db: &Database, action: &str) -> CoreResult<ImeActionResult> {
    #[cfg(target_os = "linux")]
    {
        desktop::configure(db, action)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, action);
        Err(CoreError::UnsupportedPlatform(
            "请在 SteamOS 的 KDE 桌面模式使用".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> Facts {
        Facts {
            ibus: true,
            pinyin: true,
            ..Default::default()
        }
    }

    #[test]
    fn only_exact_steam_pinyin_name_counts() {
        assert_eq!(
            parse_engines("rime\nlibpinyin\npinyin-debug\n"),
            Some(false)
        );
        assert_eq!(parse_engines("xkb:us::eng\npinyin\n"), Some(true));
        assert_eq!(parse_engines("  \n"), None);
    }

    #[test]
    fn read_the_enabled_flag_not_the_configurable_flag() {
        assert_eq!(
            frontend_enabled(
                r#"{"type":"a(sssibb)","data":[[["rime","Rime","",0,false,true],["ibusfrontend","IBus","",1,true,false]]]}"#
            ),
            Some(false)
        );
        assert_eq!(
            frontend_enabled(
                r#"{"type":"a(sssibb)","data":[[["ibusfrontend","IBus","",1,false,true]]]}"#
            ),
            Some(true)
        );
        assert_eq!(frontend_enabled("{}"), None);
        assert_eq!(
            frontend_enabled(r#"{"type":"a(sssibb)","data":[[]]}"#),
            None
        );
    }

    #[test]
    fn running_fcitx_alone_cannot_trigger_a_change() {
        let f = Facts {
            frontend: Some(true),
            ..installed()
        };
        assert_eq!(evaluate(f).state, "unknown");
        let conflict = || Facts {
            frontend: Some(true),
            fcitx_owns: true,
            ..installed()
        };
        let report = evaluate(conflict());
        assert!(report.accepts("isolate"));
        assert!(!report.accepts("restore"));
        assert!(!report.accepts("start"));
        let ready = evaluate(Facts {
            registry: Some(true),
            ..conflict()
        });
        assert_eq!(ready.state, "ready");
        assert!(!ready.accepts("isolate"));
        assert!(!evaluate(Facts {
            pinyin: false,
            ..conflict()
        })
        .accepts("isolate"));
    }

    #[test]
    fn daemon_start_and_restore_are_separate_guarded_actions() {
        let stopped = evaluate(Facts {
            native_running: Some(false),
            ..installed()
        });
        assert!(stopped.accepts("start"));
        assert!(!stopped.accepts("none"));
        assert!(!stopped.accepts("restart"));
        let active = evaluate(Facts {
            native_running: Some(true),
            ..installed()
        });
        assert!(!active.accepts("start"));
        let disabled = || Facts {
            frontend: Some(false),
            fcitx_owns: true,
            ..installed()
        };
        assert!(!evaluate(disabled()).accepts("restore"));
        let changed = evaluate(Facts {
            managed: true,
            ..disabled()
        });
        assert_eq!(changed.state, "relogin");
        assert!(changed.accepts("restore"));
        assert!(!changed.accepts("isolate"));
    }
}
