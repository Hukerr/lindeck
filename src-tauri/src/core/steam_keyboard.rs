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
    ibus_owner: Option<bool>,
    empty_registry: bool,
    stale_record: bool,
    collision: bool,
    fcitx_owns: bool,
    frontend: Option<bool>,
    managed: bool,
}

// Only the current Wayland socket has a deterministic, unambiguous filename.
// Do not enumerate other sessions, parse shell assignments or accept URLs here.
#[cfg(any(target_os = "linux", test))]
fn record_name(machine: &str, display: &str) -> Option<String> {
    let number = display.strip_prefix("wayland-")?;
    if machine.len() != 32
        || !machine.bytes().all(|b| b.is_ascii_hexdigit())
        || number.is_empty()
        || number.len() > 4
        || !number.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(format!("{machine}-unix-{display}"))
}

#[cfg(any(target_os = "linux", test))]
fn session_address(address: &str, uid: u32) -> bool {
    let expected = format!("unix:path=/run/user/{uid}/bus");
    address == expected
        || address
            .strip_prefix(&expected)
            .and_then(|s| s.strip_prefix(",guid="))
            .is_some_and(|guid| guid.len() == 32 && guid.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(any(target_os = "linux", test))]
fn stale_fcitx_record(bytes: &[u8], uid: u32) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    if bytes.len() > 4096 || text.contains('\0') {
        return false;
    }
    let (mut pid, mut address) = (false, false);
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        match line.split_once('=') {
            Some(("IBUS_DAEMON_PID", "0")) if !pid => pid = true,
            Some(("IBUS_ADDRESS", value)) if !address && session_address(value, uid) => {
                address = true
            }
            _ => return false,
        }
    }
    pid && address
}

#[cfg(any(target_os = "linux", test))]
fn failed_collision(status: &str, journal: &str) -> bool {
    status.lines().any(|line| line == "LoadState=loaded")
        && status.lines().any(|line| line == "ActiveState=failed")
        && journal
            .to_ascii_lowercase()
            .contains("current session already has an ibus-daemon")
}

#[cfg(any(target_os = "linux", test))]
fn stale_repair_allowed(f: &Facts) -> bool {
    f.ibus
        && f.pinyin
        && f.registry.is_none()
        && f.empty_registry
        && f.native_running == Some(false)
        && f.ibus_owner == Some(false)
        && !f.fcitx_owns
        && f.frontend == Some(false)
        && f.stale_record
        && f.collision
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
    addon_enabled(reply, "ibusfrontend")
}

#[cfg(any(target_os = "linux", test))]
fn addon_enabled(reply: &str, name: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(reply).ok()?;
    if value["type"] != "a(sssibb)" {
        return None;
    }
    let rows = value["data"][0].as_array()?;
    rows.iter().find(|row| row[0] == name)?[5].as_bool()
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
    } else if stale_repair_allowed(&f) {
        (
            "stale",
            "repair_stale",
            "Fcitx5 已停用兼容接口，但旧连接记录仍让系统 IBus 误以为服务已在运行。",
        )
    } else if f.stale_record && !f.collision {
        ("unknown", "none", "发现旧连接记录，但服务状态或本次启动日志未证实冲突。已保留原文件，请重新进入桌面后复检。")
    } else if f.stale_record {
        (
            "unknown",
            "none",
            "未能确认旧连接记录可以安全隔离。未改动文件，请重新进入桌面后复检。",
        )
    } else if f.collision {
        (
            "unknown",
            "none",
            "IBus 服务启动冲突，但未确认当前桌面的连接记录已失效。未改动文件，请重新登录桌面。",
        )
    } else if f.native_running == Some(false) && !f.fcitx_owns && f.ibus_owner == Some(false) {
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
    use std::{fs, path::Path, time::Duration};

    const OVERRIDE: &str = "steam_keyboard_disabled_ibusfrontend_v1";
    const FCITX: &str = "org.fcitx.Fcitx5";
    const IBUS: &str = "org.freedesktop.IBus";
    const DAEMON: &str = "/usr/bin/ibus-daemon";
    const TOOL: &str = "/usr/bin/ibus";
    const UNIT: &str = "app-ibus@autostart.service";

    // Keep each directory pinned while resolving its children. Only the final
    // component is looked up by name, and O_NOFOLLOW applies at every step.
    mod recovery {
        use super::*;
        use std::ffi::CString;
        use std::fs::{File, OpenOptions};
        use std::io::{self, Read};
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
        use std::path::PathBuf;

        fn child(dir: &File, name: &str) -> PathBuf {
            PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name)
        }

        fn directory(path: &Path, create: bool) -> io::Result<File> {
            if create {
                if let Err(e) = fs::DirBuilder::new().mode(0o700).create(path) {
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e);
                    }
                }
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path)?;
            let meta = file.metadata()?;
            if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o002 != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(file)
        }

        fn snapshot(path: &Path) -> io::Result<(File, Vec<u8>)> {
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)?;
            let meta = file.metadata()?;
            if !meta.is_file()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.nlink() != 1
                || meta.len() > 4096
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut data = Vec::new();
            (&file).take(4097).read_to_end(&mut data)?;
            if data.len() as u64 != meta.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok((file, data))
        }

        // Atomic no-clobber for both quarantine and rollback. In particular,
        // never replace a new address published by another IBus instance.
        fn move_record(from: &File, old: &str, to: &File, new: &str) -> io::Result<()> {
            let old = CString::new(old)?;
            let new = CString::new(new)?;
            // SAFETY: the borrowed directory handles and NUL-terminated
            // single-component names remain valid throughout the call.
            let rc = unsafe {
                libc::renameat2(
                    from.as_raw_fd(),
                    old.as_ptr(),
                    to.as_raw_fd(),
                    new.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            };
            if rc != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub(super) struct Record {
            root: PathBuf,
            home: File,
            bus: File,
            name: String,
            original: File,
            bytes: Vec<u8>,
        }

        impl Record {
            fn open(home: &Path, machine: &str, display: &str) -> io::Result<Self> {
                let name = record_name(machine, display).ok_or(io::ErrorKind::InvalidInput)?;
                if !home.is_absolute() || home == Path::new("/") || fs::canonicalize(home)? != home
                {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                let root = home.to_owned();
                let home = directory(home, false)?;
                let config = directory(&child(&home, ".config"), false)?;
                let ibus = directory(&child(&config, "ibus"), false)?;
                let bus = directory(&child(&ibus, "bus"), false)?;
                let (original, bytes) = snapshot(&child(&bus, &name))?;
                if !stale_fcitx_record(&bytes, unsafe { libc::geteuid() }) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Ok(Self {
                    root,
                    home,
                    bus,
                    name,
                    original,
                    bytes,
                })
            }

            pub(super) fn current() -> Option<Self> {
                let home = PathBuf::from(std::env::var_os("HOME")?);
                let uid = unsafe { libc::geteuid() };
                if std::env::var("XDG_SESSION_TYPE").ok().as_deref() != Some("wayland")
                    || ["IBUS_ADDRESS", "IBUS_ADDRESS_FILE", "IBUS_USE_PORTAL"]
                        .iter()
                        .any(|key| std::env::var_os(key).is_some())
                    || std::env::var_os("XDG_CONFIG_HOME")
                        .is_some_and(|p| Path::new(&p) != home.join(".config"))
                    || std::env::var("XDG_RUNTIME_DIR").ok()? != format!("/run/user/{uid}")
                    || !session_address(&std::env::var("DBUS_SESSION_BUS_ADDRESS").ok()?, uid)
                {
                    return None;
                }
                let machine = fs::read_to_string("/etc/machine-id").ok()?;
                Self::open(
                    &home,
                    machine.trim(),
                    &std::env::var("WAYLAND_DISPLAY").ok()?,
                )
                .ok()
            }

            fn unchanged(&self, dir: &File, name: &str) -> bool {
                let Ok((now, data)) = snapshot(&child(dir, name)) else {
                    return false;
                };
                let (Ok(old), Ok(new)) = (self.original.metadata(), now.metadata()) else {
                    return false;
                };
                old.dev() == new.dev() && old.ino() == new.ino() && data == self.bytes
            }

            fn at_expected_path(&self, dir: &File, rel: &str) -> bool {
                fs::read_link(format!("/proc/self/fd/{}", dir.as_raw_fd()))
                    .is_ok_and(|path| path == self.root.join(rel))
            }

            pub(super) fn vacant(&self) -> bool {
                self.at_expected_path(&self.bus, ".config/ibus/bus")
                    && fs::symlink_metadata(child(&self.bus, &self.name))
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            }

            pub(super) fn repair(
                &self,
                start_and_verify: impl FnOnce() -> bool,
            ) -> CoreResult<ImeActionResult> {
                if !self.at_expected_path(&self.bus, ".config/ibus/bus")
                    || !self.unchanged(&self.bus, &self.name)
                {
                    return Err(CoreError::InvalidInput(
                        "连接记录已变化，请重新检查。".into(),
                    ));
                }
                let local = directory(&child(&self.home, ".local"), true)?;
                let state = directory(&child(&local, "state"), true)?;
                let app = directory(&child(&state, "lindeck"), true)?;
                let backups = directory(&child(&app, "ibus-recovery"), true)?;
                if backups.metadata()?.mode() & 0o077 != 0
                    || !self.at_expected_path(&backups, ".local/state/lindeck/ibus-recovery")
                    || !self.unchanged(&self.bus, &self.name)
                {
                    return Err(CoreError::InvalidInput(
                        "备份目录权限异常或记录已变化，请重新检查。".into(),
                    ));
                }
                let backup = format!("{}.bak", uuid::Uuid::new_v4());
                let detail = Some(format!(
                    "备份位于 ~/.local/state/lindeck/ibus-recovery/{backup}"
                ));
                move_record(&self.bus, &self.name, &backups, &backup)?;
                // Close the check/rename race before ever asking systemd to start.
                let moved_original = self.unchanged(&backups, &backup);
                if moved_original && self.vacant() && start_and_verify() {
                    return Ok(ImeActionResult {
                        ok: true,
                        message: "已隔离失效记录，系统 IBus 拼音已注册。".into(),
                        detail,
                    });
                }
                if (!moved_original || self.unchanged(&backups, &backup))
                    && move_record(&backups, &backup, &self.bus, &self.name).is_ok()
                {
                    return Ok(ImeActionResult {
                        ok: false,
                        message: "未能确认系统拼音可用，已放回原记录。请重新进入桌面后复检。"
                            .into(),
                        detail: None,
                    });
                }
                Ok(ImeActionResult {
                    ok: false,
                    message: "未能确认修复成功，已保留备份，未覆盖当前连接记录。".into(),
                    detail,
                })
            }
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use crate::core::save_archive::StagingDirGuard;
            use std::os::unix::fs::symlink;

            const MACHINE: &str = "0123456789abcdef0123456789abcdef";

            fn fixture() -> (StagingDirGuard, PathBuf, Vec<u8>) {
                let tmp = StagingDirGuard::create_in(&std::env::temp_dir()).unwrap();
                let dir = tmp.path.join(".config/ibus/bus");
                fs::create_dir_all(&dir).unwrap();
                let path = dir.join(record_name(MACHINE, "wayland-0").unwrap());
                let uid = unsafe { libc::geteuid() };
                let data =
                    format!("IBUS_ADDRESS=unix:path=/run/user/{uid}/bus\nIBUS_DAEMON_PID=0\n")
                        .into_bytes();
                fs::write(&path, &data).unwrap();
                (tmp, path, data)
            }

            #[test]
            fn moves_only_current_record_and_keeps_verified_backup() {
                let (tmp, path, data) = fixture();
                let other = path.with_file_name(record_name(MACHINE, "wayland-1").unwrap());
                fs::write(&other, b"another session").unwrap();
                let record = Record::open(&tmp.path, MACHINE, "wayland-0").unwrap();
                let result = record
                    .repair(|| {
                        assert!(!path.exists());
                        fs::write(&path, b"new live session").unwrap();
                        true
                    })
                    .unwrap();
                assert!(result.ok);
                let backups = tmp.path.join(".local/state/lindeck/ibus-recovery");
                let saved = fs::read_dir(&backups)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path();
                assert_eq!(fs::metadata(&backups).unwrap().mode() & 0o077, 0);
                assert_eq!(fs::read(saved).unwrap(), data);
                assert_eq!(fs::read(other).unwrap(), b"another session");
                assert_eq!(fs::read(path).unwrap(), b"new live session");
            }

            #[test]
            fn rollback_restores_an_empty_slot_but_never_clobbers_a_new_record() {
                let (tmp, path, data) = fixture();
                let record = Record::open(&tmp.path, MACHINE, "wayland-0").unwrap();
                let failure = record.repair(|| false).unwrap();
                assert!(!failure.ok && failure.detail.is_none());
                assert_eq!(fs::read(&path).unwrap(), data);
                let changed = record
                    .repair(|| {
                        fs::write(&path, b"fresh").unwrap();
                        false
                    })
                    .unwrap();
                assert!(!changed.ok && changed.detail.is_some());
                assert_eq!(fs::read(&path).unwrap(), b"fresh");
            }

            #[test]
            fn refuses_replacement_links_and_unsafe_backup_directory() {
                let (tmp, path, data) = fixture();
                let read = || Record::open(&tmp.path, MACHINE, "wayland-0");
                let record = read().unwrap();
                fs::remove_file(&path).unwrap();
                fs::write(&path, &data).unwrap();
                assert!(record.repair(|| panic!("file replaced")).is_err());
                let target = tmp.path.join("other");
                fs::rename(&path, &target).unwrap();
                symlink(&target, &path).unwrap();
                assert!(read().is_err());
                fs::remove_file(&path).unwrap();
                fs::hard_link(&target, &path).unwrap();
                assert!(read().is_err());
                fs::remove_file(&path).unwrap();
                fs::write(&path, &data).unwrap();
                let backups = tmp.path.join(".local/state/lindeck/ibus-recovery");
                fs::create_dir_all(backups.parent().unwrap()).unwrap();
                symlink(&tmp.path, &backups).unwrap();
                assert!(read()
                    .unwrap()
                    .repair(|| panic!("linked directory"))
                    .is_err());
                assert_eq!(fs::read(&path).unwrap(), data);
                assert_eq!(fs::read(&target).unwrap(), data);
            }
        }
    }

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

    fn registry_probe() -> (Option<bool>, bool) {
        let Some(out) = output(TOOL, &["list-engine", "--name-only"]) else {
            return (None, false); // Timeout or failed execution is not an empty list.
        };
        let names = String::from_utf8_lossy(&out.stdout);
        let empty = matches!(out.status.code(), Some(0 | 1)) && names.trim().is_empty();
        let parsed = if out.status.success() {
            parse_engines(&names)
        } else {
            None
        };
        (parsed, empty)
    }

    fn has_ibus_owner() -> Option<bool> {
        let reply = bus(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            &["s", IBUS],
        )?;
        let value: serde_json::Value = serde_json::from_str(&reply).ok()?;
        value["data"][0].as_bool()
    }

    fn service_collision() -> bool {
        let Some(status) = output(
            "/usr/bin/systemctl",
            &[
                "--user",
                "--no-pager",
                "show",
                UNIT,
                "--property=LoadState,ActiveState,InvocationID",
            ],
        )
        .filter(|out| out.status.success()) else {
            return false;
        };
        let status = String::from_utf8_lossy(&status.stdout);
        if !status.lines().any(|line| line == "ActiveState=failed") {
            return false;
        }
        // Prefer the last invocation ID. A failed unit can also have no ID,
        // in which case restrict the search to this unit and this boot.
        let scope = status
            .lines()
            .find_map(|line| line.strip_prefix("InvocationID="))
            .filter(|id| {
                id.len() == 32
                    && id.bytes().all(|c| c.is_ascii_hexdigit())
                    && id.bytes().any(|c| c != b'0')
            })
            .map(|id| format!("_SYSTEMD_INVOCATION_ID={id}"))
            .unwrap_or_else(|| format!("--unit={UNIT}"));
        output(
            "/usr/bin/journalctl",
            &[
                "--user",
                "--boot",
                "--no-pager",
                "--quiet",
                "--lines=20",
                "--output=cat",
                &scope,
            ],
        )
        .is_some_and(|out| {
            out.status.success() && failed_collision(&status, &String::from_utf8_lossy(&out.stdout))
        })
    }

    fn start_and_verify(record: &recovery::Record, owner: u64, rime: Option<bool>) -> bool {
        // The process and the bus can both change between confirmation and
        // quarantine. Never replace a live daemon or modify Fcitx settings.
        if crate::core::ime::get_ime_task_progress().active
            || bus_owner(FCITX) != Some(owner)
            || get_frontend() != Some(false)
            || native_daemon_running() != Some(false)
            || has_ibus_owner() != Some(false)
            || !record.vacant()
        {
            return false;
        }
        let mut cmd = host_command("/usr/bin/systemctl");
        cmd.args(["--user", "start", UNIT]);
        if !run_command_with_timeout(cmd, Duration::from_secs(12))
            .is_ok_and(|out| out.status.success())
        {
            return false;
        }
        for _ in 0..4 {
            std::thread::sleep(Duration::from_millis(300));
            if registry_probe().0 == Some(true) && native_daemon_running() == Some(true) {
                return bus_owner(FCITX) == Some(owner)
                    && controller("GetAddons", &[]).is_some_and(|reply| {
                        frontend_enabled(&reply) == Some(false)
                            && addon_enabled(&reply, "rime") == rime
                    });
            }
        }
        false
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
        let ((registry, empty_registry), fcitx_owns, frontend, native_running) =
            std::thread::scope(|scope| {
                let engines = scope.spawn(|| {
                    if ibus {
                        registry_probe()
                    } else {
                        (None, false)
                    }
                });
                let daemon = scope.spawn(native_daemon_running);
                // Match local DBus service owners, including a Flatpak's shared proxy.
                // The presence of Fcitx5 or org.freedesktop.IBus by itself proves nothing.
                let owner = bus_owner(FCITX);
                let fcitx_owns = owner.is_some() && owner == bus_owner(IBUS);
                let frontend = owner.and_then(|_| get_frontend());
                (
                    engines.join().unwrap_or_default(),
                    fcitx_owns,
                    frontend,
                    daemon.join().ok().flatten(),
                )
            });
        let ibus_owner = has_ibus_owner();
        let inactive = ibus
            && pinyin
            && registry.is_none()
            && !fcitx_owns
            && native_running == Some(false)
            && ibus_owner == Some(false);
        Ok(evaluate(Facts {
            ibus,
            pinyin,
            registry,
            native_running,
            ibus_owner,
            empty_registry,
            stale_record: inactive && recovery::Record::current().is_some(),
            collision: inactive && service_collision(),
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
        if action == "repair_stale" {
            let changed = || CoreError::InvalidInput("桌面连接状态已变化，请重新检查。".into());
            let record = recovery::Record::current().ok_or_else(changed)?;
            let owner = bus_owner(FCITX).ok_or_else(changed)?;
            let addons = controller("GetAddons", &[]).ok_or_else(changed)?;
            if frontend_enabled(&addons) != Some(false)
                || !service_collision()
                || registry_probe() != (None, true)
                || native_daemon_running() != Some(false)
                || has_ibus_owner() != Some(false)
            {
                return Err(changed());
            }
            let rime = addon_enabled(&addons, "rime");
            return record.repair(|| start_and_verify(&record, owner, rime));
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
                if registry_probe().0 == Some(true) {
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
            "isolate" | "start" | "repair_stale" => self.action == action,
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
            ibus_owner: Some(false),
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
    fn stale_record_is_specific_to_this_display_user_and_session_bus() {
        let machine = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            record_name(machine, "wayland-0").unwrap(),
            format!("{machine}-unix-wayland-0")
        );
        for bad in [
            "../wayland-0",
            "wayland-0/..",
            ":0",
            "wayland-",
            "wayland-1\n",
        ] {
            assert!(record_name(machine, bad).is_none());
        }
        assert!(record_name("../../etc/passwd", "wayland-0").is_none());
        let address = "IBUS_ADDRESS=unix:path=/run/user/1000/bus";
        let valid = format!("# Fcitx\n{address}\nIBUS_DAEMON_PID=0\n");
        assert!(stale_fcitx_record(valid.as_bytes(), 1000));
        assert!(!stale_fcitx_record(valid.as_bytes(), 1001));
        let with_guid = format!("IBUS_DAEMON_PID=0\r\n{address},guid={machine}\r\n");
        assert!(stale_fcitx_record(with_guid.as_bytes(), 1000));
        for bad in [
            format!("{address}\nIBUS_DAEMON_PID=1"),
            format!("{address}\nIBUS_DAEMON_PID=0\nIBUS_DAEMON_PID=0"),
            format!("{address},guid=123\nIBUS_DAEMON_PID=0"),
            format!("{address};unix:path=/tmp/bus\nIBUS_DAEMON_PID=0"),
            format!("{valid}OTHER=1"),
            format!("{valid}{address}"),
            format!("{valid}\0"),
            format!("{valid}#{}", "x".repeat(4096)),
        ] {
            assert!(!stale_fcitx_record(bad.as_bytes(), 1000));
        }
    }

    #[test]
    fn stale_recovery_requires_independent_evidence_and_never_falls_back_to_spawn() {
        let status = "LoadState=loaded\nActiveState=failed\n";
        let error = "ibus-daemon: The current session already has an ibus-daemon.";
        assert!(failed_collision(status, error));
        assert!(!failed_collision(status, ""));
        assert!(!failed_collision(
            "LoadState=loaded\nActiveState=active\n",
            error
        ));
        let stale = || Facts {
            native_running: Some(false),
            frontend: Some(false),
            empty_registry: true,
            stale_record: true,
            collision: true,
            ..installed()
        };
        let report = evaluate(stale());
        assert_eq!(report.state, "stale");
        assert!(report.accepts("repair_stale"));
        assert!(!report.accepts("start"));
        for facts in [
            Facts {
                frontend: None,
                ..stale()
            },
            Facts {
                frontend: Some(true),
                ..stale()
            },
            Facts {
                pinyin: false,
                ..stale()
            },
            Facts {
                ibus: false,
                ..stale()
            },
            Facts {
                ibus_owner: None,
                ..stale()
            },
            Facts {
                ibus_owner: Some(true),
                ..stale()
            },
            Facts {
                fcitx_owns: true,
                ..stale()
            },
            Facts {
                native_running: Some(true),
                ..stale()
            },
            Facts {
                native_running: None,
                ..stale()
            },
            Facts {
                registry: Some(true),
                ..stale()
            },
            Facts {
                registry: Some(false),
                ..stale()
            },
            Facts {
                empty_registry: false,
                ..stale()
            },
            Facts {
                stale_record: false,
                ..stale()
            },
            Facts {
                collision: false,
                ..stale()
            },
        ] {
            let report = evaluate(facts);
            assert!(!report.accepts("repair_stale"));
            assert!(!report.accepts("start"));
        }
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
