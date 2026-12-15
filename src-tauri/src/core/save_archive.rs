//! Security-hardened pure-Rust ZIP & save backup/restore engine.
//!
//! Shared across console save managers (e.g. PSP `memstick` and PS4 / Bloodborne saves):
//! - Zero external binaries required for creating or extracting Stored (PKWARE 2.0) ZIP archives.
//! - Pass-1 + Pass-2 CRC32 verification during archive creation to detect concurrent in-place
//!   save file mutations while a game or emulator is still running.
//! - Strict ZIP Central Directory validation: rejects encryption, unsupported compression methods,
//!   Unix (`host_os == 3`) AND macOS/Darwin (`host_os == 19`) symlinks/FIFOs/devices/sockets,
//!   Zip-Slip (`..`, leading `/`, Windows drive letters, control chars, empty segments), and
//!   oversized payloads.
//! - Isolated RAII [`StagingDirGuard`] + incremental parent-component symlink verification and
//!   atomic sibling `.tmp` rename via [`safe_install_staged_file`].

#[cfg(target_os = "linux")]
use crate::core::archive::{extract_archive_windows_style, inspect_archive_with_entry_limit};
use crate::core::error::{CoreError, CoreResult};
use chrono::{Datelike, Timelike, Utc};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Hard sanity cap on ZIP32 Central Directory entries accepted by [`parse_zip_central_directory`].
pub const MAX_ZIP_CD_SANITY_ENTRIES: usize = 50_000;

/// Maximum ZIP Central Directory byte size read into memory (32 MiB).
const MAX_ZIP_CENTRAL_DIR_BYTES: u32 = 32 * 1024 * 1024;

/// Maximum total uncompressed size for ZIP32 Stored backups (2 GiB, ZIP32-safe).
const MAX_STORED_ZIP_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

// ==================== Streaming IEEE 802.3 CRC32 ====================

const fn build_crc32_ieee_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (c & 1) != 0 {
                c = 0xEDB8_8320 ^ (c >> 1);
            } else {
                c >>= 1;
            }
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

const CRC32_IEEE_TABLE: [u32; 256] = build_crc32_ieee_table();

/// Streaming IEEE 802.3 CRC32 hasher matching PKWARE ZIP CRC32.
#[derive(Debug, Clone)]
pub struct Crc32Hasher {
    state: u32,
}

impl Default for Crc32Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32Hasher {
    pub fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.state;
        for &b in data {
            let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
            crc = (crc >> 8) ^ CRC32_IEEE_TABLE[idx];
        }
        self.state = crc;
    }

    pub fn finalize(self) -> u32 {
        !self.state
    }
}

/// Compute DOS `(time, date)` fields for ZIP headers from current UTC timestamp.
pub fn current_dos_date_time() -> (u16, u16) {
    let now = Utc::now();
    let year = now.year().clamp(1980, 2107) as u16;
    let month = now.month().clamp(1, 12) as u16;
    let day = now.day().clamp(1, 31) as u16;
    let hour = now.hour().min(23) as u16;
    let min = now.minute().min(59) as u16;
    let sec_half = (now.second().min(59) / 2) as u16;

    let dos_time = (hour << 11) | (min << 5) | sec_half;
    let dos_date = ((year - 1980) << 9) | (month << 5) | day;
    (dos_time, dos_date)
}

/// Reject overwriting or traversing a symlink target using `symlink_metadata`.
pub fn ensure_not_symlink(path: &Path) -> CoreResult<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：拒绝操作符号链接目标 '{}'",
                path.display()
            )));
        }
    }
    Ok(())
}

// ==================== ZIP Central Directory & Security Policy ====================

/// Parsed ZIP Central Directory entry metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipCdEntry {
    pub name: String,
    pub compression_method: u16,
    pub flags: u16,
    pub crc32: u32,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub local_header_offset: u32,
    pub version_made_by: u16,
    pub external_attrs: u32,
}

/// Allowed ZIP compression methods under a [`ZipSecurityPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipCompressionPolicy {
    /// Only method `0` (Stored, zero external extractor required).
    StoredOnly,
    /// Method `0` (Stored) or method `8` (Deflate).
    StoredOrDeflate,
}

/// Security limits enforced when inspecting or extracting a backup ZIP archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipSecurityPolicy {
    pub max_entries: usize,
    pub max_total_uncompressed_bytes: u64,
    pub max_single_file_bytes: u64,
    pub compression: ZipCompressionPolicy,
}

impl Default for ZipSecurityPolicy {
    fn default() -> Self {
        Self {
            max_entries: 10_000,
            max_total_uncompressed_bytes: MAX_STORED_ZIP_TOTAL_BYTES,
            max_single_file_bytes: MAX_STORED_ZIP_TOTAL_BYTES,
            compression: ZipCompressionPolicy::StoredOrDeflate,
        }
    }
}

/// Normalize and strictly validate a relative POSIX entry path inside a ZIP archive.
///
/// Rejects empty strings, NUL/control characters, absolute paths, Windows drive letters,
/// `..` traversal components, and empty segments (`a//b`); normalizes `\` to `/` and returns
/// `(clean_rel, is_dir)`.
pub fn normalize_and_validate_zip_rel_path(
    raw_name: &str,
    is_dir_hint: bool,
) -> CoreResult<(String, bool)> {
    if raw_name.is_empty() || raw_name.contains('\0') || raw_name.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：备份包条目路径为空或包含非法控制字符".into(),
        ));
    }

    let norm = raw_name.replace('\\', "/");
    let mut stripped = norm.as_str();
    while let Some(rest) = stripped.strip_prefix("./") {
        stripped = rest;
    }

    if stripped.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含绝对路径条目（Zip-Slip 风险）：{}",
            raw_name
        )));
    }
    if stripped.len() >= 2
        && stripped.as_bytes()[0].is_ascii_alphabetic()
        && stripped.as_bytes()[1] == b':'
    {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含盘符路径条目（Zip-Slip 风险）：{}",
            raw_name
        )));
    }

    let is_dir = is_dir_hint || stripped.ends_with('/');
    let body = stripped.strip_suffix('/').unwrap_or(stripped);
    if body.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含无效空条目：{}",
            raw_name
        )));
    }

    let mut segs: Vec<&str> = Vec::new();
    for seg in body.split('/') {
        if seg.is_empty() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份包条目包含非法空路径段：{}",
                raw_name
            )));
        }
        if seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份包包含路径穿越 '..'（Zip-Slip 风险）：{}",
                raw_name
            )));
        }
        segs.push(seg);
    }

    if segs.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含无效空条目：{}",
            raw_name
        )));
    }

    Ok((segs.join("/"), is_dir))
}

/// Strictly validate a ZIP Central Directory entry against [`ZipSecurityPolicy`].
///
/// Enforces:
/// - No encryption (`flags & 0x0001 != 0`).
/// - Allowed compression method (`StoredOnly` => `0`; `StoredOrDeflate` => `0 | 8`).
/// - Unix file-type allowlist (`0o100000` regular file or `0o040000` directory) for BOTH
///   Unix (`host_os == 3`) AND macOS/Darwin (`host_os == 19`), rejecting symlinks (`0o120000`),
///   FIFOs, device nodes, and sockets.
/// - Safe normalized relative path via [`normalize_and_validate_zip_rel_path`].
/// - `entry.uncompressed_size <= policy.max_single_file_bytes`.
pub fn validate_zip_cd_entry_security(
    entry: &ZipCdEntry,
    policy: &ZipSecurityPolicy,
) -> CoreResult<(String, bool)> {
    if (entry.flags & 0x0001) != 0 {
        return Err(CoreError::InvalidInput(
            "暂不支持恢复加密的 ZIP 存档备份包".into(),
        ));
    }

    let method_ok = match policy.compression {
        ZipCompressionPolicy::StoredOnly => entry.compression_method == 0,
        ZipCompressionPolicy::StoredOrDeflate => matches!(entry.compression_method, 0 | 8),
    };
    if !method_ok {
        return Err(CoreError::InvalidInput(format!(
            "暂不支持的 ZIP 压缩方式 (method={})：{}",
            entry.compression_method, entry.name
        )));
    }

    let host_os = entry.version_made_by >> 8;
    let unix_mode = entry.external_attrs >> 16;
    let unix_ftype = unix_mode & 0o170000;
    // Reject Windows/DOS/NTFS/VFAT reparse points (symlinks / junctions, FILE_ATTRIBUTE_REPARSE_POINT = 0x0400).
    if matches!(host_os, 0 | 10 | 11 | 14) && (entry.external_attrs & 0x0400) != 0 {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含 Windows 重解析点/符号链接条目 '{}' (host_os={}, attrs=0x{:08x})，已拒绝恢复",
            entry.name, host_os, entry.external_attrs
        )));
    }
    // Enforce POSIX file-type allowlist (`0o100000` regular / `0o040000` dir) whenever any non-zero
    // POSIX file-type bits are set in `external_attrs >> 16`, even if `host_os` is spoofed outside {3, 19}.
    if unix_ftype != 0 && !matches!(unix_ftype, 0o100000 | 0o040000) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包包含符号链接或特殊文件条目 '{}' (host_os={}, mode=0o{:o})，已拒绝恢复",
            entry.name, host_os, unix_mode
        )));
    }

    let is_dir_hint = (unix_ftype == 0o040000)
        || (matches!(host_os, 0 | 10 | 11 | 14) && (entry.external_attrs & 0x10) != 0);

    let (clean_rel, is_dir) = normalize_and_validate_zip_rel_path(&entry.name, is_dir_hint)?;

    if (entry.uncompressed_size as u64) > policy.max_single_file_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：备份包条目 '{}' 体积 ({} 字节) 超出单文件上限 ({} 字节)",
            entry.name, entry.uncompressed_size, policy.max_single_file_bytes
        )));
    }

    Ok((clean_rel, is_dir))
}

/// Parse ZIP End-of-Central-Directory (EOCD) and Central Directory entries with an explicit
/// upper bound on entry count, returning `(file_len, entries)`.
pub fn parse_zip_central_directory_with_limit(
    f: &mut std::fs::File,
    max_entries: usize,
) -> CoreResult<(u64, Vec<ZipCdEntry>)> {
    let file_len = f.metadata()?.len();
    if file_len < 22 {
        return Err(CoreError::InvalidInput(
            "不是有效的 ZIP 备份文件（文件过小）".into(),
        ));
    }

    let search_len = file_len.min(65_535 + 22) as usize;
    let search_start = file_len - (search_len as u64);
    f.seek(SeekFrom::Start(search_start))?;
    let mut tail = vec![0u8; search_len];
    f.read_exact(&mut tail)?;

    let mut eocd_off_in_tail: Option<usize> = None;
    let mut pos = search_len.saturating_sub(22);
    loop {
        if tail[pos..pos + 4] == [0x50, 0x4B, 0x05, 0x06] {
            let comment_len = u16::from_le_bytes([tail[pos + 20], tail[pos + 21]]) as usize;
            if pos + 22 + comment_len == search_len {
                eocd_off_in_tail = Some(pos);
                break;
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }

    let Some(eocd_pos) = eocd_off_in_tail else {
        return Err(CoreError::InvalidInput(
            "无法解析 ZIP 中央目录结束标记（EOCD），文件可能已损坏".into(),
        ));
    };
    let eocd = &tail[eocd_pos..eocd_pos + 22];
    let disk_num = u16::from_le_bytes([eocd[4], eocd[5]]);
    let cd_disk = u16::from_le_bytes([eocd[6], eocd[7]]);
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]);
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]);
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]);

    if disk_num != 0 || cd_disk != 0 {
        return Err(CoreError::InvalidInput("不支持分卷 ZIP 存档备份包".into()));
    }
    if total_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err(CoreError::InvalidInput(
            "不支持 ZIP64 超大存档备份包（上限 2 GB）".into(),
        ));
    }
    if (total_entries as usize) > max_entries {
        return Err(CoreError::SecurityViolation(format!(
            "备份包条目数 ({}) 超过安全上限 ({})",
            total_entries, max_entries
        )));
    }
    let cd_end = (cd_offset as u64)
        .checked_add(cd_size as u64)
        .ok_or_else(|| CoreError::SecurityViolation("ZIP 中央目录偏移溢出".into()))?;
    if cd_end > file_len || cd_size > MAX_ZIP_CENTRAL_DIR_BYTES {
        return Err(CoreError::InvalidInput("ZIP 中央目录区域越界或损坏".into()));
    }

    f.seek(SeekFrom::Start(cd_offset as u64))?;
    let mut cd_buf = vec![0u8; cd_size as usize];
    f.read_exact(&mut cd_buf)?;

    let mut entries = Vec::with_capacity(total_entries as usize);
    let mut cursor = 0usize;
    for _ in 0..total_entries {
        if cursor + 46 > cd_buf.len() {
            return Err(CoreError::InvalidInput("ZIP 中央目录条目截断".into()));
        }
        let hdr = &cd_buf[cursor..cursor + 46];
        if hdr[0..4] != [0x50, 0x4B, 0x01, 0x02] {
            return Err(CoreError::InvalidInput("ZIP 中央目录条目签名无效".into()));
        }
        let version_made_by = u16::from_le_bytes([hdr[4], hdr[5]]);
        let flags = u16::from_le_bytes([hdr[8], hdr[9]]);
        let compression_method = u16::from_le_bytes([hdr[10], hdr[11]]);
        let crc32 = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
        let compressed_size = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
        let uncompressed_size = u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]]);
        let name_len = u16::from_le_bytes([hdr[28], hdr[29]]) as usize;
        let extra_len = u16::from_le_bytes([hdr[30], hdr[31]]) as usize;
        let comment_len = u16::from_le_bytes([hdr[32], hdr[33]]) as usize;
        let external_attrs = u32::from_le_bytes([hdr[38], hdr[39], hdr[40], hdr[41]]);
        let local_header_offset = u32::from_le_bytes([hdr[42], hdr[43], hdr[44], hdr[45]]);

        let name_start = cursor + 46;
        let next_cursor = name_start
            .checked_add(name_len)
            .and_then(|v| v.checked_add(extra_len))
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| CoreError::InvalidInput("ZIP 条目长度溢出".into()))?;
        if next_cursor > cd_buf.len() {
            return Err(CoreError::InvalidInput("ZIP 中央目录文件名区域越界".into()));
        }
        let name = String::from_utf8_lossy(&cd_buf[name_start..name_start + name_len]).into_owned();
        entries.push(ZipCdEntry {
            name,
            compression_method,
            flags,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            version_made_by,
            external_attrs,
        });
        cursor = next_cursor;
    }

    Ok((file_len, entries))
}

/// Parse ZIP EOCD and Central Directory with default sanity entry bound ([`MAX_ZIP_CD_SANITY_ENTRIES`]).
pub fn parse_zip_central_directory(f: &mut std::fs::File) -> CoreResult<(u64, Vec<ZipCdEntry>)> {
    parse_zip_central_directory_with_limit(f, MAX_ZIP_CD_SANITY_ENTRIES)
}

fn locate_stored_entry_data_start(
    f: &mut std::fs::File,
    file_len: u64,
    entry: &ZipCdEntry,
) -> CoreResult<u64> {
    if entry.compression_method != 0 {
        return Err(CoreError::InvalidInput("条目非 Stored 压缩方式".into()));
    }
    if entry.compressed_size != entry.uncompressed_size {
        return Err(CoreError::InvalidInput("ZIP Stored 条目大小不一致".into()));
    }
    let lfh_off = entry.local_header_offset as u64;
    let lfh_end = lfh_off
        .checked_add(30)
        .ok_or_else(|| CoreError::InvalidInput("ZIP 本地文件头偏移溢出".into()))?;
    if lfh_end > file_len {
        return Err(CoreError::InvalidInput("ZIP 本地文件头越界".into()));
    }
    f.seek(SeekFrom::Start(lfh_off))?;
    let mut lfh = [0u8; 30];
    f.read_exact(&mut lfh)?;
    if lfh[0..4] != [0x50, 0x4B, 0x03, 0x04] {
        return Err(CoreError::InvalidInput("ZIP 本地文件头签名无效".into()));
    }
    let lfh_name_len = u16::from_le_bytes([lfh[26], lfh[27]]) as u64;
    let lfh_extra_len = u16::from_le_bytes([lfh[28], lfh[29]]) as u64;
    let data_start = lfh_off
        .checked_add(30)
        .and_then(|v| v.checked_add(lfh_name_len))
        .and_then(|v| v.checked_add(lfh_extra_len))
        .ok_or_else(|| CoreError::InvalidInput("ZIP 数据偏移溢出".into()))?;
    let data_end = data_start
        .checked_add(entry.uncompressed_size as u64)
        .ok_or_else(|| CoreError::InvalidInput("ZIP 数据长度溢出".into()))?;
    if data_end > file_len {
        return Err(CoreError::InvalidInput("ZIP 条目数据区越界".into()));
    }
    Ok(data_start)
}

/// Read a bounded small Stored ZIP entry (e.g. backup metadata JSON) into memory and verify CRC32.
pub fn read_stored_zip_entry_bytes(
    f: &mut std::fs::File,
    file_len: u64,
    entry: &ZipCdEntry,
    max_bytes: usize,
) -> CoreResult<Vec<u8>> {
    let size = entry.uncompressed_size as usize;
    if size > max_bytes {
        return Err(CoreError::InvalidInput(
            "条目体积超出内存读取限制".into(),
        ));
    }
    let data_start = locate_stored_entry_data_start(f, file_len, entry)?;
    f.seek(SeekFrom::Start(data_start))?;
    let mut data = vec![0u8; size];
    f.read_exact(&mut data)?;

    let mut crc = Crc32Hasher::new();
    crc.update(&data);
    if crc.finalize() != entry.crc32 {
        return Err(CoreError::SecurityViolation(format!(
            "备份包内文件 '{}' CRC32 校验失败，文件可能已损坏",
            entry.name
        )));
    }
    Ok(data)
}

/// Stream-extract a single Stored ZIP entry to `dest_path`, verifying local header signature,
/// exact length, and IEEE CRC32 before returning `Ok(())`.
pub fn stream_extract_stored_zip_entry(
    f: &mut std::fs::File,
    file_len: u64,
    entry: &ZipCdEntry,
    dest_path: &Path,
) -> CoreResult<()> {
    let data_start = locate_stored_entry_data_start(f, file_len, entry)?;
    let data_len = entry.uncompressed_size as u64;

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ensure_not_symlink(dest_path)?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest_path)?;

    let stream_res = (|| -> CoreResult<u32> {
        f.seek(SeekFrom::Start(data_start))?;
        let mut remaining = data_len;
        let mut crc = Crc32Hasher::new();
        let mut buf = vec![0u8; 256 * 1024];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            f.read_exact(&mut buf[..to_read])?;
            crc.update(&buf[..to_read]);
            out.write_all(&buf[..to_read])?;
            remaining -= to_read as u64;
        }
        out.flush()?;
        Ok(crc.finalize())
    })();

    drop(out);

    match stream_res {
        Ok(actual_crc) if actual_crc == entry.crc32 => Ok(()),
        Ok(_) => {
            let _ = std::fs::remove_file(dest_path);
            Err(CoreError::SecurityViolation(format!(
                "备份包内文件 '{}' CRC32 校验失败，已中止恢复",
                entry.name
            )))
        }
        Err(e) => {
            let _ = std::fs::remove_file(dest_path);
            Err(e)
        }
    }
}

// ==================== Non-Symlink File Collector & Pure-Rust Stored ZIP Writer ====================

fn collect_regular_files_recursive(
    cur_dir: &Path,
    cur_prefix: &str,
    depth: usize,
    max_depth: usize,
    max_entries: usize,
    out: &mut Vec<(String, PathBuf)>,
) -> CoreResult<()> {
    if depth > max_depth {
        return Ok(());
    }
    let rd = std::fs::read_dir(cur_dir)?;
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let p = entry.path();
        let meta = std::fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：拒绝备份符号链接路径 '{}'",
                p.display()
            )));
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        let rel = if cur_prefix.is_empty() {
            name
        } else {
            format!("{}/{}", cur_prefix, name)
        };
        if meta.is_dir() {
            collect_regular_files_recursive(&p, &rel, depth + 1, max_depth, max_entries, out)?;
        } else if meta.is_file() {
            if out.len() >= max_entries {
                return Err(CoreError::SecurityViolation(format!(
                    "待备份文件总数超过安全上限 ({})",
                    max_entries
                )));
            }
            out.push((rel, p));
        }
    }
    Ok(())
}

/// Recursively collect regular non-symlink files under `base_dir` for ZIP archiving.
///
/// - Checks `symlink_metadata(base_dir)` FIRST (`CoreError::SecurityViolation` if symlink,
///   `Ok(())` if `NotFound` or non-dir).
/// - Rejects any symlinked subdirectory or file encountered during traversal.
/// - Produces deterministically sorted `(zip_rel_path, disk_path)` pairs.
pub fn collect_regular_files_non_symlink(
    base_dir: &Path,
    zip_prefix: &str,
    max_depth: usize,
    max_entries: usize,
    out: &mut Vec<(String, PathBuf)>,
) -> CoreResult<()> {
    let base_meta = match std::fs::symlink_metadata(base_dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(CoreError::Io(e)),
    };
    if base_meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝从符号链接目录 '{}' 收集备份文件",
            base_dir.display()
        )));
    }
    if !base_meta.is_dir() {
        return Ok(());
    }

    let clean_prefix = zip_prefix.trim_matches('/');
    collect_regular_files_recursive(base_dir, clean_prefix, 0, max_depth, max_entries, out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(())
}

/// Write a standard PKWARE 2.0 Stored `.zip` archive atomically using pure Rust while strictly
/// enforcing a [`ZipSecurityPolicy`] on entry count, single-file size, and total uncompressed size.
///
/// - Writes `extra_memory_entries` (e.g. manifest JSON) and streams `entries` from disk in
///   256 KiB chunks with **Pass-1 + Pass-2 CRC32 equality verification** to catch concurrent
///   in-place save file mutations.
/// - Re-opens and validates the written `.tmp` archive's Central Directory against `policy`
///   BEFORE atomically renaming to `dest_zip`, guaranteeing every created backup satisfies the
///   matching restore policy.
/// - Returns `(zip_size_bytes, total_uncompressed_bytes)`.
pub fn write_stored_zip_archive_with_policy(
    dest_zip: &Path,
    entries: &[(String, PathBuf)],
    extra_memory_entries: &[(&str, &[u8])],
    policy: &ZipSecurityPolicy,
) -> CoreResult<(u64, u64)> {
    let effective_max_entries = policy.max_entries.min(MAX_ZIP_CD_SANITY_ENTRIES);
    let effective_max_total = policy
        .max_total_uncompressed_bytes
        .min(MAX_STORED_ZIP_TOTAL_BYTES);
    let effective_max_single = policy.max_single_file_bytes.min(effective_max_total);

    let total_planned = entries
        .len()
        .checked_add(extra_memory_entries.len())
        .ok_or_else(|| CoreError::InvalidInput("ZIP 条目数量溢出".into()))?;
    if total_planned > effective_max_entries {
        return Err(CoreError::SecurityViolation(format!(
            "待备份文件过多（{} 个，安全上限 {} 个）",
            total_planned, effective_max_entries
        )));
    }

    ensure_not_symlink(dest_zip)?;
    let parent = dest_zip
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无效的备份目标路径".into()))?;
    std::fs::create_dir_all(parent)?;

    let (dos_time, dos_date) = current_dos_date_time();
    let tmp_zip = parent.join(format!(".backup-{}.tmp", uuid::Uuid::new_v4()));

    struct WrittenCdRec {
        name_bytes: Vec<u8>,
        crc32: u32,
        size: u32,
        local_offset: u32,
    }

    let write_res: CoreResult<(u64, u64)> = (|| {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_zip)?;
        let mut offset: u64 = 0;
        let mut total_uncompressed: u64 = 0;
        let mut cd_records: Vec<WrittenCdRec> = Vec::with_capacity(total_planned);
        let mut buf = vec![0u8; 256 * 1024];

        let write_lfh = |writer: &mut std::fs::File,
                         name_bytes: &[u8],
                         crc32: u32,
                         size: u32|
         -> CoreResult<u64> {
            let name_len = u16::try_from(name_bytes.len())
                .map_err(|_| CoreError::InvalidInput("ZIP 条目路径过长".into()))?;
            let mut lfh = [0u8; 30];
            lfh[0..4].copy_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
            lfh[4..6].copy_from_slice(&20u16.to_le_bytes()); // version needed 2.0
            lfh[6..8].copy_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
            lfh[8..10].copy_from_slice(&0u16.to_le_bytes()); // method 0 (Stored)
            lfh[10..12].copy_from_slice(&dos_time.to_le_bytes());
            lfh[12..14].copy_from_slice(&dos_date.to_le_bytes());
            lfh[14..18].copy_from_slice(&crc32.to_le_bytes());
            lfh[18..22].copy_from_slice(&size.to_le_bytes());
            lfh[22..26].copy_from_slice(&size.to_le_bytes());
            lfh[26..28].copy_from_slice(&name_len.to_le_bytes());
            lfh[28..30].copy_from_slice(&0u16.to_le_bytes());
            writer.write_all(&lfh)?;
            writer.write_all(name_bytes)?;
            Ok(30 + name_bytes.len() as u64)
        };

        // 1. Write in-memory metadata entries (e.g. manifest JSON)
        for &(raw_name, payload) in extra_memory_entries {
            let (clean_rel, is_dir) = normalize_and_validate_zip_rel_path(raw_name, false)?;
            if is_dir {
                return Err(CoreError::InvalidInput(format!(
                    "内存 ZIP 条目不能为目录路径：{}",
                    raw_name
                )));
            }
            let payload_len = payload.len() as u64;
            if payload_len > effective_max_single {
                return Err(CoreError::SecurityViolation(format!(
                    "备份元数据条目 '{}' 体积 ({} 字节) 超过单文件安全上限 ({} 字节)",
                    clean_rel, payload_len, effective_max_single
                )));
            }
            let size = u32::try_from(payload.len())
                .map_err(|_| CoreError::InvalidInput("ZIP 内存条目体积溢出".into()))?;
            total_uncompressed = total_uncompressed.checked_add(payload_len).ok_or_else(|| {
                CoreError::SecurityViolation("存档备份总大小计算溢出".into())
            })?;
            if total_uncompressed > effective_max_total {
                return Err(CoreError::SecurityViolation(format!(
                    "存档备份总大小 ({} 字节) 超过安全上限 ({} 字节)",
                    total_uncompressed, effective_max_total
                )));
            }
            let mut crc = Crc32Hasher::new();
            crc.update(payload);
            let crc32 = crc.finalize();
            let local_offset = u32::try_from(offset)
                .map_err(|_| CoreError::InvalidInput("ZIP 偏移溢出".into()))?;
            let name_bytes = clean_rel.into_bytes();
            offset = offset.saturating_add(write_lfh(&mut out, &name_bytes, crc32, size)?);
            out.write_all(payload)?;
            offset = offset.saturating_add(size as u64);
            cd_records.push(WrittenCdRec {
                name_bytes,
                crc32,
                size,
                local_offset,
            });
        }

        // 2. Stream regular non-symlink disk files with Pass-1 + Pass-2 CRC32 equality check
        for (rel_path, src_path) in entries {
            let (clean_rel, is_dir) = normalize_and_validate_zip_rel_path(rel_path, false)?;
            if is_dir {
                continue;
            }
            let meta = std::fs::symlink_metadata(src_path)?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：拒绝打包符号链接或非普通文件 '{}'",
                    src_path.display()
                )));
            }
            if meta.len() > effective_max_single {
                return Err(CoreError::SecurityViolation(format!(
                    "单个备份文件 '{}' 体积 ({} 字节) 超过安全上限 ({} 字节)，为确保备份可恢复已中止",
                    clean_rel,
                    meta.len(),
                    effective_max_single
                )));
            }

            // Pass 1: compute CRC32 & verified byte count
            let mut crc_pass1 = Crc32Hasher::new();
            let mut counted: u64 = 0;
            {
                let mut f = std::fs::File::open(src_path)?;
                loop {
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    crc_pass1.update(&buf[..n]);
                    counted = counted.saturating_add(n as u64);
                    if counted > effective_max_single {
                        return Err(CoreError::SecurityViolation(format!(
                            "单个备份文件 '{}' 实际读取体积超过安全上限 ({} 字节)，已中止",
                            clean_rel, effective_max_single
                        )));
                    }
                }
            }
            total_uncompressed = total_uncompressed.checked_add(counted).ok_or_else(|| {
                CoreError::SecurityViolation("存档备份总大小计算溢出".into())
            })?;
            if total_uncompressed > effective_max_total {
                return Err(CoreError::SecurityViolation(format!(
                    "存档备份总大小 ({} 字节) 超过安全上限 ({} 字节)，为确保备份可恢复已中止",
                    total_uncompressed, effective_max_total
                )));
            }
            let size_u32 = u32::try_from(counted)
                .map_err(|_| CoreError::InvalidInput("单个存档文件超过 ZIP32 上限".into()))?;
            let crc32 = crc_pass1.finalize();
            let local_offset = u32::try_from(offset)
                .map_err(|_| CoreError::InvalidInput("备份 ZIP 总体积超过 4 GB 上限".into()))?;

            let name_bytes = clean_rel.into_bytes();
            offset = offset.saturating_add(write_lfh(&mut out, &name_bytes, crc32, size_u32)?);

            // Pass 2: stream exact bytes into ZIP payload and verify CRC32 matches Pass 1
            let mut f = std::fs::File::open(src_path)?;
            let mut crc_pass2 = Crc32Hasher::new();
            let mut written_this: u64 = 0;
            while written_this < counted {
                let want = ((counted - written_this) as usize).min(buf.len());
                let n = f.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(CoreError::CommandFailed(format!(
                        "备份过程中源文件大小发生变化：{}",
                        src_path.display()
                    )));
                }
                crc_pass2.update(&buf[..n]);
                out.write_all(&buf[..n])?;
                written_this = written_this.saturating_add(n as u64);
            }
            let mut eof_probe = [0u8; 1];
            if f.read(&mut eof_probe)? != 0 || crc_pass2.finalize() != crc32 {
                return Err(CoreError::CommandFailed(format!(
                    "备份过程中存档文件 '{}' 内容发生变化（游戏可能正在写入），请退出游戏后重试",
                    src_path.display()
                )));
            }
            offset = offset.saturating_add(written_this);

            cd_records.push(WrittenCdRec {
                name_bytes,
                crc32,
                size: size_u32,
                local_offset,
            });
        }

        // 3. Write Central Directory headers
        let cd_offset = u32::try_from(offset)
            .map_err(|_| CoreError::InvalidInput("ZIP 中央目录偏移溢出".into()))?;
        let mut cd_size: u64 = 0;
        for rec in &cd_records {
            let name_len = u16::try_from(rec.name_bytes.len())
                .map_err(|_| CoreError::InvalidInput("ZIP 文件名过长".into()))?;
            let mut cdh = [0u8; 46];
            cdh[0..4].copy_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
            cdh[4..6].copy_from_slice(&0x0314u16.to_le_bytes()); // Unix + 2.0
            cdh[6..8].copy_from_slice(&20u16.to_le_bytes()); // version needed 2.0
            cdh[8..10].copy_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
            cdh[10..12].copy_from_slice(&0u16.to_le_bytes()); // Stored
            cdh[12..14].copy_from_slice(&dos_time.to_le_bytes());
            cdh[14..16].copy_from_slice(&dos_date.to_le_bytes());
            cdh[16..20].copy_from_slice(&rec.crc32.to_le_bytes());
            cdh[20..24].copy_from_slice(&rec.size.to_le_bytes());
            cdh[24..28].copy_from_slice(&rec.size.to_le_bytes());
            cdh[28..30].copy_from_slice(&name_len.to_le_bytes());
            cdh[38..42].copy_from_slice(&(0o100644u32 << 16).to_le_bytes()); // regular 0644
            cdh[42..46].copy_from_slice(&rec.local_offset.to_le_bytes());
            out.write_all(&cdh)?;
            out.write_all(&rec.name_bytes)?;
            cd_size = cd_size.saturating_add(46 + rec.name_bytes.len() as u64);
        }

        let cd_size_u32 = u32::try_from(cd_size)
            .map_err(|_| CoreError::InvalidInput("ZIP 中央目录体积溢出".into()))?;
        let count_u16 = u16::try_from(cd_records.len())
            .map_err(|_| CoreError::InvalidInput("ZIP 条目数溢出".into()))?;

        // 4. Write End of Central Directory (EOCD)
        let mut eocd = [0u8; 22];
        eocd[0..4].copy_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        eocd[8..10].copy_from_slice(&count_u16.to_le_bytes());
        eocd[10..12].copy_from_slice(&count_u16.to_le_bytes());
        eocd[12..16].copy_from_slice(&cd_size_u32.to_le_bytes());
        eocd[16..20].copy_from_slice(&cd_offset.to_le_bytes());
        out.write_all(&eocd)?;
        out.flush()?;
        let _ = out.sync_all();
        let zip_size_bytes = offset.saturating_add(cd_size).saturating_add(22);
        drop(out);

        // 5. Post-write recoverability check BEFORE publishing `tmp_zip -> dest_zip`
        {
            let mut verify_f = std::fs::File::open(&tmp_zip)?;
            let (verified_len, cd_entries) =
                parse_zip_central_directory_with_limit(&mut verify_f, effective_max_entries)?;
            if verified_len != zip_size_bytes || cd_entries.len() != cd_records.len() {
                return Err(CoreError::CommandFailed(
                    "备份 ZIP 写后完整性回读校验失败（条目数或长度不一致）".into(),
                ));
            }
            let mut verified_total: u64 = 0;
            for cd_entry in &cd_entries {
                let _ = validate_zip_cd_entry_security(cd_entry, policy)?;
                verified_total =
                    verified_total.saturating_add(cd_entry.uncompressed_size as u64);
                if verified_total > effective_max_total {
                    return Err(CoreError::SecurityViolation(
                        "备份 ZIP 写后回读校验总大小超出安全上限".into(),
                    ));
                }
            }
        }

        ensure_not_symlink(dest_zip)?;
        std::fs::rename(&tmp_zip, dest_zip)?;
        Ok((zip_size_bytes, total_uncompressed))
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_zip);
    }
    write_res
}

/// Write a standard PKWARE 2.0 Stored `.zip` archive atomically using pure Rust with default
/// ZIP32 sanity limits (up to `MAX_ZIP_CD_SANITY_ENTRIES` and `2 GiB`).
pub fn write_stored_zip_archive(
    dest_zip: &Path,
    entries: &[(String, PathBuf)],
    extra_memory_entries: &[(&str, &[u8])],
) -> CoreResult<(u64, u64)> {
    let default_policy = ZipSecurityPolicy {
        max_entries: MAX_ZIP_CD_SANITY_ENTRIES,
        max_total_uncompressed_bytes: MAX_STORED_ZIP_TOTAL_BYTES,
        max_single_file_bytes: MAX_STORED_ZIP_TOTAL_BYTES,
        compression: ZipCompressionPolicy::StoredOnly,
    };
    write_stored_zip_archive_with_policy(dest_zip, entries, extra_memory_entries, &default_policy)
}

// ==================== Deflate Staging Extraction (Linux) ====================

/// Extract an external Deflate-compressed ZIP into `staging_dir` on Linux after full pre-inspection.
///
/// Enforces:
/// - `inspect_archive` succeeds and `can_extract == true`.
/// - `truncated == false`, `total_entries <= policy.max_entries`, and
///   `total_uncompressed_bytes <= policy.max_total_uncompressed_bytes`.
/// - Rejects `unzip` (`tool_name.eq_ignore_ascii_case("unzip")`), requiring `bsdtar` or `7z`
///   so symlinks are reliably detected before extraction.
/// - Runs normalized path validation, single-file size bound, and caller `path_filter` on every entry.
pub fn extract_deflate_zip_to_staging_linux(
    zip_path: &Path,
    staging_dir: &Path,
    policy: &ZipSecurityPolicy,
    path_filter: &dyn Fn(&str, bool) -> CoreResult<()>,
) -> CoreResult<()> {
    #[cfg(target_os = "linux")]
    {
        if policy.compression == ZipCompressionPolicy::StoredOnly {
            return Err(CoreError::SecurityViolation(
                "安全策略已拦截：当前策略仅允许 Stored ZIP，已拒绝 Deflate 解压".into(),
            ));
        }

        let archive_str = zip_path.to_string_lossy().into_owned();
        let inspection = inspect_archive_with_entry_limit(&archive_str, policy.max_entries)?;
        if !inspection.can_extract {
            return Err(CoreError::CommandFailed(
                inspection
                    .missing_tool_hint
                    .unwrap_or_else(|| "当前系统缺少解压该 ZIP 备份包所需的工具".into()),
            ));
        }
        if inspection.truncated {
            return Err(CoreError::SecurityViolation(
                "安全策略已拦截：备份包条目列表被截断，无法完整校验所有路径，已拒绝恢复".into(),
            ));
        }
        if inspection.total_entries > policy.max_entries {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份包条目数 ({}) 超过安全上限 ({})",
                inspection.total_entries, policy.max_entries
            )));
        }
        if inspection.total_uncompressed_bytes > policy.max_total_uncompressed_bytes {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：备份包声明解压体积 ({} 字节) 超过上限 ({} 字节)",
                inspection.total_uncompressed_bytes, policy.max_total_uncompressed_bytes
            )));
        }
        if inspection.tool_name.eq_ignore_ascii_case("unzip") {
            return Err(CoreError::CommandFailed(
                "安全策略已拦截：当前仅检测到 unzip（无法在解压前可靠拦截符号链接），请安装 bsdtar 或 7z 后再恢复外部 Deflate 备份包".into(),
            ));
        }

        for e in &inspection.entries {
            if e.size_bytes > policy.max_single_file_bytes {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：备份包条目 '{}' 解压体积 ({} 字节) 超过单文件上限 ({} 字节)",
                    e.path, e.size_bytes, policy.max_single_file_bytes
                )));
            }
            let (clean_rel, is_dir) = normalize_and_validate_zip_rel_path(&e.path, e.is_dir)?;
            path_filter(&clean_rel, is_dir)?;
        }

        let stage_str = staging_dir.to_string_lossy().into_owned();
        let _ = extract_archive_windows_style(&archive_str, "custom", Some(&stage_str), false)?;
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (zip_path, staging_dir, policy, path_filter);
        Err(CoreError::UnsupportedPlatform(
            "包含 Deflate 压缩条目的外部 ZIP 仅在 SteamOS / Linux 环境下支持解压恢复".into(),
        ))
    }
}

// ==================== RAII Staging Directory Guard & Safe Staged Install ====================

/// RAII guard for a temporary staging directory that unconditionally cleans up on drop.
pub struct StagingDirGuard {
    pub path: PathBuf,
}

impl StagingDirGuard {
    /// Create a unique `.extract-<uuid>` staging directory inside `parent`.
    pub fn create_in(parent: &Path) -> CoreResult<Self> {
        Self::create_with_prefix(parent, ".extract-")
    }

    /// Create a unique `<prefix><uuid>` staging directory inside `parent`.
    pub fn create_with_prefix(parent: &Path, prefix: &str) -> CoreResult<Self> {
        ensure_not_symlink(parent)?;
        std::fs::create_dir_all(parent)?;
        let path = parent.join(format!("{}{}", prefix, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Safely install a verified regular file from staging into `base_dir/<rel_posix>`.
///
/// - Incrementally walks EVERY parent segment below `base_dir`, checking `symlink_metadata`
///   before creating missing directories (rejecting any symlink or non-directory intermediate).
/// - Verifies `std::fs::canonicalize(parent)?.starts_with(canon_base)`.
/// - Rejects symlink or directory targets, copies to a sibling `.restore-<uuid>.tmp`, and
///   atomically renames into place.
pub fn safe_install_staged_file(
    staging_file: &Path,
    base_dir: &Path,
    canon_base: &Path,
    rel_posix: &str,
) -> CoreResult<()> {
    let src_meta = std::fs::symlink_metadata(staging_file)?;
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝安装符号链接或非普通暂存文件 '{}'",
            staging_file.display()
        )));
    }

    let (clean_rel, is_dir) = normalize_and_validate_zip_rel_path(rel_posix, false)?;
    if is_dir {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：非法的目录型恢复目标路径 '{}'",
            rel_posix
        )));
    }
    let segs: Vec<&str> = clean_rel.split('/').collect();
    if segs.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：空的恢复目标路径 '{}'",
            rel_posix
        )));
    }

    let mut parent_cursor = base_dir.to_path_buf();
    for dir_seg in &segs[..segs.len() - 1] {
        parent_cursor.push(dir_seg);
        match std::fs::symlink_metadata(&parent_cursor) {
            Ok(m) => {
                if m.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：恢复目标父目录 '{}' 为符号链接，已中止恢复",
                        parent_cursor.display()
                    )));
                }
                if !m.is_dir() {
                    return Err(CoreError::SecurityViolation(format!(
                        "安全策略已拦截：恢复目标父路径 '{}' 不是目录",
                        parent_cursor.display()
                    )));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&parent_cursor)?;
            }
            Err(e) => return Err(CoreError::Io(e)),
        }
    }

    let canon_parent = std::fs::canonicalize(&parent_cursor)?;
    if !canon_parent.starts_with(canon_base) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：恢复目标目录 '{}' 超出受管基准目录范围",
            canon_parent.display()
        )));
    }

    let target = parent_cursor.join(segs[segs.len() - 1]);
    if let Ok(tm) = std::fs::symlink_metadata(&target) {
        if tm.file_type().is_symlink() || tm.is_dir() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：恢复目标 '{}' 为符号链接或目录，已拒绝覆盖",
                target.display()
            )));
        }
    }

    let tmp_dest = parent_cursor.join(format!(".restore-{}.tmp", uuid::Uuid::new_v4()));
    let copy_res = (|| -> CoreResult<()> {
        let mut reader = std::fs::File::open(staging_file)?;
        let mut writer = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_dest)?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
        }
        writer.flush()?;
        drop(writer);
        ensure_not_symlink(&target)?;
        std::fs::rename(&tmp_dest, &target)?;
        Ok(())
    })();

    if let Err(e) = copy_res {
        let _ = std::fs::remove_file(&tmp_dest);
        return Err(e);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_zip_{}_{}", tag, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn crc32_matches_known_ieee_test_vector() {
        let mut h = Crc32Hasher::new();
        h.update(b"12345");
        h.update(b"6789");
        assert_eq!(h.finalize(), 0xCBF4_3926);
    }

    #[test]
    fn writes_parses_and_extracts_stored_zip_with_crc_verification() {
        let root = temp_test_dir("roundtrip");
        let src_dir = root.join("src");
        let nested = src_dir.join("CUSA00900").join("sce_sys");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(src_dir.join("CUSA00900/userdata0000"), b"bloodborne-save-v1").unwrap();
        std::fs::write(nested.join("param.sfo"), b"\x00PSF-mock-payload").unwrap();

        let mut collected = Vec::new();
        collect_regular_files_non_symlink(&src_dir, "saves", 6, 100, &mut collected)
            .expect("collect files");
        assert_eq!(collected.len(), 2);
        assert_eq!(collected[0].0, "saves/CUSA00900/sce_sys/param.sfo");
        assert_eq!(collected[1].0, "saves/CUSA00900/userdata0000");

        let zip_path = root.join("backup.zip");
        let manifest_json = br#"{"schema_version":1,"game":"bloodborne"}"#;
        let (zip_size, total_uncompressed) = write_stored_zip_archive(
            &zip_path,
            &collected,
            &[("manifest.json", manifest_json)],
        )
        .expect("write stored zip");
        assert!(zip_size > total_uncompressed);
        assert_eq!(
            total_uncompressed,
            (manifest_json.len() + b"bloodborne-save-v1".len() + b"\x00PSF-mock-payload".len())
                as u64
        );

        let mut f = std::fs::File::open(&zip_path).unwrap();
        let (file_len, entries) = parse_zip_central_directory(&mut f).expect("parse cd");
        assert_eq!(file_len, zip_size);
        assert_eq!(entries.len(), 3);

        let policy = ZipSecurityPolicy {
            max_entries: 100,
            max_total_uncompressed_bytes: 10 * 1024 * 1024,
            max_single_file_bytes: 1024 * 1024,
            compression: ZipCompressionPolicy::StoredOnly,
        };

        let stage = StagingDirGuard::create_with_prefix(&root, ".stage-").unwrap();
        let stage_path = stage.path.clone();
        assert!(stage_path.is_dir());

        for entry in &entries {
            let (clean_rel, is_dir) =
                validate_zip_cd_entry_security(entry, &policy).expect("validate cd entry");
            assert!(!is_dir);
            if clean_rel == "manifest.json" {
                let raw = read_stored_zip_entry_bytes(&mut f, file_len, entry, 4096).unwrap();
                assert_eq!(raw, manifest_json);
            } else {
                let out_file = stage.path.join(&clean_rel);
                stream_extract_stored_zip_entry(&mut f, file_len, entry, &out_file)
                    .expect("stream extract");
            }
        }

        // Install staged files safely into target dir
        let restore_base = root.join("restore_target");
        std::fs::create_dir_all(&restore_base).unwrap();
        let canon_base = std::fs::canonicalize(&restore_base).unwrap();
        safe_install_staged_file(
            &stage.path.join("saves/CUSA00900/userdata0000"),
            &restore_base,
            &canon_base,
            "saves/CUSA00900/userdata0000",
        )
        .expect("safe install staged file");
        assert_eq!(
            std::fs::read(restore_base.join("saves/CUSA00900/userdata0000")).unwrap(),
            b"bloodborne-save-v1"
        );

        // Corrupt 1 byte inside ZIP payload -> CRC32 mismatch MUST be rejected!
        drop(f);
        let mut raw_zip = std::fs::read(&zip_path).unwrap();
        let needle = b"bloodborne-save-v1";
        let pos = raw_zip
            .windows(needle.len())
            .position(|w| w == needle)
            .expect("find payload bytes");
        raw_zip[pos] ^= 0xFF;
        let bad_zip = root.join("corrupted.zip");
        std::fs::write(&bad_zip, &raw_zip).unwrap();

        let mut bf = std::fs::File::open(&bad_zip).unwrap();
        let (blen, bentries) = parse_zip_central_directory(&mut bf).unwrap();
        let target_entry = bentries
            .iter()
            .find(|e| e.name.ends_with("userdata0000"))
            .unwrap();
        let bad_out = stage.path.join("corrupt_out.bin");
        assert!(matches!(
            stream_extract_stored_zip_entry(&mut bf, blen, target_entry, &bad_out),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(!bad_out.exists(), "corrupt extracted file must be removed");

        // StagingDirGuard cleans up on drop
        drop(stage);
        assert!(!stage_path.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_zip_security_policy_for_stored_deflate_macos_symlinks_and_zipslip() {
        let stored_only = ZipSecurityPolicy {
            max_entries: 100,
            max_total_uncompressed_bytes: 1024 * 1024,
            max_single_file_bytes: 1024,
            compression: ZipCompressionPolicy::StoredOnly,
        };
        let stored_or_deflate = ZipSecurityPolicy {
            compression: ZipCompressionPolicy::StoredOrDeflate,
            ..stored_only
        };

        let make_entry = |name: &str, method: u16, flags: u16, size: u32, host_os: u16, mode: u32| {
            ZipCdEntry {
                name: name.into(),
                compression_method: method,
                flags,
                crc32: 0,
                compressed_size: size,
                uncompressed_size: size,
                local_header_offset: 0,
                version_made_by: (host_os << 8) | 20,
                external_attrs: mode << 16,
            }
        };

        // 1. Encrypted entry rejected
        let encrypted = make_entry("save/data.bin", 0, 0x0001, 16, 3, 0o100644);
        assert!(validate_zip_cd_entry_security(&encrypted, &stored_or_deflate).is_err());

        // 2. Deflate rejected under StoredOnly, accepted under StoredOrDeflate
        let deflate = make_entry("save\\data.bin", 8, 0, 16, 19, 0o100644);
        assert!(matches!(
            validate_zip_cd_entry_security(&deflate, &stored_only),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(
            validate_zip_cd_entry_security(&deflate, &stored_or_deflate).unwrap(),
            ("save/data.bin".into(), false)
        );

        // 3. Unsupported method (99) rejected under both policies
        let bad_method = make_entry("save/data.bin", 99, 0, 16, 3, 0o100644);
        assert!(matches!(
            validate_zip_cd_entry_security(&bad_method, &stored_or_deflate),
            Err(CoreError::InvalidInput(_))
        ));

        // 4. Unix (3) & macOS/Darwin (19) symlinks, FIFOs, devices, sockets rejected
        for host_os in [3u16, 19u16] {
            for bad_mode in [0o120777, 0o010644, 0o020600, 0o060600, 0o140755] {
                let bad = make_entry("save/evil", 0, 0, 8, host_os, bad_mode);
                assert!(
                    matches!(
                        validate_zip_cd_entry_security(&bad, &stored_or_deflate),
                        Err(CoreError::SecurityViolation(_))
                    ),
                    "host_os={} mode=0o{:o} must be rejected",
                    host_os,
                    bad_mode
                );
            }
        }

        // 5. Zip-Slip, drive letters, control chars, and empty segments rejected
        for bad_path in [
            "../escape.bin",
            "save/../../escape.bin",
            "/etc/passwd",
            "C:\\Windows\\win.ini",
            "d:/secret.txt",
            "save//double_slash.bin",
            "save/trailing_double//",
            "save/null\0byte.bin",
            "save/line\nbreak.bin",
            "",
            "./",
        ] {
            let e = make_entry(bad_path, 0, 0, 8, 3, 0o100644);
            assert!(
                matches!(
                    validate_zip_cd_entry_security(&e, &stored_or_deflate),
                    Err(CoreError::SecurityViolation(_))
                ),
                "path {:?} must be rejected",
                bad_path
            );
        }

        // 6. Single-file size limit enforced
        let oversized = make_entry("save/huge.bin", 0, 0, 2048, 3, 0o100644);
        assert!(matches!(
            validate_zip_cd_entry_security(&oversized, &stored_or_deflate),
            Err(CoreError::SecurityViolation(_))
        ));

        // 7. Directory entry with single trailing slash accepted cleanly
        let dir_entry = make_entry("save/slot0/", 0, 0, 0, 3, 0o040755);
        assert_eq!(
            validate_zip_cd_entry_security(&dir_entry, &stored_only).unwrap(),
            ("save/slot0".into(), true)
        );

        // 8. Windows/DOS/NTFS/VFAT reparse points (0x0400) MUST be rejected
        for win_host_os in [0u16, 10u16, 11u16, 14u16] {
            let reparse = ZipCdEntry {
                name: "save/junction_link".into(),
                compression_method: 0,
                flags: 0,
                crc32: 0,
                compressed_size: 0,
                uncompressed_size: 0,
                local_header_offset: 0,
                version_made_by: (win_host_os << 8) | 20,
                external_attrs: 0x0410, // REPARSE_POINT | DIRECTORY
            };
            assert!(
                matches!(
                    validate_zip_cd_entry_security(&reparse, &stored_or_deflate),
                    Err(CoreError::SecurityViolation(_))
                ),
                "Windows reparse point with host_os={} must be rejected",
                win_host_os
            );
        }

        // 9. Spoofed host_os outside {3, 19} carrying POSIX symlink / device bits MUST still be rejected
        for spoofed_os in [0u16, 2u16, 10u16, 255u16] {
            let spoofed_symlink = make_entry("save/spoofed_link", 0, 0, 8, spoofed_os, 0o120777);
            assert!(
                matches!(
                    validate_zip_cd_entry_security(&spoofed_symlink, &stored_or_deflate),
                    Err(CoreError::SecurityViolation(_))
                ),
                "spoofed host_os={} POSIX symlink must be rejected",
                spoofed_os
            );
        }
    }

    #[test]
    fn collect_handles_not_found_and_max_entries_and_unix_symlinks() {
        let root = temp_test_dir("collect");
        let missing = root.join("does_not_exist");
        let mut out = Vec::new();
        collect_regular_files_non_symlink(&missing, "prefix", 4, 10, &mut out)
            .expect("missing base dir returns Ok(())");
        assert!(out.is_empty());

        let dir = root.join("saves");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.bin"), b"a").unwrap();
        std::fs::write(dir.join("b.bin"), b"b").unwrap();
        std::fs::write(dir.join("c.bin"), b"c").unwrap();

        let mut capped = Vec::new();
        assert!(matches!(
            collect_regular_files_non_symlink(&dir, "p", 4, 2, &mut capped),
            Err(CoreError::SecurityViolation(_))
        ));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let sym_base = root.join("sym_base");
            symlink(&dir, &sym_base).unwrap();
            let mut s_out = Vec::new();
            assert!(matches!(
                collect_regular_files_non_symlink(&sym_base, "p", 4, 10, &mut s_out),
                Err(CoreError::SecurityViolation(_))
            ));

            // Nested symlink inside base_dir must also be rejected
            let sym_inner = dir.join("evil_link");
            symlink(dir.join("a.bin"), &sym_inner).unwrap();
            let mut i_out = Vec::new();
            assert!(matches!(
                collect_regular_files_non_symlink(&dir, "p", 4, 10, &mut i_out),
                Err(CoreError::SecurityViolation(_))
            ));
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn write_stored_zip_archive_with_policy_enforces_limits_and_cleans_tmp() {
        let root = temp_test_dir("write_policy");
        let f1 = root.join("a.bin");
        let f2 = root.join("b.bin");
        std::fs::write(&f1, vec![0x11u8; 64]).unwrap();
        std::fs::write(&f2, vec![0x22u8; 64]).unwrap();

        let tight_single = ZipSecurityPolicy {
            max_entries: 10,
            max_total_uncompressed_bytes: 1024,
            max_single_file_bytes: 32,
            compression: ZipCompressionPolicy::StoredOrDeflate,
        };
        let out_single = root.join("single.zip");
        assert!(matches!(
            write_stored_zip_archive_with_policy(
                &out_single,
                &[("a.bin".into(), f1.clone())],
                &[],
                &tight_single,
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(!out_single.exists());

        let tight_total = ZipSecurityPolicy {
            max_entries: 10,
            max_total_uncompressed_bytes: 100,
            max_single_file_bytes: 80,
            compression: ZipCompressionPolicy::StoredOrDeflate,
        };
        let out_total = root.join("total.zip");
        assert!(matches!(
            write_stored_zip_archive_with_policy(
                &out_total,
                &[("a.bin".into(), f1.clone()), ("b.bin".into(), f2.clone())],
                &[],
                &tight_total,
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(!out_total.exists());

        // Entry limit counts extra_memory_entries too (2 files + 1 manifest = 3 > max_entries 2)
        let tight_entries = ZipSecurityPolicy {
            max_entries: 2,
            max_total_uncompressed_bytes: 1024,
            max_single_file_bytes: 256,
            compression: ZipCompressionPolicy::StoredOrDeflate,
        };
        let out_entries = root.join("entries.zip");
        assert!(matches!(
            write_stored_zip_archive_with_policy(
                &out_entries,
                &[("a.bin".into(), f1.clone()), ("b.bin".into(), f2.clone())],
                &[("manifest.json", b"{}")],
                &tight_entries,
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(!out_entries.exists());

        // Valid write passes post-write CD verification and cleans temp files
        let ok_policy = ZipSecurityPolicy {
            max_entries: 3,
            max_total_uncompressed_bytes: 200,
            max_single_file_bytes: 80,
            compression: ZipCompressionPolicy::StoredOrDeflate,
        };
        let out_ok = root.join("ok.zip");
        let (sz, unc) = write_stored_zip_archive_with_policy(
            &out_ok,
            &[("a.bin".into(), f1), ("b.bin".into(), f2)],
            &[("manifest.json", b"{}")],
            &ok_policy,
        )
        .expect("policy-aligned backup should succeed");
        assert!(sz > unc);
        assert_eq!(unc, 130);
        assert!(out_ok.is_file());
        // Verify no leftover `.backup-*.tmp`
        let leftovers: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn deflate_staging_helper_reports_unsupported_platform_on_non_linux() {
        let policy = ZipSecurityPolicy::default();
        let res = extract_deflate_zip_to_staging_linux(
            Path::new("dummy.zip"),
            Path::new("dummy_stage"),
            &policy,
            &|_, _| Ok(()),
        );
        assert!(matches!(res, Err(CoreError::UnsupportedPlatform(_))));
    }
}
