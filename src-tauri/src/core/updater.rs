#[cfg(target_os = "linux")]
use crate::core::env::resolve_data_dir;
use crate::core::error::{CoreError, CoreResult};
#[cfg(any(target_os = "linux", test))]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::network::{collect_proxy_overlay_status, ProxyOverlayStatus};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use subtle::ConstantTimeEq;

mod cache;
mod direct;
#[cfg(test)]
mod rate_limit_tests;
pub(crate) use cache::UpdateProbeCache;
use direct::{DirectRelease, DIRECT_SOURCE};

pub const GITHUB_OWNER_REPO: &str = "Hukerr/lindeck";
pub const DEFAULT_GITCODE_OWNER_REPO: &str = "alltogether/lindeck";

/// Minimum realistic size for a Tauri WebKitGTK AppImage in production (5 MiB).
#[cfg(any(target_os = "linux", test))]
const MIN_APPIMAGE_BYTES: u64 = 5 * 1024 * 1024;
#[cfg(any(target_os = "linux", test))]
const UPDATER_USER_AGENT: &str = "LinDeck/0.8";
const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateSourceKind {
    GitCode,
    GitHub,
}

impl UpdateSourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GitCode => "gitcode",
            Self::GitHub => "github",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::GitCode => "GitCode 国内源",
            Self::GitHub => "GitHub 国际源",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceProbeResult {
    pub source: String, // "gitcode" | "github"
    pub label: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub version: Option<String>,
    pub tag_name: Option<String>,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub html_url: Option<String>,
    pub appimage_name: Option<String>,
    pub appimage_url: Option<String>,
    pub checksum_url: Option<String>,
    pub appimage_sha256: Option<String>,
    pub retry_at: Option<DateTime<Utc>>,
    pub cached_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
}

impl Default for SourceProbeResult {
    fn default() -> Self {
        Self {
            source: "github".into(),
            label: "GitHub 国际源".into(),
            ok: false,
            latency_ms: 0,
            version: None,
            tag_name: None,
            release_notes: String::new(),
            published_at: None,
            html_url: None,
            appimage_name: None,
            appimage_url: None,
            checksum_url: None,
            appimage_sha256: None,
            retry_at: None,
            cached_at: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateCheckReport {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub suppressed_by_user: bool,
    pub checked_at: String,
    pub overlay: ProxyOverlayStatus,
    pub source_pref: String,
    pub selected_source: Option<String>,
    pub selected_label: Option<String>,
    pub decision_reason: String,
    pub release_notes: String,
    pub html_url: Option<String>,
    pub appimage_name: Option<String>,
    pub appimage_url: Option<String>,
    pub checksum_url: Option<String>,
    pub probes: Vec<SourceProbeResult>,
    pub running_as_appimage: bool,
    pub appimage_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdatePrefsState {
    pub last_checked_at: Option<String>,
    pub skipped_version: Option<String>,
    pub snooze_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ApplyUpdateResult {
    pub replaced_in_place: bool,
    pub will_restart: bool,
    pub target_path: String,
    pub new_version: String,
    pub source_used: String,
    pub sha256_hex: String,
    pub size_bytes: u64,
    pub message: String,
}

/// Parse SemVer string like `"v0.3.0"` or `"0.3.0"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(c), Some(n)) => n > c,
        _ => false,
    }
}

/// Validate a GitCode `owner/repo` slug safely (prevents path injection).
pub fn sanitize_owner_repo(raw: &str, fallback: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches("https://gitcode.com/")
        .trim_start_matches("http://gitcode.com/")
        .trim_end_matches(".git")
        .trim_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 80
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        })
    {
        return format!("{}/{}", parts[0], parts[1]);
    }
    fallback.to_string()
}

/// Exact GitCode origin hosts allowed to receive a user's `gitcode_token` Bearer header.
pub fn is_gitcode_token_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "gitcode.com" | "api.gitcode.com" | "raw.gitcode.com"
    )
}

/// Clean up stale `.tmp` / `.part` / `.hdr` files from previous interrupted update attempts.
pub fn cleanup_stale_update_artifacts(updates_dir: &Path, appimage_parent: Option<&Path>) {
    if let Ok(entries) = std::fs::read_dir(updates_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name.ends_with(".tmp") || name.ends_with(".part") || name.ends_with(".hdr") {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
    if let Some(parent) = appimage_parent {
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.starts_with(".LinDeck.update.") && name.ends_with(".tmp") {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

/// Strict HTTPS-443 & host allowlist check applied to initial request AND every redirect hop.
pub fn validate_update_url(url: &str, source: UpdateSourceKind) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "Update URL contains whitespace or control characters".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "Update URL must use HTTPS-443: {}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(CoreError::SecurityViolation(
            "Invalid URL authority or embedded credentials rejected".into(),
        ));
    }

    // Disallow any non-443 explicit port
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "Non-443 port '{}' rejected in update URL",
                port
            )));
        }
        h.to_lowercase()
    } else {
        authority.to_lowercase()
    };

    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.starts_with('-')
        || host.ends_with('-')
        || host.contains("..")
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(CoreError::SecurityViolation(format!(
            "Malformed host '{}' in update URL",
            host
        )));
    }

    let allowed = match source {
        UpdateSourceKind::GitHub => {
            host == "api.github.com"
                || host == "github.com"
                || host == "objects.githubusercontent.com"
                || host == "release-assets.githubusercontent.com"
                || host == "github-releases.githubusercontent.com"
                || host.ends_with(".githubusercontent.com")
        }
        UpdateSourceKind::GitCode => {
            host == "api.gitcode.com"
                || host == "gitcode.com"
                || host == "raw.gitcode.com"
                || host.ends_with(".gitcode.com")
                || host == "gitcode.net"
                || host.ends_with(".gitcode.net")
                || host.ends_with(".myhuaweicloud.com")
                || host.ends_with(".aliyuncs.com")
        }
    };

    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "Host '{}' is not in the {:?} HTTPS-443 allowlist",
            host, source
        )));
    }
    Ok(host)
}

fn json_flag_is_true(val: &serde_json::Value, key: &str) -> bool {
    match val.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// Returns `true` when a parsed release probe is a stable `v*`/`V*` release carrying an `.AppImage` asset.
pub fn is_valid_appimage_release(probe: &SourceProbeResult) -> bool {
    probe.ok
        && probe
            .tag_name
            .as_deref()
            .map(|t| t.starts_with(['v', 'V']))
            .unwrap_or(false)
        && probe.version.as_deref().and_then(parse_semver).is_some()
        && probe.appimage_url.is_some()
}

fn parse_release_value(
    source: UpdateSourceKind,
    val: &serde_json::Value,
    latency_ms: u64,
) -> SourceProbeResult {
    let mut out = SourceProbeResult {
        source: source.as_str().into(),
        label: source.display_name().into(),
        latency_ms,
        ..Default::default()
    };

    // Detect API error payloads (e.g. 401/404 message on private or empty release repo)
    if val.get("tag_name").is_none() {
        let msg = val
            .get("message")
            .or_else(|| val.get("error_message"))
            .and_then(|v| v.as_str())
            .unwrap_or("该源暂无已发布的 Release（私有库需配置访问令牌或设为公开）");
        out.error = Some(msg.to_string());
        return out;
    }

    if json_flag_is_true(val, "draft") {
        out.error = Some("跳过草稿发行版".into());
        return out;
    }
    if json_flag_is_true(val, "prerelease") {
        out.error = Some("跳过预发行版".into());
        return out;
    }

    let tag_name = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let version = tag_name.trim_start_matches(['v', 'V']).to_string();
    if parse_semver(&version).is_none() {
        out.error = Some(format!("无效版本号标签：{}", tag_name));
        return out;
    }

    let release_notes = val
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let published_at = val
        .get("published_at")
        .or_else(|| val.get("created_at"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let html_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let mut appimage_name = None;
    let mut appimage_url = None;
    let mut checksum_url = None;

    if let Some(assets) = val.get("assets").and_then(|v| v.as_array()) {
        collect_release_assets(
            assets,
            &mut appimage_name,
            &mut appimage_url,
            &mut checksum_url,
        );
    }

    // GitCode API v5 fallback when release metadata exposes `attach_files` list
    if appimage_url.is_none() || checksum_url.is_none() {
        if let Some(files) = val.get("attach_files").and_then(|v| v.as_array()) {
            collect_release_assets(
                files,
                &mut appimage_name,
                &mut appimage_url,
                &mut checksum_url,
            );
        }
    }

    out.ok = true;
    out.tag_name = Some(tag_name);
    out.version = Some(version);
    out.release_notes = release_notes;
    out.published_at = published_at;
    out.html_url = html_url;
    // Only trust the digest attached to the selected asset, never a sibling asset.
    if source == UpdateSourceKind::GitHub {
        if let (Some(assets), Some(url)) = (val["assets"].as_array(), &appimage_url) {
            out.appimage_sha256 = assets
                .iter()
                .find(|a| a["browser_download_url"].as_str() == Some(url.as_str()))
                .and_then(|a| a["digest"].as_str())
                .and_then(|digest| digest.strip_prefix("sha256:"))
                .and_then(decode_hex_32)
                .map(|bytes| encode_hex(&bytes));
        }
    }
    out.appimage_name = appimage_name;
    out.appimage_url = appimage_url;
    out.checksum_url = checksum_url;
    out
}

/// Parse GitHub / GitCode v5 Release JSON payload into a normalized `SourceProbeResult`.
pub fn parse_release_json(
    source: UpdateSourceKind,
    body: &str,
    latency_ms: u64,
) -> SourceProbeResult {
    let mut out = SourceProbeResult {
        source: source.as_str().into(),
        label: source.display_name().into(),
        latency_ms,
        ..Default::default()
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
        out.error = Some("发行版 JSON 无法解析".into());
        return out;
    };

    parse_release_value(source, &val, latency_ms)
}

/// Parse a GitHub / GitCode `/releases?per_page=10` JSON array, filtering for non-prerelease
/// releases whose `tag_name` starts with `v`/`V` and carries an `.AppImage` asset, picking the newest.
pub fn parse_releases_list_json(
    source: UpdateSourceKind,
    body: &str,
    latency_ms: u64,
) -> SourceProbeResult {
    let mut out = SourceProbeResult {
        source: source.as_str().into(),
        label: source.display_name().into(),
        latency_ms,
        ..Default::default()
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
        out.error = Some("发行版列表 JSON 无法解析".into());
        return out;
    };

    let Some(items) = val.as_array() else {
        let msg = val
            .get("message")
            .or_else(|| val.get("error_message"))
            .and_then(|v| v.as_str())
            .unwrap_or("发行版列表响应格式异常");
        out.error = Some(msg.to_string());
        return out;
    };

    let mut best: Option<((u64, u64, u64), SourceProbeResult)> = None;
    for item in items {
        let parsed = parse_release_value(source, item, latency_ms);
        if !is_valid_appimage_release(&parsed) {
            continue;
        }
        let Some(ver) = parsed.version.as_deref().and_then(parse_semver) else {
            continue;
        };

        let replace = match &best {
            None => true,
            Some((best_ver, best_probe)) => {
                ver > *best_ver
                    || (ver == *best_ver
                        && best_probe.checksum_url.is_none()
                        && parsed.checksum_url.is_some())
            }
        };
        if replace {
            best = Some((ver, parsed));
        }
    }

    if let Some((_, winner)) = best {
        return winner;
    }

    out.error = Some("未在最近发行版中找到包含 AppImage 的正式版本".into());
    out
}

fn collect_release_assets(
    items: &[serde_json::Value],
    appimage_name: &mut Option<String>,
    appimage_url: &mut Option<String>,
    checksum_url: &mut Option<String>,
) {
    for asset in items {
        let name = asset
            .get("name")
            .or_else(|| asset.get("file_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let dl = asset
            .get("browser_download_url")
            .or_else(|| asset.get("download_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty() || dl.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        let is_x86_appimage = lower.ends_with(".appimage")
            && (lower.contains("x86_64")
                || lower.contains("amd64")
                || (!lower.contains("arm") && !lower.contains("aarch64")));
        if is_x86_appimage && appimage_url.is_none() {
            *appimage_name = Some(name.to_string());
            *appimage_url = Some(dl.to_string());
        } else if (name == "SHA256SUMS.txt" || lower == "sha256sums.txt")
            && checksum_url.is_none()
        {
            *checksum_url = Some(dl.to_string());
        }
    }
}

/// Core smart dual-source selection algorithm:
/// - Compares GitCode (CN direct) and GitHub (proxy/global) probes.
/// - Respects user preference (`auto` | `gitcode` | `github`), falls back cleanly if preferred source fails or lags behind.
/// - In `auto` mode ("哪个快用哪个"): picks whichever source offers the latest version with lower measured latency!
pub fn select_best_source(
    current_version: &str,
    source_pref: &str,
    overlay: ProxyOverlayStatus,
    gitcode: SourceProbeResult,
    github: SourceProbeResult,
    prefs_state: &UpdatePrefsState,
    now: DateTime<Utc>,
) -> UpdateCheckReport {
    let usable = |p: &SourceProbeResult| -> bool {
        p.ok && p.version.is_some() && p.appimage_url.is_some() && p.checksum_url.is_some()
    };

    let gc_ok = usable(&gitcode);
    let gh_ok = usable(&github);

    let (chosen, reason): (Option<&SourceProbeResult>, String) = match (gc_ok, gh_ok) {
        (true, true) => {
            let gc_ver = parse_semver(gitcode.version.as_deref().unwrap_or("")).unwrap();
            let gh_ver = parse_semver(github.version.as_deref().unwrap_or("")).unwrap();

            if gc_ver > gh_ver {
                (
                    Some(&gitcode),
                    format!(
                        "GitCode 国内源版本更新（v{} > v{}），自动选用 GitCode",
                        gitcode.version.as_deref().unwrap_or(""),
                        github.version.as_deref().unwrap_or("")
                    ),
                )
            } else if gh_ver > gc_ver {
                (
                    Some(&github),
                    format!(
                        "GitHub 国际源版本更新（v{} > v{}），GitCode 尚未同步此版",
                        github.version.as_deref().unwrap_or(""),
                        gitcode.version.as_deref().unwrap_or("")
                    ),
                )
            } else if source_pref == "gitcode" {
                (
                    Some(&gitcode),
                    format!(
                        "已按偏好固定选用 GitCode 国内源（{} ms vs GitHub {} ms）",
                        gitcode.latency_ms, github.latency_ms
                    ),
                )
            } else if source_pref == "github" {
                (
                    Some(&github),
                    format!(
                        "已按偏好固定选用 GitHub 国际源（{} ms vs GitCode {} ms）",
                        github.latency_ms, gitcode.latency_ms
                    ),
                )
            } else if gitcode.latency_ms <= github.latency_ms {
                let env_hint = if overlay.split_active {
                    "检测到代理/TUN 分流，但国内直连 GitCode 延迟更低"
                } else {
                    "当前为国内直连环境，GitCode 响应更快"
                };
                (
                    Some(&gitcode),
                    format!(
                        "{}（{} ms vs GitHub {} ms），智能择优选用 GitCode",
                        env_hint, gitcode.latency_ms, github.latency_ms
                    ),
                )
            } else {
                let env_hint = if overlay.split_active {
                    "检测到代理/TUN 分流，GitHub 响应更快"
                } else {
                    "实测 GitHub 延迟更低"
                };
                (
                    Some(&github),
                    format!(
                        "{}（{} ms vs GitCode {} ms），智能择优选用 GitHub",
                        env_hint, github.latency_ms, gitcode.latency_ms
                    ),
                )
            }
        }
        (true, false) => (
            Some(&gitcode),
            format!(
                "GitHub 暂不可达或未就绪，自动走 GitCode 国内直连源（{} ms）",
                gitcode.latency_ms
            ),
        ),
        (false, true) => {
            let gc_note = if gitcode.retry_at.is_some() {
                "GitCode 版本查询受限（429）"
            } else if gitcode.ok && gitcode.appimage_url.is_none() {
                "GitCode 仓库暂无 AppImage Release 附件"
            } else {
                "GitCode 暂不可用或发行包不完整"
            };
            (
                Some(&github),
                format!("{}，已自动选用 GitHub 国际源（{} ms）", gc_note, github.latency_ms),
            )
        }
        (false, false) => {
            let mut details = Vec::new();
            if let Some(err) = gitcode.error.as_deref().filter(|s| !s.trim().is_empty()) {
                details.push(format!("GitCode: {}", err));
            }
            if let Some(err) = github.error.as_deref().filter(|s| !s.trim().is_empty()) {
                details.push(format!("GitHub: {}", err));
            }
            let msg = if details.is_empty() {
                "GitCode 与 GitHub 均未返回完整的 AppImage + SHA256SUMS.txt 发行包，请检查网络或令牌配置"
                    .to_string()
            } else {
                format!("双源更新检查失败（{}）", details.join("；"))
            };
            (None, msg)
        }
    };

    let latest_version = chosen.and_then(|c| c.version.clone());
    let has_update = latest_version
        .as_deref()
        .map(|v| is_newer_version(current_version, v))
        .unwrap_or(false);

    let skipped = match (&prefs_state.skipped_version, &latest_version) {
        (Some(skip), Some(lat)) => skip.trim_start_matches('v') == lat.trim_start_matches('v'),
        _ => false,
    };
    let snoozed = prefs_state
        .snooze_until
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc) > now)
        .unwrap_or(false);

    let appimage_path = std::env::var("APPIMAGE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    UpdateCheckReport {
        current_version: current_version.to_string(),
        latest_version,
        has_update,
        suppressed_by_user: has_update && (skipped || snoozed),
        checked_at: now.to_rfc3339(),
        overlay,
        source_pref: source_pref.to_string(),
        selected_source: chosen.map(|c| c.source.clone()),
        selected_label: chosen.map(|c| c.label.clone()),
        decision_reason: reason,
        release_notes: chosen.map(|c| c.release_notes.clone()).unwrap_or_default(),
        html_url: chosen.and_then(|c| c.html_url.clone()),
        appimage_name: chosen.and_then(|c| c.appimage_name.clone()),
        appimage_url: chosen.and_then(|c| c.appimage_url.clone()),
        checksum_url: chosen.and_then(|c| c.checksum_url.clone()),
        probes: vec![gitcode, github],
        running_as_appimage: appimage_path.is_some(),
        appimage_path,
    }
}

/// Check whether the 24-hour background cooling period has elapsed.
pub fn should_auto_check(prefs: &UpdatePrefsState, now: DateTime<Utc>) -> bool {
    let Some(last_str) = prefs.last_checked_at.as_deref() else {
        return true;
    };
    let Ok(last) = DateTime::parse_from_rfc3339(last_str) else {
        return true;
    };
    now.signed_duration_since(last.with_timezone(&Utc)) >= Duration::hours(24)
}

/// Parse `SHA256SUMS.txt` and extract the 32-byte digest matching `expected_filename`.
pub fn parse_sha256sums_for_file(content: &str, expected_filename: &str) -> Option<[u8; 32]> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hex_str = parts.next()?;
        let fname = parts.next()?.trim_start_matches('*');
        let leaf = Path::new(fname)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(fname);
        if leaf == expected_filename || fname == expected_filename {
            return decode_hex_32(hex_str);
        }
    }
    None
}

pub fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.trim().as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

/// Stream-hash a file with SHA-256 and validate both constant-time digest AND ELF magic (`7f454c46`).
pub fn verify_staged_appimage(
    file_path: &Path,
    expected_sha256: &[u8; 32],
    min_bytes: u64,
) -> CoreResult<(String, u64)> {
    let meta = std::fs::metadata(file_path)?;
    if meta.len() < min_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "Downloaded AppImage size ({} bytes) is unexpectedly small",
            meta.len()
        )));
    }

    let mut file = File::open(file_path)?;
    let mut header = [0u8; 4];
    file.read_exact(&mut header)?;
    if header != ELF_MAGIC {
        return Err(CoreError::SecurityViolation(
            "ELF magic verification failed (downloaded file is not a valid Linux x86_64 AppImage)"
                .into(),
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(&header);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();

    if !bool::from(digest.ct_eq(expected_sha256)) {
        return Err(CoreError::SecurityViolation(format!(
            "SHA-256 mismatch! expected={}, actual={}",
            encode_hex(expected_sha256),
            encode_hex(&digest)
        )));
    }

    Ok((encode_hex(&digest), meta.len()))
}

/// Ensure we never attempt to write to SteamOS read-only system directories.
pub fn validate_appimage_replace_target(path: &Path) -> CoreResult<()> {
    let s = path.to_string_lossy();
    for forbidden in ["/usr/", "/bin/", "/sbin/", "/lib/", "/etc/", "/boot/"] {
        if s.starts_with(forbidden) {
            return Err(CoreError::SecurityViolation(format!(
                "Refusing to modify read-only system path: {}",
                s
            )));
        }
    }
    if !path.is_file() {
        return Err(CoreError::NotFound(format!(
            "Current AppImage file not found: {}",
            path.display()
        )));
    }
    Ok(())
}

/// Parse HTTP status code and `Location` header from curl `--dump-header` output.
pub fn parse_http_redirect_header(headers: &str) -> (u16, Option<String>) {
    let mut status = 0u16;
    let mut location = None;
    for line in headers.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("HTTP/") {
            if let Some(code_str) = trimmed.split_whitespace().nth(1) {
                if let Ok(code) = code_str.parse::<u16>() {
                    status = code;
                    location = None;
                }
            }
        } else if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("location") {
                location = Some(v.trim().to_string());
            }
        }
    }
    (status, location)
}

/// Probe both GitCode (CN direct `--noproxy '*'`) and GitHub (system proxy/TUN) in parallel.
pub(crate) fn check_updates_dual_source(
    current_version: &str,
    source_pref: &str,
    gitcode_repo_raw: &str,
    gitcode_token: &str,
    prefs_state: &UpdatePrefsState,
    cache: &mut UpdateProbeCache,
) -> UpdateCheckReport {
    let overlay = collect_proxy_overlay_status();
    let gitcode_repo = sanitize_owner_repo(gitcode_repo_raw, DEFAULT_GITCODE_OWNER_REPO);
    let now = Utc::now();

    #[cfg(any(target_os = "linux", test))]
    {
        let (gc_probe, gh_probe) = cache.probe_both(
            &gitcode_repo,
            !gitcode_token.trim().is_empty(),
            now,
            || probe_gitcode_linux(&gitcode_repo, gitcode_token),
            probe_github_linux,
        );
        let mut report = select_best_source(
            current_version,
            source_pref,
            overlay,
            gc_probe,
            gh_probe,
            prefs_state,
            now,
        );
        direct::prefer_mirror(&mut report, &gitcode_repo);
        report
    }

    #[cfg(not(any(target_os = "linux", test)))]
    {
        let _ = (gitcode_repo, gitcode_token, cache);
        let gc = SourceProbeResult {
            source: "gitcode".into(),
            label: "GitCode 国内源".into(),
            ok: false,
            error: Some("Linux runtime required".into()),
            ..Default::default()
        };
        let gh = SourceProbeResult {
            source: "github".into(),
            label: "GitHub 国际源".into(),
            ok: false,
            error: Some("Linux runtime required".into()),
            ..Default::default()
        };
        select_best_source(current_version, source_pref, overlay, gc, gh, prefs_state, now)
    }
}

/// Split stdout produced by `curl -w "\n%{http_code}"` into `(body, http_status)`.
pub fn split_curl_body_and_http_code(raw: &str) -> (&str, Option<u16>) {
    let trimmed_end = raw.trim_end_matches(['\r', '\n']);
    if let Some((body, code_line)) = trimmed_end.rsplit_once('\n') {
        let code_str = code_line.trim();
        if code_str.len() == 3 && code_str.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(code) = code_str.parse::<u16>() {
                return (body, Some(code));
            }
        }
    } else {
        let code_str = trimmed_end.trim();
        if code_str.len() == 3 && code_str.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(code) = code_str.parse::<u16>() {
                return ("", Some(code));
            }
        }
    }
    (raw, None)
}

/// Collapse multiline curl stderr into a concise, single-line diagnostic string.
pub fn concise_curl_stderr(stderr: &str) -> String {
    let joined = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    let trimmed = joined.trim();
    if trimmed.chars().count() > 180 {
        let truncated: String = trimmed.chars().take(180).collect();
        format!("{}…", truncated.trim_end())
    } else {
        trimmed.to_string()
    }
}

/// Format an actionable error message combining HTTP status, API JSON message, and curl stderr.
pub fn format_probe_http_failure(
    http_code: Option<u16>,
    body: &str,
    stderr: &str,
    exit_code: Option<i32>,
) -> String {
    let api_msg = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .or_else(|| v.get("error_message"))
                .and_then(|m| m.as_str())
                .map(concise_curl_stderr)
        })
        .filter(|s| !s.is_empty());
    let err_txt = concise_curl_stderr(stderr);

    if let Some(code) = http_code.filter(|&c| c > 0) {
        let fallback_hint = match code {
            401 => "未授权（私有库需配置访问令牌）",
            403 => "访问受限或触发速率限制",
            404 => "暂无已发布 Release 或仓库不可见",
            429 => "版本查询过于频繁，稍后重试",
            _ => "",
        };
        match (api_msg, err_txt.is_empty()) {
            (Some(msg), true) => format!("HTTP {}: {}", code, msg),
            (Some(msg), false) => format!("HTTP {}: {} ({})", code, msg, err_txt),
            (None, false) => format!("HTTP {}: {}", code, err_txt),
            (None, true) if !fallback_hint.is_empty() => format!("HTTP {}: {}", code, fallback_hint),
            (None, true) => format!("HTTP {}", code),
        }
    } else if !err_txt.is_empty() {
        match exit_code.filter(|&r| r != 0) {
            Some(rc) if !err_txt.contains("curl:") => format!("curl (exit {}): {}", rc, err_txt),
            _ => err_txt,
        }
    } else if let Some(rc) = exit_code.filter(|&r| r != 0) {
        format!("curl 请求失败 (exit {})", rc)
    } else {
        "网络请求失败（无 HTTP 响应）".into()
    }
}

/// curl --include may prepend e.g. a proxy CONNECT or a 1xx response. Only
/// the final response can set Retry-After. GitCode also sends JSON error_code.
#[cfg(any(target_os = "linux", test))]
fn probe_body(
    mut raw: &str,
    status: Option<u16>,
    now: DateTime<Utc>,
) -> (&str, Option<DateTime<Utc>>) {
    let mut retry_after = None;
    while raw.starts_with("HTTP/") {
        let Some((headers, body)) = raw
            .split_once("\r\n\r\n")
            .or_else(|| raw.split_once("\n\n"))
        else {
            break;
        };
        retry_after = headers.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("Retry-After").then(|| value.trim())
        });
        raw = body;
    }
    let limited = status == Some(429)
        || (raw.contains("\"error_code\"")
            && serde_json::from_str::<serde_json::Value>(raw)
                .ok()
                .is_some_and(|v| v["error_code"] == 429 || v["error_code"] == "429"));
    if !limited {
        return (raw, None);
    }
    let secs = retry_after
        .and_then(|value| {
            value.parse::<i64>().ok().or_else(|| {
                DateTime::parse_from_rfc2822(value)
                    .ok()
                    .map(|dt| dt.timestamp() - now.timestamp())
            })
        })
        .unwrap_or(15 * 60)
        .clamp(1, 24 * 60 * 60);
    (raw, Some(now + Duration::seconds(secs)))
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct RawProbeResponse {
    retry_at: Option<DateTime<Utc>>,
    ok: bool,
    http_code: Option<u16>,
    body: String,
    stderr: String,
    exit_code: Option<i32>,
    latency_ms: u64,
    spawn_error: Option<String>,
}

#[cfg(any(target_os = "linux", test))]
fn fetch_probe_response_linux(
    url: &str,
    accept_header: &str,
    noproxy_all: bool,
    bearer_token: Option<&str>,
) -> RawProbeResponse {
    let invoke = |force_ipv4: bool| -> std::io::Result<(std::process::Output, u64)> {
        let start = std::time::Instant::now();
        let ua_header = format!("User-Agent: {}", UPDATER_USER_AGENT);
        let mut cmd = host_command("curl");
        cmd.args([
            "--silent",
            "--show-error",
            "--max-time",
            "10",
            "--connect-timeout",
            "5",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--http1.1",
            "--include",
            "-w",
            "\n%{http_code}",
            "-H",
            accept_header,
            "-H",
            ua_header.as_str(),
        ]);
        if force_ipv4 {
            cmd.arg("-4");
        }
        if noproxy_all {
            cmd.args(["--noproxy", "*"]);
        }
        if let Some(tok) = bearer_token {
            if let Ok(host) = validate_update_url(url, UpdateSourceKind::GitCode) {
                if is_gitcode_token_host(&host) {
                    let auth_header = format!("Authorization: Bearer {}", tok);
                    cmd.args(["-H", auth_header.as_str()]);
                }
            }
        }
        cmd.arg(url);
        let out = run_command_with_timeout(cmd, std::time::Duration::from_secs(15))?;
        Ok((out, start.elapsed().as_millis() as u64))
    };

    let (mut out, mut latency_ms) = match invoke(false) {
        Ok(res) => res,
        Err(e) => {
            return RawProbeResponse {
                retry_at: None,
                ok: false,
                http_code: None,
                body: String::new(),
                stderr: String::new(),
                exit_code: None,
                latency_ms: 0,
                spawn_error: Some(format!("curl 调用失败: {}", e)),
            };
        }
    };

    // Fast IPv4 fallback if initial request failed quickly on broken IPv6 transport (non-timeout)
    if !out.status.success() && out.status.code() != Some(28) && latency_ms < 2500 {
        let raw_stdout = String::from_utf8_lossy(&out.stdout);
        let (_, code) = split_curl_body_and_http_code(&raw_stdout);
        if code.unwrap_or(0) == 0 {
            if let Ok((retry_out, retry_ms)) = invoke(true) {
                out = retry_out;
                latency_ms = retry_ms;
            }
        }
    }

    let raw_stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let (body, http_code) = split_curl_body_and_http_code(&raw_stdout);
    let (body_slice, retry_at) = probe_body(body, http_code, Utc::now());
    let ok = out.status.success()
        && matches!(http_code, Some(200..=299) | None)
        && retry_at.is_none();

    RawProbeResponse {
        retry_at,
        ok,
        http_code,
        body: body_slice.to_string(),
        stderr,
        exit_code: out.status.code(),
        latency_ms,
        spawn_error: None,
    }
}

#[cfg(any(target_os = "linux", test))]
fn raw_probe_error(source: UpdateSourceKind, resp: &RawProbeResponse) -> SourceProbeResult {
    let err = if resp.retry_at.is_some() {
        "版本查询已限流（429）".to_string()
    } else if let Some(se) = &resp.spawn_error {
        se.clone()
    } else {
        format_probe_http_failure(resp.http_code, &resp.body, &resp.stderr, resp.exit_code)
    };
    SourceProbeResult {
        source: source.as_str().into(),
        label: source.display_name().into(),
        ok: false,
        latency_ms: resp.latency_ms,
        retry_at: resp.retry_at,
        error: Some(err),
        ..Default::default()
    }
}

#[cfg(any(target_os = "linux", test))]
fn run_probe_curl_linux(
    source: UpdateSourceKind,
    latest_url: &str,
    releases_list_url: &str,
    accept_header: &str,
    noproxy_all: bool,
    bearer_token: Option<&str>,
) -> SourceProbeResult {
    probe_releases(source, latest_url, releases_list_url, |url| {
        fetch_probe_response_linux(url, accept_header, noproxy_all, bearer_token)
    })
}

#[cfg(any(target_os = "linux", test))]
fn probe_releases(
    source: UpdateSourceKind,
    latest_url: &str,
    releases_list_url: &str,
    fetch: impl Fn(&str) -> RawProbeResponse,
) -> SourceProbeResult {
    let latest = fetch(latest_url);
    let result = if latest.ok {
        parse_release_json(source, &latest.body, latest.latency_ms)
    } else {
        raw_probe_error(source, &latest)
    };
    // Never follow a 429 with another request to the same API.
    if latest.retry_at.is_some()
        || is_valid_appimage_release(&result)
        || (!latest.ok && latest.http_code != Some(404))
        || validate_update_url(releases_list_url, source).is_err()
    {
        return result;
    }
    let list = fetch(releases_list_url);
    if list.retry_at.is_some() {
        return raw_probe_error(source, &list);
    }
    if list.ok {
        let parsed = parse_releases_list_json(source, &list.body, list.latency_ms);
        if latest.ok || is_valid_appimage_release(&parsed) {
            return parsed;
        }
    }
    result
}

#[cfg(any(target_os = "linux", test))]
fn probe_gitcode_linux(owner_repo: &str, token: &str) -> SourceProbeResult {
    let latest_url = format!(
        "https://api.gitcode.com/api/v5/repos/{}/releases/latest",
        owner_repo
    );
    let list_url = format!(
        "https://api.gitcode.com/api/v5/repos/{}/releases?per_page=10",
        owner_repo
    );
    if let Err(e) = validate_update_url(&latest_url, UpdateSourceKind::GitCode) {
        return SourceProbeResult {
            source: "gitcode".into(),
            label: "GitCode 国内源".into(),
            ok: false,
            error: Some(e.to_string()),
            ..Default::default()
        };
    }

    let tok = token.trim();
    run_probe_curl_linux(
        UpdateSourceKind::GitCode,
        &latest_url,
        &list_url,
        "Accept: application/json",
        true,
        if tok.is_empty() { None } else { Some(tok) },
    )
}

#[cfg(any(target_os = "linux", test))]
fn probe_github_linux() -> SourceProbeResult {
    let latest_url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        GITHUB_OWNER_REPO
    );
    let list_url = format!(
        "https://api.github.com/repos/{}/releases?per_page=10",
        GITHUB_OWNER_REPO
    );
    if let Err(e) = validate_update_url(&latest_url, UpdateSourceKind::GitHub) {
        return SourceProbeResult {
            source: "github".into(),
            label: "GitHub 国际源".into(),
            ok: false,
            error: Some(e.to_string()),
            ..Default::default()
        };
    }

    run_probe_curl_linux(
        UpdateSourceKind::GitHub,
        &latest_url,
        &list_url,
        "Accept: application/vnd.github+json",
        false,
        None,
    )
}

/// Download a file over HTTPS-443 validating EVERY redirect hop against the source host allowlist.
/// Strips Authorization header immediately upon any cross-host redirect.
#[cfg(any(target_os = "linux", test))]
fn download_with_hop_validation(
    initial_url: &str,
    source: UpdateSourceKind,
    dest_path: &Path,
    gitcode_token: &str,
    max_time_secs: u32,
) -> CoreResult<()> {
    let mut current_url = initial_url.to_string();
    let initial_host = validate_update_url(&current_url, source)?;
    let header_path = dest_path.with_extension("hdr");

    for _hop in 0..=5 {
        let cur_host = validate_update_url(&current_url, source)?;
        let _ = std::fs::remove_file(&header_path);

        let max_time_str = max_time_secs.to_string();
        let ua_header = format!("User-Agent: {}", UPDATER_USER_AGENT);
        let mut cmd = host_command("curl");
        cmd.args([
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--http1.1",
            "--connect-timeout",
            "10",
            "--max-time",
            max_time_str.as_str(),
            "--dump-header",
        ]);
        cmd.arg(&header_path);
        cmd.arg("-o");
        cmd.arg(dest_path);
        cmd.args(["-H", ua_header.as_str()]);

        if source == UpdateSourceKind::GitCode {
            cmd.args(["--noproxy", "*"]);
            let tok = gitcode_token.trim();
            // Send token ONLY to original GitCode origin host, NEVER to third-party CDN redirects!
            if !tok.is_empty() && cur_host == initial_host && is_gitcode_token_host(&cur_host) {
                let auth_header = format!("Authorization: Bearer {}", tok);
                cmd.args(["-H", auth_header.as_str()]);
            }
        }
        cmd.arg(&current_url);

        let out = run_command_with_timeout(
            cmd,
            std::time::Duration::from_secs(u64::from(max_time_secs) + 15),
        )
        .map_err(|e| CoreError::CommandFailed(format!("curl failed: {}", e)))?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&header_path);
            let err = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
            return Err(CoreError::CommandFailed(if err.is_empty() {
                format!("Download failed from {} ({})", cur_host, out.status)
            } else {
                format!("Download failed from {}: {}", cur_host, err)
            }));
        }

        let headers = std::fs::read_to_string(&header_path).unwrap_or_default();
        let _ = std::fs::remove_file(&header_path);
        let (status, location) = parse_http_redirect_header(&headers);

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(loc) = location else {
                return Err(CoreError::CommandFailed(
                    "HTTP redirect missing Location header".into(),
                ));
            };
            current_url = if loc.starts_with("https://") {
                loc
            } else if loc.starts_with('/') {
                format!("https://{}{}", cur_host, loc)
            } else {
                return Err(CoreError::SecurityViolation(format!(
                    "Rejected non-HTTPS redirect target: {}",
                    loc
                )));
            };
            continue;
        }

        if status == 200 {
            return Ok(());
        }

        let err = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        return Err(CoreError::CommandFailed(if err.is_empty() {
            format!("Unexpected HTTP {} while downloading from {}", status, cur_host)
        } else {
            format!(
                "Unexpected HTTP {} while downloading from {} ({})",
                status, cur_host, err
            )
        }));
    }

    Err(CoreError::SecurityViolation(
        "Exceeded maximum HTTPS redirect hops (5)".into(),
    ))
}

/// Download, SHA-256 + ELF verify, and atomically replace the running `$APPIMAGE` (if running as AppImage).
pub fn download_and_apply_update(
    source_str: &str,
    new_version: &str,
    appimage_name: &str,
    appimage_url: &str,
    checksum_url: &str,
    gitcode_token: &str,
    github_release: Option<&SourceProbeResult>,
) -> CoreResult<ApplyUpdateResult> {
    let source = match source_str {
        DIRECT_SOURCE | "gitcode" => UpdateSourceKind::GitCode,
        "github" => UpdateSourceKind::GitHub,
        _ => {
            return Err(CoreError::InvalidInput(format!(
                "Unknown update source: {}",
                source_str
            )))
        }
    };

    let direct = if source_str == DIRECT_SOURCE {
        Some(DirectRelease::validate(new_version, appimage_name, appimage_url, checksum_url)?)
    } else {
        validate_update_url(appimage_url, source)?;
        validate_update_url(checksum_url, source)?;
        None
    };

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;

        let updates_dir = resolve_data_dir().join("updates");
        std::fs::create_dir_all(&updates_dir)?;

        let appimage_target = std::env::var("APPIMAGE")
            .ok()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| !p.as_os_str().is_empty());
        let appimage_parent = appimage_target
            .as_ref()
            .and_then(|t| t.parent().map(|p| p.to_path_buf()));
        cleanup_stale_update_artifacts(&updates_dir, appimage_parent.as_deref());

        let safe_leaf = Path::new(appimage_name)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| s.ends_with(".AppImage"))
            .ok_or_else(|| CoreError::InvalidInput("Invalid AppImage filename".into()))?;

        let staged_path = updates_dir.join(format!("{}.part", safe_leaf));
        // A private mirror token must never accompany a request derived from GitHub.
        let token = if direct.is_some() { "" } else { gitcode_token };
        let download = direct::Download {
            source,
            filename: safe_leaf,
            url: appimage_url,
            checksum: checksum_url,
            direct,
        };
        let (source, sha256_hex, size_bytes) = download.stage_verified(
            &staged_path,
            github_release,
            |url, src, path, seconds| download_with_hop_validation(url, src, path, token, seconds),
        )?;

        let mut perms = std::fs::metadata(&staged_path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&staged_path, perms)?;

        // Check if running as an AppImage -> perform atomic sibling rename replacement!
        if let Some(target) = appimage_target {
            if validate_appimage_replace_target(&target).is_ok() {
                if let Some(parent) = target.parent() {
                    let sibling_tmp =
                        parent.join(format!(".LinDeck.update.{}.tmp", std::process::id()));
                    let replace_attempt = (|| -> CoreResult<()> {
                        // Try direct rename first; if cross-filesystem (/home vs /run/media), copy + sync + atomic rename.
                        if std::fs::rename(&staged_path, &sibling_tmp).is_err() {
                            std::fs::copy(&staged_path, &sibling_tmp)?;
                        }
                        let mut sp = std::fs::metadata(&sibling_tmp)?.permissions();
                        sp.set_mode(0o755);
                        std::fs::set_permissions(&sibling_tmp, sp)?;
                        if let Ok(f) = File::open(&sibling_tmp) {
                            let _ = f.sync_all();
                        }
                        std::fs::rename(&sibling_tmp, &target)?;
                        Ok(())
                    })();

                    match replace_attempt {
                        Ok(()) => {
                            let _ = std::fs::remove_file(&staged_path);
                            crate::core::desktop_shortcut::refresh_lindeck_desktop_shortcut_if_present();

                            return Ok(ApplyUpdateResult {
                                replaced_in_place: true,
                                will_restart: true,
                                target_path: target.to_string_lossy().into_owned(),
                                new_version: new_version.into(),
                                source_used: source.display_name().into(),
                                sha256_hex,
                                size_bytes,
                                message: format!(
                                    "已通过 {} 下载并完成 SHA-256 与 ELF 校验，已原子替换 AppImage，正在重启至 v{}",
                                    source.display_name(),
                                    new_version
                                ),
                            });
                        }
                        Err(_) => {
                            // Clean up partial sibling temp file and fall back to saving in updates_dir
                            let _ = std::fs::remove_file(&sibling_tmp);
                        }
                    }
                }
            }
        }

        // Not running as AppImage (dev build, read-only mount, or non-writable target): save verified AppImage into updates_dir
        let final_path = updates_dir.join(safe_leaf);
        if std::fs::rename(&staged_path, &final_path).is_err() {
            std::fs::copy(&staged_path, &final_path)?;
            let _ = std::fs::remove_file(&staged_path);
        }
        Ok(ApplyUpdateResult {
            replaced_in_place: false,
            will_restart: false,
            target_path: final_path.to_string_lossy().into_owned(),
            new_version: new_version.into(),
            source_used: source.display_name().into(),
            sha256_hex,
            size_bytes,
            message: format!(
                "已通过 {} 完成 SHA-256 与 ELF 校验，文件已保存至 {}",
                source.display_name(),
                final_path.display()
            ),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (direct, gitcode_token, github_release);
        Err(CoreError::UnsupportedPlatform(
            "AppImage self-update is only supported on Linux".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn compares_semver_cleanly() {
        assert_eq!(parse_semver("v0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_semver("0.10.2-beta.1"), Some((0, 10, 2)));
        assert!(is_newer_version("0.2.0", "v0.3.0"));
        assert!(is_newer_version("0.2.0", "0.10.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
    }

    #[test]
    fn enforces_https_443_allowlist_and_blocks_rogue_redirects() {
        assert!(validate_update_url(
            "https://api.github.com/repos/Hukerr/lindeck/releases/latest",
            UpdateSourceKind::GitHub
        )
        .is_ok());
        assert!(validate_update_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123",
            UpdateSourceKind::GitHub
        )
        .is_ok());
        assert!(validate_update_url(
            "https://api.gitcode.com/api/v5/repos/alltogether/lindeck/releases/latest",
            UpdateSourceKind::GitCode
        )
        .is_ok());
        // Cross-host / downgrade / port / credential attacks rejected
        assert!(validate_update_url("http://github.com/a", UpdateSourceKind::GitHub).is_err());
        assert!(validate_update_url("https://evil.example.com/a", UpdateSourceKind::GitHub).is_err());
        assert!(validate_update_url("https://github.com:8443/a", UpdateSourceKind::GitHub).is_err());
        assert!(validate_update_url("https://user@gitcode.com/a", UpdateSourceKind::GitCode).is_err());
        assert!(validate_update_url("https://gitcode.com/a", UpdateSourceKind::GitHub).is_err());
    }

    #[test]
    fn selects_fastest_reachable_source_and_handles_proxy_vs_cn_direct() {
        let mk_ok = |src: UpdateSourceKind, ver: &str, ms: u64| SourceProbeResult {
            source: src.as_str().into(),
            label: src.display_name().into(),
            ok: true,
            latency_ms: ms,
            version: Some(ver.into()),
            tag_name: Some(format!("v{}", ver)),
            appimage_name: Some(format!("LinDeck-{}-x86_64.AppImage", ver)),
            appimage_url: Some(format!("https://{}.com/app.AppImage", src.as_str())),
            checksum_url: Some(format!("https://{}.com/SHA256SUMS.txt", src.as_str())),
            ..Default::default()
        };

        let now = Utc::now();
        let prefs = UpdatePrefsState::default();

        // Case 1: CN direct (no proxy), GitCode is faster (38ms vs 420ms) -> picks GitCode
        let r1 = select_best_source(
            "0.2.0",
            "auto",
            ProxyOverlayStatus {
                split_active: false,
                ..Default::default()
            },
            mk_ok(UpdateSourceKind::GitCode, "0.3.0", 38),
            mk_ok(UpdateSourceKind::GitHub, "0.3.0", 420),
            &prefs,
            now,
        );
        assert!(r1.has_update);
        assert_eq!(r1.selected_source.as_deref(), Some("gitcode"));

        // Case 2: Proxy/TUN active, GitHub is faster (65ms vs 140ms) -> picks GitHub
        let r2 = select_best_source(
            "0.2.0",
            "auto",
            ProxyOverlayStatus {
                split_active: true,
                tunnel_interfaces: vec!["tun0".into()],
                ..Default::default()
            },
            mk_ok(UpdateSourceKind::GitCode, "0.3.0", 140),
            mk_ok(UpdateSourceKind::GitHub, "0.3.0", 65),
            &prefs,
            now,
        );
        assert_eq!(r2.selected_source.as_deref(), Some("github"));

        // Case 3: GitCode is private/unavailable -> seamlessly picks GitHub
        let r3 = select_best_source(
            "0.2.0",
            "auto",
            ProxyOverlayStatus::default(),
            SourceProbeResult {
                source: "gitcode".into(),
                label: "GitCode 国内源".into(),
                ok: false,
                error: Some("401 Unauthorized".into()),
                ..Default::default()
            },
            mk_ok(UpdateSourceKind::GitHub, "0.3.0", 90),
            &prefs,
            now,
        );
        assert_eq!(r3.selected_source.as_deref(), Some("github"));

        // Case 4: GitHub has newer version than GitCode -> picks GitHub
        let r4 = select_best_source(
            "0.2.0",
            "auto",
            ProxyOverlayStatus::default(),
            mk_ok(UpdateSourceKind::GitCode, "0.2.0", 25),
            mk_ok(UpdateSourceKind::GitHub, "0.3.0", 180),
            &prefs,
            now,
        );
        assert_eq!(r4.selected_source.as_deref(), Some("github"));
        assert_eq!(r4.latest_version.as_deref(), Some("0.3.0"));
    }

    #[test]
    fn verifies_elf_magic_and_constant_time_sha256() {
        let tmp = std::env::temp_dir().join(format!("lindeck_upd_{}.AppImage", Uuid::new_v4()));
        let mut payload = vec![0x7f, b'E', b'L', b'F'];
        payload.extend_from_slice(&vec![0xABu8; 4096]);
        std::fs::write(&tmp, &payload).unwrap();

        let digest: [u8; 32] = Sha256::digest(&payload).into();
        let hex = encode_hex(&digest);
        let sums = format!("{}  LinDeck-0.3.0-x86_64.AppImage\n", hex);
        let parsed = parse_sha256sums_for_file(&sums, "LinDeck-0.3.0-x86_64.AppImage").unwrap();
        assert_eq!(parsed, digest);

        let (verified_hex, sz) = verify_staged_appimage(&tmp, &parsed, 1024).unwrap();
        assert_eq!(verified_hex, hex);
        assert_eq!(sz, payload.len() as u64);

        // Tampered digest fails
        let mut bad = parsed;
        bad[0] ^= 0xff;
        assert!(verify_staged_appimage(&tmp, &bad, 1024).is_err());

        // Non-ELF file fails even with matching SHA-256
        let non_elf = b"<html>404 not found</html>";
        std::fs::write(&tmp, non_elf).unwrap();
        let non_elf_digest: [u8; 32] = Sha256::digest(non_elf).into();
        assert!(verify_staged_appimage(&tmp, &non_elf_digest, 10).is_err());

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn parses_redirect_headers_and_sanitizes_gitcode_slug() {
        let hdr = "HTTP/2 302 \r\nlocation: https://objects.githubusercontent.com/dl/app.AppImage\r\n\r\n";
        let (code, loc) = parse_http_redirect_header(hdr);
        assert_eq!(code, 302);
        assert_eq!(
            loc.as_deref(),
            Some("https://objects.githubusercontent.com/dl/app.AppImage")
        );

        assert_eq!(
            sanitize_owner_repo("https://gitcode.com/alltogether/lindeck.git", "x/y"),
            "alltogether/lindeck"
        );
        assert_eq!(sanitize_owner_repo("../bad/path/inject", "alltogether/lindeck"), "alltogether/lindeck");
    }

    #[test]
    fn splits_curl_http_code_and_formats_concise_diagnostics() {
        let (body, code) = split_curl_body_and_http_code("{\"tag_name\":\"v0.4.0\"}\n200");
        assert_eq!(body, "{\"tag_name\":\"v0.4.0\"}");
        assert_eq!(code, Some(200));

        let (empty, zero) = split_curl_body_and_http_code("\n000");
        assert_eq!(empty, "");
        assert_eq!(zero, Some(0));

        let err_403 = format_probe_http_failure(
            Some(403),
            r#"{"message":"API rate limit exceeded"}"#,
            "",
            Some(0),
        );
        assert!(err_403.contains("HTTP 403"));
        assert!(err_403.contains("API rate limit exceeded"));

        let err_401 = format_probe_http_failure(Some(401), "", "", Some(0));
        assert!(err_401.contains("HTTP 401"));

        let err_net = format_probe_http_failure(
            Some(0),
            "",
            "curl: (28) Connection timed out after 5001 milliseconds\n",
            Some(28),
        );
        assert!(err_net.contains("curl: (28)"));
        assert!(!err_net.contains('\n'));
    }

    #[test]
    fn parses_gitcode_and_github_release_assets_including_amd64() {
        let payload = r#"{
            "tag_name": "v0.4.0",
            "body": "SteamOS fixes",
            "assets": [
                {"name": "LinDeck_0.4.0_amd64.AppImage", "browser_download_url": "https://gitcode.com/alltogether/lindeck/releases/download/v0.4.0/LinDeck_0.4.0_amd64.AppImage"}
            ],
            "attach_files": [
                {"file_name": "SHA256SUMS.txt", "download_url": "https://gitcode.com/alltogether/lindeck/releases/download/v0.4.0/SHA256SUMS.txt"}
            ]
        }"#;
        let parsed = parse_release_json(UpdateSourceKind::GitCode, payload, 55);
        assert!(parsed.ok);
        assert_eq!(parsed.version.as_deref(), Some("0.4.0"));
        assert_eq!(
            parsed.appimage_name.as_deref(),
            Some("LinDeck_0.4.0_amd64.AppImage")
        );
        assert!(parsed.checksum_url.is_some());
    }

    #[test]
    fn ignores_plugins_catalog_and_prereleases_in_releases_list_and_picks_v0_6_0() {
        let releases_payload = r#"[
            {
                "tag_name": "plugins-catalog",
                "prerelease": true,
                "draft": false,
                "body": "Curated Decky plugins",
                "assets": [
                    {"name": "plugins-catalog.json", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/plugins-catalog.json"},
                    {"name": "decky-framegen-0.9.5.zip", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/decky-framegen-0.9.5.zip"}
                ]
            },
            {
                "tag_name": "plugins-catalog",
                "prerelease": false,
                "draft": false,
                "assets": [
                    {"name": "plugins-catalog.json", "browser_download_url": "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/plugins-catalog.json"}
                ]
            },
            {
                "tag_name": "v0.7.0-rc1",
                "prerelease": true,
                "draft": false,
                "assets": [
                    {"name": "LinDeck-0.7.0-rc1-x86_64.AppImage", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.7.0-rc1/LinDeck-0.7.0-rc1-x86_64.AppImage"},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.7.0-rc1/SHA256SUMS.txt"}
                ]
            },
            {
                "tag_name": "v0.6.1",
                "prerelease": false,
                "draft": false,
                "assets": [
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.6.1/SHA256SUMS.txt"}
                ]
            },
            {
                "tag_name": "v0.5.0",
                "prerelease": false,
                "draft": false,
                "assets": [
                    {"name": "LinDeck-0.5.0-x86_64.AppImage", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.5.0/LinDeck-0.5.0-x86_64.AppImage"},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.5.0/SHA256SUMS.txt"}
                ]
            },
            {
                "tag_name": "v0.6.0",
                "prerelease": false,
                "draft": false,
                "body": "Game Mode plugin center release",
                "assets": [
                    {"name": "LinDeck-0.6.0-x86_64.AppImage", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.6.0/LinDeck-0.6.0-x86_64.AppImage"},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/Hukerr/lindeck/releases/download/v0.6.0/SHA256SUMS.txt"}
                ]
            }
        ]"#;

        let picked = parse_releases_list_json(UpdateSourceKind::GitHub, releases_payload, 48);
        assert!(picked.ok);
        assert!(is_valid_appimage_release(&picked));
        assert_eq!(picked.tag_name.as_deref(), Some("v0.6.0"));
        assert_eq!(picked.version.as_deref(), Some("0.6.0"));
        assert_eq!(
            picked.appimage_name.as_deref(),
            Some("LinDeck-0.6.0-x86_64.AppImage")
        );
        assert!(picked.checksum_url.is_some());

        // Single /releases/latest returning plugins-catalog or prerelease must fail validity check
        let catalog_latest = parse_release_json(
            UpdateSourceKind::GitCode,
            r#"{"tag_name":"plugins-catalog","prerelease":false,"assets":[{"name":"plugins-catalog.json","browser_download_url":"https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/plugins-catalog.json"}]}"#,
            30,
        );
        assert!(!is_valid_appimage_release(&catalog_latest));

        let missing_appimage = parse_release_json(
            UpdateSourceKind::GitHub,
            r#"{"tag_name":"v0.6.1","prerelease":false,"assets":[]}"#,
            30,
        );
        assert!(!is_valid_appimage_release(&missing_appimage));

        let prerelease_latest = parse_release_json(
            UpdateSourceKind::GitHub,
            r#"{"tag_name":"v0.7.0-rc1","prerelease":true,"assets":[{"name":"LinDeck-0.7.0-rc1-x86_64.AppImage","browser_download_url":"https://github.com/Hukerr/lindeck/releases/download/v0.7.0-rc1/LinDeck-0.7.0-rc1-x86_64.AppImage"}]}"#,
            30,
        );
        assert!(!prerelease_latest.ok);
        assert!(!is_valid_appimage_release(&prerelease_latest));

        // GitCode /releases?per_page=10 URL passes strict HTTPS-443 allowlist
        assert!(validate_update_url(
            "https://api.gitcode.com/api/v5/repos/alltogether/lindeck/releases?per_page=10",
            UpdateSourceKind::GitCode
        )
        .is_ok());
        assert!(validate_update_url(
            "https://api.github.com/repos/Hukerr/lindeck/releases?per_page=10",
            UpdateSourceKind::GitHub
        )
        .is_ok());
    }

    #[test]
    fn rejects_query_and_fragment_authority_bypass_and_restricts_token_hosts() {
        // Crafted URLs attempting to spoof `.gitcode.com` / `.githubusercontent.com` via ? or #
        for evil in [
            "https://evil.example.com?.gitcode.com/dl",
            "https://evil.example.com#.gitcode.com/dl",
            "https://evil.example.com?@gitcode.com/dl",
            "https://evil.example.com#@api.github.com/dl",
            "https://evil.example.com?.githubusercontent.com/dl",
            "https://gitcode.com:443@evil.example.com/dl",
            "https://api.gitcode.com/foo\nX-Inject: 1",
        ] {
            assert!(
                validate_update_url(evil, UpdateSourceKind::GitCode).is_err(),
                "expected crafted GitCode URL '{}' to be rejected",
                evil
            );
            assert!(
                validate_update_url(evil, UpdateSourceKind::GitHub).is_err(),
                "expected crafted GitHub URL '{}' to be rejected",
                evil
            );
        }

        // Valid URLs with query/fragment directly after host
        assert_eq!(
            validate_update_url("https://gitcode.com?tab=releases", UpdateSourceKind::GitCode).unwrap(),
            "gitcode.com"
        );
        assert_eq!(
            validate_update_url("https://github.com#readme", UpdateSourceKind::GitHub).unwrap(),
            "github.com"
        );

        // Token forwarding strictly restricted to exact GitCode origin hosts (not CDN buckets)
        assert!(is_gitcode_token_host("gitcode.com"));
        assert!(is_gitcode_token_host("api.gitcode.com"));
        assert!(is_gitcode_token_host("raw.gitcode.com"));
        assert!(!is_gitcode_token_host("obs.cn-north-4.myhuaweicloud.com"));
        assert!(!is_gitcode_token_host("cdn.aliyuncs.com"));
        assert!(!is_gitcode_token_host("github.com"));
    }

    #[test]
    fn cleans_up_stale_update_tmp_and_part_files() {
        let root = std::env::temp_dir().join(format!("lindeck_upd_clean_{}", Uuid::new_v4()));
        let updates_dir = root.join("updates");
        let app_dir = root.join("apps");
        std::fs::create_dir_all(&updates_dir).unwrap();
        std::fs::create_dir_all(&app_dir).unwrap();

        let stale_part = updates_dir.join("LinDeck-0.9.3-x86_64.AppImage.part");
        let stale_tmp = updates_dir.join("old.tmp");
        let stale_hdr = updates_dir.join("LinDeck-0.9.3-x86_64.AppImage.hdr");
        let keep_app = updates_dir.join("LinDeck-0.9.3-x86_64.AppImage");
        let sibling_tmp = app_dir.join(".LinDeck.update.12345.tmp");
        let real_app = app_dir.join("LinDeck.AppImage");

        std::fs::write(&stale_part, b"part").unwrap();
        std::fs::write(&stale_tmp, b"tmp").unwrap();
        std::fs::write(&stale_hdr, b"hdr").unwrap();
        std::fs::write(&keep_app, b"app").unwrap();
        std::fs::write(&sibling_tmp, b"sib").unwrap();
        std::fs::write(&real_app, b"real").unwrap();

        cleanup_stale_update_artifacts(&updates_dir, Some(&app_dir));

        assert!(!stale_part.exists());
        assert!(!stale_tmp.exists());
        assert!(!stale_hdr.exists());
        assert!(keep_app.exists());
        assert!(!sibling_tmp.exists());
        assert!(real_app.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
