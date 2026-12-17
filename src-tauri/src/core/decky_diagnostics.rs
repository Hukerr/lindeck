//! Diagnose the latest Steam UI boot and isolate only confirmed Decky failures.
//! This module never runs a service, mutates plugin files or exports raw logs.

use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[cfg(target_os = "linux")]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

const LOG_LIMIT: usize = 8 * 1024 * 1024;
const CONFIG_LIMIT: usize = 2 * 1024 * 1024;
const STORAGE: &str = ".local/share/lindeck/decky-isolation";
const BOOT: &str = "[Decky:Boot] Frontend init";
static EDIT: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Default, Serialize)]
pub struct DeckyDiagnostics {
    pub webpack_failure: bool,
    pub module_ui: bool,
    pub menu_ready: bool,
    pub failing_plugins: Vec<String>,
    pub isolated_plugins: Vec<String>,
    pub backup: Option<String>,
    pub note: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Isolation {
    backup: String,
    added: Vec<String>,
}

fn unsafe_path(label: &str) -> CoreError {
    CoreError::SecurityViolation(format!("无法安全访问 {label}，请检查目录、链接和文件权限。"))
}

// Pin each directory on Linux. Opening a child relative to /proc/self/fd keeps
// the parent stable even if a user moves the original directory during the edit.
struct Directory {
    #[cfg(target_os = "linux")]
    fd: File,
    #[cfg(not(target_os = "linux"))]
    path: PathBuf,
}

impl Directory {
    fn open(path: &Path) -> CoreResult<Self> {
        if !fs::symlink_metadata(path)?.is_dir() {
            return Err(unsafe_path(&path.to_string_lossy()));
        }
        #[cfg(target_os = "linux")]
        {
            let fd = File::options()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path)?;
            Ok(Self { fd })
        }
        #[cfg(not(target_os = "linux"))]
        Ok(Self { path: path.to_path_buf() })
    }

    fn path(&self) -> PathBuf {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            PathBuf::from(format!("/proc/self/fd/{}", self.fd.as_raw_fd()))
        }
        #[cfg(not(target_os = "linux"))]
        self.path.clone()
    }

    fn descend(&self, relative: &str, create: bool) -> CoreResult<Option<Self>> {
        let mut dir: Option<Self> = None;
        for part in relative.split('/') {
            let path = dir.as_ref().unwrap_or(self).path().join(part);
            dir = Some(match Self::open(&path) {
                Err(CoreError::Io(e)) if e.kind() == ErrorKind::NotFound => {
                    if !create {
                        return Ok(None);
                    }
                    let mut builder = fs::DirBuilder::new();
                    #[cfg(target_os = "linux")]
                    builder.mode(0o700);
                    builder.recursive(false);
                    builder.create(&path)?;
                    Self::open(&path)?
                }
                other => other?,
            });
        }
        Ok(dir)
    }

    fn check_private(&self, label: &str, private: bool) -> CoreResult<()> {
        #[cfg(target_os = "linux")]
        {
            let m = self.fd.metadata()?;
            if m.uid() != unsafe { libc::geteuid() } || m.mode() & (if private { 0o077 } else { 0o022 }) != 0 {
                return Err(unsafe_path(label));
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (label, private);
        Ok(())
    }

    fn read(&self, name: &str, limit: usize, tail: bool, settings: bool) -> CoreResult<Option<Vec<u8>>> {
        let path = self.path().join(name);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Ok(m) if m.is_file() => {}
            _ => return Err(unsafe_path(name)),
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(target_os = "linux")]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let mut file = options.open(&path)?;
        let m = file.metadata()?;
        if !m.is_file() || (!tail && m.len() > limit as u64) {
            return Err(unsafe_path(name));
        }
        #[cfg(target_os = "linux")]
        if settings && (m.nlink() != 1 || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o022 != 0) {
            return Err(unsafe_path(name));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = settings;
        if tail && m.len() > limit as u64 {
            file.seek(SeekFrom::End(-(limit as i64)))?;
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            if !tail {
                return Err(unsafe_path(name));
            }
            bytes.truncate(limit);
        }
        Ok(Some(bytes))
    }

    fn config(&self, name: &str) -> CoreResult<Option<Vec<u8>>> {
        self.read(name, CONFIG_LIMIT, false, true)
    }

    fn replace(&self, name: &str, previous: Option<&[u8]>, bytes: &[u8]) -> CoreResult<()> {
        if bytes.len() > CONFIG_LIMIT {
            return Err(CoreError::InvalidInput("Decky 配置过大，未写入。".into()));
        }
        let tmp = self.path().join(format!(".{}.tmp", Uuid::new_v4()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(target_os = "linux")]
        options.mode(0o600);
        let mut file = options.open(&tmp)?;
        let result = (|| -> CoreResult<()> {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            if self.config(name)?.as_deref() != previous {
                return Err(CoreError::InvalidInput("Decky 配置已变化，请重新检测。".into()));
            }
            fs::rename(&tmp, self.path().join(name))?;
            #[cfg(target_os = "linux")]
            self.fd.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

fn log_tail(logs: &Directory, stem: &str) -> CoreResult<String> {
    let Some(mut bytes) = logs.read(&format!("{stem}.txt"), LOG_LIMIT, true, false)? else {
        return Ok(String::new());
    };
    // Steam rotates logs to <stem>.previous.txt. Keep one bounded tail across
    // both files so a rotation in the middle of a boot does not erase its start.
    if bytes.len() < LOG_LIMIT {
        if let Some(mut previous) = logs.read(
            &format!("{stem}.previous.txt"), LOG_LIMIT - bytes.len(), true, false,
        )? {
            previous.push(b'\n');
            previous.append(&mut bytes);
            bytes = previous;
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn steam_time(line: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(line.strip_prefix('[')?.get(..19)?, "%Y-%m-%d %H:%M:%S").ok()
}

fn cef_time(line: &str, boot: NaiveDateTime) -> Option<NaiveDateTime> {
    // Chromium emits [PID:TID:MMDD/HHMMSS.ffffff:...], with no year.
    let field = line.strip_prefix('[')?.split(':').nth(2)?;
    let (md, hms) = field.split_once('/')?;
    let date = NaiveDate::from_ymd_opt(
        boot.year() + i32::from(boot.month() == 12 && md.starts_with("01")),
        md.get(..2)?.parse().ok()?,
        md.get(2..4)?.parse().ok()?,
    )?;
    date.and_hms_opt(hms.get(..2)?.parse().ok()?, hms.get(2..4)?.parse().ok()?, hms.get(4..6)?.parse().ok()?)
}

fn has_module_ui(html: &str) -> bool {
    let html = html.to_ascii_lowercase().replace('\'', "\"");
    html.split('<').any(|tag| {
        let tag = tag.split('>').next().unwrap_or_default();
        let mut parts = tag.split_ascii_whitespace();
        match parts.next() {
            Some("script") => parts.any(|s| matches!(s, "type=\"module\"" | "type=module")),
            Some("link") => parts.any(|s| matches!(s.trim_end_matches('/'), "rel=\"modulepreload\"" | "rel=modulepreload")),
            _ => false,
        }
    })
}

fn module_ui(home: &Directory) -> CoreResult<bool> {
    let Some(dir) = home.descend(".local/share/Steam/steamui", false)? else {
        return Ok(false);
    };
    Ok(dir.read("index.html", LOG_LIMIT, false, false)?
        .is_some_and(|html| has_module_ui(&String::from_utf8_lossy(&html))))
}

/// Light-weight compatibility probe. No log scan, settings access or network.
pub fn module_ui_in(home_path: &Path) -> CoreResult<bool> {
    module_ui(&Directory::open(home_path)?)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 160 && name.trim() == name
        && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

fn installed_plugins(home: &Directory) -> CoreResult<BTreeMap<String, String>> {
    let mut plugins = BTreeMap::new();
    let Some(root) = home.descend("homebrew/plugins", false)? else { return Ok(plugins) };
    for entry in fs::read_dir(root.path())?.flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(dir) = Directory::open(&entry.path()) else { continue };
        let manifest = |filename| {
            let bytes = dir.read(filename, 256 * 1024, false, false).ok()??;
            serde_json::from_slice::<Value>(&bytes).ok()
        };
        let Some(plugin) = manifest("plugin.json") else { continue };
        let Some(name) = plugin["name"].as_str().filter(|s| valid_name(s)) else { continue };
        let package = manifest("package.json").unwrap_or_default();
        let version = package["version"].as_str().or_else(|| plugin["version"].as_str()).unwrap_or("");
        plugins.insert(name.to_owned(), version.to_owned());
    }
    Ok(plugins)
}

fn stack_plugin(line: &str) -> Option<String> {
    for host in ["http://127.0.0.1:1337/plugins/", "http://localhost:1337/plugins/"] {
        if let Some((_, url)) = line.split_once(host) {
            let (name, _) = url.split_once("/dist/index.js")?;
            return Some(name.replace("%20", " "));
        }
    }
    None
}

fn diagnose(
    web: &str,
    cef: &str,
    installed: &BTreeMap<String, String>,
    report: &mut DeckyDiagnostics,
) {
    let Some(at) = web.rfind(BOOT) else {
        report.note = "最近的 Steam 日志中没有 Decky 前端启动记录，请完全重启 Steam 后重新检测。".into();
        return;
    };
    let start = web[..at].rfind('\n').map_or(0, |idx| idx + 1);
    let latest = &web[start..];
    let boot = steam_time(latest);
    let mut failed = BTreeSet::new();
    let mut repeats: BTreeMap<String, Vec<NaiveDateTime>> = BTreeMap::new();
    let mut pending = None;
    let mut webpack = false;
    for (idx, line) in latest.lines().enumerate() {
        webpack |= line.contains("[Decky:Boot] Setting up Webpack & React globals");
        report.menu_ready |= (line.contains("DeckyQAMState") && line.contains("Adding tab 999 to render array"))
            || (line.contains("TabsHook") && line.contains("Initialized"));
        if let Some((_, message)) = line.split_once("Error loading plugin ") {
            if let Some((name, suffix)) = message.split_once(" (v") {
                if let Some((version, error)) = suffix.split_once(')') {
                    if installed.get(name).is_some_and(|v| v.trim_start_matches('v') == version)
                        && !version.is_empty() && error.contains("Error:")
                    {
                        failed.insert(name.to_owned());
                    }
                }
            }
        }
        // Bind the error only to its own nearby local plugin stack. A lone
        // deprecation warning or unrelated URL never identifies a failure.
        if line.contains("ERROR:") && line.contains("获取perfStore失败") {
            pending = steam_time(line).map(|time| (idx, time));
        }
        if let Some((first, time)) = pending {
            if idx > first + 6 || (idx > first && line.starts_with('[')
                && !line.contains("WARNING:") && !line.contains("获取perfStore失败"))
            {
                pending = None;
            } else if let Some(name) = stack_plugin(line) {
                pending = None;
                if installed.contains_key(&name) {
                    let recent = repeats.entry(name.clone()).or_default();
                    recent.retain(|prior| (0..=10).contains(&(time - *prior).num_seconds()));
                    if !recent.contains(&time) {
                        recent.push(time);
                    }
                    if recent.len() >= 3 {
                        failed.insert(name);
                    }
                }
            }
        }
    }
    report.webpack_failure = !report.menu_ready && webpack && boot.is_some_and(|start| {
        cef.lines().any(|line| {
            line.contains("Cannot read properties of undefined (reading 'push')")
                && (line.contains("http://localhost:1337/frontend/chunk-")
                    || line.contains("http://127.0.0.1:1337/frontend/chunk-"))
                && line.contains(".js")
                && cef_time(line, start).is_some_and(|time| (0..=90).contains(&(time - start).num_seconds()))
        })
    });
    report.failing_plugins = failed.into_iter().collect();
    report.note = if report.webpack_failure {
        "Decky 在初始化 Webpack 时出错，尚未载入菜单。请优先检查 Loader 与 Steam 界面的兼容性。"
    } else if report.menu_ready {
        "最近一次启动日志显示 Decky 已初始化菜单。请在游戏模式按「…」确认入口。"
    } else {
        "已检测到 Decky 启动记录，尚未确认菜单初始化。"
    }.into();
}

fn parse_settings(bytes: &[u8]) -> CoreResult<Value> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| {
        CoreError::InvalidInput("loader.json 不是有效的 JSON，已保留原文件。".into())
    })?;
    if !value.is_object() || value.get("disabled_plugins").is_some_and(|v| {
        !v.as_array().is_some_and(|a| a.iter().all(Value::is_string))
    }) {
        return Err(CoreError::InvalidInput("loader.json 的停用名单格式异常，未修改。".into()));
    }
    Ok(value)
}

fn disabled(settings: &Value) -> impl Iterator<Item = &str> {
    settings["disabled_plugins"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

struct Snapshot {
    settings: Option<Directory>,
    original: Option<Vec<u8>>,
    config: Value,
    marker: Option<Vec<u8>>,
    report: DeckyDiagnostics,
    had_list: bool,
}

fn snapshot(home: &Directory, home_path: &Path) -> CoreResult<Snapshot> {
    let settings = home.descend("homebrew/settings", false)?;
    let original = settings.as_ref().map(|dir| dir.config("loader.json")).transpose()?.flatten();
    let config = parse_settings(original.as_deref().unwrap_or(b"{}"))?;
    let mut report = DeckyDiagnostics::default();
    let mut marker = None;
    let mut had_list = false;
    if let Some(storage) = home.descend(STORAGE, false)? {
        storage.check_private(STORAGE, true)?;
        marker = storage.config("active.json")?;
        if let Some(bytes) = &marker {
            let state: Isolation = serde_json::from_slice(bytes)?;
            let safe_name = state.backup.strip_prefix("loader-")
                .and_then(|name| name.strip_suffix(".json"))
                .and_then(|id| Uuid::parse_str(id).ok())
                .is_some_and(|id| state.backup == format!("loader-{id}.json"));
            if !safe_name || state.added.is_empty() || !state.added.iter().all(|name| valid_name(name)) {
                return Err(unsafe_path("Decky 临时停用记录"));
            }
            let saved = storage.config(&state.backup)?.ok_or_else(|| unsafe_path("Decky 备份"))?;
            let before = parse_settings(&saved)?;
            had_list = before.get("disabled_plugins").is_some();
            // A damaged record may never authorize re-enabling a plugin that
            // was already disabled in the original file.
            if disabled(&before).any(|name| state.added.iter().any(|n| n == name)) {
                return Err(unsafe_path("Decky 临时停用记录与备份不一致"));
            }
            report.isolated_plugins = state.added.into_iter()
                .filter(|name| disabled(&config).any(|item| item == name))
                .collect();
            report.backup = Some(home_path.join(STORAGE).join(state.backup).to_string_lossy().into_owned());
        }
    }

    report.module_ui = module_ui(home)?;
    let (web, cef) = if let Some(logs) = home.descend(".local/share/Steam/logs", false)? {
        (log_tail(&logs, "webhelper_js")?, log_tail(&logs, "cef_log")?)
    } else {
        (String::new(), String::new())
    };
    let mut installed = installed_plugins(home)?;
    for name in disabled(&config) {
        installed.remove(name);
    }
    diagnose(&web, &cef, &installed, &mut report);
    Ok(Snapshot { settings, original, config, marker, report, had_list })
}

fn change(home_path: &Path, isolate: bool, expected: &[String]) -> CoreResult<DeckyDiagnostics> {
    let home = Directory::open(home_path)?;
    home.check_private("用户主目录", false)?;
    let Snapshot { settings, original, mut config, marker, mut report, had_list } =
        snapshot(&home, home_path)?;
    let mut names = if isolate { report.failing_plugins.clone() } else { report.isolated_plugins.clone() };
    names.sort();
    let mut confirmed = expected.to_vec();
    confirmed.sort();
    if names.is_empty() || names != confirmed {
        return Err(CoreError::InvalidInput("插件名单已变化或没有可操作的插件，请重新检测并确认。".into()));
    }
    if isolate && !report.isolated_plugins.is_empty() {
        return Err(CoreError::InvalidInput("请先还原上次临时停用的插件，再重新检测。".into()));
    }
    let settings = settings.ok_or_else(|| unsafe_path("~/homebrew/settings"))?;
    settings.check_private("~/homebrew/settings", false)?;
    let original = original.ok_or_else(|| CoreError::NotFound("未找到 loader.json，请先启动 Decky。".into()))?;
    let storage = home.descend(STORAGE, true)?.ok_or_else(|| unsafe_path(STORAGE))?;
    storage.check_private(STORAGE, true)?;
    let mut list: Vec<String> = disabled(&config).map(str::to_owned).collect();
    if isolate {
        list.extend(names.iter().cloned());
    } else {
        list.retain(|name| !names.contains(name));
    }
    if !isolate && !had_list && list.is_empty() {
        if let Some(obj) = config.as_object_mut() {
            obj.remove("disabled_plugins");
        }
    } else {
        config["disabled_plugins"] = Value::from(list);
    }
    let updated = serde_json::to_vec_pretty(&config)?;
    if isolate {
        // Journal the exact additions before changing Decky's file. On a crash
        // before commit the intersection with the current disabled list is empty.
        let backup = format!("loader-{}.json", Uuid::new_v4());
        let state = Isolation { backup, added: names.clone() };
        storage.replace(&state.backup, None, &original)?;
        storage.replace("active.json", marker.as_deref(), &serde_json::to_vec(&state)?)?;
        report.backup = Some(home_path.join(STORAGE).join(&state.backup).to_string_lossy().into_owned());
    }
    settings.replace("loader.json", Some(&original), &updated)?;
    report.menu_ready = false;
    if isolate {
        report.failing_plugins.clear();
        report.isolated_plugins = names;
        report.note = "已备份 loader.json 并写入临时停用名单。重启 Decky 后生效。".into();
    } else {
        // Never copy the backup over newer settings. Remove only our own additions.
        report.isolated_plugins.clear();
        report.note = "已移除本次添加的停用项，保留了其他插件和设置。重启 Decky 后生效。".into();
        fs::remove_file(storage.path().join("active.json"))?;
    }
    Ok(report)
}

pub fn inspect() -> CoreResult<DeckyDiagnostics> {
    let _guard = EDIT.lock();
    let home = resolve_home_dir();
    Ok(snapshot(&Directory::open(&home)?, &home)?.report)
}

pub fn set_isolated_checked(isolate: bool, expected: &[String]) -> CoreResult<DeckyDiagnostics> {
    let _guard = EDIT.lock();
    change(&resolve_home_dir(), isolate, expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::save_archive::StagingDirGuard;
    use serde_json::json;

    const OLD_BOOT: &str = "[2026-12-18 03:49:29] SteamUI: VERBOSE: [Decky:Boot] Frontend init\n\
        [2026-12-18 03:49:30] SteamUI: VERBOSE: [Decky:Boot] Setting up Webpack & React globals...\n";
    const CEF: &str = "[7847:7847:1218/034930.883117:INFO:CONSOLE(54)] \"Uncaught (in promise) TypeError: Cannot read properties of undefined (reading 'push')\", source: http://localhost:1337/frontend/chunk-CFxgpTYP.js (54)";
    const BOOT_OK: &str = "[2026-12-18 04:00:52] SteamUI: VERBOSE: [Decky:Boot] Frontend init\n\
        [2026-12-18 04:00:53] SteamUI: VERBOSE: %c Decky %c DeckyQAMState %c background: #112233; Adding tab 999 to render array\n";
    const ERROR: &str = "[2026-12-18 04:00:54] SteamUI: ERROR: Error loading plugin Test Deck (v2.0.0) TypeError: Cannot convert undefined or null to object\n";

    fn fixture() -> StagingDirGuard {
        let tmp = StagingDirGuard::create_in(&std::env::temp_dir()).unwrap();
        let home = &tmp.path;
        for dir in [".local/share/Steam/steamui", ".local/share/Steam/logs",
                    "homebrew/settings", "homebrew/plugins/deck-test"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [home.clone(), home.join("homebrew/settings")] {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        fs::write(home.join(".local/share/Steam/steamui/index.html"), r#"<script type="module" src="ui.js">"#).unwrap();
        fs::write(home.join(".local/share/Steam/logs/webhelper_js.txt"), format!("{BOOT_OK}{ERROR}")).unwrap();
        fs::write(home.join("homebrew/plugins/deck-test/plugin.json"), r#"{"name":"Test Deck"}"#).unwrap();
        fs::write(home.join("homebrew/plugins/deck-test/package.json"), r#"{"version":"2.0.0"}"#).unwrap();
        let path = home.join("homebrew/settings/loader.json");
        fs::write(&path, r#"{"disabled_plugins":["Disabled"],"custom":true}"#).unwrap();
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
        }
        tmp
    }

    fn report(path: &Path) -> DeckyDiagnostics {
        snapshot(&Directory::open(path).unwrap(), path).unwrap().report
    }

    #[test]
    fn webpack_requires_a_correlated_local_chunk_failure_during_the_latest_boot() {
        let mut r = DeckyDiagnostics::default();
        diagnose(OLD_BOOT, CEF, &BTreeMap::new(), &mut r);
        assert!(r.webpack_failure);
        assert!(!r.menu_ready);
        for cef in [
            CEF.replace("034930", "034928"),
            CEF.replace("034930", "035930"),
            CEF.replace("localhost", "unrelated.example"),
            CEF.replace("frontend/chunk-", "plugins/Foo/"),
        ] {
            let mut r = DeckyDiagnostics::default();
            diagnose(OLD_BOOT, &cef, &BTreeMap::new(), &mut r);
            assert!(!r.webpack_failure);
        }
        let mut r = DeckyDiagnostics::default();
        diagnose(&format!("{OLD_BOOT}{ERROR}{BOOT_OK}"), CEF,
            &BTreeMap::from([("Test Deck".into(), "2.0.0".into())]), &mut r);
        assert!(r.menu_ready && !r.webpack_failure && r.failing_plugins.is_empty());
        assert!(has_module_ui("<link rel='modulepreload' href='ui.js'>"));
    }

    #[test]
    fn only_repeated_errors_with_their_own_installed_plugin_stack_are_actionable() {
        let installed = BTreeMap::from([("Demo".into(), "1".into()), ("Test Deck".into(), "3.0".into())]);
        let mut log = format!("{BOOT_OK}{ERROR}");
        for second in 54..=56 {
            log.push_str(&format!(
                "[2026-12-18 04:00:{second}] SteamUI: ERROR: 获取perfStore失败\n\
                 [2026-12-18 04:00:{second}] SteamUI: WARNING: %c @decky/ui %c Modules Used in:\n\
                     at Module.findModuleChild (http://localhost:1337/frontend/chunk-LT4clTk1.js:229:115)\n\
                     at prefStore.init (http://127.0.0.1:1337/plugins/Demo/dist/index.js?x)\n"
            ));
            let mut r = DeckyDiagnostics::default();
            diagnose(&log, "", &installed, &mut r);
            assert_eq!(r.failing_plugins.len(), usize::from(second == 56));
        }
        let mut r = DeckyDiagnostics::default();
        diagnose(&log.replace("/plugins/Demo/", "/plugins/NotInstalled/"), "", &installed, &mut r);
        assert!(r.failing_plugins.is_empty());
    }

    #[test]
    fn handles_rotation_and_skips_disabled_plugins_and_stale_boot_errors() {
        let tmp = fixture();
        let logs = tmp.path.join(".local/share/Steam/logs");
        fs::write(logs.join("webhelper_js.previous.txt"), format!("{OLD_BOOT}{ERROR}")).unwrap();
        fs::write(logs.join("webhelper_js.txt"), format!("{BOOT_OK}TabsHook %c Initialized\n")).unwrap();
        fs::write(logs.join("cef_log.txt"), CEF).unwrap();
        let r = report(&tmp.path);
        assert!(r.module_ui && r.menu_ready && !r.webpack_failure && r.failing_plugins.is_empty());
        fs::write(logs.join("webhelper_js.txt"), "TabsHook %c Initialized\n").unwrap();
        let r = report(&tmp.path);
        assert!(r.menu_ready && !r.webpack_failure);
        assert_eq!(r.failing_plugins, ["Test Deck"]);
        fs::write(tmp.path.join("homebrew/settings/loader.json"), r#"{"disabled_plugins":["Test Deck"]}"#).unwrap();
        assert!(report(&tmp.path).failing_plugins.is_empty());
    }

    #[test]
    fn checked_edit_backs_up_exact_bytes_and_restores_only_our_additions() {
        let tmp = fixture();
        let path = tmp.path.join("homebrew/settings/loader.json");
        let before = fs::read(&path).unwrap();
        let r = report(&tmp.path);
        assert_eq!(r.failing_plugins, ["Test Deck"]);
        assert!(change(&tmp.path, true, &["Different".into()]).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        let changed = change(&tmp.path, true, &r.failing_plugins).unwrap();
        let backup = changed.backup.unwrap();
        assert_eq!(fs::read(&backup).unwrap(), before);
        let read = || parse_settings(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(read(), json!({"disabled_plugins":["Disabled","Test Deck"], "custom":true}));
        assert!(change(&tmp.path, true, &r.failing_plugins).is_err());
        assert!(change(&tmp.path, false, &["Disabled".into()]).is_err());
        fs::write(&path, r#"{"disabled_plugins":["AddedLater","Test Deck","Disabled"],"custom":42}"#).unwrap();
        let restored = change(&tmp.path, false, &report(&tmp.path).isolated_plugins).unwrap();
        assert!(restored.isolated_plugins.is_empty());
        assert_eq!(read(), json!({"disabled_plugins":["AddedLater","Disabled"], "custom":42}));
        assert_eq!(fs::read(backup).unwrap(), before);
        assert!(!tmp.path.join(STORAGE).join("active.json").exists());
    }

    #[test]
    fn malformed_settings_and_link_targets_are_never_overwritten() {
        let tmp = fixture();
        let path = tmp.path.join("homebrew/settings/loader.json");
        for original in ["{", "[]", r#"{"disabled_plugins":null}"#, r#"{"disabled_plugins":[2]}"#] {
            fs::write(&path, original).unwrap();
            assert!(change(&tmp.path, true, &["Test Deck".into()]).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            assert!(module_ui_in(&tmp.path).unwrap());
        }
        #[cfg(target_os = "linux")]
        {
            let other = tmp.path.join("other.json");
            fs::write(&other, "{}").unwrap();
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&other, &path).unwrap();
            assert!(change(&tmp.path, true, &["Test Deck".into()]).is_err());
            fs::remove_file(&path).unwrap();
            fs::hard_link(&other, &path).unwrap();
            assert!(change(&tmp.path, true, &["Test Deck".into()]).is_err());
            assert_eq!(fs::read_to_string(other).unwrap(), "{}");
        }
    }
}
