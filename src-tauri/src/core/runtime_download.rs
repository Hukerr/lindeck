//! Shared Ed25519-signed chunked runtime manifest verifier, ELF64 x86_64 binary validator,
//! and single-`.part` sequential-append resumable downloader.
//!
//! Security invariants:
//! - Manifest verification uses strict Ed25519 (`VerifyingKey::verify_strict`) over exact raw
//!   UTF-8 JSON wire bytes against a pinned trusted public-key registry supporting key rotation
//!   via `key_id`.
//! - Zero unsigned downgrade: missing, truncated, or invalid `.sig` files ALWAYS fail closed.
//! - Rejects UTF-8 BOM-prefixed manifests, anti-replay (`release_sequence < min_release_sequence`),
//!   and expired manifests (`now_utc > expires_at`, anti-freeze protection).
//! - Single-`.part` sequential-append design verifies every chunk's exact size + constant-time
//!   SHA-256 before appending to `.part`, keeping peak disk usage to `~1x final size + 1 chunk`.
//! - All external network calls run on Linux via `crate::core::host_cmd::host_command("curl")`
//!   with strict HTTPS-443 redirect-hop host allowlisting (GitCode primary -> GitHub fallback).

use crate::core::error::{CoreError, CoreResult};
use crate::core::files::validate_single_entry_name;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use crate::core::save_archive::ensure_not_symlink;
#[cfg(target_os = "linux")]
use crate::core::save_archive::StagingDirGuard;
#[cfg(target_os = "linux")]
use crate::core::updater::{concise_curl_stderr, parse_http_redirect_header};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::process::Stdio;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::time::Duration;
use subtle::ConstantTimeEq;

/// Built-in default Ed25519 signing key identifier for LinDeck runtime manifests.
pub const DEFAULT_RUNTIME_SIGNING_KEY_ID: &str = "lindeck-runtime-2026-01";

/// Built-in default Ed25519 verifying public key (32 bytes, lowercase hex).
pub const DEFAULT_RUNTIME_SIGNING_PUBKEY_HEX: &str =
    "1dce92e64d3ae22f35e30ea2213a7fbddd4de31c7bf0be63829a269005fbd3ef";

/// Pinned trusted Ed25519 public key registry (supports future multi-key rotation via `key_id`).
const TRUSTED_RUNTIME_SIGNING_KEYS: &[(&str, &str)] = &[(
    DEFAULT_RUNTIME_SIGNING_KEY_ID,
    DEFAULT_RUNTIME_SIGNING_PUBKEY_HEX,
)];

/// Maximum accepted raw signed manifest JSON payload size (1 MiB).
pub const MAX_SIGNED_MANIFEST_BYTES: usize = 1024 * 1024;

/// Maximum number of chunks permitted in a single signed runtime manifest.
const MAX_MANIFEST_CHUNKS: usize = 256;

/// Decode a 64-character hex string into a fixed 32-byte array.
pub fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    let trimmed = hex.trim();
    if trimmed.len() != 64 {
        return None;
    }
    let bytes = trimmed.as_bytes();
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

/// Look up a pinned 32-byte Ed25519 public key by `key_id`.
pub fn lookup_trusted_pubkey(key_id: &str) -> Option<[u8; 32]> {
    let needle = key_id.trim();
    for &(id, hex_pk) in TRUSTED_RUNTIME_SIGNING_KEYS {
        if id == needle {
            return decode_hex_32(hex_pk);
        }
    }
    None
}

// ==================== Signed Manifest & Resume State Data Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SignedRuntimeChunk {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SignedRuntimeUpstream {
    pub repo: String,
    pub tag: String,
    pub commit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SignedRuntimeManifest {
    pub schema_version: u32,
    pub runtime_id: String,
    pub provider: String,
    pub display_name: String,
    pub platform: String,
    pub arch: String,
    pub license: String,
    pub key_id: String,
    pub release_sequence: u64,
    pub published_at: String,
    pub expires_at: String,
    pub upstream: SignedRuntimeUpstream,
    pub build_version: String,
    pub asset_name: String,
    pub size: u64,
    pub sha256: String,
    pub chunks: Vec<SignedRuntimeChunk>,
    pub source_archive: String,
    pub notes_zh: String,
}

/// Persistent resume cursor for single-`.part` sequential-append chunked downloads.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ChunkedResumeState {
    pub build_version: String,
    pub expected_sha256: String,
    pub expected_total_bytes: u64,
    pub completed_chunks: usize,
    pub verified_offset: u64,
}

/// Result of dual-source verified manifest acquisition.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SignedManifestFetchResult {
    pub manifest: SignedRuntimeManifest,
    /// Mirror source that delivered the verified manifest (`"gitcode"` or `"github"`).
    pub source: String,
}

/// Live progress snapshot emitted during single-`.part` chunked runtime downloads.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RuntimeDownloadProgress {
    /// `"downloading"` | `"verifying"` | `"done"`
    pub stage: String,
    pub source: String,
    pub current_chunk: usize,
    pub total_chunks: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub message: String,
}

/// Completed download & verification metadata returned by [`download_chunked_runtime_single_part`].
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RuntimeDownloadResult {
    pub source: String,
    pub build_version: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub output_path: String,
}

// ==================== Constant-Time SHA-256 & ELF64 x86_64 Validation ====================

fn normalize_sha256_hex(raw: &str) -> CoreResult<String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.len() != 64 || !norm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidInput(format!(
            "无效的 SHA-256 校验值格式（需 64 位十六进制）：{}",
            raw
        )));
    }
    Ok(norm)
}

/// Constant-time comparison of two 64-character hexadecimal SHA-256 digest strings.
///
/// Returns `false` if either input is not a valid 64-character ASCII hex digest.
pub fn ct_eq_sha256(a: &str, b: &str) -> bool {
    let Ok(na) = normalize_sha256_hex(a) else {
        return false;
    };
    let Ok(nb) = normalize_sha256_hex(b) else {
        return false;
    };
    bool::from(na.as_bytes().ct_eq(nb.as_bytes()))
}

/// Compute the lowercase 64-hex SHA-256 digest of a regular non-symlink file using O(1) RAM.
pub fn compute_file_sha256_hex(path: &Path) -> CoreResult<String> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝校验符号链接或非普通文件 '{}'",
            path.display()
        )));
    }
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Validate that `path` is a regular non-symlink ELF64 little-endian x86_64 binary within
/// `[min_bytes, max_bytes]` inclusive, returning its verified byte size.
pub fn validate_elf64_x86_64_file(
    path: &Path,
    min_bytes: u64,
    max_bytes: u64,
) -> CoreResult<u64> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝校验符号链接或非普通二进制文件：{}",
            path.display()
        )));
    }
    let size = meta.len();
    if size < min_bytes || size > max_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "二进制文件体积异常（{} 字节，允许范围 {}..={} 字节）",
            size, min_bytes, max_bytes
        )));
    }

    let mut f = std::fs::File::open(path)?;
    let mut hdr = [0u8; 20];
    f.read_exact(&mut hdr).map_err(|_| {
        CoreError::SecurityViolation("二进制文件头部截断，无法验证 ELF64 头".into())
    })?;

    if hdr[0..4] != [0x7F, b'E', b'L', b'F'] {
        return Err(CoreError::SecurityViolation(
            "下载文件不是有效的 Linux ELF 可执行文件（缺少 \\x7fELF 魔数）".into(),
        ));
    }
    if hdr[4] != 2 {
        return Err(CoreError::SecurityViolation(format!(
            "仅接受 64 位 ELF64 可执行文件（检测到 class={}）",
            hdr[4]
        )));
    }
    if hdr[5] != 1 {
        return Err(CoreError::SecurityViolation(format!(
            "仅接受小端序 ELF 可执行文件（检测到 data={}）",
            hdr[5]
        )));
    }
    let e_machine = u16::from_le_bytes([hdr[18], hdr[19]]);
    if e_machine != 62 {
        return Err(CoreError::SecurityViolation(format!(
            "仅接受 x86_64 架构可执行文件（e_machine=0x{:02X}，预期 0x3E）",
            e_machine
        )));
    }

    Ok(size)
}

// ==================== Strict Ed25519 Signed Manifest Verification ====================

/// Cryptographically and structurally verify a signed runtime manifest JSON payload against
/// its raw 64-byte Ed25519 signature.
///
/// Enforces:
/// 1. Bounded size (`1..=1 MiB`), no UTF-8 BOM (`0xEF 0xBB 0xBF`), and exact 64-byte signature
///    (zero unsigned downgrade).
/// 2. Strict Ed25519 verification (`VerifyingKey::verify_strict`) over exact `raw_json_bytes`
///    using the pinned trusted public key selected by `key_id` (or `pubkey_override` in tests).
/// 3. Exact `schema_version == 1`, `runtime_id`, `provider`, `platform == "linux"`,
///    `arch == "x86_64"`, non-empty `build_version`, safe single-filename `asset_name`, valid
///    64-hex `sha256`, `size > 0`, non-empty chunks with safe unique filenames + valid 64-hex
///    digests whose sizes sum strictly to `manifest.size`.
/// 4. Anti-replay: `manifest.release_sequence >= min_release_sequence`.
/// 5. Anti-freeze expiry: `expires_at` is valid RFC3339 and `now_utc <= expires_at`.
pub fn verify_signed_manifest_bytes(
    raw_json_bytes: &[u8],
    raw_sig_bytes: &[u8],
    expected_runtime_id: &str,
    expected_provider: &str,
    min_release_sequence: u64,
    now_utc: DateTime<Utc>,
    pubkey_override: Option<(&str, [u8; 32])>,
) -> CoreResult<SignedRuntimeManifest> {
    if raw_json_bytes.is_empty() || raw_json_bytes.len() > MAX_SIGNED_MANIFEST_BYTES {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：签名运行时清单体积非法（{} 字节）",
            raw_json_bytes.len()
        )));
    }
    if raw_json_bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：签名运行时清单包含 UTF-8 BOM，已拒绝验签".into(),
        ));
    }
    if raw_sig_bytes.len() != 64 {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：Ed25519 签名长度非法（{} 字节，预期 64 字节），禁止无签名降级",
            raw_sig_bytes.len()
        )));
    }

    let json_str = std::str::from_utf8(raw_json_bytes).map_err(|_| {
        CoreError::SecurityViolation("安全策略已拦截：签名运行时清单不是有效的 UTF-8 文本".into())
    })?;
    let mut manifest: SignedRuntimeManifest = serde_json::from_str(json_str).map_err(|e| {
        CoreError::InvalidInput(format!("解析签名运行时清单 JSON 失败：{}", e))
    })?;

    let key_id = manifest.key_id.trim();
    if key_id.is_empty() {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：运行时清单缺少签名密钥标识 key_id".into(),
        ));
    }

    let pubkey_bytes = match pubkey_override {
        Some((override_id, override_pk)) => {
            if key_id != override_id {
                return Err(CoreError::SecurityViolation(format!(
                    "安全策略已拦截：清单 key_id='{}' 与测试覆盖密钥 '{}' 不匹配",
                    key_id, override_id
                )));
            }
            override_pk
        }
        None => lookup_trusted_pubkey(key_id).ok_or_else(|| {
            CoreError::SecurityViolation(format!(
                "安全策略已拦截：未知或不受信任的运行时签名密钥 key_id='{}'",
                key_id
            ))
        })?,
    };

    let verifying_key = VerifyingKey::from_bytes(&pubkey_bytes).map_err(|e| {
        CoreError::SecurityViolation(format!("无效的 Ed25519 信任公钥：{}", e))
    })?;
    let sig_arr: [u8; 64] = raw_sig_bytes.try_into().map_err(|_| {
        CoreError::SecurityViolation("Ed25519 签名长度必须为 64 字节".into())
    })?;
    let signature = Signature::from_bytes(&sig_arr);
    verifying_key
        .verify_strict(raw_json_bytes, &signature)
        .map_err(|_| {
            CoreError::SecurityViolation(
                "安全策略已拦截：运行时清单 Ed25519 签名校验失败，文件可能被篡改".into(),
            )
        })?;

    // Semantic & structural invariants (evaluated ONLY after Ed25519 authenticity is proven)
    if manifest.schema_version != 1 {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：不支持的运行时清单版本 schema_version={}（预期 1）",
            manifest.schema_version
        )));
    }
    if manifest.runtime_id != expected_runtime_id {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：清单 runtime_id='{}' 与预期 '{}' 不匹配",
            manifest.runtime_id, expected_runtime_id
        )));
    }
    if manifest.provider != expected_provider {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：清单 provider='{}' 与预期 '{}' 不匹配",
            manifest.provider, expected_provider
        )));
    }
    if manifest.platform != "linux" || manifest.arch != "x86_64" {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：运行时目标平台/架构不受支持（platform='{}', arch='{}'）",
            manifest.platform, manifest.arch
        )));
    }
    if manifest.build_version.trim().is_empty() {
        return Err(CoreError::InvalidInput("运行时清单缺少 build_version".into()));
    }
    validate_single_entry_name(&manifest.asset_name)?;
    manifest.sha256 = normalize_sha256_hex(&manifest.sha256)?;
    if manifest.size == 0 {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：运行时清单声明总大小为 0".into(),
        ));
    }
    if manifest.chunks.is_empty() || manifest.chunks.len() > MAX_MANIFEST_CHUNKS {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：运行时清单分片数量非法（{} 个，允许 1..={}）",
            manifest.chunks.len(),
            MAX_MANIFEST_CHUNKS
        )));
    }

    let mut sum_size: u64 = 0;
    let mut seen_names: HashSet<String> = HashSet::with_capacity(manifest.chunks.len());
    for chunk in &mut manifest.chunks {
        let safe_name = validate_single_entry_name(&chunk.name)?;
        if !seen_names.insert(safe_name) {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：运行时清单包含重复的分片文件名 '{}'",
                chunk.name
            )));
        }
        if chunk.size == 0 {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：分片 '{}' 声明大小为 0",
                chunk.name
            )));
        }
        chunk.sha256 = normalize_sha256_hex(&chunk.sha256)?;
        sum_size = sum_size
            .checked_add(chunk.size)
            .ok_or_else(|| CoreError::SecurityViolation("分片总大小整数溢出".into()))?;
    }
    if sum_size != manifest.size {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：分片总大小（{}）与清单声明完整大小（{}）不一致",
            sum_size, manifest.size
        )));
    }

    // Anti-replay monotonicity check (sequence numbers are strictly >= 1 even on fresh installs)
    let effective_min_seq = min_release_sequence.max(1);
    if manifest.release_sequence < effective_min_seq {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：清单发布序号 release_sequence={} 低于最低安全基线 {}（疑似回放或降级攻击）",
            manifest.release_sequence, effective_min_seq
        )));
    }

    // Anti-freeze expiration check
    let expires_dt = DateTime::parse_from_rfc3339(manifest.expires_at.trim()).map_err(|_| {
        CoreError::SecurityViolation(format!(
            "安全策略已拦截：清单过期时间 expires_at='{}' 格式无效（需 RFC3339）",
            manifest.expires_at
        ))
    })?;
    let expires_utc = expires_dt.with_timezone(&Utc);
    if now_utc > expires_utc {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：签名运行时清单已于 {} 过期（防冻结攻击保护）",
            manifest.expires_at
        )));
    }

    Ok(manifest)
}

// ==================== Single-.part Sequential Append Resume Helpers ====================

fn atomic_write_state_json(state_path: &Path, state: &ChunkedResumeState) -> CoreResult<()> {
    ensure_not_symlink(state_path)?;
    let parent = state_path.parent().ok_or_else(|| {
        CoreError::InvalidInput(format!("无效的状态文件路径：{}", state_path.display()))
    })?;
    std::fs::create_dir_all(parent)?;
    let payload = serde_json::to_vec_pretty(state)?;
    let tmp = parent.join(format!(".part-state-{}.tmp", uuid::Uuid::new_v4()));
    let write_res = (|| -> CoreResult<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(&payload)?;
        f.flush()?;
        drop(f);
        ensure_not_symlink(state_path)?;
        std::fs::rename(&tmp, state_path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

fn reset_part_and_state(part_path: &Path, state_path: &Path) -> CoreResult<()> {
    ensure_not_symlink(part_path)?;
    ensure_not_symlink(state_path)?;
    let _ = std::fs::remove_file(part_path);
    let _ = std::fs::remove_file(state_path);
    Ok(())
}

/// Validate an existing `.part` + `.part.state.json` resume pair against `manifest`,
/// truncating any trailing partial bytes cleanly back to `verified_offset`.
///
/// If the pair is missing, stale, corrupted, or belongs to a different build/SHA-256,
/// removes stale files cleanly and returns `Ok((0, 0))`.
pub fn validate_or_reset_part_resume(
    part_path: &Path,
    state_path: &Path,
    manifest: &SignedRuntimeManifest,
) -> CoreResult<(usize, u64)> {
    ensure_not_symlink(part_path)?;
    ensure_not_symlink(state_path)?;

    let part_meta = match std::fs::symlink_metadata(part_path) {
        Ok(m) if !m.file_type().is_symlink() && m.is_file() => m,
        Ok(_) => {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：断点续传文件 '{}' 为符号链接或非普通文件",
                part_path.display()
            )));
        }
        Err(_) => {
            reset_part_and_state(part_path, state_path)?;
            return Ok((0, 0));
        }
    };

    let state_meta = match std::fs::symlink_metadata(state_path) {
        Ok(m) if !m.file_type().is_symlink() && m.is_file() => m,
        Ok(_) => {
            return Err(CoreError::SecurityViolation(format!(
                "安全策略已拦截：续传状态文件 '{}' 为符号链接或非普通文件",
                state_path.display()
            )));
        }
        Err(_) => {
            reset_part_and_state(part_path, state_path)?;
            return Ok((0, 0));
        }
    };

    if state_meta.len() > 64 * 1024 {
        reset_part_and_state(part_path, state_path)?;
        return Ok((0, 0));
    }

    let state_bytes = match std::fs::read(state_path) {
        Ok(b) => b,
        Err(_) => {
            reset_part_and_state(part_path, state_path)?;
            return Ok((0, 0));
        }
    };
    let state: ChunkedResumeState = match serde_json::from_slice(&state_bytes) {
        Ok(s) => s,
        Err(_) => {
            reset_part_and_state(part_path, state_path)?;
            return Ok((0, 0));
        }
    };

    let prefix_offset: Option<u64> = if state.completed_chunks <= manifest.chunks.len() {
        manifest.chunks[..state.completed_chunks]
            .iter()
            .try_fold(0u64, |acc, c| acc.checked_add(c.size))
    } else {
        None
    };

    let matches_manifest = state.build_version == manifest.build_version
        && ct_eq_sha256(&state.expected_sha256, &manifest.sha256)
        && state.expected_total_bytes == manifest.size
        && prefix_offset == Some(state.verified_offset)
        && part_meta.len() >= state.verified_offset;

    if !matches_manifest {
        reset_part_and_state(part_path, state_path)?;
        return Ok((0, 0));
    }

    // Truncate any unverified trailing partial bytes from an interrupted prior run.
    if part_meta.len() > state.verified_offset {
        let f = std::fs::OpenOptions::new().write(true).open(part_path)?;
        f.set_len(state.verified_offset)?;
        f.sync_data().ok();
    }

    Ok((state.completed_chunks, state.verified_offset))
}

/// Verify a downloaded chunk's exact size and constant-time SHA-256, seek/truncate `part_path`
/// to `expected_offset`, stream-append the chunk in 256 KiB buffers (with Pass-2 SHA-256 check),
/// flush, and atomically advance `state_path` to `(next_chunk_idx, new_offset)`.
#[allow(clippy::too_many_arguments)]
pub fn append_verified_chunk_to_part(
    part_path: &Path,
    state_path: &Path,
    chunk_file: &Path,
    expected_chunk_size: u64,
    expected_chunk_sha256: &str,
    expected_offset: u64,
    next_chunk_idx: usize,
    manifest: &SignedRuntimeManifest,
) -> CoreResult<u64> {
    ensure_not_symlink(part_path)?;
    ensure_not_symlink(state_path)?;

    let expected_chunk_sha = normalize_sha256_hex(expected_chunk_sha256)?;
    let manifest_sha = normalize_sha256_hex(&manifest.sha256)?;

    let chunk_meta = std::fs::symlink_metadata(chunk_file)?;
    if chunk_meta.file_type().is_symlink() || !chunk_meta.is_file() {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：拒绝追加符号链接或非普通分片文件 '{}'",
            chunk_file.display()
        )));
    }
    if chunk_meta.len() != expected_chunk_size {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：分片文件大小不匹配（实际 {} 字节，预期 {} 字节）",
            chunk_meta.len(),
            expected_chunk_size
        )));
    }

    // Pass 1: verify chunk SHA-256 BEFORE modifying `.part`.
    let pass1_sha = compute_file_sha256_hex(chunk_file)?;
    if !ct_eq_sha256(&pass1_sha, &expected_chunk_sha) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：分片 SHA-256 校验失败（实际 {}…，预期 {}…）",
            &pass1_sha[..16],
            &expected_chunk_sha[..16]
        )));
    }

    let new_offset = expected_offset
        .checked_add(expected_chunk_size)
        .ok_or_else(|| CoreError::SecurityViolation("续传写入偏移整数溢出".into()))?;
    if new_offset > manifest.size {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截：追加后总字节数 ({}) 超出清单声明大小 ({})",
            new_offset, manifest.size
        )));
    }
    if next_chunk_idx > manifest.chunks.len() {
        return Err(CoreError::InvalidInput(format!(
            "分片索引越界（next_chunk_idx={} > {}）",
            next_chunk_idx,
            manifest.chunks.len()
        )));
    }

    if let Some(parent) = part_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut part_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(part_path)?;
    let cur_part_len = part_file.metadata()?.len();
    if cur_part_len < expected_offset {
        return Err(CoreError::InvalidInput(format!(
            "断点文件长度 ({}) 小于预期偏移 ({})，无法安全追加",
            cur_part_len, expected_offset
        )));
    }

    part_file.set_len(expected_offset)?;
    part_file.seek(SeekFrom::Start(expected_offset))?;

    // Pass 2: stream chunk bytes into `.part` while re-hashing to guard against TOCTOU mutation.
    let mut src = std::fs::File::open(chunk_file)?;
    let mut pass2_hasher = Sha256::new();
    let mut written: u64 = 0;
    let mut buf = vec![0u8; 256 * 1024];
    let stream_res = (|| -> CoreResult<()> {
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            pass2_hasher.update(&buf[..n]);
            part_file.write_all(&buf[..n])?;
            written = written.saturating_add(n as u64);
        }
        part_file.flush()?;
        Ok(())
    })();

    if let Err(e) = stream_res {
        let _ = part_file.set_len(expected_offset);
        return Err(e);
    }

    let pass2_sha = format!("{:x}", pass2_hasher.finalize());
    if written != expected_chunk_size || !ct_eq_sha256(&pass2_sha, &expected_chunk_sha) {
        let _ = part_file.set_len(expected_offset);
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：写入分片过程中文件内容发生变化，已回滚偏移".into(),
        ));
    }
    drop(part_file);

    let next_state = ChunkedResumeState {
        build_version: manifest.build_version.clone(),
        expected_sha256: manifest_sha,
        expected_total_bytes: manifest.size,
        completed_chunks: next_chunk_idx,
        verified_offset: new_offset,
    };
    atomic_write_state_json(state_path, &next_state)?;

    Ok(new_offset)
}

// ==================== Strict HTTPS-443 Mirror Allowlist & Redirect Resolution ====================

/// Validate that a runtime mirror URL uses strict HTTPS on port 443 and targets an allowed
/// GitCode or GitHub host (matching `core/updater.rs` and `core/emulators.rs`).
pub fn validate_runtime_mirror_url(url: &str, source: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "运行时镜像链接包含非法空白或控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "运行时镜像链接必须使用 HTTPS-443：{}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(
            "运行时镜像链接域名或凭证格式非法".into(),
        ));
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝非 443 端口的运行时镜像链接：{}",
                port
            )));
        }
        h.to_ascii_lowercase()
    } else {
        authority.to_ascii_lowercase()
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
            "运行时镜像域名格式非法：{}",
            host
        )));
    }

    let allowed = match source.trim().to_ascii_lowercase().as_str() {
        "gitcode" => {
            host == "gitcode.com"
                || host == "api.gitcode.com"
                || host == "raw.gitcode.com"
                || host == "cdn-static.gitcode.com"
                || host.ends_with(".gitcode.com")
                || host == "gitcode.net"
                || host.ends_with(".gitcode.net")
                || host.ends_with(".myhuaweicloud.com")
                || host.ends_with(".huaweicloud.com")
                || host.ends_with(".aliyuncs.com")
        }
        "github" => {
            host == "github.com"
                || host == "api.github.com"
                || host == "raw.githubusercontent.com"
                || host == "objects.githubusercontent.com"
                || host == "release-assets.githubusercontent.com"
                || host == "github-releases.githubusercontent.com"
                || host.ends_with(".githubusercontent.com")
        }
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的运行时镜像源：{}",
                other
            )));
        }
    };

    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "域名 '{}' 不在 {} 运行时镜像 HTTPS-443 白名单内",
            host, source
        )));
    }

    Ok(host)
}

/// Safely resolve an absolute `https://` or origin-relative `/...` HTTP `Location` header.
pub fn resolve_runtime_redirect_url(current_url: &str, location: &str) -> CoreResult<String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err(CoreError::CommandFailed(
            "HTTP 重定向响应缺少 Location 目标地址".into(),
        ));
    }
    if loc.starts_with("https://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        let rest = current_url.trim().strip_prefix("https://").ok_or_else(|| {
            CoreError::SecurityViolation(format!("源镜像链接必须使用 HTTPS：{}", current_url))
        })?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
            return Err(CoreError::SecurityViolation(
                "无法安全解析镜像源主机名以拼接相对重定向路径".into(),
            ));
        }
        return Ok(format!("https://{}{}", authority, loc));
    }
    Err(CoreError::SecurityViolation(format!(
        "拒绝非 HTTPS 或非法重定向目标：{}",
        loc
    )))
}

// ==================== Linux Dual-Source Signed Fetcher & Single-.part Downloader ====================

#[cfg(target_os = "linux")]
fn validate_repo_slug(repo: &str) -> CoreResult<String> {
    let trimmed = repo.trim().trim_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|p| {
            p.is_empty()
                || p.len() > 80
                || *p == "."
                || *p == ".."
                || !p
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        })
    {
        return Err(CoreError::InvalidInput(format!(
            "无效的仓库标识（需 owner/repo 格式）：{}",
            repo
        )));
    }
    Ok(format!("{}/{}", parts[0], parts[1]))
}

#[cfg(target_os = "linux")]
fn validate_release_tag(tag: &str) -> CoreResult<String> {
    let trimmed = tag.trim();
    if trimmed.is_empty()
        || trimmed.len() > 120
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(CoreError::InvalidInput(format!(
            "无效的 Release 标签名：{}",
            tag
        )));
    }
    Ok(trimmed.to_string())
}

#[cfg(target_os = "linux")]
fn build_release_asset_url(source: &str, repo: &str, tag: &str, asset_name: &str) -> String {
    let base = if source == "gitcode" {
        "https://gitcode.com"
    } else {
        "https://github.com"
    };
    format!("{}/{}/releases/download/{}/{}", base, repo, tag, asset_name)
}

#[cfg(target_os = "linux")]
fn append_path_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

#[cfg(target_os = "linux")]
fn resolve_runtime_mirror_redirect_chain(initial_url: &str, source: &str) -> CoreResult<String> {
    let mut current = initial_url.trim().to_string();
    for _ in 0..=5 {
        validate_runtime_mirror_url(&current, source)?;
        let mut cmd = host_command("curl");
        if source == "gitcode" {
            cmd.args(["--noproxy", "*"]);
        }
        // Use `GET -r 0-0` instead of `HEAD` (`-I`): GitCode's ELB answers HEAD with synthetic 200 OK
        // without Location, while GET returns the real 302 -> signed CDN URL.
        let out = cmd
            .args([
                "-sS",
                "-r",
                "0-0",
                "-D",
                "-",
                "-o",
                "/dev/null",
                "--max-redirs",
                "0",
                "--proto",
                "=https",
                "--tlsv1.2",
                "--http1.1",
                "--connect-timeout",
                "15",
                "--max-time",
                "25",
                "-A",
                "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
                &current,
            ])
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("解析镜像跳转失败：{}", e)))?;

        let stderr_str = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        if !out.status.success() {
            return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
                format!("探测 {} 镜像跳转失败（{}）", source, out.status)
            } else {
                format!("探测 {} 镜像跳转失败：{}", source, stderr_str)
            }));
        }

        let headers = String::from_utf8_lossy(&out.stdout);
        let (status, location) = parse_http_redirect_header(&headers);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(raw_loc) = location else {
                return Err(CoreError::CommandFailed(format!(
                    "{} 返回 HTTP {} 但缺少 Location 跳转头",
                    source, status
                )));
            };
            let next_url = resolve_runtime_redirect_url(&current, &raw_loc)?;
            validate_runtime_mirror_url(&next_url, source)?;
            current = next_url;
            continue;
        }
        if matches!(status, 200 | 206) {
            return Ok(current);
        }
        return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
            format!("{} 镜像返回异常 HTTP 状态码 {}", source, status)
        } else {
            format!("{} 镜像返回异常 HTTP {}（{}）", source, status, stderr_str)
        }));
    }
    Err(CoreError::SecurityViolation(format!(
        "{} 镜像 HTTPS 重定向跳数超过上限（5 跳）",
        source
    )))
}

#[cfg(target_os = "linux")]
fn fetch_bounded_raw_bytes_linux(
    url: &str,
    source: &str,
    max_bytes: usize,
    staging_dir: &Path,
    file_label: &str,
) -> CoreResult<Vec<u8>> {
    let final_url = resolve_runtime_mirror_redirect_chain(url, source)?;
    let out_file = staging_dir.join(file_label);
    let _ = std::fs::remove_file(&out_file);
    ensure_not_symlink(&out_file)?;

    let max_filesize_str = max_bytes.to_string();
    let mut cmd = host_command("curl");
    if source == "gitcode" {
        cmd.args(["--noproxy", "*"]);
    }
    let out = cmd
        .args([
            "--silent",
            "--show-error",
            "--max-redirs",
            "0",
            "--max-filesize",
            max_filesize_str.as_str(),
            "--proto",
            "=https",
            "--tlsv1.2",
            "--http1.1",
            "--connect-timeout",
            "15",
            "--max-time",
            "30",
            "-w",
            "%{http_code}",
            "-A",
            "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
            "-o",
        ])
        .arg(&out_file)
        .arg(&final_url)
        .output()
        .map_err(|e| CoreError::CommandFailed(format!("调用 curl 失败：{}", e)))?;

    if !out.status.success() {
        let stderr_str = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        return Err(CoreError::CommandFailed(if stderr_str.is_empty() {
            format!("curl 请求失败（{}）", out.status)
        } else {
            format!("curl 请求失败：{}", stderr_str)
        }));
    }

    let http_code = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u16>()
        .ok();
    if http_code != Some(200) {
        return Err(CoreError::CommandFailed(format!(
            "预期 HTTP 200，实际返回 HTTP {}",
            http_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "未知".into())
        )));
    }

    let meta = std::fs::symlink_metadata(&out_file)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation("下载暂存文件异常".into()));
    }
    if meta.len() > max_bytes as u64 {
        return Err(CoreError::SecurityViolation(format!(
            "下载响应体积 ({} 字节) 超出安全上限 ({} 字节)",
            meta.len(),
            max_bytes
        )));
    }

    let mut data = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(&out_file)?
        .take((max_bytes as u64) + 1)
        .read_to_end(&mut data)?;
    if data.len() > max_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "下载响应读取体积超出安全上限 ({} 字节)",
            max_bytes
        )));
    }
    Ok(data)
}

/// Fetch and cryptographically verify a signed runtime manifest (`<manifest_filename>` +
/// `<manifest_filename>.sig`) using GitCode primary -> GitHub fallback on Linux.
///
/// If GitCode fails (including signature/replay/expiry rejection), immediately falls back to
/// GitHub. If BOTH sources fail, hard aborts — NEVER falls back to unsigned manifests!
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
pub fn fetch_verified_signed_manifest_dual_source(
    gitcode_repo: &str,
    github_repo: &str,
    release_tag: &str,
    manifest_filename: &str,
    expected_runtime_id: &str,
    expected_provider: &str,
    min_release_sequence: u64,
) -> CoreResult<SignedManifestFetchResult> {
    let gc_repo = validate_repo_slug(gitcode_repo)?;
    let gh_repo = validate_repo_slug(github_repo)?;
    let tag = validate_release_tag(release_tag)?;
    let safe_manifest = validate_single_entry_name(manifest_filename)?;
    let safe_sig = format!("{}.sig", safe_manifest);

    let tmp_root =
        std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    let staging = StagingDirGuard::create_with_prefix(&tmp_root, ".lindeck-manifest-")?;
    let sources = [("gitcode", gc_repo.as_str()), ("github", gh_repo.as_str())];

    let mut errors: Vec<String> = Vec::new();
    let mut saw_security_err = false;

    for (source, repo) in sources {
        let manifest_url = build_release_asset_url(source, repo, &tag, &safe_manifest);
        let sig_url = build_release_asset_url(source, repo, &tag, &safe_sig);

        let raw_json = match fetch_bounded_raw_bytes_linux(
            &manifest_url,
            source,
            MAX_SIGNED_MANIFEST_BYTES,
            &staging.path,
            &format!("{}-manifest.json", source),
        ) {
            Ok(b) => b,
            Err(e) => {
                if matches!(e, CoreError::SecurityViolation(_)) {
                    saw_security_err = true;
                }
                errors.push(format!("{}: 获取清单失败 ({})", source, e));
                continue;
            }
        };

        let raw_sig = match fetch_bounded_raw_bytes_linux(
            &sig_url,
            source,
            256,
            &staging.path,
            &format!("{}-manifest.sig", source),
        ) {
            Ok(b) => b,
            Err(e) => {
                if matches!(e, CoreError::SecurityViolation(_)) {
                    saw_security_err = true;
                }
                errors.push(format!("{}: 获取 Ed25519 签名失败 ({})", source, e));
                continue;
            }
        };

        match verify_signed_manifest_bytes(
            &raw_json,
            &raw_sig,
            expected_runtime_id,
            expected_provider,
            min_release_sequence,
            Utc::now(),
            None,
        ) {
            Ok(manifest) => {
                return Ok(SignedManifestFetchResult {
                    manifest,
                    source: source.to_string(),
                });
            }
            Err(e) => {
                if matches!(e, CoreError::SecurityViolation(_)) {
                    saw_security_err = true;
                }
                errors.push(format!("{}: 验签失败 ({})", source, e));
            }
        }
    }

    let detail = format!(
        "无法从 GitCode 或 GitHub 获取并通过 Ed25519 验签的运行时清单（{}）",
        errors.join("；")
    );
    if saw_security_err {
        Err(CoreError::SecurityViolation(detail))
    } else {
        Err(CoreError::CommandFailed(detail))
    }
}

/// Download a chunked signed runtime on Linux using single-`.part` sequential append with
/// persistent `.part.state.json` resume, strict HTTPS-443 dual-source fallback, cancellation
/// support, full SHA-256 verification, optional ELF64 x86_64 check, and atomic rename.
#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
pub fn download_chunked_runtime_single_part<F>(
    manifest: &SignedRuntimeManifest,
    preferred_source: &str,
    gitcode_repo: &str,
    github_repo: &str,
    release_tag: &str,
    dest_path: &Path,
    require_elf64: bool,
    chmod_exec: bool,
    cancel_flag: &AtomicBool,
    mut on_progress: F,
) -> CoreResult<RuntimeDownloadResult>
where
    F: FnMut(RuntimeDownloadProgress),
{
    let gc_repo = validate_repo_slug(gitcode_repo)?;
    let gh_repo = validate_repo_slug(github_repo)?;
    let tag = validate_release_tag(release_tag)?;
    let expected_full_sha = normalize_sha256_hex(&manifest.sha256)?;

    ensure_not_symlink(dest_path)?;
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let part_path = append_path_suffix(dest_path, ".part");
    let state_path = append_path_suffix(dest_path, ".part.state.json");
    let chunk_tmp = append_path_suffix(dest_path, ".chunk.tmp");
    ensure_not_symlink(&part_path)?;
    ensure_not_symlink(&state_path)?;
    ensure_not_symlink(&chunk_tmp)?;

    let (start_chunk_idx, mut verified_offset) =
        validate_or_reset_part_resume(&part_path, &state_path, manifest)?;

    let total_chunks = manifest.chunks.len();
    let total_bytes = manifest.size;
    let mut used_source_final = if preferred_source.eq_ignore_ascii_case("github") {
        "github".to_string()
    } else {
        "gitcode".to_string()
    };

    for idx in start_chunk_idx..total_chunks {
        if cancel_flag.load(Ordering::Acquire) {
            let _ = std::fs::remove_file(&chunk_tmp);
            return Err(CoreError::CommandFailed(
                "下载任务已取消（已保留已完成分片进度，下次可断点续传）".into(),
            ));
        }

        let chunk = &manifest.chunks[idx];
        let safe_chunk_name = validate_single_entry_name(&chunk.name)?;
        let max_chunk_filesize = chunk.size.saturating_add(1024 * 1024).to_string();

        let candidates: [(&str, &str); 2] = if used_source_final == "gitcode" {
            [("gitcode", gc_repo.as_str()), ("github", gh_repo.as_str())]
        } else {
            [("github", gh_repo.as_str()), ("gitcode", gc_repo.as_str())]
        };

        let mut chunk_ok = false;
        let mut last_err = String::new();

        for (src_kind, repo) in candidates {
            if cancel_flag.load(Ordering::Acquire) {
                let _ = std::fs::remove_file(&chunk_tmp);
                return Err(CoreError::CommandFailed(
                    "下载任务已取消（已保留已完成分片进度，下次可断点续传）".into(),
                ));
            }

            let raw_url = build_release_asset_url(src_kind, repo, &tag, &safe_chunk_name);
            let final_url = match resolve_runtime_mirror_redirect_chain(&raw_url, src_kind) {
                Ok(u) => u,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };

            // Reset partial chunk temp if oversized or already full-length (avoids HTTP 416)
            if let Ok(m) = std::fs::symlink_metadata(&chunk_tmp) {
                if m.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "拒绝写入符号链接分片暂存文件：{}",
                        chunk_tmp.display()
                    )));
                }
                if m.len() >= chunk.size {
                    let _ = std::fs::remove_file(&chunk_tmp);
                }
            }

            let src_label = if src_kind == "gitcode" {
                "GitCode 国内镜像"
            } else {
                "GitHub 官方镜像"
            };
            on_progress(RuntimeDownloadProgress {
                stage: "downloading".into(),
                source: src_kind.into(),
                current_chunk: idx + 1,
                total_chunks,
                downloaded_bytes: verified_offset.min(total_bytes),
                total_bytes,
                message: format!(
                    "正在从{}下载 {} 分片 {}/{}…",
                    src_label,
                    manifest.build_version,
                    idx + 1,
                    total_chunks
                ),
            });

            ensure_not_symlink(&chunk_tmp)?;
            let mut cmd = host_command("curl");
            if src_kind == "gitcode" {
                cmd.args(["--noproxy", "*"]);
            }
            let mut child = match cmd
                .args([
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--max-redirs",
                    "0",
                    "--max-filesize",
                    max_chunk_filesize.as_str(),
                    "--proto",
                    "=https",
                    "--tlsv1.2",
                    "--http1.1",
                    "--continue-at",
                    "-",
                    "--connect-timeout",
                    "20",
                    "--speed-time",
                    "35",
                    "--speed-limit",
                    "1024",
                    "-A",
                    "Mozilla/5.0 (X11; Linux x86_64) LinDeck/0.9",
                    "-o",
                ])
                .arg(&chunk_tmp)
                .arg(&final_url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(ch) => ch,
                Err(e) => {
                    last_err = e.to_string();
                    continue;
                }
            };

            let exit_status = loop {
                if cancel_flag.load(Ordering::Acquire) {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&chunk_tmp);
                    return Err(CoreError::CommandFailed(
                        "下载任务已取消（已保留已完成分片进度，下次可断点续传）".into(),
                    ));
                }
                match child.try_wait() {
                    Ok(Some(st)) => break Some(st),
                    Ok(None) => {
                        let cur_chunk =
                            std::fs::metadata(&chunk_tmp).map(|m| m.len()).unwrap_or(0);
                        let cur_total = verified_offset.saturating_add(cur_chunk).min(total_bytes);
                        on_progress(RuntimeDownloadProgress {
                            stage: "downloading".into(),
                            source: src_kind.into(),
                            current_chunk: idx + 1,
                            total_chunks,
                            downloaded_bytes: cur_total,
                            total_bytes,
                            message: format!(
                                "正在从{}下载 {} 分片 {}/{}…",
                                src_label,
                                manifest.build_version,
                                idx + 1,
                                total_chunks
                            ),
                        });
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        last_err = e.to_string();
                        break None;
                    }
                }
            };

            let Some(st) = exit_status else {
                let _ = std::fs::remove_file(&chunk_tmp);
                continue;
            };
            if !st.success() {
                let mut err_s = String::new();
                if let Some(mut se) = child.stderr.take() {
                    let _ = se.read_to_string(&mut err_s);
                }
                // Purge any partial/poisoned chunk prefix before switching to the alternate mirror
                // so the next mirror never appends via `--continue-at -` onto corrupt bytes.
                let _ = std::fs::remove_file(&chunk_tmp);
                last_err = concise_curl_stderr(&err_s);
                if last_err.is_empty() {
                    last_err = format!("curl 退出状态 {}", st);
                }
                continue;
            }

            match append_verified_chunk_to_part(
                &part_path,
                &state_path,
                &chunk_tmp,
                chunk.size,
                &chunk.sha256,
                verified_offset,
                idx + 1,
                manifest,
            ) {
                Ok(new_off) => {
                    let _ = std::fs::remove_file(&chunk_tmp);
                    verified_offset = new_off;
                    used_source_final = src_kind.to_string();
                    chunk_ok = true;
                    break;
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&chunk_tmp);
                    last_err = e.to_string();
                }
            }
        }

        if !chunk_ok {
            return Err(CoreError::CommandFailed(format!(
                "下载或校验分片 {}/{} 失败（再次重试可断点续传）：{}",
                idx + 1,
                total_chunks,
                last_err
            )));
        }
    }

    on_progress(RuntimeDownloadProgress {
        stage: "verifying".into(),
        source: used_source_final.clone(),
        current_chunk: total_chunks,
        total_chunks,
        downloaded_bytes: total_bytes,
        total_bytes,
        message: "分片下载完成，正在执行全量 SHA-256 与二进制完整性校验…".into(),
    });

    if verified_offset != total_bytes {
        let _ = reset_part_and_state(&part_path, &state_path);
        return Err(CoreError::SecurityViolation(format!(
            "最终拼装体积不匹配（实际 {} 字节，预期 {} 字节）",
            verified_offset, total_bytes
        )));
    }

    let actual_full_sha = compute_file_sha256_hex(&part_path)?;
    if !ct_eq_sha256(&actual_full_sha, &expected_full_sha) {
        let _ = reset_part_and_state(&part_path, &state_path);
        return Err(CoreError::SecurityViolation(format!(
            "全量 SHA-256 校验失败（实际 {}…，预期 {}…），已清理异常缓存",
            &actual_full_sha[..16],
            &expected_full_sha[..16]
        )));
    }

    if require_elf64 {
        if let Err(e) = validate_elf64_x86_64_file(&part_path, total_bytes, total_bytes) {
            let _ = reset_part_and_state(&part_path, &state_path);
            return Err(e);
        }
    }

    if chmod_exec {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part_path, std::fs::Permissions::from_mode(0o755))?;
    }

    ensure_not_symlink(dest_path)?;
    std::fs::rename(&part_path, dest_path)?;
    let _ = std::fs::remove_file(&state_path);
    let _ = std::fs::remove_file(&chunk_tmp);

    on_progress(RuntimeDownloadProgress {
        stage: "done".into(),
        source: used_source_final.clone(),
        current_chunk: total_chunks,
        total_chunks,
        downloaded_bytes: total_bytes,
        total_bytes,
        message: format!("已完成 {} 下载与全量校验", manifest.build_version),
    });

    Ok(RuntimeDownloadResult {
        source: used_source_final,
        build_version: manifest.build_version.clone(),
        size_bytes: total_bytes,
        sha256: expected_full_sha,
        output_path: dest_path.to_string_lossy().into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_rt_{}_{}", tag, Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn sha256_hex(data: &[u8]) -> String {
        format!("{:x}", Sha256::digest(data))
    }

    fn test_signing_key() -> (SigningKey, [u8; 32]) {
        let seed = [0x42u8; 32];
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        (sk, pk)
    }

    fn build_valid_manifest(chunk_a: &[u8], chunk_b: &[u8]) -> SignedRuntimeManifest {
        let mut full = Vec::with_capacity(chunk_a.len() + chunk_b.len());
        full.extend_from_slice(chunk_a);
        full.extend_from_slice(chunk_b);

        SignedRuntimeManifest {
            schema_version: 1,
            runtime_id: "shadps4".into(),
            provider: "shadps4-emu".into(),
            display_name: "shadPS4 (Bloodborne)".into(),
            platform: "linux".into(),
            arch: "x86_64".into(),
            license: "GPL-2.0-or-later".into(),
            key_id: "test-key-2026".into(),
            release_sequence: 10,
            published_at: "2026-12-01T00:00:00Z".into(),
            expires_at: "2027-06-01T00:00:00Z".into(),
            upstream: SignedRuntimeUpstream {
                repo: "shadps4-emu/shadPS4".into(),
                tag: "v0.10.0".into(),
                commit: "abcdef123456".into(),
            },
            build_version: "0.10.0-lindeck1".into(),
            asset_name: "shadPS4-x86_64.AppImage".into(),
            size: full.len() as u64,
            sha256: sha256_hex(&full),
            chunks: vec![
                SignedRuntimeChunk {
                    name: "shadps4.part001".into(),
                    size: chunk_a.len() as u64,
                    sha256: sha256_hex(chunk_a),
                },
                SignedRuntimeChunk {
                    name: "shadps4.part002".into(),
                    size: chunk_b.len() as u64,
                    sha256: sha256_hex(chunk_b),
                },
            ],
            source_archive: "shadPS4-source.tar.gz".into(),
            notes_zh: "测试签名清单".into(),
        }
    }

    #[test]
    fn default_trusted_pubkey_decodes_to_valid_ed25519_key() {
        let pk = lookup_trusted_pubkey(DEFAULT_RUNTIME_SIGNING_KEY_ID)
            .expect("default key_id must resolve");
        assert!(VerifyingKey::from_bytes(&pk).is_ok());
        assert!(lookup_trusted_pubkey("unknown-key-id").is_none());
    }

    #[test]
    fn verifies_signed_manifest_and_rejects_tamper_bom_short_sig_replay_and_expiry() {
        let (sk, pk) = test_signing_key();
        let now = DateTime::parse_from_rfc3339("2026-12-15T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let manifest = build_valid_manifest(b"chunk-one-payload", b"chunk-two-payload");
        let raw_json = serde_json::to_vec_pretty(&manifest).unwrap();
        let sig = sk.sign(&raw_json).to_bytes();

        // 1. Valid signature + metadata passes
        let verified = verify_signed_manifest_bytes(
            &raw_json,
            &sig,
            "shadps4",
            "shadps4-emu",
            10,
            now,
            Some(("test-key-2026", pk)),
        )
        .expect("valid signed manifest must verify");
        assert_eq!(verified.build_version, "0.10.0-lindeck1");
        assert_eq!(verified.chunks.len(), 2);

        // 2. 1-bit tamper in JSON payload MUST be rejected
        let mut tampered_json = raw_json.clone();
        tampered_json[12] ^= 0x01;
        assert!(matches!(
            verify_signed_manifest_bytes(
                &tampered_json,
                &sig,
                "shadps4",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 3. 1-bit tamper in signature MUST be rejected
        let mut tampered_sig = sig;
        tampered_sig[0] ^= 0x80;
        assert!(matches!(
            verify_signed_manifest_bytes(
                &raw_json,
                &tampered_sig,
                "shadps4",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 4. UTF-8 BOM prefix MUST be rejected even if validly signed!
        let mut bom_json = vec![0xEF, 0xBB, 0xBF];
        bom_json.extend_from_slice(&raw_json);
        let bom_sig = sk.sign(&bom_json).to_bytes();
        assert!(matches!(
            verify_signed_manifest_bytes(
                &bom_json,
                &bom_sig,
                "shadps4",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 5. Missing / empty / short signature MUST be rejected (no unsigned downgrade!)
        assert!(matches!(
            verify_signed_manifest_bytes(
                &raw_json,
                &[],
                "shadps4",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            verify_signed_manifest_bytes(
                &raw_json,
                &sig[..63],
                "shadps4",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 6. Anti-replay: `release_sequence < min_release_sequence` MUST be rejected
        assert!(matches!(
            verify_signed_manifest_bytes(
                &raw_json,
                &sig,
                "shadps4",
                "shadps4-emu",
                11,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 6b. Anti-replay fresh-install baseline: `release_sequence == 0` MUST be rejected even when `min_release_sequence == 0`
        let mut zero_seq = manifest.clone();
        zero_seq.release_sequence = 0;
        let zero_seq_json = serde_json::to_vec(&zero_seq).unwrap();
        let zero_seq_sig = sk.sign(&zero_seq_json).to_bytes();
        assert!(matches!(
            verify_signed_manifest_bytes(
                &zero_seq_json,
                &zero_seq_sig,
                "shadps4",
                "shadps4-emu",
                0,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 7. Anti-freeze expiry: `now_utc > expires_at` MUST be rejected
        let after_expiry = DateTime::parse_from_rfc3339("2027-06-01T00:00:01Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(matches!(
            verify_signed_manifest_bytes(
                &raw_json,
                &sig,
                "shadps4",
                "shadps4-emu",
                10,
                after_expiry,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 8. Wrong runtime_id or provider rejected even with valid signature
        assert!(matches!(
            verify_signed_manifest_bytes(
                &raw_json,
                &sig,
                "ppsspp",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 9. Chunk size sum mismatch rejected even if signed
        let mut bad_sum = manifest.clone();
        bad_sum.chunks[0].size += 1;
        let bad_sum_json = serde_json::to_vec(&bad_sum).unwrap();
        let bad_sum_sig = sk.sign(&bad_sum_json).to_bytes();
        assert!(matches!(
            verify_signed_manifest_bytes(
                &bad_sum_json,
                &bad_sum_sig,
                "shadps4",
                "shadps4-emu",
                10,
                now,
                Some(("test-key-2026", pk)),
            ),
            Err(CoreError::SecurityViolation(_))
        ));

        // 10. Unsafe chunk filename rejected even if signed
        let mut bad_chunk_name = manifest.clone();
        bad_chunk_name.chunks[0].name = "../evil.part".into();
        let bad_name_json = serde_json::to_vec(&bad_chunk_name).unwrap();
        let bad_name_sig = sk.sign(&bad_name_json).to_bytes();
        assert!(verify_signed_manifest_bytes(
            &bad_name_json,
            &bad_name_sig,
            "shadps4",
            "shadps4-emu",
            10,
            now,
            Some(("test-key-2026", pk)),
        )
        .is_err());

        // 11. Serde default compatibility on all models
        let _: SignedRuntimeManifest = serde_json::from_str("{}").unwrap();
        let _: ChunkedResumeState = serde_json::from_str("{}").unwrap();
        let _: RuntimeDownloadProgress = serde_json::from_str("{}").unwrap();
        let _: RuntimeDownloadResult = serde_json::from_str("{}").unwrap();
    }

    #[test]
    fn single_part_resume_truncates_trailing_garbage_and_rejects_bad_chunk_sha() {
        let dir = temp_test_dir("single_part");
        let chunk1_bytes = b"AAAA-chunk-1-payload-bytes!";
        let chunk2_bytes = b"BBBB-chunk-2-payload-final!";
        let manifest = build_valid_manifest(chunk1_bytes, chunk2_bytes);

        let part_path = dir.join("runtime.AppImage.part");
        let state_path = dir.join("runtime.AppImage.part.state.json");
        let c1_path = dir.join("c1.tmp");
        let c2_path = dir.join("c2.tmp");
        let bad_c2_path = dir.join("bad_c2.tmp");

        std::fs::write(&c1_path, chunk1_bytes).unwrap();
        std::fs::write(&c2_path, chunk2_bytes).unwrap();
        let mut corrupted_c2 = chunk2_bytes.to_vec();
        corrupted_c2[0] ^= 0xFF;
        std::fs::write(&bad_c2_path, &corrupted_c2).unwrap();

        // 1. Fresh start returns (0, 0)
        assert_eq!(
            validate_or_reset_part_resume(&part_path, &state_path, &manifest).unwrap(),
            (0, 0)
        );

        // 2. Append chunk 1 -> offset == chunk1.len(), state updated
        let off1 = append_verified_chunk_to_part(
            &part_path,
            &state_path,
            &c1_path,
            chunk1_bytes.len() as u64,
            &manifest.chunks[0].sha256,
            0,
            1,
            &manifest,
        )
        .expect("append chunk 1");
        assert_eq!(off1, chunk1_bytes.len() as u64);

        // 3. Simulate crash with trailing unverified garbage bytes appended to `.part`
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&part_path)
                .unwrap();
            f.write_all(b"TRAILING-UNVERIFIED-CRASH-GARBAGE").unwrap();
        }
        assert!(std::fs::metadata(&part_path).unwrap().len() > off1);

        // Resume MUST detect state match and cleanly truncate `.part` back to `off1`!
        let (resumed_chunks, resumed_off) =
            validate_or_reset_part_resume(&part_path, &state_path, &manifest)
                .expect("resume with truncation");
        assert_eq!((resumed_chunks, resumed_off), (1, off1));
        assert_eq!(std::fs::metadata(&part_path).unwrap().len(), off1);

        // 4. Corrupted chunk 2 SHA mismatch MUST be rejected without mutating `.part`!
        assert!(matches!(
            append_verified_chunk_to_part(
                &part_path,
                &state_path,
                &bad_c2_path,
                chunk2_bytes.len() as u64,
                &manifest.chunks[1].sha256,
                off1,
                2,
                &manifest,
            ),
            Err(CoreError::SecurityViolation(_))
        ));
        assert_eq!(std::fs::metadata(&part_path).unwrap().len(), off1);

        // 5. Valid chunk 2 completes the `.part` file with exact full SHA-256
        let off2 = append_verified_chunk_to_part(
            &part_path,
            &state_path,
            &c2_path,
            chunk2_bytes.len() as u64,
            &manifest.chunks[1].sha256,
            off1,
            2,
            &manifest,
        )
        .expect("append chunk 2");
        assert_eq!(off2, manifest.size);
        let full_sha = compute_file_sha256_hex(&part_path).unwrap();
        assert!(ct_eq_sha256(&full_sha, &manifest.sha256));

        // 6. Switching to a newer manifest build_version resets stale `.part` cleanly to (0, 0)
        let mut newer_manifest = manifest.clone();
        newer_manifest.build_version = "0.10.1-lindeck1".into();
        assert_eq!(
            validate_or_reset_part_resume(&part_path, &state_path, &newer_manifest).unwrap(),
            (0, 0)
        );
        assert!(!part_path.exists());
        assert!(!state_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_elf64_x86_64_and_mirror_https_allowlist() {
        let dir = temp_test_dir("elf_url");
        let elf_path = dir.join("valid.AppImage");
        let mut elf = vec![0u8; 256];
        elf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        elf[4] = 2;
        elf[5] = 1;
        elf[18..20].copy_from_slice(&62u16.to_le_bytes());
        std::fs::write(&elf_path, &elf).unwrap();

        assert_eq!(validate_elf64_x86_64_file(&elf_path, 64, 1024).unwrap(), 256);
        assert!(validate_elf64_x86_64_file(&elf_path, 512, 1024).is_err());

        // ARM64 ELF rejected
        let arm_path = dir.join("arm64.AppImage");
        let mut arm = elf.clone();
        arm[18..20].copy_from_slice(&183u16.to_le_bytes());
        std::fs::write(&arm_path, &arm).unwrap();
        assert!(matches!(
            validate_elf64_x86_64_file(&arm_path, 64, 1024),
            Err(CoreError::SecurityViolation(_))
        ));

        // Mirror URL allowlist checks
        assert!(validate_runtime_mirror_url(
            "https://gitcode.com/alltogether/lindeck/releases/download/tag/manifest.json",
            "gitcode"
        )
        .is_ok());
        assert!(validate_runtime_mirror_url(
            "https://cdn-static.gitcode.com/pkg/file.bin",
            "gitcode"
        )
        .is_ok());
        assert!(validate_runtime_mirror_url(
            "https://raw.gitcode.com/alltogether/lindeck/raw/main/file",
            "gitcode"
        )
        .is_ok());
        assert!(validate_runtime_mirror_url(
            "https://release-assets.githubusercontent.com/file.bin",
            "github"
        )
        .is_ok());
        assert!(validate_runtime_mirror_url(
            "https://raw.githubusercontent.com/Hukerr/lindeck/main/file",
            "github"
        )
        .is_ok());
        assert!(validate_runtime_mirror_url("http://gitcode.com/a/b", "gitcode").is_err());
        assert!(validate_runtime_mirror_url("https://gitcode.com:8443/a/b", "gitcode").is_err());
        assert!(validate_runtime_mirror_url("https://evil.example.com/a/b", "github").is_err());

        assert_eq!(
            resolve_runtime_redirect_url("https://gitcode.com/a/b", "/cdn/c").unwrap(),
            "https://gitcode.com/cdn/c"
        );
        assert!(resolve_runtime_redirect_url("https://gitcode.com/a/b", "http://evil.com/x").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
