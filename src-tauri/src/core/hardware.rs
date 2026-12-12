use crate::core::env::{collect_environment_info, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
use crate::core::proc_sys::{BlockDeviceInfo, TelemetryCollector};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use std::collections::BTreeMap;

#[cfg(any(target_os = "linux", test))]
use crate::core::host_cmd::host_command;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::run_command_with_timeout;
#[cfg(target_os = "linux")]
use std::time::Duration;

// ==================== Hardware Spec Data Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SystemBoardSpec {
    pub device_model: String,
    pub manufacturer: String,
    pub board_name: String,
    pub board_version: String,
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,
    pub os_pretty: String,
    pub kernel_version: String,
    pub arch: String,
    pub desktop_env: String,
    pub display_server: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CpuHardwareSpec {
    pub model: String,
    pub vendor: String,
    pub physical_cores: usize,
    pub logical_threads: usize,
    pub base_mhz: Option<u32>,
    pub max_mhz: Option<u32>,
    pub current_mhz: Option<u32>,
    pub cache_summary: String,
    pub governor: String,
    pub isa_highlights: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GpuHardwareSpec {
    pub name: String,
    pub vendor: String,
    pub driver: String,
    pub vram_total_bytes: Option<u64>,
    pub vram_used_bytes: Option<u64>,
    pub mesa_or_gl_version: String,
    pub vulkan_driver: String,
    pub pci_slot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MemoryHardwareSpec {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub swap_total_bytes: u64,
    pub detail_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DisplayHardwareSpec {
    pub name: String,
    pub friendly_name: String,
    pub resolution: String,
    pub refresh_hz: Option<f64>,
    pub scale: Option<f64>,
    pub primary: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NetworkHardwareSpec {
    /// "wifi" | "ethernet" | "bluetooth"
    pub kind: String,
    pub name: String,
    pub interface: String,
    pub driver: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PowerHardwareSpec {
    pub battery_present: bool,
    pub battery_model: String,
    pub battery_technology: String,
    pub status: String,
    pub capacity_pct: Option<f64>,
    pub health_pct: Option<f64>,
    pub energy_full_wh: Option<f64>,
    pub energy_design_wh: Option<f64>,
    pub power_now_w: Option<f64>,
    pub ac_online: Option<bool>,
    pub ac_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HardwareSpecReport {
    pub generated_at: String,
    pub summary_title: String,
    pub platform_badge: String,
    pub system: SystemBoardSpec,
    pub cpu: CpuHardwareSpec,
    pub gpus: Vec<GpuHardwareSpec>,
    pub memory: MemoryHardwareSpec,
    pub storage: Vec<BlockDeviceInfo>,
    pub displays: Vec<DisplayHardwareSpec>,
    pub network_devices: Vec<NetworkHardwareSpec>,
    pub power: PowerHardwareSpec,
    pub plain_text_sheet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HardwareExportResult {
    pub path: String,
    pub filename: String,
    pub bytes_written: usize,
}

// ==================== Pure Parsers (Cross-Platform Testable) ====================

fn clean_dmi_field(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let lower = s.to_lowercase();
    if matches!(
        lower.as_str(),
        "default string"
            | "to be filled by o.e.m."
            | "not specified"
            | "none"
            | "unknown"
            | "system manufacturer"
            | "system product name"
            | "system version"
            | "base board serial number"
            | "n/a"
    ) {
        return String::new();
    }
    s.to_string()
}

/// Derive a clean human-friendly hardware model name from DMI vendor / product / board fields.
/// Automatically recognizes Valve Steam Deck LCD (`Jupiter`) and Steam Deck OLED (`Galileo`).
pub fn detect_friendly_device_model(
    sys_vendor: &str,
    product_name: &str,
    board_name: &str,
) -> (String, String) {
    let vendor = clean_dmi_field(sys_vendor);
    let product = clean_dmi_field(product_name);
    let board = clean_dmi_field(board_name);

    let combined = format!("{} {} {}", vendor, product, board).to_lowercase();
    if combined.contains("valve") || combined.contains("jupiter") || combined.contains("galileo") {
        if combined.contains("galileo") {
            return (
                "Valve Steam Deck OLED (Galileo)".to_string(),
                "Valve".to_string(),
            );
        }
        if combined.contains("jupiter") {
            return (
                "Valve Steam Deck LCD (Jupiter)".to_string(),
                "Valve".to_string(),
            );
        }
        if combined.contains("steam deck") {
            return ("Valve Steam Deck".to_string(), "Valve".to_string());
        }
    }

    let model = if !vendor.is_empty() && !product.is_empty() {
        if product.to_lowercase().starts_with(&vendor.to_lowercase()) {
            product
        } else {
            format!("{} {}", vendor, product)
        }
    } else if !product.is_empty() {
        product
    } else if !board.is_empty() {
        board
    } else {
        "Linux x86_64 设备".to_string()
    };

    let mfr = if vendor.is_empty() {
        "未知厂商".to_string()
    } else {
        vendor
    };
    (model, mfr)
}

/// Strip ANSI CSI escape sequences (e.g. `\x1b[01;32m`) emitted by `kscreen-doctor -o`.
pub fn strip_ansi_escapes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Parse `/proc/cpuinfo` into model, vendor, physical/logical core counts, cache, and ISA highlights.
pub fn parse_cpuinfo_details(content: &str) -> CpuHardwareSpec {
    let mut spec = CpuHardwareSpec::default();
    let mut logical = 0usize;
    let mut declared_cpu_cores: Option<usize> = None;
    let mut phys_core_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cur_phys_id = String::new();
    let mut cur_core_id = String::new();
    let mut cur_mhz_sum = 0.0f64;
    let mut cur_mhz_count = 0usize;
    let mut cache_kb_str = String::new();
    let mut flags_line = String::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !cur_phys_id.is_empty() && !cur_core_id.is_empty() {
                phys_core_pairs.insert((cur_phys_id.clone(), cur_core_id.clone()));
            }
            cur_phys_id.clear();
            cur_core_id.clear();
            continue;
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim().to_lowercase();
        let val = v.trim();

        match key.as_str() {
            "processor" => {
                logical += 1;
            }
            "model name" => {
                if spec.model.is_empty() && !val.is_empty() {
                    spec.model = val.to_string();
                }
            }
            "vendor_id" => {
                if spec.vendor.is_empty() && !val.is_empty() {
                    spec.vendor = match val {
                        "AuthenticAMD" => "AMD".to_string(),
                        "GenuineIntel" => "Intel".to_string(),
                        other => other.to_string(),
                    };
                }
            }
            "cpu cores" => {
                if declared_cpu_cores.is_none() {
                    declared_cpu_cores = val.parse::<usize>().ok();
                }
            }
            "physical id" => cur_phys_id = val.to_string(),
            "core id" => cur_core_id = val.to_string(),
            "cpu mhz" => {
                if let Ok(mhz) = val.parse::<f64>() {
                    if mhz > 100.0 {
                        cur_mhz_sum += mhz;
                        cur_mhz_count += 1;
                    }
                }
            }
            "cache size" => {
                if cache_kb_str.is_empty() && !val.is_empty() {
                    cache_kb_str = val.to_string();
                }
            }
            "flags" => {
                if flags_line.is_empty() && !val.is_empty() {
                    flags_line = val.to_string();
                }
            }
            _ => {}
        }
    }

    if !cur_phys_id.is_empty() && !cur_core_id.is_empty() {
        phys_core_pairs.insert((cur_phys_id, cur_core_id));
    }

    if spec.model.is_empty() {
        spec.model = "Linux x86_64 CPU".to_string();
    }
    spec.logical_threads = logical;
    spec.physical_cores = if !phys_core_pairs.is_empty() {
        phys_core_pairs.len()
    } else if let Some(c) = declared_cpu_cores {
        c
    } else {
        logical
    };

    if cur_mhz_count > 0 {
        spec.current_mhz = Some((cur_mhz_sum / cur_mhz_count as f64).round() as u32);
    }
    spec.cache_summary = cache_kb_str;

    if !flags_line.is_empty() {
        let flag_set: BTreeSet<&str> = flags_line.split_whitespace().collect();
        let candidates = [
            ("avx512f", "AVX-512"),
            ("avx2", "AVX2"),
            ("avx", "AVX"),
            ("fma", "FMA"),
            ("aes", "AES-NI"),
            ("sse4_2", "SSE4.2"),
            ("sha_ni", "SHA"),
            ("svm", "AMD-V"),
            ("vmx", "VT-x"),
        ];
        for (flag, label) in candidates {
            if flag_set.contains(flag) {
                spec.isa_highlights.push(label.to_string());
            }
        }
    }

    spec
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPciDevice {
    pub slot: String,
    pub class_name: String,
    pub vendor: String,
    pub device: String,
}

fn tokenize_lspci_mm_line(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes {
                    tokens.push(std::mem::take(&mut cur));
                    in_quotes = false;
                } else {
                    if !cur.is_empty() {
                        tokens.push(std::mem::take(&mut cur));
                    }
                    in_quotes = true;
                }
            }
            ' ' | '\t' if !in_quotes => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

/// Parse `lspci -mm` output into structured PCI devices (GPU, Wi-Fi, Ethernet).
pub fn parse_lspci_mm(output: &str) -> Vec<ParsedPciDevice> {
    let mut out = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let toks = tokenize_lspci_mm_line(trimmed);
        if toks.len() >= 4 {
            out.push(ParsedPciDevice {
                slot: toks[0].clone(),
                class_name: toks[1].clone(),
                vendor: toks[2].clone(),
                device: toks[3].clone(),
            });
        }
    }
    out
}

pub fn simplify_vendor_name(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("advanced micro devices") || lower.contains("amd") || lower.contains("ati") {
        "AMD".to_string()
    } else if lower.contains("nvidia") {
        "NVIDIA".to_string()
    } else if lower.contains("intel") {
        "Intel".to_string()
    } else if lower.contains("qualcomm") || lower.contains("atheros") {
        "Qualcomm".to_string()
    } else if lower.contains("realtek") {
        "Realtek".to_string()
    } else if lower.contains("mediatek") {
        "MediaTek".to_string()
    } else if lower.contains("broadcom") {
        "Broadcom".to_string()
    } else {
        raw.trim().to_string()
    }
}

/// Parse OpenGL renderer/version (`glxinfo -B`) and Vulkan summary (`vulkaninfo --summary`).
pub fn parse_graphics_stack_info(glx_output: &str, vulkan_output: &str) -> (String, String, String) {
    let mut renderer = String::new();
    let mut gl_version = String::new();

    for line in glx_output.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_lowercase();
            let val = v.trim();
            if key == "opengl renderer string" && renderer.is_empty() {
                renderer = val.to_string();
            } else if key == "opengl core profile version string" && !val.is_empty() {
                gl_version = val.to_string();
            } else if key == "opengl version string" && gl_version.is_empty() && !val.is_empty() {
                gl_version = val.to_string();
            }
        }
    }

    let mut vk_api = String::new();
    let mut vk_driver = String::new();
    let mut vk_device = String::new();

    for line in vulkan_output.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_lowercase();
            let val = v.trim();
            if key == "apiversion" && vk_api.is_empty() {
                vk_api = val.split_whitespace().next().unwrap_or(val).to_string();
            } else if key == "drivername" && vk_driver.is_empty() {
                vk_driver = val.to_string();
            } else if key == "devicename" && vk_device.is_empty() && !val.to_lowercase().contains("llvmpipe") {
                vk_device = val.to_string();
            }
        }
    }

    let vulkan_summary = match (vk_driver.is_empty(), vk_api.is_empty()) {
        (false, false) => format!("{} · Vulkan {}", vk_driver, vk_api),
        (false, true) => vk_driver,
        (true, false) => format!("Vulkan {}", vk_api),
        (true, true) => String::new(),
    };

    let best_name = if !vk_device.is_empty() {
        vk_device
    } else {
        renderer
    };

    (best_name, gl_version, vulkan_summary)
}

/// Parse `kscreen-doctor -o` output (including ANSI color codes) into display specifications.
pub fn parse_kscreen_doctor_outputs(raw: &str) -> Vec<DisplayHardwareSpec> {
    let clean = strip_ansi_escapes(raw);
    let mut displays: Vec<DisplayHardwareSpec> = Vec::new();
    let mut cur: Option<DisplayHardwareSpec> = None;

    let flush = |cur_opt: &mut Option<DisplayHardwareSpec>, list: &mut Vec<DisplayHardwareSpec>| {
        if let Some(d) = cur_opt.take() {
            if d.connected || !d.resolution.is_empty() {
                list.push(d);
            }
        }
    };

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Output:") {
            flush(&mut cur, &mut displays);
            // Format: "Output: 1 eDP-1 <uuid>" or "Output: 67 HDMI-A-1"
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let name = parts
                .get(1)
                .copied()
                .or_else(|| parts.first().copied())
                .unwrap_or("Display")
                .to_string();
            let friendly_name = friendly_display_name(&name);
            cur = Some(DisplayHardwareSpec {
                name,
                friendly_name,
                resolution: String::new(),
                refresh_hz: None,
                scale: None,
                primary: false,
                connected: false,
            });
            continue;
        }

        let Some(ref mut d) = cur else {
            continue;
        };

        let lower = trimmed.to_lowercase();
        if lower == "connected" || lower.contains("connected") && !lower.contains("disconnected") {
            d.connected = true;
        }
        if lower.starts_with("priority ") {
            if let Some(p) = trimmed.split_whitespace().nth(1) {
                if p == "1" {
                    d.primary = true;
                }
            }
        } else if lower.contains("primary") {
            d.primary = true;
        }
        if let Some(val) = lower.strip_prefix("scale:") {
            if let Ok(sc) = val.trim().parse::<f64>() {
                if sc > 0.0 {
                    d.scale = Some((sc * 100.0).round() / 100.0);
                }
            }
        }
        if let Some(modes_part) = trimmed.strip_prefix("Modes:") {
            // Example tokens: "1:1280x800@90*! 2:1280x800@60" or "0:2560x1440@144.00*!"
            for tok in modes_part.split_whitespace() {
                if tok.contains('*') {
                    let body = tok
                        .split_once(':')
                        .map(|(_, r)| r)
                        .unwrap_or(tok)
                        .trim_end_matches(['*', '!', '+']);
                    if let Some((res, hz_str)) = body.split_once('@') {
                        d.resolution = res.replace('x', "×");
                        if let Ok(hz) = hz_str.parse::<f64>() {
                            d.refresh_hz = Some((hz * 10.0).round() / 10.0);
                        }
                    } else if body.contains('x') {
                        d.resolution = body.replace('x', "×");
                    }
                    break;
                }
            }
        } else if d.resolution.is_empty() && lower.starts_with("geometry:") {
            // Example: "Geometry: 0,0 1280x800"
            if let Some(size_tok) = trimmed.split_whitespace().last() {
                if size_tok.contains('x') {
                    d.resolution = size_tok.replace('x', "×");
                }
            }
        }
    }

    flush(&mut cur, &mut displays);
    displays
}

pub fn friendly_display_name(connector: &str) -> String {
    let lower = connector.to_lowercase();
    if lower.starts_with("edp") || lower.starts_with("dsi") || lower.starts_with("lvds") {
        format!("内置屏幕 ({})", connector)
    } else if lower.starts_with("hdmi") {
        format!("HDMI 外接屏 ({})", connector)
    } else if lower.starts_with("dp") || lower.starts_with("displayport") {
        format!("DisplayPort 外接屏 ({})", connector)
    } else {
        format!("显示器 ({})", connector)
    }
}

fn format_bytes_human(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GiB", bytes as f64 / GIB)
    } else if bytes >= 1024 * 1024 {
        format!("{:.0} MiB", bytes as f64 / MIB)
    } else {
        format!("{} B", bytes)
    }
}

fn format_storage_capacity(bytes: u64) -> String {
    const GB: f64 = 1_000_000_000.0;
    const TB: f64 = 1_000_000_000_000.0;
    if bytes as f64 >= TB {
        format!("{:.2} TB", bytes as f64 / TB)
    } else if bytes > 0 {
        format!("{:.0} GB", bytes as f64 / GB)
    } else {
        "未知容量".to_string()
    }
}

/// Format a clean, privacy-safe plain-text Chinese hardware spec sheet (no serials, IPs, hostnames, or usernames).
pub fn format_hardware_spec_sheet(report: &HardwareSpecReport) -> String {
    let mut lines = Vec::new();
    lines.push("================ LinDeck 硬件配置单 ================".to_string());
    lines.push(format!("设备型号：{}", report.summary_title));
    lines.push(format!(
        "操作系统：{} ({}) · 内核 {}",
        report.system.os_pretty,
        report.system.arch,
        if report.system.kernel_version.is_empty() {
            "未知"
        } else {
            &report.system.kernel_version
        }
    ));
    if !report.system.desktop_env.is_empty() {
        lines.push(format!(
            "桌面环境：{} ({})",
            report.system.desktop_env, report.system.display_server
        ));
    }
    if !report.system.board_name.is_empty() || !report.system.bios_version.is_empty() {
        let bios = if report.system.bios_date.is_empty() {
            report.system.bios_version.clone()
        } else {
            format!("{} ({})", report.system.bios_version, report.system.bios_date)
        };
        lines.push(format!(
            "主板/BIOS：{} {} | BIOS {}",
            report.system.manufacturer,
            report.system.board_name,
            if bios.trim().is_empty() { "未知" } else { bios.trim() }
        ));
    }

    lines.push(String::new());
    let freq_part = match (report.cpu.max_mhz, report.cpu.current_mhz) {
        (Some(max), _) => format!(" · 最高 {:.2} GHz", max as f64 / 1000.0),
        (None, Some(cur)) => format!(" · 当前 {:.2} GHz", cur as f64 / 1000.0),
        _ => String::new(),
    };
    lines.push(format!(
        "处理器  ：{} ({} 核 {} 线程{})",
        report.cpu.model, report.cpu.physical_cores, report.cpu.logical_threads, freq_part
    ));
    if !report.cpu.cache_summary.is_empty() {
        lines.push(format!("缓存    ：{}", report.cpu.cache_summary));
    }

    if report.gpus.is_empty() {
        lines.push("显卡    ：未检测到独立/集成显卡信息".to_string());
    } else {
        for (idx, g) in report.gpus.iter().enumerate() {
            let label = if report.gpus.len() == 1 {
                "显卡    ".to_string()
            } else {
                format!("显卡 #{} ", idx + 1)
            };
            let vram = g
                .vram_total_bytes
                .filter(|v| *v > 0)
                .map(|v| format!(" · 显存 {}", format_bytes_human(v)))
                .unwrap_or_default();
            let drv = if g.driver.is_empty() {
                String::new()
            } else {
                format!(" · 驱动 {}", g.driver)
            };
            lines.push(format!("{}：{}{}{}", label, g.name, vram, drv));
            if !g.mesa_or_gl_version.is_empty() {
                lines.push(format!("图形栈  ：{}", g.mesa_or_gl_version));
            }
            if !g.vulkan_driver.is_empty() {
                lines.push(format!("Vulkan  ：{}", g.vulkan_driver));
            }
        }
    }

    lines.push(format!(
        "内存    ：{} (可用 {}{})",
        format_bytes_human(report.memory.total_bytes),
        format_bytes_human(report.memory.available_bytes),
        if report.memory.swap_total_bytes > 0 {
            format!(" · Swap {}", format_bytes_human(report.memory.swap_total_bytes))
        } else {
            String::new()
        }
    ));

    if !report.storage.is_empty() {
        for (idx, disk) in report.storage.iter().enumerate() {
            let label = if idx == 0 { "存储    " } else { "        " };
            let kind_tag = match disk.media_kind.as_str() {
                "nvme" => "NVMe SSD",
                "microsd" => "microSD 卡",
                "usb" => "USB 外置盘",
                "hdd" => "机械硬盘",
                "ssd" => "SSD",
                _ => "存储设备",
            };
            lines.push(format!(
                "{}：[{}] {} ({})",
                label,
                kind_tag,
                disk.model,
                format_storage_capacity(disk.size_bytes)
            ));
        }
    }

    if !report.displays.is_empty() {
        for (idx, disp) in report.displays.iter().enumerate() {
            let label = if idx == 0 { "显示器  " } else { "        " };
            let hz = disp
                .refresh_hz
                .map(|h| format!(" @ {:.0}Hz", h))
                .unwrap_or_default();
            let sc = disp
                .scale
                .map(|s| format!(" · 缩放 {}%", (s * 100.0).round() as u32))
                .unwrap_or_default();
            let pri = if disp.primary { " [主屏]" } else { "" };
            lines.push(format!(
                "{}：{} · {}{}{}{}",
                label,
                disp.friendly_name,
                if disp.resolution.is_empty() {
                    "已连接"
                } else {
                    &disp.resolution
                },
                hz,
                sc,
                pri
            ));
        }
    }

    if !report.network_devices.is_empty() {
        for (idx, net) in report.network_devices.iter().enumerate() {
            let label = if idx == 0 { "网络无线" } else { "        " };
            let kind = match net.kind.as_str() {
                "wifi" => "Wi-Fi",
                "bluetooth" => "蓝牙",
                _ => "有线网卡",
            };
            let drv = if net.driver.is_empty() {
                String::new()
            } else {
                format!(" [{}]", net.driver)
            };
            lines.push(format!("{}：[{}] {}{}", label, kind, net.name, drv));
        }
    }

    if report.power.battery_present {
        let cap_part = match (report.power.energy_full_wh, report.power.energy_design_wh) {
            (Some(f), Some(d)) if d > 0.0 => format!("满充 {:.1} / 设计 {:.1} Wh", f, d),
            (Some(f), _) => format!("满充 {:.1} Wh", f),
            _ => "已检测电池".to_string(),
        };
        let health_part = report
            .power
            .health_pct
            .map(|h| format!(" · 健康度 {:.1}%", h))
            .unwrap_or_default();
        lines.push(format!("电池电源：{}{}", cap_part, health_part));
    }

    lines.push("----------------------------------------------------".to_string());
    lines.push("由 LinDeck 本地采集生成（已自动隐藏序列号、IP 与本机路径）".to_string());
    lines.join("\n")
}

// ==================== Linux Native Collectors ====================

#[cfg(target_os = "linux")]
fn read_sys_trimmed(path: &str) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[cfg(any(target_os = "linux", test))]
fn build_hardware_command(program: &str, args: &[&str], utf8_friendly: bool) -> std::process::Command {
    let mut cmd = host_command(program);
    if utf8_friendly {
        cmd.env("LC_ALL", "C.UTF-8")
            .env("LANG", "C.UTF-8")
            .env("LANGUAGE", "C");
    } else {
        cmd.env("LC_ALL", "C").env("LANG", "C");
    }
    cmd.args(args);
    cmd
}

#[cfg(target_os = "linux")]
fn run_host_stdout(program: &str, args: &[&str], utf8_friendly: bool, timeout_secs: u64) -> Option<String> {
    let cmd = build_hardware_command(program, args, utf8_friendly);
    let out = run_command_with_timeout(cmd, Duration::from_secs(timeout_secs)).ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn collect_cpu_cache_summary_sysfs() -> String {
    let base = std::path::Path::new("/sys/devices/system/cpu/cpu0/cache");
    let Ok(entries) = std::fs::read_dir(base) else {
        return String::new();
    };
    let mut levels: BTreeMap<u8, Vec<String>> = BTreeMap::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(lvl_s) = std::fs::read_to_string(p.join("level")) else {
            continue;
        };
        let Ok(lvl) = lvl_s.trim().parse::<u8>() else {
            continue;
        };
        let Ok(size_s) = std::fs::read_to_string(p.join("size")) else {
            continue;
        };
        let size_clean = size_s.trim().to_string();
        if !size_clean.is_empty() {
            levels.entry(lvl).or_default().push(size_clean);
        }
    }
    if levels.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = levels
        .into_iter()
        .map(|(lvl, sizes)| {
            if sizes.len() == 1 {
                format!("L{} {}", lvl, sizes[0])
            } else {
                format!("L{} {}", lvl, sizes.join("+"))
            }
        })
        .collect();
    parts.join(" · ")
}

#[cfg(target_os = "linux")]
fn collect_linux_hardware_spec(telemetry: &TelemetryCollector) -> HardwareSpecReport {
    let env = collect_environment_info();
    let overview = telemetry.collect_overview();
    let storage = telemetry.collect_block_devices();

    // 1. DMI / System & Board (strictly never reading *_serial or product_uuid)
    let sys_vendor = read_sys_trimmed("/sys/class/dmi/id/sys_vendor");
    let product_name = read_sys_trimmed("/sys/class/dmi/id/product_name");
    let board_name = clean_dmi_field(&read_sys_trimmed("/sys/class/dmi/id/board_name"));
    let board_version = clean_dmi_field(&read_sys_trimmed("/sys/class/dmi/id/board_version"));
    let bios_vendor = clean_dmi_field(&read_sys_trimmed("/sys/class/dmi/id/bios_vendor"));
    let bios_version = clean_dmi_field(&read_sys_trimmed("/sys/class/dmi/id/bios_version"));
    let bios_date = clean_dmi_field(&read_sys_trimmed("/sys/class/dmi/id/bios_date"));

    let (device_model, manufacturer) =
        detect_friendly_device_model(&sys_vendor, &product_name, &board_name);

    let os_pretty = if !env.os_version.is_empty() && !env.os_name.contains(&env.os_version) {
        format!("{} {}", env.os_name, env.os_version)
    } else {
        env.os_name.clone()
    };

    let system = SystemBoardSpec {
        device_model: device_model.clone(),
        manufacturer,
        board_name: board_name.clone(),
        board_version,
        bios_vendor,
        bios_version,
        bios_date,
        os_pretty: os_pretty.clone(),
        kernel_version: env.kernel_version.clone(),
        arch: env.arch.clone(),
        desktop_env: env.desktop_env.clone(),
        display_server: if env.is_wayland {
            "Wayland".to_string()
        } else {
            "X11".to_string()
        },
    };

    // 2. CPU Details
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut cpu = parse_cpuinfo_details(&cpuinfo);
    let sysfs_cache = collect_cpu_cache_summary_sysfs();
    if !sysfs_cache.is_empty() {
        cpu.cache_summary = sysfs_cache;
    }
    if let Ok(khz) = read_sys_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").parse::<u64>() {
        if khz > 0 {
            cpu.max_mhz = Some((khz / 1000) as u32);
        }
    }
    if let Ok(khz) = read_sys_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency").parse::<u64>() {
        if khz > 0 {
            cpu.base_mhz = Some((khz / 1000) as u32);
        }
    }
    if let Ok(khz) = read_sys_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").parse::<u64>() {
        if khz > 0 {
            cpu.current_mhz = Some((khz / 1000) as u32);
        }
    }
    cpu.governor = read_sys_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");

    // 3. PCI devices (lspci -mm) for GPU & Wi-Fi / Ethernet
    let pci_devices = run_host_stdout("lspci", &["-mm"], false, 5)
        .map(|s| parse_lspci_mm(&s))
        .unwrap_or_default();

    // 4. Graphics stack (glxinfo / vulkaninfo) + DRM sysfs
    let glx_out = run_host_stdout("glxinfo", &["-B"], false, 8).unwrap_or_default();
    let vk_out = run_host_stdout("vulkaninfo", &["--summary"], false, 8).unwrap_or_default();
    let (gfx_name, gl_ver, vk_ver) = parse_graphics_stack_info(&glx_out, &vk_out);

    let mut gpus: Vec<GpuHardwareSpec> = Vec::new();
    let mut drm_cards: Vec<(String, String, Option<u64>, Option<u64>)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let dev_dir = entry.path().join("device");
            let uevent = std::fs::read_to_string(dev_dir.join("uevent")).unwrap_or_default();
            let mut driver = String::new();
            let mut pci_slot = String::new();
            for line in uevent.lines() {
                if let Some(d) = line.strip_prefix("DRIVER=") {
                    driver = d.trim().to_string();
                } else if let Some(s) = line.strip_prefix("PCI_SLOT_NAME=") {
                    pci_slot = s.trim().to_string();
                }
            }
            let vram_total = std::fs::read_to_string(dev_dir.join("mem_info_vram_total"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|v| *v > 0);
            let vram_used = std::fs::read_to_string(dev_dir.join("mem_info_vram_used"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok());
            drm_cards.push((pci_slot, driver, vram_total, vram_used));
        }
    }

    for dev in pci_devices.iter().filter(|d| {
        let cl = d.class_name.to_lowercase();
        cl.contains("vga") || cl.contains("3d") || cl.contains("display")
    }) {
        let vendor = simplify_vendor_name(&dev.vendor);
        let matched_drm = drm_cards.iter().find(|(slot, _, _, _)| {
            !slot.is_empty() && (slot == &dev.slot || slot.ends_with(&dev.slot))
        });
        let driver = matched_drm
            .map(|(_, drv, _, _)| drv.clone())
            .unwrap_or_default();
        let vram_total = matched_drm.and_then(|(_, _, vt, _)| *vt);
        let vram_used = matched_drm.and_then(|(_, _, _, vu)| *vu);

        let clean_name = if !gfx_name.is_empty() && gpus.is_empty() {
            gfx_name.clone()
        } else if dev.device.to_lowercase().starts_with(&vendor.to_lowercase()) {
            dev.device.clone()
        } else {
            format!("{} {}", vendor, dev.device)
        };

        gpus.push(GpuHardwareSpec {
            name: clean_name,
            vendor,
            driver,
            vram_total_bytes: vram_total,
            vram_used_bytes: vram_used,
            mesa_or_gl_version: if gpus.is_empty() { gl_ver.clone() } else { String::new() },
            vulkan_driver: if gpus.is_empty() { vk_ver.clone() } else { String::new() },
            pci_slot: dev.slot.clone(),
        });
    }

    if gpus.is_empty() && (!drm_cards.is_empty() || !gfx_name.is_empty()) {
        let first = drm_cards.first();
        gpus.push(GpuHardwareSpec {
            name: if !gfx_name.is_empty() {
                gfx_name
            } else {
                "集成显卡 / DRM 图形设备".to_string()
            },
            vendor: if first.map(|(_, d, _, _)| d.as_str()) == Some("amdgpu") {
                "AMD".to_string()
            } else {
                "GPU".to_string()
            },
            driver: first.map(|(_, d, _, _)| d.clone()).unwrap_or_default(),
            vram_total_bytes: first.and_then(|(_, _, vt, _)| *vt),
            vram_used_bytes: first.and_then(|(_, _, _, vu)| *vu),
            mesa_or_gl_version: gl_ver,
            vulkan_driver: vk_ver,
            pci_slot: first.map(|(s, _, _, _)| s.clone()).unwrap_or_default(),
        });
    }

    // 5. Memory
    let board_lower = format!("{} {}", device_model, board_name).to_lowercase();
    let mem_note = if board_lower.contains("galileo") || board_lower.contains("oled") {
        "LPDDR5 板载统一内存（与 APU 共享显存）".to_string()
    } else if board_lower.contains("jupiter") || board_lower.contains("steam deck") {
        "LPDDR5 板载统一内存（与 APU 共享显存）".to_string()
    } else {
        "系统总物理内存（来源：/proc/meminfo）".to_string()
    };
    let memory = MemoryHardwareSpec {
        total_bytes: overview.memory.total_bytes,
        available_bytes: overview.memory.available_bytes,
        swap_total_bytes: overview.memory.swap_total_bytes,
        detail_note: mem_note,
    };

    // 6. Displays (`kscreen-doctor -o` -> fallback `/sys/class/drm`)
    let mut displays = run_host_stdout("kscreen-doctor", &["-o"], true, 5)
        .map(|s| parse_kscreen_doctor_outputs(&s))
        .unwrap_or_default();

    if displays.is_empty() {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with("card") || !name.contains('-') {
                    continue;
                }
                let p = entry.path();
                let status = std::fs::read_to_string(p.join("status"))
                    .map(|s| s.trim().to_lowercase())
                    .unwrap_or_default();
                if status != "connected" {
                    continue;
                }
                let connector = name
                    .split_once('-')
                    .map(|(_, rest)| rest.to_string())
                    .unwrap_or(name);
                let first_mode = std::fs::read_to_string(p.join("modes"))
                    .ok()
                    .and_then(|s| s.lines().next().map(|l| l.trim().replace('x', "×")))
                    .unwrap_or_default();
                displays.push(DisplayHardwareSpec {
                    friendly_name: friendly_display_name(&connector),
                    name: connector,
                    resolution: first_mode,
                    refresh_hz: None,
                    scale: None,
                    primary: displays.is_empty(),
                    connected: true,
                });
            }
        }
    }

    // 7. Network & Bluetooth hardware (PCI + sysfs net)
    let mut network_devices: Vec<NetworkHardwareSpec> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let iface = entry.file_name().to_string_lossy().into_owned();
            if iface == "lo"
                || iface.starts_with("docker")
                || iface.starts_with("veth")
                || iface.starts_with("br-")
                || iface.starts_with("virbr")
                || iface.starts_with("tun")
                || iface.starts_with("wg")
                || iface.starts_with("tailscale")
            {
                continue;
            }
            let dev_dir = entry.path().join("device");
            if !dev_dir.exists() {
                continue;
            }
            let is_wifi = entry.path().join("wireless").exists() || iface.starts_with("wl");
            let uevent = std::fs::read_to_string(dev_dir.join("uevent")).unwrap_or_default();
            let mut driver = String::new();
            let mut pci_slot = String::new();
            for line in uevent.lines() {
                if let Some(d) = line.strip_prefix("DRIVER=") {
                    driver = d.trim().to_string();
                } else if let Some(s) = line.strip_prefix("PCI_SLOT_NAME=") {
                    pci_slot = s.trim().to_string();
                }
            }
            let matched_pci = pci_devices.iter().find(|d| {
                !pci_slot.is_empty() && (pci_slot == d.slot || pci_slot.ends_with(&d.slot))
            });
            let name = if let Some(p) = matched_pci {
                format!("{} {}", simplify_vendor_name(&p.vendor), p.device)
            } else if is_wifi {
                format!("无线网卡 ({})", iface)
            } else {
                format!("有线网卡 ({})", iface)
            };
            network_devices.push(NetworkHardwareSpec {
                kind: if is_wifi { "wifi" } else { "ethernet" }.to_string(),
                name,
                interface: iface,
                driver,
            });
        }
    }

    if let Ok(entries) = std::fs::read_dir("/sys/class/bluetooth") {
        for entry in entries.flatten() {
            let hci = entry.file_name().to_string_lossy().into_owned();
            if !hci.starts_with("hci") || hci.contains(':') {
                continue;
            }
            let name = std::fs::read_to_string(entry.path().join("device/product"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("蓝牙适配器 ({})", hci));
            network_devices.push(NetworkHardwareSpec {
                kind: "bluetooth".to_string(),
                name,
                interface: hci,
                driver: "bluetooth".to_string(),
            });
        }
    }

    // 8. Power & Battery
    let mut battery_model = String::new();
    let mut battery_tech = String::new();
    let mut ac_online: Option<bool> = None;
    let mut ac_label = String::new();

    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let p = entry.path();
            let ptype = std::fs::read_to_string(p.join("type"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if ptype.eq_ignore_ascii_case("Battery") && overview.battery.present {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == overview.battery.name || battery_model.is_empty() {
                    let mfr = std::fs::read_to_string(p.join("manufacturer"))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    let mdl = std::fs::read_to_string(p.join("model_name"))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    let tech = std::fs::read_to_string(p.join("technology"))
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    let combined = format!("{} {}", mfr, mdl).trim().to_string();
                    if !combined.is_empty() {
                        battery_model = combined;
                    }
                    if !tech.is_empty() {
                        battery_tech = tech;
                    }
                }
            } else if ptype.eq_ignore_ascii_case("Mains")
                || ptype.to_lowercase().contains("usb_pd")
                || ptype.to_lowercase().contains("usb_c")
            {
                let online = std::fs::read_to_string(p.join("online"))
                    .ok()
                    .and_then(|s| s.trim().parse::<u8>().ok())
                    .map(|v| v != 0);
                if online == Some(true) || ac_online.is_none() {
                    ac_online = online;
                    let max_v = std::fs::read_to_string(p.join("voltage_now"))
                        .ok()
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .map(|uv| uv / 1_000_000.0);
                    let max_a = std::fs::read_to_string(p.join("current_max"))
                        .ok()
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .map(|ua| ua / 1_000_000.0);
                    ac_label = match (online, max_v, max_a) {
                        (Some(true), Some(v), Some(a)) if v > 1.0 && a > 0.1 => {
                            format!("USB-C PD 已连接 ({:.0}V · 最高 {:.0}W)", v, v * a)
                        }
                        (Some(true), _, _) => "外接电源已连接".to_string(),
                        (Some(false), _, _) => "未接通外接电源".to_string(),
                        _ => String::new(),
                    };
                }
            }
        }
    }

    let power = PowerHardwareSpec {
        battery_present: overview.battery.present,
        battery_model,
        battery_technology: battery_tech,
        status: overview.battery.status.clone(),
        capacity_pct: overview.battery.capacity_pct,
        health_pct: overview.battery.health_pct,
        energy_full_wh: overview.battery.energy_full_wh,
        energy_design_wh: overview.battery.energy_design_wh,
        power_now_w: overview.battery.power_now_w,
        ac_online,
        ac_label,
    };

    let platform_badge = if !env.kernel_version.is_empty() {
        format!("{} · Linux {}", os_pretty, env.kernel_version)
    } else {
        os_pretty
    };

    let mut report = HardwareSpecReport {
        generated_at: Local::now().to_rfc3339(),
        summary_title: device_model,
        platform_badge,
        system,
        cpu,
        gpus,
        memory,
        storage,
        displays,
        network_devices,
        power,
        plain_text_sheet: String::new(),
    };
    report.plain_text_sheet = format_hardware_spec_sheet(&report);
    report
}

/// Collect a complete, privacy-safe hardware configuration sheet without requiring root privileges.
pub fn collect_hardware_spec(telemetry: &TelemetryCollector) -> HardwareSpecReport {
    #[cfg(target_os = "linux")]
    {
        collect_linux_hardware_spec(telemetry)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = telemetry;
        let env = collect_environment_info();
        let mut report = HardwareSpecReport {
            generated_at: Local::now().to_rfc3339(),
            summary_title: format!("{} ({})", env.os_name, env.arch),
            platform_badge: env.os_name.clone(),
            system: SystemBoardSpec {
                device_model: env.os_name.clone(),
                os_pretty: env.os_name,
                arch: env.arch,
                desktop_env: env.desktop_env,
                display_server: "Desktop".into(),
                ..SystemBoardSpec::default()
            },
            cpu: CpuHardwareSpec {
                model: "Non-Linux Preview Host".into(),
                ..CpuHardwareSpec::default()
            },
            ..HardwareSpecReport::default()
        };
        report.plain_text_sheet = format_hardware_spec_sheet(&report);
        report
    }
}

/// Export the formatted hardware spec sheet to `~/Downloads/LinDeck-硬件配置单-YYYYMMDD-HHMMSS.txt`.
pub fn export_hardware_spec_to_file(telemetry: &TelemetryCollector) -> CoreResult<HardwareExportResult> {
    let report = collect_hardware_spec(telemetry);
    let home = resolve_home_dir();
    let downloads = home.join("Downloads");
    let target_dir: PathBuf = if downloads.is_dir() {
        downloads
    } else {
        home
    };

    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let filename = format!("LinDeck-硬件配置单-{}.txt", stamp);
    let out_path = target_dir.join(&filename);
    let bytes = report.plain_text_sheet.as_bytes();
    std::fs::write(&out_path, bytes).map_err(|e| {
        CoreError::Io(std::io::Error::new(
            e.kind(),
            format!("无法保存硬件配置单到 {}: {}", out_path.display(), e),
        ))
    })?;

    Ok(HardwareExportResult {
        path: out_path.to_string_lossy().into_owned(),
        filename,
        bytes_written: bytes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_steam_deck_lcd_and_oled() {
        let (model_lcd, mfr_lcd) = detect_friendly_device_model("Valve", "Jupiter", "Jupiter");
        assert_eq!(model_lcd, "Valve Steam Deck LCD (Jupiter)");
        assert_eq!(mfr_lcd, "Valve");

        let (model_oled, mfr_oled) = detect_friendly_device_model("Valve", "Galileo", "Galileo");
        assert_eq!(model_oled, "Valve Steam Deck OLED (Galileo)");
        assert_eq!(mfr_oled, "Valve");

        let (generic, mfr_gen) =
            detect_friendly_device_model("LENOVO", "82XV", "To be filled by O.E.M.");
        assert_eq!(generic, "LENOVO 82XV");
        assert_eq!(mfr_gen, "LENOVO");
    }

    #[test]
    fn parses_steam_deck_cpuinfo_accurately() {
        let sample = r#"
processor	: 0
vendor_id	: AuthenticAMD
model name	: AMD Custom APU 0932
cpu MHz		: 2800.000
cache size	: 512 KB
physical id	: 0
core id		: 0
cpu cores	: 4
flags		: fpu vme sse4_2 avx avx2 fma aes svm sha_ni

processor	: 1
vendor_id	: AuthenticAMD
model name	: AMD Custom APU 0932
cpu MHz		: 3200.000
cache size	: 512 KB
physical id	: 0
core id		: 0
cpu cores	: 4
flags		: fpu vme sse4_2 avx avx2 fma aes svm sha_ni

processor	: 2
vendor_id	: AuthenticAMD
model name	: AMD Custom APU 0932
cpu MHz		: 3000.000
cache size	: 512 KB
physical id	: 0
core id		: 1
cpu cores	: 4
flags		: fpu vme sse4_2 avx avx2 fma aes svm sha_ni
"#;
        let cpu = parse_cpuinfo_details(sample);
        assert_eq!(cpu.model, "AMD Custom APU 0932");
        assert_eq!(cpu.vendor, "AMD");
        assert_eq!(cpu.physical_cores, 2);
        assert_eq!(cpu.logical_threads, 3);
        assert_eq!(cpu.current_mhz, Some(3000));
        assert!(cpu.isa_highlights.contains(&"AVX2".to_string()));
        assert!(cpu.isa_highlights.contains(&"AES-NI".to_string()));
        assert!(cpu.isa_highlights.contains(&"AMD-V".to_string()));
    }

    #[test]
    fn parses_lspci_mm_and_graphics_stack() {
        let pci = r#"
04:00.0 "VGA compatible controller" "Advanced Micro Devices, Inc. [AMD/ATI]" "Sephiroth [AMD Custom GPU 0405]" -r01 -p00 "Valve" "Device 0100"
03:00.0 "Network controller" "Qualcomm Technologies, Inc" "QCNFA765 Wireless Network Adapter" -r01 "Qualcomm" "Device 0108"
"#;
        let devs = parse_lspci_mm(pci);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].slot, "04:00.0");
        assert_eq!(simplify_vendor_name(&devs[0].vendor), "AMD");
        assert!(devs[0].device.contains("Sephiroth"));
        assert_eq!(simplify_vendor_name(&devs[1].vendor), "Qualcomm");

        let glx = r#"
OpenGL vendor string: AMD
OpenGL renderer string: AMD Custom GPU 0405 (radeonsi, vangogh, LLVM 18.1.8, DRM 3.57, 6.5.0-valve)
OpenGL core profile version string: 4.6 (Core Profile) Mesa 24.1.4
"#;
        let vk = r#"
        apiVersion         = 1.3.289 (4206881)
        deviceName         = AMD Custom GPU 0405 (RADV VANGOGH)
        driverName         = radv
"#;
        let (name, gl, vk_str) = parse_graphics_stack_info(glx, vk);
        assert!(name.contains("RADV VANGOGH"));
        assert!(gl.contains("Mesa 24.1.4"));
        assert_eq!(vk_str, "radv · Vulkan 1.3.289");
    }

    #[test]
    fn parses_kscreen_doctor_with_ansi_escapes() {
        let sample = "\x1b[01;32mOutput: \x1b[0;0m1 eDP-1 some-uuid\n\
            \t\x1b[01;32menabled\x1b[0;0m\n\
            \t\x1b[01;32mconnected\x1b[0;0m\n\
            \tpriority 1\n\
            \tGeometry: 0,0 1280x800\n\
            \tScale: 1\n\
            \tModes:  0:1280x800@90*!  1:1280x800@60\n\
            Output: 2 HDMI-A-1 other-uuid\n\
            \tconnected\n\
            \tpriority 2\n\
            \tScale: 1.25\n\
            \tModes:  0:2560x1440@144.00*!  1:1920x1080@60\n";

        let list = parse_kscreen_doctor_outputs(sample);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "eDP-1");
        assert_eq!(list[0].resolution, "1280×800");
        assert_eq!(list[0].refresh_hz, Some(90.0));
        assert!(list[0].primary);
        assert_eq!(list[1].name, "HDMI-A-1");
        assert_eq!(list[1].resolution, "2560×1440");
        assert_eq!(list[1].refresh_hz, Some(144.0));
        assert_eq!(list[1].scale, Some(1.25));
        assert!(!list[1].primary);
    }

    #[test]
    fn formats_privacy_safe_spec_sheet() {
        let mut rep = HardwareSpecReport {
            summary_title: "Valve Steam Deck OLED (Galileo)".into(),
            system: SystemBoardSpec {
                device_model: "Valve Steam Deck OLED (Galileo)".into(),
                manufacturer: "Valve".into(),
                board_name: "Galileo".into(),
                bios_version: "F7G0112".into(),
                os_pretty: "SteamOS 3.6".into(),
                kernel_version: "6.5.0-valve".into(),
                arch: "x86_64".into(),
                desktop_env: "KDE Plasma".into(),
                display_server: "Wayland".into(),
                ..SystemBoardSpec::default()
            },
            cpu: CpuHardwareSpec {
                model: "AMD Custom APU 0932".into(),
                physical_cores: 4,
                logical_threads: 8,
                max_mhz: Some(3500),
                cache_summary: "L3 4 MB".into(),
                ..CpuHardwareSpec::default()
            },
            memory: MemoryHardwareSpec {
                total_bytes: 16 * 1024 * 1024 * 1024,
                available_bytes: 10 * 1024 * 1024 * 1024,
                ..MemoryHardwareSpec::default()
            },
            ..HardwareSpecReport::default()
        };
        rep.plain_text_sheet = format_hardware_spec_sheet(&rep);
        assert!(rep.plain_text_sheet.contains("Valve Steam Deck OLED (Galileo)"));
        assert!(rep.plain_text_sheet.contains("AMD Custom APU 0932"));
        assert!(rep.plain_text_sheet.contains("4 核 8 线程"));
        assert!(rep.plain_text_sheet.contains("已自动隐藏序列号"));
    }

    #[test]
    fn injects_locale_envs_for_hardware_probes() {
        use std::collections::HashMap;
        use std::ffi::OsStr;

        let ks_cmd = build_hardware_command("kscreen-doctor", &["-o"], true);
        let ks_envs: HashMap<&OsStr, Option<&OsStr>> = ks_cmd.get_envs().collect();
        assert_eq!(ks_envs.get(OsStr::new("LC_ALL")).copied(), Some(Some(OsStr::new("C.UTF-8"))));
        assert_eq!(ks_envs.get(OsStr::new("LANG")).copied(), Some(Some(OsStr::new("C.UTF-8"))));
        assert_eq!(ks_envs.get(OsStr::new("LANGUAGE")).copied(), Some(Some(OsStr::new("C"))));

        let lspci_cmd = build_hardware_command("lspci", &["-mm"], false);
        let lspci_envs: HashMap<&OsStr, Option<&OsStr>> = lspci_cmd.get_envs().collect();
        assert_eq!(lspci_envs.get(OsStr::new("LC_ALL")).copied(), Some(Some(OsStr::new("C"))));
        assert_eq!(lspci_envs.get(OsStr::new("LANG")).copied(), Some(Some(OsStr::new("C"))));
    }
}
