//! The MAKO Decky release owns its renderer. Never pick a separate render-v* build.
use super::{decode_hex_32, hash_and_verify_plugin_zip, parse_loader_json_state};
use crate::core::{
    db::Database,
    env::{resolve_data_dir, resolve_home_dir},
    error::{CoreError, CoreResult},
};
use chrono::Utc;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

const KEY: &str = "mako_updater_v1";
const DAY: i64 = 86_400;
const MAX_ZIP: u64 = 200 * 1024 * 1024;
const NAME: &str = "MAKO - Frame Generation";
// Offline bootstrap digest for the original v5.9.0 archive.
fn baseline() -> Release {
    Release {
        version: "5.9.0".into(),
        sha256: "0447f2e9ec15a5cdbd6cf45edadbeb566132d9f8ef9c05c9db1a7876c555baca".into(),
        size: 67_809_993,
    }
}
static OPERATION: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Release {
    version: String,
    sha256: String,
    size: u64,
}

fn stable(s: &str) -> Option<Version> {
    Version::parse(s)
        .ok()
        .filter(|v| v.pre.is_empty() && v.build.is_empty())
}

impl Release {
    fn valid(&self) -> bool {
        stable(&self.version).is_some()
            && (1..=MAX_ZIP).contains(&self.size)
            && decode_hex_32(&self.sha256).is_some()
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|c| c.is_ascii_hexdigit())
    }

    fn file(&self) -> String {
        format!("MAKO-Decky-v{}.zip", self.version)
    }

    fn cache(&self) -> CoreResult<PathBuf> {
        if !self.valid() {
            return Err(CoreError::SecurityViolation("MAKO 版本信息无效".into()));
        }
        Ok(resolve_data_dir()
            .join("plugins/mako")
            .join(format!("{}.zip", self.sha256)))
    }

    fn verify(&self, file: &Path) -> CoreResult<()> {
        let meta = fs::symlink_metadata(file)?;
        if !self.valid() || !meta.is_file() || meta.len() != self.size {
            return Err(CoreError::SecurityViolation("MAKO 包长度或类型错误".into()));
        }
        hash_and_verify_plugin_zip(file, decode_hex_32(&self.sha256).as_ref())?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mirror {
    GitCode,
    GitHub,
}

// Keep the hosts and repository names in the client. Neither a downloaded
// index nor persisted updater state can supply an arbitrary URL.
const MIRRORS: [Mirror; 2] = [Mirror::GitCode, Mirror::GitHub];

impl Mirror {
    fn key(self) -> &'static str {
        match self {
            Self::GitCode => "gitcode",
            Self::GitHub => "github",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::GitCode => "GitCode",
            Self::GitHub => "GitHub",
        }
    }

    fn url(self, file: &str) -> String {
        let repo = match self {
            Self::GitCode => super::DEFAULT_GITCODE_OWNER_REPO,
            Self::GitHub => super::GITHUB_OWNER_REPO,
        };
        format!(
            "https://{}.com/{repo}/releases/download/mako-decky/{file}",
            self.key()
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u32,
    tag: String,
    version: String,
    file: String,
    sha256: String,
    size: u64,
}

fn parse_index(raw: &str) -> Option<Release> {
    if raw.len() > 8192 {
        return None;
    }
    let data: Index = serde_json::from_str(raw).ok()?;
    let rel = Release {
        version: data.version,
        sha256: data.sha256,
        size: data.size,
    };
    (data.schema == 1
        && rel.valid()
        && data.tag == format!("plugin-v{}", rel.version)
        && data.file == rel.file()
        && stable(&rel.version) >= stable(&baseline().version))
    .then_some(rel)
}

fn fetch_index(
    known: Option<&Release>,
    mut read: impl FnMut(Mirror, &str) -> Option<String>,
) -> CoreResult<(Release, Mirror)> {
    let floor = known
        .filter(|rel| rel.valid())
        .and_then(|rel| stable(&rel.version));
    for source in MIRRORS {
        let entry = read(source, &source.url("mako.json")).and_then(|raw| parse_index(&raw));
        if let Some(rel) = entry.filter(|r| stable(&r.version) >= floor) {
            return Ok((rel, source));
        }
    }
    Err(CoreError::CommandFailed(
        "LinDeck 的 GitCode 和 GitHub 镜像均未提供有效的 MAKO 版本清单，已保留原记录。".into(),
    ))
}

fn download_verified(
    rel: &Release,
    tmp: &Path,
    mut download: impl FnMut(Mirror, &str, &Path) -> CoreResult<()>,
) -> CoreResult<&'static str> {
    if !rel.valid() {
        return Err(CoreError::SecurityViolation("MAKO 版本信息无效".into()));
    }
    let mut failures = Vec::new();
    for source in MIRRORS {
        match download(source, &source.url(&rel.file()), tmp).and_then(|_| rel.verify(tmp)) {
            Ok(()) => return Ok(source.label()),
            Err(err) => {
                let _ = fs::remove_file(tmp);
                failures.push(format!("{} {err}", source.label()));
            }
        }
    }
    Err(CoreError::CommandFailed(format!(
        "MAKO 下载或校验失败。{}。可将原包放进下载目录后重试。",
        failures.join("。")
    )))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Saved {
    auto_check: bool,
    auto_install: bool,
    last_check: i64,
    last_attempt: i64,
    newest: Option<Release>,
    catalog_source: Option<Mirror>,
    last_auto_attempt: i64,
    current: Option<Release>,
    install_id: Option<String>,
    previous: Option<Release>,
    notice: String,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            auto_check: true,
            auto_install: true,
            last_check: 0,
            last_attempt: 0,
            newest: None,
            catalog_source: None,
            last_auto_attempt: 0,
            current: None,
            install_id: None,
            previous: None,
            notice: String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    Inspect,
    Tick,
    Check,
    Install,
    Adopt,
    Repair,
    Rollback,
    Remove,
    Preferences {
        auto_check: bool,
        auto_install: bool,
    },
}

#[derive(Debug, Default, Serialize)]
pub struct Status {
    installed: Option<String>,
    enabled: bool,
    panel_ready: bool,
    renderer: Option<String>,
    renderer_ready: bool,
    standalone: bool,
    blocked: Option<String>,
    managed: bool,
    latest: Option<String>,
    catalog_source: Option<Mirror>,
    update: bool,
    previous: Option<String>,
    downloaded: bool,
    auto_check: bool,
    auto_install: bool,
    last_check: i64,
    notice: String,
    changed: bool,
}

fn json(file: &Path) -> Value {
    fs::symlink_metadata(file)
        .ok()
        .filter(|m| m.is_file() && m.len() <= 1024 * 1024)
        .and_then(|_| fs::read(file).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn renderer_meta(package: &Value) -> &Value {
    package
        .get("bundled_renderer")
        .unwrap_or(&package["remote_binary"][0])
}

// An external reinstall, even at the same version, needs explicit adoption.
// Moving the plugin between enabled/disabled directories preserves this identity.
fn install_id(home: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(home.join("homebrew/plugins/Mako/package.json")).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!(
            "{}:{}:{}:{}",
            meta.dev(),
            meta.ino(),
            meta.mtime(),
            meta.mtime_nsec()
        ))
    }
    #[cfg(not(unix))]
    {
        Some(format!("{:?}", meta.modified().ok()?))
    }
}

fn matches_renderer(
    home: &Path,
    panel: &Path,
    active: &Value,
    expected: &Value,
    standalone: bool,
) -> bool {
    if !active["version"].is_string()
        || active["version"] != expected["version"]
        || active["owner"] != if standalone { "standalone" } else { "decky" }
    {
        return false;
    }
    // MAKO's payload fingerprint takes precedence over the compressed archive
    // hash. A matching archive alone cannot prove the live files are intact.
    if let Some(fingerprint) = expected.get("payload_sha256hash") {
        let Some(hash) = fingerprint.as_str().filter(|s| decode_hex_32(s).is_some()) else {
            return false;
        };
        if active["payload_sha256hash"] != hash {
            return false;
        }
        if !standalone {
            let Some(name) = expected["name"].as_str() else {
                return false;
            };
            if !name.ends_with(".tar.xz")
                || Path::new(name).file_name().and_then(|f| f.to_str()) != Some(name)
            {
                return false;
            }
            return platform::payload_ready(home, &panel.join("bin").join(name), hash);
        }
    } else if !active["sha256hash"].is_string() || active["sha256hash"] != expected["sha256hash"] {
        return false;
    }
    let lib = if standalone {
        ".local/lib/libmako-render.so"
    } else {
        ".local/share/mako-render/lib/libmako-render.so"
    };
    [
        ".local/bin/mako-run",
        lib,
        ".local/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
    ]
    .iter()
    .all(|file| {
        home.join(file)
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    })
}

fn inspect(home: &Path, saved: &Saved) -> Status {
    let base = home.join("homebrew");
    let root = base.join("plugins/Mako");
    let disabled = base.join("plugins_disabled/Mako");
    let off = disabled.symlink_metadata().is_ok();
    let path = if off { &disabled } else { &root };
    let manifest = json(&path.join("plugin.json"));
    let package = json(&path.join("package.json"));
    let expected = renderer_meta(&package);
    let mut s = Status {
        auto_check: saved.auto_check,
        auto_install: saved.auto_install,
        last_check: saved.last_check,
        catalog_source: saved.catalog_source,
        notice: saved.notice.clone(),
        ..Status::default()
    };
    let loader = fs::read_to_string(base.join("settings/loader.json")).unwrap_or_default();
    let denied = parse_loader_json_state(&loader)
        .1
        .iter()
        .any(|n| n == NAME || n.eq_ignore_ascii_case("Mako"));
    if path.symlink_metadata().is_ok() {
        let official = matches!(
            manifest["name"].as_str(),
            Some(NAME | "MAKO" | "Mako" | "MAKO Decky")
        );
        if !official || path.is_symlink() || (off && root.exists()) {
            s.blocked = Some("Mako 目录已有其他内容或重复安装，请先到已装管理核对。".into());
        } else {
            s.installed = Some(package["version"].as_str().unwrap_or("未知版本").to_owned());
            s.enabled = !off && !denied;
            s.panel_ready = ["main.py", "dist/index.js"].iter().all(|file| {
                path.join(file)
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > 0)
            });
        }
    }
    // Older manual imports may use a renamed directory. Never install a second copy.
    for tree in ["plugins", "plugins_disabled"] {
        let Ok(entries) = fs::read_dir(base.join(tree)) else {
            continue;
        };
        if entries.flatten().any(|item| {
            let name = item.file_name();
            name != "Mako"
                && item.file_type().is_ok_and(|t| t.is_dir())
                && (name.to_string_lossy().eq_ignore_ascii_case("Mako")
                    || json(&item.path().join("plugin.json"))["name"] == NAME)
        }) {
            s.blocked = Some("在其他目录发现 MAKO，请在已装管理中核对，避免重复安装。".into());
        }
    }
    if base
        .join("plugins_disabled")
        .join(super::DECKY_SAFEMODE_MANIFEST_FILE)
        .exists()
    {
        s.blocked = Some("请先退出 Decky 安全模式。".into());
    } else if off || denied {
        s.blocked = Some("MAKO 已停用，请先在已装管理或 Decky 中启用。".into());
    }
    let dir = home.join(".local/share/mako-render");
    let active = json(&dir.join("active-renderer.json"));
    s.renderer = active["version"].as_str().map(str::to_owned);
    s.standalone = active["owner"] == "standalone"
        || (active["owner"] != "decky"
            && (dir.join("installer/installed-files.sha256").exists()
                || home.join(".local/lib/libmako-render.so").is_file()));
    s.renderer_ready = matches_renderer(home, path, &active, expected, s.standalone);
    s.managed = s.enabled
        && manifest["name"] == NAME
        && package["name"] == "mako-plugin"
        && saved.install_id.is_some()
        && saved.install_id == install_id(home)
        && saved
            .current
            .as_ref()
            .is_some_and(|r| r.valid() && Some(&r.version) == s.installed.as_ref());
    if s.managed {
        s.previous = saved
            .previous
            .as_ref()
            .filter(|r| r.cache().is_ok_and(|p| p.is_file()))
            .map(|r| r.version.clone());
    }
    if let Some(rel) = saved.newest.as_ref().filter(|r| r.valid()) {
        s.latest = Some(rel.version.clone());
        s.downloaded = rel.cache().is_ok_and(|p| p.is_file());
        s.update = s
            .installed
            .as_deref()
            .and_then(stable)
            .is_some_and(|v| stable(&rel.version).is_some_and(|new| new > v))
            || (s.managed
                && s.installed.as_ref() == s.latest.as_ref()
                && saved.current.as_ref() != Some(rel));
    }
    s
}

fn due(now: i64, last: i64, interval: i64) -> bool {
    last <= 0 || now < last || now.saturating_sub(last) >= interval
}

fn should_auto(s: &Status) -> bool {
    s.auto_check
        && s.auto_install
        && s.managed
        && s.update
        && s.blocked.is_none()
        && !s.standalone
        && s.panel_ready
        && s.renderer_ready
}

#[cfg(any(target_os = "linux", test))]
fn in_game(env: &[u8]) -> bool {
    env.split(|b| *b == 0).any(|e| {
        [
            b"SteamGameId=".as_slice(),
            b"SteamAppId=",
            b"STEAM_COMPAT_APP_ID=",
        ]
        .iter()
        .any(|prefix| {
            e.strip_prefix(*prefix).is_some_and(|id| {
                id.iter().all(u8::is_ascii_digit) && id.iter().any(|b| *b != b'0')
            })
        })
    })
}

fn check_network(saved: &mut Saved, now: i64) -> CoreResult<()> {
    saved.last_attempt = now;
    let (rel, source) = fetch_index(saved.newest.as_ref(), platform::read_index)?;
    saved.catalog_source = Some(source);
    if saved.newest.as_ref() != Some(&rel) {
        saved.last_auto_attempt = 0;
    }
    saved.newest = Some(rel);
    saved.last_check = now;
    saved.notice.clear();
    Ok(())
}

fn local_zip(home: &Path, rel: &Release) -> Option<PathBuf> {
    if !rel.valid() {
        return None;
    }
    let name = rel.file();
    ["Downloads", "下载"]
        .iter()
        .map(|dir| home.join(dir).join(&name))
        .find(|file| rel.verify(file).is_ok())
}

fn ensure_cached(home: &Path, rel: &Release) -> CoreResult<(PathBuf, &'static str)> {
    let path = rel.cache()?;
    if rel.verify(&path).is_ok() {
        return Ok((path, "本机缓存"));
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.part", uuid::Uuid::new_v4()));
    let result = if let Some(verified) = local_zip(home, rel) {
        fs::copy(verified, &tmp)
            .map_err(CoreError::from)
            .and_then(|_| rel.verify(&tmp))
            .map(|_| "本机下载目录")
    } else {
        download_verified(rel, &tmp, platform::download)
    }
    .and_then(|source| {
        fs::rename(&tmp, &path)?;
        Ok((path, source))
    });
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn keep_releases(saved: &Saved) {
    let dir = resolve_data_dir().join("plugins/mako");
    let Ok(files) = fs::read_dir(dir) else { return };
    for file in files.flatten() {
        let name = file.file_name();
        if let Some(hash) = name.to_str().and_then(|s| s.strip_suffix(".zip")) {
            if hash.len() == 64
                && hash.bytes().all(|c| c.is_ascii_hexdigit())
                && ![&saved.newest, &saved.current, &saved.previous]
                    .into_iter()
                    .flatten()
                    .any(|r| r.sha256 == hash)
            {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

fn apply(home: &Path, saved: &mut Saved, req: &Request) -> CoreResult<bool> {
    let s = inspect(home, saved);
    let automatic = matches!(req, Request::Tick);
    if let Some(reason) = &s.blocked {
        return Err(CoreError::CommandFailed(reason.clone()));
    }
    if s.standalone {
        return Err(CoreError::CommandFailed(
            "检测到独立版渲染器，已保留。请在 MAKO 内核对共享安装。".into(),
        ));
    }
    let needs_adoption = s.installed.is_some() && !s.managed;
    if matches!(req, Request::Adopt) != needs_adoption || (automatic && !should_auto(&s)) {
        return Err(CoreError::CommandFailed(
            "安装状态已改变。请刷新后确认是否交给 LinDeck 管理。".into(),
        ));
    }
    let old = if s.managed {
        saved.current.clone()
    } else {
        None
    };
    let rollback = matches!(req, Request::Rollback);
    let remove = matches!(req, Request::Remove);
    let release = match req {
        Request::Rollback if s.managed => saved.previous.clone(),
        Request::Rollback => None,
        Request::Repair | Request::Remove => old.clone(),
        _ => saved.newest.clone(),
    }
    .ok_or_else(|| CoreError::InvalidInput("没有匹配的受管安装包，请先检查更新。".into()))?;
    if !rollback && !remove && s.installed.as_deref().and_then(stable) > stable(&release.version) {
        return Err(CoreError::InvalidInput("本机版本更新，已阻止降级。".into()));
    }
    let (zip, source) = ensure_cached(home, &release)?;
    // Verify the recovery package before disturbing a known-good pair.
    if let Some(prior) = old.as_ref().filter(|r| **r != release && s.renderer_ready) {
        ensure_cached(home, prior).map_err(|err| {
            CoreError::CommandFailed(format!("无法备好回退包，已保留现有安装。{err}"))
        })?;
    }
    let _decky = super::DECKY_RECOVERY
        .try_lock()
        .ok_or_else(|| CoreError::CommandFailed("Decky 正在处理其他操作，请稍后重试。".into()))?;
    let current = inspect(home, saved);
    if current.installed != s.installed
        || current.managed != s.managed
        || current.blocked.is_some()
        || current.standalone
        || (automatic && !should_auto(&current))
    {
        return Err(CoreError::CommandFailed(
            "MAKO 状态已变，请刷新后重试。".into(),
        ));
    }
    if let Some(why) = platform::defer(home, automatic, false)? {
        if automatic {
            saved.notice = format!("已从{source}取得更新并校验。{why}");
            return Ok(false);
        }
        return Err(CoreError::CommandFailed(why));
    }
    if remove {
        platform::remove(home, &release, &zip)?;
        saved.current = None;
        saved.install_id = None;
        saved.previous = None;
        saved.last_auto_attempt = 0;
        saved.notice = "已卸载面板和原生渲染器，保留游戏配置和共享 Flatpak 扩展。".into();
        return Ok(true);
    }
    let mut recovering = false;
    install_pair(home, saved, old, release, rollback, |rel, replaced| {
        let path = rel.cache()?;
        // A recovery also goes through the same file and permission checks.
        rel.verify(&path)?;
        let result = platform::install(home, rel, &path, automatic, recovering, replaced);
        recovering = true;
        result
    })?;
    saved.notice.push_str(&format!(" 安装包来源为 {source}。"));
    Ok(true)
}

fn install_pair(
    home: &Path,
    saved: &mut Saved,
    old: Option<Release>,
    release: Release,
    rollback: bool,
    mut deploy: impl FnMut(&Release, &mut bool) -> CoreResult<String>,
) -> CoreResult<bool> {
    let mut replaced = false;
    let result = deploy(&release, &mut replaced);
    match result {
        Ok(warning) => {
            if old.as_ref() != Some(&release) {
                saved.previous = old;
            }
            saved.current = Some(release);
            saved.install_id = install_id(home);
            saved.last_auto_attempt = 0;
            if rollback {
                saved.auto_install = false;
            }
            let prefix = if rollback {
                "已回退并暂停自动安装。"
            } else {
                "面板与渲染器已安装。"
            };
            saved.notice = format!("{prefix}{warning}请在游戏模式打开 MAKO。更新后请重启设备。");
            Ok(true)
        }
        Err(err) => {
            if !replaced {
                return Err(err);
            }
            // The helper has already replaced the panel. Replay the verified old
            // pair if possible. Never synthesize a backup from an unknown folder.
            saved.auto_install = false;
            if let Some(previous) = old.filter(|r| *r != release) {
                let recovery = deploy(&previous, &mut false);
                if recovery.is_ok() {
                    saved.install_id = install_id(home);
                    return Err(CoreError::CommandFailed(format!(
                        "更新失败，已恢复上一版并暂停自动安装。{err}"
                    )));
                }
                saved.previous = Some(previous);
            }
            if inspect(home, saved).installed.as_ref() == Some(&release.version) {
                saved.current = Some(release);
                saved.install_id = install_id(home);
            }
            Err(CoreError::CommandFailed(format!(
                "安装未完成，已暂停自动安装。请检查面板和渲染器，使用修复或回退。{err}"
            )))
        }
    }
}

fn process(home: &Path, saved: &mut Saved, req: &Request, now: i64) -> CoreResult<bool> {
    match *req {
        Request::Inspect => (),
        Request::Preferences {
            auto_check,
            auto_install,
        } => {
            saved.auto_check = auto_check;
            saved.auto_install = auto_install && auto_check;
            saved.last_auto_attempt = 0;
            saved.notice.clear();
        }
        Request::Check => check_network(saved, now)?,
        Request::Tick => {
            let s = inspect(home, saved);
            if !saved.auto_check || !s.enabled || s.blocked.is_some() {
                return Ok(false);
            }
            if due(now, saved.last_check, DAY) {
                if !due(now, saved.last_attempt, 3600) {
                    return Ok(false);
                }
                check_network(saved, now)?;
            }
            if should_auto(&inspect(home, saved)) && due(now, saved.last_auto_attempt, 3600) {
                saved.last_auto_attempt = now;
                let result = apply(home, saved, req);
                // A deliberate deferral may be retried when the game exits.
                if matches!(result, Ok(false)) {
                    saved.last_auto_attempt = 0;
                }
                return result;
            }
        }
        _ => {
            if matches!(req, Request::Install | Request::Adopt)
                && (saved.newest.is_none() || due(now, saved.last_check, DAY))
            {
                if let Err(err) = check_network(saved, now) {
                    let release = saved.newest.clone().unwrap_or_else(baseline);
                    if !release.cache().is_ok_and(|p| release.verify(&p).is_ok())
                        && local_zip(home, &release).is_none()
                    {
                        return Err(err);
                    }
                    // Offline bootstrap is not a successful freshness check.
                    saved.newest = Some(release);
                }
            }
            return apply(home, saved, req);
        }
    }
    Ok(false)
}

pub fn run(db: &Database, request: Request) -> CoreResult<Status> {
    let home = resolve_home_dir();
    if matches!(request, Request::Inspect) {
        return Ok(inspect(&home, &db.get_kv(KEY)?));
    }
    let _lock = OPERATION
        .try_lock()
        .ok_or_else(|| CoreError::CommandFailed("MAKO 正在处理其他操作".into()))?;
    let mut saved: Saved = db.get_kv(KEY)?;
    let before = saved.clone();
    let result = process(&home, &mut saved, &request, Utc::now().timestamp());
    if let Err(err) = &result {
        saved.notice = err.to_string();
    }
    if saved != before {
        db.set_kv(KEY, &saved)?;
        if saved.newest != before.newest || saved.current != before.current {
            keep_releases(&saved);
        }
    }
    if result.is_err() || matches!(result, Ok(true)) {
        let _ = db.record_audit(
            "gamemode",
            "mako",
            NAME,
            &format!("{request:?} {}", saved.notice),
            0,
            if result.is_ok() { "ok" } else { "error" },
        );
    }
    let mut status = inspect(&home, &saved);
    status.changed = result?;
    Ok(status)
}

#[cfg(target_os = "linux")]
mod platform {
    use super::super::{
        download_plugin_with_hop_validation, inspect_decky_passwordless_status,
        is_systemd_unit_active, locate_and_validate_staged_plugin, probe_catalog_source_linux,
        require_decky_restart_ready, resolve_plugin_staging_base, run_decky_install_helper,
        uninstall_decky_plugin, TempDirGuard,
    };
    use super::*;
    use crate::core::{env::is_gamescope_session, host_cmd::host_command};

    const BRIDGE: &str = include_str!("mako_renderer.py");

    // A focus tick should not rehash tens of MiB on a handheld. Cache one
    // successful read in memory, bound to the archive, manifest and file stats.
    struct VerifiedPayload {
        archive: PathBuf,
        fingerprint: String,
        files: std::collections::HashMap<PathBuf, (u64, u64, u64, i64)>,
    }

    impl VerifiedPayload {
        fn unchanged(&self) -> bool {
            use std::os::unix::fs::MetadataExt;
            !self.files.is_empty()
                && self.files.iter().all(|(path, saved)| {
                    path.symlink_metadata().is_ok_and(|m| {
                        m.is_file()
                            && (
                                m.dev(),
                                m.ino(),
                                m.len(),
                                m.ctime()
                                    .saturating_mul(1_000_000_000)
                                    .saturating_add(m.ctime_nsec()),
                            ) == *saved
                    })
                })
        }
    }

    pub(super) fn payload_ready(home: &Path, archive: &Path, hash: &str) -> bool {
        static VERIFIED: parking_lot::Mutex<Option<VerifiedPayload>> =
            parking_lot::Mutex::new(None);
        let mut cache = VERIFIED.lock();
        if cache
            .as_ref()
            .is_some_and(|v| v.archive == archive && v.fingerprint == hash && v.unchanged())
        {
            return true;
        }
        let Some(files) = host_command("/usr/bin/python3")
            .args(["-I", "-B", "-c", BRIDGE, "verify"])
            .arg(archive)
            .arg(home)
            .arg(hash)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| serde_json::from_slice(&out.stdout).ok())
        else {
            return false;
        };
        let verified = VerifiedPayload {
            archive: archive.to_owned(),
            fingerprint: hash.to_owned(),
            files,
        };
        if !verified.unchanged() {
            return false;
        }
        *cache = Some(verified);
        true
    }

    pub(super) fn read_index(source: Mirror, url: &str) -> Option<String> {
        probe_catalog_source_linux(source.key(), url, "").2
    }

    pub(super) fn download(source: Mirror, url: &str, path: &Path) -> CoreResult<()> {
        download_plugin_with_hop_validation(url, source.key(), path, "", 300).map(|_| ())
    }

    // Verify authorization non-interactively against the *current* desktop
    // session. A stored preference alone does not mean polkit is still active.
    fn authorized() -> bool {
        let policy = inspect_decky_passwordless_status();
        policy.enabled
            && !policy.needs_refresh
            && host_command("pkcheck")
                .args(["--action-id", "org.freedesktop.policykit.exec", "--process"])
                .arg(std::process::id().to_string())
                .args([
                    "--detail",
                    "user",
                    "root",
                    "--detail",
                    "program",
                    super::super::ROOT_DECKY_HELPER_PATH,
                ])
                .output()
                .is_ok_and(|out| out.status.success())
    }

    fn game_running() -> CoreResult<bool> {
        use std::os::unix::fs::MetadataExt;
        let uid = fs::metadata("/proc/self")?.uid();
        for entry in fs::read_dir("/proc")?.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if pid == std::process::id() || !entry.metadata().is_ok_and(|m| m.uid() == uid) {
                continue;
            }
            let path = entry.path();
            if fs::read(path.join("environ")).is_ok_and(|env| in_game(&env))
                || fs::read_to_string(path.join("maps")).is_ok_and(|maps| {
                    maps.contains("/libmako-render.so") || maps.contains("/liblsfg-vk.so")
                })
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn defer(
        home: &Path,
        automatic: bool,
        recovering: bool,
    ) -> CoreResult<Option<String>> {
        if is_gamescope_session() || game_running()? {
            return Ok(Some("请退出运行中的游戏，在桌面模式继续。".into()));
        }
        // A failed restart can be the very reason we need to restore the
        // previous package. Keep session, privilege and path checks in force.
        if !recovering && !is_systemd_unit_active("plugin_loader.service") {
            return Ok(Some("请先在「找回小插头」恢复 Decky 服务。".into()));
        }
        if automatic && !authorized() {
            return Ok(Some("需要管理员授权，请点击「立即更新」。".into()));
        }
        require_decky_restart_ready(home)?;
        Ok(None)
    }

    fn bridge(action: &str, archive: &Path, into: &Path, rel: &Release) -> CoreResult<String> {
        let out = host_command("/usr/bin/python3")
            .args(["-I", "-B", "-c", BRIDGE, action])
            .arg(archive)
            .arg(into)
            .arg(&rel.sha256)
            .arg(&rel.version)
            .output()?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(CoreError::CommandFailed(format!(
                "MAKO 渲染器操作失败。{}",
                msg.trim()
                    .lines()
                    .last()
                    .unwrap_or("请检查 Python 3 和剩余空间")
                    .chars()
                    .take(450)
                    .collect::<String>()
            )));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    fn staging(home: &Path) -> CoreResult<TempDirGuard> {
        use std::os::unix::fs::DirBuilderExt;
        let base = resolve_plugin_staging_base(home);
        fs::create_dir_all(&base)?;
        let path = base.join(format!("mako-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(TempDirGuard(path))
    }

    pub(super) fn install(
        home: &Path,
        rel: &Release,
        archive: &Path,
        automatic: bool,
        recovering: bool,
        replaced: &mut bool,
    ) -> CoreResult<String> {
        let stage = staging(home)?;
        let panel = stage.0.join("panel");
        bridge("prepare", archive, &panel, rel)?;
        let plugin = locate_and_validate_staged_plugin(&panel)?;
        if plugin.dir_name != "Mako"
            || plugin.manifest.name != NAME
            || plugin.manifest.version != rel.version
            || plugin.manifest.requires_root
        {
            return Err(CoreError::SecurityViolation("MAKO 包身份或权限异常".into()));
        }
        if let Some(message) = defer(home, automatic, recovering)? {
            return Err(CoreError::CommandFailed(message));
        }
        let prior = install_id(home);
        let commit = run_decky_install_helper(
            &["install", "Mako", &plugin.root_path.to_string_lossy()],
            !automatic,
        );
        *replaced = commit.is_ok() || install_id(home) != prior;
        commit?;
        let note = bridge("install", archive, &stage.0.join("payload"), rel)?;
        if !is_systemd_unit_active("plugin_loader.service") {
            return Err(CoreError::CommandFailed("Decky 重启后未运行。".into()));
        }
        let checked = inspect(home, &Saved::default());
        if !checked.enabled
            || !checked.panel_ready
            || !checked.renderer_ready
            || checked.blocked.is_some()
            || checked.installed.as_ref() != Some(&rel.version)
        {
            return Err(CoreError::CommandFailed(
                "未检测到匹配的面板和原生渲染器。".into(),
            ));
        }
        Ok(note)
    }

    pub(super) fn remove(home: &Path, rel: &Release, archive: &Path) -> CoreResult<()> {
        let stage = staging(home)?;
        // Obtain authorization for the panel first. Cancelling pkexec must
        // leave an otherwise working renderer untouched.
        bridge("prepare", archive, &stage.0.join("panel"), rel)?;
        uninstall_decky_plugin("Mako", false)?;
        bridge("remove", archive, &stage.0.join("payload"), rel).map_err(|e| {
            CoreError::CommandFailed(format!(
                "面板已移除。请用桌面菜单的 Uninstall MAKO Renderer 清理剩余渲染器。{e}"
            ))
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;
    fn unsupported<T>() -> CoreResult<T> {
        Err(CoreError::UnsupportedPlatform(
            "MAKO 仅支持 SteamOS / Linux".into(),
        ))
    }
    pub(super) fn payload_ready(_: &Path, _: &Path, _: &str) -> bool {
        false
    }
    pub(super) fn read_index(_: Mirror, _: &str) -> Option<String> {
        None
    }
    pub(super) fn download(_: Mirror, _: &str, _: &Path) -> CoreResult<()> {
        unsupported()
    }
    pub(super) fn defer(_: &Path, _: bool, _: bool) -> CoreResult<Option<String>> {
        unsupported()
    }
    pub(super) fn install(
        _: &Path,
        _: &Release,
        _: &Path,
        _: bool,
        _: bool,
        _: &mut bool,
    ) -> CoreResult<String> {
        unsupported()
    }
    pub(super) fn remove(_: &Path, _: &Release, _: &Path) -> CoreResult<()> {
        unsupported()
    }
}
