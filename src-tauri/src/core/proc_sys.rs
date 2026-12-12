#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuTimes {
    pub fn total(&self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    pub fn idle_total(&self) -> u64 {
        self.idle.saturating_add(self.iowait)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CpuInfo {
    pub model: String,
    pub cores: usize,
    pub usage_pct: f64,
    pub load_1m: f64,
    pub load_5m: f64,
    pub load_15m: f64,
    pub uptime_secs: u64,
}

impl Default for CpuInfo {
    fn default() -> Self {
        Self {
            model: "Unknown CPU".into(),
            cores: 0,
            usage_pct: 0.0,
            load_1m: 0.0,
            load_5m: 0.0,
            load_15m: 0.0,
            uptime_secs: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub usage_pct: f64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

impl Default for MemoryInfo {
    fn default() -> Self {
        Self {
            total_bytes: 0,
            available_bytes: 0,
            used_bytes: 0,
            usage_pct: 0.0,
            swap_total_bytes: 0,
            swap_used_bytes: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HwmonSensorItem {
    pub chip: String,
    pub label: String,
    pub kind: String, // "temp" | "fan" | "power"
    pub value: f64,
    pub unit: String,
}

impl Default for HwmonSensorItem {
    fn default() -> Self {
        Self {
            chip: String::new(),
            label: String::new(),
            kind: "temp".into(),
            value: 0.0,
            unit: "°C".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HwmonTelemetry {
    pub apu_temp_c: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub fan_rpm: Option<u32>,
    pub apu_power_w: Option<f64>,
    pub sensors: Vec<HwmonSensorItem>,
}

#[derive(Debug, Clone)]
pub struct HwmonRawChip {
    pub name: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BatteryInfo {
    pub present: bool,
    pub name: String,
    pub status: String,
    pub capacity_pct: Option<f64>,
    pub health_pct: Option<f64>,
    pub power_now_w: Option<f64>,
    pub energy_now_wh: Option<f64>,
    pub energy_full_wh: Option<f64>,
    pub energy_design_wh: Option<f64>,
    pub cycle_count: Option<u32>,
    pub charge_limit_pct: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MountUsage {
    pub device: String,
    pub mount_point: String,
    pub fs_type: String,
    /// "root" | "home" | "microsd" | "external"
    pub kind: String,
    pub label: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub usage_pct: f64,
    pub read_only: bool,
}

impl Default for MountUsage {
    fn default() -> Self {
        Self {
            device: String::new(),
            mount_point: String::new(),
            fs_type: String::new(),
            kind: "external".into(),
            label: String::new(),
            total_bytes: 0,
            used_bytes: 0,
            available_bytes: 0,
            usage_pct: 0.0,
            read_only: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockDeviceInfo {
    pub name: String,
    pub model: String,
    pub size_bytes: u64,
    pub transport: String,
    pub removable: bool,
    pub rotational: bool,
    pub media_kind: String, // "nvme" | "microsd" | "ssd" | "hdd" | "usb" | "disk"
    pub mount_points: Vec<String>,
}

impl Default for BlockDeviceInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            model: String::new(),
            size_bytes: 0,
            transport: String::new(),
            removable: false,
            rotational: false,
            media_kind: "disk".into(),
            mount_points: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OverviewSnapshot {
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub hwmon: HwmonTelemetry,
    pub battery: BatteryInfo,
    pub mounts: Vec<MountUsage>,
}

/// Parse aggregate CPU times and core count from `/proc/stat`.
pub fn parse_proc_stat(content: &str) -> (CpuTimes, usize) {
    let mut agg = CpuTimes::default();
    let mut cores = 0usize;

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(tag) = parts.next() else {
            continue;
        };
        if tag == "cpu" {
            let nums: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
            if nums.len() >= 4 {
                agg.user = nums[0];
                agg.nice = nums[1];
                agg.system = nums[2];
                agg.idle = nums[3];
                agg.iowait = *nums.get(4).unwrap_or(&0);
                agg.irq = *nums.get(5).unwrap_or(&0);
                agg.softirq = *nums.get(6).unwrap_or(&0);
                agg.steal = *nums.get(7).unwrap_or(&0);
            }
        } else if tag.starts_with("cpu") && tag[3..].chars().all(|c| c.is_ascii_digit()) {
            cores += 1;
        }
    }

    (agg, cores)
}

pub fn compute_cpu_usage(prev: CpuTimes, curr: CpuTimes) -> f64 {
    let total_delta = curr.total().saturating_sub(prev.total());
    if total_delta == 0 {
        return 0.0;
    }
    let idle_delta = curr.idle_total().saturating_sub(prev.idle_total());
    let active = total_delta.saturating_sub(idle_delta);
    ((active as f64 / total_delta as f64) * 100.0).clamp(0.0, 100.0)
}

pub fn parse_loadavg(content: &str) -> (f64, f64, f64) {
    let mut parts = content.split_whitespace();
    let l1 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let l5 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let l15 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    (l1, l5, l15)
}

pub fn parse_uptime(content: &str) -> u64 {
    content
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0)
}

pub fn parse_cpu_model(content: &str) -> String {
    for line in content.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("model name") {
                let model = v.trim();
                if !model.is_empty() {
                    return model.to_string();
                }
            }
        }
    }
    "Linux x86_64 CPU".to_string()
}

/// Parse `/proc/meminfo` into bytes.
pub fn parse_proc_meminfo(content: &str) -> MemoryInfo {
    let mut kv = BTreeMap::<String, u64>::new();
    for line in content.lines() {
        let Some((k, rest)) = line.split_once(':') else {
            continue;
        };
        let val_kb = rest
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        kv.insert(k.trim().to_string(), val_kb.saturating_mul(1024));
    }

    let total = *kv.get("MemTotal").unwrap_or(&0);
    let available = kv.get("MemAvailable").copied().unwrap_or_else(|| {
        kv.get("MemFree")
            .copied()
            .unwrap_or(0)
            .saturating_add(*kv.get("Buffers").unwrap_or(&0))
            .saturating_add(*kv.get("Cached").unwrap_or(&0))
    });
    let used = total.saturating_sub(available);
    let usage_pct = if total > 0 {
        ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let swap_total = *kv.get("SwapTotal").unwrap_or(&0);
    let swap_free = *kv.get("SwapFree").unwrap_or(&0);
    let swap_used = swap_total.saturating_sub(swap_free);

    MemoryInfo {
        total_bytes: total,
        available_bytes: available,
        used_bytes: used,
        usage_pct,
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_used,
    }
}

/// Parse collected `/sys/class/hwmon/hwmon*` chip snapshots into Steam Deck / desktop telemetry.
pub fn parse_hwmon_chips(chips: &[HwmonRawChip]) -> HwmonTelemetry {
    let mut out = HwmonTelemetry::default();

    for chip in chips {
        let chip_lower = chip.name.trim().to_lowercase();

        for (fname, raw_val) in &chip.files {
            let trimmed = raw_val.trim();
            if let Some(prefix) = fname.strip_suffix("_input") {
                if prefix.starts_with("temp") {
                    if let Ok(milli_c) = trimmed.parse::<i64>() {
                        let temp_c = (milli_c as f64) / 1000.0;
                        if (-20.0..=150.0).contains(&temp_c) {
                            let label = chip
                                .files
                                .get(&format!("{}_label", prefix))
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| prefix.to_string());
                            let label_lower = label.to_lowercase();

                            out.sensors.push(HwmonSensorItem {
                                chip: chip.name.clone(),
                                label: label.clone(),
                                kind: "temp".into(),
                                value: (temp_c * 10.0).round() / 10.0,
                                unit: "°C".into(),
                            });

                            if chip_lower == "amdgpu" {
                                if out.gpu_temp_c.is_none() || label_lower.contains("edge") {
                                    out.gpu_temp_c = Some((temp_c * 10.0).round() / 10.0);
                                }
                            } else if matches!(
                                chip_lower.as_str(),
                                "k10temp" | "zenpower" | "coretemp" | "cpu_thermal"
                            ) {
                                if out.cpu_temp_c.is_none()
                                    || label_lower.contains("tctl")
                                    || label_lower.contains("package")
                                {
                                    out.cpu_temp_c = Some((temp_c * 10.0).round() / 10.0);
                                }
                            } else if (chip_lower.contains("jupiter")
                                || chip_lower.contains("galileo")
                                || chip_lower.contains("steamdeck"))
                                && label_lower.contains("apu")
                            {
                                out.apu_temp_c = Some((temp_c * 10.0).round() / 10.0);
                            }
                        }
                    }
                } else if prefix.starts_with("fan") {
                    if let Ok(rpm) = trimmed.parse::<u32>() {
                        let label = chip
                            .files
                            .get(&format!("{}_label", prefix))
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| prefix.to_string());
                        out.sensors.push(HwmonSensorItem {
                            chip: chip.name.clone(),
                            label,
                            kind: "fan".into(),
                            value: rpm as f64,
                            unit: "RPM".into(),
                        });
                        // Prefer Steam Deck jupiter/galileo/steamdeck fan over generic fans
                        let is_deck_fan = chip_lower.contains("jupiter")
                            || chip_lower.contains("galileo")
                            || chip_lower.contains("steamdeck");
                        if out.fan_rpm.is_none() || is_deck_fan {
                            out.fan_rpm = Some(rpm);
                        }
                    }
                } else if prefix.starts_with("power") {
                    if let Ok(micro_w) = trimmed.parse::<u64>() {
                        let watts = ((micro_w as f64) / 1_000_000.0 * 10.0).round() / 10.0;
                        let label = chip
                            .files
                            .get(&format!("{}_label", prefix))
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| prefix.to_string());
                        out.sensors.push(HwmonSensorItem {
                            chip: chip.name.clone(),
                            label,
                            kind: "power".into(),
                            value: watts,
                            unit: "W".into(),
                        });
                        if out.apu_power_w.is_none() || chip_lower == "amdgpu" {
                            out.apu_power_w = Some(watts);
                        }
                    }
                }
            } else if let Some(prefix) = fname.strip_suffix("_average") {
                if prefix.starts_with("power") {
                    if let Ok(micro_w) = trimmed.parse::<u64>() {
                        let watts = ((micro_w as f64) / 1_000_000.0 * 10.0).round() / 10.0;
                        let label = chip
                            .files
                            .get(&format!("{}_label", prefix))
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| format!("{} avg", prefix));
                        out.sensors.push(HwmonSensorItem {
                            chip: chip.name.clone(),
                            label,
                            kind: "power".into(),
                            value: watts,
                            unit: "W".into(),
                        });
                        if chip_lower == "amdgpu" || out.apu_power_w.is_none() {
                            out.apu_power_w = Some(watts);
                        }
                    }
                }
            }
        }
    }

    if out.apu_temp_c.is_none() {
        out.apu_temp_c = out.cpu_temp_c.or(out.gpu_temp_c);
    }

    out
}

/// Parse `/sys/class/power_supply/BAT*` key-value files (supports both `energy_*` and `charge_*` kernels).
pub fn parse_battery_sysfs(name: &str, files: &BTreeMap<String, String>) -> BatteryInfo {
    let read_u64 = |k: &str| -> Option<u64> {
        files.get(k).and_then(|s| s.trim().parse::<u64>().ok())
    };
    let read_i64 = |k: &str| -> Option<i64> {
        files.get(k).and_then(|s| s.trim().parse::<i64>().ok())
    };

    let present = read_u64("present").map(|v| v != 0).unwrap_or(true);
    let status = files
        .get("status")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown".into());

    let capacity_pct = read_u64("capacity").map(|v| (v.min(100)) as f64);

    // Voltage in volts (microvolts -> V), fallback to nominal 7.7V for Steam Deck 2S pack if missing
    let voltage_v = read_u64("voltage_now")
        .or_else(|| read_u64("voltage_min_design"))
        .map(|uv| uv as f64 / 1_000_000.0)
        .filter(|v| *v > 1.0);

    let (energy_now_wh, energy_full_wh, energy_design_wh) =
        if let (Some(e_full), Some(e_design)) =
            (read_u64("energy_full"), read_u64("energy_full_design"))
        {
            let e_now = read_u64("energy_now").map(|u| u as f64 / 1_000_000.0);
            (
                e_now,
                Some(e_full as f64 / 1_000_000.0),
                Some(e_design as f64 / 1_000_000.0),
            )
        } else if let (Some(c_full), Some(c_design)) =
            (read_u64("charge_full"), read_u64("charge_full_design"))
        {
            let v = voltage_v.unwrap_or(7.7);
            let c_now = read_u64("charge_now").map(|ua| (ua as f64 / 1_000_000.0) * v);
            (
                c_now,
                Some((c_full as f64 / 1_000_000.0) * v),
                Some((c_design as f64 / 1_000_000.0) * v),
            )
        } else {
            (None, None, None)
        };

    let health_pct = match (energy_full_wh, energy_design_wh) {
        (Some(full), Some(design)) if design > 0.0 => {
            Some((((full / design) * 100.0).clamp(0.0, 120.0) * 10.0).round() / 10.0)
        }
        _ => None,
    };

    let power_now_w = read_i64("power_now")
        .map(|uw| (uw.unsigned_abs() as f64 / 1_000_000.0 * 10.0).round() / 10.0)
        .or_else(|| {
            let cur = read_i64("current_now")?;
            let v = voltage_v?;
            Some((((cur.unsigned_abs() as f64 / 1_000_000.0) * v) * 10.0).round() / 10.0)
        });

    // Steam Deck EC firmware stubs `cycle_count` to literal 0; treat 0 as unavailable.
    let cycle_count = read_u64("cycle_count")
        .filter(|&v| v > 0)
        .map(|v| v as u32);
    let charge_limit_pct = read_u64("charge_control_end_threshold")
        .filter(|v| *v <= 100)
        .map(|v| v as u8);

    BatteryInfo {
        present,
        name: name.to_string(),
        status,
        capacity_pct,
        health_pct,
        power_now_w,
        energy_now_wh: energy_now_wh.map(|v| (v * 10.0).round() / 10.0),
        energy_full_wh: energy_full_wh.map(|v| (v * 10.0).round() / 10.0),
        energy_design_wh: energy_design_wh.map(|v| (v * 10.0).round() / 10.0),
        cycle_count,
        charge_limit_pct,
    }
}

/// Returns true if a `/sys/class/power_supply/*` entry represents a real system battery
/// (`type == "Battery"` and `scope != "Device"`, filtering out Bluetooth/HID peripherals).
pub fn is_system_battery_sysfs(supply_type: Option<&str>, scope: Option<&str>) -> bool {
    let is_battery = supply_type
        .map(|s| s.trim().eq_ignore_ascii_case("battery"))
        .unwrap_or(false);
    if !is_battery {
        return false;
    }
    let is_device_scope = scope
        .map(|s| s.trim().eq_ignore_ascii_case("device"))
        .unwrap_or(false);
    !is_device_scope
}

/// Unescape octal sequences (`\040` space, etc.) found in `/proc/mounts`.
fn unescape_proc_mount_path(raw: &str) -> String {
    raw.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

/// Parse `/proc/mounts` keeping physical / SteamOS user mounts (`/`, `/home`, `/run/media/*`, `/mnt/*`, `/media/*`).
pub fn parse_proc_mounts(content: &str) -> Vec<MountUsage> {
    const IGNORED_FS: &[&str] = &[
        "proc",
        "sysfs",
        "devtmpfs",
        "devpts",
        "tmpfs",
        "cgroup",
        "cgroup2",
        "pstore",
        "securityfs",
        "debugfs",
        "tracefs",
        "hugetlbfs",
        "mqueue",
        "configfs",
        "fusectl",
        "fuse.portal",
        "fuse.gvfsd-fuse",
        "fuse.AppImage",
        "squashfs",
        "overlay",
        "autofs",
        "efivarfs",
        "ramfs",
        "nsfs",
        "bpf",
    ];

    let mut seen_mounts = std::collections::HashSet::new();
    let mut out = Vec::new();

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(raw_mp), Some(fs_type), Some(opts)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };

        if IGNORED_FS.contains(&fs_type) || fs_type.starts_with("fuse.portal") {
            continue;
        }
        if !dev.starts_with("/dev/") {
            continue;
        }

        let mp = unescape_proc_mount_path(raw_mp);
        let interesting = mp == "/"
            || mp == "/home"
            || mp.starts_with("/run/media/")
            || mp.starts_with("/media/")
            || mp.starts_with("/mnt/");
        if !interesting {
            continue;
        }
        if !seen_mounts.insert(mp.clone()) {
            continue;
        }

        let (kind, label) = if mp == "/" {
            ("root".to_string(), "系统根分区 (/)".to_string())
        } else if mp == "/home" {
            ("home".to_string(), "主目录分区 (/home)".to_string())
        } else if mp.starts_with("/run/media/") || dev.contains("mmcblk") {
            let tail = mp.rsplit('/').next().unwrap_or("microSD");
            ("microsd".to_string(), format!("microSD / 外置卡 ({})", tail))
        } else {
            let tail = mp.rsplit('/').next().unwrap_or("外置卷");
            ("external".to_string(), format!("外置挂载 ({})", tail))
        };

        let read_only = opts.split(',').any(|o| o == "ro");

        out.push(MountUsage {
            device: dev.to_string(),
            mount_point: mp,
            fs_type: fs_type.to_string(),
            kind,
            label,
            total_bytes: 0,
            used_bytes: 0,
            available_bytes: 0,
            usage_pct: 0.0,
            read_only,
        });
    }

    // Prioritize /home, microSD, external, then /
    out.sort_by_key(|m| match m.kind.as_str() {
        "home" => 0,
        "microsd" => 1,
        "external" => 2,
        "root" => 3,
        _ => 4,
    });
    out
}

/// Parse `lsblk -J -b -o NAME,MODEL,SIZE,TYPE,TRAN,ROTA,MOUNTPOINT,RM` output.
pub fn parse_lsblk_json(json_str: &str) -> Vec<BlockDeviceInfo> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(devs) = val.get("blockdevices").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    fn collect_mounts(node: &serde_json::Value, out: &mut Vec<String>) {
        if let Some(mp) = node.get("mountpoint").and_then(|v| v.as_str()) {
            if !mp.trim().is_empty() && mp != "[SWAP]" {
                out.push(mp.to_string());
            }
        }
        if let Some(mps) = node.get("mountpoints").and_then(|v| v.as_array()) {
            for item in mps {
                if let Some(mp) = item.as_str() {
                    if !mp.trim().is_empty() && mp != "[SWAP]" && !out.contains(&mp.to_string()) {
                        out.push(mp.to_string());
                    }
                }
            }
        }
        if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
            for ch in children {
                collect_mounts(ch, out);
            }
        }
    }

    let mut result = Vec::new();
    for dev in devs {
        let dtype = dev.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if dtype != "disk" {
            continue;
        }
        let name = dev
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if name.starts_with("zram") || name.starts_with("loop") {
            continue;
        }
        let model = dev
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let size_bytes = match dev.get("size") {
            Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0),
            Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
            _ => 0,
        };
        let transport = dev
            .get("tran")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let removable = match dev.get("rm") {
            Some(serde_json::Value::Bool(b)) => *b,
            Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
            Some(serde_json::Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
            _ => false,
        };
        let rotational = match dev.get("rota") {
            Some(serde_json::Value::Bool(b)) => *b,
            Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
            Some(serde_json::Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
            _ => false,
        };

        let media_kind = if name.starts_with("nvme") || transport == "nvme" {
            "nvme"
        } else if name.starts_with("mmcblk") || transport == "mmc" {
            "microsd"
        } else if transport == "usb" {
            "usb"
        } else if rotational {
            "hdd"
        } else {
            "ssd"
        }
        .to_string();

        let mut mount_points = Vec::new();
        collect_mounts(dev, &mut mount_points);

        result.push(BlockDeviceInfo {
            name,
            model: if model.is_empty() {
                "Block Device".into()
            } else {
                model
            },
            size_bytes,
            transport,
            removable,
            rotational,
            media_kind,
            mount_points,
        });
    }

    result
}

/// Raw snapshot of one `/sys/block/<name>` directory for pure-Rust fallback parsing.
#[derive(Debug, Clone, Default)]
pub struct SysBlockRawEntry {
    pub name: String,
    pub sectors: u64,
    pub model: String,
    pub removable: bool,
    pub rotational: bool,
    pub sysfs_path_hint: String,
}

fn is_partition_of_block_device(disk: &str, dev_leaf: &str) -> bool {
    if dev_leaf == disk {
        return true;
    }
    let Some(suffix) = dev_leaf.strip_prefix(disk) else {
        return false;
    };
    if suffix.is_empty() {
        return false;
    }
    if disk.chars().last().is_some_and(|c| c.is_ascii_digit()) {
        suffix
            .strip_prefix('p')
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    } else {
        suffix.chars().all(|c| c.is_ascii_digit())
    }
}

/// Pure-Rust `/sys/block` fallback parser converting sysfs block entries + mount table
/// into `BlockDeviceInfo`, ensuring NVMe & microSD (`mmcblk*`) always appear even if `lsblk` fails.
pub fn parse_sys_block_entries(
    entries: &[SysBlockRawEntry],
    mounts: &[MountUsage],
) -> Vec<BlockDeviceInfo> {
    let mut out = Vec::new();
    for entry in entries {
        let name = entry.name.trim();
        let is_mmc_subdev =
            name.starts_with("mmcblk") && (name.contains("boot") || name.contains("rpmb"));
        if name.is_empty()
            || name.starts_with("loop")
            || name.starts_with("zram")
            || name.starts_with("ram")
            || name.starts_with("dm-")
            || name.starts_with("md")
            || name.starts_with("sr")
            || name.starts_with("fd")
            || is_mmc_subdev
        {
            continue;
        }

        let size_bytes = entry.sectors.saturating_mul(512);
        if size_bytes == 0 {
            continue;
        }

        let path_lower = entry.sysfs_path_hint.to_lowercase();
        let transport = if name.starts_with("nvme") {
            "nvme"
        } else if name.starts_with("mmcblk") {
            "mmc"
        } else if path_lower.contains("/usb") {
            "usb"
        } else if path_lower.contains("/ata") {
            "sata"
        } else {
            ""
        }
        .to_string();

        let media_kind = if name.starts_with("nvme") || transport == "nvme" {
            "nvme"
        } else if name.starts_with("mmcblk") || transport == "mmc" {
            "microsd"
        } else if transport == "usb" {
            "usb"
        } else if entry.rotational {
            "hdd"
        } else {
            "ssd"
        }
        .to_string();

        let mut mount_points = Vec::new();
        for m in mounts {
            let Some(dev_leaf) = m.device.strip_prefix("/dev/") else {
                continue;
            };
            if is_partition_of_block_device(name, dev_leaf)
                && !m.mount_point.is_empty()
                && !mount_points.contains(&m.mount_point)
            {
                mount_points.push(m.mount_point.clone());
            }
        }

        let model_trimmed = entry.model.trim();
        let model = if model_trimmed.is_empty() {
            match media_kind.as_str() {
                "nvme" => "NVMe SSD".into(),
                "microsd" => "microSD Card".into(),
                "usb" => "USB Storage".into(),
                _ => "Block Device".into(),
            }
        } else {
            model_trimmed.to_string()
        };

        out.push(BlockDeviceInfo {
            name: name.to_string(),
            model,
            size_bytes,
            transport,
            removable: entry.removable || media_kind == "microsd",
            rotational: entry.rotational,
            media_kind,
            mount_points,
        });
    }

    out.sort_by(|a, b| {
        let rank = |k: &str| match k {
            "nvme" => 0,
            "microsd" => 1,
            "ssd" => 2,
            "usb" => 3,
            "hdd" => 4,
            _ => 5,
        };
        rank(&a.media_kind)
            .cmp(&rank(&b.media_kind))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub struct TelemetryCollector {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    prev_cpu: Mutex<Option<CpuTimes>>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    cached_cpu_model: Mutex<Option<String>>,
}

impl Default for TelemetryCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryCollector {
    pub fn new() -> Self {
        Self {
            prev_cpu: Mutex::new(None),
            cached_cpu_model: Mutex::new(None),
        }
    }

    pub fn collect_overview(&self) -> OverviewSnapshot {
        #[cfg(target_os = "linux")]
        {
            self.collect_linux_overview()
        }
        #[cfg(not(target_os = "linux"))]
        {
            OverviewSnapshot::default()
        }
    }

    pub fn collect_mounts(&self) -> Vec<MountUsage> {
        #[cfg(target_os = "linux")]
        {
            collect_linux_mounts()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }

    pub fn collect_block_devices(&self) -> Vec<BlockDeviceInfo> {
        #[cfg(target_os = "linux")]
        {
            collect_linux_block_devices()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }

    #[cfg(target_os = "linux")]
    fn collect_linux_overview(&self) -> OverviewSnapshot {
        let model = {
            let mut guard = self.cached_cpu_model.lock();
            if let Some(ref m) = *guard {
                m.clone()
            } else {
                let parsed = std::fs::read_to_string("/proc/cpuinfo")
                    .map(|c| parse_cpu_model(&c))
                    .unwrap_or_else(|_| "Linux CPU".into());
                *guard = Some(parsed.clone());
                parsed
            }
        };

        let (curr_cpu, cores) = std::fs::read_to_string("/proc/stat")
            .map(|c| parse_proc_stat(&c))
            .unwrap_or_default();

        let usage_pct = {
            let mut prev = self.prev_cpu.lock();
            let pct = prev
                .map(|p| compute_cpu_usage(p, curr_cpu))
                .unwrap_or(0.0);
            *prev = Some(curr_cpu);
            (pct * 10.0).round() / 10.0
        };

        let (load_1m, load_5m, load_15m) = std::fs::read_to_string("/proc/loadavg")
            .map(|c| parse_loadavg(&c))
            .unwrap_or((0.0, 0.0, 0.0));
        let uptime_secs = std::fs::read_to_string("/proc/uptime")
            .map(|c| parse_uptime(&c))
            .unwrap_or(0);

        let memory = std::fs::read_to_string("/proc/meminfo")
            .map(|c| parse_proc_meminfo(&c))
            .unwrap_or_default();

        let hwmon = collect_linux_hwmon();
        let battery = collect_linux_battery();
        let mounts = collect_linux_mounts();

        OverviewSnapshot {
            cpu: CpuInfo {
                model,
                cores,
                usage_pct,
                load_1m,
                load_5m,
                load_15m,
                uptime_secs,
            },
            memory,
            hwmon,
            battery,
            mounts,
        }
    }
}

#[cfg(target_os = "linux")]
fn collect_linux_hwmon() -> HwmonTelemetry {
    let mut chips = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/hwmon") else {
        return HwmonTelemetry::default();
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = std::fs::read_to_string(dir.join("name"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let mut files = BTreeMap::new();
        if let Ok(inner) = std::fs::read_dir(&dir) {
            for f in inner.flatten() {
                let fname = f.file_name().to_string_lossy().into_owned();
                let wanted = fname.ends_with("_input")
                    || fname.ends_with("_average")
                    || fname.ends_with("_label");
                if wanted {
                    if let Ok(val) = std::fs::read_to_string(f.path()) {
                        files.insert(fname, val);
                    }
                }
            }
        }
        chips.push(HwmonRawChip { name, files });
    }
    parse_hwmon_chips(&chips)
}

#[cfg(target_os = "linux")]
fn collect_linux_battery() -> BatteryInfo {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return BatteryInfo::default();
    };
    let mut candidates: Vec<(String, std::path::PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let supply_type = std::fs::read_to_string(dir.join("type")).ok();
        let scope = std::fs::read_to_string(dir.join("scope")).ok();
        if !is_system_battery_sysfs(supply_type.as_deref(), scope.as_deref()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        candidates.push((name, dir));
    }

    // Prefer standard BAT* entries first, then deterministic alphabetical order
    candidates.sort_by(|a, b| {
        let a_bat = a.0.starts_with("BAT");
        let b_bat = b.0.starts_with("BAT");
        b_bat.cmp(&a_bat).then_with(|| a.0.cmp(&b.0))
    });

    let keys = [
        "present",
        "status",
        "capacity",
        "energy_now",
        "energy_full",
        "energy_full_design",
        "charge_now",
        "charge_full",
        "charge_full_design",
        "voltage_now",
        "voltage_min_design",
        "power_now",
        "current_now",
        "cycle_count",
        "charge_control_end_threshold",
    ];

    for (name, dir) in candidates {
        let mut files = BTreeMap::new();
        for k in keys {
            if let Ok(v) = std::fs::read_to_string(dir.join(k)) {
                files.insert(k.to_string(), v);
            }
        }
        let info = parse_battery_sysfs(&name, &files);
        if info.present {
            return info;
        }
    }
    BatteryInfo::default()
}

#[cfg(target_os = "linux")]
fn collect_linux_mounts() -> Vec<MountUsage> {
    let mut mounts = std::fs::read_to_string("/proc/mounts")
        .map(|c| parse_proc_mounts(&c))
        .unwrap_or_default();

    for m in &mut mounts {
        if let Some((total, avail)) = statvfs_bytes(&m.mount_point) {
            let used = total.saturating_sub(avail);
            m.total_bytes = total;
            m.available_bytes = avail;
            m.used_bytes = used;
            m.usage_pct = if total > 0 {
                (((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) * 10.0).round() / 10.0
            } else {
                0.0
            };
        }
    }
    mounts
}

#[cfg(target_os = "linux")]
fn statvfs_bytes(path: &str) -> Option<(u64, u64)> {
    use std::ffi::CString;
    let cpath = CString::new(path).ok()?;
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
    let total = (buf.f_blocks as u64).saturating_mul(frsize);
    let avail = (buf.f_bavail as u64).saturating_mul(frsize);
    Some((total, avail))
}

#[cfg(target_os = "linux")]
fn collect_linux_block_devices() -> Vec<BlockDeviceInfo> {
    if let Ok(out) = host_command("lsblk")
        .args([
            "-J",
            "-b",
            "-o",
            "NAME,MODEL,SIZE,TYPE,TRAN,ROTA,MOUNTPOINT,RM",
        ])
        .output()
    {
        if out.status.success() {
            let parsed = parse_lsblk_json(&String::from_utf8_lossy(&out.stdout));
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    collect_linux_sys_block_fallback()
}

#[cfg(target_os = "linux")]
fn collect_linux_sys_block_fallback() -> Vec<BlockDeviceInfo> {
    let Ok(entries) = std::fs::read_dir("/sys/block") else {
        return Vec::new();
    };
    let mounts = std::fs::read_to_string("/proc/mounts")
        .map(|c| parse_proc_mounts(&c))
        .unwrap_or_default();

    let mut raw = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let dir = entry.path();
        let sectors = std::fs::read_to_string(dir.join("size"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let removable = std::fs::read_to_string(dir.join("removable"))
            .ok()
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        let rotational = std::fs::read_to_string(dir.join("queue/rotational"))
            .ok()
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        let model = std::fs::read_to_string(dir.join("device/model"))
            .or_else(|_| std::fs::read_to_string(dir.join("device/name")))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let sysfs_path_hint = std::fs::canonicalize(&dir)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        raw.push(SysBlockRawEntry {
            name,
            sectors,
            model,
            removable,
            rotational,
            sysfs_path_hint,
        });
    }
    parse_sys_block_entries(&raw, &mounts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_computes_usage() {
        let s1 = "cpu  1000 0 500 8000 500 0 0 0 0 0\ncpu0 250 0 125 2000 125 0 0 0\ncpu1 250 0 125 2000 125 0 0 0\n";
        let s2 = "cpu  1200 0 600 8500 500 0 0 0 0 0\ncpu0 300 0 150 2125 125 0 0 0\ncpu1 300 0 150 2125 125 0 0 0\n";
        let (t1, c1) = parse_proc_stat(s1);
        let (t2, c2) = parse_proc_stat(s2);
        assert_eq!(c1, 2);
        assert_eq!(c2, 2);
        // active delta = 300, total delta = 800 -> 37.5%
        let pct = compute_cpu_usage(t1, t2);
        assert!((pct - 37.5).abs() < 0.01);
    }

    #[test]
    fn parses_proc_meminfo_steam_deck_16g() {
        let mem = r#"
MemTotal:       15104000 kB
MemFree:         2048000 kB
MemAvailable:    9062400 kB
Buffers:          512000 kB
Cached:          4096000 kB
SwapTotal:       1048576 kB
SwapFree:         524288 kB
"#;
        let info = parse_proc_meminfo(mem);
        assert_eq!(info.total_bytes, 15_104_000 * 1024);
        assert_eq!(info.available_bytes, 9_062_400 * 1024);
        assert!((info.usage_pct - 40.0).abs() < 0.1);
        assert_eq!(info.swap_used_bytes, 524_288 * 1024);
    }

    #[test]
    fn parses_steam_deck_hwmon_and_battery() {
        let mut amd_files = BTreeMap::new();
        amd_files.insert("temp1_label".into(), "edge\n".into());
        amd_files.insert("temp1_input".into(), "58000\n".into());
        amd_files.insert("power1_average".into(), "11400000\n".into());

        let mut deck_files = BTreeMap::new();
        deck_files.insert("fan1_input".into(), "3120\n".into());
        deck_files.insert("temp1_label".into(), "APU\n".into());
        deck_files.insert("temp1_input".into(), "61500\n".into());

        let hw = parse_hwmon_chips(&[
            HwmonRawChip {
                name: "amdgpu".into(),
                files: amd_files,
            },
            HwmonRawChip {
                name: "jupiter".into(),
                files: deck_files,
            },
        ]);
        assert_eq!(hw.apu_temp_c, Some(61.5));
        assert_eq!(hw.gpu_temp_c, Some(58.0));
        assert_eq!(hw.fan_rpm, Some(3120));
        assert_eq!(hw.apu_power_w, Some(11.4));

        let mut bat = BTreeMap::new();
        bat.insert("present".into(), "1".into());
        bat.insert("status".into(), "Discharging".into());
        bat.insert("capacity".into(), "82".into());
        bat.insert("charge_now".into(), "4400000".into());
        bat.insert("charge_full".into(), "5120000".into());
        bat.insert("charge_full_design".into(), "5338000".into());
        bat.insert("voltage_now".into(), "7900000".into());
        bat.insert("current_now".into(), "1500000".into());
        bat.insert("cycle_count".into(), "47".into());
        bat.insert("charge_control_end_threshold".into(), "80".into());

        let b = parse_battery_sysfs("BAT1", &bat);
        assert!(b.present);
        assert_eq!(b.capacity_pct, Some(82.0));
        assert_eq!(b.cycle_count, Some(47));
        assert_eq!(b.charge_limit_pct, Some(80));
        assert!(b.health_pct.unwrap() > 95.0 && b.health_pct.unwrap() < 96.5);
        assert!(b.power_now_w.unwrap() > 11.5 && b.power_now_w.unwrap() < 12.2);

        // Steam Deck EC firmware stubs cycle_count=0 -> must be treated as None
        bat.insert("cycle_count".into(), "0".into());
        let b_zero = parse_battery_sysfs("BAT1", &bat);
        assert_eq!(b_zero.cycle_count, None);

        // System battery filter ignores Bluetooth/HID peripheral batteries & AC adapters
        assert!(is_system_battery_sysfs(Some("Battery\n"), None));
        assert!(is_system_battery_sysfs(Some("Battery\n"), Some("System\n")));
        assert!(!is_system_battery_sysfs(Some("Battery\n"), Some("Device\n")));
        assert!(!is_system_battery_sysfs(Some("Mains\n"), None));
        assert!(!is_system_battery_sysfs(Some("USB\n"), None));
    }

    #[test]
    fn parses_proc_mounts_and_lsblk_json() {
        let mounts_txt = r#"
/dev/nvme0n1p5 / btrfs ro,relatime 0 0
/dev/nvme0n1p8 /home ext4 rw,noatime 0 0
/dev/mmcblk0p1 /run/media/mmcblk0p1 ext4 rw,noatime 0 0
tmpfs /run tmpfs rw,nosuid,nodev 0 0
"#;
        let mounts = parse_proc_mounts(mounts_txt);
        assert_eq!(mounts.len(), 3);
        assert_eq!(mounts[0].kind, "home");
        assert_eq!(mounts[1].kind, "microsd");
        assert_eq!(mounts[2].kind, "root");
        assert!(mounts[2].read_only);

        let lsblk = r#"{
          "blockdevices": [
            {
              "name": "nvme0n1",
              "model": "Kingston OM3PDP3512B-A01",
              "size": 512110190592,
              "type": "disk",
              "tran": "nvme",
              "rota": false,
              "rm": false,
              "children": [
                {"name": "nvme0n1p8", "mountpoint": "/home"}
              ]
            },
            {
              "name": "mmcblk0",
              "model": "SN512",
              "size": 512110190592,
              "type": "disk",
              "tran": "mmc",
              "rota": false,
              "rm": true,
              "children": [
                {"name": "mmcblk0p1", "mountpoint": "/run/media/mmcblk0p1"}
              ]
            }
          ]
        }"#;
        let blocks = parse_lsblk_json(lsblk);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].media_kind, "nvme");
        assert_eq!(blocks[1].media_kind, "microsd");
        assert_eq!(blocks[1].mount_points, vec!["/run/media/mmcblk0p1"]);

        // Pure-Rust /sys/block fallback produces accurate NVMe + microSD even when lsblk fails
        let sys_entries = vec![
            SysBlockRawEntry {
                name: "loop0".into(),
                sectors: 1024,
                ..Default::default()
            },
            SysBlockRawEntry {
                name: "zram0".into(),
                sectors: 2048,
                ..Default::default()
            },
            SysBlockRawEntry {
                name: "mmcblk0boot0".into(),
                sectors: 8192,
                ..Default::default()
            },
            SysBlockRawEntry {
                name: "mmcblk0".into(),
                sectors: 1_000_215_216,
                model: "SN512".into(),
                removable: true,
                rotational: false,
                sysfs_path_hint: "/sys/devices/pci0000:00/mmc_host/mmc0/block/mmcblk0".into(),
            },
            SysBlockRawEntry {
                name: "nvme0n1".into(),
                sectors: 1_000_215_216,
                model: "Kingston OM3PDP3512B-A01".into(),
                removable: false,
                rotational: false,
                sysfs_path_hint: "/sys/devices/pci0000:00/nvme/nvme0/nvme0n1".into(),
            },
        ];
        let fallback = parse_sys_block_entries(&sys_entries, &mounts);
        assert_eq!(fallback.len(), 2);
        assert_eq!(fallback[0].name, "nvme0n1");
        assert_eq!(fallback[0].media_kind, "nvme");
        assert_eq!(fallback[0].size_bytes, 1_000_215_216u64 * 512);
        assert!(fallback[0].mount_points.contains(&"/home".to_string()));
        assert!(fallback[0].mount_points.contains(&"/".to_string()));
        assert_eq!(fallback[1].name, "mmcblk0");
        assert_eq!(fallback[1].media_kind, "microsd");
        assert!(fallback[1].removable);
        assert_eq!(fallback[1].mount_points, vec!["/run/media/mmcblk0p1"]);
    }
}
