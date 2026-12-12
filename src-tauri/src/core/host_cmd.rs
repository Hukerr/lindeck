//! Host command builder that strips AppImage runtime environment pollution.
//!
//! Inside a Tauri v2 AppImage built on Ubuntu 22.04, `LD_LIBRARY_PATH` and related
//! loader/toolkit variables point into `$APPDIR/usr/lib`. When LinDeck spawns
//! SteamOS (Arch-based) host binaries such as `curl`, `ping`, `nmcli`, `ss`,
//! `lsblk`, `systemctl`, `pkexec`, `systemd-inhibit`, `dolphin`, `xdg-open`, or
//! `gtk-launch`, inheriting Ubuntu's older `libcrypto.so.3` / `libcurl` /
//! `libstdc++` causes immediate dynamic-linker crashes.
//!
//! All external host commands under `core/` should be built via [`host_command`]
//! so child processes run with a clean host dynamic-linker environment.

use std::ffi::OsStr;
use std::process::Command;

/// Environment variables injected or overridden by AppImage / linuxdeploy runtimes
/// that must be stripped before spawning SteamOS / Linux host binaries.
pub const SANITIZED_ENV_VARS: &[&str] = &[
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "QT_PLUGIN_PATH",
    "QML2_IMPORT_PATH",
    "GTK_PATH",
    "GIO_EXTRA_MODULES",
    "APPDIR",
    "APPIMAGE_LD_LIBRARY_PATH",
    "OPENSSL_CONF",
];

/// Construct a [`Command`] for a host binary with AppImage loader/toolkit
/// environment variables removed, restoring `ORIG_LD_LIBRARY_PATH` if present
/// and non-empty.
pub fn host_command<S: AsRef<OsStr>>(program: S) -> Command {
    let orig_ld = std::env::var_os("ORIG_LD_LIBRARY_PATH");
    build_host_command_with_orig_ld(program, orig_ld.as_deref())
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
        if !orig.is_empty() && !orig.to_string_lossy().trim().is_empty() {
            cmd.env("LD_LIBRARY_PATH", orig);
        }
    }
    cmd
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
        assert_eq!(envs.get(OsStr::new("OPENSSL_CONF")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("QT_PLUGIN_PATH")).copied(), Some(None));
        assert_eq!(envs.get(OsStr::new("GIO_EXTRA_MODULES")).copied(), Some(None));

        let path = PathBuf::from("/usr/bin/xdg-open");
        let cmd_path = host_command(&path);
        assert_eq!(cmd_path.get_program(), path.as_os_str());
    }
}
