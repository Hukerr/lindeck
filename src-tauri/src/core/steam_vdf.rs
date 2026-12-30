//! Pure-Rust Steam VDF & Non-Steam Shortcut Engine.
//!
//! Provides:
//! - Exact IEEE 802.3 CRC32 Steam Non-Steam shortcut AppID & 64-bit `rungameid` math
//! - Lossless binary VDF (`userdata/<uid>/config/shortcuts.vdf`) AST reader & writer
//! - Span-accurate, brace-balanced text VDF patcher for `config/config.vdf` (`CompatToolMapping`)
//! - Steam root & active account discovery (`loginusers.vdf` + `userdata/<uid>`)
//! - Installed Valve Proton & custom `compatibilitytools.d` (GE-Proton) detection
//! - Symlink-safe `.lindeck.bak` backup + atomic temp-file rename protocol
//! - Safe Steam running detection & graceful `steam -shutdown` / `steam -silent` helpers
//!
//! Strictly pure Rust: ZERO Tauri runtime imports.

use crate::core::error::{CoreError, CoreResult};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use crate::core::steam::parse_appmanifest_acf;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// SteamID64 base offset for individual accounts (`AccountID32 = SteamID64 - STEAM_ID64_BASE`).
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// Maximum nesting depth accepted when decoding binary VDF maps.
const MAX_BINARY_VDF_DEPTH: usize = 32;

/// Steam Linux Runtime 3.0 (sniper) AppID required by modern Valve Proton & GE-Proton containers.
pub const STEAM_LINUX_RUNTIME_SNIPER_APPID: u64 = 1_628_350;

/// Built-in Valve Proton AppIDs mapped to their Steam `CompatToolMapping` tool IDs and preference rank.
/// Preference order matches 2026 Genshin Impact / HoYoPlay reliability on SteamOS:
/// `DW-Proton` (custom rank 5) -> `proton_experimental` (10) -> `GE-Proton` (15) -> `proton_10` (20)
/// -> `proton_9` (40) -> `proton_hotfix` (60) -> `proton_8` (70) -> `proton_11` (75, demoted due to CN crypt32/mhypbase regression) -> `proton_7` (80).
pub const BUILTIN_PROTON_TOOLS: &[(u64, &str, &str, u32, &str)] = &[
    (
        1493710,
        "proton_experimental",
        "Proton Experimental",
        10,
        "Valve 官方滚动测试分支；通用单机兼容性好（注：《原神》国服当前请优先一键安装 DW-Proton 以避开 crypt32 1 分钟闪退）",
    ),
    (
        3658110,
        "proton_10",
        "Proton 10.0",
        20,
        "Valve 官方 Proton 10 稳定分支，适合作为通用游戏稳定首选",
    ),
    (
        2805730,
        "proton_9",
        "Proton 9.0",
        40,
        "Valve 官方经典长期稳定分支",
    ),
    (
        2180100,
        "proton_hotfix",
        "Proton Hotfix",
        60,
        "Valve 官方热修复分支，常用于紧急修复热门游戏崩溃",
    ),
    (
        2348590,
        "proton_8",
        "Proton 8.0",
        70,
        "较旧版本 Valve Proton 分支",
    ),
    (
        4628710,
        "proton_11",
        "Proton 11.0",
        75,
        "Valve 官方 Proton 11 分支（当前未合入 Wine crypt32 排序修复，跑《原神》国服会触发约 1 分钟 mhypbase 闪退）",
    ),
    (
        1887720,
        "proton_7",
        "Proton 7.0",
        80,
        "经典稳定旧版 Proton，常用于极个别新版启动器闪退兜底",
    ),
];

/// Allowlisted official Valve Steam runtime & Proton AppIDs permitted for `steam://install/<appid>`.
pub const ALLOWLISTED_STEAM_RUNTIME_APPIDS: &[u64] = &[
    1493710, // Proton Experimental
    3658110, // Proton 10.0
    4628710, // Proton 11.0
    2805730, // Proton 9.0
    2180100, // Proton Hotfix
    2348590, // Proton 8.0
    1887720, // Proton 7.0
    1628350, // Steam Linux Runtime 3.0 (sniper)
];

// ==================== Public Data Models (All Carry #[serde(default)]) ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamAccountInfo {
    pub account_id: String,
    pub persona_name: String,
    pub most_recent: bool,
    pub timestamp: u64,
    pub shortcuts_vdf_path: String,
    pub shortcuts_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProtonToolOption {
    pub tool_id: String,
    pub display_name: String,
    /// "valve_builtin" | "custom_compat_tool"
    pub source: String,
    pub installed: bool,
    pub recommended: bool,
    pub install_path: Option<String>,
    pub steam_appid: Option<u64>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamShortcutEntry {
    pub index: usize,
    pub appid_u32: u32,
    pub rungameid: u64,
    pub app_name: String,
    pub exe: String,
    pub exe_unquoted: String,
    pub start_dir: String,
    pub start_dir_unquoted: String,
    pub icon: String,
    pub launch_options: String,
    pub is_hidden: bool,
    pub allow_desktop_config: bool,
    pub allow_overlay: bool,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct CompatToolMappingEntry {
    pub appid_u32: u32,
    pub name: String,
    pub config: String,
    pub priority: String,
}

#[derive(Debug, Clone, Default)]
pub struct UpsertShortcutParams {
    /// When set, updates the existing shortcut slot in-place preserving its exact `appid_u32` & Proton prefix.
    pub existing_appid_u32: Option<u32>,
    pub app_name: String,
    pub exe: String,
    pub start_dir: String,
    pub icon: Option<String>,
    pub launch_options: Option<String>,
    pub allow_desktop_config: bool,
    pub allow_overlay: bool,
    pub tags: Vec<String>,
}

// ==================== Exact Steam Shortcut AppID & CRC32 Math ====================

/// Standard IEEE 802.3 CRC32 (reflected polynomial `0xEDB88320`, init `0xFFFFFFFF`, xorout `0xFFFFFFFF`).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Ensure a path stored in `shortcuts.vdf` `Exe` is wrapped in ASCII double quotes.
pub fn ensure_quoted_vdf_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed.to_string()
    } else {
        format!("\"{}\"", trimmed.trim_matches('"'))
    }
}

/// Ensure a directory stored in `shortcuts.vdf` `StartDir` is wrapped in ASCII double quotes
/// AND ends with a trailing `/` (matching Valve's native Linux Steam client format).
pub fn ensure_quoted_vdf_dir(raw: &str) -> String {
    let clean = unquote_vdf_path(raw);
    if clean.is_empty() {
        return "\"\"".to_string();
    }
    let with_slash = if clean.ends_with('/') {
        clean
    } else {
        format!("{}/", clean)
    };
    format!("\"{}\"", with_slash)
}

/// Strip a single pair of enclosing ASCII double quotes from a `shortcuts.vdf` path field.
pub fn unquote_vdf_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Compute Steam's exact 32-bit Non-Steam shortcut AppID:
/// `crc32_ieee((quoted_exe + app_name).as_bytes()) | 0x8000_0000`.
pub fn compute_shortcut_appid(exe: &str, app_name: &str) -> u32 {
    let quoted_exe = ensure_quoted_vdf_path(exe);
    let mut buf = String::with_capacity(quoted_exe.len() + app_name.len());
    buf.push_str(&quoted_exe);
    buf.push_str(app_name);
    crc32_ieee(buf.as_bytes()) | 0x8000_0000
}

/// Compute Steam's 64-bit `steam://rungameid/<id>` identifier from a 32-bit Non-Steam AppID:
/// `((appid_u32 as u64) << 32) | 0x0200_0000` (Valve `CGameID` with `k_EGameIDTypeShortcut = 2`).
pub fn compute_shortcut_rungameid(appid_u32: u32) -> u64 {
    ((appid_u32 as u64) << 32) | 0x0200_0000
}

// ==================== Lossless Binary VDF (shortcuts.vdf) Codec ====================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryVdfValue {
    /// `0x00`: Ordered map terminated by `0x08`
    Map(Vec<(String, BinaryVdfValue)>),
    /// `0x01`: NUL-terminated UTF-8 string
    String(String),
    /// `0x02`: 32-bit little-endian integer
    Int32(i32),
    /// `0x03`: 32-bit little-endian float (stored as raw bits for exact round-trip)
    Float32(u32),
    /// `0x04`: 32-bit little-endian pointer
    Pointer(u32),
    /// `0x05`: NUL-terminated UTF-16LE wide string
    WideString(Vec<u16>),
    /// `0x06`: 32-bit RGBA color
    Color(u32),
    /// `0x07`: 64-bit little-endian unsigned integer
    UInt64(u64),
}

/// Ordered binary VDF AST returned by `parse_binary_vdf` and consumed by shortcut mutators.
pub type ShortcutsDoc = Vec<(String, BinaryVdfValue)>;

// A Steam restart and the subsequent VDF write must not overlap another editor.
pub(super) static SHORTCUT_EDIT: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

// The ordinary Steam shortcut listing deduplicates by AppID for display.
// Mutations must see all raw entries: a removal by ID would affect *every*
// duplicate, and an update by ID would overwrite whichever record came first.
pub(super) struct ShortcutFile {
    pub(super) path: PathBuf,
    original: Option<Vec<u8>>,
    pub(super) doc: ShortcutsDoc,
    pub(super) entries: Vec<SteamShortcutEntry>,
}

impl ShortcutFile {
    fn read(path: &Path) -> CoreResult<Option<Vec<u8>>> {
        for part in path.ancestors().take(4) {
            ensure_not_symlink(part)?;
        }
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn load(account: &SteamAccountInfo) -> CoreResult<Self> {
        let path = PathBuf::from(&account.shortcuts_vdf_path);
        let original = Self::read(&path)?;
        let doc = parse_binary_vdf(original.as_deref().unwrap_or_default())?;
        if !doc.is_empty()
            && doc
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("shortcuts"))
                .count()
                != 1
        {
            return Err(CoreError::InvalidInput(
                "无法确认唯一的 Steam 快捷方式列表，已停止操作".into(),
            ));
        }
        let mut entries = Vec::new();
        for (key, value) in &doc {
            if !key.eq_ignore_ascii_case("shortcuts") {
                continue;
            }
            let BinaryVdfValue::Map(slots) = value else {
                return Err(CoreError::InvalidInput(
                    "Steam 快捷方式格式异常，未修改文件".into(),
                ));
            };
            for (index, (_, slot)) in slots.iter().enumerate() {
                if let BinaryVdfValue::Map(fields) = slot {
                    entries.push(extract_shortcut_entry(index, fields));
                }
            }
        }
        Ok(Self {
            path,
            original,
            doc,
            entries,
        })
    }

    pub(super) fn save(&self) -> CoreResult<()> {
        if Self::read(&self.path)? != self.original {
            return Err(CoreError::InvalidInput(
                "Steam 快捷方式已变化，请刷新后重试".into(),
            ));
        }
        atomic_write_with_backup(&self.path, &serialize_binary_vdf(&self.doc))
    }
}

fn read_cstr(data: &[u8], cursor: &mut usize) -> CoreResult<String> {
    let start = *cursor;
    while *cursor < data.len() {
        if data[*cursor] == 0 {
            let s = String::from_utf8_lossy(&data[start..*cursor]).into_owned();
            *cursor += 1;
            return Ok(s);
        }
        *cursor += 1;
    }
    Err(CoreError::InvalidInput(
        "Binary VDF 字符串缺少 NUL 结束符，文件可能已损坏".into(),
    ))
}

fn read_u32_le(data: &[u8], cursor: &mut usize) -> CoreResult<u32> {
    if *cursor + 4 > data.len() {
        return Err(CoreError::InvalidInput(
            "Binary VDF 在读取 32 位整数时意外截断".into(),
        ));
    }
    let bytes: [u8; 4] = [
        data[*cursor],
        data[*cursor + 1],
        data[*cursor + 2],
        data[*cursor + 3],
    ];
    *cursor += 4;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64_le(data: &[u8], cursor: &mut usize) -> CoreResult<u64> {
    if *cursor + 8 > data.len() {
        return Err(CoreError::InvalidInput(
            "Binary VDF 在读取 64 位整数时意外截断".into(),
        ));
    }
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&data[*cursor..*cursor + 8]);
    *cursor += 8;
    Ok(u64::from_le_bytes(bytes))
}

fn read_wstr(data: &[u8], cursor: &mut usize) -> CoreResult<Vec<u16>> {
    let mut units = Vec::new();
    while *cursor + 2 <= data.len() {
        let code = u16::from_le_bytes([data[*cursor], data[*cursor + 1]]);
        *cursor += 2;
        if code == 0 {
            return Ok(units);
        }
        units.push(code);
    }
    Err(CoreError::InvalidInput(
        "Binary VDF 宽字符串缺少结束符".into(),
    ))
}

fn parse_binary_vdf_map(
    data: &[u8],
    cursor: &mut usize,
    depth: usize,
    allow_eof_as_end: bool,
) -> CoreResult<Vec<(String, BinaryVdfValue)>> {
    if depth > MAX_BINARY_VDF_DEPTH {
        return Err(CoreError::InvalidInput(
            "Binary VDF 嵌套层级超过安全上限".into(),
        ));
    }

    let mut entries = Vec::new();
    loop {
        if *cursor >= data.len() {
            if allow_eof_as_end {
                break;
            }
            return Err(CoreError::InvalidInput(
                "Binary VDF 映射缺少 0x08 结束标记".into(),
            ));
        }

        let tag = data[*cursor];
        *cursor += 1;

        if tag == 0x08 {
            break;
        }

        let key = read_cstr(data, cursor)?;
        let value = match tag {
            0x00 => {
                let nested = parse_binary_vdf_map(data, cursor, depth + 1, false)?;
                BinaryVdfValue::Map(nested)
            }
            0x01 => BinaryVdfValue::String(read_cstr(data, cursor)?),
            0x02 => BinaryVdfValue::Int32(read_u32_le(data, cursor)? as i32),
            0x03 => BinaryVdfValue::Float32(read_u32_le(data, cursor)?),
            0x04 => BinaryVdfValue::Pointer(read_u32_le(data, cursor)?),
            0x05 => BinaryVdfValue::WideString(read_wstr(data, cursor)?),
            0x06 => BinaryVdfValue::Color(read_u32_le(data, cursor)?),
            0x07 => BinaryVdfValue::UInt64(read_u64_le(data, cursor)?),
            other => {
                return Err(CoreError::InvalidInput(format!(
                    "Binary VDF 包含未知类型标记 0x{:02X}（键：{}）",
                    other, key
                )));
            }
        };

        entries.push((key, value));
    }

    Ok(entries)
}

/// Parse a binary VDF byte stream (`shortcuts.vdf`) into a lossless ordered AST.
pub fn parse_binary_vdf(data: &[u8]) -> CoreResult<Vec<(String, BinaryVdfValue)>> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let mut cursor = 0usize;
    parse_binary_vdf_map(data, &mut cursor, 0, true)
}

fn write_cstr(out: &mut Vec<u8>, s: &str) {
    // Strip interior NUL bytes defensively so binary framing can never be broken.
    for b in s.as_bytes() {
        if *b != 0 {
            out.push(*b);
        }
    }
    out.push(0);
}

fn serialize_binary_vdf_entries(entries: &[(String, BinaryVdfValue)], out: &mut Vec<u8>) {
    for (key, val) in entries {
        match val {
            BinaryVdfValue::Map(children) => {
                out.push(0x00);
                write_cstr(out, key);
                serialize_binary_vdf_entries(children, out);
                out.push(0x08);
            }
            BinaryVdfValue::String(s) => {
                out.push(0x01);
                write_cstr(out, key);
                write_cstr(out, s);
            }
            BinaryVdfValue::Int32(n) => {
                out.push(0x02);
                write_cstr(out, key);
                out.extend_from_slice(&n.to_le_bytes());
            }
            BinaryVdfValue::Float32(bits) => {
                out.push(0x03);
                write_cstr(out, key);
                out.extend_from_slice(&bits.to_le_bytes());
            }
            BinaryVdfValue::Pointer(ptr) => {
                out.push(0x04);
                write_cstr(out, key);
                out.extend_from_slice(&ptr.to_le_bytes());
            }
            BinaryVdfValue::WideString(units) => {
                out.push(0x05);
                write_cstr(out, key);
                for u in units {
                    if *u != 0 {
                        out.extend_from_slice(&u.to_le_bytes());
                    }
                }
                out.extend_from_slice(&0u16.to_le_bytes());
            }
            BinaryVdfValue::Color(rgba) => {
                out.push(0x06);
                write_cstr(out, key);
                out.extend_from_slice(&rgba.to_le_bytes());
            }
            BinaryVdfValue::UInt64(v) => {
                out.push(0x07);
                write_cstr(out, key);
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

/// Serialize a binary VDF AST back into Steam's exact byte format (with trailing `0x08` root terminator).
pub fn serialize_binary_vdf(entries: &[(String, BinaryVdfValue)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(512);
    serialize_binary_vdf_entries(entries, &mut out);
    out.push(0x08);
    out
}

fn find_field_str<'a>(fields: &'a [(String, BinaryVdfValue)], key: &str) -> Option<&'a str> {
    fields.iter().find_map(|(k, v)| {
        if k.eq_ignore_ascii_case(key) {
            if let BinaryVdfValue::String(s) = v {
                return Some(s.as_str());
            }
        }
        None
    })
}

fn find_field_i32(fields: &[(String, BinaryVdfValue)], key: &str) -> Option<i32> {
    fields.iter().find_map(|(k, v)| {
        if k.eq_ignore_ascii_case(key) {
            if let BinaryVdfValue::Int32(n) = v {
                return Some(*n);
            }
        }
        None
    })
}

fn set_field(fields: &mut Vec<(String, BinaryVdfValue)>, canonical_key: &str, value: BinaryVdfValue) {
    if let Some((_, existing)) = fields
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(canonical_key))
    {
        *existing = value;
    } else {
        fields.push((canonical_key.to_string(), value));
    }
}

fn merge_tags_field(fields: &mut Vec<(String, BinaryVdfValue)>, extra_tags: &[String]) {
    let mut ordered_tags: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Some((_, BinaryVdfValue::Map(existing_tags))) = fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("tags"))
    {
        for (_, val) in existing_tags {
            if let BinaryVdfValue::String(tag) = val {
                let t = tag.trim();
                if !t.is_empty() && seen.insert(t.to_ascii_lowercase()) {
                    ordered_tags.push(t.to_string());
                }
            }
        }
    }

    for tag in extra_tags {
        let t = tag.trim();
        if !t.is_empty() && seen.insert(t.to_ascii_lowercase()) {
            ordered_tags.push(t.to_string());
        }
    }

    let tag_entries: Vec<(String, BinaryVdfValue)> = ordered_tags
        .into_iter()
        .enumerate()
        .map(|(i, t)| (i.to_string(), BinaryVdfValue::String(t)))
        .collect();
    set_field(fields, "tags", BinaryVdfValue::Map(tag_entries));
}

pub(super) fn extract_shortcut_entry(
    index: usize,
    fields: &[(String, BinaryVdfValue)],
) -> SteamShortcutEntry {
    let app_name = find_field_str(fields, "AppName").unwrap_or("").to_string();
    let exe = find_field_str(fields, "Exe").unwrap_or("").to_string();
    let start_dir = find_field_str(fields, "StartDir").unwrap_or("").to_string();
    let icon = find_field_str(fields, "icon").unwrap_or("").to_string();
    let launch_options = find_field_str(fields, "LaunchOptions")
        .unwrap_or("")
        .to_string();
    let is_hidden = find_field_i32(fields, "IsHidden").unwrap_or(0) != 0;
    let allow_desktop_config = find_field_i32(fields, "AllowDesktopConfig").unwrap_or(1) != 0;
    let allow_overlay = find_field_i32(fields, "AllowOverlay").unwrap_or(1) != 0;

    // Prefer existing stored `appid` when present & non-zero (modern Steam can assign random high-bit IDs).
    let stored_appid_u32 = find_field_i32(fields, "appid")
        .map(|n| n as u32)
        .filter(|&id| id != 0);
    let appid_u32 = stored_appid_u32.unwrap_or_else(|| compute_shortcut_appid(&exe, &app_name));
    let rungameid = compute_shortcut_rungameid(appid_u32);

    let mut tags = Vec::new();
    if let Some((_, BinaryVdfValue::Map(tag_map))) = fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("tags"))
    {
        for (_, v) in tag_map {
            if let BinaryVdfValue::String(s) = v {
                if !s.trim().is_empty() {
                    tags.push(s.clone());
                }
            }
        }
    }

    SteamShortcutEntry {
        index,
        appid_u32,
        rungameid,
        app_name,
        exe_unquoted: unquote_vdf_path(&exe),
        exe,
        start_dir_unquoted: unquote_vdf_path(&start_dir),
        start_dir,
        icon,
        launch_options,
        is_hidden,
        allow_desktop_config,
        allow_overlay,
        tags,
    }
}

/// Extract all shortcut entries from a parsed binary VDF document, deduplicating duplicate `appid_u32`
/// records while preserving each entry's original `shortcuts.vdf` index.
pub fn extract_shortcuts_from_doc(doc: &[(String, BinaryVdfValue)]) -> Vec<SteamShortcutEntry> {
    let Some((_, BinaryVdfValue::Map(shortcuts))) = doc
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("shortcuts"))
    else {
        return Vec::new();
    };

    let mut out: Vec<SteamShortcutEntry> = Vec::new();
    let mut appid_pos: HashMap<u32, usize> = HashMap::new();

    for (pos, (idx_key, val)) in shortcuts.iter().enumerate() {
        let BinaryVdfValue::Map(fields) = val else {
            continue;
        };
        let parsed_idx = idx_key.parse::<usize>().unwrap_or(pos);
        let entry = extract_shortcut_entry(parsed_idx, fields);

        if let Some(&existing_slot) = appid_pos.get(&entry.appid_u32) {
            let existing = &out[existing_slot];
            let existing_has_exe = !existing.exe_unquoted.trim().is_empty();
            let candidate_has_exe = !entry.exe_unquoted.trim().is_empty();
            let existing_file_ok = existing_has_exe && Path::new(&existing.exe_unquoted).is_file();
            let candidate_file_ok = candidate_has_exe && Path::new(&entry.exe_unquoted).is_file();

            if (!existing_file_ok && candidate_file_ok)
                || (!existing_has_exe && candidate_has_exe)
            {
                out[existing_slot] = entry;
            }
        } else {
            appid_pos.insert(entry.appid_u32, out.len());
            out.push(entry);
        }
    }

    out
}

/// Read and parse `shortcuts.vdf` from disk. Missing files return an empty list cleanly.
pub fn read_shortcuts_file(path: &Path) -> CoreResult<Vec<SteamShortcutEntry>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = std::fs::read(path)?;
    let doc = parse_binary_vdf(&bytes)?;
    Ok(extract_shortcuts_from_doc(&doc))
}

fn ensure_shortcuts_root_map(
    doc: &mut Vec<(String, BinaryVdfValue)>,
) -> &mut Vec<(String, BinaryVdfValue)> {
    let idx = doc
        .iter()
        .position(|(k, v)| k.eq_ignore_ascii_case("shortcuts") && matches!(v, BinaryVdfValue::Map(_)));
    let pos = match idx {
        Some(i) => i,
        None => {
            doc.push(("shortcuts".to_string(), BinaryVdfValue::Map(Vec::new())));
            doc.len() - 1
        }
    };
    match &mut doc[pos].1 {
        BinaryVdfValue::Map(entries) => entries,
        _ => unreachable!(),
    }
}

/// Upsert or retarget a shortcut inside an in-memory binary VDF AST while preserving
/// every untouched shortcut and every unknown key inside updated shortcuts.
pub fn upsert_shortcut_in_doc(
    doc: &mut Vec<(String, BinaryVdfValue)>,
    params: &UpsertShortcutParams,
) -> CoreResult<SteamShortcutEntry> {
    let app_name = params.app_name.trim();
    if app_name.is_empty() {
        return Err(CoreError::InvalidInput("快捷方式显示名称不能为空".into()));
    }
    if app_name.contains('\0') || app_name.contains('\n') || app_name.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "快捷方式显示名称包含非法控制字符".into(),
        ));
    }

    let exe_clean = unquote_vdf_path(&params.exe);
    if exe_clean.is_empty() {
        return Err(CoreError::InvalidInput("可执行文件路径不能为空".into()));
    }
    if exe_clean.contains('\0') || exe_clean.contains('\n') || exe_clean.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "可执行文件路径包含非法控制字符".into(),
        ));
    }

    let start_dir_clean = unquote_vdf_path(&params.start_dir);
    let quoted_exe = ensure_quoted_vdf_path(&exe_clean);
    let quoted_start_dir = ensure_quoted_vdf_dir(&start_dir_clean);

    let shortcuts = ensure_shortcuts_root_map(doc);

    // Match existing slot either by explicit `existing_appid_u32` (for retargeting) or by computed AppID / (exe, name).
    let candidate_appid = params
        .existing_appid_u32
        .unwrap_or_else(|| compute_shortcut_appid(&quoted_exe, app_name));

    let matched_pos = if let Some(target_id) = params.existing_appid_u32 {
        shortcuts.iter().position(|(_, val)| {
            if let BinaryVdfValue::Map(fields) = val {
                let e = extract_shortcut_entry(0, fields);
                e.appid_u32 == target_id
            } else {
                false
            }
        })
    } else {
        shortcuts.iter().position(|(_, val)| {
            if let BinaryVdfValue::Map(fields) = val {
                let e = extract_shortcut_entry(0, fields);
                e.appid_u32 == candidate_appid
                    || (e.exe_unquoted.eq_ignore_ascii_case(&exe_clean)
                        && e.app_name.eq_ignore_ascii_case(app_name))
            } else {
                false
            }
        })
    };

    if let Some(pos) = matched_pos {
        let idx_key = shortcuts[pos].0.clone();
        let parsed_idx = idx_key.parse::<usize>().unwrap_or(pos);
        if let BinaryVdfValue::Map(fields) = &mut shortcuts[pos].1 {
            // Preserve the existing shortcut's AppID so `compatdata/<appid_u32>` stays intact!
            let preserved_appid = extract_shortcut_entry(parsed_idx, fields).appid_u32;
            set_field(fields, "appid", BinaryVdfValue::Int32(preserved_appid as i32));
            set_field(fields, "AppName", BinaryVdfValue::String(app_name.to_string()));
            set_field(fields, "Exe", BinaryVdfValue::String(quoted_exe));
            set_field(fields, "StartDir", BinaryVdfValue::String(quoted_start_dir));
            if let Some(icon) = &params.icon {
                set_field(fields, "icon", BinaryVdfValue::String(icon.clone()));
            }
            if let Some(launch_opts) = &params.launch_options {
                set_field(
                    fields,
                    "LaunchOptions",
                    BinaryVdfValue::String(launch_opts.clone()),
                );
            }
            set_field(
                fields,
                "AllowDesktopConfig",
                BinaryVdfValue::Int32(if params.allow_desktop_config { 1 } else { 0 }),
            );
            set_field(
                fields,
                "AllowOverlay",
                BinaryVdfValue::Int32(if params.allow_overlay { 1 } else { 0 }),
            );
            if !params.tags.is_empty() {
                merge_tags_field(fields, &params.tags);
            }
            return Ok(extract_shortcut_entry(parsed_idx, fields));
        }
    }

    // Allocate the next unused numeric key so existing indices are preserved verbatim.
    let next_index = shortcuts
        .iter()
        .filter_map(|(k, _)| k.parse::<usize>().ok())
        .max()
        .map(|m| m + 1)
        .unwrap_or(0);

    let mut new_fields: Vec<(String, BinaryVdfValue)> = vec![
        ("appid".into(), BinaryVdfValue::Int32(candidate_appid as i32)),
        ("AppName".into(), BinaryVdfValue::String(app_name.to_string())),
        ("Exe".into(), BinaryVdfValue::String(quoted_exe)),
        ("StartDir".into(), BinaryVdfValue::String(quoted_start_dir)),
        (
            "icon".into(),
            BinaryVdfValue::String(params.icon.clone().unwrap_or_default()),
        ),
        ("ShortcutPath".into(), BinaryVdfValue::String(String::new())),
        (
            "LaunchOptions".into(),
            BinaryVdfValue::String(params.launch_options.clone().unwrap_or_default()),
        ),
        ("IsHidden".into(), BinaryVdfValue::Int32(0)),
        (
            "AllowDesktopConfig".into(),
            BinaryVdfValue::Int32(if params.allow_desktop_config { 1 } else { 0 }),
        ),
        (
            "AllowOverlay".into(),
            BinaryVdfValue::Int32(if params.allow_overlay { 1 } else { 0 }),
        ),
        ("OpenVR".into(), BinaryVdfValue::Int32(0)),
        ("Devkit".into(), BinaryVdfValue::Int32(0)),
        ("DevkitGameID".into(), BinaryVdfValue::String(String::new())),
        ("DevkitOverrideAppID".into(), BinaryVdfValue::Int32(0)),
        ("LastPlayTime".into(), BinaryVdfValue::Int32(0)),
        ("FlatpakAppID".into(), BinaryVdfValue::String(String::new())),
        ("tags".into(), BinaryVdfValue::Map(Vec::new())),
    ];

    if !params.tags.is_empty() {
        merge_tags_field(&mut new_fields, &params.tags);
    }

    let entry = extract_shortcut_entry(next_index, &new_fields);
    shortcuts.push((next_index.to_string(), BinaryVdfValue::Map(new_fields)));
    Ok(entry)
}

/// Safely read, upsert, backup (`.lindeck.bak`), and atomically write `shortcuts.vdf`.
pub fn upsert_shortcut_file(
    path: &Path,
    params: &UpsertShortcutParams,
) -> CoreResult<SteamShortcutEntry> {
    let mut doc = if path.exists() {
        let bytes = std::fs::read(path)?;
        parse_binary_vdf(&bytes)?
    } else {
        vec![("shortcuts".to_string(), BinaryVdfValue::Map(Vec::new()))]
    };

    let entry = upsert_shortcut_in_doc(&mut doc, params)?;
    let encoded = serialize_binary_vdf(&doc);
    atomic_write_with_backup(path, &encoded)?;
    Ok(entry)
}

/// Retarget an existing Non-Steam shortcut in `shortcuts.vdf` by `appid_u32`,
/// preserving its exact `appid_u32`, Proton `compatdata` prefix, and unknown fields.
pub fn retarget_shortcut_file(
    path: &Path,
    appid_u32: u32,
    new_exe: &str,
    new_start_dir: &str,
    new_name: Option<&str>,
    new_launch_options: Option<&str>,
) -> CoreResult<SteamShortcutEntry> {
    if !path.exists() {
        return Err(CoreError::NotFound(format!(
            "未找到 Steam 快捷方式配置文件：{}",
            path.display()
        )));
    }
    let bytes = std::fs::read(path)?;
    let mut doc = parse_binary_vdf(&bytes)?;

    let existing = extract_shortcuts_from_doc(&doc)
        .into_iter()
        .find(|s| s.appid_u32 == appid_u32)
        .ok_or_else(|| {
            CoreError::NotFound(format!(
                "在 shortcuts.vdf 中未找到 AppID {} 对应的非 Steam 快捷方式",
                appid_u32
            ))
        })?;

    let final_name = new_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.app_name)
        .to_string();

    let params = UpsertShortcutParams {
        existing_appid_u32: Some(appid_u32),
        app_name: final_name,
        exe: new_exe.to_string(),
        start_dir: new_start_dir.to_string(),
        icon: None,
        launch_options: new_launch_options.map(|s| s.to_string()),
        allow_desktop_config: existing.allow_desktop_config,
        allow_overlay: existing.allow_overlay,
        tags: vec!["LinDeck".into()],
    };

    let updated = upsert_shortcut_in_doc(&mut doc, &params)?;
    let encoded = serialize_binary_vdf(&doc);
    atomic_write_with_backup(path, &encoded)?;
    Ok(updated)
}

/// Remove all shortcut entries matching `appid_u32` from an in-memory binary VDF AST,
/// preserving every untouched sibling shortcut (including unknown fields) and keeping
/// numeric slot keys contiguous (`"0"`, `"1"`, ...). Returns `true` if any entry was removed.
pub fn remove_shortcut_in_doc(doc: &mut ShortcutsDoc, appid_u32: u32) -> bool {
    let Some((_, BinaryVdfValue::Map(shortcuts))) = doc
        .iter_mut()
        .find(|(k, v)| k.eq_ignore_ascii_case("shortcuts") && matches!(v, BinaryVdfValue::Map(_)))
    else {
        return false;
    };

    let before_len = shortcuts.len();
    shortcuts.retain(|(_, val)| {
        if let BinaryVdfValue::Map(fields) = val {
            extract_shortcut_entry(0, fields).appid_u32 != appid_u32
        } else {
            true
        }
    });

    if shortcuts.len() == before_len {
        return false;
    }

    let mut next_idx = 0usize;
    for (key, val) in shortcuts.iter_mut() {
        if matches!(val, BinaryVdfValue::Map(_)) && key.parse::<usize>().is_ok() {
            *key = next_idx.to_string();
            next_idx += 1;
        }
    }

    true
}

/// Safely read, remove a shortcut matching `appid_u32`, backup (`.lindeck.bak`), and atomically write `shortcuts.vdf`.
/// Returns `Ok(false)` cleanly without modifying disk if the file or entry does not exist.
pub fn remove_shortcut_in_file(shortcuts_vdf_path: &Path, appid_u32: u32) -> CoreResult<bool> {
    if !shortcuts_vdf_path.exists() {
        return Ok(false);
    }
    let bytes = std::fs::read(shortcuts_vdf_path)?;
    let mut doc = parse_binary_vdf(&bytes)?;
    if !remove_shortcut_in_doc(&mut doc, appid_u32) {
        return Ok(false);
    }
    let encoded = serialize_binary_vdf(&doc);
    atomic_write_with_backup(shortcuts_vdf_path, &encoded)?;
    Ok(true)
}

// ==================== Span-Accurate Text VDF Lexer & CompatToolMapping Patcher ====================

#[derive(Debug, Clone)]
enum TextVdfTokKind {
    String(String),
    LBrace,
    RBrace,
}

#[derive(Debug, Clone)]
struct TextVdfTok {
    kind: TextVdfTokKind,
    start: usize,
    end: usize,
}

fn tokenize_text_vdf_spanned(content: &str) -> Vec<TextVdfTok> {
    let mut tokens = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment outside quotes
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            tokens.push(TextVdfTok {
                kind: TextVdfTokKind::LBrace,
                start: i,
                end: i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(TextVdfTok {
                kind: TextVdfTokKind::RBrace,
                start: i,
                end: i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            let mut decoded = String::new();
            let mut chars = content[i..].char_indices();
            while let Some((off, ch)) = chars.next() {
                if ch == '\\' {
                    if let Some((esc_off, esc_ch)) = chars.next() {
                        match esc_ch {
                            'n' => decoded.push('\n'),
                            't' => decoded.push('\t'),
                            '\\' => decoded.push('\\'),
                            '"' => decoded.push('"'),
                            other => {
                                decoded.push('\\');
                                decoded.push(other);
                            }
                        }
                        i = start + 1 + esc_off + esc_ch.len_utf8();
                    } else {
                        decoded.push('\\');
                        i = content.len();
                        break;
                    }
                } else if ch == '"' {
                    i = start + 1 + off + 1;
                    break;
                } else {
                    decoded.push(ch);
                    i = start + 1 + off + ch.len_utf8();
                }
            }
            tokens.push(TextVdfTok {
                kind: TextVdfTokKind::String(decoded),
                start,
                end: i,
            });
            continue;
        }

        // Unquoted bareword
        let start = i;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_whitespace() || c == b'{' || c == b'}' || c == b'"' {
                break;
            }
            i += 1;
        }
        tokens.push(TextVdfTok {
            kind: TextVdfTokKind::String(content[start..i].to_string()),
            start,
            end: i,
        });
    }

    tokens
}

fn find_matching_rbrace(tokens: &[TextVdfTok], lbrace_idx: usize) -> Option<usize> {
    if !matches!(tokens.get(lbrace_idx).map(|t| &t.kind), Some(TextVdfTokKind::LBrace)) {
        return None;
    }
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(lbrace_idx) {
        match tok.kind {
            TextVdfTokKind::LBrace => depth += 1,
            TextVdfTokKind::RBrace => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            TextVdfTokKind::String(_) => {}
        }
    }
    None
}

/// Find a direct child block `"key" { ... }` within token index slice `[start..end)`.
/// Returns `(key_tok_idx, lbrace_tok_idx, rbrace_tok_idx)`.
fn find_child_block(
    tokens: &[TextVdfTok],
    start: usize,
    end: usize,
    target_key: &str,
) -> Option<(usize, usize, usize)> {
    let mut i = start;
    while i < end {
        match &tokens[i].kind {
            TextVdfTokKind::String(key) => {
                if i + 1 >= end {
                    break;
                }
                match &tokens[i + 1].kind {
                    TextVdfTokKind::LBrace => {
                        let rbrace = find_matching_rbrace(tokens, i + 1)?;
                        if rbrace >= end {
                            return None;
                        }
                        if key.eq_ignore_ascii_case(target_key) {
                            return Some((i, i + 1, rbrace));
                        }
                        i = rbrace + 1;
                    }
                    TextVdfTokKind::String(_) => {
                        i += 2;
                    }
                    TextVdfTokKind::RBrace => {
                        i += 1;
                    }
                }
            }
            TextVdfTokKind::LBrace => {
                let rbrace = find_matching_rbrace(tokens, i)?;
                i = rbrace + 1;
            }
            TextVdfTokKind::RBrace => {
                i += 1;
            }
        }
    }
    None
}

/// Navigate a nested block path like `["InstallConfigStore", "Software", "Valve", "Steam", "CompatToolMapping"]`.
fn find_nested_block(tokens: &[TextVdfTok], path: &[&str]) -> Option<(usize, usize, usize)> {
    let mut range_start = 0usize;
    let mut range_end = tokens.len();
    let mut last = None;

    for key in path {
        let (k_idx, open_idx, close_idx) = find_child_block(tokens, range_start, range_end, key)?;
        last = Some((k_idx, open_idx, close_idx));
        range_start = open_idx + 1;
        range_end = close_idx;
    }

    last
}

/// Read all direct string key-value pairs inside a block `[open_idx + 1 .. close_idx)`.
fn read_direct_string_pairs(
    tokens: &[TextVdfTok],
    open_idx: usize,
    close_idx: usize,
) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut i = open_idx + 1;
    while i < close_idx {
        match &tokens[i].kind {
            TextVdfTokKind::String(key) => {
                if i + 1 >= close_idx {
                    break;
                }
                match &tokens[i + 1].kind {
                    TextVdfTokKind::String(val) => {
                        pairs.push((key.clone(), val.clone()));
                        i += 2;
                    }
                    TextVdfTokKind::LBrace => {
                        if let Some(rb) = find_matching_rbrace(tokens, i + 1) {
                            i = rb + 1;
                        } else {
                            break;
                        }
                    }
                    TextVdfTokKind::RBrace => i += 1,
                }
            }
            TextVdfTokKind::LBrace => {
                if let Some(rb) = find_matching_rbrace(tokens, i) {
                    i = rb + 1;
                } else {
                    break;
                }
            }
            TextVdfTokKind::RBrace => i += 1,
        }
    }
    pairs
}

/// Enumerate all direct child blocks `(key, open_idx, close_idx)` inside `[open_idx + 1 .. close_idx)`.
fn list_direct_child_blocks(
    tokens: &[TextVdfTok],
    open_idx: usize,
    close_idx: usize,
) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut i = open_idx + 1;
    while i < close_idx {
        match &tokens[i].kind {
            TextVdfTokKind::String(key) => {
                if i + 1 >= close_idx {
                    break;
                }
                match &tokens[i + 1].kind {
                    TextVdfTokKind::LBrace => {
                        if let Some(rb) = find_matching_rbrace(tokens, i + 1) {
                            if rb < close_idx {
                                out.push((key.clone(), i + 1, rb));
                            }
                            i = rb + 1;
                        } else {
                            break;
                        }
                    }
                    TextVdfTokKind::String(_) => i += 2,
                    TextVdfTokKind::RBrace => i += 1,
                }
            }
            TextVdfTokKind::LBrace => {
                if let Some(rb) = find_matching_rbrace(tokens, i) {
                    i = rb + 1;
                } else {
                    break;
                }
            }
            TextVdfTokKind::RBrace => i += 1,
        }
    }
    out
}

fn escape_vdf_string(raw: &str) -> CoreResult<String> {
    if raw.contains('\0') || raw.contains('\n') || raw.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "VDF 配置值包含非法控制字符".into(),
        ));
    }
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            other => escaped.push(other),
        }
    }
    Ok(escaped)
}

fn line_indent_before(content: &str, byte_offset: usize) -> String {
    let prefix = &content[..byte_offset.min(content.len())];
    let line_start = prefix.rfind('\n').map(|idx| idx + 1).unwrap_or(0);
    let slice = &prefix[line_start..];
    slice
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn format_compat_entry(
    appid_str: &str,
    tool_name: &str,
    config_val: &str,
    priority: &str,
    indent: &str,
) -> CoreResult<String> {
    let safe_tool = escape_vdf_string(tool_name)?;
    let safe_cfg = escape_vdf_string(config_val)?;
    let safe_prio = escape_vdf_string(priority)?;
    let inner = format!("{}\t", indent);
    Ok(format!(
        "\"{appid}\"\n{indent}{{\n{inner}\"name\"\t\t\"{tool}\"\n{inner}\"config\"\t\t\"{cfg}\"\n{inner}\"priority\"\t\t\"{prio}\"\n{indent}}}",
        appid = appid_str,
        indent = indent,
        inner = inner,
        tool = safe_tool,
        cfg = safe_cfg,
        prio = safe_prio,
    ))
}

/// Parse all `CompatToolMapping` entries from Steam `config.vdf` text.
pub fn parse_compat_tool_mapping(content: &str) -> HashMap<u32, CompatToolMappingEntry> {
    let tokens = tokenize_text_vdf_spanned(content);
    let mut map = HashMap::new();

    let Some((_, ctm_open, ctm_close)) = find_nested_block(
        &tokens,
        &[
            "InstallConfigStore",
            "Software",
            "Valve",
            "Steam",
            "CompatToolMapping",
        ],
    ) else {
        return map;
    };

    for (key, open_idx, close_idx) in list_direct_child_blocks(&tokens, ctm_open, ctm_close) {
        let Ok(appid_u32) = key.parse::<u32>() else {
            continue;
        };
        let pairs = read_direct_string_pairs(&tokens, open_idx, close_idx);
        let mut entry = CompatToolMappingEntry {
            appid_u32,
            name: String::new(),
            config: String::new(),
            priority: String::new(),
        };
        for (k, v) in pairs {
            match k.to_ascii_lowercase().as_str() {
                "name" => entry.name = v,
                "config" => entry.config = v,
                "priority" => entry.priority = v,
                _ => {}
            }
        }
        map.insert(appid_u32, entry);
    }

    map
}

/// Read `CompatToolMapping` from a `config.vdf` path on disk (empty map if missing).
pub fn read_compat_tool_mapping_file(config_vdf_path: &Path) -> HashMap<u32, CompatToolMappingEntry> {
    std::fs::read_to_string(config_vdf_path)
        .map(|s| parse_compat_tool_mapping(&s))
        .unwrap_or_default()
}

/// Surgically upsert `"<appid_u32>" -> { "name": "<proton_tool>", "config": "", "priority": "250" }`
/// inside `InstallConfigStore -> Software -> Valve -> Steam -> CompatToolMapping` of `config.vdf`,
/// preserving every other byte of the file verbatim.
pub fn upsert_compat_tool_mapping_in_text(
    content: &str,
    appid_u32: u32,
    proton_tool_name: &str,
) -> CoreResult<String> {
    let tool = proton_tool_name.trim();
    if tool.is_empty() {
        return Err(CoreError::InvalidInput("Proton 兼容工具名称不能为空".into()));
    }
    let _ = escape_vdf_string(tool)?;

    let appid_str = appid_u32.to_string();

    if content.trim().is_empty() {
        let entry = format_compat_entry(&appid_str, tool, "", "250", "\t\t\t\t\t")?;
        return Ok(format!(
            "\"InstallConfigStore\"\n{{\n\t\"Software\"\n\t{{\n\t\t\"Valve\"\n\t\t{{\n\t\t\t\"Steam\"\n\t\t\t{{\n\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{{\n\t\t\t\t\t{entry}\n\t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t}}\n}}\n",
            entry = entry
        ));
    }

    let tokens = tokenize_text_vdf_spanned(content);

    // Case 1: `CompatToolMapping` block already exists
    if let Some((_, ctm_open, ctm_close)) = find_nested_block(
        &tokens,
        &[
            "InstallConfigStore",
            "Software",
            "Valve",
            "Steam",
            "CompatToolMapping",
        ],
    ) {
        if let Some((key_idx, entry_open, entry_close)) =
            find_child_block(&tokens, ctm_open + 1, ctm_close, &appid_str)
        {
            // Preserve existing "config" if non-empty
            let existing_cfg = read_direct_string_pairs(&tokens, entry_open, entry_close)
                .into_iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("config"))
                .map(|(_, v)| v)
                .unwrap_or_default();

            let indent = line_indent_before(content, tokens[key_idx].start);
            let replacement = format_compat_entry(&appid_str, tool, &existing_cfg, "250", &indent)?;

            let mut out = String::with_capacity(content.len() + replacement.len());
            out.push_str(&content[..tokens[key_idx].start]);
            out.push_str(&replacement);
            out.push_str(&content[tokens[entry_close].end..]);
            return Ok(out);
        }

        // Insert new entry right before `CompatToolMapping`'s closing `}`
        let close_pos = tokens[ctm_close].start;
        let close_indent = line_indent_before(content, close_pos);
        let entry_indent = format!("{}\t", close_indent);
        let formatted = format_compat_entry(&appid_str, tool, "", "250", &entry_indent)?;

        let prefix_before_close = &content[..close_pos];
        let needs_leading_nl = !prefix_before_close.ends_with('\n')
            && !prefix_before_close
                .trim_end_matches(|c| c == ' ' || c == '\t')
                .ends_with('\n');

        let insert_at = {
            // Insert at the start of the closing brace line so indentation stays crisp.
            let line_start = prefix_before_close
                .rfind('\n')
                .map(|idx| idx + 1)
                .unwrap_or(close_pos);
            if content[line_start..close_pos]
                .chars()
                .all(|c| c == ' ' || c == '\t')
            {
                line_start
            } else {
                close_pos
            }
        };

        let mut out = String::with_capacity(content.len() + formatted.len() + 32);
        out.push_str(&content[..insert_at]);
        if needs_leading_nl {
            out.push('\n');
        }
        out.push_str(&entry_indent);
        out.push_str(&formatted);
        out.push('\n');
        if insert_at == close_pos {
            out.push_str(&close_indent);
        }
        out.push_str(&content[insert_at..]);
        return Ok(out);
    }

    // Case 2: `Steam` block exists, but `CompatToolMapping` does not yet exist inside it
    if let Some((_, _steam_open, steam_close)) =
        find_nested_block(&tokens, &["InstallConfigStore", "Software", "Valve", "Steam"])
    {
        let close_pos = tokens[steam_close].start;
        let steam_indent = line_indent_before(content, close_pos);
        let ctm_indent = format!("{}\t", steam_indent);
        let entry_indent = format!("{}\t", ctm_indent);
        let entry = format_compat_entry(&appid_str, tool, "", "250", &entry_indent)?;

        let prefix = &content[..close_pos];
        let line_start = prefix.rfind('\n').map(|idx| idx + 1).unwrap_or(close_pos);
        let insert_at = if content[line_start..close_pos]
            .chars()
            .all(|c| c == ' ' || c == '\t')
        {
            line_start
        } else {
            close_pos
        };

        let block = format!(
            "{ctm_indent}\"CompatToolMapping\"\n{ctm_indent}{{\n{entry_indent}{entry}\n{ctm_indent}}}\n",
            ctm_indent = ctm_indent,
            entry_indent = entry_indent,
            entry = entry
        );

        let mut out = String::with_capacity(content.len() + block.len() + 16);
        out.push_str(&content[..insert_at]);
        if insert_at > 0 && !content[..insert_at].ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&block);
        if insert_at == close_pos {
            out.push_str(&steam_indent);
        }
        out.push_str(&content[insert_at..]);
        return Ok(out);
    }

    Err(CoreError::InvalidInput(
        "Steam config.vdf 缺少标准 InstallConfigStore -> Software -> Valve -> Steam 结构，已拒绝写入以防损坏".into(),
    ))
}

/// Safely read, update `CompatToolMapping`, backup (`.lindeck.bak`), and atomically write `config.vdf`.
pub fn upsert_compat_tool_mapping_file(
    config_vdf_path: &Path,
    appid_u32: u32,
    proton_tool_name: &str,
) -> CoreResult<()> {
    let existing = if config_vdf_path.exists() {
        std::fs::read_to_string(config_vdf_path)?
    } else {
        String::new()
    };
    let updated = upsert_compat_tool_mapping_in_text(&existing, appid_u32, proton_tool_name)?;
    atomic_write_with_backup(config_vdf_path, updated.as_bytes())
}

/// Surgically remove `"<appid_u32>" { ... }` from `InstallConfigStore -> Software -> Valve -> Steam -> CompatToolMapping`
/// inside `config.vdf` text, preserving every other byte of the file verbatim.
/// Returns `(updated_text, removed_any)`.
pub fn remove_compat_tool_mapping_in_text(content: &str, appid_u32: u32) -> (String, bool) {
    let appid_str = appid_u32.to_string();
    let mut current = content.to_string();
    let mut removed_any = false;

    loop {
        let tokens = tokenize_text_vdf_spanned(&current);
        let Some((_, ctm_open, ctm_close)) = find_nested_block(
            &tokens,
            &[
                "InstallConfigStore",
                "Software",
                "Valve",
                "Steam",
                "CompatToolMapping",
            ],
        ) else {
            break;
        };

        let Some((key_idx, _entry_open, entry_close)) =
            find_child_block(&tokens, ctm_open + 1, ctm_close, &appid_str)
        else {
            break;
        };

        let span_start = tokens[key_idx].start;
        let span_end = tokens[entry_close].end;
        let line_start = current[..span_start]
            .rfind('\n')
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let leading_only_ws = current[line_start..span_start]
            .bytes()
            .all(|b| b == b' ' || b == b'\t');

        let rest = &current[span_end..];
        let ws_after = rest
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        let after_ws = &rest[ws_after..];

        let (cut_start, cut_end) = if leading_only_ws && after_ws.starts_with("\r\n") {
            (line_start, span_end + ws_after + 2)
        } else if leading_only_ws && after_ws.starts_with('\n') {
            (line_start, span_end + ws_after + 1)
        } else {
            (span_start, span_end + ws_after)
        };

        let mut next = String::with_capacity(current.len().saturating_sub(cut_end - cut_start));
        next.push_str(&current[..cut_start]);
        next.push_str(&current[cut_end..]);
        current = next;
        removed_any = true;
    }

    (current, removed_any)
}

/// Safely read, remove a `CompatToolMapping` entry, backup (`.lindeck.bak`), and atomically write `config.vdf`.
/// Returns `Ok(false)` cleanly without modifying disk if the file or entry does not exist.
pub fn remove_compat_tool_mapping_file(
    config_vdf_path: &Path,
    appid_u32: u32,
) -> CoreResult<bool> {
    if !config_vdf_path.exists() {
        return Ok(false);
    }
    let existing = std::fs::read_to_string(config_vdf_path)?;
    let (updated, removed) = remove_compat_tool_mapping_in_text(&existing, appid_u32);
    if !removed {
        return Ok(false);
    }
    atomic_write_with_backup(config_vdf_path, updated.as_bytes())?;
    Ok(true)
}

// ==================== Atomic Symlink-Safe Backup & Write ====================

fn ensure_not_symlink(path: &Path) -> CoreResult<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接目标：{}",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Create/update `<target>.lindeck.bak` (when target exists) and atomically replace `target`
/// via a sibling temporary file + rename. Never follows symlinks.
pub fn atomic_write_with_backup(target: &Path, bytes: &[u8]) -> CoreResult<()> {
    ensure_not_symlink(target)?;
    let parent = target.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的目标文件路径：{}", target.display()))
    })?;
    std::fs::create_dir_all(parent)?;

    let leaf = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("steam.vdf");

    if target.is_file() {
        let backup_path = parent.join(format!("{}.lindeck.bak", leaf));
        ensure_not_symlink(&backup_path)?;
        let existing_bytes = std::fs::read(target)?;
        let bak_tmp = parent.join(format!(".{}.bak.{}.tmp", leaf, uuid::Uuid::new_v4()));
        if let Err(e) = std::fs::write(&bak_tmp, &existing_bytes) {
            let _ = std::fs::remove_file(&bak_tmp);
            return Err(e.into());
        }
        if let Err(e) = std::fs::rename(&bak_tmp, &backup_path) {
            let _ = std::fs::remove_file(&bak_tmp);
            return Err(e.into());
        }
    }

    let tmp_path = parent.join(format!(".{}.{}.tmp", leaf, uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::write(&tmp_path, bytes) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    if let Err(e) = std::fs::rename(&tmp_path, target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }

    Ok(())
}

// ==================== Steam Root, User Accounts & Proton Discovery ====================

/// Locate the primary Steam installation root directory (containing `userdata/` or `config/`).
pub fn find_primary_steam_root(home_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        home_dir.join(".local/share/Steam"),
        home_dir.join(".steam/steam"),
        home_dir.join(".steam/root"),
        home_dir.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];

    for cand in &candidates {
        if cand.join("userdata").is_dir() || cand.join("config").is_dir() {
            return Some(std::fs::canonicalize(cand).unwrap_or_else(|_| cand.clone()));
        }
    }
    for cand in &candidates {
        if cand.join("steamapps").is_dir() {
            return Some(std::fs::canonicalize(cand).unwrap_or_else(|_| cand.clone()));
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
struct LoginUserMeta {
    persona_name: String,
    most_recent: bool,
    timestamp: u64,
}

fn parse_loginusers_vdf(content: &str) -> HashMap<String, LoginUserMeta> {
    let mut out = HashMap::new();
    let tokens = tokenize_text_vdf_spanned(content);
    let Some((_, users_open, users_close)) = find_nested_block(&tokens, &["users"]) else {
        return out;
    };

    for (steamid64_str, open_idx, close_idx) in
        list_direct_child_blocks(&tokens, users_open, users_close)
    {
        let Ok(steamid64) = steamid64_str.parse::<u64>() else {
            continue;
        };
        let Some(account_id_32) = steamid64.checked_sub(STEAM_ID64_BASE) else {
            continue;
        };
        if account_id_32 == 0 || account_id_32 > u32::MAX as u64 {
            continue;
        }
        let pairs = read_direct_string_pairs(&tokens, open_idx, close_idx);
        let mut meta = LoginUserMeta::default();
        for (k, v) in pairs {
            match k.to_ascii_lowercase().as_str() {
                "personaname" => meta.persona_name = v,
                "mostrecent" => meta.most_recent = v == "1",
                "timestamp" => meta.timestamp = v.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
        out.insert(account_id_32.to_string(), meta);
    }

    out
}

/// Discover Steam user accounts under `<steam_root>/userdata/<uid>`, sorted with the most-recently-active account first.
pub fn discover_steam_accounts(steam_root: &Path) -> Vec<SteamAccountInfo> {
    let login_meta = std::fs::read_to_string(steam_root.join("config/loginusers.vdf"))
        .map(|s| parse_loginusers_vdf(&s))
        .unwrap_or_default();

    let userdata_dir = steam_root.join("userdata");
    let Ok(entries) = std::fs::read_dir(&userdata_dir) else {
        return Vec::new();
    };

    let mut accounts_with_mtime: Vec<(SteamAccountInfo, u64)> = Vec::new();

    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let uid = entry.file_name().to_string_lossy().into_owned();
        if uid.is_empty() || uid == "0" || !uid.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }

        let shortcuts_path = p.join("config").join("shortcuts.vdf");
        let shortcuts_exists = shortcuts_path.is_file();
        let shortcuts_mtime = std::fs::metadata(&shortcuts_path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let meta = login_meta.get(&uid);
        let persona_name = meta
            .map(|m| m.persona_name.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Steam 用户 ({})", uid));

        accounts_with_mtime.push((
            SteamAccountInfo {
                account_id: uid,
                persona_name,
                most_recent: meta.map(|m| m.most_recent).unwrap_or(false),
                timestamp: meta.map(|m| m.timestamp).unwrap_or(0),
                shortcuts_vdf_path: shortcuts_path.to_string_lossy().into_owned(),
                shortcuts_exists,
            },
            shortcuts_mtime,
        ));
    }

    accounts_with_mtime.sort_by(|(a, mtime_a), (b, mtime_b)| {
        b.most_recent
            .cmp(&a.most_recent)
            .then_with(|| b.timestamp.cmp(&a.timestamp))
            .then_with(|| mtime_b.cmp(mtime_a))
            .then_with(|| a.account_id.cmp(&b.account_id))
    });

    accounts_with_mtime.into_iter().map(|(a, _)| a).collect()
}

/// Extract natural numeric segments from a tool version string (e.g. `GE-Proton10-4` -> `[10, 4]`)
/// so newer custom GE-Proton builds sort ahead of older ones.
fn extract_version_numbers(name: &str) -> Vec<u32> {
    let mut nums = Vec::new();
    let mut cur: Option<u32> = None;
    for ch in name.chars() {
        if let Some(d) = ch.to_digit(10) {
            cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d));
        } else if let Some(n) = cur.take() {
            nums.push(n);
        }
    }
    if let Some(n) = cur {
        nums.push(n);
    }
    nums
}

/// Returns `true` if a Steam compatibility tool ID / display name identifies open-source `DW-Proton`
/// (which carries the upstream Wine `crypt32.dll` certificate attribute sorting fix for Genshin CN).
pub fn is_dwproton_tool_id(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("dwproton") || lower.contains("dw-proton")
}

fn parse_compatibilitytool_vdf(content: &str, tool_dir: &Path) -> Vec<ProtonToolOption> {
    let tokens = tokenize_text_vdf_spanned(content);
    let Some((_, ct_open, ct_close)) =
        find_nested_block(&tokens, &["compatibilitytools", "compat_tools"])
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (tool_id, open_idx, close_idx) in list_direct_child_blocks(&tokens, ct_open, ct_close) {
        let pairs = read_direct_string_pairs(&tokens, open_idx, close_idx);
        let mut display_name = tool_id.clone();
        let mut from_os = String::new();
        let mut to_os = String::new();
        for (k, v) in pairs {
            match k.to_ascii_lowercase().as_str() {
                "display_name" if !v.trim().is_empty() => display_name = v,
                "from_oslist" => from_os = v.to_ascii_lowercase(),
                "to_oslist" => to_os = v.to_ascii_lowercase(),
                _ => {}
            }
        }
        let valid_from = from_os.is_empty() || from_os.contains("windows");
        let valid_to = to_os.is_empty() || to_os.contains("linux");
        if !valid_from || !valid_to {
            continue;
        }
        let has_proton_bin = tool_dir.join("proton").is_file();
        let is_dw = is_dwproton_tool_id(&tool_id) || is_dwproton_tool_id(&display_name);
        let is_ge = tool_id.to_ascii_lowercase().contains("ge-proton")
            || display_name.to_ascii_lowercase().contains("ge-proton");
        out.push(ProtonToolOption {
            tool_id,
            display_name,
            source: "custom_compat_tool".into(),
            installed: has_proton_bin,
            recommended: false,
            install_path: Some(tool_dir.to_string_lossy().into_owned()),
            steam_appid: None,
            notes: if is_dw {
                "开源社区 DW-Proton（含上游 Wine crypt32.dll 证书排序修复），彻底解决《原神》国服约 1 分钟 mhypbase 闪退（零反作弊绕过）".into()
            } else if is_ge {
                "社区维护 GE-Proton，内置丰富视频解码与 WebView2 补丁，通用兼容性极佳".into()
            } else {
                "用户自定义 Steam 兼容层工具 (compatibilitytools.d)".into()
            },
        });
    }
    out
}

/// Parse `StateFlags` integer from an `appmanifest_*.acf` file (`4` = fully installed;
/// bit `4` set e.g. `4`/`6`/`68` means the installed files are usable on disk).
fn parse_acf_state_flags(content: &str) -> Option<u32> {
    let tokens = tokenize_text_vdf_spanned(content);
    let (_, open_idx, close_idx) = find_nested_block(&tokens, &["AppState"])?;
    for (k, v) in read_direct_string_pairs(&tokens, open_idx, close_idx) {
        if k.eq_ignore_ascii_case("StateFlags") {
            if let Ok(flags) = v.trim().parse::<u32>() {
                return Some(flags);
            }
        }
    }
    None
}

/// Detect whether `Steam Linux Runtime 3.0 (sniper)` (AppID `1628350`) is actually installed on disk
/// and return the path to its `_v2-entry-point` (or `run`) executable when present.
pub fn detect_sniper_runtime(steam_libraries: &[PathBuf]) -> Option<PathBuf> {
    for lib in steam_libraries {
        let common = lib.join("steamapps/common/SteamLinuxRuntime_sniper");
        let v2 = common.join("_v2-entry-point");
        if v2.is_file() {
            return Some(v2);
        }
        let run = common.join("run");
        if run.is_file() {
            return Some(run);
        }
    }
    None
}

/// Discover installed Valve Proton builds (across all Steam libraries) and custom `compatibilitytools.d`
/// builds (such as GE-Proton), verifying actual on-disk `proton` binary existence and manifest `StateFlags`,
/// ordered by recommended priority.
pub fn discover_proton_tools(
    home_dir: &Path,
    steam_root: Option<&Path>,
    steam_libraries: &[PathBuf],
) -> Vec<ProtonToolOption> {
    // Map AppID -> (install_dir_path, actually_ready_on_disk)
    let mut installed_appids: HashMap<u64, (PathBuf, bool)> = HashMap::new();
    for lib in steam_libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.starts_with("appmanifest_") && fname.ends_with(".acf") {
                if let Ok(content) = std::fs::read_to_string(entry.path()) {
                    if let Some(m) = parse_appmanifest_acf(&content, &lib.to_string_lossy()) {
                        let install_p = steamapps.join("common").join(&m.install_dir);
                        let flags_ok = parse_acf_state_flags(&content)
                            .map(|f| (f & 4) != 0)
                            .unwrap_or(true);
                        let proton_bin_ok = install_p.join("proton").is_file();
                        let ready = flags_ok && proton_bin_ok;
                        // Prefer a ready entry if the same AppID somehow appears in two libraries
                        let replace = installed_appids
                            .get(&m.appid)
                            .map(|(_, prev_ready)| ready && !*prev_ready)
                            .unwrap_or(true);
                        if replace {
                            installed_appids.insert(m.appid, (install_p, ready));
                        }
                    }
                }
            }
        }
    }

    let mut ranked: Vec<(u32, Vec<u32>, ProtonToolOption)> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    // 1. Built-in Valve Proton tools found via Steam manifests (verified on disk)
    for &(appid, tool_id, display_name, rank, notes) in BUILTIN_PROTON_TOOLS {
        if let Some((install_path, ready)) = installed_appids.get(&appid) {
            if seen_ids.insert(tool_id.to_string()) {
                let effective_rank = if *ready { rank } else { rank + 200 };
                ranked.push((
                    effective_rank,
                    Vec::new(),
                    ProtonToolOption {
                        tool_id: tool_id.to_string(),
                        display_name: if *ready {
                            display_name.to_string()
                        } else {
                            format!("{} [下载未完成]", display_name)
                        },
                        source: "valve_builtin".into(),
                        installed: *ready,
                        recommended: false,
                        install_path: Some(install_path.to_string_lossy().into_owned()),
                        steam_appid: Some(appid),
                        notes: notes.to_string(),
                    },
                ));
            }
        }
    }

    // 2. Custom compatibility tools (GE-Proton, etc.) in compatibilitytools.d
    let mut compat_roots: Vec<PathBuf> = Vec::new();
    if let Some(root) = steam_root {
        compat_roots.push(root.join("compatibilitytools.d"));
    }
    compat_roots.push(home_dir.join(".local/share/Steam/compatibilitytools.d"));
    compat_roots.push(home_dir.join(".steam/root/compatibilitytools.d"));
    compat_roots.push(PathBuf::from("/usr/share/steam/compatibilitytools.d"));

    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();
    for compat_dir in compat_roots {
        if !compat_dir.is_dir() {
            continue;
        }
        let canon = std::fs::canonicalize(&compat_dir).unwrap_or(compat_dir);
        if !seen_dirs.insert(canon.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&canon) else {
            continue;
        };
        for entry in entries.flatten() {
            let tool_dir = entry.path();
            if !tool_dir.is_dir() {
                continue;
            }
            let vdf_path = tool_dir.join("compatibilitytool.vdf");
            if let Ok(content) = std::fs::read_to_string(&vdf_path) {
                for opt in parse_compatibilitytool_vdf(&content, &tool_dir) {
                    if !opt.installed {
                        continue;
                    }
                    if seen_ids.insert(opt.tool_id.clone()) {
                        let is_dw = is_dwproton_tool_id(&opt.tool_id)
                            || is_dwproton_tool_id(&opt.display_name);
                        let is_ge = opt.tool_id.to_ascii_lowercase().contains("ge-proton");
                        // Installed DW-Proton ranks #1 (5) for Genshin CN crypt32 stability;
                        // GE-Proton ranks right beside Proton Experimental (15).
                        let rank = if is_dw {
                            5
                        } else if is_ge {
                            15
                        } else {
                            85
                        };
                        let ver = extract_version_numbers(&opt.tool_id);
                        ranked.push((rank, ver, opt));
                    }
                }
            }
        }
    }

    // Sort by preference rank ascending, then descending version numbers for GE-Proton, then name
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.tool_id.cmp(&b.2.tool_id))
    });

    let mut result: Vec<ProtonToolOption> = ranked.into_iter().map(|(_, _, opt)| opt).collect();

    // Always ensure `proton_experimental` is selectable as fallback even if Steam hasn't downloaded it yet
    if !seen_ids.contains("proton_experimental") {
        result.push(ProtonToolOption {
            tool_id: "proton_experimental".into(),
            display_name: "Proton Experimental (未安装 · 需先拉取)".into(),
            source: "valve_builtin".into(),
            installed: false,
            recommended: false,
            install_path: None,
            steam_appid: Some(1493710),
            notes: "Valve 官方默认推荐分支；请点上方「一键安装 Proton Experimental」由 Steam 国内源拉取".into(),
        });
    }

    // Mark the top ACTUALLY INSTALLED option (or first fallback) as recommended
    if let Some(first_installed) = result.iter_mut().find(|o| o.installed) {
        first_installed.recommended = true;
    } else if let Some(first) = result.first_mut() {
        first.recommended = true;
    }

    result
}

/// Reap a spawned child process on a lightweight background thread so it never lingers as a zombie (`Z`).
pub fn reap_child_process(mut child: std::process::Child) {
    let _ = std::thread::Builder::new()
        .name("lindeck-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
}

#[cfg(target_os = "linux")]
fn spawn_reaped_detached(mut cmd: std::process::Command, err_prefix: &str) -> CoreResult<()> {
    let child = cmd
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("{}：{}", err_prefix, e)))?;
    reap_child_process(child);
    Ok(())
}

/// Trigger Steam to install an allowlisted official Valve Proton / Steam Linux Runtime tool via `steam://install/<appid>`.
pub fn trigger_steam_install_tool(appid: u64) -> CoreResult<String> {
    if !ALLOWLISTED_STEAM_RUNTIME_APPIDS.contains(&appid) {
        return Err(CoreError::SecurityViolation(format!(
            "AppID {} 不在官方 Proton / Steam Linux Runtime 白名单内，已拒绝安装请求",
            appid
        )));
    }
    let uri = format!("steam://install/{}", appid);
    #[cfg(target_os = "linux")]
    {
        use std::process::Stdio;
        let mut cmd = host_command("steam");
        cmd.arg(&uri)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        spawn_reaped_detached(cmd, "拉起 Steam 安装运行时失败")?;
        Ok(uri)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = uri;
        Err(CoreError::UnsupportedPlatform(
            "安装 Steam Proton 运行时仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Steam Running Detection & Graceful Lifecycle ====================

/// Parse `/proc/<pid>/stat` to determine whether the process is a live (non-zombie, non-dead)
/// `steam` or `steamwebhelper` process.
/// Safely handles process names containing spaces or parentheses by locating the first `(` and final `)`.
pub fn parse_proc_stat_is_alive_steam(stat_content: &str) -> bool {
    let Some(lparen) = stat_content.find('(') else {
        return false;
    };
    let Some(rparen) = stat_content.rfind(')') else {
        return false;
    };
    if rparen <= lparen {
        return false;
    }
    let comm = &stat_content[lparen + 1..rparen];
    if comm != "steam" && comm != "steamwebhelper" {
        return false;
    }
    let after = stat_content[rparen + 1..].trim_start();
    let Some(state) = after.chars().next() else {
        return false;
    };
    state.is_ascii_alphabetic() && !matches!(state, 'Z' | 'X' | 'x')
}

/// Parse `/proc/<pid>/status` (`Name:` and `State:` lines) to check whether the process is a live
/// `steam` or `steamwebhelper` process (returns `Some(false)` for zombie/dead `Z`/`X`/`x`).
pub fn parse_proc_status_is_alive_steam(status_content: &str) -> Option<bool> {
    let mut name: Option<&str> = None;
    let mut state_char: Option<char> = None;
    for line in status_content.lines() {
        if let Some(rest) = line.strip_prefix("Name:") {
            name = Some(rest.trim());
        } else if let Some(rest) = line.strip_prefix("State:") {
            state_char = rest.trim_start().chars().next();
        }
    }
    let comm = name?;
    if comm != "steam" && comm != "steamwebhelper" {
        return Some(false);
    }
    let st = state_char?;
    Some(st.is_ascii_alphabetic() && !matches!(st, 'Z' | 'X' | 'x'))
}

#[cfg(target_os = "linux")]
fn is_proc_pid_alive_steam(proc_dir: &Path) -> bool {
    let stat_alive = std::fs::read_to_string(proc_dir.join("stat"))
        .map(|s| parse_proc_stat_is_alive_steam(&s))
        .ok();
    let status_alive = std::fs::read_to_string(proc_dir.join("status"))
        .ok()
        .and_then(|s| parse_proc_status_is_alive_steam(&s));

    match (stat_alive, status_alive) {
        (Some(false), _) | (_, Some(false)) => false,
        (Some(true), _) | (_, Some(true)) => true,
        _ => false,
    }
}

/// Check whether the Steam client is currently running on Linux.
/// Strictly excludes zombie (`Z`) and dead (`X`/`x`) processes via `/proc/<pid>/stat` and `/proc/<pid>/status`.
#[cfg(target_os = "linux")]
pub fn is_steam_running(home_dir: &Path) -> bool {
    // Fast path 1: check ~/.steam/steam.pid + /proc/<pid>/stat & status
    let pid_file = home_dir.join(".steam/steam.pid");
    if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
        let trimmed = pid_str.trim();
        if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit()) {
            let proc_dir = PathBuf::from("/proc").join(trimmed);
            if is_proc_pid_alive_steam(&proc_dir) {
                return true;
            }
        }
    }

    // Fast path 2: scan /proc/*/stat & status for live "steam" or "steamwebhelper" process
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(pid_s) = fname.to_str() else {
                continue;
            };
            if !pid_s.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if is_proc_pid_alive_steam(&entry.path()) {
                return true;
            }
        }
    }

    false
}

#[cfg(not(target_os = "linux"))]
pub fn is_steam_running(_home_dir: &Path) -> bool {
    false
}

/// Pure helper checking whether raw NUL-delimited `/proc/<pid>/environ` bytes carry
/// leaked AppImage Python environment variables (`PYTHONHOME` / `PYTHONPATH` / `/.mount_`).
pub fn environ_bytes_tainted_by_appimage(environ_bytes: &[u8]) -> bool {
    for entry in environ_bytes.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(entry);
        if (s.starts_with("PYTHONHOME=") || s.starts_with("PYTHONPATH="))
            && s.contains("/.mount_")
        {
            return true;
        }
    }
    false
}

/// Check whether the currently running Steam client process inherited leaked AppImage
/// `PYTHONHOME` / `PYTHONPATH` variables (which break Valve Proton's Python 3 launcher).
#[cfg(target_os = "linux")]
pub fn is_live_steam_env_tainted(home_dir: &Path) -> bool {
    let pid_file = home_dir.join(".steam/steam.pid");
    if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
        let trimmed = pid_str.trim();
        if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit()) {
            let env_path = PathBuf::from("/proc").join(trimmed).join("environ");
            if let Ok(bytes) = std::fs::read(&env_path) {
                if environ_bytes_tainted_by_appimage(&bytes) {
                    return true;
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(pid_s) = fname.to_str() else {
                continue;
            };
            if !pid_s.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
                if comm.trim() == "steam" {
                    if let Ok(bytes) = std::fs::read(entry.path().join("environ")) {
                        if environ_bytes_tainted_by_appimage(&bytes) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

#[cfg(not(target_os = "linux"))]
pub fn is_live_steam_env_tainted(_home_dir: &Path) -> bool {
    false
}

/// Gracefully request Steam to exit via `steam -shutdown` and wait up to `timeout_ms` (default 8000ms).
/// NEVER sends `SIGKILL`. Returns `Ok(true)` if Steam was running and exited cleanly, `Ok(false)` if
/// Steam was already not running, or `Err` if Steam failed to exit within the timeout.
#[cfg(target_os = "linux")]
pub fn shutdown_steam_gracefully(home_dir: &Path, timeout_ms: u64) -> CoreResult<bool> {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    if !is_steam_running(home_dir) {
        return Ok(false);
    }

    let mut cmd = host_command("steam");
    cmd.arg("-shutdown")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    spawn_reaped_detached(cmd, "无法发送 steam -shutdown")?;

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1000));
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        if !is_steam_running(home_dir) {
            // Settle pause so Steam finishes flushing config.vdf & shortcuts.vdf before we write.
            std::thread::sleep(Duration::from_millis(600));
            return Ok(true);
        }
    }

    Err(CoreError::CommandFailed(
        "Steam 未能在 10 秒内完成退出，为防止配置被内存覆盖已中止写入；请手动退出 Steam 后重试".into(),
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn shutdown_steam_gracefully(_home_dir: &Path, _timeout_ms: u64) -> CoreResult<bool> {
    Ok(false)
}

/// Relaunch Steam silently in the background (`steam -silent`) so newly written shortcuts load cleanly.
#[cfg(target_os = "linux")]
pub fn relaunch_steam_silent() -> CoreResult<()> {
    use std::process::Stdio;

    let mut cmd = host_command("steam");
    cmd.arg("-silent")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    spawn_reaped_detached(cmd, "重新启动 Steam 失败")?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn relaunch_steam_silent() -> CoreResult<()> {
    Err(CoreError::UnsupportedPlatform(
        "重新启动 Steam 仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

/// Launch a Steam Non-Steam Game shortcut via `steam steam://rungameid/<id>` (detached).
/// This works in Desktop Mode AND activates Steam Input virtual XInput controller mapping!
#[cfg(target_os = "linux")]
pub fn launch_steam_rungameid(rungameid: u64) -> CoreResult<String> {
    use std::process::Stdio;

    let uri = format!("steam://rungameid/{}", rungameid);
    let mut cmd = host_command("steam");
    cmd.arg(&uri)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    spawn_reaped_detached(cmd, "通过 Steam 启动游戏失败")?;
    Ok(uri)
}

#[cfg(not(target_os = "linux"))]
pub fn launch_steam_rungameid(_rungameid: u64) -> CoreResult<String> {
    Err(CoreError::UnsupportedPlatform(
        "启动 Steam 游戏仅在 SteamOS / Linux 环境下可用".into(),
    ))
}

// ==================== Steam Custom Grid Artwork (`userdata/<uid>/config/grid/`) ====================

/// Maximum accepted image payload for a single Steam custom Grid artwork asset (12 MiB).
pub const MAX_STEAM_GRID_ARTWORK_BYTES: usize = 12 * 1024 * 1024;

/// Supported Steam Non-Steam shortcut Grid artwork slots under `userdata/<uid>/config/grid/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteamGridSlot {
    /// Vertical capsule poster shown in Steam Deck Gaming Mode library (`<appid>p.<ext>`).
    Portrait,
    /// Horizontal grid / recent played cover (`<appid>.<ext>`).
    Landscape,
    /// Hero header background banner (`<appid>_hero.<ext>`).
    Hero,
    /// Transparent game title logo overlay (`<appid>_logo.<ext>`).
    Logo,
    /// Square icon asset (`<appid>_icon.<ext>`).
    Icon,
}

impl SteamGridSlot {
    pub fn filename(self, appid_u32: u32, ext: &str) -> String {
        match self {
            SteamGridSlot::Portrait => format!("{}p.{}", appid_u32, ext),
            SteamGridSlot::Landscape => format!("{}.{}", appid_u32, ext),
            SteamGridSlot::Hero => format!("{}_hero.{}", appid_u32, ext),
            SteamGridSlot::Logo => format!("{}_logo.{}", appid_u32, ext),
            SteamGridSlot::Icon => format!("{}_icon.{}", appid_u32, ext),
        }
    }

    pub const ALL: &'static [SteamGridSlot] = &[
        SteamGridSlot::Portrait,
        SteamGridSlot::Landscape,
        SteamGridSlot::Hero,
        SteamGridSlot::Logo,
        SteamGridSlot::Icon,
    ];
}

/// Detect Steam-compatible image format (`"jpg"` or `"png"`) strictly from magic bytes.
pub fn detect_steam_grid_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("jpg");
    }
    if bytes.len() >= 8 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("png");
    }
    None
}

/// Derive `userdata/<uid>/config/grid/` from a `shortcuts.vdf` file path.
pub fn steam_grid_dir_for_shortcuts(shortcuts_vdf_path: &Path) -> Option<PathBuf> {
    shortcuts_vdf_path.parent().map(|cfg| cfg.join("grid"))
}

/// Atomically write a validated JPEG/PNG image into Steam's `userdata/<uid>/config/grid/` slot,
/// removing any stale file with the opposite extension (`.jpg` vs `.png`) so Steam never shows
/// outdated artwork. Rejects symlinks and oversized payloads.
pub fn write_steam_grid_artwork_file(
    grid_dir: &Path,
    appid_u32: u32,
    slot: SteamGridSlot,
    image_bytes: &[u8],
) -> CoreResult<PathBuf> {
    if image_bytes.is_empty() || image_bytes.len() > MAX_STEAM_GRID_ARTWORK_BYTES {
        return Err(CoreError::InvalidInput(format!(
            "Steam 封面图片体积异常（{} 字节，限制 1..={} 字节）",
            image_bytes.len(),
            MAX_STEAM_GRID_ARTWORK_BYTES
        )));
    }
    let ext = detect_steam_grid_image_ext(image_bytes).ok_or_else(|| {
        CoreError::InvalidInput("Steam 封面图片仅支持有效的 JPEG 或 PNG 文件头".into())
    })?;

    if grid_dir.exists() {
        let meta = std::fs::symlink_metadata(grid_dir)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝向符号链接或非目录写入 Steam 封面目录：{}",
                grid_dir.display()
            )));
        }
    } else {
        std::fs::create_dir_all(grid_dir)?;
    }

    let target = grid_dir.join(slot.filename(appid_u32, ext));
    if target.exists() {
        let meta = std::fs::symlink_metadata(&target)?;
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝覆盖符号链接 Steam 封面文件：{}",
                target.display()
            )));
        }
    }

    let tmp_name = format!(
        ".{}.lindeck.{}.tmp",
        slot.filename(appid_u32, ext),
        uuid::Uuid::new_v4().simple()
    );
    let tmp_path = grid_dir.join(tmp_name);
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(image_bytes)?;
        f.sync_all()?;
    }
    if let Err(err) = std::fs::rename(&tmp_path, &target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    // Remove opposite extension if present (non-symlink only)
    let other_ext = if ext == "jpg" { "png" } else { "jpg" };
    let stale = grid_dir.join(slot.filename(appid_u32, other_ext));
    if let Ok(meta) = std::fs::symlink_metadata(&stale) {
        if meta.file_type().is_file() {
            let _ = std::fs::remove_file(&stale);
        }
    }

    Ok(target)
}

/// Check whether Steam Grid portrait artwork (`<appid>p.jpg` or `<appid>p.png`) exists for `appid_u32`.
pub fn has_steam_grid_portrait(grid_dir: &Path, appid_u32: u32) -> bool {
    ["jpg", "png"].iter().any(|ext| {
        grid_dir
            .join(SteamGridSlot::Portrait.filename(appid_u32, ext))
            .is_file()
    })
}

/// Remove all LinDeck-written custom Steam Grid artwork files for `appid_u32` (never follows symlinks).
pub fn remove_steam_grid_artwork(grid_dir: &Path, appid_u32: u32) -> CoreResult<usize> {
    if !grid_dir.is_dir() {
        return Ok(0);
    }
    let meta = std::fs::symlink_metadata(grid_dir)?;
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝清理符号链接 Steam 封面目录：{}",
            grid_dir.display()
        )));
    }
    let mut removed = 0usize;
    for &slot in SteamGridSlot::ALL {
        for ext in ["jpg", "png"] {
            let p = grid_dir.join(slot.filename(appid_u32, ext));
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if m.file_type().is_file() && std::fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

// ==================== Pure-Rust Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn verifies_ieee_crc32_and_steam_shortcut_appid_and_rungameid() {
        // Standard IEEE 802.3 CRC32 check vectors
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32_ieee(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
        assert_eq!(crc32_ieee(b""), 0x0000_0000);

        // Steam shortcut AppID: CRC32(quoted_exe + app_name) | 0x8000_0000
        let exe = "/home/deck/Games/GenshinImpact/launcher.exe";
        let quoted = "\"/home/deck/Games/GenshinImpact/launcher.exe\"";
        let name = "原神 (国服官服)";
        let expected_appid =
            crc32_ieee(format!("{}{}", quoted, name).as_bytes()) | 0x8000_0000;

        // Unquoted and already-quoted inputs must produce the exact same AppID
        assert_eq!(compute_shortcut_appid(exe, name), expected_appid);
        assert_eq!(compute_shortcut_appid(quoted, name), expected_appid);
        assert_ne!(expected_appid & 0x8000_0000, 0);

        // 64-bit steam://rungameid/ layout: ((appid_u32 as u64) << 32) | 0x0200_0000
        assert_eq!(
            compute_shortcut_rungameid(0x8000_0001),
            0x8000_0001_0200_0000u64
        );
        let rungameid = compute_shortcut_rungameid(expected_appid);
        assert_eq!((rungameid >> 32) as u32, expected_appid);
        assert_eq!(rungameid & 0xFFFF_FFFF, 0x0200_0000);
    }

    #[test]
    fn binary_vdf_round_trip_preserves_unknown_fields_and_untouched_shortcuts() {
        // Construct a realistic binary VDF document with an existing EmuDeck-style shortcut
        // containing unknown keys (including UInt64 and custom string fields).
        let original_doc = vec![(
            "shortcuts".to_string(),
            BinaryVdfValue::Map(vec![(
                "0".to_string(),
                BinaryVdfValue::Map(vec![
                    ("appid".into(), BinaryVdfValue::Int32(-1234567890)),
                    ("AppName".into(), BinaryVdfValue::String("RetroArch".into())),
                    (
                        "Exe".into(),
                        BinaryVdfValue::String("\"/usr/bin/flatpak\"".into()),
                    ),
                    ("StartDir".into(), BinaryVdfValue::String("\"/usr/bin\"".into())),
                    (
                        "CustomEmuDeckTag".into(),
                        BinaryVdfValue::String("preserve-me-verbatim".into()),
                    ),
                    (
                        "CustomU64Meta".into(),
                        BinaryVdfValue::UInt64(0x1122_3344_5566_7788),
                    ),
                    ("AllowDesktopConfig".into(), BinaryVdfValue::Int32(1)),
                    (
                        "tags".into(),
                        BinaryVdfValue::Map(vec![(
                            "0".into(),
                            BinaryVdfValue::String("Emulators".into()),
                        )]),
                    ),
                ]),
            )]),
        )];

        let encoded = serialize_binary_vdf(&original_doc);
        // Must end with two 0x08 terminators (one for "shortcuts" map, one for root)
        assert_eq!(&encoded[encoded.len() - 2..], &[0x08, 0x08]);

        let mut decoded = parse_binary_vdf(&encoded).expect("decode binary VDF");
        assert_eq!(decoded, original_doc);

        // Add Genshin Impact shortcut via upsert
        let added = upsert_shortcut_in_doc(
            &mut decoded,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "原神 (国服官服)".into(),
                exe: "/home/deck/Downloads/miHoYoLauncher_install.exe".into(),
                start_dir: "/home/deck/Downloads".into(),
                icon: None,
                launch_options: Some("STEAM_COMPAT_MOUNTS=/run/media/ %command%".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into(), "原神".into()],
            },
        )
        .expect("upsert genshin");

        assert_eq!(added.index, 1);
        assert!(!added.allow_desktop_config);
        assert!(added.allow_overlay);
        assert_eq!(
            added.launch_options,
            "STEAM_COMPAT_MOUNTS=/run/media/ %command%"
        );

        // Round-trip write & re-parse
        let encoded2 = serialize_binary_vdf(&decoded);
        let mut decoded2 = parse_binary_vdf(&encoded2).expect("re-decode binary VDF");

        // Retarget Genshin shortcut from installer -> installed launcher.exe, preserving exact appid_u32!
        let retargeted = upsert_shortcut_in_doc(
            &mut decoded2,
            &UpsertShortcutParams {
                existing_appid_u32: Some(added.appid_u32),
                app_name: "原神 (国服官服)".into(),
                exe: "/run/media/mmcblk0p1/Games/GenshinImpact/launcher.exe".into(),
                start_dir: "/run/media/mmcblk0p1/Games/GenshinImpact".into(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into()],
            },
        )
        .expect("retarget genshin");

        assert_eq!(retargeted.appid_u32, added.appid_u32);
        assert_eq!(retargeted.rungameid, added.rungameid);
        assert_eq!(
            retargeted.exe_unquoted,
            "/run/media/mmcblk0p1/Games/GenshinImpact/launcher.exe"
        );
        // Existing launch options preserved when None passed
        assert_eq!(
            retargeted.launch_options,
            "STEAM_COMPAT_MOUNTS=/run/media/ %command%"
        );

        // Untouched RetroArch shortcut and its unknown fields MUST still be intact
        let BinaryVdfValue::Map(shortcuts_map) = &decoded2[0].1 else {
            panic!("expected shortcuts map");
        };
        assert_eq!(shortcuts_map.len(), 2);
        assert_eq!(shortcuts_map[0], match &original_doc[0].1 {
            BinaryVdfValue::Map(m) => m[0].clone(),
            _ => unreachable!(),
        });
    }

    #[test]
    fn shortcuts_file_upsert_creates_backup_and_retargets_cleanly() {
        let root = std::env::temp_dir().join(format!("lindeck_vdf_test_{}", Uuid::new_v4()));
        let cfg_dir = root.join("config");
        let shortcuts_path = cfg_dir.join("shortcuts.vdf");

        // 1. Fresh creation (no prior file)
        let first = upsert_shortcut_file(
            &shortcuts_path,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "原神 (国服官服)".into(),
                exe: "/home/deck/Downloads/HoYoPlay_setup.exe".into(),
                start_dir: "/home/deck/Downloads".into(),
                icon: None,
                launch_options: Some("STEAM_COMPAT_MOUNTS=/run/media/ %command%".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into()],
            },
        )
        .expect("create shortcuts.vdf");
        assert!(shortcuts_path.is_file());

        // 2. Retarget -> creates .lindeck.bak backup and keeps exact appid_u32
        let updated = retarget_shortcut_file(
            &shortcuts_path,
            first.appid_u32,
            "/home/deck/Games/GenshinImpact/YuanShen.exe",
            "/home/deck/Games/GenshinImpact",
            Some("原神 · 直启"),
            None,
        )
        .expect("retarget shortcut");

        assert_eq!(updated.appid_u32, first.appid_u32);
        assert_eq!(updated.app_name, "原神 · 直启");
        assert_eq!(
            updated.exe_unquoted,
            "/home/deck/Games/GenshinImpact/YuanShen.exe"
        );
        assert!(cfg_dir.join("shortcuts.vdf.lindeck.bak").is_file());

        // Verify backup still holds the pre-retarget entry
        let backup_entries =
            read_shortcuts_file(&cfg_dir.join("shortcuts.vdf.lindeck.bak")).unwrap();
        assert_eq!(backup_entries.len(), 1);
        assert_eq!(
            backup_entries[0].exe_unquoted,
            "/home/deck/Downloads/HoYoPlay_setup.exe"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn config_vdf_compat_tool_mapping_inserts_updates_and_preserves_other_blocks() {
        let sample_config = r#""InstallConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"AutoUpdateWindowEnabled"		"0"
				"SomeUrlWithSlashes"		"https://store.steampowered.com/app/123"
				"CompatToolMapping"
				{
					"0"
					{
						"name"		"proton_experimental"
						"config"		""
						"priority"		"75"
					}
					"1245620"
					{
						"name"		"proton_9"
						"config"		"custom_flag"
						"priority"		"250"
					}
				}
				"KeepThisSetting"		"true"
			}
		}
	}
}
"#;

        // 1. Insert new Non-Steam AppID mapping
        let after_insert =
            upsert_compat_tool_mapping_in_text(sample_config, 2841234567, "proton_experimental")
                .expect("insert compat mapping");
        assert!(after_insert.contains("\"AutoUpdateWindowEnabled\"\t\t\"0\""));
        assert!(after_insert.contains("\"https://store.steampowered.com/app/123\""));
        assert!(after_insert.contains("\"KeepThisSetting\"\t\t\"true\""));

        let parsed = parse_compat_tool_mapping(&after_insert);
        assert_eq!(parsed.get(&0).unwrap().name, "proton_experimental");
        assert_eq!(parsed.get(&1245620).unwrap().name, "proton_9");
        assert_eq!(parsed.get(&1245620).unwrap().config, "custom_flag");
        assert_eq!(parsed.get(&2841234567).unwrap().name, "proton_experimental");
        assert_eq!(parsed.get(&2841234567).unwrap().priority, "250");

        // 2. Update existing Non-Steam AppID mapping to GE-Proton
        let after_update =
            upsert_compat_tool_mapping_in_text(&after_insert, 2841234567, "GE-Proton9-27")
                .expect("update compat mapping");
        let parsed2 = parse_compat_tool_mapping(&after_update);
        assert_eq!(parsed2.get(&2841234567).unwrap().name, "GE-Proton9-27");
        assert_eq!(parsed2.get(&1245620).unwrap().name, "proton_9");
        assert_eq!(parsed2.get(&1245620).unwrap().config, "custom_flag");
        assert_eq!(parsed2.len(), 3);

        // 3. Updating an entry that has custom config preserves its config value
        let after_update_existing =
            upsert_compat_tool_mapping_in_text(&after_update, 1245620, "proton_10")
                .expect("update existing with config");
        let parsed3 = parse_compat_tool_mapping(&after_update_existing);
        assert_eq!(parsed3.get(&1245620).unwrap().name, "proton_10");
        assert_eq!(parsed3.get(&1245620).unwrap().config, "custom_flag");
    }

    #[test]
    fn config_vdf_creates_compat_tool_mapping_block_when_absent() {
        let minimal = r#""InstallConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"AutoUpdateWindowEnabled"		"0"
			}
		}
	}
}
"#;
        let updated =
            upsert_compat_tool_mapping_in_text(minimal, 2147483649, "proton_10").expect("add block");
        let parsed = parse_compat_tool_mapping(&updated);
        assert_eq!(parsed.get(&2147483649).unwrap().name, "proton_10");
        assert_eq!(parsed.get(&2147483649).unwrap().priority, "250");
        assert!(updated.contains("\"AutoUpdateWindowEnabled\"\t\t\"0\""));
    }

    #[test]
    fn discovers_steam_accounts_and_proton_tools() {
        let root = std::env::temp_dir().join(format!("lindeck_steam_disc_{}", Uuid::new_v4()));
        let steam = root.join(".local/share/Steam");
        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/111111/config")).unwrap();
        std::fs::create_dir_all(steam.join("userdata/222222/config")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/Proton - Experimental")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/Proton 10.0")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/Proton 9.0")).unwrap();
        std::fs::create_dir_all(steam.join("steamapps/common/SteamLinuxRuntime_sniper")).unwrap();
        std::fs::create_dir_all(steam.join("compatibilitytools.d/GE-Proton9-27")).unwrap();
        std::fs::create_dir_all(steam.join("compatibilitytools.d/GE-Proton10-4")).unwrap();

        // Create real stub `proton` executables (and omit for Proton 9.0 to verify incomplete detection!)
        std::fs::write(
            steam.join("steamapps/common/Proton - Experimental/proton"),
            "#!/usr/bin/env python3\n",
        )
        .unwrap();
        std::fs::write(
            steam.join("steamapps/common/Proton 10.0/proton"),
            "#!/usr/bin/env python3\n",
        )
        .unwrap();
        std::fs::write(
            steam.join("steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point"),
            "#!/bin/sh\n",
        )
        .unwrap();
        std::fs::write(
            steam.join("compatibilitytools.d/GE-Proton9-27/proton"),
            "#!/usr/bin/env python3\n",
        )
        .unwrap();
        std::fs::write(
            steam.join("compatibilitytools.d/GE-Proton10-4/proton"),
            "#!/usr/bin/env python3\n",
        )
        .unwrap();

        let id1 = STEAM_ID64_BASE + 111111;
        let id2 = STEAM_ID64_BASE + 222222;
        std::fs::write(
            steam.join("config/loginusers.vdf"),
            format!(
                "\"users\"\n{{\n\t\"{}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"DeckOlder\"\n\t\t\"MostRecent\"\t\t\"0\"\n\t\t\"Timestamp\"\t\t\"1700000000\"\n\t}}\n\t\"{}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"DeckActive\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t\t\"Timestamp\"\t\t\"1750000000\"\n\t}}\n}}\n",
                id1, id2
            ),
        )
        .unwrap();

        std::fs::write(
            steam.join("steamapps/appmanifest_1493710.acf"),
            "\"AppState\" { \"appid\" \"1493710\" \"StateFlags\" \"4\" \"name\" \"Proton Experimental\" \"installdir\" \"Proton - Experimental\" }",
        )
        .unwrap();
        std::fs::write(
            steam.join("steamapps/appmanifest_3658110.acf"),
            "\"AppState\" { \"appid\" \"3658110\" \"StateFlags\" \"4\" \"name\" \"Proton 10.0\" \"installdir\" \"Proton 10.0\" }",
        )
        .unwrap();
        std::fs::write(
            steam.join("steamapps/appmanifest_2805730.acf"),
            "\"AppState\" { \"appid\" \"2805730\" \"StateFlags\" \"1026\" \"name\" \"Proton 9.0\" \"installdir\" \"Proton 9.0\" }",
        )
        .unwrap();
        std::fs::write(
            steam.join("compatibilitytools.d/GE-Proton9-27/compatibilitytool.vdf"),
            "\"compatibilitytools\" { \"compat_tools\" { \"GE-Proton9-27\" { \"display_name\" \"GE-Proton9-27\" \"from_oslist\" \"windows\" \"to_oslist\" \"linux\" } } }",
        )
        .unwrap();
        std::fs::write(
            steam.join("compatibilitytools.d/GE-Proton10-4/compatibilitytool.vdf"),
            "\"compatibilitytools\" { \"compat_tools\" { \"GE-Proton10-4\" { \"display_name\" \"GE-Proton10-4\" \"from_oslist\" \"windows\" \"to_oslist\" \"linux\" } } }",
        )
        .unwrap();

        let accounts = discover_steam_accounts(&steam);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].account_id, "222222");
        assert_eq!(accounts[0].persona_name, "DeckActive");
        assert!(accounts[0].most_recent);

        assert!(detect_sniper_runtime(&[steam.clone()]).is_some());
        assert_eq!(ensure_quoted_vdf_dir("/home/deck/Downloads"), "\"/home/deck/Downloads/\"");
        assert_eq!(ensure_quoted_vdf_dir("\"/home/deck/Downloads/\""), "\"/home/deck/Downloads/\"");

        let tools = discover_proton_tools(&root, Some(&steam), &[steam.clone()]);
        let ids: Vec<&str> = tools.iter().map(|t| t.tool_id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "proton_experimental",
                "GE-Proton10-4",
                "GE-Proton9-27",
                "proton_10",
                "proton_9"
            ]
        );
        assert!(tools[0].recommended);
        assert!(tools[0].installed);
        assert!(!tools[4].installed);
        assert!(!tools[1].recommended);

        // 3. Adding DW-Proton should rank it #1 above Proton Experimental & GE-Proton
        std::fs::create_dir_all(steam.join("compatibilitytools.d/dwproton-11.0-18")).unwrap();
        std::fs::write(
            steam.join("compatibilitytools.d/dwproton-11.0-18/proton"),
            "#!/usr/bin/env python3\n",
        )
        .unwrap();
        std::fs::write(
            steam.join("compatibilitytools.d/dwproton-11.0-18/compatibilitytool.vdf"),
            "\"compatibilitytools\" { \"compat_tools\" { \"dwproton-11.0-18\" { \"display_name\" \"dwproton-11.0-18\" \"from_oslist\" \"windows\" \"to_oslist\" \"linux\" } } }",
        )
        .unwrap();
        let tools_with_dw = discover_proton_tools(&root, Some(&steam), &[steam.clone()]);
        assert_eq!(tools_with_dw[0].tool_id, "dwproton-11.0-18");
        assert!(tools_with_dw[0].recommended);
        assert!(is_dwproton_tool_id(&tools_with_dw[0].tool_id));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn proc_stat_and_status_exclude_zombies_and_dead_steam_processes() {
        // Live sleeping/running steam & steamwebhelper
        assert!(parse_proc_stat_is_alive_steam("1001 (steam) S 1 1001 1001 0 -1 4194304 0"));
        assert!(parse_proc_stat_is_alive_steam("1002 (steamwebhelper) R 1001 1001 1001 0 -1"));
        // Process name with spaces/parens handled safely via final ')'
        assert!(!parse_proc_stat_is_alive_steam("1003 (steam (helper)) S 1 1003"));
        assert!(!parse_proc_stat_is_alive_steam("1004 (bash) S 1 1004"));
        // Zombies & dead processes MUST be excluded
        assert!(!parse_proc_stat_is_alive_steam("1005 (steam) Z 1 1005 1005 0 -1"));
        assert!(!parse_proc_stat_is_alive_steam("1006 (steamwebhelper) Z 1 1006"));
        assert!(!parse_proc_stat_is_alive_steam("1007 (steam) X 1 1007"));
        assert!(!parse_proc_stat_is_alive_steam("1008 (steam) x 1 1008"));

        // /proc/<pid>/status parser
        assert_eq!(
            parse_proc_status_is_alive_steam("Name:\tsteam\nUmask:\t0022\nState:\tS (sleeping)\n"),
            Some(true)
        );
        assert_eq!(
            parse_proc_status_is_alive_steam("Name:\tsteam\nState:\tZ (zombie)\n"),
            Some(false)
        );
        assert_eq!(
            parse_proc_status_is_alive_steam("Name:\tsteamwebhelper\nState:\tX (dead)\n"),
            Some(false)
        );
        assert_eq!(
            parse_proc_status_is_alive_steam("Name:\tnot_steam\nState:\tS (sleeping)\n"),
            Some(false)
        );
    }

    #[test]
    fn deduplicates_duplicate_appid_shortcuts_preserving_index() {
        let dup_doc = vec![(
            "shortcuts".to_string(),
            BinaryVdfValue::Map(vec![
                (
                    "0".to_string(),
                    BinaryVdfValue::Map(vec![
                        ("appid".into(), BinaryVdfValue::Int32(-100)),
                        ("AppName".into(), BinaryVdfValue::String("DupGame".into())),
                        ("Exe".into(), BinaryVdfValue::String("\"\"".into())),
                    ]),
                ),
                (
                    "3".to_string(),
                    BinaryVdfValue::Map(vec![
                        ("appid".into(), BinaryVdfValue::Int32(-100)),
                        ("AppName".into(), BinaryVdfValue::String("DupGame".into())),
                        (
                            "Exe".into(),
                            BinaryVdfValue::String("\"/home/deck/Games/DupGame.exe\"".into()),
                        ),
                    ]),
                ),
                (
                    "5".to_string(),
                    BinaryVdfValue::Map(vec![
                        ("appid".into(), BinaryVdfValue::Int32(-200)),
                        ("AppName".into(), BinaryVdfValue::String("OtherGame".into())),
                        (
                            "Exe".into(),
                            BinaryVdfValue::String("\"/home/deck/Games/Other.exe\"".into()),
                        ),
                    ]),
                ),
            ]),
        )];

        let extracted = extract_shortcuts_from_doc(&dup_doc);
        assert_eq!(extracted.len(), 2);
        // Should keep the entry with a non-empty Exe and preserve its original shortcuts.vdf index (3)
        assert_eq!(extracted[0].appid_u32, (-100i32) as u32);
        assert_eq!(extracted[0].index, 3);
        assert_eq!(extracted[0].exe_unquoted, "/home/deck/Games/DupGame.exe");
        assert_eq!(extracted[1].appid_u32, (-200i32) as u32);
        assert_eq!(extracted[1].index, 5);
    }

    #[test]
    fn reap_child_process_waits_for_exited_child() {
        #[cfg(windows)]
        let mut cmd = crate::core::host_cmd::host_command("cmd");
        #[cfg(windows)]
        cmd.args(["/C", "exit", "0"]);
        #[cfg(not(windows))]
        let mut cmd = crate::core::host_cmd::host_command("true");

        let child = cmd.spawn().expect("spawn trivial process");
        reap_child_process(child);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    #[test]
    fn remove_compat_tool_mapping_removes_entry_preserves_siblings_and_is_idempotent() {
        let sample_config = r#""InstallConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"AutoUpdateWindowEnabled"		"0"
				"SomeUrlWithSlashes"		"https://store.steampowered.com/app/123"
				"CompatToolMapping"
				{
					"0"
					{
						"name"		"proton_experimental"
						"config"		""
						"priority"		"75"
					}
					"2841234567"
					{
						"name"		"proton_experimental"
						"config"		""
						"priority"		"250"
					}
					"1245620"
					{
						"name"		"proton_9"
						"config"		"custom_flag"
						"priority"		"250"
					}
				}
				"KeepThisSetting"		"true"
			}
		}
	}
}
"#;

        // 1. Removing absent entry returns (unchanged, false)
        let (unchanged, removed_absent) =
            remove_compat_tool_mapping_in_text(sample_config, 999999999);
        assert!(!removed_absent);
        assert_eq!(unchanged, sample_config);

        // 2. Removing present entry removes ONLY that block and preserves siblings + unrelated keys
        let (after_remove, removed_present) =
            remove_compat_tool_mapping_in_text(sample_config, 2841234567);
        assert!(removed_present);
        assert!(after_remove.contains("\"AutoUpdateWindowEnabled\"\t\t\"0\""));
        assert!(after_remove.contains("\"https://store.steampowered.com/app/123\""));
        assert!(after_remove.contains("\"KeepThisSetting\"\t\t\"true\""));
        assert!(!after_remove.contains("\"2841234567\""));

        let parsed = parse_compat_tool_mapping(&after_remove);
        assert_eq!(parsed.len(), 2);
        assert!(!parsed.contains_key(&2841234567));
        assert_eq!(parsed.get(&0).unwrap().name, "proton_experimental");
        assert_eq!(parsed.get(&1245620).unwrap().name, "proton_9");
        assert_eq!(parsed.get(&1245620).unwrap().config, "custom_flag");

        // 3. Idempotent re-run returns (identical, false)
        let (after_rerun, removed_again) =
            remove_compat_tool_mapping_in_text(&after_remove, 2841234567);
        assert!(!removed_again);
        assert_eq!(after_rerun, after_remove);

        // 4. Single-line VDF & removing the only entry leave valid VDF
        let single_line = r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" { "2841234567" { "name" "proton_9" "config" "" "priority" "250" } } } } } }"#;
        let (emptied, removed_single) =
            remove_compat_tool_mapping_in_text(single_line, 2841234567);
        assert!(removed_single);
        assert!(parse_compat_tool_mapping(&emptied).is_empty());
        // Upserting after emptying still works cleanly
        let reinserted =
            upsert_compat_tool_mapping_in_text(&emptied, 3111111111, "proton_10").unwrap();
        assert_eq!(
            parse_compat_tool_mapping(&reinserted)
                .get(&3111111111)
                .unwrap()
                .name,
            "proton_10"
        );

        // 5. File helper: absent file -> Ok(false), present entry -> Ok(true) + .lindeck.bak, re-run -> Ok(false)
        let root = std::env::temp_dir().join(format!("lindeck_rm_ctm_{}", Uuid::new_v4()));
        let cfg_dir = root.join("config");
        let cfg_path = cfg_dir.join("config.vdf");

        assert!(!remove_compat_tool_mapping_file(&cfg_path, 2841234567).unwrap());
        assert!(!cfg_path.exists());

        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::write(&cfg_path, sample_config).unwrap();

        assert!(!remove_compat_tool_mapping_file(&cfg_path, 999999999).unwrap());
        assert!(!cfg_dir.join("config.vdf.lindeck.bak").exists());

        assert!(remove_compat_tool_mapping_file(&cfg_path, 2841234567).unwrap());
        assert!(cfg_dir.join("config.vdf.lindeck.bak").is_file());

        let disk_map = read_compat_tool_mapping_file(&cfg_path);
        assert_eq!(disk_map.len(), 2);
        assert!(!disk_map.contains_key(&2841234567));
        assert_eq!(disk_map.get(&1245620).unwrap().config, "custom_flag");

        let backup_map = read_compat_tool_mapping_file(&cfg_dir.join("config.vdf.lindeck.bak"));
        assert!(backup_map.contains_key(&2841234567));

        // Idempotent re-run on disk
        assert!(!remove_compat_tool_mapping_file(&cfg_path, 2841234567).unwrap());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn remove_shortcut_in_doc_and_file_preserves_siblings_and_is_idempotent() {
        let retro_appid = (-1234567890i32) as u32;
        let mut doc: ShortcutsDoc = vec![(
            "shortcuts".to_string(),
            BinaryVdfValue::Map(vec![(
                "0".to_string(),
                BinaryVdfValue::Map(vec![
                    ("appid".into(), BinaryVdfValue::Int32(retro_appid as i32)),
                    ("AppName".into(), BinaryVdfValue::String("RetroArch".into())),
                    (
                        "Exe".into(),
                        BinaryVdfValue::String("\"/usr/bin/flatpak\"".into()),
                    ),
                    ("StartDir".into(), BinaryVdfValue::String("\"/usr/bin/\"".into())),
                    (
                        "CustomEmuDeckTag".into(),
                        BinaryVdfValue::String("preserve-me-verbatim".into()),
                    ),
                    (
                        "CustomU64Meta".into(),
                        BinaryVdfValue::UInt64(0x1122_3344_5566_7788),
                    ),
                ]),
            )]),
        )];

        let psp = upsert_shortcut_in_doc(
            &mut doc,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "PPSSPP · PSP 掌机模式".into(),
                exe: "/home/deck/.local/share/lindeck/emulators/ppsspp/launch-ppsspp.sh".into(),
                start_dir: "/home/deck/.local/share/lindeck/emulators/ppsspp".into(),
                icon: None,
                launch_options: Some("--fullscreen".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec![
                    "LinDeck".into(),
                    "Emulator".into(),
                    "PSP".into(),
                    "NativeLinux".into(),
                ],
            },
        )
        .unwrap();

        let genshin = upsert_shortcut_in_doc(
            &mut doc,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "原神 (国服官服)".into(),
                exe: "/home/deck/Games/GenshinImpact/YuanShen.exe".into(),
                start_dir: "/home/deck/Games/GenshinImpact".into(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into(), "原神".into()],
            },
        )
        .unwrap();

        // 1. Absent AppID returns false without altering doc
        let snapshot_before = doc.clone();
        assert!(!remove_shortcut_in_doc(&mut doc, 0x8000_0042));
        assert_eq!(doc, snapshot_before);

        // 2. Remove middle entry (PPSSPP) -> preserves siblings & unknown fields, renumbers contiguously
        assert!(remove_shortcut_in_doc(&mut doc, psp.appid_u32));
        let encoded = serialize_binary_vdf(&doc);
        let roundtripped = parse_binary_vdf(&encoded).unwrap();
        let extracted = extract_shortcuts_from_doc(&roundtripped);
        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].appid_u32, retro_appid);
        assert_eq!(extracted[0].index, 0);
        assert_eq!(extracted[1].appid_u32, genshin.appid_u32);
        assert_eq!(extracted[1].index, 1);

        // Verify custom unknown fields on untouched RetroArch sibling survived binary round-trip
        let BinaryVdfValue::Map(shortcuts_map) = &roundtripped[0].1 else {
            panic!("expected shortcuts map");
        };
        let BinaryVdfValue::Map(retro_fields) = &shortcuts_map[0].1 else {
            panic!("expected retroarch fields");
        };
        assert_eq!(
            find_field_str(retro_fields, "CustomEmuDeckTag"),
            Some("preserve-me-verbatim")
        );
        assert!(retro_fields.iter().any(|(k, v)| {
            k == "CustomU64Meta" && *v == BinaryVdfValue::UInt64(0x1122_3344_5566_7788)
        }));

        // 3. Idempotent re-run returns false
        assert!(!remove_shortcut_in_doc(&mut doc, psp.appid_u32));

        // 4. File helper: absent file -> Ok(false), present -> Ok(true) + .lindeck.bak, re-run -> Ok(false)
        let root = std::env::temp_dir().join(format!("lindeck_rm_sc_{}", Uuid::new_v4()));
        let cfg_dir = root.join("config");
        let sc_path = cfg_dir.join("shortcuts.vdf");

        assert!(!remove_shortcut_in_file(&sc_path, psp.appid_u32).unwrap());
        assert!(!sc_path.exists());

        let first = upsert_shortcut_file(
            &sc_path,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "PPSSPP · PSP 掌机模式".into(),
                exe: "/home/deck/.local/share/lindeck/emulators/ppsspp/launch-ppsspp.sh".into(),
                start_dir: "/home/deck/.local/share/lindeck/emulators/ppsspp".into(),
                icon: None,
                launch_options: Some("--fullscreen".into()),
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into(), "PSP".into(), "NativeLinux".into()],
            },
        )
        .unwrap();
        let second = upsert_shortcut_file(
            &sc_path,
            &UpsertShortcutParams {
                existing_appid_u32: None,
                app_name: "原神 (国服官服)".into(),
                exe: "/home/deck/Games/GenshinImpact/YuanShen.exe".into(),
                start_dir: "/home/deck/Games/GenshinImpact".into(),
                icon: None,
                launch_options: None,
                allow_desktop_config: false,
                allow_overlay: true,
                tags: vec!["LinDeck".into()],
            },
        )
        .unwrap();

        assert!(!remove_shortcut_in_file(&sc_path, 0x8000_0099).unwrap());
        assert!(remove_shortcut_in_file(&sc_path, first.appid_u32).unwrap());
        assert!(cfg_dir.join("shortcuts.vdf.lindeck.bak").is_file());

        let after_disk = read_shortcuts_file(&sc_path).unwrap();
        assert_eq!(after_disk.len(), 1);
        assert_eq!(after_disk[0].appid_u32, second.appid_u32);

        let backup_disk = read_shortcuts_file(&cfg_dir.join("shortcuts.vdf.lindeck.bak")).unwrap();
        assert_eq!(backup_disk.len(), 2);

        // Idempotent re-run on disk
        assert!(!remove_shortcut_in_file(&sc_path, first.appid_u32).unwrap());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn steam_grid_artwork_writes_replaces_and_cleans_all_slots() {
        let root = std::env::temp_dir().join(format!("lindeck_grid_{}", Uuid::new_v4()));
        let grid_dir = root.join("config/grid");
        let appid: u32 = 0x9123_4567;

        let fake_jpg = [0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
        let fake_png = [0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00];

        assert_eq!(detect_steam_grid_image_ext(&fake_jpg), Some("jpg"));
        assert_eq!(detect_steam_grid_image_ext(&fake_png), Some("png"));
        assert_eq!(detect_steam_grid_image_ext(b"RIFF\x00\x00\x00\x00WEBP"), None);
        assert!(!has_steam_grid_portrait(&grid_dir, appid));

        // Reject invalid header
        assert!(write_steam_grid_artwork_file(
            &grid_dir,
            appid,
            SteamGridSlot::Portrait,
            b"not-an-image",
        )
        .is_err());

        // Write JPEG portrait, then replace with PNG and verify stale .jpg is removed
        let p_jpg = write_steam_grid_artwork_file(
            &grid_dir,
            appid,
            SteamGridSlot::Portrait,
            &fake_jpg,
        )
        .unwrap();
        assert!(p_jpg.ends_with(format!("{}p.jpg", appid)));
        assert!(has_steam_grid_portrait(&grid_dir, appid));

        let p_png = write_steam_grid_artwork_file(
            &grid_dir,
            appid,
            SteamGridSlot::Portrait,
            &fake_png,
        )
        .unwrap();
        assert!(p_png.ends_with(format!("{}p.png", appid)));
        assert!(!p_jpg.exists());

        let hero = write_steam_grid_artwork_file(
            &grid_dir,
            appid,
            SteamGridSlot::Hero,
            &fake_jpg,
        )
        .unwrap();
        assert!(hero.ends_with(format!("{}_hero.jpg", appid)));

        let removed = remove_steam_grid_artwork(&grid_dir, appid).unwrap();
        assert_eq!(removed, 2);
        assert!(!has_steam_grid_portrait(&grid_dir, appid));

        let _ = std::fs::remove_dir_all(&root);
    }
}
