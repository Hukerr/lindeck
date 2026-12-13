//! Reusable, hardened, O(1)-RAM streaming Pure-LAN Phone/PC QR Drop HTTP/1.1 server.
//!
//! Architectural invariants:
//! - Default OFF: [`LanDropManager::new`] allocates zero sockets and spawns zero threads.
//! - Zero external CDN / cloud / relay dependencies: QR codes are generated offline as pure SVG
//!   path data (`qrcodegen`), and the mobile upload UI is embedded inline with per-request CSP nonces.
//! - Constant-memory streaming: uploads stream directly from the TCP socket into a `create_new`
//!   `.part` file using a fixed 256 KiB buffer, keeping RAM flat even for multi-gigabyte ISOs.
//! - Tunnel-aware LAN IPv4 discovery: excludes loopback, link-local, FakeIP (`198.18.0.0/15`),
//!   CGNAT/Tailscale (`100.64.0.0/10`), VPN/TUN adapters, and container bridges.
//! - Deterministic cleanup: `stop()` and `Drop` wake the listener immediately, abort in-flight
//!   reads promptly, join all worker threads, and delete any unfinished `.part` files.

use crate::core::error::{CoreError, CoreResult};
use crate::core::files::validate_single_entry_name;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::network::is_tunnel_iface_name;
use chrono::Utc;
use parking_lot::Mutex;
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use uuid::Uuid;

const MAX_CONCURRENT_CONNECTIONS: usize = 4;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(15);
const BODY_READ_TIMEOUT: Duration = Duration::from_secs(30);
const SOCKET_POLL_TIMEOUT: Duration = Duration::from_millis(500);
const WRITE_TIMEOUT: Duration = Duration::from_secs(15);
const STREAM_BUF_SIZE: usize = 256 * 1024;
const PROGRESS_UPDATE_INTERVAL: Duration = Duration::from_millis(200);
const MAX_RECENT_UPLOADS: usize = 20;
const DEFAULT_MAX_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024; // 4 GiB
const DISK_HEADROOM_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB safety margin
const QR_QUIET_ZONE: i32 = 4;

const STRICT_API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'";

// ==================== Public Data Models ====================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanIpCandidate {
    pub iface: String,
    pub ip: String,
    pub kind: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanDropActiveTransfer {
    pub file_name: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanDropUploadedItem {
    pub file_name: String,
    pub saved_files: Vec<String>,
    pub size_bytes: u64,
    pub extracted: bool,
    pub completed_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanDropStatus {
    pub running: bool,
    pub target_dir: String,
    pub port: u16,
    pub selected_ip: Option<String>,
    pub url: Option<String>,
    pub qr_size: usize,
    pub qr_svg_path: String,
    pub available_ips: Vec<LanIpCandidate>,
    pub active_transfer: Option<LanDropActiveTransfer>,
    pub uploaded_count: usize,
    pub recent_uploads: Vec<LanDropUploadedItem>,
    pub last_error: Option<String>,
}

pub type LanDropArchiveExtractor =
    Arc<dyn Fn(&Path, &Path) -> CoreResult<Vec<String>> + Send + Sync>;

#[derive(Clone)]
pub struct LanDropStartConfig {
    pub target_dir: PathBuf,
    pub preferred_ip: Option<String>,
    pub allowed_extensions: Vec<String>,
    pub archive_extensions: Vec<String>,
    pub max_file_bytes: u64,
    pub title: String,
    pub extractor: Option<LanDropArchiveExtractor>,
}

impl Default for LanDropStartConfig {
    fn default() -> Self {
        Self {
            target_dir: PathBuf::new(),
            preferred_ip: None,
            allowed_extensions: Vec::new(),
            archive_extensions: Vec::new(),
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            title: "LinDeck · 局域网直传".to_string(),
            extractor: None,
        }
    }
}

impl std::fmt::Debug for LanDropStartConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanDropStartConfig")
            .field("target_dir", &self.target_dir)
            .field("preferred_ip", &self.preferred_ip)
            .field("allowed_extensions", &self.allowed_extensions)
            .field("archive_extensions", &self.archive_extensions)
            .field("max_file_bytes", &self.max_file_bytes)
            .field("title", &self.title)
            .field("has_extractor", &self.extractor.is_some())
            .finish()
    }
}

// ==================== QR Code SVG Path Generation ====================

/// Generate an offline ISO/IEC 18004 QR code as `(qr_size, svg_path)` with a 4-module quiet zone.
///
/// The frontend renders `<svg viewBox="0 0 {qr_size} {qr_size}"><path d={qr_svg_path}/></svg>`
/// with zero unsafe HTML injection and zero external network dependencies.
pub fn generate_qr_svg_path(text: &str) -> CoreResult<(usize, String)> {
    if text.trim().is_empty() {
        return Err(CoreError::InvalidInput("二维码内容不能为空".into()));
    }
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium)
        .map_err(|_| CoreError::InvalidInput("二维码内容超出最大长度限制".into()))?;
    let modules = qr.size();
    let total_size = (modules + QR_QUIET_ZONE * 2) as usize;

    let mut path = String::with_capacity((modules as usize) * (modules as usize) * 8);
    for y in 0..modules {
        for x in 0..modules {
            if qr.get_module(x, y) {
                let _ = write!(path, "M{},{}h1v1h-1z", x + QR_QUIET_ZONE, y + QR_QUIET_ZONE);
            }
        }
    }
    Ok((total_size, path))
}

// ==================== Tunnel-Aware LAN IPv4 Detection ====================

/// Return `true` if the interface name belongs to loopback, VPN/TUN, proxy core, or virtual bridge.
pub fn is_excluded_lan_interface(iface: &str) -> bool {
    let base = iface.trim().split('@').next().unwrap_or("").trim();
    if base.is_empty() {
        return true;
    }
    let lower = base.to_ascii_lowercase();
    if lower == "lo" || is_tunnel_iface_name(&lower) {
        return true;
    }
    const EXTRA_EXCLUDED_PREFIXES: &[&str] = &[
        "tap",
        "zt",
        "nebula",
        "docker",
        "veth",
        "virbr",
        "br-",
        "cni",
        "podman",
        "flannel",
        "cali",
        "lxc",
        "lxd",
        "waydroid",
        "vmnet",
        "vboxnet",
    ];
    EXTRA_EXCLUDED_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

/// Return `true` if `ip` is loopback, link-local, FakeIP (`198.18.0.0/15`), CGNAT/Tailscale
/// (`100.64.0.0/10`), unspecified, multicast, or broadcast.
pub fn is_excluded_lan_ipv4(ip: Ipv4Addr) -> bool {
    if ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
    {
        return true;
    }
    let [a, b, _, _] = ip.octets();
    // FakeIP / RFC 2544 benchmark range (198.18.0.0/15 — commonly used by mihomo/clash/sing-box)
    if a == 198 && (b == 18 || b == 19) {
        return true;
    }
    // CGNAT / Tailscale / RFC 6598 (100.64.0.0/10)
    if a == 100 && (64..=127).contains(&b) {
        return true;
    }
    false
}

fn classify_iface_kind(iface: &str) -> &'static str {
    let lower = iface.to_ascii_lowercase();
    if lower.starts_with("wlan")
        || lower.starts_with("wlp")
        || lower.starts_with("wlo")
        || lower.starts_with("wlx")
        || lower.starts_with("wifi")
    {
        "wifi"
    } else if lower.starts_with("eth")
        || lower.starts_with("enp")
        || lower.starts_with("eno")
        || lower.starts_with("ens")
        || lower.starts_with("enx")
    {
        "ethernet"
    } else {
        "other"
    }
}

fn format_candidate_label(kind: &str, iface: &str, ip: Ipv4Addr) -> String {
    match kind {
        "wifi" => format!("Wi-Fi ({}) · {}", iface, ip),
        "ethernet" => format!("有线网 ({}) · {}", iface, ip),
        _ => format!("{} · {}", iface, ip),
    }
}

fn candidate_rank_key(kind: &str, ip: Ipv4Addr, iface: &str) -> (u8, u8, String, [u8; 4]) {
    let is_private = ip.is_private();
    let primary = match (is_private, kind) {
        (true, "wifi") => 0,
        (true, "ethernet") => 1,
        (true, _) => 2,
        (false, "wifi") => 3,
        (false, "ethernet") => 4,
        (false, _) => 5,
    };
    let octets = ip.octets();
    // Within RFC1918, prefer common home LAN subnets 192.168.x.x > 10.x.x.x > 172.16-31.x.x
    let subnet_tiebreak = match octets {
        [192, 168, _, _] => 0,
        [10, _, _, _] => 1,
        [172, 16..=31, _, _] => 2,
        _ => 3,
    };
    (primary, subnet_tiebreak, iface.to_string(), octets)
}

/// Parse `ip -4 -o addr show scope global` output, filtering out tunnels/FakeIP/CGNAT/bridges
/// and ranking Wi-Fi RFC1918 > Ethernet RFC1918 > other.
pub fn parse_ip_addr_output(stdout: &str) -> Vec<LanIpCandidate> {
    let mut ranked: Vec<((u8, u8, String, [u8; 4]), LanIpCandidate)> = Vec::new();

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("scope host") || trimmed.contains("scope link") {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 4 {
            continue;
        }
        let iface_raw = tokens[1].trim_end_matches(':');
        let iface = iface_raw.split('@').next().unwrap_or(iface_raw).trim();
        if is_excluded_lan_interface(iface) {
            continue;
        }

        let Some(inet_pos) = tokens.iter().position(|&t| t == "inet") else {
            continue;
        };
        let Some(cidr_token) = tokens.get(inet_pos + 1) else {
            continue;
        };
        let ip_str = cidr_token.split('/').next().unwrap_or("").trim();
        let Ok(ip) = ip_str.parse::<Ipv4Addr>() else {
            continue;
        };
        if is_excluded_lan_ipv4(ip) {
            continue;
        }

        let kind = classify_iface_kind(iface);
        let label = format_candidate_label(kind, iface, ip);
        let rank = candidate_rank_key(kind, ip, iface);
        ranked.push((
            rank,
            LanIpCandidate {
                iface: iface.to_string(),
                ip: ip.to_string(),
                kind: kind.to_string(),
                label,
            },
        ));
    }

    ranked.sort_by(|a, b| a.0.cmp(&b.0));

    let mut seen_ips = HashSet::new();
    let mut out = Vec::with_capacity(ranked.len());
    for (_, cand) in ranked {
        if seen_ips.insert(cand.ip.clone()) {
            out.push(cand);
        }
    }
    out
}

/// Fallback route probe using a non-transmitting UDP `connect()` to inspect the OS-selected local IPv4.
fn udp_route_probe_ipv4() -> Option<LanIpCandidate> {
    for target in ["223.5.5.5:53", "114.114.114.114:53", "192.168.1.1:53"] {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if sock.connect(target).is_err() {
            continue;
        }
        if let Ok(SocketAddr::V4(v4)) = sock.local_addr() {
            let ip = *v4.ip();
            if !is_excluded_lan_ipv4(ip) {
                return Some(LanIpCandidate {
                    iface: "lan".to_string(),
                    ip: ip.to_string(),
                    kind: "other".to_string(),
                    label: format!("局域网 · {}", ip),
                });
            }
        }
    }
    None
}

/// Detect ranked local LAN IPv4 addresses while ignoring VPN tunnels, FakeIP, CGNAT, and bridges.
pub fn detect_lan_ipv4_candidates() -> Vec<LanIpCandidate> {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = host_command("ip");
        cmd.env("LC_ALL", "C")
            .args(["-4", "-o", "addr", "show", "scope", "global"]);
        if let Ok(output) = run_command_with_timeout(cmd, Duration::from_secs(3)) {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let candidates = parse_ip_addr_output(&stdout);
                if !candidates.is_empty() {
                    return candidates;
                }
            }
        }
    }

    udp_route_probe_ipv4().into_iter().collect()
}

// ==================== Disk Space & Filename Security ====================

#[cfg(target_os = "linux")]
fn available_disk_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let cpath = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut buf: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut buf) };
    if rc != 0 {
        return None;
    }
    let frsize = if buf.f_frsize > 0 {
        buf.f_frsize as u64
    } else {
        buf.f_bsize as u64
    };
    Some((buf.f_bavail as u64).saturating_mul(frsize))
}

#[cfg(not(target_os = "linux"))]
fn available_disk_bytes(_path: &Path) -> Option<u64> {
    None
}

fn decode_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Strictly percent-decode a UTF-8 header or query parameter without converting `+` to spaces.
pub fn percent_decode_utf8(raw: &str) -> CoreResult<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(CoreError::InvalidInput("URL 编码不完整".into()));
            }
            let hi = decode_hex_nibble(bytes[i + 1])
                .ok_or_else(|| CoreError::InvalidInput("URL 编码包含无效十六进制字符".into()))?;
            let lo = decode_hex_nibble(bytes[i + 2])
                .ok_or_else(|| CoreError::InvalidInput("URL 编码包含无效十六进制字符".into()))?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| CoreError::InvalidInput("文件名不是有效的 UTF-8 编码".into()))
}

fn normalize_extensions(exts: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in exts {
        let cleaned = raw.trim().trim_start_matches('.').to_ascii_lowercase();
        if !cleaned.is_empty()
            && cleaned.bytes().all(|b| b.is_ascii_alphanumeric())
            && !out.contains(&cleaned)
        {
            out.push(cleaned);
        }
    }
    out
}

/// Validate and sanitize an uploaded filename (`X-File-Name` header).
///
/// Rejects invalid percent-encoding, control chars (including NUL/CR/LF), `/`, `\`, `..`,
/// Windows drive prefixes, leading dotfiles, missing extensions, and disallowed extensions.
/// Returns `(clean_filename, lowercase_extension)`.
pub fn sanitize_upload_filename(
    raw_header: &str,
    allowed_extensions: &[String],
) -> CoreResult<(String, String)> {
    if raw_header.trim().is_empty() {
        return Err(CoreError::InvalidInput("缺少上传文件名 (X-File-Name)".into()));
    }
    let decoded = percent_decode_utf8(raw_header)?;
    if decoded.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "文件名包含非法控制字符，已拒绝上传".into(),
        ));
    }

    let clean = validate_single_entry_name(&decoded)?;
    if clean.starts_with('.') {
        return Err(CoreError::SecurityViolation(
            "禁止上传以 '.' 开头的隐藏文件".into(),
        ));
    }
    if clean.len() >= 2 && clean.as_bytes()[0].is_ascii_alphabetic() && clean.as_bytes()[1] == b':'
    {
        return Err(CoreError::SecurityViolation(
            "文件名禁止包含盘符前缀".into(),
        ));
    }

    let Some((stem, raw_ext)) = clean.rsplit_once('.') else {
        return Err(CoreError::InvalidInput("文件缺少扩展名".into()));
    };
    if stem.trim().is_empty() || raw_ext.trim().is_empty() {
        return Err(CoreError::InvalidInput("文件名或扩展名无效".into()));
    }
    let ext = raw_ext.to_ascii_lowercase();
    let allowed = normalize_extensions(allowed_extensions);
    if !allowed.is_empty() && !allowed.iter().any(|a| a == &ext) {
        let hint = allowed
            .iter()
            .map(|e| format!(".{}", e))
            .collect::<Vec<_>>()
            .join(" / ");
        return Err(CoreError::InvalidInput(format!(
            "不支持的文件格式 .{}（仅允许：{}）",
            ext, hint
        )));
    }

    Ok((clean, ext))
}

fn split_non_clobber_stem_ext(file_name: &str) -> (&str, &str) {
    let lower = file_name.to_ascii_lowercase();
    for compound in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if lower.ends_with(compound) && file_name.len() > compound.len() {
            let split_at = file_name.len() - compound.len();
            return (&file_name[..split_at], &file_name[split_at..]);
        }
    }
    match file_name.rfind('.') {
        Some(idx) if idx > 0 => (&file_name[..idx], &file_name[idx..]),
        _ => (file_name, ""),
    }
}

fn resolve_unique_dest_path(target_dir: &Path, clean_name: &str) -> CoreResult<PathBuf> {
    let (stem, ext) = split_non_clobber_stem_ext(clean_name);
    for attempt in 0..=9999usize {
        let candidate = if attempt == 0 {
            clean_name.to_string()
        } else {
            format!("{} ({}){}", stem, attempt, ext)
        };
        let path = target_dir.join(&candidate);
        if !path.exists() && fs::symlink_metadata(&path).is_err() {
            return Ok(path);
        }
    }
    Err(CoreError::Io(io::Error::new(
        ErrorKind::AlreadyExists,
        "目标目录中同名文件过多，无法分配唯一文件名",
    )))
}

fn open_part_file(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    opts.open(path)
}

// ==================== Internal Server State & RAII Guards ====================

struct SessionRuntimeState {
    selected_ip: Option<String>,
    url: Option<String>,
    qr_size: usize,
    qr_svg_path: String,
    available_ips: Vec<LanIpCandidate>,
    active_transfer_id: Option<u64>,
    active_transfer: Option<LanDropActiveTransfer>,
    uploaded_count: usize,
    recent_uploads: Vec<LanDropUploadedItem>,
    last_error: Option<String>,
}

struct SharedSession {
    token: String,
    port: u16,
    target_dir: PathBuf,
    title: String,
    allowed_extensions: Vec<String>,
    archive_extensions: Vec<String>,
    max_file_bytes: u64,
    extractor: Option<LanDropArchiveExtractor>,
    shutdown: AtomicBool,
    active_conns: AtomicUsize,
    next_transfer_id: AtomicU64,
    dest_lock: Mutex<()>,
    state: Mutex<SessionRuntimeState>,
}

impl SharedSession {
    fn snapshot(&self) -> LanDropStatus {
        let st = self.state.lock();
        LanDropStatus {
            running: !self.shutdown.load(Ordering::Acquire),
            target_dir: self.target_dir.to_string_lossy().into_owned(),
            port: self.port,
            selected_ip: st.selected_ip.clone(),
            url: st.url.clone(),
            qr_size: st.qr_size,
            qr_svg_path: st.qr_svg_path.clone(),
            available_ips: st.available_ips.clone(),
            active_transfer: st.active_transfer.clone(),
            uploaded_count: st.uploaded_count,
            recent_uploads: st.recent_uploads.clone(),
            last_error: st.last_error.clone(),
        }
    }

    fn verify_token(&self, provided: Option<&str>) -> bool {
        let Some(cand) = provided else {
            return false;
        };
        bool::from(self.token.as_bytes().ct_eq(cand.as_bytes()))
    }

    fn set_error(&self, msg: String) {
        self.state.lock().last_error = Some(msg);
    }
}

struct ActiveServer {
    session: Arc<SharedSession>,
    accept_thread: Option<JoinHandle<()>>,
    worker_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

/// Manages the lifecycle of an on-demand, zero-idle Pure-LAN QR Drop HTTP/1.1 server.
pub struct LanDropManager {
    active: Mutex<Option<ActiveServer>>,
}

impl Default for LanDropManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LanDropManager {
    /// Create a new manager in the OFF state (zero sockets, zero threads).
    pub fn new() -> Self {
        Self {
            active: Mutex::new(None),
        }
    }

    /// Start the Pure-LAN QR Drop server, replacing any previously active session cleanly.
    pub fn start(&self, cfg: LanDropStartConfig) -> CoreResult<LanDropStatus> {
        let candidates = detect_lan_ipv4_candidates();
        if candidates.is_empty() {
            return Err(CoreError::InvalidInput(
                "未检测到可用的局域网 IPv4 地址，请确认设备已连接 Wi-Fi 或有线网络".into(),
            ));
        }
        self.start_with_candidates(cfg, candidates)
    }

    fn start_with_candidates(
        &self,
        cfg: LanDropStartConfig,
        candidates: Vec<LanIpCandidate>,
    ) -> CoreResult<LanDropStatus> {
        if cfg.target_dir.as_os_str().is_empty() {
            return Err(CoreError::InvalidInput("接收目录不能为空".into()));
        }
        if candidates.is_empty() {
            return Err(CoreError::InvalidInput("未提供可用的局域网 IPv4 地址".into()));
        }

        // Stop any existing session before starting a fresh one.
        let _ = self.stop();

        fs::create_dir_all(&cfg.target_dir)?;
        let meta = fs::metadata(&cfg.target_dir)?;
        if !meta.is_dir() {
            return Err(CoreError::InvalidInput(format!(
                "接收目标不是文件夹：{}",
                cfg.target_dir.display()
            )));
        }

        let listener = TcpListener::bind(("0.0.0.0", 0))?;
        let port = listener.local_addr()?.port();
        let token = Uuid::new_v4().as_simple().to_string();

        let selected_ip = cfg
            .preferred_ip
            .as_deref()
            .map(str::trim)
            .filter(|pref| !pref.is_empty() && candidates.iter().any(|c| c.ip == *pref))
            .map(str::to_string)
            .unwrap_or_else(|| candidates[0].ip.clone());

        let url = format!("http://{}:{}/?t={}", selected_ip, port, token);
        let (qr_size, qr_svg_path) = generate_qr_svg_path(&url)?;

        let allowed_extensions = normalize_extensions(&cfg.allowed_extensions);
        let archive_extensions = normalize_extensions(&cfg.archive_extensions);
        let max_file_bytes = if cfg.max_file_bytes == 0 {
            DEFAULT_MAX_FILE_BYTES
        } else {
            cfg.max_file_bytes
        };
        let title = if cfg.title.trim().is_empty() {
            "LinDeck · 局域网直传".to_string()
        } else {
            cfg.title.trim().to_string()
        };

        let session = Arc::new(SharedSession {
            token,
            port,
            target_dir: cfg.target_dir,
            title,
            allowed_extensions,
            archive_extensions,
            max_file_bytes,
            extractor: cfg.extractor,
            shutdown: AtomicBool::new(false),
            active_conns: AtomicUsize::new(0),
            next_transfer_id: AtomicU64::new(1),
            dest_lock: Mutex::new(()),
            state: Mutex::new(SessionRuntimeState {
                selected_ip: Some(selected_ip),
                url: Some(url),
                qr_size,
                qr_svg_path,
                available_ips: candidates,
                active_transfer_id: None,
                active_transfer: None,
                uploaded_count: 0,
                recent_uploads: Vec::new(),
                last_error: None,
            }),
        });

        let worker_threads: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        let accept_session = Arc::clone(&session);
        let accept_workers = Arc::clone(&worker_threads);

        let accept_thread = thread::Builder::new()
            .name("lindeck-lan-drop-accept".to_string())
            .spawn(move || {
                run_accept_loop(listener, accept_session, accept_workers);
            })
            .map_err(|e| {
                CoreError::Io(io::Error::new(
                    ErrorKind::Other,
                    format!("无法启动局域网直传监听线程：{}", e),
                ))
            })?;

        let status = session.snapshot();
        *self.active.lock() = Some(ActiveServer {
            session,
            accept_thread: Some(accept_thread),
            worker_threads,
        });
        Ok(status)
    }

    /// Return the current status snapshot (safe to poll; returns `running = false` when stopped).
    pub fn status(&self) -> LanDropStatus {
        let guard = self.active.lock();
        match guard.as_ref() {
            Some(active) => active.session.snapshot(),
            None => LanDropStatus::default(),
        }
    }

    /// Switch the advertised LAN IP and regenerate the QR code without restarting the listener.
    pub fn switch_ip(&self, ip: &str) -> CoreResult<LanDropStatus> {
        let requested = ip.trim();
        if requested.is_empty() {
            return Err(CoreError::InvalidInput("局域网 IP 不能为空".into()));
        }
        let parsed: Ipv4Addr = requested
            .parse()
            .map_err(|_| CoreError::InvalidInput(format!("无效的 IPv4 地址：{}", requested)))?;
        let requested_norm = parsed.to_string();

        let session = {
            let guard = self.active.lock();
            match guard.as_ref() {
                Some(active) => Arc::clone(&active.session),
                None => {
                    return Err(CoreError::InvalidInput("局域网直传服务未启动".into()));
                }
            }
        };

        let mut st = session.state.lock();
        if !st.available_ips.iter().any(|c| c.ip == requested_norm) {
            let refreshed = detect_lan_ipv4_candidates();
            if !refreshed.is_empty() {
                st.available_ips = refreshed;
            }
            if !st.available_ips.iter().any(|c| c.ip == requested_norm) {
                return Err(CoreError::InvalidInput(format!(
                    "未在当前可用网卡中找到 IPv4 地址：{}",
                    requested_norm
                )));
            }
        }

        let url = format!("http://{}:{}/?t={}", requested_norm, session.port, session.token);
        let (qr_size, qr_svg_path) = generate_qr_svg_path(&url)?;
        st.selected_ip = Some(requested_norm);
        st.url = Some(url);
        st.qr_size = qr_size;
        st.qr_svg_path = qr_svg_path;
        st.last_error = None;
        drop(st);

        Ok(session.snapshot())
    }

    /// Deterministically stop the server, wake the listener, join all threads, and release the port.
    pub fn stop(&self) -> LanDropStatus {
        let active = self.active.lock().take();
        let Some(mut active) = active else {
            return LanDropStatus::default();
        };

        active.session.shutdown.store(true, Ordering::SeqCst);

        // Wake the blocking `TcpListener::accept()` via a fast loopback connect.
        let wake_addr = SocketAddr::from(([127, 0, 0, 1], active.session.port));
        let _ = TcpStream::connect_timeout(&wake_addr, Duration::from_millis(250));

        if let Some(handle) = active.accept_thread.take() {
            let _ = handle.join();
        }

        let workers: Vec<JoinHandle<()>> = {
            let mut list = active.worker_threads.lock();
            std::mem::take(&mut *list)
        };
        for handle in workers {
            let _ = handle.join();
        }

        LanDropStatus::default()
    }
}

impl Drop for LanDropManager {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

struct ConnSlotGuard {
    session: Arc<SharedSession>,
}

impl Drop for ConnSlotGuard {
    fn drop(&mut self) {
        self.session.active_conns.fetch_sub(1, Ordering::AcqRel);
    }
}

fn try_acquire_conn_slot(session: &Arc<SharedSession>) -> Option<ConnSlotGuard> {
    let mut cur = session.active_conns.load(Ordering::Acquire);
    loop {
        if cur >= MAX_CONCURRENT_CONNECTIONS {
            return None;
        }
        match session.active_conns.compare_exchange_weak(
            cur,
            cur + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                return Some(ConnSlotGuard {
                    session: Arc::clone(session),
                });
            }
            Err(actual) => cur = actual,
        }
    }
}

struct PartFileGuard {
    path: PathBuf,
    keep: bool,
}

impl PartFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, keep: false }
    }

    fn update_path(&mut self, new_path: PathBuf) {
        self.path = new_path;
    }

    fn keep(&mut self) {
        self.keep = true;
    }
}

impl Drop for PartFileGuard {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct ActiveTransferGuard {
    session: Arc<SharedSession>,
    transfer_id: u64,
}

impl ActiveTransferGuard {
    fn start(session: Arc<SharedSession>, file_name: String, total_bytes: u64) -> Self {
        let transfer_id = session.next_transfer_id.fetch_add(1, Ordering::Relaxed);
        {
            let mut st = session.state.lock();
            st.active_transfer_id = Some(transfer_id);
            st.active_transfer = Some(LanDropActiveTransfer {
                file_name,
                received_bytes: 0,
                total_bytes,
                speed_bps: 0,
            });
        }
        Self {
            session,
            transfer_id,
        }
    }

    fn update(&self, received_bytes: u64, speed_bps: u64) {
        let mut st = self.session.state.lock();
        if st.active_transfer_id == Some(self.transfer_id) {
            if let Some(ref mut transfer) = st.active_transfer {
                transfer.received_bytes = received_bytes;
                transfer.speed_bps = speed_bps;
            }
        }
    }
}

impl Drop for ActiveTransferGuard {
    fn drop(&mut self) {
        let mut st = self.session.state.lock();
        if st.active_transfer_id == Some(self.transfer_id) {
            st.active_transfer_id = None;
            st.active_transfer = None;
        }
    }
}

// ==================== Accept Loop & HTTP/1.1 Server ====================

fn run_accept_loop(
    listener: TcpListener,
    session: Arc<SharedSession>,
    worker_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
) {
    while !session.shutdown.load(Ordering::Acquire) {
        let (mut stream, _peer) = match listener.accept() {
            Ok(pair) => pair,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => {
                if session.shutdown.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
                continue;
            }
        };

        if session.shutdown.load(Ordering::Acquire) {
            drop(stream);
            break;
        }

        // Prune finished worker handles so the vector stays bounded over long sessions.
        {
            let mut list = worker_threads.lock();
            let mut remaining = Vec::with_capacity(list.len());
            for handle in list.drain(..) {
                if handle.is_finished() {
                    let _ = handle.join();
                } else {
                    remaining.push(handle);
                }
            }
            *list = remaining;
        }

        let Some(slot_guard) = try_acquire_conn_slot(&session) else {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
            let body = serde_json::json!({
                "ok": false,
                "error": "当前连接数已达上限（最多 4 个并发连接），请稍后重试"
            })
            .to_string();
            let _ = write_http_response_with_linger(
                &mut stream,
                503,
                "Service Unavailable",
                "application/json; charset=utf-8",
                STRICT_API_CSP,
                body.as_bytes(),
                None,
                16 * 1024,
                Duration::from_millis(50),
            );
            continue;
        };

        let conn_session = Arc::clone(&session);
        let spawn_res = thread::Builder::new()
            .name("lindeck-lan-drop-conn".to_string())
            .spawn(move || {
                let _guard = slot_guard;
                handle_connection(stream, conn_session);
            });

        match spawn_res {
            Ok(handle) => {
                worker_threads.lock().push(handle);
            }
            Err(_) => {
                // Slot guard was moved into closure or dropped on spawn failure.
            }
        }
    }
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    query: Option<String>,
    headers: HashMap<String, String>,
    body_prefix: Vec<u8>,
}

enum ReadRequestError {
    EmptyEof,
    Shutdown,
    Timeout,
    HeaderTooLarge,
    BadRequest(&'static str),
    Io,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn read_http_request(
    stream: &mut TcpStream,
    shutdown: &AtomicBool,
) -> Result<ParsedHttpRequest, ReadRequestError> {
    let _ = stream.set_read_timeout(Some(SOCKET_POLL_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));

    let started = Instant::now();
    let mut raw = Vec::with_capacity(2048);
    let mut chunk = [0u8; 4096];

    let header_end = loop {
        if shutdown.load(Ordering::Acquire) {
            return Err(ReadRequestError::Shutdown);
        }
        if started.elapsed() >= HEADER_READ_TIMEOUT {
            return Err(ReadRequestError::Timeout);
        }

        match stream.read(&mut chunk) {
            Ok(0) => {
                if raw.is_empty() {
                    return Err(ReadRequestError::EmptyEof);
                }
                return Err(ReadRequestError::BadRequest("请求头不完整"));
            }
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_header_end(&raw) {
                    if pos > MAX_HEADER_BYTES {
                        return Err(ReadRequestError::HeaderTooLarge);
                    }
                    break pos;
                }
                if raw.len() > MAX_HEADER_BYTES + 4 {
                    return Err(ReadRequestError::HeaderTooLarge);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(_) => return Err(ReadRequestError::Io),
        }
    };

    let header_str = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| ReadRequestError::BadRequest("请求头包含非法 UTF-8 编码"))?;
    let body_prefix = raw[header_end + 4..].to_vec();

    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or(ReadRequestError::BadRequest("缺少 HTTP 请求行"))?;
    let mut req_parts = request_line.split_whitespace();
    let method = req_parts
        .next()
        .ok_or(ReadRequestError::BadRequest("缺少 HTTP 方法"))?
        .to_ascii_uppercase();
    let target = req_parts
        .next()
        .ok_or(ReadRequestError::BadRequest("缺少请求路径"))?;
    let version = req_parts
        .next()
        .ok_or(ReadRequestError::BadRequest("缺少 HTTP 版本"))?;
    if req_parts.next().is_some() || !version.starts_with("HTTP/1.") {
        return Err(ReadRequestError::BadRequest("不支持的 HTTP 请求行格式"));
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q.to_string())),
        None => (target.to_string(), None),
    };

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, val)) = line.split_once(':') else {
            return Err(ReadRequestError::BadRequest("请求头格式无效"));
        };
        let key = name.trim().to_ascii_lowercase();
        let value = val.trim().to_string();
        if key.is_empty() {
            return Err(ReadRequestError::BadRequest("请求头名称为空"));
        }
        if key == "content-length" {
            if let Some(existing) = headers.get(&key) {
                if existing != &value {
                    return Err(ReadRequestError::BadRequest("检测到冲突的 Content-Length 请求头"));
                }
            }
        }
        headers.insert(key, value);
    }

    Ok(ParsedHttpRequest {
        method,
        path,
        query,
        headers,
        body_prefix,
    })
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return percent_decode_utf8(v).ok();
            }
        }
    }
    None
}

/// Perform a bounded RFC 7230 §6.6 lingering drain after `Shutdown::Write` so closing the socket
/// emits a clean TCP FIN instead of a TCP RST when unread request bytes remain in the receive
/// buffer (prevents discarding early error responses like 403/413/431/503/507 on clients).
fn linger_drain_before_close(stream: &mut TcpStream, max_bytes: usize, max_wait: Duration) {
    let per_read = max_wait.min(Duration::from_millis(40));
    let _ = stream.set_read_timeout(Some(per_read));
    let started = Instant::now();
    let mut drained = 0usize;
    let mut scratch = [0u8; 4096];

    while drained < max_bytes && started.elapsed() < max_wait {
        match stream.read(&mut scratch) {
            Ok(0) => break,
            Ok(n) => {
                drained = drained.saturating_add(n);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn write_http_response_with_linger(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    content_type: &str,
    csp: &str,
    body: &[u8],
    extra_header: Option<&str>,
    linger_bytes: usize,
    linger_wait: Duration,
) -> io::Result<()> {
    let mut head = String::with_capacity(384);
    let _ = write!(
        head,
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {}\r\n\
         Connection: close\r\n",
        status_code,
        reason,
        content_type,
        body.len(),
        csp
    );
    if let Some(extra) = extra_header {
        let _ = write!(head, "{}\r\n", extra);
    }
    head.push_str("\r\n");

    stream.write_all(head.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
    linger_drain_before_close(stream, linger_bytes, linger_wait);
    Ok(())
}

fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    content_type: &str,
    csp: &str,
    body: &[u8],
    extra_header: Option<&str>,
) -> io::Result<()> {
    write_http_response_with_linger(
        stream,
        status_code,
        reason,
        content_type,
        csp,
        body,
        extra_header,
        64 * 1024,
        Duration::from_millis(150),
    )
}

fn write_json_error(stream: &mut TcpStream, status_code: u16, reason: &str, msg: &str) {
    let body = serde_json::json!({
        "ok": false,
        "error": msg,
    })
    .to_string();
    let _ = write_http_response(
        stream,
        status_code,
        reason,
        "application/json; charset=utf-8",
        STRICT_API_CSP,
        body.as_bytes(),
        None,
    );
}

fn handle_connection(mut stream: TcpStream, session: Arc<SharedSession>) {
    let req = match read_http_request(&mut stream, &session.shutdown) {
        Ok(r) => r,
        Err(ReadRequestError::EmptyEof | ReadRequestError::Shutdown | ReadRequestError::Io) => {
            return;
        }
        Err(ReadRequestError::Timeout) => {
            write_json_error(&mut stream, 408, "Request Timeout", "请求头读取超时");
            return;
        }
        Err(ReadRequestError::HeaderTooLarge) => {
            write_json_error(
                &mut stream,
                431,
                "Request Header Fields Too Large",
                "HTTP 请求头超过 16 KiB 安全上限",
            );
            return;
        }
        Err(ReadRequestError::BadRequest(msg)) => {
            write_json_error(&mut stream, 400, "Bad Request", msg);
            return;
        }
    };

    match req.path.as_str() {
        "/" => handle_index_page(&mut stream, &req, &session),
        "/api/status" => handle_api_status(&mut stream, &req, &session),
        "/api/upload" => handle_api_upload(&mut stream, &req, &session),
        "/favicon.ico" => {
            let _ = write_http_response(
                &mut stream,
                204,
                "No Content",
                "text/plain; charset=utf-8",
                STRICT_API_CSP,
                b"",
                None,
            );
        }
        _ => {
            write_json_error(&mut stream, 404, "Not Found", "请求的路径不存在");
        }
    }
}

fn handle_index_page(stream: &mut TcpStream, req: &ParsedHttpRequest, session: &Arc<SharedSession>) {
    let token = query_param(req.query.as_deref(), "t");
    if !session.verify_token(token.as_deref()) {
        let body = "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">\
            <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
            <title>访问受限</title></head><body>\
            <h2>403 · 会话令牌无效或已过期</h2>\
            <p>请重新扫描 Steam Deck 屏幕上的最新二维码打开直传页面。</p></body></html>";
        let _ = write_http_response(
            stream,
            403,
            "Forbidden",
            "text/html; charset=utf-8",
            STRICT_API_CSP,
            body.as_bytes(),
            None,
        );
        return;
    }

    if req.method != "GET" && req.method != "HEAD" {
        let body = serde_json::json!({"ok": false, "error": "仅支持 GET 访问页面"}).to_string();
        let _ = write_http_response(
            stream,
            405,
            "Method Not Allowed",
            "application/json; charset=utf-8",
            STRICT_API_CSP,
            body.as_bytes(),
            Some("Allow: GET, HEAD"),
        );
        return;
    }

    let nonce = Uuid::new_v4().as_simple().to_string();
    let html = render_upload_html(session, &nonce);
    let csp = format!(
        "default-src 'none'; script-src 'nonce-{0}'; style-src 'nonce-{0}'; \
         connect-src 'self'; img-src 'self' data:; base-uri 'none'; \
         form-action 'self'; frame-ancestors 'none'; object-src 'none'",
        nonce
    );
    let body = if req.method == "HEAD" {
        &[][..]
    } else {
        html.as_bytes()
    };
    let _ = write_http_response(
        stream,
        200,
        "OK",
        "text/html; charset=utf-8",
        &csp,
        body,
        None,
    );
}

fn handle_api_status(stream: &mut TcpStream, req: &ParsedHttpRequest, session: &Arc<SharedSession>) {
    let header_token = req.headers.get("x-landrop-token").map(String::as_str);
    let query_token = query_param(req.query.as_deref(), "t");
    let authed = session.verify_token(header_token) || session.verify_token(query_token.as_deref());
    if !authed {
        write_json_error(stream, 403, "Forbidden", "令牌校验失败，请重新扫码");
        return;
    }

    if req.method != "GET" {
        let body = serde_json::json!({"ok": false, "error": "仅支持 GET"}).to_string();
        let _ = write_http_response(
            stream,
            405,
            "Method Not Allowed",
            "application/json; charset=utf-8",
            STRICT_API_CSP,
            body.as_bytes(),
            Some("Allow: GET"),
        );
        return;
    }

    let snap = session.snapshot();
    let body = serde_json::json!({
        "ok": true,
        "title": session.title,
        "uploaded_count": snap.uploaded_count,
        "active_transfer": snap.active_transfer,
        "recent_uploads": snap.recent_uploads,
        "max_file_bytes": session.max_file_bytes,
        "allowed_extensions": session.allowed_extensions,
        "archive_extensions": session.archive_extensions,
        "can_auto_extract": session.extractor.is_some() && !session.archive_extensions.is_empty(),
    })
    .to_string();

    let _ = write_http_response(
        stream,
        200,
        "OK",
        "application/json; charset=utf-8",
        STRICT_API_CSP,
        body.as_bytes(),
        None,
    );
}

fn handle_api_upload(stream: &mut TcpStream, req: &ParsedHttpRequest, session: &Arc<SharedSession>) {
    let token = req.headers.get("x-landrop-token").map(String::as_str);
    if !session.verify_token(token) {
        write_json_error(stream, 403, "Forbidden", "令牌校验失败，请重新扫码");
        return;
    }

    if req.method != "POST" {
        let body = serde_json::json!({"ok": false, "error": "仅支持 POST 上传"}).to_string();
        let _ = write_http_response(
            stream,
            405,
            "Method Not Allowed",
            "application/json; charset=utf-8",
            STRICT_API_CSP,
            body.as_bytes(),
            Some("Allow: POST"),
        );
        return;
    }

    if req.headers.contains_key("transfer-encoding") {
        write_json_error(
            stream,
            411,
            "Length Required",
            "不支持分块传输 (Transfer-Encoding)，请提供精确的 Content-Length",
        );
        return;
    }

    let Some(cl_raw) = req.headers.get("content-length") else {
        write_json_error(
            stream,
            411,
            "Length Required",
            "缺少 Content-Length 请求头",
        );
        return;
    };

    if cl_raw.is_empty() || !cl_raw.bytes().all(|b| b.is_ascii_digit()) {
        write_json_error(stream, 400, "Bad Request", "Content-Length 数值无效");
        return;
    }

    let Ok(content_length) = cl_raw.parse::<u64>() else {
        write_json_error(stream, 400, "Bad Request", "Content-Length 数值无效");
        return;
    };

    if content_length == 0 {
        write_json_error(stream, 400, "Bad Request", "禁止上传空文件 (0 字节)");
        return;
    }

    if content_length > session.max_file_bytes {
        let limit_label = if session.max_file_bytes >= 1024 * 1024 {
            format!("{} MB", session.max_file_bytes / (1024 * 1024))
        } else {
            format!("{} B", session.max_file_bytes)
        };
        write_json_error(
            stream,
            413,
            "Payload Too Large",
            &format!("文件超过单文件大小上限（最大 {}）", limit_label),
        );
        return;
    }

    let raw_file_name = req
        .headers
        .get("x-file-name")
        .map(String::as_str)
        .unwrap_or("");
    let (clean_name, ext) = match sanitize_upload_filename(raw_file_name, &session.allowed_extensions)
    {
        Ok(pair) => pair,
        Err(e) => {
            write_json_error(stream, 400, "Bad Request", &e.to_string());
            return;
        }
    };

    let auto_extract = req
        .headers
        .get("x-auto-extract")
        .map(|v| {
            let t = v.trim();
            t == "1" || t.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false);

    if let Err(e) = fs::create_dir_all(&session.target_dir) {
        let msg = format!("无法准备接收目录：{}", e);
        session.set_error(msg.clone());
        write_json_error(stream, 500, "Internal Server Error", &msg);
        return;
    }

    if let Some(avail) = available_disk_bytes(&session.target_dir) {
        let required = content_length.saturating_add(DISK_HEADROOM_BYTES);
        if avail < required {
            let need_mb = (content_length as f64 / (1024.0 * 1024.0)).ceil() as u64;
            let free_mb = avail / (1024 * 1024);
            let msg = format!(
                "目标磁盘剩余空间不足（当前可用 {} MB，需要约 {} MB + 64 MB 安全余量）",
                free_mb, need_mb
            );
            session.set_error(msg.clone());
            write_json_error(stream, 507, "Insufficient Storage", &msg);
            return;
        }
    }

    // Honor `Expect: 100-continue` only after all pre-flight checks succeed.
    if req
        .headers
        .get("expect")
        .map(|v| v.eq_ignore_ascii_case("100-continue"))
        .unwrap_or(false)
    {
        if stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() || stream.flush().is_err() {
            return;
        }
    }

    let upload_uuid = Uuid::new_v4().as_simple().to_string();
    let part_path = session
        .target_dir
        .join(format!(".lan-drop-{}.part", upload_uuid));

    let part_file = match open_part_file(&part_path) {
        Ok(f) => f,
        Err(e) => {
            let msg = format!("无法创建临时接收文件：{}", e);
            session.set_error(msg.clone());
            write_json_error(stream, 500, "Internal Server Error", &msg);
            return;
        }
    };
    let mut part_guard = PartFileGuard::new(part_path.clone());
    let transfer_guard = ActiveTransferGuard::start(
        Arc::clone(session),
        clean_name.clone(),
        content_length,
    );

    // Stream inside an explicit inner scope so `part_file` is ALWAYS flushed and closed
    // before any rename/extract or `.part` cleanup on error (essential on both Linux & Windows).
    let stream_outcome = {
        let mut f = part_file;
        stream_body_to_file(
            stream,
            &req.body_prefix,
            content_length,
            &mut f,
            &session.shutdown,
            &transfer_guard,
        )
    };

    match stream_outcome {
        Ok(()) => {}
        Err(StreamError::Shutdown) => {
            write_json_error(
                stream,
                503,
                "Service Unavailable",
                "直传服务已停止，传输已中断并清理临时文件",
            );
            return;
        }
        Err(StreamError::Timeout) => {
            let msg = format!("接收 {} 超时，已清理未完成数据", clean_name);
            session.set_error(msg.clone());
            write_json_error(stream, 408, "Request Timeout", &msg);
            return;
        }
        Err(StreamError::Disconnected) => {
            // Client aborted or closed mid-upload; PartFileGuard cleans up `.part`.
            return;
        }
        Err(StreamError::DiskWrite(msg)) => {
            session.set_error(msg.clone());
            write_json_error(stream, 500, "Internal Server Error", &msg);
            return;
        }
    }

    let is_archive = session.archive_extensions.iter().any(|a| a == &ext);
    let (saved_files, extracted) = match (is_archive && auto_extract, session.extractor.as_ref()) {
        (true, Some(extractor)) => {
            // Rename `.lan-drop-<uuid>.part` -> `.lan-drop-<uuid>.<ext>` so archive format
            // inspection sees the real archive suffix while remaining hidden (leading `.`).
            let staged_archive = session
                .target_dir
                .join(format!(".lan-drop-{}.{}", upload_uuid, ext));
            if let Err(e) = fs::rename(&part_path, &staged_archive) {
                let msg = format!("无法准备压缩包解压阶段：{}", e);
                session.set_error(msg.clone());
                write_json_error(stream, 500, "Internal Server Error", &msg);
                return;
            }
            part_guard.update_path(staged_archive.clone());

            match extractor(&staged_archive, &session.target_dir) {
                Ok(files) => {
                    // `part_guard` stays `keep = false`, so the staged archive is removed on drop.
                    (files, true)
                }
                Err(e) => {
                    let msg = format!("压缩包解压失败：{}", e);
                    session.set_error(msg.clone());
                    write_json_error(stream, 422, "Unprocessable Entity", &msg);
                    return;
                }
            }
        }
        _ => match finalize_direct_file(
            &part_path,
            &session.target_dir,
            &clean_name,
            &session.dest_lock,
        ) {
            Ok(saved_name) => {
                part_guard.keep();
                (vec![saved_name], false)
            }
            Err(e) => {
                let msg = format!("保存接收文件失败：{}", e);
                session.set_error(msg.clone());
                write_json_error(stream, 500, "Internal Server Error", &msg);
                return;
            }
        },
    };

    drop(part_guard);
    drop(transfer_guard);

    let item = LanDropUploadedItem {
        file_name: clean_name,
        saved_files: saved_files.clone(),
        size_bytes: content_length,
        extracted,
        completed_at: Utc::now().to_rfc3339(),
    };

    {
        let mut st = session.state.lock();
        st.uploaded_count = st.uploaded_count.saturating_add(1);
        st.recent_uploads.insert(0, item.clone());
        st.recent_uploads.truncate(MAX_RECENT_UPLOADS);
        st.last_error = None;
    }

    let body = serde_json::json!({
        "ok": true,
        "file_name": item.file_name,
        "saved_files": item.saved_files,
        "size_bytes": item.size_bytes,
        "extracted": item.extracted,
        "completed_at": item.completed_at,
    })
    .to_string();

    let _ = write_http_response(
        stream,
        200,
        "OK",
        "application/json; charset=utf-8",
        STRICT_API_CSP,
        body.as_bytes(),
        None,
    );
}

fn finalize_direct_file(
    part_path: &Path,
    target_dir: &Path,
    clean_name: &str,
    dest_lock: &Mutex<()>,
) -> CoreResult<String> {
    let _lock = dest_lock.lock();
    let dest = resolve_unique_dest_path(target_dir, clean_name)?;
    fs::rename(part_path, &dest)?;
    let saved_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| clean_name.to_string());
    Ok(saved_name)
}

enum StreamError {
    Shutdown,
    Timeout,
    Disconnected,
    DiskWrite(String),
}

fn stream_body_to_file(
    stream: &mut TcpStream,
    body_prefix: &[u8],
    content_length: u64,
    file: &mut File,
    shutdown: &AtomicBool,
    progress: &ActiveTransferGuard,
) -> Result<(), StreamError> {
    let started = Instant::now();
    let mut last_progress = Instant::now();
    let mut idle_since = Instant::now();
    let mut received: u64 = 0;

    if !body_prefix.is_empty() {
        let prefix_take = (body_prefix.len() as u64).min(content_length) as usize;
        file.write_all(&body_prefix[..prefix_take])
            .map_err(|e| StreamError::DiskWrite(format!("写入磁盘失败：{}", e)))?;
        received = prefix_take as u64;
        idle_since = Instant::now();
    }

    let mut buf = vec![0u8; STREAM_BUF_SIZE];
    while received < content_length {
        if shutdown.load(Ordering::Acquire) {
            return Err(StreamError::Shutdown);
        }
        let to_read = (content_length - received).min(buf.len() as u64) as usize;
        match stream.read(&mut buf[..to_read]) {
            Ok(0) => {
                return Err(StreamError::Disconnected);
            }
            Ok(n) => {
                idle_since = Instant::now();
                file.write_all(&buf[..n])
                    .map_err(|e| StreamError::DiskWrite(format!("写入磁盘失败：{}", e)))?;
                received = received.saturating_add(n as u64);

                if last_progress.elapsed() >= PROGRESS_UPDATE_INTERVAL {
                    let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
                    let speed_bps = (received as f64 / elapsed_secs) as u64;
                    progress.update(received, speed_bps);
                    last_progress = Instant::now();
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if shutdown.load(Ordering::Acquire) {
                    return Err(StreamError::Shutdown);
                }
                if idle_since.elapsed() >= BODY_READ_TIMEOUT {
                    return Err(StreamError::Timeout);
                }
                continue;
            }
            Err(_) => {
                return Err(StreamError::Disconnected);
            }
        }
    }

    file.flush()
        .map_err(|e| StreamError::DiskWrite(format!("刷新文件缓冲失败：{}", e)))?;

    let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
    let final_speed = (received as f64 / elapsed_secs) as u64;
    progress.update(received, final_speed);
    Ok(())
}

// ==================== Embedded Mobile-Friendly Upload HTML Page ====================

fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn json_for_script_tag(val: &serde_json::Value) -> String {
    val.to_string()
        .replace("</", "<\\/")
        .replace("<!--", "<\\!--")
}

fn render_upload_html(session: &SharedSession, nonce: &str) -> String {
    let title_esc = html_escape(&session.title);
    let accept_attr = session
        .allowed_extensions
        .iter()
        .map(|e| format!(".{}", e))
        .collect::<Vec<_>>()
        .join(",");
    let allowed_hint = if session.allowed_extensions.is_empty() {
        "任意受支持文件".to_string()
    } else {
        session
            .allowed_extensions
            .iter()
            .map(|e| format!(".{}", e))
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let archive_hint = session
        .archive_extensions
        .iter()
        .map(|e| format!(".{}", e))
        .collect::<Vec<_>>()
        .join(" / ");
    let can_auto_extract = session.extractor.is_some() && !session.archive_extensions.is_empty();

    let cfg_json = json_for_script_tag(&serde_json::json!({
        "allowedExtensions": session.allowed_extensions,
        "archiveExtensions": session.archive_extensions,
        "maxFileBytes": session.max_file_bytes,
        "canAutoExtract": can_auto_extract,
    }));

    let auto_extract_block = if can_auto_extract {
        format!(
            r#"<label class="toggle-row" for="auto-extract">
        <input id="auto-extract" type="checkbox" checked>
        <span>
          <strong>压缩包自动解压</strong>
          <small>上传 {archive} 后自动提取游戏镜像并清理临时压缩包</small>
        </span>
      </label>"#,
            archive = html_escape(&archive_hint)
        )
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>{title}</title>
<style nonce="{nonce}">
:root {{
  --bg: #f3f4f6;
  --surface: #ffffff;
  --surface-2: #f8fafc;
  --border: #e2e8f0;
  --text: #0f172a;
  --muted: #64748b;
  --accent: #059669;
  --accent-soft: rgba(5, 150, 105, 0.12);
  --danger: #dc2626;
  --warn: #d97706;
  --radius: 14px;
}}
@media (prefers-color-scheme: dark) {{
  :root {{
    --bg: #0f1115;
    --surface: #171a21;
    --surface-2: #1f242d;
    --border: #2a303c;
    --text: #f1f5f9;
    --muted: #94a3b8;
    --accent: #10b981;
    --accent-soft: rgba(16, 185, 129, 0.14);
    --danger: #f87171;
    --warn: #fbbf24;
  }}
}}
* {{ box-sizing: border-box; }}
body {{
  margin: 0;
  min-height: 100vh;
  background: var(--bg);
  color: var(--text);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
  line-height: 1.5;
  padding: 18px 14px 36px;
}}
.wrap {{
  max-width: 620px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
}}
.card {{
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 18px;
}}
.header-top {{
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}}
h1 {{
  margin: 0;
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.01em;
}}
.pill {{
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 600;
  background: var(--accent-soft);
  color: var(--accent);
}}
.dot {{
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
}}
.sub {{
  margin: 6px 0 0;
  font-size: 13px;
  color: var(--muted);
}}
.dropzone {{
  border: 1.5px dashed var(--border);
  border-radius: 12px;
  background: var(--surface-2);
  padding: 26px 16px;
  text-align: center;
  cursor: pointer;
  transition: border-color .15s ease, background .15s ease;
}}
.dropzone.dragover {{
  border-color: var(--accent);
  background: var(--accent-soft);
}}
.drop-title {{
  font-size: 15px;
  font-weight: 600;
  margin: 0 0 6px;
}}
.drop-hint {{
  font-size: 12px;
  color: var(--muted);
  margin: 0 0 14px;
}}
.btn-row {{
  display: flex;
  justify-content: center;
  gap: 8px;
  flex-wrap: wrap;
}}
.btn {{
  appearance: none;
  border: 1px solid var(--border);
  background: var(--surface);
  color: var(--text);
  border-radius: 10px;
  padding: 9px 16px;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
}}
.btn-primary {{
  background: var(--accent);
  border-color: var(--accent);
  color: #ffffff;
}}
.btn-ghost {{
  font-size: 12px;
  padding: 6px 12px;
  color: var(--muted);
}}
.btn-danger {{
  border-color: transparent;
  background: transparent;
  color: var(--danger);
  font-size: 12px;
  padding: 4px 8px;
}}
.hidden-input {{
  display: none;
}}
.toggle-row {{
  margin-top: 14px;
  padding-top: 14px;
  border-top: 1px solid var(--border);
  display: flex;
  align-items: flex-start;
  gap: 10px;
  cursor: pointer;
  font-size: 13px;
}}
.toggle-row input {{
  margin-top: 3px;
  width: 17px;
  height: 17px;
  accent-color: var(--accent);
  flex-shrink: 0;
}}
.toggle-row small {{
  display: block;
  color: var(--muted);
  font-size: 12px;
}}
.section-title {{
  margin: 0 0 10px;
  font-size: 13px;
  font-weight: 700;
  color: var(--muted);
  display: flex;
  justify-content: space-between;
  align-items: center;
}}
.queue-list {{
  display: flex;
  flex-direction: column;
  gap: 10px;
}}
.item {{
  border: 1px solid var(--border);
  background: var(--surface-2);
  border-radius: 10px;
  padding: 11px 12px;
}}
.item [hidden] {{
  display: none;
}}
.item-head {{
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
}}
.item-name {{
  font-size: 13px;
  font-weight: 600;
  word-break: break-all;
}}
.item-meta {{
  font-size: 12px;
  color: var(--muted);
  margin-top: 3px;
}}
.bar-wrap {{
  height: 6px;
  border-radius: 999px;
  background: var(--border);
  overflow: hidden;
  margin-top: 8px;
}}
.bar-fill {{
  height: 100%;
  width: 0%;
  background: var(--accent);
  transition: width .15s linear;
}}
.state-ok {{ color: var(--accent); font-weight: 600; }}
.state-err {{ color: var(--danger); font-weight: 600; }}
.state-wait {{ color: var(--muted); }}
.empty {{
  font-size: 13px;
  color: var(--muted);
  text-align: center;
  padding: 8px 0;
}}
.notice {{
  font-size: 12px;
  color: var(--muted);
  text-align: center;
  padding: 2px 6px;
}}
</style>
</head>
<body>
<main class="wrap">
  <section class="card">
    <div class="header-top">
      <h1>{title}</h1>
      <span class="pill" id="conn-pill"><span class="dot"></span><span id="conn-text">纯局域网直连</span></span>
    </div>
    <p class="sub">支持格式：{allowed_hint} · 单文件上限 <span id="max-size-text"></span></p>
  </section>

  <section class="card">
    <div class="dropzone" id="dropzone">
      <p class="drop-title">点击选择文件，或直接拖拽到此处</p>
      <p class="drop-hint">支持一次选择多个文件按队列顺序直传，大镜像全程流式写入不占内存</p>
      <div class="btn-row">
        <button type="button" class="btn btn-primary" id="pick-btn">选择游戏镜像 / 压缩包</button>
        <button type="button" class="btn btn-ghost" id="pick-any-btn">iOS 选不到文件？全文件选择</button>
      </div>
      <input class="hidden-input" id="file-input" type="file" multiple accept="{accept_attr}">
      <input class="hidden-input" id="file-input-any" type="file" multiple>
    </div>
    {auto_extract_block}
  </section>

  <section class="card">
    <div class="section-title">
      <span>传输队列</span>
      <span id="queue-summary">0 项</span>
    </div>
    <div class="queue-list" id="queue-list">
      <div class="empty">尚未选择文件</div>
    </div>
  </section>

  <section class="card" id="recent-card">
    <div class="section-title">
      <span>本机已接收</span>
      <span id="uploaded-count">0 项</span>
    </div>
    <div class="queue-list" id="recent-list">
      <div class="empty">暂无已完成的接收记录</div>
    </div>
  </section>

  <p class="notice">纯本地局域网直传：文件仅在当前 Wi-Fi 内直传至 Steam Deck，不经过任何外部服务器。请仅传输您合法持有并自行备份的个人文件。</p>
</main>

<script nonce="{nonce}" id="ld-cfg" type="application/json">{cfg_json}</script>
<script nonce="{nonce}">
(function () {{
  const cfg = JSON.parse(document.getElementById("ld-cfg").textContent);
  const token = new URLSearchParams(window.location.search).get("t") || "";
  const allowed = new Set(cfg.allowedExtensions || []);
  const maxBytes = Number(cfg.maxFileBytes || 0);

  const dropzone = document.getElementById("dropzone");
  const fileInput = document.getElementById("file-input");
  const fileInputAny = document.getElementById("file-input-any");
  const pickBtn = document.getElementById("pick-btn");
  const pickAnyBtn = document.getElementById("pick-any-btn");
  const autoExtractEl = document.getElementById("auto-extract");
  const queueListEl = document.getElementById("queue-list");
  const queueSummaryEl = document.getElementById("queue-summary");
  const recentListEl = document.getElementById("recent-list");
  const uploadedCountEl = document.getElementById("uploaded-count");
  const maxSizeTextEl = document.getElementById("max-size-text");
  const connTextEl = document.getElementById("conn-text");

  function fmtBytes(n) {{
    if (!Number.isFinite(n) || n <= 0) return "0 B";
    const units = ["B", "KB", "MB", "GB"];
    let i = 0;
    let v = n;
    while (v >= 1024 && i < units.length - 1) {{
      v /= 1024;
      i += 1;
    }}
    return (i === 0 ? v.toFixed(0) : v.toFixed(v >= 100 ? 1 : 2)) + " " + units[i];
  }}

  maxSizeTextEl.textContent = fmtBytes(maxBytes);

  let nextId = 1;
  const queue = [];
  let uploading = false;

  function fileExt(name) {{
    const idx = name.lastIndexOf(".");
    if (idx <= 0 || idx === name.length - 1) return "";
    return name.slice(idx + 1).toLowerCase();
  }}

  function enqueueFiles(fileList) {{
    if (!fileList || !fileList.length) return;
    for (const file of Array.from(fileList)) {{
      const ext = fileExt(file.name);
      let state = "pending";
      let note = "等待传输";
      if (file.size <= 0) {{
        state = "error";
        note = "空文件无法上传";
      }} else if (maxBytes > 0 && file.size > maxBytes) {{
        state = "error";
        note = "超过单文件大小上限 (" + fmtBytes(maxBytes) + ")";
      }} else if (allowed.size > 0 && !allowed.has(ext)) {{
        state = "error";
        note = "不支持的格式 (." + (ext || "无扩展名") + ")";
      }}
      const job = {{
        id: nextId++,
        file,
        state,
        percent: 0,
        speedBps: 0,
        note,
        xhr: null,
        dom: null,
      }};
      queue.push(job);
      appendJobDom(job);
    }}
    queueSummaryEl.textContent = queue.length + " 项";
    pumpQueue();
  }}

  function appendJobDom(job) {{
    const emptyEl = queueListEl.querySelector(".empty");
    if (emptyEl) emptyEl.remove();

    const row = document.createElement("div");
    row.className = "item";

    const head = document.createElement("div");
    head.className = "item-head";

    const nameEl = document.createElement("div");
    nameEl.className = "item-name";
    nameEl.textContent = job.file.name;
    head.appendChild(nameEl);

    const cancelBtn = document.createElement("button");
    cancelBtn.type = "button";
    cancelBtn.className = "btn btn-danger";
    cancelBtn.textContent = "取消";
    cancelBtn.addEventListener("click", function () {{
      if (job.xhr) {{
        job.xhr.abort();
      }} else if (job.state === "pending") {{
        job.state = "cancelled";
        job.note = "已取消";
        syncJobDom(job);
      }}
    }});
    head.appendChild(cancelBtn);
    row.appendChild(head);

    const metaEl = document.createElement("div");
    metaEl.className = "item-meta";
    row.appendChild(metaEl);

    const barWrapEl = document.createElement("div");
    barWrapEl.className = "bar-wrap";
    const barFillEl = document.createElement("div");
    barFillEl.className = "bar-fill";
    barWrapEl.appendChild(barFillEl);
    row.appendChild(barWrapEl);

    job.dom = {{ row, cancelBtn, metaEl, barWrapEl, barFillEl }};
    syncJobDom(job);
    queueListEl.appendChild(row);
  }}

  function syncJobDom(job) {{
    if (!job.dom) return;
    job.dom.cancelBtn.hidden = !(job.state === "uploading" || job.state === "pending");
    job.dom.metaEl.className = "item-meta " + (
      job.state === "done"
        ? "state-ok"
        : job.state === "error"
          ? "state-err"
          : "state-wait"
    );
    job.dom.metaEl.textContent = fmtBytes(job.file.size) + " · " + job.note;
    const showBar = job.state === "uploading" || job.state === "done";
    job.dom.barWrapEl.hidden = !showBar;
    if (showBar) {{
      job.dom.barFillEl.style.width = Math.min(100, Math.max(0, job.percent)) + "%";
    }}
  }}

  function updateJobProgress(job) {{
    if (!job.dom) return;
    job.dom.metaEl.textContent = fmtBytes(job.file.size) + " · " + job.note;
    job.dom.barFillEl.style.width = Math.min(100, Math.max(0, job.percent)) + "%";
  }}

  function pumpQueue() {{
    if (uploading) return;
    const next = queue.find((j) => j.state === "pending");
    if (!next) return;

    uploading = true;
    next.state = "uploading";
    next.note = "正在连接…";
    syncJobDom(next);

    const xhr = new XMLHttpRequest();
    next.xhr = xhr;
    const startedAt = Date.now();

    xhr.open("POST", "/api/upload", true);
    xhr.setRequestHeader("X-LanDrop-Token", token);
    xhr.setRequestHeader("X-File-Name", encodeURIComponent(next.file.name));
    xhr.setRequestHeader("X-Auto-Extract", autoExtractEl && autoExtractEl.checked ? "1" : "0");

    xhr.upload.onprogress = function (ev) {{
      if (!ev.lengthComputable || ev.total <= 0) return;
      next.percent = Math.round((ev.loaded / ev.total) * 100);
      const secs = Math.max(0.1, (Date.now() - startedAt) / 1000);
      next.speedBps = ev.loaded / secs;
      if (ev.loaded >= ev.total) {{
        next.note = "传输完成，正在写入/解压…";
      }} else {{
        next.note = next.percent + "% · " + fmtBytes(next.speedBps) + "/s";
      }}
      updateJobProgress(next);
    }};

    xhr.onload = function () {{
      next.xhr = null;
      uploading = false;
      let parsed = null;
      try {{ parsed = JSON.parse(xhr.responseText); }} catch (_) {{}}
      if (xhr.status >= 200 && xhr.status < 300 && parsed && parsed.ok) {{
        next.state = "done";
        next.percent = 100;
        const count = Array.isArray(parsed.saved_files) ? parsed.saved_files.length : 1;
        next.note = parsed.extracted
          ? "已完成并自动解压（" + count + " 个文件）"
          : "已完成 · 已保存至设备";
        refreshStatus();
      }} else {{
        next.state = "error";
        next.note = (parsed && parsed.error) || ("上传失败 (HTTP " + xhr.status + ")");
      }}
      syncJobDom(next);
      pumpQueue();
    }};

    xhr.onerror = function () {{
      next.xhr = null;
      uploading = false;
      next.state = "error";
      next.note = "网络连接中断，请确认 Steam Deck 直传服务仍在运行";
      syncJobDom(next);
      pumpQueue();
    }};

    xhr.onabort = function () {{
      next.xhr = null;
      uploading = false;
      next.state = "cancelled";
      next.note = "已取消传输";
      syncJobDom(next);
      pumpQueue();
    }};

    xhr.send(next.file);
  }}

  function refreshStatus() {{
    fetch("/api/status", {{
      headers: {{ "X-LanDrop-Token": token }},
      cache: "no-store",
    }})
      .then((res) => {{
        if (!res.ok) throw new Error("HTTP " + res.status);
        return res.json();
      }})
      .then((data) => {{
        connTextEl.textContent = "已连接 · 局域网直传";
        uploadedCountEl.textContent = (data.uploaded_count || 0) + " 项";
        recentListEl.textContent = "";
        const items = Array.isArray(data.recent_uploads) ? data.recent_uploads : [];
        if (!items.length) {{
          const empty = document.createElement("div");
          empty.className = "empty";
          empty.textContent = "暂无已完成的接收记录";
          recentListEl.appendChild(empty);
          return;
        }}
        for (const it of items) {{
          const row = document.createElement("div");
          row.className = "item";
          const name = document.createElement("div");
          name.className = "item-name";
          name.textContent = it.file_name || "";
          row.appendChild(name);

          const meta = document.createElement("div");
          meta.className = "item-meta state-ok";
          const saved = Array.isArray(it.saved_files) && it.saved_files.length
            ? " → " + it.saved_files.join(", ")
            : "";
          meta.textContent = fmtBytes(it.size_bytes || 0) + (it.extracted ? " · 已解压" : " · 已保存") + saved;
          row.appendChild(meta);
          recentListEl.appendChild(row);
        }}
      }})
      .catch(() => {{
        connTextEl.textContent = "服务已断开，请重新扫码";
      }});
  }}

  pickBtn.addEventListener("click", function (ev) {{
    ev.stopPropagation();
    fileInput.value = "";
    fileInput.click();
  }});
  pickAnyBtn.addEventListener("click", function (ev) {{
    ev.stopPropagation();
    fileInputAny.value = "";
    fileInputAny.click();
  }});
  dropzone.addEventListener("click", function () {{
    fileInput.value = "";
    fileInput.click();
  }});
  fileInput.addEventListener("change", function () {{
    enqueueFiles(fileInput.files);
  }});
  fileInputAny.addEventListener("change", function () {{
    enqueueFiles(fileInputAny.files);
  }});
  dropzone.addEventListener("dragover", function (ev) {{
    ev.preventDefault();
    dropzone.classList.add("dragover");
  }});
  dropzone.addEventListener("dragleave", function () {{
    dropzone.classList.remove("dragover");
  }});
  dropzone.addEventListener("drop", function (ev) {{
    ev.preventDefault();
    dropzone.classList.remove("dragover");
    if (ev.dataTransfer && ev.dataTransfer.files) {{
      enqueueFiles(ev.dataTransfer.files);
    }}
  }});

  refreshStatus();
}})();
</script>
</body>
</html>"#,
        title = title_esc,
        nonce = nonce,
        allowed_hint = html_escape(&allowed_hint),
        accept_attr = html_escape(&accept_attr),
        auto_extract_block = auto_extract_block,
        cfg_json = cfg_json,
    )
}

// ==================== Comprehensive Unit & Loopback HTTP Tests ====================

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lindeck-landrop-test-{}-{}",
            prefix,
            Uuid::new_v4().as_simple()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn test_candidates() -> Vec<LanIpCandidate> {
        vec![
            LanIpCandidate {
                iface: "wlan0".into(),
                ip: "127.0.0.1".into(),
                kind: "wifi".into(),
                label: "Wi-Fi (wlan0) · 127.0.0.1".into(),
            },
            LanIpCandidate {
                iface: "eth0".into(),
                ip: "192.168.50.88".into(),
                kind: "ethernet".into(),
                label: "有线网 (eth0) · 192.168.50.88".into(),
            },
        ]
    }

    fn send_raw_http(port: u16, request_bytes: &[u8]) -> (u16, String, String) {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
            .expect("connect to loopback lan_drop server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .expect("set write timeout");
        stream.write_all(request_bytes).expect("write request");
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);

        let mut resp = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => resp.extend_from_slice(&buf[..n]),
                Err(e)
                    if !resp.is_empty()
                        && matches!(
                            e.kind(),
                            ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                        ) =>
                {
                    break;
                }
                Err(e) => panic!("read http response failed: {}", e),
            }
        }

        let resp_str = String::from_utf8_lossy(&resp).into_owned();
        let (head, body) = resp_str
            .split_once("\r\n\r\n")
            .unwrap_or((resp_str.as_str(), ""));
        let status_code = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .expect("parse HTTP status code");
        (status_code, head.to_string(), body.to_string())
    }

    #[test]
    fn qr_svg_path_has_quiet_zone_and_valid_commands() {
        let url = "http://192.168.50.108:48291/?t=0123456789abcdef0123456789abcdef";
        let (size, path) = generate_qr_svg_path(url).expect("generate QR");
        assert!(size >= 29, "QR size with 4-module quiet zone should be >= 29");
        assert!(path.starts_with('M'));
        assert!(path.contains("h1v1h-1z"));

        let mut module_count = 0usize;
        for seg in path.split("h1v1h-1z") {
            if seg.is_empty() {
                continue;
            }
            let coords = seg
                .strip_prefix('M')
                .expect("every segment starts with M");
            let (xs, ys) = coords.split_once(',').expect("x,y pair");
            let x: usize = xs.parse().expect("valid x");
            let y: usize = ys.parse().expect("valid y");
            assert!(
                x >= 4 && x < size - 4 && y >= 4 && y < size - 4,
                "dark module ({}, {}) violated 4-module quiet zone for size {}",
                x,
                y,
                size
            );
            module_count += 1;
        }
        assert!(module_count > 100);

        // Deterministic output
        let (size2, path2) = generate_qr_svg_path(url).expect("repeat QR");
        assert_eq!(size, size2);
        assert_eq!(path, path2);

        assert!(generate_qr_svg_path("   ").is_err());
    }

    #[test]
    fn parse_ip_addr_filters_tunnels_fakeip_cgnat_and_ranks_wifi_first() {
        let sample = "\
1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever preferred_lft forever
2: enp3s0    inet 192.168.1.42/24 brd 192.168.1.255 scope global dynamic enp3s0\\       valid_lft 86000sec preferred_lft 86000sec
3: Meta    inet 198.18.0.1/16 scope global Meta\\       valid_lft forever preferred_lft forever
4: mihomo0    inet 198.19.12.1/16 scope global mihomo0\\       valid_lft forever preferred_lft forever
5: tailscale0    inet 100.88.12.34/32 scope global tailscale0\\       valid_lft forever preferred_lft forever
6: tun0    inet 10.0.0.2/24 scope global tun0\\       valid_lft forever preferred_lft forever
7: tap0    inet 192.168.99.2/24 scope global tap0\\       valid_lft forever preferred_lft forever
8: wg0    inet 10.66.66.2/32 scope global wg0\\       valid_lft forever preferred_lft forever
9: clash0    inet 198.18.0.2/16 scope global clash0\\       valid_lft forever preferred_lft forever
10: singbox0    inet 172.19.0.1/30 scope global singbox0\\       valid_lft forever preferred_lft forever
11: zt7n2k1    inet 10.147.20.5/24 scope global zt7n2k1\\       valid_lft forever preferred_lft forever
12: nebula1    inet 10.42.10.2/24 scope global nebula1\\       valid_lft forever preferred_lft forever
13: docker0    inet 172.17.0.1/16 brd 172.17.255.255 scope global docker0\\       valid_lft forever preferred_lft forever
14: veth9a8b7c@if2    inet 172.18.0.2/16 scope global veth9a8b7c\\       valid_lft forever preferred_lft forever
15: virbr0    inet 192.168.122.1/24 scope global virbr0\\       valid_lft forever preferred_lft forever
16: br-a1b2c3d4    inet 172.20.0.1/16 scope global br-a1b2c3d4\\       valid_lft forever preferred_lft forever
17: cni-podman0    inet 10.88.0.1/16 scope global cni-podman0\\       valid_lft forever preferred_lft forever
18: podman0    inet 10.89.0.1/16 scope global podman0\\       valid_lft forever preferred_lft forever
19: eth1    inet 169.254.10.20/16 scope global eth1\\       valid_lft forever preferred_lft forever
20: usb0    inet 10.42.0.99/24 scope global usb0\\       valid_lft forever preferred_lft forever
21: wlan0    inet 192.168.50.108/24 brd 192.168.50.255 scope global dynamic wlan0\\       valid_lft 86000sec preferred_lft 86000sec
22: wlan0    inet 192.168.50.108/24 scope global wlan0\\       valid_lft 86000sec preferred_lft 86000sec
";

        let list = parse_ip_addr_output(sample);
        assert_eq!(list.len(), 3, "expected exactly 3 real LAN candidates: {:?}", list);
        assert_eq!(list[0].iface, "wlan0");
        assert_eq!(list[0].ip, "192.168.50.108");
        assert_eq!(list[0].kind, "wifi");
        assert_eq!(list[1].iface, "enp3s0");
        assert_eq!(list[1].ip, "192.168.1.42");
        assert_eq!(list[1].kind, "ethernet");
        assert_eq!(list[2].iface, "usb0");
        assert_eq!(list[2].ip, "10.42.0.99");
        assert_eq!(list[2].kind, "other");
    }

    #[test]
    fn sanitize_filename_accepts_valid_utf8_and_rejects_traversal_and_bad_exts() {
        let allowed: Vec<String> = ["iso", "cso", "chd", "pbp", "zip", "7z", "rar"]
            .iter()
            .map(|s| s.to_string())
            .collect();

        let (name, ext) =
            sanitize_upload_filename("%E6%80%AA%E7%89%A9%E7%8C%8E%E4%BA%BAP3.ISO", &allowed)
                .expect("valid UTF-8 ISO");
        assert_eq!(name, "怪物猎人P3.ISO");
        assert_eq!(ext, "iso");

        let (plus_name, plus_ext) =
            sanitize_upload_filename("Silent%20Hill%2BOrigins.cso", &allowed)
                .expect("valid filename with space and plus");
        assert_eq!(plus_name, "Silent Hill+Origins.cso");
        assert_eq!(plus_ext, "cso");

        for bad in [
            "",
            "../escape.iso",
            "%2e%2e%2fescape.iso",
            "sub/game.iso",
            "sub\\game.iso",
            "a%2fb.iso",
            "a%5cb.iso",
            ".hidden.iso",
            "bad%00name.iso",
            "bad%0aname.iso",
            "bad%0dname.iso",
            "C:evil.iso",
            "noextension",
            "malware.sh",
            "readme.txt",
            "broken%ZZ.iso",
        ] {
            assert!(
                sanitize_upload_filename(bad, &allowed).is_err(),
                "expected filename {:?} to be rejected",
                bad
            );
        }
    }

    #[test]
    fn manager_default_is_off_and_drop_stops_cleanly() {
        let mgr = LanDropManager::new();
        let initial = mgr.status();
        assert!(!initial.running);
        assert_eq!(initial.port, 0);
        assert!(initial.url.is_none());

        let dir = make_temp_dir("drop");
        let port = {
            let scoped_mgr = LanDropManager::new();
            let cfg = LanDropStartConfig {
                target_dir: dir.clone(),
                allowed_extensions: vec!["iso".into()],
                max_file_bytes: 1024 * 1024,
                title: "Drop Test".into(),
                ..Default::default()
            };
            let st = scoped_mgr
                .start_with_candidates(cfg, test_candidates())
                .expect("start server");
            assert!(st.running);
            assert!(st.port > 0);
            st.port
        };

        // After Drop, port should no longer accept connections.
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        assert!(
            TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err(),
            "listener should be closed after manager Drop"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_server_enforces_auth_limits_streaming_upload_extract_and_clean_stop() {
        let dir = make_temp_dir("http-e2e");
        let extractor_called = Arc::new(AtomicBool::new(false));
        let extractor_flag = Arc::clone(&extractor_called);

        let extractor: LanDropArchiveExtractor = Arc::new(move |archive_path, target_dir| {
            // Confirm archive path carries real `.zip` suffix so archive inspection works.
            let fname = archive_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            assert!(
                fname.ends_with(".zip") && fname.starts_with(".lan-drop-"),
                "unexpected staged archive name: {}",
                fname
            );
            extractor_flag.store(true, Ordering::SeqCst);
            let out_iso = target_dir.join("ExtractedGame.iso");
            fs::write(&out_iso, b"EXTRACTED-ISO-BYTES")?;
            Ok(vec!["ExtractedGame.iso".to_string()])
        });

        let mgr = LanDropManager::new();
        let cfg = LanDropStartConfig {
            target_dir: dir.clone(),
            preferred_ip: Some("127.0.0.1".into()),
            allowed_extensions: vec!["iso".into(), "cso".into(), "zip".into()],
            archive_extensions: vec!["zip".into()],
            max_file_bytes: 1024 * 1024, // 1 MiB cap for testing 413 cleanly
            title: "LinDeck · PSP 测试直传".into(),
            extractor: Some(extractor),
        };

        let status = mgr
            .start_with_candidates(cfg, test_candidates())
            .expect("start loopback lan_drop server");
        assert!(status.running);
        assert!(status.port > 0);
        assert_eq!(status.selected_ip.as_deref(), Some("127.0.0.1"));
        assert!(status.qr_size >= 29);
        assert!(!status.qr_svg_path.is_empty());

        let url = status.url.clone().expect("url present");
        let token = url
            .split("?t=")
            .nth(1)
            .expect("token in url")
            .to_string();
        let port = status.port;

        // 1. Wrong/missing token -> 403 + security headers
        let (code, head, _) = send_raw_http(port, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert_eq!(code, 403);
        assert!(head.contains("X-Content-Type-Options: nosniff"));
        assert!(head.contains("Cache-Control: no-store"));
        assert!(head.contains("Content-Security-Policy:"));

        let (code, _, _) = send_raw_http(
            port,
            b"GET /?t=deadbeefdeadbeefdeadbeefdeadbeef HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert_eq!(code, 403);

        // 2. Valid token page -> 200 HTML with nonce CSP and title
        let req_page = format!("GET /?t={} HTTP/1.1\r\nHost: localhost\r\n\r\n", token);
        let (code, head, body) = send_raw_http(port, req_page.as_bytes());
        assert_eq!(code, 200);
        assert!(head.contains("text/html; charset=utf-8"));
        assert!(head.contains("nonce-"));
        assert!(body.contains("LinDeck · PSP 测试直传"));

        // 3. Status endpoint requires token
        let (code, _, _) =
            send_raw_http(port, b"GET /api/status HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert_eq!(code, 403);

        let req_status = format!(
            "GET /api/status HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\r\n",
            token
        );
        let (code, _, body) = send_raw_http(port, req_status.as_bytes());
        assert_eq!(code, 200);
        assert!(body.contains("\"ok\":true"));

        // 4. POST /api/upload wrong token -> 403
        let req_bad_tok = "POST /api/upload HTTP/1.1\r\nHost: localhost\r\n\
            X-LanDrop-Token: wrong\r\nX-File-Name: a.iso\r\nContent-Length: 4\r\n\r\nTEST";
        let (code, _, _) = send_raw_http(port, req_bad_tok.as_bytes());
        assert_eq!(code, 403);

        // 5. Missing Content-Length -> 411
        let req_no_cl = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\nX-File-Name: a.iso\r\n\r\n",
            token
        );
        let (code, _, _) = send_raw_http(port, req_no_cl.as_bytes());
        assert_eq!(code, 411);

        // 6. Chunked Transfer-Encoding -> 411
        let req_chunked = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: a.iso\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            token
        );
        let (code, _, _) = send_raw_http(port, req_chunked.as_bytes());
        assert_eq!(code, 411);

        // 7. Zero or non-digit signed Content-Length -> 400
        let req_zero = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: a.iso\r\nContent-Length: 0\r\n\r\n",
            token
        );
        let (code, _, _) = send_raw_http(port, req_zero.as_bytes());
        assert_eq!(code, 400);

        let req_plus_cl = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: a.iso\r\nContent-Length: +4\r\n\r\nDATA",
            token
        );
        let (code, _, _) = send_raw_http(port, req_plus_cl.as_bytes());
        assert_eq!(code, 400);

        // 8. Oversize Content-Length (> 1 MiB) -> 413
        let req_big = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: huge.iso\r\nContent-Length: {}\r\n\r\n",
            token,
            2 * 1024 * 1024
        );
        let (code, _, _) = send_raw_http(port, req_big.as_bytes());
        assert_eq!(code, 413);

        // 9. Disallowed extension -> 400
        let req_bad_ext = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: script.sh\r\nContent-Length: 6\r\n\r\n#!/bin",
            token
        );
        let (code, _, _) = send_raw_http(port, req_bad_ext.as_bytes());
        assert_eq!(code, 400);

        // 10. Traversal filename -> 400
        let req_trav = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: %2e%2e%2fevil.iso\r\nContent-Length: 4\r\n\r\nDATA",
            token
        );
        let (code, _, _) = send_raw_http(port, req_trav.as_bytes());
        assert_eq!(code, 400);

        // 11. Valid streaming multi-chunk upload (> 2 * 256 KiB buffer) + byte-exact check
        let payload_len = 600 * 1024;
        let payload: Vec<u8> = (0..payload_len).map(|i| ((i * 31 + 7) % 251) as u8).collect();
        let mut req_ok = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: %E6%B5%8B%E8%AF%95%E6%B8%B8%E6%88%8F.iso\r\n\
             X-Auto-Extract: 0\r\nContent-Length: {}\r\n\r\n",
            token,
            payload.len()
        )
        .into_bytes();
        req_ok.extend_from_slice(&payload);
        let (code, _, body) = send_raw_http(port, &req_ok);
        assert_eq!(code, 200, "upload body: {}", body);
        assert!(body.contains("\"ok\":true"));

        let saved_path = dir.join("测试游戏.iso");
        assert!(saved_path.is_file());
        let written = fs::read(&saved_path).expect("read uploaded ISO");
        assert_eq!(written, payload, "uploaded ISO must match byte-for-byte");

        // 12. Second upload with identical filename produces non-clobbering `测试游戏 (1).iso`
        let mut req_dup = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: %E6%B5%8B%E8%AF%95%E6%B8%B8%E6%88%8F.iso\r\n\
             Content-Length: 8\r\n\r\n",
            token
        )
        .into_bytes();
        req_dup.extend_from_slice(b"SECOND01");
        let (code, _, body) = send_raw_http(port, &req_dup);
        assert_eq!(code, 200, "dup upload body: {}", body);
        assert_eq!(
            fs::read(dir.join("测试游戏 (1).iso")).expect("read dup file"),
            b"SECOND01"
        );
        assert_eq!(
            fs::read(&saved_path).expect("original file untouched").len(),
            payload_len
        );

        // 13. Archive upload with X-Auto-Extract: 1 triggers extractor and cleans up temp archive
        let mut req_zip = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: bundle.zip\r\nX-Auto-Extract: 1\r\nContent-Length: 10\r\n\r\n",
            token
        )
        .into_bytes();
        req_zip.extend_from_slice(b"PK\x03\x04MOCK00");
        let (code, _, body) = send_raw_http(port, &req_zip);
        assert_eq!(code, 200, "zip upload body: {}", body);
        assert!(extractor_called.load(Ordering::SeqCst));
        assert!(body.contains("\"extracted\":true"));
        assert_eq!(
            fs::read(dir.join("ExtractedGame.iso")).expect("read extracted file"),
            b"EXTRACTED-ISO-BYTES"
        );

        // Verify zero leftover `.part` or `.lan-drop-*` temp files
        for entry in fs::read_dir(&dir).expect("read target dir") {
            let name = entry.expect("dir entry").file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with(".lan-drop-"),
                "found leaked temp file: {}",
                name
            );
        }

        // Verify status reflects 3 uploads
        let st = mgr.status();
        assert_eq!(st.uploaded_count, 3);
        assert_eq!(st.recent_uploads.len(), 3);
        assert!(st.active_transfer.is_none());

        // 14. switch_ip changes URL & QR without restarting listener
        let switched = mgr.switch_ip("192.168.50.88").expect("switch ip");
        assert_eq!(switched.port, port);
        assert_eq!(switched.selected_ip.as_deref(), Some("192.168.50.88"));
        assert!(switched
            .url
            .as_deref()
            .unwrap_or("")
            .starts_with(&format!("http://192.168.50.88:{}/?t=", port)));
        assert_ne!(switched.qr_svg_path, status.qr_svg_path);

        // 15. Clean stop shuts down listener
        let stopped = mgr.stop();
        assert!(!stopped.running);
        assert_eq!(stopped.port, 0);
        assert!(!mgr.status().running);

        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        assert!(
            TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err(),
            "listener should be closed after stop()"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_server_rejects_oversized_headers_and_cleans_part_on_disconnect_and_limits_concurrency() {
        let dir = make_temp_dir("hardening");
        let mgr = LanDropManager::new();
        let cfg = LanDropStartConfig {
            target_dir: dir.clone(),
            allowed_extensions: vec!["iso".into()],
            max_file_bytes: 2 * 1024 * 1024,
            title: "Hardening Test".into(),
            ..Default::default()
        };
        let status = mgr
            .start_with_candidates(cfg, test_candidates())
            .expect("start server");
        let port = status.port;
        let token = status
            .url
            .as_deref()
            .and_then(|u| u.split("?t=").nth(1))
            .expect("token")
            .to_string();

        let active_conns_now = || -> usize {
            mgr.active
                .lock()
                .as_ref()
                .map(|a| a.session.active_conns.load(Ordering::Acquire))
                .unwrap_or(0)
        };

        // 1. Oversized headers (> 16 KiB) -> 431
        let giant_header = "X-Pad: ".to_string() + &"A".repeat(MAX_HEADER_BYTES + 128);
        let req_431 = format!(
            "GET /?t={} HTTP/1.1\r\nHost: localhost\r\n{}\r\n\r\n",
            token, giant_header
        );
        let (code, _, _) = send_raw_http(port, req_431.as_bytes());
        assert_eq!(code, 431);

        // 2. Client disconnects mid-upload -> `.part` file must be cleaned up automatically
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let mut partial = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
            .expect("connect partial upload");
        let req = format!(
            "POST /api/upload HTTP/1.1\r\nHost: localhost\r\nX-LanDrop-Token: {}\r\n\
             X-File-Name: truncated.iso\r\nContent-Length: 500000\r\n\r\nPARTIAL_BYTES",
            token
        );
        partial.write_all(req.as_bytes()).expect("write partial");
        let _ = partial.flush();

        // Wait until the server has created `.part` and registered `active_transfer` BEFORE disconnecting.
        let mut upload_live = false;
        for _ in 0..80 {
            if mgr.status().active_transfer.is_some() {
                upload_live = true;
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(upload_live, "expected server to enter active streaming transfer");

        // Now drop socket abruptly without sending remaining bytes.
        drop(partial);

        // Wait until worker observes EOF, deletes `.part`, clears `active_transfer`, and releases all slots.
        let mut cleaned = false;
        for _ in 0..120 {
            let has_part = fs::read_dir(&dir)
                .expect("read dir")
                .filter_map(Result::ok)
                .any(|e| e.file_name().to_string_lossy().starts_with(".lan-drop-"));
            if !has_part && mgr.status().active_transfer.is_none() && active_conns_now() == 0 {
                cleaned = true;
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(
            cleaned,
            "incomplete .part file must be removed and all connection slots released after disconnect"
        );
        assert!(!dir.join("truncated.iso").exists());

        // 3. Concurrency cap: hold 4 open sockets -> 5th receives 503 Service Unavailable
        assert_eq!(active_conns_now(), 0, "all prior slots must be free before Step 3");
        let mut holders = Vec::new();
        for _ in 0..MAX_CONCURRENT_CONNECTIONS {
            let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
                .expect("connect holder");
            // Send partial request line so server holds the worker slot open while reading headers.
            s.write_all(b"GET / HTTP/1.1\r\n").expect("write partial line");
            let _ = s.flush();
            holders.push(s);
        }
        // Wait deterministically until accept loop assigns all 4 connection slots to `holders`.
        let mut all_slots_taken = false;
        for _ in 0..80 {
            if active_conns_now() >= MAX_CONCURRENT_CONNECTIONS {
                all_slots_taken = true;
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(all_slots_taken, "expected all 4 connection slots to be active");

        let (code_503, _, _) =
            send_raw_http(port, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert_eq!(code_503, 503);

        drop(holders);
        let _ = mgr.stop();
        let _ = fs::remove_dir_all(&dir);
    }
}
