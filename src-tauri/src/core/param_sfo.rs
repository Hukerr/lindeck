//! Pure-Rust, zero-panic, strictly bounded Sony PlayStation `PSF` (`\0PSF`) binary parser.
//!
//! Usable for both PSP (`PARAM.SFO`) and PS4 (`sce_sys/param.sfo`) metadata extraction:
//! - Enforces a strict 64 KiB maximum buffer size ([`MAX_PARAM_SFO_BYTES`]) and `<= 512` entries
//!   ([`MAX_PARAM_SFO_ENTRIES`]).
//! - Uses checked arithmetic on every header, index, key-table, and data-table offset.
//! - Parses UTF-8 NUL-terminated strings (`0x0204`), UTF-8 special strings (`0x0004`), and
//!   32-bit little-endian integers (`0x0404`).
//! - Rejects symlinks and oversized files via `symlink_metadata` + bounded `Read::take`.

use crate::core::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// Maximum `PARAM.SFO` / `param.sfo` read buffer (64 KiB) to guarantee bounded memory usage.
pub const MAX_PARAM_SFO_BYTES: usize = 64 * 1024;

/// Maximum number of PSF index entries accepted from a single `PARAM.SFO` / `param.sfo`.
pub const MAX_PARAM_SFO_ENTRIES: usize = 512;

/// PSF binary magic header (`\x00PSF`).
const PSF_MAGIC: &[u8; 4] = b"\x00PSF";

/// PSF data format constants (little-endian `u16`).
const PSF_FMT_UTF8_SPECIAL: u16 = 0x0004;
const PSF_FMT_UTF8_NUL: u16 = 0x0204;
const PSF_FMT_INT32: u16 = 0x0404;

/// Parsed PlayStation `PARAM.SFO` / `param.sfo` key-value tables.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ParamSfoData {
    /// Decoded UTF-8 string entries (`0x0204` NUL-terminated and `0x0004` special UTF-8).
    pub strings: HashMap<String, String>,
    /// Decoded 32-bit little-endian integer entries (`0x0404`).
    pub integers: HashMap<String, u32>,
}

impl ParamSfoData {
    /// Parse a bounded (`<= 64 KiB`) PlayStation `PSF` (`\0PSF`) binary buffer.
    ///
    /// Returns `None` cleanly on any malformed, truncated, oversized, or out-of-bounds input
    /// without ever panicking.
    pub fn parse_bytes(buf: &[u8]) -> Option<Self> {
        if buf.len() < 20 || buf.len() > MAX_PARAM_SFO_BYTES {
            return None;
        }
        if &buf[0..4] != PSF_MAGIC {
            return None;
        }

        let key_table_start =
            u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]) as usize;
        let data_table_start =
            u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]) as usize;
        let entry_count =
            u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]) as usize;

        if entry_count > MAX_PARAM_SFO_ENTRIES {
            return None;
        }
        if key_table_start > buf.len() || data_table_start > buf.len() {
            return None;
        }
        let index_table_end = 20usize.checked_add(entry_count.checked_mul(16)?)?;
        if index_table_end > buf.len() {
            return None;
        }

        let mut strings: HashMap<String, String> = HashMap::new();
        let mut integers: HashMap<String, u32> = HashMap::new();

        for i in 0..entry_count {
            let idx_off = 20usize.checked_add(i.checked_mul(16)?)?;
            let idx_end = idx_off.checked_add(16)?;
            let entry_slice = buf.get(idx_off..idx_end)?;

            let key_off = u16::from_le_bytes([entry_slice[0], entry_slice[1]]) as usize;
            let data_fmt = u16::from_le_bytes([entry_slice[2], entry_slice[3]]);
            let data_len = u32::from_le_bytes([
                entry_slice[4],
                entry_slice[5],
                entry_slice[6],
                entry_slice[7],
            ]) as usize;
            let data_max_len = u32::from_le_bytes([
                entry_slice[8],
                entry_slice[9],
                entry_slice[10],
                entry_slice[11],
            ]) as usize;
            let data_off = u32::from_le_bytes([
                entry_slice[12],
                entry_slice[13],
                entry_slice[14],
                entry_slice[15],
            ]) as usize;

            if !matches!(
                data_fmt,
                PSF_FMT_UTF8_SPECIAL | PSF_FMT_UTF8_NUL | PSF_FMT_INT32
            ) {
                continue;
            }

            let Some(key_start) = key_table_start.checked_add(key_off) else {
                continue;
            };
            if key_start >= buf.len() {
                continue;
            }
            let key_limit = if data_table_start > key_start {
                data_table_start.min(buf.len())
            } else {
                buf.len()
            };
            let key_region = &buf[key_start..key_limit];
            let key_end = key_region
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(key_region.len());
            let key = String::from_utf8_lossy(&key_region[..key_end])
                .trim()
                .to_string();
            if key.is_empty() {
                continue;
            }

            let Some(val_start) = data_table_start.checked_add(data_off) else {
                continue;
            };
            if val_start >= buf.len() {
                continue;
            }

            match data_fmt {
                PSF_FMT_UTF8_NUL | PSF_FMT_UTF8_SPECIAL => {
                    let effective_len = if data_max_len > 0 {
                        data_len.min(data_max_len)
                    } else {
                        data_len
                    };
                    let Some(val_end_raw) = val_start.checked_add(effective_len) else {
                        continue;
                    };
                    let val_end = val_end_raw.min(buf.len());
                    let val_raw = &buf[val_start..val_end];
                    let nul_pos = val_raw
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(val_raw.len());
                    let decoded = String::from_utf8_lossy(&val_raw[..nul_pos]);
                    let cleaned = decoded.trim_end_matches('\0').trim().to_string();
                    strings.entry(key).or_insert(cleaned);
                }
                PSF_FMT_INT32 => {
                    let effective_len = if data_max_len > 0 {
                        data_len.min(data_max_len)
                    } else {
                        data_len
                    };
                    if effective_len < 4 {
                        continue;
                    }
                    let Some(val_end) = val_start.checked_add(4) else {
                        continue;
                    };
                    if let Some(slice) = buf.get(val_start..val_end) {
                        let val = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
                        integers.entry(key).or_insert(val);
                    }
                }
                _ => {}
            }
        }

        Some(Self { strings, integers })
    }

    /// Safely read and parse a regular non-symlink `PARAM.SFO` / `param.sfo` file on disk,
    /// rejecting symlinks via `symlink_metadata` and capping reads at [`MAX_PARAM_SFO_BYTES`].
    pub fn parse_file(path: &Path) -> CoreResult<Self> {
        let meta = std::fs::symlink_metadata(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                CoreError::NotFound(format!("找不到 PARAM.SFO 文件：{}", path.display()))
            } else {
                CoreError::Io(e)
            }
        })?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：拒绝读取符号链接或非普通 PARAM.SFO 文件 '{}'",
                path.display()
            )));
        }
        if meta.len() > MAX_PARAM_SFO_BYTES as u64 {
            return Err(CoreError::InvalidInput(format!(
                "PARAM.SFO 文件体积 ({} 字节) 超出安全上限 ({} 字节)",
                meta.len(),
                MAX_PARAM_SFO_BYTES
            )));
        }

        let f = std::fs::File::open(path)?;
        let mut buf = Vec::with_capacity((meta.len() as usize).min(MAX_PARAM_SFO_BYTES));
        f.take((MAX_PARAM_SFO_BYTES as u64) + 1)
            .read_to_end(&mut buf)?;
        if buf.len() > MAX_PARAM_SFO_BYTES {
            return Err(CoreError::InvalidInput(format!(
                "PARAM.SFO 文件读取体积超出安全上限 ({} 字节)",
                MAX_PARAM_SFO_BYTES
            )));
        }

        Self::parse_bytes(&buf).ok_or_else(|| {
            CoreError::InvalidInput(format!(
                "无法解析 PARAM.SFO（文件损坏或缺少 PSF 魔数）：{}",
                path.display()
            ))
        })
    }

    /// Retrieve a string entry by exact PSF key name.
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.strings.get(key).map(String::as_str)
    }

    /// Retrieve an integer (`0x0404`) entry by exact PSF key name.
    pub fn get_u32(&self, key: &str) -> Option<u32> {
        self.integers.get(key).copied()
    }

    /// Return the non-empty title identifier, checking PS4 `TITLE_ID` first then PSP `DISC_ID`.
    pub fn title_id(&self) -> Option<&str> {
        self.get_str("TITLE_ID")
            .filter(|s| !s.is_empty())
            .or_else(|| self.get_str("DISC_ID").filter(|s| !s.is_empty()))
    }

    /// Return the non-empty `TITLE` field.
    pub fn title(&self) -> Option<&str> {
        self.get_str("TITLE").filter(|s| !s.is_empty())
    }

    /// Return the non-empty application version, checking `APP_VER` first then `VERSION`.
    pub fn app_version(&self) -> Option<&str> {
        self.get_str("APP_VER")
            .filter(|s| !s.is_empty())
            .or_else(|| self.get_str("VERSION").filter(|s| !s.is_empty()))
    }

    /// Return the non-empty PS4 `INSTALL_DIR_SAVEDATA` override directory name, if present.
    pub fn install_dir_savedata(&self) -> Option<&str> {
        self.get_str("INSTALL_DIR_SAVEDATA")
            .filter(|s| !s.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    enum SyntheticEntry<'a> {
        Utf8Nul(&'a str, &'a str),
        Utf8Special(&'a str, &'a [u8]),
        Int32(&'a str, u32),
    }

    fn build_synthetic_sfo(entries: &[SyntheticEntry<'_>]) -> Vec<u8> {
        let mut key_table = Vec::new();
        let mut data_table = Vec::new();
        let mut index_entries: Vec<(u16, u16, u32, u32, u32)> = Vec::new();

        for entry in entries {
            match *entry {
                SyntheticEntry::Utf8Nul(k, v) => {
                    let key_off = key_table.len() as u16;
                    key_table.extend_from_slice(k.as_bytes());
                    key_table.push(0);

                    let data_off = data_table.len() as u32;
                    let mut val_bytes = v.as_bytes().to_vec();
                    val_bytes.push(0);
                    let data_len = val_bytes.len() as u32;
                    let data_max_len = (data_len + 3) & !3;
                    data_table.extend_from_slice(&val_bytes);
                    while data_table.len() < (data_off + data_max_len) as usize {
                        data_table.push(0);
                    }
                    index_entries.push((key_off, PSF_FMT_UTF8_NUL, data_len, data_max_len, data_off));
                }
                SyntheticEntry::Utf8Special(k, raw) => {
                    let key_off = key_table.len() as u16;
                    key_table.extend_from_slice(k.as_bytes());
                    key_table.push(0);

                    let data_off = data_table.len() as u32;
                    let data_len = raw.len() as u32;
                    let data_max_len = ((data_len + 3) & !3).max(4);
                    data_table.extend_from_slice(raw);
                    while data_table.len() < (data_off + data_max_len) as usize {
                        data_table.push(0);
                    }
                    index_entries.push((
                        key_off,
                        PSF_FMT_UTF8_SPECIAL,
                        data_len,
                        data_max_len,
                        data_off,
                    ));
                }
                SyntheticEntry::Int32(k, val) => {
                    let key_off = key_table.len() as u16;
                    key_table.extend_from_slice(k.as_bytes());
                    key_table.push(0);

                    let data_off = data_table.len() as u32;
                    data_table.extend_from_slice(&val.to_le_bytes());
                    index_entries.push((key_off, PSF_FMT_INT32, 4, 4, data_off));
                }
            }
        }

        while key_table.len() % 4 != 0 {
            key_table.push(0);
        }

        let key_table_start = (20 + index_entries.len() * 16) as u32;
        let data_table_start = key_table_start + key_table.len() as u32;

        let mut out = Vec::new();
        out.extend_from_slice(PSF_MAGIC);
        out.extend_from_slice(&0x0000_0101u32.to_le_bytes());
        out.extend_from_slice(&key_table_start.to_le_bytes());
        out.extend_from_slice(&data_table_start.to_le_bytes());
        out.extend_from_slice(&(index_entries.len() as u32).to_le_bytes());

        for (k_off, fmt, len, max_len, d_off) in index_entries {
            out.extend_from_slice(&k_off.to_le_bytes());
            out.extend_from_slice(&fmt.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&max_len.to_le_bytes());
            out.extend_from_slice(&d_off.to_le_bytes());
        }
        out.extend_from_slice(&key_table);
        out.extend_from_slice(&data_table);
        out
    }

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_sfo_{}_{}", tag, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn parses_ps4_param_sfo_strings_special_utf8_and_integers() {
        let bytes = build_synthetic_sfo(&[
            SyntheticEntry::Utf8Nul("TITLE_ID", "CUSA00900"),
            SyntheticEntry::Utf8Nul("TITLE", "  Bloodborne™  "),
            SyntheticEntry::Utf8Nul("APP_VER", "01.09"),
            SyntheticEntry::Utf8Nul("VERSION", "01.00"),
            SyntheticEntry::Utf8Nul("INSTALL_DIR_SAVEDATA", "CUSA00900"),
            SyntheticEntry::Utf8Special("CONTENT_ID", b"EP9000-CUSA00900_00-BLOODBORNE0000EU\0\0"),
            SyntheticEntry::Int32("PARENTAL_LEVEL", 9),
            SyntheticEntry::Int32("SYSTEM_VER", 0x0350_8000),
            SyntheticEntry::Int32("ATTRIBUTE", 0x0000_0001),
        ]);

        let parsed = ParamSfoData::parse_bytes(&bytes).expect("parse PS4 param.sfo");
        assert_eq!(parsed.title_id(), Some("CUSA00900"));
        assert_eq!(parsed.title(), Some("Bloodborne™"));
        assert_eq!(parsed.app_version(), Some("01.09"));
        assert_eq!(parsed.install_dir_savedata(), Some("CUSA00900"));
        assert_eq!(
            parsed.get_str("CONTENT_ID"),
            Some("EP9000-CUSA00900_00-BLOODBORNE0000EU")
        );
        assert_eq!(parsed.get_u32("PARENTAL_LEVEL"), Some(9));
        assert_eq!(parsed.get_u32("SYSTEM_VER"), Some(0x0350_8000));
        assert_eq!(parsed.get_u32("ATTRIBUTE"), Some(1));
        assert_eq!(parsed.get_u32("NON_EXISTENT"), None);

        // Verify serde roundtrip with #[serde(default)]
        let partial: ParamSfoData = serde_json::from_str("{}").expect("serde default");
        assert!(partial.strings.is_empty());
        assert!(partial.integers.is_empty());
    }

    #[test]
    fn falls_back_from_title_id_to_disc_id_and_app_ver_to_version() {
        let psp_bytes = build_synthetic_sfo(&[
            SyntheticEntry::Utf8Nul("DISC_ID", "ULUS10285"),
            SyntheticEntry::Utf8Nul("TITLE", "Silent Hill: Origins"),
            SyntheticEntry::Utf8Nul("VERSION", "1.01"),
            SyntheticEntry::Utf8Nul("SAVEDATA_TITLE", "Hospital 2F"),
        ]);

        let parsed = ParamSfoData::parse_bytes(&psp_bytes).expect("parse PSP PARAM.SFO");
        assert_eq!(parsed.title_id(), Some("ULUS10285"));
        assert_eq!(parsed.title(), Some("Silent Hill: Origins"));
        assert_eq!(parsed.app_version(), Some("1.01"));
        assert_eq!(parsed.get_str("SAVEDATA_TITLE"), Some("Hospital 2F"));
        assert_eq!(parsed.install_dir_savedata(), None);
    }

    #[test]
    fn rejects_malformed_oversized_and_overflow_psf_buffers_without_panicking() {
        assert!(ParamSfoData::parse_bytes(b"").is_none());
        assert!(ParamSfoData::parse_bytes(b"\x00PSFshort").is_none());
        assert!(ParamSfoData::parse_bytes(&[0u8; 20]).is_none());

        // Oversized buffer (> 64 KiB)
        let mut oversized = vec![0u8; MAX_PARAM_SFO_BYTES + 1];
        oversized[0..4].copy_from_slice(PSF_MAGIC);
        assert!(ParamSfoData::parse_bytes(&oversized).is_none());

        // Entry count > 512 rejected
        let mut too_many = vec![0u8; 20 + 513 * 16];
        let too_many_len = too_many.len() as u32;
        too_many[0..4].copy_from_slice(PSF_MAGIC);
        too_many[8..12].copy_from_slice(&too_many_len.to_le_bytes());
        too_many[12..16].copy_from_slice(&too_many_len.to_le_bytes());
        too_many[16..20].copy_from_slice(&513u32.to_le_bytes());
        assert!(ParamSfoData::parse_bytes(&too_many).is_none());

        // Crafted OOB offsets & u32::MAX entry count
        let mut crafted = vec![0u8; 64];
        crafted[0..4].copy_from_slice(PSF_MAGIC);
        crafted[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        crafted[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        crafted[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(ParamSfoData::parse_bytes(&crafted).is_none());

        // Valid header with 0 entries succeeds cleanly
        let mut empty_psf = vec![0u8; 20];
        empty_psf[0..4].copy_from_slice(PSF_MAGIC);
        empty_psf[8..12].copy_from_slice(&20u32.to_le_bytes());
        empty_psf[12..16].copy_from_slice(&20u32.to_le_bytes());
        empty_psf[16..20].copy_from_slice(&0u32.to_le_bytes());
        let empty = ParamSfoData::parse_bytes(&empty_psf).expect("0-entry PSF");
        assert!(empty.strings.is_empty());
        assert!(empty.integers.is_empty());
    }

    #[test]
    fn parse_file_enforces_size_limit_not_found_and_symlink_rejection() {
        let dir = temp_test_dir("file");

        // Missing file -> NotFound
        let missing = dir.join("missing.sfo");
        assert!(matches!(
            ParamSfoData::parse_file(&missing),
            Err(CoreError::NotFound(_))
        ));

        // Valid PS4 file
        let valid_path = dir.join("param.sfo");
        let bytes = build_synthetic_sfo(&[
            SyntheticEntry::Utf8Nul("TITLE_ID", "CUSA03173"),
            SyntheticEntry::Utf8Nul("TITLE", "Bloodborne Old Hunters"),
            SyntheticEntry::Utf8Nul("APP_VER", "01.09"),
        ]);
        std::fs::write(&valid_path, &bytes).unwrap();
        let parsed = ParamSfoData::parse_file(&valid_path).expect("parse valid param.sfo");
        assert_eq!(parsed.title_id(), Some("CUSA03173"));
        assert_eq!(parsed.app_version(), Some("01.09"));

        // Oversized file -> InvalidInput
        let huge_path = dir.join("huge.sfo");
        std::fs::write(&huge_path, vec![0u8; MAX_PARAM_SFO_BYTES + 128]).unwrap();
        assert!(matches!(
            ParamSfoData::parse_file(&huge_path),
            Err(CoreError::InvalidInput(_))
        ));

        // Symlink rejection on Unix
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link_path = dir.join("link.sfo");
            symlink(&valid_path, &link_path).unwrap();
            assert!(matches!(
                ParamSfoData::parse_file(&link_path),
                Err(CoreError::SecurityViolation(_))
            ));
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
