use crate::core::error::{CoreError, CoreResult};
#[cfg(any(target_os = "linux", test))]
use crate::core::host_cmd::host_command;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::run_command_with_timeout;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

/// Strictly isolated CN Direct HTTPS-443 endpoints (invoked with `--noproxy '*'`).
/// ZERO overseas endpoints allowed here.
pub const CN_IP_ENDPOINTS: &[(&str, &str)] = &[
    ("ipip.net", "https://myip.ipip.net/json"),
    (
        "baidubce",
        "https://qifu-api.baidubce.com/ip/local/geo/v1/district",
    ),
    ("useragentinfo", "https://ip.useragentinfo.com/json"),
    ("ipw.cn", "https://4.ipw.cn"),
];

/// Strictly isolated Global / Proxy HTTPS-443 endpoints (uses system proxy / TUN).
/// ZERO mainland CN fallback endpoints allowed here.
pub const GLOBAL_IP_ENDPOINTS: &[(&str, &str)] = &[
    ("ip.sb", "https://api.ip.sb/geoip"),
    ("ipapi.co", "https://ipapi.co/json/"),
    ("ifconfig.co", "https://ifconfig.co/json"),
    ("ipify", "https://api.ipify.org?format=json"),
];

pub const SPEEDTEST_NODES: &[(&str, &str, &str)] = &[
    (
        "cloudflare",
        "Cloudflare Global (10 MB × 4)",
        "https://speed.cloudflare.com/__down?bytes=10485760",
    ),
    (
        "cloudflare_lite",
        "Cloudflare Lite (4 MB × 4)",
        "https://speed.cloudflare.com/__down?bytes=4194304",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpChannel {
    CnDirect,
    GlobalProxy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelIpResult {
    pub channel: String, // "cn_direct" | "global_proxy"
    pub ok: bool,
    pub ip: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub isp: String,
    pub provider: String,
    pub latency_ms: u64,
    pub error: Option<String>,
}

impl Default for ChannelIpResult {
    fn default() -> Self {
        Self {
            channel: "cn_direct".into(),
            ok: false,
            ip: String::new(),
            country: String::new(),
            region: String::new(),
            city: String::new(),
            isp: String::new(),
            provider: String::new(),
            latency_ms: 0,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProxyOverlayStatus {
    pub split_active: bool,
    pub tunnel_interfaces: Vec<String>,
    pub proxy_processes: Vec<String>,
    pub env_proxies: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DualIpReport {
    pub cn_direct: ChannelIpResult,
    pub global_proxy: ChannelIpResult,
    pub overlay: ProxyOverlayStatus,
    pub is_split_routed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PingSample {
    pub seq: u32,
    pub target: String,
    pub ok: bool,
    pub responder_ip: Option<String>,
    pub rtt_ms: Option<f64>,
    pub ttl: Option<u8>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TraceHop {
    pub ttl: u8,
    pub ip: Option<String>,
    pub rtt_ms: Option<f64>,
    pub reached: bool,
    pub timeout: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SpeedtestResult {
    pub node_id: String,
    pub node_label: String,
    pub streams: usize,
    pub total_bytes: u64,
    pub elapsed_ms: u64,
    pub mbps: f64,
    pub mb_per_sec: f64,
    pub stream_mbps: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub kind: String,
    pub state: String,
    pub connection: String,
    pub ipv4: String,
    pub gateway: String,
    pub dns: Vec<String>,
    pub is_tunnel: bool,
}

impl Default for NetworkInterfaceInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: "ethernet".into(),
            state: "unknown".into(),
            connection: String::new(),
            ipv4: String::new(),
            gateway: String::new(),
            dns: Vec::new(),
            is_tunnel: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ListeningPort {
    pub proto: String,
    pub local_addr: String,
    pub port: u16,
    pub process: String,
    pub pid: Option<u32>,
    pub is_loopback: bool,
}

impl Default for ListeningPort {
    fn default() -> Self {
        Self {
            proto: "tcp".into(),
            local_addr: String::new(),
            port: 0,
            process: String::new(),
            pid: None,
            is_loopback: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NetworkSnapshot {
    pub interfaces: Vec<NetworkInterfaceInfo>,
    pub dns_servers: Vec<String>,
    pub listening_ports: Vec<ListeningPort>,
    pub overlay: ProxyOverlayStatus,
}

/// Enforce strict per-channel HTTPS-443 endpoint allowlist (ZERO cross-region fallback).
pub fn validate_channel_endpoint(url: &str, channel: IpChannel) -> CoreResult<()> {
    if !url.starts_with("https://") {
        return Err(CoreError::SecurityViolation(
            "Only HTTPS-443 endpoints are allowed".into(),
        ));
    }
    let list = match channel {
        IpChannel::CnDirect => CN_IP_ENDPOINTS,
        IpChannel::GlobalProxy => GLOBAL_IP_ENDPOINTS,
    };
    if list.iter().any(|(_, allowed)| *allowed == url) {
        Ok(())
    } else {
        Err(CoreError::SecurityViolation(format!(
            "URL '{}' is not permitted for channel {:?}",
            url, channel
        )))
    }
}

/// Strictly validate ping / traceroute host input to block flag injection & shell characters.
pub fn validate_host_input(raw: &str) -> CoreResult<String> {
    let host = raw.trim();
    if host.is_empty() || host.len() > 253 {
        return Err(CoreError::InvalidInput("Host must be 1..=253 characters".into()));
    }
    if host.starts_with('-') || host.starts_with('.') || host.ends_with('.') {
        return Err(CoreError::SecurityViolation(
            "Invalid leading/trailing host characters".into(),
        ));
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(CoreError::SecurityViolation(
            "Host contains forbidden characters".into(),
        ));
    }
    Ok(host.to_string())
}

/// Parse CN Direct IP payloads (`ipip.net`, `baidubce`, `useragentinfo`, and plain-text `ipw.cn`).
pub fn parse_cn_ip_response(provider: &str, body: &str, latency_ms: u64) -> Option<ChannelIpResult> {
    if provider == "ipw.cn" {
        let parsed_ip: std::net::Ipv4Addr = body.trim().parse().ok()?;
        return Some(ChannelIpResult {
            channel: "cn_direct".into(),
            ok: true,
            ip: parsed_ip.to_string(),
            provider: provider.into(),
            latency_ms,
            ..Default::default()
        });
    }

    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    let mut res = ChannelIpResult {
        channel: "cn_direct".into(),
        ok: true,
        provider: provider.into(),
        latency_ms,
        ..Default::default()
    };

    match provider {
        "ipip.net" => {
            let data = val.get("data")?;
            res.ip = data.get("ip")?.as_str()?.trim().to_string();
            if let Some(loc) = data.get("location").and_then(|v| v.as_array()) {
                res.country = loc.first().and_then(|v| v.as_str()).unwrap_or("").into();
                res.region = loc.get(1).and_then(|v| v.as_str()).unwrap_or("").into();
                res.city = loc.get(2).and_then(|v| v.as_str()).unwrap_or("").into();
                res.isp = loc.get(4).and_then(|v| v.as_str()).unwrap_or("").into();
            }
        }
        "useragentinfo" => {
            res.ip = val.get("ip")?.as_str()?.trim().to_string();
            res.country = val.get("country").and_then(|v| v.as_str()).unwrap_or("").into();
            res.region = val.get("province").and_then(|v| v.as_str()).unwrap_or("").into();
            res.city = val.get("city").and_then(|v| v.as_str()).unwrap_or("").into();
            res.isp = val.get("isp").and_then(|v| v.as_str()).unwrap_or("").into();
        }
        "baidubce" => {
            res.ip = val.get("ip")?.as_str()?.trim().to_string();
            if let Some(data) = val.get("data") {
                res.country = data.get("country").and_then(|v| v.as_str()).unwrap_or("").into();
                res.region = data.get("prov").and_then(|v| v.as_str()).unwrap_or("").into();
                res.city = data.get("city").and_then(|v| v.as_str()).unwrap_or("").into();
                res.isp = data.get("isp").and_then(|v| v.as_str()).unwrap_or("").into();
            }
        }
        _ => return None,
    }

    if res.ip.is_empty() || res.ip.parse::<std::net::IpAddr>().is_err() {
        return None;
    }
    Some(res)
}

/// Parse Global / Proxy IP JSON payloads (`ip.sb`, `ipapi.co`, `ifconfig.co`, `ipify`).
pub fn parse_global_ip_response(
    provider: &str,
    body: &str,
    latency_ms: u64,
) -> Option<ChannelIpResult> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    let mut res = ChannelIpResult {
        channel: "global_proxy".into(),
        ok: true,
        provider: provider.into(),
        latency_ms,
        ..Default::default()
    };

    match provider {
        "ip.sb" => {
            res.ip = val.get("ip")?.as_str()?.trim().to_string();
            res.country = val.get("country").and_then(|v| v.as_str()).unwrap_or("").into();
            res.region = val.get("region").and_then(|v| v.as_str()).unwrap_or("").into();
            res.city = val.get("city").and_then(|v| v.as_str()).unwrap_or("").into();
            res.isp = val
                .get("isp")
                .or_else(|| val.get("organization"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .into();
        }
        "ipapi.co" => {
            res.ip = val.get("ip")?.as_str()?.trim().to_string();
            res.country = val
                .get("country_name")
                .or_else(|| val.get("country"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .into();
            res.region = val.get("region").and_then(|v| v.as_str()).unwrap_or("").into();
            res.city = val.get("city").and_then(|v| v.as_str()).unwrap_or("").into();
            res.isp = val.get("org").and_then(|v| v.as_str()).unwrap_or("").into();
        }
        "ifconfig.co" => {
            res.ip = val.get("ip")?.as_str()?.trim().to_string();
            res.country = val.get("country").and_then(|v| v.as_str()).unwrap_or("").into();
            res.region = val.get("region_name").and_then(|v| v.as_str()).unwrap_or("").into();
            res.city = val.get("city").and_then(|v| v.as_str()).unwrap_or("").into();
            res.isp = val.get("asn_org").and_then(|v| v.as_str()).unwrap_or("").into();
        }
        "ipify" => {
            res.ip = val.get("ip")?.as_str()?.trim().to_string();
        }
        _ => return None,
    }

    if res.ip.is_empty() || res.ip.parse::<std::net::IpAddr>().is_err() {
        return None;
    }
    Some(res)
}

pub fn redact_proxy_url(raw: &str) -> String {
    if let Some((scheme, rest)) = raw.split_once("://") {
        if let Some((_, host_part)) = rest.rsplit_once('@') {
            return format!("{}://***@{}", scheme, host_part);
        }
    }
    raw.to_string()
}

pub fn is_tunnel_iface_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with("tun")
        || lower.starts_with("utun")
        || lower.starts_with("wg")
        || lower.starts_with("tailscale")
        || lower.starts_with("mihomo")
        || lower.starts_with("sing")
        || lower.starts_with("clash")
        || lower == "meta"
}

/// Detect active TUN / WireGuard / Tailscale / mihomo / sing-box / proxy overlays.
pub fn detect_proxy_overlays(
    iface_names: &[String],
    process_names: &[String],
    env_proxies: &[(String, String)],
) -> ProxyOverlayStatus {
    let tunnel_interfaces: Vec<String> = iface_names
        .iter()
        .filter(|n| is_tunnel_iface_name(n))
        .cloned()
        .collect();

    const KNOWN_PROXIES: &[&str] = &[
        "mihomo",
        "clash",
        "clash-meta",
        "sing-box",
        "tailscaled",
        "v2ray",
        "xray",
        "dae",
        "daed",
        "hysteria",
    ];

    let mut proxy_processes: Vec<String> = process_names
        .iter()
        .filter(|p| {
            let l = p.to_lowercase();
            KNOWN_PROXIES.iter().any(|k| l == *k || l.starts_with(&format!("{}-", k)))
        })
        .cloned()
        .collect();
    proxy_processes.sort();
    proxy_processes.dedup();

    let formatted_env: Vec<String> = env_proxies
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(k, v)| format!("{}={}", k, redact_proxy_url(v.trim())))
        .collect();

    let split_active =
        !tunnel_interfaces.is_empty() || !proxy_processes.is_empty() || !formatted_env.is_empty();

    let summary = if !tunnel_interfaces.is_empty() && !proxy_processes.is_empty() {
        format!(
            "TUN 分流活跃 ({} · {})",
            tunnel_interfaces.join(", "),
            proxy_processes.join(", ")
        )
    } else if !tunnel_interfaces.is_empty() {
        format!("检测到隧道接口 ({})", tunnel_interfaces.join(", "))
    } else if !proxy_processes.is_empty() {
        format!("检测到代理核心 ({})", proxy_processes.join(", "))
    } else if !formatted_env.is_empty() {
        "环境变量代理已配置".into()
    } else {
        "直连网络（未检测到 TUN / 代理分流）".into()
    };

    ProxyOverlayStatus {
        split_active,
        tunnel_interfaces,
        proxy_processes,
        env_proxies: formatted_env,
        summary,
    }
}

/// Parse single rootless `ping -4 -n -c 1` output.
pub fn parse_ping_single(seq: u32, target: &str, stdout: &str) -> PingSample {
    for line in stdout.lines() {
        if line.contains("bytes from ") {
            let responder_ip = line
                .split("bytes from ")
                .nth(1)
                .and_then(|rest| rest.split(':').next())
                .map(|s| {
                    // Handle "host (1.2.3.4)" or "1.2.3.4"
                    if let (Some(a), Some(b)) = (s.find('('), s.find(')')) {
                        s[a + 1..b].trim().to_string()
                    } else {
                        s.trim().to_string()
                    }
                });

            let ttl = line
                .split("ttl=")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|s| s.parse::<u8>().ok());

            let rtt_ms = line
                .split("time=")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .and_then(|s| s.parse::<f64>().ok());

            if rtt_ms.is_some() {
                return PingSample {
                    seq,
                    target: target.into(),
                    ok: true,
                    responder_ip,
                    rtt_ms,
                    ttl,
                    error: None,
                };
            }
        }
    }

    PingSample {
        seq,
        target: target.into(),
        ok: false,
        responder_ip: None,
        rtt_ms: None,
        ttl: None,
        error: Some("Request timed out".into()),
    }
}

/// Parse rootless `ping -4 -n -c 1 -t <ttl>` output for hop-by-hop TTL traceroute.
pub fn parse_ttl_hop(ttl: u8, stdout: &str, elapsed_ms: f64) -> TraceHop {
    for line in stdout.lines() {
        if line.contains("bytes from ") {
            let sample = parse_ping_single(ttl as u32, "", stdout);
            return TraceHop {
                ttl,
                ip: sample.responder_ip,
                rtt_ms: sample.rtt_ms.or(Some((elapsed_ms * 10.0).round() / 10.0)),
                reached: true,
                timeout: false,
            };
        }
        if line.contains("Time to live exceeded") || line.contains("Time exceeded") {
            let ip = line
                .split("From ")
                .nth(1)
                .and_then(|rest| rest.split_whitespace().next())
                .map(|s| s.trim_end_matches(':').to_string());
            return TraceHop {
                ttl,
                ip,
                rtt_ms: Some((elapsed_ms * 10.0).round() / 10.0),
                reached: false,
                timeout: false,
            };
        }
    }

    TraceHop {
        ttl,
        ip: None,
        rtt_ms: None,
        reached: false,
        timeout: true,
    }
}

/// Parse `curl -w "%{size_download} %{time_total} %{speed_download}"` output into `(bytes, time_s, mbps)`.
pub fn parse_curl_speed_metrics(stdout: &str) -> Option<(u64, f64, f64)> {
    let mut parts = stdout.trim().split_whitespace();
    let bytes = parts.next()?.parse::<u64>().ok()?;
    let time_s = parts.next()?.parse::<f64>().ok()?;
    let speed_bps = parts.next()?.parse::<f64>().ok()?;
    if bytes == 0 || time_s <= 0.0 {
        return None;
    }
    let mbps = (speed_bps * 8.0) / 1_000_000.0;
    Some((bytes, time_s, (mbps * 10.0).round() / 10.0))
}

/// Parse `nmcli -t -f DEVICE,TYPE,STATE,CONNECTION device` output.
pub fn parse_nmcli_devices(output: &str) -> Vec<NetworkInterfaceInfo> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.splitn(4, ':').collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0].trim().to_string();
        if name == "lo" || name.is_empty() {
            continue;
        }
        let kind = parts[1].trim().to_lowercase();
        let state = parts[2].trim().to_string();
        let connection = parts.get(3).map(|s| s.trim().to_string()).unwrap_or_default();
        let is_tunnel = is_tunnel_iface_name(&name) || kind == "tun" || kind == "wireguard";

        out.push(NetworkInterfaceInfo {
            name,
            kind,
            state,
            connection,
            ipv4: String::new(),
            gateway: String::new(),
            dns: Vec::new(),
            is_tunnel,
        });
    }
    out
}

/// Parse `/etc/resolv.conf` `nameserver` lines.
pub fn parse_resolv_conf(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        if parts.next() == Some("nameserver") {
            if let Some(ip) = parts.next() {
                if !out.contains(&ip.to_string()) {
                    out.push(ip.to_string());
                }
            }
        }
    }
    out
}

/// Parse `ss -tulpnH` output into listening TCP/UDP ports, deduplicating exact
/// `(proto, local_addr, port, pid)` sockets while preserving distinct PIDs/addresses.
pub fn parse_ss_listening(output: &str) -> Vec<ListeningPort> {
    let mut out: Vec<ListeningPort> = Vec::new();
    let mut seen_idx: HashMap<(String, String, u16, Option<u32>), usize> = HashMap::new();
    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        let proto = cols[0].to_lowercase();
        if !proto.starts_with("tcp") && !proto.starts_with("udp") {
            continue;
        }
        let local_raw = cols[4];
        let Some((addr_raw, port_str)) = local_raw.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        let local_addr = addr_raw.trim_matches(|c| c == '[' || c == ']').to_string();
        let is_loopback = local_addr == "127.0.0.1"
            || local_addr == "::1"
            || local_addr.starts_with("127.0.0.");

        let proc_col = cols.get(6).copied().unwrap_or("");
        let (process, pid) = parse_ss_process_col(proc_col);

        let key = (proto.clone(), local_addr.clone(), port, pid);
        if let Some(&idx) = seen_idx.get(&key) {
            if out[idx].process.is_empty() && !process.is_empty() {
                out[idx].process = process;
            }
            continue;
        }

        let idx = out.len();
        seen_idx.insert(key, idx);
        out.push(ListeningPort {
            proto,
            local_addr,
            port,
            process,
            pid,
            is_loopback,
        });
    }
    out.sort_by_key(|p| (p.port, p.proto.clone(), p.local_addr.clone(), p.pid));
    out
}

fn parse_ss_process_col(raw: &str) -> (String, Option<u32>) {
    // Example: users:(("sshd",pid=812,fd=3))
    let name = raw
        .split("((\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or("")
        .to_string();
    let pid = raw
        .split("pid=")
        .nth(1)
        .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|s| s.parse::<u32>().ok());
    (name, pid)
}

pub fn probe_dual_channel_ip() -> DualIpReport {
    let overlay = collect_proxy_overlay_status();

    #[cfg(target_os = "linux")]
    {
        let (cn_direct, global_proxy) = std::thread::scope(|s| {
            let cn_handle = s.spawn(|| probe_channel_linux(IpChannel::CnDirect));
            let gl_handle = s.spawn(|| probe_channel_linux(IpChannel::GlobalProxy));
            (
                cn_handle.join().unwrap_or_default(),
                gl_handle.join().unwrap_or_default(),
            )
        });
        let is_split_routed = cn_direct.ok
            && global_proxy.ok
            && !cn_direct.ip.is_empty()
            && !global_proxy.ip.is_empty()
            && cn_direct.ip != global_proxy.ip;

        DualIpReport {
            cn_direct,
            global_proxy,
            overlay,
            is_split_routed,
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        DualIpReport {
            cn_direct: ChannelIpResult {
                channel: "cn_direct".into(),
                ok: false,
                error: Some("Linux runtime required".into()),
                ..Default::default()
            },
            global_proxy: ChannelIpResult {
                channel: "global_proxy".into(),
                ok: false,
                error: Some("Linux runtime required".into()),
                ..Default::default()
            },
            overlay,
            is_split_routed: false,
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn build_nmcli_command(args: &[&str]) -> std::process::Command {
    let mut cmd = host_command("nmcli");
    cmd.env("LC_ALL", "C.UTF-8")
        .env("LANG", "C.UTF-8")
        .env("LANGUAGE", "C")
        .args(args);
    cmd
}

#[cfg(any(target_os = "linux", test))]
fn build_c_locale_host_command(program: &str, args: &[&str]) -> std::process::Command {
    let mut cmd = host_command(program);
    cmd.env("LC_ALL", "C")
        .env("LANG", "C")
        .args(args);
    cmd
}

#[cfg(target_os = "linux")]
fn probe_channel_linux(channel: IpChannel) -> ChannelIpResult {
    let (endpoints, chan_name) = match channel {
        IpChannel::CnDirect => (CN_IP_ENDPOINTS, "cn_direct"),
        IpChannel::GlobalProxy => (GLOBAL_IP_ENDPOINTS, "global_proxy"),
    };

    let mut errors: Vec<String> = Vec::new();
    for (provider, url) in endpoints {
        if let Err(e) = validate_channel_endpoint(url, channel) {
            errors.push(format!("{}: {}", provider, e));
            continue;
        }
        let start = Instant::now();
        let mut cmd = host_command("curl");
        cmd.args([
            "--silent",
            "--show-error",
            "--fail",
            "--max-time",
            "6",
            "--connect-timeout",
            "4",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--http1.1",
            "-4",
            "-A",
            "curl/8.5.0",
        ]);
        if channel == IpChannel::CnDirect {
            cmd.args(["--noproxy", "*"]);
        }
        cmd.arg(url);

        match run_command_with_timeout(cmd, Duration::from_secs(10)) {
            Ok(out) if out.status.success() => {
                let latency_ms = start.elapsed().as_millis() as u64;
                let body = String::from_utf8_lossy(&out.stdout);
                let parsed = match channel {
                    IpChannel::CnDirect => parse_cn_ip_response(provider, &body, latency_ms),
                    IpChannel::GlobalProxy => parse_global_ip_response(provider, &body, latency_ms),
                };
                if let Some(res) = parsed {
                    return res;
                }
                errors.push(format!("{}: unparseable response", provider));
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if err.is_empty() {
                    errors.push(format!("{}: exited {}", provider, out.status));
                } else {
                    errors.push(format!("{}: {}", provider, err));
                }
            }
            Err(e) => {
                errors.push(format!("Failed to invoke curl: {}", e));
                break;
            }
        }
    }

    let summary = if errors.is_empty() {
        "No endpoint responded".into()
    } else {
        let joined = errors.join(" | ");
        if joined.chars().count() > 240 {
            let truncated: String = joined.chars().take(240).collect();
            format!("{}…", truncated.trim_end())
        } else {
            joined
        }
    };

    ChannelIpResult {
        channel: chan_name.into(),
        ok: false,
        error: Some(summary),
        ..Default::default()
    }
}

pub fn collect_proxy_overlay_status() -> ProxyOverlayStatus {
    let mut env_proxies = Vec::new();
    for key in [
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
    ] {
        if let Ok(v) = std::env::var(key) {
            if !v.trim().is_empty() {
                env_proxies.push((key.to_string(), v));
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        let mut ifaces = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
            for e in entries.flatten() {
                ifaces.push(e.file_name().to_string_lossy().into_owned());
            }
        }
        let mut procs = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/proc") {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(comm) = std::fs::read_to_string(e.path().join("comm")) {
                        procs.push(comm.trim().to_string());
                    }
                }
            }
        }
        detect_proxy_overlays(&ifaces, &procs, &env_proxies)
    }

    #[cfg(not(target_os = "linux"))]
    {
        detect_proxy_overlays(&[], &[], &env_proxies)
    }
}

pub fn run_ping_once(host: &str, seq: u32) -> CoreResult<PingSample> {
    let valid_host = validate_host_input(host)?;

    #[cfg(target_os = "linux")]
    {
        let cmd = build_c_locale_host_command("ping", &["-4", "-n", "-c", "1", "-W", "2", &valid_host]);
        let out = run_command_with_timeout(cmd, Duration::from_secs(5))
            .map_err(|e| CoreError::CommandFailed(format!("Failed to invoke ping: {}", e)))?;
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(parse_ping_single(seq, &valid_host, &combined))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = seq;
        Err(CoreError::UnsupportedPlatform(format!(
            "Linux rootless ping for '{}' requires Linux",
            valid_host
        )))
    }
}

pub fn run_ttl_traceroute(host: &str, max_hops: u8) -> CoreResult<Vec<TraceHop>> {
    let valid_host = validate_host_input(host)?;
    let limit = max_hops.clamp(1, 24);

    #[cfg(target_os = "linux")]
    {
        let mut hops = Vec::new();
        for ttl in 1..=limit {
            let start = Instant::now();
            let ttl_str = ttl.to_string();
            let cmd = build_c_locale_host_command(
                "ping",
                &["-4", "-n", "-c", "1", "-W", "1", "-t", &ttl_str, &valid_host],
            );
            let out = run_command_with_timeout(cmd, Duration::from_secs(4))
                .map_err(|e| CoreError::CommandFailed(format!("Failed to invoke ping: {}", e)))?;
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let hop = parse_ttl_hop(ttl, &combined, elapsed_ms);
            let reached = hop.reached;
            hops.push(hop);
            if reached {
                break;
            }
        }
        Ok(hops)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = limit;
        Err(CoreError::UnsupportedPlatform(format!(
            "Rootless TTL traceroute for '{}' requires Linux",
            valid_host
        )))
    }
}

pub fn run_https_speedtest(node_id: &str) -> CoreResult<SpeedtestResult> {
    let (id, label, url) = SPEEDTEST_NODES
        .iter()
        .find(|(id, _, _)| *id == node_id)
        .copied()
        .unwrap_or(SPEEDTEST_NODES[0]);

    #[cfg(target_os = "linux")]
    {
        let streams = 4usize;
        let wall_start = Instant::now();
        let results: Vec<Option<(u64, f64, f64)>> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..streams)
                .map(|_| {
                    s.spawn(|| {
                        let mut cmd = host_command("curl");
                        cmd.args([
                            "-sS",
                            "-L",
                            "-o",
                            "/dev/null",
                            "--max-time",
                            "12",
                            "--connect-timeout",
                            "5",
                            "--proto",
                            "=https",
                            "--tlsv1.2",
                            "-A",
                            "curl/8.5.0",
                            "-w",
                            "%{size_download} %{time_total} %{speed_download}",
                            url,
                        ]);
                        let out = run_command_with_timeout(cmd, Duration::from_secs(16)).ok()?;
                        if !out.status.success() {
                            return None;
                        }
                        parse_curl_speed_metrics(&String::from_utf8_lossy(&out.stdout))
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });

        let elapsed_ms = wall_start.elapsed().as_millis().max(1) as u64;
        let mut total_bytes = 0u64;
        let mut stream_mbps = Vec::new();
        for item in results.into_iter().flatten() {
            total_bytes = total_bytes.saturating_add(item.0);
            stream_mbps.push(item.2);
        }
        if total_bytes == 0 {
            return Err(CoreError::CommandFailed(
                "Speedtest failed: no bytes downloaded".into(),
            ));
        }

        let elapsed_s = elapsed_ms as f64 / 1000.0;
        let mbps = (((total_bytes as f64 * 8.0) / elapsed_s) / 1_000_000.0 * 10.0).round() / 10.0;
        let mb_per_sec = (((total_bytes as f64) / elapsed_s) / 1_048_576.0 * 10.0).round() / 10.0;

        Ok(SpeedtestResult {
            node_id: id.into(),
            node_label: label.into(),
            streams: stream_mbps.len(),
            total_bytes,
            elapsed_ms,
            mbps,
            mb_per_sec,
            stream_mbps,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (id, label, url);
        Err(CoreError::UnsupportedPlatform(
            "Zero-disk HTTPS speedtest requires Linux curl".into(),
        ))
    }
}

pub fn collect_network_snapshot() -> NetworkSnapshot {
    let overlay = collect_proxy_overlay_status();

    #[cfg(target_os = "linux")]
    {
        let mut interfaces = run_command_with_timeout(
            build_nmcli_command(&["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"]),
            Duration::from_secs(5),
        )
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_nmcli_devices(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

        for iface in &mut interfaces {
            if let Ok(out) = run_command_with_timeout(
                build_nmcli_command(&[
                    "-t",
                    "-f",
                    "IP4.ADDRESS,IP4.GATEWAY,IP4.DNS",
                    "device",
                    "show",
                    &iface.name,
                ]),
                Duration::from_secs(5),
            ) {
                if out.status.success() {
                    let txt = String::from_utf8_lossy(&out.stdout);
                    for line in txt.lines() {
                        if let Some((k, v)) = line.split_once(':') {
                            let val = v.trim();
                            if val.is_empty() {
                                continue;
                            }
                            if k.starts_with("IP4.ADDRESS") && iface.ipv4.is_empty() {
                                iface.ipv4 = val.to_string();
                            } else if k.starts_with("IP4.GATEWAY") && iface.gateway.is_empty() {
                                iface.gateway = val.to_string();
                            } else if k.starts_with("IP4.DNS") {
                                iface.dns.push(val.to_string());
                            }
                        }
                    }
                }
            }
        }

        let dns_servers = std::fs::read_to_string("/etc/resolv.conf")
            .map(|c| parse_resolv_conf(&c))
            .unwrap_or_default();

        let listening_ports = run_command_with_timeout(
            build_c_locale_host_command("ss", &["-tulpnH"]),
            Duration::from_secs(5),
        )
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_ss_listening(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

        NetworkSnapshot {
            interfaces,
            dns_servers,
            listening_ports,
            overlay,
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        NetworkSnapshot {
            interfaces: Vec::new(),
            dns_servers: Vec::new(),
            listening_ports: Vec::new(),
            overlay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_strict_channel_isolation_without_cross_region_fallback() {
        assert!(validate_channel_endpoint("https://myip.ipip.net/json", IpChannel::CnDirect).is_ok());
        assert!(validate_channel_endpoint("https://4.ipw.cn", IpChannel::CnDirect).is_ok());
        assert!(validate_channel_endpoint("https://api.ip.sb/geoip", IpChannel::CnDirect).is_err());
        assert!(validate_channel_endpoint("https://api.ipify.org?format=json", IpChannel::CnDirect).is_err());
        assert!(validate_channel_endpoint("https://api.ip.sb/geoip", IpChannel::GlobalProxy).is_ok());
        assert!(validate_channel_endpoint("https://api.ipify.org?format=json", IpChannel::GlobalProxy).is_ok());
        assert!(validate_channel_endpoint("https://myip.ipip.net/json", IpChannel::GlobalProxy).is_err());
        assert!(validate_channel_endpoint("https://4.ipw.cn", IpChannel::GlobalProxy).is_err());
        assert!(validate_channel_endpoint("http://myip.ipip.net/json", IpChannel::CnDirect).is_err());
    }

    #[test]
    fn parses_cn_and_global_ip_json_providers() {
        let ipip = r#"{"ret":"ok","data":{"ip":"203.0.113.10","location":["中国","上海","上海","","电信"]}}"#;
        let r1 = parse_cn_ip_response("ipip.net", ipip, 42).unwrap();
        assert_eq!(r1.ip, "203.0.113.10");
        assert_eq!(r1.city, "上海");
        assert_eq!(r1.isp, "电信");

        let ipw = "203.0.113.42\n";
        let r_ipw = parse_cn_ip_response("ipw.cn", ipw, 28).unwrap();
        assert_eq!(r_ipw.channel, "cn_direct");
        assert_eq!(r_ipw.provider, "ipw.cn");
        assert_eq!(r_ipw.ip, "203.0.113.42");
        assert!(r_ipw.ok);
        assert!(parse_cn_ip_response("ipw.cn", "<html>502 Bad Gateway</html>", 28).is_none());

        let ipsb = r#"{"ip":"198.51.100.77","country":"Japan","region":"Tokyo","city":"Tokyo","isp":"Cloudflare"}"#;
        let r2 = parse_global_ip_response("ip.sb", ipsb, 95).unwrap();
        assert_eq!(r2.ip, "198.51.100.77");
        assert_eq!(r2.country, "Japan");
        assert_eq!(r2.isp, "Cloudflare");

        let ipify = r#"{"ip":"198.51.100.88"}"#;
        let r_ipify = parse_global_ip_response("ipify", ipify, 64).unwrap();
        assert_eq!(r_ipify.channel, "global_proxy");
        assert_eq!(r_ipify.provider, "ipify");
        assert_eq!(r_ipify.ip, "198.51.100.88");
        assert!(r_ipify.ok);
        assert!(parse_global_ip_response("ipify", r#"{"ip":"not-an-ip"}"#, 64).is_none());
    }

    #[test]
    fn detects_tunnel_overlays_and_redacts_proxy_credentials() {
        let status = detect_proxy_overlays(
            &["lo".into(), "wlan0".into(), "tun0".into(), "tailscale0".into()],
            &["systemd".into(), "mihomo".into(), "tailscaled".into()],
            &[("https_proxy".into(), "http://user:secret@127.0.0.1:7890".into())],
        );
        assert!(status.split_active);
        assert_eq!(status.tunnel_interfaces, vec!["tun0", "tailscale0"]);
        assert_eq!(status.proxy_processes, vec!["mihomo", "tailscaled"]);
        assert_eq!(status.env_proxies, vec!["https_proxy=http://***@127.0.0.1:7890"]);
    }

    #[test]
    fn validates_host_and_parses_ping_and_ttl_hops() {
        assert!(validate_host_input("1.1.1.1").is_ok());
        assert!(validate_host_input("dns.alidns.com").is_ok());
        assert!(validate_host_input("-f 1.1.1.1").is_err());
        assert!(validate_host_input("1.1.1.1; id").is_err());

        let ping_ok = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=14.6 ms\n";
        let sample = parse_ping_single(1, "1.1.1.1", ping_ok);
        assert!(sample.ok);
        assert_eq!(sample.ttl, Some(57));
        assert!((sample.rtt_ms.unwrap() - 14.6).abs() < 0.01);

        let ttl_exceeded = "From 192.168.1.1 icmp_seq=1 Time to live exceeded\n";
        let hop1 = parse_ttl_hop(1, ttl_exceeded, 2.3);
        assert!(!hop1.reached);
        assert!(!hop1.timeout);
        assert_eq!(hop1.ip.as_deref(), Some("192.168.1.1"));

        let hop_end = parse_ttl_hop(8, ping_ok, 14.9);
        assert!(hop_end.reached);
        assert_eq!(hop_end.ip.as_deref(), Some("1.1.1.1"));
    }

    #[test]
    fn parses_nmcli_resolv_ss_and_curl_speed() {
        let nm = "wlan0:wifi:connected:HomeWiFi\ntun0:tun:connected:mihomo\nlo:loopback:unmanaged:\n";
        let devs = parse_nmcli_devices(nm);
        assert_eq!(devs.len(), 2);
        assert!(!devs[0].is_tunnel);
        assert!(devs[1].is_tunnel);

        let resolv = "# Generated\nnameserver 223.5.5.5\nnameserver 1.1.1.1\n";
        assert_eq!(parse_resolv_conf(resolv), vec!["223.5.5.5", "1.1.1.1"]);

        let ss_out = r#"
tcp LISTEN 0 128 0.0.0.0:22 0.0.0.0:* users:(("sshd",pid=901,fd=3))
tcp LISTEN 0 128 127.0.0.1:7890 0.0.0.0:* users:(("mihomo",pid=1402,fd=12))
udp UNCONN 0 0 127.0.0.53:53 0.0.0.0:* users:(("systemd-resolve",pid=410,fd=13))
"#;
        let ports = parse_ss_listening(ss_out);
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0].port, 22);
        assert_eq!(ports[0].process, "sshd");
        assert!(!ports[0].is_loopback);
        assert_eq!(ports[2].port, 7890);
        assert!(ports[2].is_loopback);

        let speed = parse_curl_speed_metrics("10485760 0.800 13107200.000").unwrap();
        assert_eq!(speed.0, 10_485_760);
        assert!((speed.2 - 104.9).abs() < 0.2);
    }

    #[test]
    fn deduplicates_exact_ss_listening_sockets_while_preserving_distinct_pids() {
        let ss_out = r#"
tcp LISTEN 0 128 0.0.0.0:8080 0.0.0.0:* users:(("nginx",pid=101,fd=6))
tcp LISTEN 0 128 0.0.0.0:8080 0.0.0.0:* users:(("nginx",pid=101,fd=7))
tcp LISTEN 0 128 0.0.0.0:8080 0.0.0.0:* users:(("nginx",pid=102,fd=8))
tcp LISTEN 0 128 [::]:8080 [::]:* users:(("nginx",pid=101,fd=9))
udp UNCONN 0 0 127.0.0.1:5353 0.0.0.0:*
udp UNCONN 0 0 127.0.0.1:5353 0.0.0.0:*
"#;
        let ports = parse_ss_listening(ss_out);
        assert_eq!(ports.len(), 4);
        assert_eq!(ports.iter().filter(|p| p.port == 8080 && p.local_addr == "0.0.0.0").count(), 2);
        assert_eq!(ports.iter().filter(|p| p.port == 8080 && p.local_addr == "::").count(), 1);
        assert_eq!(ports.iter().filter(|p| p.port == 5353).count(), 1);
    }

    #[test]
    fn injects_locale_envs_for_nmcli_and_c_locale_parsers() {
        use std::ffi::OsStr;
        let nmcli_cmd = build_nmcli_command(&["-t", "device"]);
        let nmcli_envs: HashMap<&OsStr, Option<&OsStr>> = nmcli_cmd.get_envs().collect();
        assert_eq!(nmcli_envs.get(OsStr::new("LC_ALL")).copied(), Some(Some(OsStr::new("C.UTF-8"))));
        assert_eq!(nmcli_envs.get(OsStr::new("LANG")).copied(), Some(Some(OsStr::new("C.UTF-8"))));
        assert_eq!(nmcli_envs.get(OsStr::new("LANGUAGE")).copied(), Some(Some(OsStr::new("C"))));

        let ping_cmd = build_c_locale_host_command("ping", &["-c", "1", "1.1.1.1"]);
        let ping_envs: HashMap<&OsStr, Option<&OsStr>> = ping_cmd.get_envs().collect();
        assert_eq!(ping_envs.get(OsStr::new("LC_ALL")).copied(), Some(Some(OsStr::new("C"))));
        assert_eq!(ping_envs.get(OsStr::new("LANG")).copied(), Some(Some(OsStr::new("C"))));
    }
}
