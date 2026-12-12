//! Host command builder that strips ALL AppImage / linuxdeploy runtime environment pollution.
//!
//! Inside a Tauri v2 AppImage built on Ubuntu 22.04, `AppRun` / `linuxdeploy` injects not only
//! `LD_LIBRARY_PATH`, but also `PYTHONHOME`, `PYTHONPATH`, `PERLLIB`, `GCONV_PATH`,
//! `GSETTINGS_SCHEMA_DIR`, `GTK_*`, `GDK_PIXBUF_*`, `GST_PLUGIN_*`, `QT_PLUGIN_PATH`, `APPDIR`,
//! `APPIMAGE`, and prepends `/tmp/.mount_*` directories onto `PATH` and `XDG_DATA_DIRS`.
//!
//! When LinDeck spawns SteamOS (Arch-based) host binaries — especially `steam`, Valve `proton`
//! (a Python 3 script!), `SteamLinuxRuntime_sniper`, `curl`, `nmcli`, `pkexec`, `dolphin`,
//! `kdialog`, or even a self-updated AppImage — inheriting Ubuntu's `LD_LIBRARY_PATH` or
//! `PYTHONHOME=/tmp/.mount_LinDec.../usr` causes immediate dynamic-linker or Python `encodings`
//! startup crashes (`exit 1`).
//!
//! All external host commands under `core/` MUST be built via [`host_command`] so child
//! processes always run with a pristine host environment.

use std::ffi::OsStr;
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Environment variables injected or overridden by AppImage / linuxdeploy / Tauri AppRun
/// that must be stripped before spawning SteamOS / Linux host binaries.
pub const SANITIZED_ENV_VARS: &[&str] = &[
    // Dynamic linker & glibc gconv
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "APPIMAGE_LD_LIBRARY_PATH",
    "GCONV_PATH",
    // Python runtime (critical for Valve Proton & host python3 tools!)
    "PYTHONHOME",
    "PYTHONPATH",
    "PYTHONUSERBASE",
    "PYTHONDONTWRITEBYTECODE",
    "PYTHONNOUSERSITE",
    // Perl runtime
    "PERLLIB",
    "PERL5LIB",
    // Qt / GTK / GDK / WebKit / GStreamer / OpenSSL toolkits
    "QT_PLUGIN_PATH",
    "QML2_IMPORT_PATH",
    "GTK_PATH",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE",
    "GDK_PIXBUF_MODULEDIR",
    "GIO_EXTRA_MODULES",
    "GSETTINGS_SCHEMA_DIR",
    "GST_PLUGIN_PATH",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "WEBKIT_EXEC_PATH",
    "OPENSSL_CONF",
    // AppImage runtime metadata
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
];

/// Colon-delimited search-path variables where AppRun prepends `$APPDIR/...` or `/tmp/.mount_...`.
const COLON_PATH_VARS: &[&str] = &["PATH", "XDG_DATA_DIRS", "XDG_CONFIG_DIRS"];

/// Filter out any colon-delimited segment that points inside an AppImage FUSE mount (`/tmp/.mount_*`)
/// or the active `$APPDIR`, preserving all real host directories in original order.
pub fn strip_appimage_mount_paths(raw: &str, appdir: Option<&str>) -> String {
    let appdir_clean = appdir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/'));

    let kept: Vec<&str> = raw
        .split(':')
        .filter(|segment| {
            let trimmed = segment.trim();
            if trimmed.is_empty() {
                return false;
            }
            if trimmed.contains("/.mount_") || trimmed.starts_with("/tmp/.mount_") {
                return false;
            }
            if let Some(ad) = appdir_clean {
                let norm = trimmed.trim_end_matches('/');
                if norm == ad || norm.starts_with(&format!("{}/", ad)) {
                    return false;
                }
            }
            true
        })
        .collect();

    kept.join(":")
}

/// Construct a [`Command`] for a host binary with ALL AppImage loader, Python, toolkit, and
/// `/tmp/.mount_*` path pollution removed, restoring `ORIG_LD_LIBRARY_PATH` if present and non-empty.
pub fn host_command<S: AsRef<OsStr>>(program: S) -> Command {
    let orig_ld = std::env::var_os("ORIG_LD_LIBRARY_PATH");
    let appdir = std::env::var("APPDIR").ok();
    let mut cmd = build_host_command_with_orig_ld(program, orig_ld.as_deref());

    for var in COLON_PATH_VARS {
        if let Ok(val) = std::env::var(var) {
            if val.contains("/.mount_")
                || appdir
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|ad| val.contains(ad))
                    .unwrap_or(false)
            {
                let cleaned = strip_appimage_mount_paths(&val, appdir.as_deref());
                if cleaned.is_empty() {
                    cmd.env_remove(var);
                } else {
                    cmd.env(var, cleaned);
                }
            }
        }
    }

    cmd
}

/// Deterministic inner helper for constructing a sanitized host [`Command`]
/// given an explicit `ORIG_LD_LIBRARY_PATH` value (used for lock-free testing).
pub fn build_host_command_with_orig_ld<S: AsRef<OsStr>>(
    program: S,
    orig_ld_library_path: Option<&OsStr>,
) -> Command {
    let mut cmd = Command::new(program);
    for key in SANITIZED_ENV_VARS {
        cmd.env_remove(key);
    }
    if let Some(orig) = orig_ld_library_path {
        let orig_str = orig.to_string_lossy();
        if !orig_str.trim().is_empty() {
            let cleaned = strip_appimage_mount_paths(&orig_str, None);
            if !cleaned.is_empty() {
                cmd.env("LD_LIBRARY_PATH", cleaned);
            }
        }
    }
    cmd
}

/// Execute a [`Command`] with a hard wall-clock `timeout`, concurrently draining `stdout` and
/// `stderr` on background threads to prevent pipe buffer deadlocks.
///
/// On timeout, the child process is killed and reaped, and `ErrorKind::TimedOut` is returned.
pub fn run_command_with_timeout(mut cmd: Command, timeout: Duration) -> std::io::Result<Output> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || -> Vec<u8> {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || -> Vec<u8> {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let started = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) => {
                let stdout = stdout_handle.join().unwrap_or_default();
                let stderr = stderr_handle.join().unwrap_or_default();
                return Ok(Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            None => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("Host command timed out after {} ms", timeout.as_millis()),
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    #[test]
    fn removes_all_appimage_polluting_env_vars_by_default() {
        let cmd = build_host_command_with_orig_ld("curl", None);
        assert_eq!(cmd.get_program(), OsStr::new("curl"));

        let envs: HashMap<&OsStr, Option<&OsStr>> = cmd.get_envs().collect();
        for key in SANITIZED_ENV_VARS {
            assert_eq!(
                envs.get(OsStr::new(key)).copied(),
                Some(None),
                "expected '{}' to be explicitly removed from child environment",
                key
            );
        }
        // Explicitly assert Python & AppImage vars that previously broke Valve Proton
        assert_eq!(envs.get(OsStr::new("PYTHONHOME")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("PYTHONPATH")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("APPIMAGE")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("GSETTINGS_SCHEMA_DIR")).copied(), Some(None));
    }

    #[test]
    fn restores_orig_ld_library_path_when_non_empty() {
        let orig = OsStr::new("/usr/local/lib:/opt/host/lib");
        let cmd = build_host_command_with_orig_ld("lsblk", Some(orig));
        assert_eq!(cmd.get_program(), OsStr::new("lsblk"));

        let envs: HashMap<&OsStr, Option<&OsStr>> = cmd.get_envs().collect();
        assert_eq!(
            envs.get(OsStr::new("LD_LIBRARY_PATH")).copied(),
            Some(Some(orig)),
            "expected LD_LIBRARY_PATH to be restored from ORIG_LD_LIBRARY_PATH"
        );

        for key in SANITIZED_ENV_VARS {
            if *key == "LD_LIBRARY_PATH" {
                continue;
            }
            assert_eq!(
                envs.get(OsStr::new(key)).copied(),
                Some(None),
                "expected '{}' to remain removed even when ORIG_LD_LIBRARY_PATH is restored",
                key
            );
        }
    }

    #[test]
    fn strips_appimage_mount_segments_from_colon_paths() {
        let raw_path = "/tmp/.mount_LinDecbiBFNK/usr/bin:/tmp/.mount_LinDecFGapOE/usr/sbin:/usr/local/bin:/usr/bin:/bin";
        assert_eq!(
            strip_appimage_mount_paths(raw_path, Some("/tmp/.mount_LinDecbiBFNK")),
            "/usr/local/bin:/usr/bin:/bin"
        );

        let raw_xdg = "/tmp/.mount_LinDecbiBFNK/usr/share:/home/deck/.local/share:/usr/share";
        assert_eq!(
            strip_appimage_mount_paths(raw_xdg, Some("/tmp/.mount_LinDecbiBFNK")),
            "/home/deck/.local/share:/usr/share"
        );

        // Even ORIG_LD_LIBRARY_PATH containing stale /.mount_ segments is scrubbed
        let tainted_orig = OsStr::new("/tmp/.mount_LinDecOLD/usr/lib:/usr/lib");
        let cmd = build_host_command_with_orig_ld("steam", Some(tainted_orig));
        let envs: HashMap<&OsStr, Option<&OsStr>> = cmd.get_envs().collect();
        assert_eq!(
            envs.get(OsStr::new("LD_LIBRARY_PATH")).copied(),
            Some(Some(OsStr::new("/usr/lib")))
        );
    }

    #[test]
    fn ignores_empty_or_whitespace_orig_ld_library_path() {
        for blank in ["", "   ", "\t\n"] {
            let cmd = build_host_command_with_orig_ld("ping", Some(OsStr::new(blank)));
            let envs: HashMap<&OsStr, Option<&OsStr>> = cmd.get_envs().collect();
            assert_eq!(
                envs.get(OsStr::new("LD_LIBRARY_PATH")).copied(),
                Some(None),
                "blank ORIG_LD_LIBRARY_PATH ({:?}) must not restore LD_LIBRARY_PATH",
                blank
            );
        }
    }

    #[test]
    fn host_command_accepts_str_and_pathbuf_and_sanitizes() {
        let cmd_str = host_command("systemctl");
        assert_eq!(cmd_str.get_program(), OsStr::new("systemctl"));
        let envs: HashMap<&OsStr, Option<&OsStr>> = cmd_str.get_envs().collect();
        assert_eq!(envs.get(OsStr::new("APPDIR")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("PYTHONHOME")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("PYTHONPATH")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("OPENSSL_CONF")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("QT_PLUGIN_PATH")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("GIO_EXTRA_MODULES")).copied(), Some(None));

        let path = PathBuf::from("/usr/bin/xdg-open");
        let cmd_path = host_command(&path);
        assert_eq!(cmd_path.get_program(), path.as_os_str());
    }

    #[test]
    fn run_command_with_timeout_completes_and_enforces_deadline() {
        #[cfg(windows)]
        {
            let mut ok_cmd = host_command("cmd");
            ok_cmd.args(["/C", "echo", "lindeck_ok"]);
            let out = run_command_with_timeout(ok_cmd, Duration::from_secs(5)).expect("echo ok");
            assert!(out.status.success());
            assert!(String::from_utf8_lossy(&out.stdout).contains("lindeck_ok"));

            let mut slow_cmd = host_command("ping");
            slow_cmd.args(["-n", "10", "127.0.0.1"]);
            let err = run_command_with_timeout(slow_cmd, Duration::from_millis(80))
                .expect_err("slow command should time out");
            assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        }

        #[cfg(unix)]
        {
            let mut ok_cmd = host_command("sh");
            ok_cmd.args(["-c", "echo lindeck_ok"]);
            let out = run_command_with_timeout(ok_cmd, Duration::from_secs(5)).expect("echo ok");
            assert!(out.status.success());
            assert!(String::from_utf8_lossy(&out.stdout).contains("lindeck_ok"));

            let mut slow_cmd = host_command("sleep");
            slow_cmd.arg("5");
            let err = run_command_with_timeout(slow_cmd, Duration::from_millis(80))
                .expect_err("slow command should time out");
            assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        }
    }
}
