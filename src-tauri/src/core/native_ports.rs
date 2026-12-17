//! Pure-Rust Core Engine for LinDeck Classic Native Linux Game Ports Hub.
//!
//! Supported native Linux x86_64 open-source engines:
//! 1. **Ship of Harkinian (`soh-oot`)** — *The Legend of Zelda: Ocarina of Time* native Linux port
//!    - Supports `cn` variant (`wonderfulnx/Shipwright-CN`, full iQue Simplified Chinese text/UI +
//!      optional HD Chinese font/menu `.o2r` mods) and `upstream` (`HarbourMasters/Shipwright`).
//!    - Built-in pure-Rust RFC 3174 SHA-1 verifier with N64 `.z64`/`.v64`/`.n64` byte-order
//!      auto-normalization against all 19 official `supportedHashes.json` entries.
//!    - Portable `$SHIP_HOME` layout under `~/Games/NativePorts/OcarinaOfTime/`.
//! 2. **DevilutionX (`devilutionx-diablo`)** — *Diablo 1 & Hellfire* native Linux engine
//!    - Official Linux x86_64 AppImage (`diasurgical/DevilutionX`) + CJK `fonts.mpq` + optional
//!      Blizzard free shareware demo `spawn.mpq` (`diasurgical/devilutionx-assets`).
//!    - Validates imported `.mpq` files (`MPQ\x1a` magic) and merges `diablo.ini` with strict `1`/`0`
//!      boolean values matching upstream `Ini::getBool()`.
//!    - Portable `--data-dir / --save-dir / --config-dir` layout under `~/Games/NativePorts/Diablo/`.
//!
//! Architecture & Compliance:
//! - Strictly pure Rust: ZERO UI runtime crate references; all host processes invoke
//!   `crate::core::host_cmd::host_command`; never writes `/usr`.
//! - ZERO copyrighted game ROMs or retail `DIABDAT.MPQ` files are ever bundled or downloaded.
//! - Dual-source verified mirror (GitCode primary -> GitHub fallback -> official GitHub Releases
//!   fallback) with strict HTTPS-443 redirect-hop host allowlisting, ELF64 x86_64 header checks,
//!   MPQ header checks, and ZIP security policy enforcement.
//! - Native Steam Gaming Mode integration writes `shortcuts.vdf`, explicitly strips any stale
//!   `CompatToolMapping` (zero Proton overhead), and installs offline bundled PNG Grid artwork.

use crate::core::db::Database;
use crate::core::env::{resolve_data_dir, resolve_home_dir};
use crate::core::error::{CoreError, CoreResult};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
#[cfg(target_os = "linux")]
use crate::core::runtime_download::validate_elf64_x86_64_file;
#[cfg(any(target_os = "linux", test))]
use crate::core::runtime_download::{compute_file_sha256_hex, ct_eq_sha256};
use crate::core::save_archive::{
    collect_regular_files_non_symlink, ensure_not_symlink, write_stored_zip_archive_with_policy,
    StagingDirGuard, ZipCompressionPolicy, ZipSecurityPolicy,
};
#[cfg(target_os = "linux")]
use crate::core::save_archive::{
    extract_deflate_zip_to_staging_linux, parse_zip_central_directory_with_limit,
    safe_install_staged_file, validate_zip_cd_entry_security,
};
#[cfg(target_os = "linux")]
use crate::core::steam_vdf::reap_child_process;
use crate::core::steam_vdf::{
    atomic_write_with_backup, compute_shortcut_appid, compute_shortcut_rungameid,
    discover_steam_accounts, extract_shortcut_entry, find_primary_steam_root, has_steam_grid_portrait,
    is_steam_running, parse_binary_vdf, relaunch_steam_silent, remove_compat_tool_mapping_file,
    remove_shortcut_in_doc, serialize_binary_vdf, shutdown_steam_gracefully,
    steam_grid_dir_for_shortcuts, upsert_shortcut_in_doc, write_steam_grid_artwork_file,
    BinaryVdfValue, ShortcutsDoc, SteamAccountInfo, SteamGridSlot, SteamShortcutEntry,
    UpsertShortcutParams,
};
#[cfg(target_os = "linux")]
use crate::core::updater::parse_http_redirect_header;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

// ==================== Port Identifiers & Constants ====================

pub const PORT_ID_SOH_OOT: &str = "soh-oot";
pub const PORT_ID_DEVILUTIONX: &str = "devilutionx-diablo";

pub const NATIVE_PORTS_MIRROR_TAG: &str = "native-ports";
pub const NATIVE_PORTS_MANIFEST_FILE: &str = "native-ports.json";
pub const MIRROR_GITCODE_REPO: &str = "alltogether/lindeck";
pub const MIRROR_GITHUB_REPO: &str = "Hukerr/lindeck";

pub const SOH_SHORTCUT_NAME: &str = "塞尔达传说：时之笛 · 原生 Linux";
pub const DEVILUTIONX_SHORTCUT_NAME: &str = "暗黑破坏神 1 · 原生 Linux";

pub const SOH_APPIMAGE_NAME: &str = "SoH.AppImage";
pub const SOH_WRAPPER_NAME: &str = "launch-soh.sh";
pub const DEVILUTIONX_APPIMAGE_NAME: &str = "DevilutionX.AppImage";
pub const DEVILUTIONX_WRAPPER_NAME: &str = "launch-devilutionx.sh";
pub const RUNTIME_META_NAME: &str = "runtime-meta.json";

pub const SOH_HD_FONT_O2R: &str = "chinese_font_hd.o2r";
pub const SOH_HD_MENU_O2R: &str = "chinese_menu_hd.o2r";

pub const MPQ_MAGIC: &[u8; 4] = b"MPQ\x1a";

const MIN_ROM_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ROM_BYTES: u64 = 68 * 1024 * 1024;
const MIN_MPQ_IMPORT_BYTES: u64 = 64 * 1024;
const MAX_MPQ_IMPORT_BYTES: u64 = 900 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MIN_APPIMAGE_BYTES: u64 = 5 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAX_APPIMAGE_BYTES: u64 = 180 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAX_COMPANION_ASSET_BYTES: u64 = 95 * 1024 * 1024;

const MAX_SAVE_BACKUP_ENTRIES: usize = 2_000;
const MAX_SAVE_BACKUP_SINGLE_FILE: u64 = 64 * 1024 * 1024;
const MAX_SAVE_BACKUP_TOTAL: u64 = 256 * 1024 * 1024;

const SAVE_BACKUP_POLICY: ZipSecurityPolicy = ZipSecurityPolicy {
    max_entries: MAX_SAVE_BACKUP_ENTRIES,
    max_total_uncompressed_bytes: MAX_SAVE_BACKUP_TOTAL,
    max_single_file_bytes: MAX_SAVE_BACKUP_SINGLE_FILE,
    compression: ZipCompressionPolicy::StoredOnly,
};

#[cfg(target_os = "linux")]
const UPSTREAM_ZIP_POLICY: ZipSecurityPolicy = ZipSecurityPolicy {
    max_entries: 10_000,
    max_total_uncompressed_bytes: 200 * 1024 * 1024,
    max_single_file_bytes: 180 * 1024 * 1024,
    compression: ZipCompressionPolicy::StoredOrDeflate,
};

#[cfg(target_os = "linux")]
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "gitcode.com",
    "raw.gitcode.com",
    "cdn-static.gitcode.com",
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

// Bundled offline PNG artwork for Steam Gaming Mode Grid (verified PNG, zero external network).
const SOH_GRID_PORTRAIT_PNG: &[u8] = include_bytes!("../../assets/native_ports/soh-oot-portrait.png");
const SOH_GRID_LANDSCAPE_PNG: &[u8] =
    include_bytes!("../../assets/native_ports/soh-oot-landscape.png");
const DEVILUTIONX_GRID_PORTRAIT_PNG: &[u8] =
    include_bytes!("../../assets/native_ports/devilutionx-portrait.png");
const DEVILUTIONX_GRID_LANDSCAPE_PNG: &[u8] =
    include_bytes!("../../assets/native_ports/devilutionx-landscape.png");

/// Official Ship of Harkinian supported ROM SHA-1 hashes (from `HarbourMasters/Shipwright/docs/supportedHashes.json`).
/// Tuple: `(sha1_lower, version_name, is_ntsc_us)`.
pub const SOH_SUPPORTED_ROM_HASHES: &[(&str, &str, bool)] = &[
    ("328a1f1beba30ce5e178f031662019eb32c5f3b5", "PAL 1.0", false),
    ("cfbb98d392e4a9d39da8285d10cbef3974c2f012", "PAL 1.1", false),
    ("0227d7c0074f2d0ac935631990da8ec5914597b4", "PAL GC", false),
    ("f46239439f59a2a594ef83cf68ef65043b1bffe2", "PAL MQ", false),
    (
        "cee6bc3c2a634b41728f2af8da54d9bf8cc14099",
        "PAL GC (Debug)",
        false,
    ),
    (
        "079b855b943d6ad8bd1eb026c0ed169ecbdac7da",
        "PAL MQ (Debug)",
        false,
    ),
    (
        "50bebedad9e0f10746a52b07239e47fa6c284d03",
        "PAL MQ (Debug)",
        false,
    ),
    (
        "cfecfdc58d650e71a200c81f033de4e6d617a9f6",
        "PAL MQ (Debug)",
        false,
    ),
    (
        "ad69c91157f6705e8ab06c79fe08aad47bb57ba7",
        "NTSC 1.0 (US)",
        true,
    ),
    (
        "d3ecb253776cd847a5aa63d859d8c89a2f37b364",
        "NTSC 1.1 (US)",
        true,
    ),
    (
        "41b3bdc48d98c48529219919015a1af22f5057c2",
        "NTSC 1.2 (US)",
        true,
    ),
    (
        "c892bbda3993e66bd0d56a10ecd30b1ee612210f",
        "NTSC 1.0 (JP)",
        false,
    ),
    (
        "dbfc81f655187dc6fefd93fa6798face770d579d",
        "NTSC 1.1 (JP)",
        false,
    ),
    (
        "fa5f5942b27480d60243c2d52c0e93e26b9e6b86",
        "NTSC 1.2 (JP)",
        false,
    ),
    (
        "b82710ba2bd3b4c6ee8aa1a7e9acf787dfc72e9b",
        "NTSC GC (US)",
        true,
    ),
    (
        "8b5d13aac69bfbf989861cfdc50b1d840945fc1d",
        "NTSC MQ (US)",
        true,
    ),
    (
        "0769c84615422d60f16925cd859593cdfa597f84",
        "NTSC GC (JP)",
        false,
    ),
    (
        "2ce2d1a9f0534c9cd9fa04ea5317b80da21e5e73",
        "NTSC GC (JP) (Collector's Edition)",
        false,
    ),
    (
        "dd14e143c4275861fe93ea79d0c02e36ae8c6c2f",
        "NTSC MQ (JP)",
        false,
    ),
];

/// Canonical DevilutionX MPQ filenames accepted for user asset import.
const DEVILUTIONX_ALLOWED_MPQS: &[(&str, &str)] = &[
    ("diabdat.mpq", "DIABDAT.MPQ"),
    ("spawn.mpq", "spawn.mpq"),
    ("fonts.mpq", "fonts.mpq"),
    ("hellfire.mpq", "hellfire.mpq"),
    ("hfmonk.mpq", "hfmonk.mpq"),
    ("hfmusic.mpq", "hfmusic.mpq"),
    ("hfvoice.mpq", "hfvoice.mpq"),
    ("devilutionx.mpq", "devilutionx.mpq"),
];

// ==================== Wrapper Script Generators ====================

pub fn build_soh_wrapper_script(extract_and_run: bool) -> String {
    let extract_line = if extract_and_run {
        "export APPIMAGE_EXTRACT_AND_RUN=1\n"
    } else {
        ""
    };
    format!(
        "#!/usr/bin/env bash\n\
set -euo pipefail\n\
{extract_line}\
export SHIP_HOME=\"${{LINDECK_SOH_DATA_DIR:-$HOME/Games/NativePorts/OcarinaOfTime}}\"\n\
mkdir -p \"$SHIP_HOME/mods\" \"$SHIP_HOME/Save\"\n\
cd \"$SHIP_HOME\"\n\
APPIMAGE=\"$(dirname \"$(readlink -f \"$0\")\")/{SOH_APPIMAGE_NAME}\"\n\
exec \"$APPIMAGE\" \"$@\"\n"
    )
}

pub fn build_devilutionx_wrapper_script(extract_and_run: bool) -> String {
    let extract_line = if extract_and_run {
        "export APPIMAGE_EXTRACT_AND_RUN=1\n"
    } else {
        ""
    };
    format!(
        "#!/usr/bin/env bash\n\
set -euo pipefail\n\
{extract_line}\
DATA_DIR=\"${{LINDECK_DIABLO_DATA_DIR:-$HOME/Games/NativePorts/Diablo}}\"\n\
mkdir -p \"$DATA_DIR/saves\"\n\
APPIMAGE=\"$(dirname \"$(readlink -f \"$0\")\")/{DEVILUTIONX_APPIMAGE_NAME}\"\n\
exec \"$APPIMAGE\" --data-dir \"$DATA_DIR\" --save-dir \"$DATA_DIR/saves\" --config-dir \"$DATA_DIR\" \"$@\"\n"
    )
}

// ==================== Public IPC & Persisted Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortRuntimeMeta {
    pub port_id: String,
    pub variant: String,
    pub version: String,
    pub source: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortAssetItem {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub required: bool,
    pub present: bool,
    pub size_bytes: u64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortRomCheck {
    pub path: String,
    pub file_name: String,
    pub valid: bool,
    pub sha1: String,
    pub byte_order: String,
    pub matched_version: Option<String>,
    pub is_ntsc_us: bool,
    pub size_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortStatus {
    pub port_id: String,
    pub title: String,
    pub subtitle: String,
    pub engine_name: String,
    pub upstream_repo: String,
    pub license: String,
    /// `"not_installed"` | `"ready"` | `"missing_exec_perm"` | `"missing_wrapper"` | `"corrupted"`
    pub runtime_health: String,
    pub runtime_installed: bool,
    pub runtime_variant: String,
    pub runtime_version: Option<String>,
    pub runtime_source: Option<String>,
    pub runtime_size_bytes: u64,
    pub runtime_dir: String,
    pub data_dir: String,
    pub saves_dir: String,
    pub backups_dir: String,
    /// True when the game has everything needed to boot into gameplay (or first-time ROM extraction).
    pub ready_to_play: bool,
    /// Human-friendly status summary for cards & headers.
    pub status_label: String,
    /// `"ready"` | `"demo_ready"` | `"needs_assets"` | `"needs_runtime"` | `"needs_repair"`
    pub readiness_tier: String,
    pub chinese_ready: bool,
    pub preset_applied: bool,
    /// SoH-specific status fields
    pub soh_o2r_ready: bool,
    pub soh_rom_ready: bool,
    pub soh_rom_version: Option<String>,
    pub soh_hd_font_installed: bool,
    pub soh_hd_menu_installed: bool,
    /// DevilutionX-specific status fields
    pub diablo_full_ready: bool,
    pub diablo_demo_ready: bool,
    pub diablo_hellfire_ready: bool,
    pub diablo_fonts_ready: bool,
    pub assets: Vec<NativePortAssetItem>,
    pub save_file_count: usize,
    pub backup_count: usize,
    pub latest_backup_at: Option<String>,
    pub steam_shortcut_present: bool,
    pub steam_shortcut_appid: Option<u32>,
    pub steam_uri: Option<String>,
    pub steam_artwork_synced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortsHubOverview {
    pub ports: Vec<NativePortStatus>,
    pub steam_accounts: Vec<SteamAccountInfo>,
    pub active_account_id: Option<String>,
    pub steam_running: bool,
    pub data_root: String,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortInstallRequest {
    pub port_id: String,
    /// `"cn"` or `"upstream"` for `soh-oot`; empty/ignored for `devilutionx-diablo`.
    pub variant: Option<String>,
    /// For `soh-oot` CN: install HD Chinese font & UI `.o2r` packs. For `devilutionx-diablo`: install `fonts.mpq`.
    pub include_extras: bool,
    /// For `devilutionx-diablo`: also download Blizzard's free Shareware demo `spawn.mpq`.
    pub download_demo: bool,
    /// If true, only download demo/extras without re-downloading the runtime AppImage when already present.
    pub extras_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NativePortInstallProgress {
    pub active: bool,
    pub port_id: String,
    /// `"idle"` | `"fetching_manifest"` | `"downloading"` | `"verifying"` | `"installing"` | `"done"` | `"cancelled"` | `"error"`
    pub stage: String,
    pub source_label: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
    pub error: Option<String>,
}

impl Default for NativePortInstallProgress {
    fn default() -> Self {
        Self {
            active: false,
            port_id: String::new(),
            stage: "idle".into(),
            source_label: String::new(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: String::new(),
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortImportResult {
    pub port_id: String,
    pub imported_files: Vec<String>,
    pub skipped_files: Vec<String>,
    pub rom_check: Option<NativePortRomCheck>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortShortcutSyncResult {
    pub port_id: String,
    pub appid_u32: u32,
    pub rungameid: u64,
    pub steam_uri: String,
    pub artwork_files_written: usize,
    pub steam_restarted: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortBackupResult {
    pub port_id: String,
    pub backup_path: String,
    pub file_count: usize,
    pub size_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NativePortActionResult {
    pub ok: bool,
    pub message: String,
}

// ==================== Mirror Manifest JSON Schema ====================

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct MirrorAssetRecord {
    asset_name: String,
    size_bytes: u64,
    sha256: String,
    download_url_gitcode: String,
    download_url_github: String,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct MirrorPortRecord {
    version: String,
    runtime: Option<MirrorAssetRecord>,
    fonts_mpq: Option<MirrorAssetRecord>,
    spawn_mpq: Option<MirrorAssetRecord>,
    hd_font_o2r: Option<MirrorAssetRecord>,
    hd_menu_o2r: Option<MirrorAssetRecord>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct NativePortsMirrorManifest {
    schema_version: u32,
    ports: std::collections::HashMap<String, MirrorPortRecord>,
}

// ==================== Pure-Rust Streaming RFC 3174 SHA-1 ====================

/// Dependency-free, streaming RFC 3174 SHA-1 hasher used exclusively for checking N64 ROM
/// compatibility against Ship of Harkinian's official `supportedHashes.json`.
#[derive(Debug, Clone)]
pub struct Sha1Hasher {
    state: [u32; 5],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Default for Sha1Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1Hasher {
    pub fn new() -> Self {
        Self {
            state: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) << 3);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = need.min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize_hex(mut self) -> String {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);
        format!(
            "{:08x}{:08x}{:08x}{:08x}{:08x}",
            self.state[0], self.state[1], self.state[2], self.state[3], self.state[4]
        )
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

// ==================== N64 ROM Byte-Order Normalization & Verification ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum N64RomByteOrder {
    /// Big-endian `.z64` (`80 37 12 40`)
    Z64,
    /// 16-bit byte-swapped `.v64` (`37 80 40 12`)
    V64,
    /// 32-bit little-endian `.n64` (`40 12 37 80`)
    N64,
}

impl N64RomByteOrder {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Z64 => "z64",
            Self::V64 => "v64",
            Self::N64 => "n64",
        }
    }
}

pub fn detect_n64_rom_byte_order(magic: &[u8; 4]) -> Option<N64RomByteOrder> {
    match magic {
        [0x80, 0x37, 0x12, 0x40] => Some(N64RomByteOrder::Z64),
        [0x37, 0x80, 0x40, 0x12] => Some(N64RomByteOrder::V64),
        [0x40, 0x12, 0x37, 0x80] => Some(N64RomByteOrder::N64),
        _ => None,
    }
}

/// Normalize a chunk (whose length MUST be a multiple of 4) into big-endian `.z64` byte order.
pub fn normalize_n64_rom_chunk(buf: &mut [u8], order: N64RomByteOrder) {
    match order {
        N64RomByteOrder::Z64 => {}
        N64RomByteOrder::V64 => {
            for pair in buf.chunks_exact_mut(2) {
                pair.swap(0, 1);
            }
        }
        N64RomByteOrder::N64 => {
            for word in buf.chunks_exact_mut(4) {
                word.reverse();
            }
        }
    }
}

pub fn lookup_soh_supported_hash(sha1_lower: &str) -> Option<(&'static str, bool)> {
    let needle = sha1_lower.trim().to_ascii_lowercase();
    for &(hash, name, is_ntsc_us) in SOH_SUPPORTED_ROM_HASHES {
        if hash == needle {
            return Some((name, is_ntsc_us));
        }
    }
    None
}

/// Validate a local N64 ROM file against Ship of Harkinian's official 19 SHA-1 hashes.
pub fn validate_soh_rom_file(path: &Path) -> CoreResult<NativePortRomCheck> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| {
        CoreError::NotFound(format!("未找到 ROM 文件：{}", path.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：不支持符号链接或非普通文件".into(),
        ));
    }
    let size = meta.len();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());

    if !(MIN_ROM_BYTES..=MAX_ROM_BYTES).contains(&size) || size % 4 != 0 {
        return Ok(NativePortRomCheck {
            path: path.to_string_lossy().into_owned(),
            file_name,
            valid: false,
            sha1: String::new(),
            byte_order: "unknown".into(),
            matched_version: None,
            is_ntsc_us: false,
            size_bytes: size,
            message: format!(
                "ROM 体积异常（{} 字节），原版《时之笛》N64/GC ROM 通常为 32 MB 或 64 MB 且 4 字节对齐",
                size
            ),
        });
    }

    let mut f = std::fs::File::open(path)?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic)?;
    let Some(order) = detect_n64_rom_byte_order(&magic) else {
        return Ok(NativePortRomCheck {
            path: path.to_string_lossy().into_owned(),
            file_name,
            valid: false,
            sha1: String::new(),
            byte_order: "unknown".into(),
            matched_version: None,
            is_ntsc_us: false,
            size_bytes: size,
            message: "文件头不是有效的 N64 ROM（.z64 / .v64 / .n64）；如果是压缩包请先解压出 ROM 文件".into(),
        });
    };

    // Hash the entire ROM in normalized big-endian `.z64` byte order.
    let mut hasher = Sha1Hasher::new();
    let mut first = magic;
    normalize_n64_rom_chunk(&mut first, order);
    hasher.update(&first);

    let mut buf = vec![0u8; 256 * 1024];
    let mut carry = Vec::<u8>::with_capacity(4);
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let mut slice_start = 0usize;
        if !carry.is_empty() {
            let need = 4 - carry.len();
            let take = need.min(n);
            carry.extend_from_slice(&buf[..take]);
            slice_start = take;
            if carry.len() == 4 {
                normalize_n64_rom_chunk(&mut carry, order);
                hasher.update(&carry);
                carry.clear();
            }
        }
        let rem = n - slice_start;
        let aligned = (rem / 4) * 4;
        if aligned > 0 {
            normalize_n64_rom_chunk(&mut buf[slice_start..slice_start + aligned], order);
            hasher.update(&buf[slice_start..slice_start + aligned]);
        }
        if rem > aligned {
            carry.extend_from_slice(&buf[slice_start + aligned..n]);
        }
    }
    if !carry.is_empty() {
        hasher.update(&carry);
    }

    let sha1 = hasher.finalize_hex();
    if let Some((version, is_ntsc_us)) = lookup_soh_supported_hash(&sha1) {
        let msg = if is_ntsc_us {
            format!(
                "校验通过：{}（SHA-1 匹配官方清单，完美兼容简体中文分支与原版）",
                version
            )
        } else {
            format!(
                "校验通过：{}（SHA-1 匹配官方清单；注：简体中文分支主要基于美版 NTSC-US 校对）",
                version
            )
        };
        Ok(NativePortRomCheck {
            path: path.to_string_lossy().into_owned(),
            file_name,
            valid: true,
            sha1,
            byte_order: order.as_str().into(),
            matched_version: Some(version.into()),
            is_ntsc_us,
            size_bytes: size,
            message: msg,
        })
    } else {
        Ok(NativePortRomCheck {
            path: path.to_string_lossy().into_owned(),
            file_name,
            valid: false,
            sha1: sha1.clone(),
            byte_order: order.as_str().into(),
            matched_version: None,
            is_ntsc_us: false,
            size_bytes: size,
            message: format!(
                "SHA-1（{}）不在官方支持的 19 个原版 ROM 清单内。请使用未修改的原版美版/欧版/日版《时之笛》ROM（不要使用民间汉化补丁改版 ROM）",
                &sha1[..12]
            ),
        })
    }
}

pub fn validate_soh_rom(rom_path: &str) -> CoreResult<NativePortRomCheck> {
    let trimmed = rom_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("请先选择 ROM 文件".into()));
    }
    validate_soh_rom_file(Path::new(trimmed))
}

// ==================== Path Roots & Portable Layout ====================

#[derive(Debug, Clone)]
pub struct NativePortsRoots {
    pub home_dir: PathBuf,
    pub data_dir: PathBuf,
    pub steam_root: Option<PathBuf>,
}

impl NativePortsRoots {
    pub fn resolve_system() -> Self {
        let home_dir = resolve_home_dir();
        let steam_root = find_primary_steam_root(&home_dir);
        Self {
            home_dir,
            data_dir: resolve_data_dir(),
            steam_root,
        }
    }

    pub fn games_root(&self) -> PathBuf {
        self.home_dir.join("Games").join("NativePorts")
    }

    pub fn runtime_dir(&self, port_id: &str) -> CoreResult<PathBuf> {
        validate_port_id(port_id)?;
        Ok(self.data_dir.join("runtimes").join("native_ports").join(port_id))
    }

    pub fn game_data_dir(&self, port_id: &str) -> CoreResult<PathBuf> {
        match port_id {
            PORT_ID_SOH_OOT => Ok(self.games_root().join("OcarinaOfTime")),
            PORT_ID_DEVILUTIONX => Ok(self.games_root().join("Diablo")),
            _ => Err(CoreError::InvalidInput(format!(
                "不支持的原生移植项目：{}",
                port_id
            ))),
        }
    }

    pub fn saves_dir(&self, port_id: &str) -> CoreResult<PathBuf> {
        let base = self.game_data_dir(port_id)?;
        match port_id {
            PORT_ID_SOH_OOT => Ok(base.join("Save")),
            PORT_ID_DEVILUTIONX => Ok(base.join("saves")),
            _ => Err(CoreError::InvalidInput(format!("不支持的项目：{}", port_id))),
        }
    }

    pub fn backups_dir(&self, port_id: &str) -> CoreResult<PathBuf> {
        Ok(self.game_data_dir(port_id)?.join("backups"))
    }

    pub fn appimage_path(&self, port_id: &str) -> CoreResult<PathBuf> {
        let dir = self.runtime_dir(port_id)?;
        match port_id {
            PORT_ID_SOH_OOT => Ok(dir.join(SOH_APPIMAGE_NAME)),
            PORT_ID_DEVILUTIONX => Ok(dir.join(DEVILUTIONX_APPIMAGE_NAME)),
            _ => Err(CoreError::InvalidInput(format!("不支持的项目：{}", port_id))),
        }
    }

    pub fn wrapper_path(&self, port_id: &str) -> CoreResult<PathBuf> {
        let dir = self.runtime_dir(port_id)?;
        match port_id {
            PORT_ID_SOH_OOT => Ok(dir.join(SOH_WRAPPER_NAME)),
            PORT_ID_DEVILUTIONX => Ok(dir.join(DEVILUTIONX_WRAPPER_NAME)),
            _ => Err(CoreError::InvalidInput(format!("不支持的项目：{}", port_id))),
        }
    }

    pub fn runtime_meta_path(&self, port_id: &str) -> CoreResult<PathBuf> {
        Ok(self.runtime_dir(port_id)?.join(RUNTIME_META_NAME))
    }
}

pub fn validate_port_id(port_id: &str) -> CoreResult<&'static str> {
    match port_id.trim() {
        PORT_ID_SOH_OOT => Ok(PORT_ID_SOH_OOT),
        PORT_ID_DEVILUTIONX => Ok(PORT_ID_DEVILUTIONX),
        other => Err(CoreError::InvalidInput(format!(
            "未知的原生移植项目 ID：{}",
            other
        ))),
    }
}

fn read_runtime_meta(path: &Path) -> Option<NativePortRuntimeMeta> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_text_atomic(dest: &Path, content: &str) -> CoreResult<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ensure_not_symlink(dest)?;
    let tmp = dest.with_file_name(format!(
        ".{}.{}.tmp",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
        uuid::Uuid::new_v4()
    ));
    let write_res = (|| -> CoreResult<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        CoreError::Io(e)
    })?;
    Ok(())
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(unix)]
fn set_mode_0755(path: &Path) -> CoreResult<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_mode_0755(_path: &Path) -> CoreResult<()> {
    Ok(())
}

fn write_wrapper_script(roots: &NativePortsRoots, port_id: &str) -> CoreResult<PathBuf> {
    let path = roots.wrapper_path(port_id)?;
    let content = match port_id {
        PORT_ID_SOH_OOT => build_soh_wrapper_script(false),
        PORT_ID_DEVILUTIONX => build_devilutionx_wrapper_script(false),
        _ => return Err(CoreError::InvalidInput(format!("不支持的项目：{}", port_id))),
    };
    write_text_atomic(&path, &content)?;
    set_mode_0755(&path)?;
    Ok(path)
}

fn inspect_runtime_health(roots: &NativePortsRoots, port_id: &str) -> (String, u64) {
    let Ok(app) = roots.appimage_path(port_id) else {
        return ("not_installed".into(), 0);
    };
    let Ok(wrapper) = roots.wrapper_path(port_id) else {
        return ("not_installed".into(), 0);
    };
    let Ok(meta) = std::fs::symlink_metadata(&app) else {
        return ("not_installed".into(), 0);
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return ("corrupted".into(), 0);
    }
    let size = meta.len();
    if size < 64 {
        return ("corrupted".into(), size);
    }
    // Check ELF magic header quickly
    let mut magic = [0u8; 4];
    if std::fs::File::open(&app)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_err()
        || magic != [0x7F, b'E', b'L', b'F']
    {
        return ("corrupted".into(), size);
    }
    if !is_executable_file(&app) {
        return ("missing_exec_perm".into(), size);
    }
    if !wrapper.is_file() || !is_executable_file(&wrapper) {
        return ("missing_wrapper".into(), size);
    }
    ("ready".into(), size)
}

fn find_case_insensitive_file(dir: &Path, canonical_name: &str) -> Option<(PathBuf, u64)> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if name.eq_ignore_ascii_case(canonical_name) {
                return Some((path, meta.len()));
            }
        }
    }
    None
}

fn find_soh_rom_in_dir(dir: &Path) -> Option<(PathBuf, u64)> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "z64" | "v64" | "n64") && meta.len() >= MIN_ROM_BYTES {
            return Some((path, meta.len()));
        }
    }
    None
}

fn count_regular_files(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    let mut count = 0usize;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if let Ok(m) = std::fs::symlink_metadata(e.path()) {
                if !m.file_type().is_symlink() && m.is_file() {
                    count += 1;
                }
            }
        }
    }
    count
}

fn list_backup_summary(backups_dir: &Path) -> (usize, Option<String>) {
    if !backups_dir.is_dir() {
        return (0, None);
    }
    let mut count = 0usize;
    let mut latest: Option<(std::time::SystemTime, String)> = None;
    if let Ok(entries) = std::fs::read_dir(backups_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("zip"))
                .unwrap_or(false)
            {
                if let Ok(m) = std::fs::symlink_metadata(&p) {
                    if !m.file_type().is_symlink() && m.is_file() {
                        count += 1;
                        if let Ok(mt) = m.modified() {
                            let ts = chrono::DateTime::<Utc>::from(mt).to_rfc3339();
                            if latest.as_ref().map(|(prev, _)| mt > *prev).unwrap_or(true) {
                                latest = Some((mt, ts));
                            }
                        }
                    }
                }
            }
        }
    }
    (count, latest.map(|(_, s)| s))
}

fn select_account<'a>(
    accounts: &'a [SteamAccountInfo],
    account_id: Option<&str>,
) -> Option<&'a SteamAccountInfo> {
    match account_id {
        Some(id) => accounts.iter().find(|a| a.account_id == id),
        None => accounts
            .iter()
            .find(|a| a.most_recent)
            .or_else(|| accounts.first()),
    }
}

// The ordinary Steam shortcut listing deduplicates by AppID for display.
// Mutations must see all raw entries: a removal by ID would affect *every*
// duplicate, and an update by ID would overwrite whichever record came first.
struct PortShortcuts {
    path: PathBuf,
    original: Option<Vec<u8>>,
    doc: ShortcutsDoc,
    entries: Vec<SteamShortcutEntry>,
}

impl PortShortcuts {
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

    fn load(account: &SteamAccountInfo) -> CoreResult<Self> {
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

    fn save(&self) -> CoreResult<()> {
        if Self::read(&self.path)? != self.original {
            return Err(CoreError::InvalidInput(
                "Steam 快捷方式已变化，请刷新后重试".into(),
            ));
        }
        atomic_write_with_backup(&self.path, &serialize_binary_vdf(&self.doc))
    }
}

fn find_port_shortcut(
    shortcuts: &[SteamShortcutEntry],
    wrapper_path: &Path,
    port_id: &str,
) -> CoreResult<Option<SteamShortcutEntry>> {
    let (tag, name) = match port_id {
        PORT_ID_SOH_OOT => ("SoH", SOH_SHORTCUT_NAME),
        PORT_ID_DEVILUTIONX => ("DevilutionX", DEVILUTIONX_SHORTCUT_NAME),
        _ => return Err(CoreError::InvalidInput("未知原生移植项目".into())),
    };
    let wrapper = wrapper_path.to_string_lossy();
    let mut managed = None;
    for entry in shortcuts {
        // A similar script name, a tag alone, or even an untagged entry using
        // this wrapper is not proof that LinDeck owns the shortcut.
        if !entry.exe_unquoted.eq_ignore_ascii_case(&wrapper) {
            continue;
        }
        if managed.is_some()
            || entry.exe_unquoted != wrapper
            || !["LinDeck", "NativeLinux", "NativePort", tag]
                .iter()
                .all(|expected| entry.tags.iter().any(|t| t.eq_ignore_ascii_case(expected)))
        {
            return Err(CoreError::InvalidInput(format!(
                "启动脚本已被其他快捷方式使用，未修改「{}」。请在 Steam 中核对入口",
                entry.app_name
            )));
        }
        managed = Some(entry.clone());
    }
    let id = managed
        .as_ref()
        .map(|e| e.appid_u32)
        .unwrap_or_else(|| compute_shortcut_appid(&wrapper, name));
    let matches = shortcuts.iter().filter(|e| e.appid_u32 == id).count();
    if matches != managed.is_some() as usize {
        return Err(CoreError::InvalidInput(format!(
            "Steam AppID {} 与其他快捷方式冲突，已停止操作",
            id
        )));
    }
    Ok(managed)
}

// ==================== Steam Deck Golden Presets ====================

/// Merge Steam Deck handheld golden preset into `shipofharkinian.json` while preserving all
/// unrelated user settings. All CVar keys are verified directly against `Shipwright-CN` &
/// `libultraship` C++ sources (`ConfigUpdaters.cpp`, `SohMenuSettings.cpp`, `Window.cpp`).
pub fn merge_soh_preset_json(
    existing_raw: Option<&str>,
    is_cn_variant: bool,
    has_hd_mods: bool,
) -> CoreResult<String> {
    let mut root: Value = match existing_raw {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(raw).unwrap_or_else(|_| Value::Object(Map::new()))
        }
        _ => Value::Object(Map::new()),
    };
    if !root.is_object() {
        root = Value::Object(Map::new());
    }

    let obj = root.as_object_mut().expect("object");
    let cvars = obj
        .entry("CVars")
        .or_insert_with(|| Value::Object(Map::new()));
    if !cvars.is_object() {
        *cvars = Value::Object(Map::new());
    }
    let g_settings = cvars
        .as_object_mut()
        .expect("cvars obj")
        .entry("gSettings")
        .or_insert_with(|| Value::Object(Map::new()));
    if !g_settings.is_object() {
        *g_settings = Value::Object(Map::new());
    }
    let gs = g_settings.as_object_mut().expect("gSettings obj");

    if is_cn_variant {
        // LANGUAGE_CHI = 4 in `wonderfulnx/Shipwright-CN` `soh/include/z64.h`
        gs.insert("Languages".into(), Value::from(4));
        gs.insert("TitleScreenTranslation".into(), Value::from(1));
    }
    gs.insert("MatchRefreshRate".into(), Value::from(1));
    gs.insert("ControlNav".into(), Value::from(1));
    gs.insert("SdlWindowedFullscreen".into(), Value::from(1));
    if has_hd_mods {
        gs.insert("AltAssets".into(), Value::from(1));
    }

    let free_look = gs
        .entry("FreeLook")
        .or_insert_with(|| Value::Object(Map::new()));
    if !free_look.is_object() {
        *free_look = Value::Object(Map::new());
    }
    free_look
        .as_object_mut()
        .expect("FreeLook obj")
        .insert("Enabled".into(), Value::from(1));

    let window = obj
        .entry("Window")
        .or_insert_with(|| Value::Object(Map::new()));
    if !window.is_object() {
        *window = Value::Object(Map::new());
    }
    let fullscreen = window
        .as_object_mut()
        .expect("Window obj")
        .entry("Fullscreen")
        .or_insert_with(|| Value::Object(Map::new()));
    if !fullscreen.is_object() {
        *fullscreen = Value::Object(Map::new());
    }
    let fs_obj = fullscreen.as_object_mut().expect("Fullscreen obj");
    fs_obj.insert("Enabled".into(), Value::from(true));
    fs_obj.insert("Width".into(), Value::from(1280));
    fs_obj.insert("Height".into(), Value::from(800));

    let mut out = serde_json::to_string_pretty(&root)
        .map_err(|e| CoreError::CommandFailed(format!("序列化 shipofharkinian.json 失败：{}", e)))?;
    out.push('\n');
    Ok(out)
}

/// Merge Steam Deck handheld golden preset into `diablo.ini` while preserving all existing
/// sections and comments. Strictly emits `1`/`0` for booleans per DevilutionX `Ini::getBool()`.
pub fn merge_devilutionx_ini(existing_raw: Option<&str>, enable_zh_cn: bool) -> String {
    let mut updates: Vec<(&str, Vec<(&str, &str)>)> = vec![(
        "Graphics",
        vec![("Fullscreen", "1"), ("Upscale", "1"), ("Fit to Screen", "1")],
    )];
    if enable_zh_cn {
        updates.push(("Language", vec![("Code", "zh_CN")]));
    }

    let mut lines: Vec<String> = existing_raw
        .unwrap_or("")
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();

    for (section, pairs) in updates {
        let header = format!("[{}]", section);
        let section_start = lines
            .iter()
            .position(|l| l.trim().eq_ignore_ascii_case(&header));
        if let Some(start_idx) = section_start {
            let section_end = lines[start_idx + 1..]
                .iter()
                .position(|l| {
                    let t = l.trim();
                    t.starts_with('[') && t.ends_with(']')
                })
                .map(|rel| start_idx + 1 + rel)
                .unwrap_or(lines.len());

            let mut insert_offset = section_end;
            for (k, v) in pairs {
                let mut found = false;
                for line in &mut lines[start_idx + 1..section_end] {
                    if let Some((existing_k, _)) = line.split_once('=') {
                        if existing_k.trim().eq_ignore_ascii_case(k) {
                            *line = format!("{}={}", k, v);
                            found = true;
                            break;
                        }
                    }
                }
                if !found {
                    lines.insert(insert_offset, format!("{}={}", k, v));
                    insert_offset += 1;
                }
            }
        } else {
            if !lines.is_empty() && !lines.last().map(|l| l.is_empty()).unwrap_or(true) {
                lines.push(String::new());
            }
            lines.push(header);
            for (k, v) in pairs {
                lines.push(format!("{}={}", k, v));
            }
        }
    }

    let mut out = lines.join("\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn check_soh_preset_applied(config_path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(config_path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    val.pointer("/CVars/gSettings/MatchRefreshRate")
        .and_then(|v| v.as_i64())
        == Some(1)
        && val
            .pointer("/CVars/gSettings/FreeLook/Enabled")
            .and_then(|v| v.as_i64())
            == Some(1)
}

fn check_devilutionx_preset_applied(ini_path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(ini_path) else {
        return false;
    };
    let mut in_graphics = false;
    let mut fs_ok = false;
    let mut up_ok = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_graphics = t.eq_ignore_ascii_case("[Graphics]");
            continue;
        }
        if in_graphics {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case("Fullscreen") && v.trim() == "1" {
                    fs_ok = true;
                }
                if k.trim().eq_ignore_ascii_case("Upscale") && v.trim() == "1" {
                    up_ok = true;
                }
            }
        }
    }
    fs_ok && up_ok
}

pub fn apply_native_port_preset_with_roots(
    roots: &NativePortsRoots,
    port_id: &str,
) -> CoreResult<NativePortActionResult> {
    let pid = validate_port_id(port_id)?;
    let data_dir = roots.game_data_dir(pid)?;
    std::fs::create_dir_all(&data_dir)?;

    match pid {
        PORT_ID_SOH_OOT => {
            let meta = read_runtime_meta(&roots.runtime_meta_path(pid)?);
            let is_cn = meta
                .as_ref()
                .map(|m| m.variant != "upstream")
                .unwrap_or(true);
            let mods_dir = data_dir.join("mods");
            let has_hd = mods_dir.join(SOH_HD_FONT_O2R).is_file()
                || mods_dir.join(SOH_HD_MENU_O2R).is_file();
            let cfg_path = data_dir.join("shipofharkinian.json");
            let existing = std::fs::read_to_string(&cfg_path).ok();
            let merged = merge_soh_preset_json(existing.as_deref(), is_cn, has_hd)?;
            write_text_atomic(&cfg_path, &merged)?;
            Ok(NativePortActionResult {
                ok: true,
                message: if is_cn {
                    "已写入《时之笛》Steam Deck 黄金预设（简体中文、匹配屏幕高刷、右摇杆自由视角、1280×800 全屏、手柄菜单导航）".into()
                } else {
                    "已写入《时之笛》Steam Deck 黄金预设（匹配屏幕高刷、右摇杆自由视角、1280×800 全屏、手柄菜单导航）".into()
                },
            })
        }
        PORT_ID_DEVILUTIONX => {
            let has_fonts = find_case_insensitive_file(&data_dir, "fonts.mpq").is_some();
            let ini_path = data_dir.join("diablo.ini");
            let existing = std::fs::read_to_string(&ini_path).ok();
            let merged = merge_devilutionx_ini(existing.as_deref(), has_fonts);
            write_text_atomic(&ini_path, &merged)?;
            Ok(NativePortActionResult {
                ok: true,
                message: if has_fonts {
                    "已写入《暗黑破坏神 1》Steam Deck 黄金预设（简体中文 zh_CN、全屏自适应缩放）".into()
                } else {
                    "已写入《暗黑破坏神 1》画面全屏预设（补装 fonts.mpq 后将自动启用简体中文）".into()
                },
            })
        }
        _ => unreachable!(),
    }
}

pub fn apply_native_port_preset(db: &Database, port_id: &str) -> CoreResult<NativePortActionResult> {
    let roots = NativePortsRoots::resolve_system();
    let res = apply_native_port_preset_with_roots(&roots, port_id)?;
    let _ = db.record_audit("native_ports", "apply_preset", port_id, &res.message, 0, "ok");
    Ok(res)
}

// ==================== Hub Inspection ====================

#[cfg(target_os = "linux")]
fn free_bytes_for_path(path: &Path) -> u64 {
    let probe = if path.exists() {
        path
    } else if let Some(p) = path.parent() {
        if p.exists() {
            p
        } else {
            Path::new("/")
        }
    } else {
        Path::new("/")
    };
    let Ok(cstr) = std::ffi::CString::new(probe.to_string_lossy().as_bytes()) else {
        return 0;
    };
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(cstr.as_ptr(), &mut st) == 0 {
            return (st.f_bavail as u64).saturating_mul(st.f_frsize as u64);
        }
    }
    0
}

#[cfg(not(target_os = "linux"))]
fn free_bytes_for_path(_path: &Path) -> u64 {
    0
}

pub fn inspect_native_ports_hub_with_roots(
    roots: &NativePortsRoots,
    account_id: Option<&str>,
) -> NativePortsHubOverview {
    let accounts = roots
        .steam_root
        .as_deref()
        .map(discover_steam_accounts)
        .unwrap_or_default();
    let active_account = select_account(&accounts, account_id).cloned();
    let shortcuts = active_account.as_ref()
        .and_then(|acc| PortShortcuts::load(acc).ok())
        .map(|file| file.entries)
        .unwrap_or_default();
    let grid_dir = active_account
        .as_ref()
        .and_then(|acc| steam_grid_dir_for_shortcuts(Path::new(&acc.shortcuts_vdf_path)));

    let soh = inspect_soh_port(roots, &shortcuts, grid_dir.as_deref());
    let diablo = inspect_devilutionx_port(roots, &shortcuts, grid_dir.as_deref());

    let data_root = roots.games_root();
    let free_bytes = free_bytes_for_path(&data_root);

    NativePortsHubOverview {
        ports: vec![soh, diablo],
        steam_accounts: accounts,
        active_account_id: active_account.map(|a| a.account_id),
        steam_running: is_steam_running(&roots.home_dir),
        data_root: data_root.to_string_lossy().into_owned(),
        free_bytes,
    }
}

fn inspect_soh_port(
    roots: &NativePortsRoots,
    shortcuts: &[SteamShortcutEntry],
    grid_dir: Option<&Path>,
) -> NativePortStatus {
    let pid = PORT_ID_SOH_OOT;
    let runtime_dir = roots.runtime_dir(pid).unwrap_or_default();
    let data_dir = roots.game_data_dir(pid).unwrap_or_default();
    let saves_dir = roots.saves_dir(pid).unwrap_or_default();
    let backups_dir = roots.backups_dir(pid).unwrap_or_default();
    let wrapper_path = roots.wrapper_path(pid).unwrap_or_default();

    let (runtime_health, runtime_size_bytes) = inspect_runtime_health(roots, pid);
    let runtime_installed = runtime_health == "ready";
    let meta = roots
        .runtime_meta_path(pid)
        .ok()
        .and_then(|p| read_runtime_meta(&p));
    let runtime_variant = meta
        .as_ref()
        .map(|m| m.variant.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "cn".into());

    let oot_o2r = find_case_insensitive_file(&data_dir, "oot.o2r");
    let oot_mq_o2r = find_case_insensitive_file(&data_dir, "oot-mq.o2r");
    let soh_o2r_ready = oot_o2r.is_some() || oot_mq_o2r.is_some();

    let found_rom = find_soh_rom_in_dir(&data_dir);
    let soh_rom_ready = found_rom.is_some();
    let soh_rom_version = found_rom.as_ref().and_then(|(p, _)| {
        // Lightweight fast label from filename when already validated on import
        p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string())
    });

    let mods_dir = data_dir.join("mods");
    let hd_font = find_case_insensitive_file(&mods_dir, SOH_HD_FONT_O2R);
    let hd_menu = find_case_insensitive_file(&mods_dir, SOH_HD_MENU_O2R);
    let soh_hd_font_installed = hd_font.is_some();
    let soh_hd_menu_installed = hd_menu.is_some();

    let preset_applied = check_soh_preset_applied(&data_dir.join("shipofharkinian.json"));
    let chinese_ready = runtime_installed && runtime_variant == "cn";

    let assets = vec![
        NativePortAssetItem {
            id: "oot-o2r".into(),
            label: "已提取游戏数据包（oot.o2r）".into(),
            filename: "oot.o2r".into(),
            required: false,
            present: soh_o2r_ready,
            size_bytes: oot_o2r
                .as_ref()
                .or(oot_mq_o2r.as_ref())
                .map(|(_, s)| *s)
                .unwrap_or(0),
            detail: if soh_o2r_ready {
                "已完成提取，可秒速直入游戏".into()
            } else if soh_rom_ready {
                "首次启动外壳时将自动从原版 ROM 提取生成（约 5 秒）".into()
            } else {
                "导入原版 ROM 后首次启动自动生成".into()
            },
        },
        NativePortAssetItem {
            id: "oot-rom".into(),
            label: "原版《时之笛》ROM（玩家自备）".into(),
            filename: "*.z64 / *.v64 / *.n64".into(),
            required: !soh_o2r_ready,
            present: soh_rom_ready,
            size_bytes: found_rom.as_ref().map(|(_, s)| *s).unwrap_or(0),
            detail: if soh_rom_ready {
                "已放入数据目录（支持 .z64 / .v64 / .n64）".into()
            } else if soh_o2r_ready {
                "已存在提取包 oot.o2r，无需重复保留 ROM".into()
            } else {
                "请导入未修改的原版美版/欧版/日版 ROM（导入时自动 SHA-1 校验）".into()
            },
        },
        NativePortAssetItem {
            id: "soh-hd-font".into(),
            label: "高清中文字体包（可选 Mod）".into(),
            filename: SOH_HD_FONT_O2R.into(),
            required: false,
            present: soh_hd_font_installed,
            size_bytes: hd_font.as_ref().map(|(_, s)| *s).unwrap_or(0),
            detail: if soh_hd_font_installed {
                "已放入 mods/，配合中文分支清晰锐利".into()
            } else {
                "安装中文分支时可自动同步".into()
            },
        },
        NativePortAssetItem {
            id: "soh-hd-menu".into(),
            label: "高清中文 UI 贴图包（可选 Mod）".into(),
            filename: SOH_HD_MENU_O2R.into(),
            required: false,
            present: soh_hd_menu_installed,
            size_bytes: hd_menu.as_ref().map(|(_, s)| *s).unwrap_or(0),
            detail: if soh_hd_menu_installed {
                "已放入 mods/，菜单/标题/地图全高清中文".into()
            } else {
                "安装中文分支时可自动同步".into()
            },
        },
    ];

    let sc = find_port_shortcut(shortcuts, &wrapper_path, pid).ok().flatten();
    let steam_shortcut_appid = sc.as_ref().map(|s| s.appid_u32);
    let steam_uri = sc
        .as_ref()
        .map(|s| format!("steam://rungameid/{}", s.rungameid));
    let steam_artwork_synced = match (steam_shortcut_appid, grid_dir) {
        (Some(aid), Some(gd)) => has_steam_grid_portrait(gd, aid),
        _ => false,
    };

    let ready_to_play = runtime_installed && (soh_o2r_ready || soh_rom_ready);
    let (readiness_tier, status_label) = if runtime_health == "missing_exec_perm"
        || runtime_health == "missing_wrapper"
        || runtime_health == "corrupted"
    {
        ("needs_repair".into(), "外壳待修复".into())
    } else if !runtime_installed {
        ("needs_runtime".into(), "待安装开源外壳".into())
    } else if soh_o2r_ready {
        (
            "ready".into(),
            if steam_shortcut_appid.is_some() {
                "已就绪 · 已入库 Steam".into()
            } else {
                "已提取就绪 · 可直玩".into()
            },
        )
    } else if soh_rom_ready {
        ("ready".into(), "ROM 已就绪 · 首启自动提取".into())
    } else {
        ("needs_assets".into(), "外壳已装 · 待导入原版 ROM".into())
    };

    let save_file_count = count_regular_files(&saves_dir);
    let (backup_count, latest_backup_at) = list_backup_summary(&backups_dir);

    NativePortStatus {
        port_id: pid.into(),
        title: "《塞尔达传说：时之笛》".into(),
        subtitle: "Ship of Harkinian · 原生 60/90 帧 · 16:10 宽屏 · 神游简中".into(),
        engine_name: if runtime_variant == "upstream" {
            "Ship of Harkinian (官方上游)".into()
        } else {
            "Ship of Harkinian (简体中文分支)".into()
        },
        upstream_repo: if runtime_variant == "upstream" {
            "HarbourMasters/Shipwright".into()
        } else {
            "wonderfulnx/Shipwright-CN".into()
        },
        license: "MIT / 开源反编译引擎".into(),
        runtime_health,
        runtime_installed,
        runtime_variant,
        runtime_version: meta.as_ref().map(|m| m.version.clone()),
        runtime_source: meta.as_ref().map(|m| m.source.clone()),
        runtime_size_bytes,
        runtime_dir: runtime_dir.to_string_lossy().into_owned(),
        data_dir: data_dir.to_string_lossy().into_owned(),
        saves_dir: saves_dir.to_string_lossy().into_owned(),
        backups_dir: backups_dir.to_string_lossy().into_owned(),
        ready_to_play,
        status_label,
        readiness_tier,
        chinese_ready,
        preset_applied,
        soh_o2r_ready,
        soh_rom_ready,
        soh_rom_version,
        soh_hd_font_installed,
        soh_hd_menu_installed,
        diablo_full_ready: false,
        diablo_demo_ready: false,
        diablo_hellfire_ready: false,
        diablo_fonts_ready: false,
        assets,
        save_file_count,
        backup_count,
        latest_backup_at,
        steam_shortcut_present: steam_shortcut_appid.is_some(),
        steam_shortcut_appid,
        steam_uri,
        steam_artwork_synced,
    }
}

fn inspect_devilutionx_port(
    roots: &NativePortsRoots,
    shortcuts: &[SteamShortcutEntry],
    grid_dir: Option<&Path>,
) -> NativePortStatus {
    let pid = PORT_ID_DEVILUTIONX;
    let runtime_dir = roots.runtime_dir(pid).unwrap_or_default();
    let data_dir = roots.game_data_dir(pid).unwrap_or_default();
    let saves_dir = roots.saves_dir(pid).unwrap_or_default();
    let backups_dir = roots.backups_dir(pid).unwrap_or_default();
    let wrapper_path = roots.wrapper_path(pid).unwrap_or_default();

    let (runtime_health, runtime_size_bytes) = inspect_runtime_health(roots, pid);
    let runtime_installed = runtime_health == "ready";
    let meta = roots
        .runtime_meta_path(pid)
        .ok()
        .and_then(|p| read_runtime_meta(&p));

    let diabdat = find_case_insensitive_file(&data_dir, "DIABDAT.MPQ");
    let spawn = find_case_insensitive_file(&data_dir, "spawn.mpq");
    let fonts = find_case_insensitive_file(&data_dir, "fonts.mpq");
    let hellfire = find_case_insensitive_file(&data_dir, "hellfire.mpq");
    let hfmonk = find_case_insensitive_file(&data_dir, "hfmonk.mpq");
    let hfmusic = find_case_insensitive_file(&data_dir, "hfmusic.mpq");
    let hfvoice = find_case_insensitive_file(&data_dir, "hfvoice.mpq");

    let diablo_full_ready = diabdat.is_some();
    let diablo_demo_ready = spawn.is_some();
    let diablo_fonts_ready = fonts.is_some();
    let diablo_hellfire_ready =
        hellfire.is_some() && hfmonk.is_some() && hfmusic.is_some() && hfvoice.is_some();

    let preset_applied = check_devilutionx_preset_applied(&data_dir.join("diablo.ini"));
    let chinese_ready = diablo_fonts_ready;

    let assets = vec![
        NativePortAssetItem {
            id: "diabdat-mpq".into(),
            label: "完整版主素材（DIABDAT.MPQ）".into(),
            filename: "DIABDAT.MPQ".into(),
            required: !diablo_demo_ready,
            present: diablo_full_ready,
            size_bytes: diabdat.as_ref().map(|(_, s)| *s).unwrap_or(0),
            detail: if diablo_full_ready {
                "完整版主素材已就绪".into()
            } else {
                "从你购买的 GOG / 光盘版《暗黑 1》导入（或先点下方一键下载免费试玩版）".into()
            },
        },
        NativePortAssetItem {
            id: "fonts-mpq".into(),
            label: "官方中文字库（fonts.mpq）".into(),
            filename: "fonts.mpq".into(),
            required: false,
            present: diablo_fonts_ready,
            size_bytes: fonts.as_ref().map(|(_, s)| *s).unwrap_or(0),
            detail: if diablo_fonts_ready {
                "简体中文 / 繁中字库已就绪".into()
            } else {
                "缺少此文件切换中文会不显示字，点步骤 ① 自动补齐".into()
            },
        },
        NativePortAssetItem {
            id: "spawn-mpq".into(),
            label: "暴雪官方免费试玩版（spawn.mpq）".into(),
            filename: "spawn.mpq".into(),
            required: false,
            present: diablo_demo_ready,
            size_bytes: spawn.as_ref().map(|(_, s)| *s).unwrap_or(0),
            detail: if diablo_demo_ready {
                "免费试玩版已就绪，可直接体验手柄操作与宽屏画面".into()
            } else {
                "没有完整版也可一键下载免费试玩第一章".into()
            },
        },
        NativePortAssetItem {
            id: "hellfire-mpq".into(),
            label: "《地狱火》资料片（可选 4 文件）".into(),
            filename: "hellfire.mpq + hfmonk/hfmusic/hfvoice.mpq".into(),
            required: false,
            present: diablo_hellfire_ready,
            size_bytes: [&hellfire, &hfmonk, &hfmusic, &hfvoice]
                .iter()
                .filter_map(|x| x.as_ref().map(|(_, s)| *s))
                .sum(),
            detail: if diablo_hellfire_ready {
                "地狱火 4 个资料片文件齐全".into()
            } else {
                "可选：有 GOG 版资料片时可一并导入".into()
            },
        },
    ];

    let sc = find_port_shortcut(shortcuts, &wrapper_path, pid).ok().flatten();
    let steam_shortcut_appid = sc.as_ref().map(|s| s.appid_u32);
    let steam_uri = sc
        .as_ref()
        .map(|s| format!("steam://rungameid/{}", s.rungameid));
    let steam_artwork_synced = match (steam_shortcut_appid, grid_dir) {
        (Some(aid), Some(gd)) => has_steam_grid_portrait(gd, aid),
        _ => false,
    };

    let ready_to_play = runtime_installed && (diablo_full_ready || diablo_demo_ready);
    let (readiness_tier, status_label) = if runtime_health == "missing_exec_perm"
        || runtime_health == "missing_wrapper"
        || runtime_health == "corrupted"
    {
        ("needs_repair".into(), "外壳待修复".into())
    } else if !runtime_installed {
        ("needs_runtime".into(), "待安装开源外壳".into())
    } else if diablo_full_ready {
        (
            "ready".into(),
            if steam_shortcut_appid.is_some() {
                "完整版就绪 · 已入库 Steam".into()
            } else {
                "完整版就绪 · 可直玩".into()
            },
        )
    } else if diablo_demo_ready {
        ("demo_ready".into(), "免费试玩版就绪 · 可直玩".into())
    } else {
        ("needs_assets".into(), "外壳已装 · 待导入素材或下试玩".into())
    };

    let save_file_count = count_regular_files(&saves_dir);
    let (backup_count, latest_backup_at) = list_backup_summary(&backups_dir);

    NativePortStatus {
        port_id: pid.into(),
        title: "《暗黑破坏神 1》".into(),
        subtitle: "DevilutionX · 原生手柄操控 · 宽屏 · 简体中文 · 支持免费试玩".into(),
        engine_name: "DevilutionX (开源重制引擎)".into(),
        upstream_repo: "diasurgical/DevilutionX".into(),
        license: "Unlicense / 开源引擎".into(),
        runtime_health,
        runtime_installed,
        runtime_variant: "official".into(),
        runtime_version: meta.as_ref().map(|m| m.version.clone()),
        runtime_source: meta.as_ref().map(|m| m.source.clone()),
        runtime_size_bytes,
        runtime_dir: runtime_dir.to_string_lossy().into_owned(),
        data_dir: data_dir.to_string_lossy().into_owned(),
        saves_dir: saves_dir.to_string_lossy().into_owned(),
        backups_dir: backups_dir.to_string_lossy().into_owned(),
        ready_to_play,
        status_label,
        readiness_tier,
        chinese_ready,
        preset_applied,
        soh_o2r_ready: false,
        soh_rom_ready: false,
        soh_rom_version: None,
        soh_hd_font_installed: false,
        soh_hd_menu_installed: false,
        diablo_full_ready,
        diablo_demo_ready,
        diablo_hellfire_ready,
        diablo_fonts_ready,
        assets,
        save_file_count,
        backup_count,
        latest_backup_at,
        steam_shortcut_present: steam_shortcut_appid.is_some(),
        steam_shortcut_appid,
        steam_uri,
        steam_artwork_synced,
    }
}

pub fn inspect_native_ports_hub(account_id: Option<&str>) -> NativePortsHubOverview {
    let roots = NativePortsRoots::resolve_system();
    inspect_native_ports_hub_with_roots(&roots, account_id)
}

// ==================== Asset Import (ROM & MPQ) ====================

pub fn canonical_devilutionx_mpq_name(file_name: &str) -> Option<&'static str> {
    let lower = file_name.trim().to_ascii_lowercase();
    for &(needle, canonical) in DEVILUTIONX_ALLOWED_MPQS {
        if lower == needle {
            return Some(canonical);
        }
    }
    None
}

pub fn validate_mpq_file_header(path: &Path) -> CoreResult<u64> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| CoreError::NotFound(format!("未找到 MPQ 文件：{}", path.display())))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截：拒绝导入符号链接或非普通文件".into(),
        ));
    }
    let size = meta.len();
    if !(MIN_MPQ_IMPORT_BYTES..=MAX_MPQ_IMPORT_BYTES).contains(&size) {
        return Err(CoreError::InvalidInput(format!(
            "MPQ 文件体积异常（{} 字节，有效范围 64 KB ~ 900 MB）",
            size
        )));
    }
    let mut f = std::fs::File::open(path)?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic)?;
    if &magic != MPQ_MAGIC {
        return Err(CoreError::InvalidInput(
            "文件头不是有效的暴雪 MPQ 数据包（缺少 MPQ\\x1a 魔数）".into(),
        ));
    }
    Ok(size)
}

fn copy_file_atomic_binary(src: &Path, dest: &Path) -> CoreResult<u64> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ensure_not_symlink(dest)?;
    let tmp = dest.with_file_name(format!(
        ".{}.{}.part",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("asset"),
        uuid::Uuid::new_v4()
    ));
    let copied = (|| -> CoreResult<u64> {
        let mut r = std::fs::File::open(src)?;
        let mut w = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n])?;
            total += n as u64;
        }
        w.sync_all()?;
        Ok(total)
    })();
    match copied {
        Ok(n) => {
            std::fs::rename(&tmp, dest).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                CoreError::Io(e)
            })?;
            Ok(n)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn copy_normalized_z64_atomic(src: &Path, dest: &Path, order: N64RomByteOrder) -> CoreResult<u64> {
    if order == N64RomByteOrder::Z64 {
        return copy_file_atomic_binary(src, dest);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ensure_not_symlink(dest)?;
    let tmp = dest.with_file_name(format!(".soh-rom-{}.part", uuid::Uuid::new_v4()));
    let res = (|| -> CoreResult<u64> {
        let mut r = std::fs::File::open(src)?;
        let mut w = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut carry = Vec::<u8>::with_capacity(4);
        let mut total = 0u64;
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            let mut slice_start = 0usize;
            if !carry.is_empty() {
                let take = (4 - carry.len()).min(n);
                carry.extend_from_slice(&buf[..take]);
                slice_start = take;
                if carry.len() == 4 {
                    normalize_n64_rom_chunk(&mut carry, order);
                    w.write_all(&carry)?;
                    total += 4;
                    carry.clear();
                }
            }
            let rem = n - slice_start;
            let aligned = (rem / 4) * 4;
            if aligned > 0 {
                normalize_n64_rom_chunk(&mut buf[slice_start..slice_start + aligned], order);
                w.write_all(&buf[slice_start..slice_start + aligned])?;
                total += aligned as u64;
            }
            if rem > aligned {
                carry.extend_from_slice(&buf[slice_start + aligned..n]);
            }
        }
        if !carry.is_empty() {
            w.write_all(&carry)?;
            total += carry.len() as u64;
        }
        w.sync_all()?;
        Ok(total)
    })();
    match res {
        Ok(n) => {
            std::fs::rename(&tmp, dest).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                CoreError::Io(e)
            })?;
            Ok(n)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

// Validate and stage the entire selection before touching any live asset. ROMs
// share one slot, and MPQ/O2R filenames identify slots case-insensitively.
struct AssetImport {
    source: PathBuf,
    target: PathBuf,
    staged: Option<PathBuf>,
    backup_source: bool,
}

fn is_rom_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            ["z64", "v64", "n64"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

fn stage_asset(
    staging: &Path,
    imports: &mut Vec<AssetImport>,
    src: &Path,
    target: PathBuf,
    order: Option<N64RomByteOrder>,
) -> CoreResult<()> {
    let dir = target.parent().expect("asset directory");
    ensure_not_symlink(dir)?;
    std::fs::create_dir_all(dir)?;
    let name = target.file_name().unwrap();
    if imports.iter().any(|i| {
        i.target.parent() == Some(dir)
            && (i.target.file_name().unwrap().eq_ignore_ascii_case(name)
                || (order.is_some() && is_rom_path(&i.target)))
    }) {
        return Err(CoreError::InvalidInput(format!(
            "同时选择了多个同名素材或原版 ROM，请每次只选择一个版本：{}",
            target.display()
        )));
    }

    let source = std::fs::canonicalize(src)?;
    let mut backup_source = false;
    let mut reuse = false;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_name().eq_ignore_ascii_case(name) && !(order.is_some() && is_rom_path(&path))
        {
            continue;
        }
        if !entry.file_type()?.is_file() || std::fs::canonicalize(&path)? != source {
            return Err(CoreError::InvalidInput(format!(
                "已有另一份素材或 ROM，未覆盖任何文件。请先将冲突文件移出素材目录：{}",
                path.display()
            )));
        }
        // Already in place. Keep user-chosen .z64 names and avoid copying
        // potentially huge same-directory MPQs onto themselves.
        reuse = match order {
            Some(N64RomByteOrder::Z64) => path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("z64")),
            Some(_) => false,
            None => entry.file_name() == name,
        };
        backup_source = !reuse;
    }

    let target = if reuse {
        dir.join(source.file_name().unwrap())
    } else {
        target
    };
    let staged = if reuse {
        None
    } else {
        let path = staging.join(imports.len().to_string());
        let expected = std::fs::metadata(&source)?.len();
        let copied = match order {
            Some(order) => copy_normalized_z64_atomic(&source, &path, order)?,
            None => copy_file_atomic_binary(&source, &path)?,
        };
        if copied != expected {
            return Err(CoreError::InvalidInput(
                "素材在导入时发生变化，请重试".into(),
            ));
        }
        Some(path)
    };
    imports.push(AssetImport {
        source,
        target,
        staged,
        backup_source,
    });
    Ok(())
}

fn publish_assets(data_dir: &Path, imports: &[AssetImport]) -> CoreResult<Option<PathBuf>> {
    let backups = data_dir.join("backups");
    let batch = backups.join(format!("import-{}", uuid::Uuid::new_v4()));
    let mut saved = Vec::new();
    let mut published = Vec::new();
    let result = (|| -> CoreResult<()> {
        for item in imports {
            let Some(staged) = &item.staged else { continue };
            if item.backup_source {
                if saved.is_empty() {
                    ensure_not_symlink(&backups)?;
                    std::fs::create_dir_all(&backups)?;
                    std::fs::create_dir(&batch)?;
                }
                let backup = batch.join(item.source.file_name().unwrap());
                // If this filesystem does not support hard links, fail while
                // the source is still in place. Never overwrite a backup.
                std::fs::hard_link(&item.source, &backup)?;
                saved.push((&item.source, backup));
                std::fs::remove_file(&item.source)?;
            }
            // Staging is on the same filesystem. Linking publishes complete
            // bytes atomically and, unlike rename, never replaces a late arrival.
            std::fs::hard_link(staged, &item.target)?;
            published.push((&item.target, staged));
        }
        Ok(())
    })();
    if let Err(err) = result {
        for (target, _staged) in published.into_iter().rev() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let (Ok(a), Ok(b)) = (
                    std::fs::symlink_metadata(target),
                    std::fs::metadata(_staged),
                ) else {
                    continue;
                };
                if a.dev() != b.dev() || a.ino() != b.ino() {
                    continue;
                }
            }
            let _ = std::fs::remove_file(target);
        }
        for (original, backup) in &saved {
            // Never replace a file that appeared while restoring the batch.
            let _ = std::fs::hard_link(backup, original);
        }
        if !saved.is_empty() {
            return Err(CoreError::CommandFailed(format!(
                "导入失败：{}。原文件备份保存在 {}",
                err,
                batch.display()
            )));
        }
        return Err(err);
    }
    Ok((!saved.is_empty()).then_some(batch))
}

static IMPORT_LOCK: Mutex<()> = Mutex::new(());

// A re-download can target a user-provided font, demo or mod. Apply the same
// backup and rollback rules as a local import. Never replace a different case
// variant silently on case-sensitive Linux filesystems.
#[cfg(any(target_os = "linux", test))]
fn install_companion_asset(
    data_dir: &Path,
    staged: &Path,
    target: &Path,
) -> CoreResult<Option<PathBuf>> {
    let _guard = IMPORT_LOCK.lock();
    let result = (|| {
        ensure_not_symlink(data_dir)?;
        let dir = target
            .parent()
            .ok_or_else(|| CoreError::InvalidInput("素材目录无效".into()))?;
        ensure_not_symlink(dir)?;
        let name = target
            .file_name()
            .ok_or_else(|| CoreError::InvalidInput("素材文件名无效".into()))?;
        let mut exists = false;
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_name().eq_ignore_ascii_case(name) {
                if entry.file_name() != name || !entry.file_type()?.is_file() {
                    return Err(CoreError::InvalidInput(format!(
                        "已有同名素材或链接，未覆盖：{}",
                        entry.path().display()
                    )));
                }
                exists = true;
            }
        }
        if exists && compute_file_sha256_hex(target)? == compute_file_sha256_hex(staged)? {
            return Ok(None);
        }
        publish_assets(
            data_dir,
            &[AssetImport {
                source: target.to_owned(),
                target: target.to_owned(),
                staged: Some(staged.to_owned()),
                backup_source: exists,
            }],
        )
    })();
    let _ = std::fs::remove_file(staged);
    result
}

pub fn import_native_port_assets_with_roots(
    roots: &NativePortsRoots,
    port_id: &str,
    paths: &[String],
) -> CoreResult<NativePortImportResult> {
    let _guard = IMPORT_LOCK.lock();
    let pid = validate_port_id(port_id)?;
    if paths.is_empty() {
        return Err(CoreError::InvalidInput("请至少选择一个素材文件".into()));
    }
    if pid == PORT_ID_SOH_OOT && paths.iter().filter(|p| is_rom_path(Path::new(p))).count() > 1 {
        return Err(CoreError::InvalidInput(
            "一次只能导入一个原版 ROM，请单独选择一个版本".into(),
        ));
    }
    let data_dir = roots.game_data_dir(pid)?;
    let staging = StagingDirGuard::create_with_prefix(&data_dir, ".lindeck-import-")?;
    let mut imports = Vec::new();
    let mut skipped_files = Vec::new();
    let mut rom_check = None;
    for raw in paths {
        let src = Path::new(raw);
        let name = src.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let lower = name.to_ascii_lowercase();
        if pid == PORT_ID_DEVILUTIONX {
            let Some(canonical) = canonical_devilutionx_mpq_name(name) else {
                skipped_files.push(format!("{}（非暗黑 1 识别的 MPQ 文件名）", name));
                continue;
            };
            validate_mpq_file_header(src)?;
            stage_asset(
                &staging.path,
                &mut imports,
                src,
                data_dir.join(canonical),
                None,
            )?;
        } else if lower.ends_with(".o2r") || lower.ends_with(".otr") {
            if !std::fs::symlink_metadata(src)?.is_file() {
                return Err(CoreError::InvalidInput(format!(
                    "{} 不是普通素材文件",
                    name
                )));
            }
            let target = if matches!(lower.as_str(), "oot.o2r" | "oot-mq.o2r") {
                let mut magic = [0u8; 4];
                std::fs::File::open(src)?.read_exact(&mut magic)?;
                if &magic != b"PK\x03\x04" {
                    return Err(CoreError::InvalidInput(format!(
                        "{} 不是有效的 O2R 数据包",
                        name
                    )));
                }
                data_dir.join(lower)
            } else {
                data_dir.join("mods").join(name)
            };
            stage_asset(&staging.path, &mut imports, src, target, None)?;
        } else {
            let check = validate_soh_rom_file(src)?;
            if !check.valid {
                return Err(CoreError::InvalidInput(check.message));
            }
            let order = match check.byte_order.as_str() {
                "v64" => N64RomByteOrder::V64,
                "n64" => N64RomByteOrder::N64,
                _ => N64RomByteOrder::Z64,
            };
            let safe_stem = check
                .matched_version
                .as_deref()
                .unwrap_or("OoT")
                .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_");
            let target = data_dir.join(format!("OoT_{}.z64", safe_stem.trim_matches('_')));
            stage_asset(&staging.path, &mut imports, src, target, Some(order))?;
            rom_check = Some(check);
        }
    }
    if imports.is_empty() {
        return Err(CoreError::InvalidInput(format!(
            "未导入有效素材，请选择游戏对应的原版文件。{}",
            skipped_files.join("；")
        )));
    }
    let backup = publish_assets(&data_dir, &imports)?;
    let imported_files: Vec<_> = imports
        .iter()
        .map(|item| {
            item.target
                .strip_prefix(&data_dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();

    let mut message = format!(
        "已校验 {} 个素材文件：{}",
        imported_files.len(),
        imported_files.join("、")
    );
    if let Some(ref rc) = rom_check {
        message.push_str(&format!(
            "（SHA-1 校验通过，{}）",
            rc.matched_version.as_deref().unwrap_or("官方原版")
        ));
    }
    if let Some(dir) = backup {
        message.push_str(&format!("。转换前的原文件已保存在 {}", dir.display()));
    }
    if pid == PORT_ID_DEVILUTIONX
        && !data_dir.join("diablo.ini").exists()
        && imported_files
            .iter()
            .any(|f| f.eq_ignore_ascii_case("fonts.mpq"))
    {
        if let Err(err) = apply_native_port_preset_with_roots(roots, pid) {
            message.push_str(&format!("。未能应用中文预设：{}", err));
        }
    }
    Ok(NativePortImportResult {
        port_id: pid.into(),
        imported_files,
        skipped_files,
        rom_check,
        message,
    })
}

pub fn import_native_port_assets(
    db: &Database,
    port_id: &str,
    paths: &[String],
) -> CoreResult<NativePortImportResult> {
    let roots = NativePortsRoots::resolve_system();
    let res = import_native_port_assets_with_roots(&roots, port_id, paths)?;
    let _ = db.record_audit("native_ports", "import_assets", port_id, &res.message, 0, "ok");
    Ok(res)
}

// ==================== Steam Gaming Mode Shortcut + Offline PNG Grid Artwork ====================

fn bundled_grid_art_for_port(port_id: &str) -> (&'static [u8], &'static [u8]) {
    match port_id {
        PORT_ID_SOH_OOT => (SOH_GRID_PORTRAIT_PNG, SOH_GRID_LANDSCAPE_PNG),
        _ => (DEVILUTIONX_GRID_PORTRAIT_PNG, DEVILUTIONX_GRID_LANDSCAPE_PNG),
    }
}

enum ShortcutAction {
    Sync,
    Remove,
}

// Recheck ownership against exactly the document being changed, after Steam
// has flushed its own changes. Do not silently switch accounts if one vanished.
fn edit_port_shortcuts<T>(
    roots: &NativePortsRoots,
    pid: &str,
    account_id: Option<&str>,
    restart_steam: bool,
    action: ShortcutAction,
    edit: impl FnOnce(&mut PortShortcuts, Option<SteamShortcutEntry>) -> CoreResult<T>,
) -> CoreResult<(T, bool)> {
    static STEAM_LOCK: Mutex<()> = Mutex::new(());
    let _guard = STEAM_LOCK.lock();
    let steam_root = roots
        .steam_root
        .as_deref()
        .ok_or_else(|| CoreError::NotFound("未检测到本机 Steam 安装目录".into()))?;
    let accounts = discover_steam_accounts(steam_root);
    if account_id.is_none() && accounts.len() > 1 {
        return Err(CoreError::InvalidInput(
            "发现多个 Steam 账号，请先选择目标账号".into(),
        ));
    }
    let account = select_account(&accounts, account_id)
        .ok_or_else(|| CoreError::NotFound("未找到指定的 Steam 账号，请刷新后重新选择".into()))?;
    let wrapper = roots.wrapper_path(pid)?;
    let mut file = PortShortcuts::load(account)?;
    let mut existing = find_port_shortcut(&file.entries, &wrapper, pid)?;
    let will_change = existing.is_some() || matches!(action, ShortcutAction::Sync);
    let stopped =
        will_change && restart_steam && shutdown_steam_gracefully(&roots.home_dir, 10_000)?;
    let result = (|| {
        if stopped {
            let latest = discover_steam_accounts(steam_root);
            let current = select_account(&latest, Some(&account.account_id))
                .ok_or_else(|| CoreError::NotFound("Steam 账号已变化，未修改快捷方式".into()))?;
            file = PortShortcuts::load(current)?;
            existing = find_port_shortcut(&file.entries, &wrapper, pid)?;
        }
        edit(&mut file, existing)
    })();
    let restarted = stopped && relaunch_steam_silent().is_ok();
    result.map(|value| (value, restarted))
}

fn grid_artwork(pid: &str) -> [(SteamGridSlot, &'static [u8]); 4] {
    let (portrait, landscape) = bundled_grid_art_for_port(pid);
    [
        (SteamGridSlot::Portrait, portrait),
        (SteamGridSlot::Landscape, landscape),
        (SteamGridSlot::Hero, landscape),
        (SteamGridSlot::Icon, portrait),
    ]
}

fn bundled_artwork_matches(path: &Path, bytes: &[u8]) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
        && std::fs::read(path).is_ok_and(|contents| contents == bytes)
}

// CompatToolMapping is global, unlike shortcuts and Grid images. Never strip
// a Proton setting from another account's entry just because the AppIDs match.
fn clear_private_mapping(roots: &NativePortsRoots, path: &Path, id: u32) {
    let Some(steam) = roots.steam_root.as_deref() else {
        return;
    };
    let config = steam.join("config/config.vdf");
    if !config.is_file() || ensure_not_symlink(&config).is_err() {
        return;
    }
    for account in discover_steam_accounts(steam) {
        if Path::new(&account.shortcuts_vdf_path) == path {
            continue;
        }
        if !PortShortcuts::load(&account)
            .is_ok_and(|other| !other.entries.iter().any(|entry| entry.appid_u32 == id))
        {
            return;
        }
    }
    let _ = remove_compat_tool_mapping_file(&config, id);
}

pub fn sync_native_port_steam_shortcut_with_roots(
    roots: &NativePortsRoots,
    port_id: &str,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<NativePortShortcutSyncResult> {
    let pid = validate_port_id(port_id)?;
    let (app_name, tag) = match pid {
        PORT_ID_SOH_OOT => (SOH_SHORTCUT_NAME, "SoH"),
        PORT_ID_DEVILUTIONX => (DEVILUTIONX_SHORTCUT_NAME, "DevilutionX"),
        _ => unreachable!(),
    };
    let wrapper = roots.wrapper_path(pid)?;
    let data_dir = roots.game_data_dir(pid)?;
    let (health, _) = inspect_runtime_health(roots, pid);
    if !matches!(
        health.as_str(),
        "ready" | "missing_wrapper" | "missing_exec_perm"
    ) {
        return Err(CoreError::InvalidInput(
            "请先在步骤 ① 安装开源 Linux 外壳后再写入 Steam 游戏模式".into(),
        ));
    }
    let ((id, artwork_files_written), steam_restarted) = edit_port_shortcuts(
        roots,
        pid,
        account_id,
        restart_steam,
        ShortcutAction::Sync,
        |file, existing| {
            if health != "ready" {
                set_mode_0755(&roots.appimage_path(pid)?)?;
                write_wrapper_script(roots, pid)?;
            }
            std::fs::create_dir_all(&data_dir)?;
            let exe = wrapper.to_string_lossy().into_owned();
            let id = existing
                .as_ref()
                .map(|e| e.appid_u32)
                .unwrap_or_else(|| compute_shortcut_appid(&exe, app_name));
            let grid = steam_grid_dir_for_shortcuts(&file.path).expect("Steam config directory");
            ensure_not_symlink(&grid)?;
            let icon = ["png", "jpg"].map(|ext| grid.join(SteamGridSlot::Icon.filename(id, ext)));
            let icon_path = icon.iter().find(|p| p.is_file()).unwrap_or(&icon[0]);
            // An existing managed entry already targets this exact wrapper.
            // Refreshing its artwork must not reset edits made in Steam.
            if existing.is_none() {
                upsert_shortcut_in_doc(
                    &mut file.doc,
                    &UpsertShortcutParams {
                        existing_appid_u32: Some(id),
                        app_name: app_name.into(),
                        exe,
                        start_dir: data_dir.to_string_lossy().into_owned(),
                        icon: Some(icon_path.to_string_lossy().into_owned()),
                        launch_options: None,
                        allow_desktop_config: true,
                        allow_overlay: true,
                        tags: vec![
                            "LinDeck".into(),
                            "NativeLinux".into(),
                            "NativePort".into(),
                            tag.into(),
                        ],
                    },
                )?;
                file.save()?;
            }
            clear_private_mapping(roots, &file.path, id);

            // Fill empty slots only. Never replace custom art on refresh.
            let mut written = 0;
            for (slot, bytes) in grid_artwork(pid) {
                if ["png", "jpg"]
                    .iter()
                    .any(|ext| std::fs::symlink_metadata(grid.join(slot.filename(id, ext))).is_ok())
                {
                    continue;
                }
                if write_steam_grid_artwork_file(&grid, id, slot, bytes).is_ok() {
                    written += 1;
                }
            }
            Ok((id, written))
        },
    )?;
    let rungameid = compute_shortcut_rungameid(id);
    Ok(NativePortShortcutSyncResult {
        port_id: pid.into(),
        appid_u32: id,
        rungameid,
        steam_uri: format!("steam://rungameid/{}", rungameid),
        artwork_files_written,
        steam_restarted,
        message: format!(
            "已将「{}」写入 Steam 游戏模式，新增 {} 张封面{}",
            app_name,
            artwork_files_written,
            if steam_restarted {
                "，已重启 Steam"
            } else {
                ""
            }
        ),
    })
}

pub fn sync_native_port_steam_shortcut(
    db: &Database,
    port_id: &str,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<NativePortShortcutSyncResult> {
    let roots = NativePortsRoots::resolve_system();
    let res = sync_native_port_steam_shortcut_with_roots(&roots, port_id, account_id, restart_steam)?;
    let _ = db.record_audit("native_ports", "sync_steam", port_id, &res.message, 0, "ok");
    Ok(res)
}

pub fn remove_native_port_steam_shortcut_with_roots(
    roots: &NativePortsRoots,
    port_id: &str,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<NativePortActionResult> {
    let pid = validate_port_id(port_id)?;
    let (message, _) = edit_port_shortcuts(
        roots,
        pid,
        account_id,
        restart_steam,
        ShortcutAction::Remove,
        |file, existing| {
            let Some(sc) = existing else {
                return Ok("未找到 LinDeck 管理的快捷方式，无需移除".to_string());
            };
            let id = sc.appid_u32;
            if !remove_shortcut_in_doc(&mut file.doc, id) {
                return Err(CoreError::NotFound("快捷方式已变化，请刷新后重试".into()));
            }
            file.save()?;
            clear_private_mapping(roots, &file.path, id);
            if let Some(grid) = steam_grid_dir_for_shortcuts(&file.path) {
                if ensure_not_symlink(&grid).is_ok() {
                    for (slot, bytes) in grid_artwork(pid) {
                        let path = grid.join(slot.filename(id, "png"));
                        if bundled_artwork_matches(&path, bytes) {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
            }
            Ok(format!(
                "已移除「{}」入口和内置封面，保留自定义图片、素材与存档",
                sc.app_name
            ))
        },
    )?;
    Ok(NativePortActionResult { ok: true, message })
}

pub fn remove_native_port_steam_shortcut(
    db: &Database,
    port_id: &str,
    account_id: Option<&str>,
    restart_steam: bool,
) -> CoreResult<NativePortActionResult> {
    let roots = NativePortsRoots::resolve_system();
    let res =
        remove_native_port_steam_shortcut_with_roots(&roots, port_id, account_id, restart_steam)?;
    let _ = db.record_audit("native_ports", "remove_steam", port_id, &res.message, 0, "ok");
    Ok(res)
}

// ==================== Save Backup ====================

pub fn backup_native_port_saves_with_roots(
    roots: &NativePortsRoots,
    port_id: &str,
) -> CoreResult<NativePortBackupResult> {
    let pid = validate_port_id(port_id)?;
    let saves_dir = roots.saves_dir(pid)?;
    if !saves_dir.is_dir() {
        return Err(CoreError::NotFound(
            "尚未发现任何存档文件（请先运行一次游戏并保存进度）".into(),
        ));
    }
    let prefix = match pid {
        PORT_ID_SOH_OOT => "Save",
        PORT_ID_DEVILUTIONX => "saves",
        _ => "saves",
    };
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    collect_regular_files_non_symlink(
        &saves_dir,
        prefix,
        6,
        MAX_SAVE_BACKUP_ENTRIES,
        &mut entries,
    )?;
    if entries.is_empty() {
        return Err(CoreError::NotFound(
            "存档目录目前为空，暂无需备份".into(),
        ));
    }

    let backups_dir = roots.backups_dir(pid)?;
    std::fs::create_dir_all(&backups_dir)?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let backup_path = backups_dir.join(format!("{}-saves-{}.zip", pid, stamp));

    let file_count = entries.len();
    let (size_bytes, _uncompressed_bytes) = write_stored_zip_archive_with_policy(
        &backup_path,
        &entries,
        &[],
        &SAVE_BACKUP_POLICY,
    )?;

    Ok(NativePortBackupResult {
        port_id: pid.into(),
        backup_path: backup_path.to_string_lossy().into_owned(),
        file_count,
        size_bytes,
        message: format!(
            "已备份 {} 个存档文件至 {}",
            file_count,
            backup_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("backup.zip")
        ),
    })
}

pub fn backup_native_port_saves(db: &Database, port_id: &str) -> CoreResult<NativePortBackupResult> {
    let roots = NativePortsRoots::resolve_system();
    let res = backup_native_port_saves_with_roots(&roots, port_id)?;
    let _ = db.record_audit("native_ports", "backup_saves", port_id, &res.message, 0, "ok");
    Ok(res)
}

// ==================== Runtime Repair, Desktop Launch, Picker & Folder Opener ====================

pub fn repair_native_port_runtime_with_roots(
    roots: &NativePortsRoots,
    port_id: &str,
) -> CoreResult<NativePortActionResult> {
    let pid = validate_port_id(port_id)?;
    let app = roots.appimage_path(pid)?;
    if !app.is_file() {
        return Err(CoreError::NotFound(
            "尚未安装开源外壳 AppImage，请点击步骤 ① 重新下载安装".into(),
        ));
    }
    set_mode_0755(&app)?;
    write_wrapper_script(roots, pid)?;
    Ok(NativePortActionResult {
        ok: true,
        message: "已修复开源外壳可执行权限与原生启动脚本".into(),
    })
}

pub fn repair_native_port_runtime(
    db: &Database,
    port_id: &str,
) -> CoreResult<NativePortActionResult> {
    let roots = NativePortsRoots::resolve_system();
    let res = repair_native_port_runtime_with_roots(&roots, port_id)?;
    let _ = db.record_audit("native_ports", "repair_runtime", port_id, &res.message, 0, "ok");
    Ok(res)
}

pub fn launch_native_port_desktop(
    db: &Database,
    port_id: &str,
) -> CoreResult<NativePortActionResult> {
    let pid = validate_port_id(port_id)?;
    let roots = NativePortsRoots::resolve_system();
    let (health, _) = inspect_runtime_health(&roots, pid);
    if health != "ready" {
        return Err(CoreError::InvalidInput(
            "开源外壳尚未就绪，请先完成步骤 ① 安装或点击修复权限".into(),
        ));
    }

    #[cfg(target_os = "linux")]
    {
        let wrapper = roots.wrapper_path(pid)?;
        let data_dir = roots.game_data_dir(pid)?;
        std::fs::create_dir_all(&data_dir)?;

        let mut cmd = host_command(wrapper.to_string_lossy().as_ref());
        cmd.current_dir(&data_dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动原生外壳失败：{}", e)))?;

        // Observe for 2 seconds to catch immediate FUSE/permission/missing-asset exit
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut stderr_buf = Vec::new();
                    if let Some(err) = child.stderr.take() {
                        let _ = err.take(8 * 1024).read_to_end(&mut stderr_buf);
                    }
                    let err_txt = String::from_utf8_lossy(&stderr_buf).trim().to_string();
                    if !status.success() {
                        let hint = if err_txt.contains("FUSE") || err_txt.contains("fuse") {
                            "检测到 AppImage FUSE 挂载异常，请先检查系统 FUSE 支持或重试启动。"
                        } else {
                            ""
                        };
                        return Err(CoreError::CommandFailed(format!(
                            "原生外壳启动后立即退出（退出码 {:?}）。{} {}",
                            status.code(),
                            hint,
                            err_txt
                        )));
                    }
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(120)),
                Err(_) => break,
            }
        }
        reap_child_process(child);
        let msg = match pid {
            PORT_ID_SOH_OOT => {
                "已拉起《时之笛》Ship of Harkinian（若首次运行将自动提取 ROM 数据包，请稍候数秒）"
            }
            PORT_ID_DEVILUTIONX => "已拉起《暗黑破坏神 1》DevilutionX 原生窗口",
            _ => "已拉起原生移植游戏",
        };
        let _ = db.record_audit("native_ports", "launch_desktop", pid, msg, 0, "ok");
        Ok(NativePortActionResult {
            ok: true,
            message: msg.into(),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = db;
        Err(CoreError::UnsupportedPlatform(
            "桌面启动原生 Linux 游戏仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

pub fn pick_native_port_asset_files(port_id: &str) -> CoreResult<Vec<String>> {
    let pid = validate_port_id(port_id)?;
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let downloads = home.join("Downloads");
        let start_dir = if downloads.is_dir() { downloads } else { home };
        let start_str = start_dir.to_string_lossy().into_owned();

        let (title, kd_filter, zn_filter) = match pid {
            PORT_ID_SOH_OOT => (
                "选择《时之笛》原版 ROM 或 O2R 数据包 - LinDeck",
                "*.z64 *.Z64 *.v64 *.V64 *.n64 *.N64 *.o2r *.O2R *.otr *.OTR|时之笛原版 ROM 与 O2R 数据包 (.z64 .v64 .n64 .o2r)",
                "时之笛原版 ROM 与 O2R | *.z64 *.Z64 *.v64 *.V64 *.n64 *.N64 *.o2r *.O2R *.otr *.OTR",
            ),
            PORT_ID_DEVILUTIONX => (
                "选择《暗黑破坏神 1》MPQ 素材文件 - LinDeck",
                "*.mpq *.MPQ|暗黑 1 素材数据包 (.mpq .MPQ)",
                "暗黑 1 素材数据包 | *.mpq *.MPQ",
            ),
            _ => unreachable!(),
        };

        let kd = host_command("kdialog")
            .args([
                "--title",
                title,
                "--multiple",
                "--separate-output",
                "--getopenfilename",
                &start_str,
                kd_filter,
            ])
            .output();
        if let Ok(out) = kd {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect());
            }
            if out.status.code() == Some(1) {
                return Ok(Vec::new());
            }
        }

        let zn = host_command("zenity")
            .args([
                "--file-selection",
                "--multiple",
                "--separator=\n",
                &format!("--title={}", title),
                &format!("--file-filter={}", zn_filter),
                &format!("--filename={}/", start_str.trim_end_matches('/')),
            ])
            .output();
        if let Ok(out) = zn {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect());
            }
            if out.status.code() == Some(1) {
                return Ok(Vec::new());
            }
        }

        Err(CoreError::UnsupportedPlatform(
            "未检测到系统文件选择器（kdialog / zenity），请点击「打开素材目录」手动拖入文件".into(),
        ))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        Err(CoreError::UnsupportedPlatform(
            "原生文件选择器仅在 SteamOS / Linux 桌面环境下可用".into(),
        ))
    }
}

pub fn open_native_port_folder(port_id: &str, kind: &str) -> CoreResult<String> {
    let pid = validate_port_id(port_id)?;
    let roots = NativePortsRoots::resolve_system();
    let target = match kind.trim() {
        "data" | "assets" => roots.game_data_dir(pid)?,
        "saves" => roots.saves_dir(pid)?,
        "backups" => roots.backups_dir(pid)?,
        "mods" => roots.game_data_dir(pid)?.join("mods"),
        "runtime" => roots.runtime_dir(pid)?,
        other => {
            return Err(CoreError::InvalidInput(format!("未知的目录类型：{}", other)));
        }
    };
    std::fs::create_dir_all(&target)?;
    let display = target.to_string_lossy().into_owned();

    #[cfg(target_os = "linux")]
    {
        let mut cmd = host_command("xdg-open");
        cmd.arg(&target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let child = cmd
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("无法打开目录：{}", e)))?;
        reap_child_process(child);
        Ok(display)
    }

    #[cfg(not(target_os = "linux"))]
    {
        Ok(display)
    }
}

// ==================== Async Background Installer & Dual-Source Downloader ====================

struct NativePortInstallState {
    progress: Mutex<NativePortInstallProgress>,
    cancel: Arc<AtomicBool>,
}

fn install_state() -> &'static NativePortInstallState {
    static STATE: OnceLock<NativePortInstallState> = OnceLock::new();
    STATE.get_or_init(|| NativePortInstallState {
        progress: Mutex::new(NativePortInstallProgress::default()),
        cancel: Arc::new(AtomicBool::new(false)),
    })
}

pub fn get_native_port_install_progress() -> NativePortInstallProgress {
    install_state().progress.lock().clone()
}

pub fn cancel_native_port_install() -> NativePortActionResult {
    let st = install_state();
    st.cancel.store(true, Ordering::SeqCst);
    let mut p = st.progress.lock();
    if p.active {
        p.message = "正在取消下载，请稍候...".into();
    }
    NativePortActionResult {
        ok: true,
        message: "已发送取消下载请求".into(),
    }
}

#[cfg(target_os = "linux")]
fn update_progress(
    stage: &str,
    source_label: &str,
    downloaded: u64,
    total: u64,
    message: impl Into<String>,
) {
    let mut p = install_state().progress.lock();
    p.stage = stage.into();
    if !source_label.is_empty() {
        p.source_label = source_label.into();
    }
    p.downloaded_bytes = downloaded;
    p.total_bytes = total;
    p.percent = if total > 0 {
        ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    } else if stage == "done" {
        100.0
    } else {
        p.percent
    };
    p.message = message.into();
}

#[cfg(target_os = "linux")]
fn validate_allowlisted_https_url(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截非 HTTPS 地址：{}",
            trimmed
        )));
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return Err(CoreError::SecurityViolation(
            "安全策略已拦截含凭据段 URL".into(),
        ));
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if let Some((_, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "仅允许 HTTPS 443 端口：{}",
                authority
            )));
        }
    }
    if !ALLOWED_DOWNLOAD_HOSTS.iter().any(|&h| h == host) {
        return Err(CoreError::SecurityViolation(format!(
            "安全策略已拦截非白名单下载域名：{}",
            host
        )));
    }
    Ok(trimmed.to_string())
}

#[cfg(target_os = "linux")]
fn resolve_redirect_url(current: &str, loc: &str) -> CoreResult<String> {
    let loc = loc.trim();
    if loc.starts_with("https://") {
        return validate_allowlisted_https_url(loc);
    }
    if loc.starts_with('/') {
        let rest = current.strip_prefix("https://").unwrap_or("");
        let authority = rest.split('/').next().unwrap_or("");
        return validate_allowlisted_https_url(&format!("https://{}{}", authority, loc));
    }
    Err(CoreError::SecurityViolation(format!(
        "拒绝不安全的重定向目标：{}",
        loc
    )))
}

#[cfg(target_os = "linux")]
fn curl_fetch_json_allowlisted(url: &str, timeout_secs: u64) -> CoreResult<String> {
    let mut current = validate_allowlisted_https_url(url)?;
    for _hop in 0..=5 {
        let mut cmd = host_command("curl");
        cmd.args([
            "--disable",
            "-sS",
            "--suppress-connect-headers",
            "--proto",
            "=https",
            "--connect-timeout",
            "8",
            "--max-time",
            &timeout_secs.to_string(),
            "--max-filesize",
            "2097152",
            "-A",
            "LinDeck-NativePorts/1.0",
            "-H",
            "Accept: application/vnd.github+json, application/json",
            "-i",
            current.as_str(),
        ]);
        let out = run_command_with_timeout(cmd, Duration::from_secs(timeout_secs + 5))?;
        let raw = &out.stdout;
        let (hdr_end, sep_len) = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|p| (p, 4))
            .or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2)))
            .ok_or_else(|| CoreError::CommandFailed("HTTP 响应格式异常".into()))?;
        let headers = String::from_utf8_lossy(&raw[..hdr_end]);
        let status = headers
            .lines()
            .filter(|l| l.starts_with("HTTP/"))
            .last()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = parse_http_redirect_header(&headers).1.ok_or_else(|| {
                CoreError::CommandFailed(format!("HTTP {} 重定向缺少 Location", status))
            })?;
            current = resolve_redirect_url(&current, &loc)?;
            continue;
        }
        if status < 200 || status >= 300 {
            return Err(CoreError::CommandFailed(format!("HTTP 请求失败（{}）", status)));
        }
        return Ok(String::from_utf8_lossy(&raw[hdr_end + sep_len..]).into_owned());
    }
    Err(CoreError::CommandFailed("HTTP 重定向次数过多".into()))
}

#[cfg(any(target_os = "linux", test))]
struct DownloadAsset {
    url: String,
    len: u64,
    sha256: String,
}

#[cfg(any(target_os = "linux", test))]
impl DownloadAsset {
    fn from_github(asset: &Value) -> CoreResult<Self> {
        let url = asset["browser_download_url"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let len = asset["size"].as_u64().unwrap_or(0);
        let sha256 = asset["digest"]
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
            .unwrap_or_default()
            .to_owned();
        let file = Self { url, len, sha256 };
        file.check_metadata(u64::MAX)?;
        Ok(file)
    }

    fn check_metadata(&self, limit: u64) -> CoreResult<()> {
        if self.url.is_empty()
            || self.len == 0
            || self.len > limit
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(CoreError::SecurityViolation(
                "下载信息缺少有效的大小或 SHA-256，已停止使用此来源".into(),
            ));
        }
        Ok(())
    }

    fn verify(&self, file: &Path) -> CoreResult<()> {
        if std::fs::metadata(file)?.len() != self.len
            || !ct_eq_sha256(&compute_file_sha256_hex(file)?, &self.sha256)
        {
            return Err(CoreError::SecurityViolation(
                "文件大小或 SHA-256 与发布记录不符".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn curl_download_allowlisted(
    asset: &DownloadAsset,
    dest: &Path,
    max_bytes: u64,
    source_label: &str,
    display_label: &str,
    cancel: &AtomicBool,
) -> CoreResult<u64> {
    asset.check_metadata(max_bytes)?;
    let mut current = validate_allowlisted_https_url(&asset.url)?;
    let mut content_length: u64 = 0;

    for _hop in 0..=6 {
        if cancel.load(Ordering::SeqCst) {
            return Err(CoreError::InvalidInput("已取消下载".into()));
        }
        let mut probe = host_command("curl");
        probe.args([
            "--disable",
            "-sS",
            "--suppress-connect-headers",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-A",
            "LinDeck-NativePorts/1.0",
            "-r",
            "0-0",
            "-D",
            "-",
            "-o",
            "/dev/null",
            current.as_str(),
        ]);
        let out = run_command_with_timeout(probe, Duration::from_secs(25))?;
        let headers = String::from_utf8_lossy(&out.stdout);
        let status = headers
            .lines()
            .filter(|l| l.starts_with("HTTP/"))
            .last()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = parse_http_redirect_header(&headers).1.ok_or_else(|| {
                CoreError::CommandFailed(format!("HTTP {} 重定向缺少 Location", status))
            })?;
            current = resolve_redirect_url(&current, &loc)?;
            continue;
        }
        if status >= 400 || status == 0 {
            return Err(CoreError::CommandFailed(format!(
                "下载地址返回 HTTP {}（{}）",
                status, source_label
            )));
        }
        for line in headers.lines() {
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("content-range:") {
                if let Some((_, tot_s)) = rest.trim().split_once('/') {
                    if let Ok(tot) = tot_s.trim().parse::<u64>() {
                        content_length = tot;
                    }
                }
            } else if content_length == 0 {
                if let Some(rest) = lower.strip_prefix("content-length:") {
                    if let Ok(len) = rest.trim().parse::<u64>() {
                        if len > 1 {
                            content_length = len;
                        }
                    }
                }
            }
        }
        break;
    }

    if content_length > max_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "下载目标体积 ({} 字节) 超出安全上限 ({} 字节)",
            content_length, max_bytes
        )));
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_file_name(format!(".dl-{}.part", uuid::Uuid::new_v4()));
    let max_str = max_bytes.to_string();
    let mut cmd = host_command("curl");
    cmd.args([
        "--disable",
        "-sS",
        "--fail",
        "--proto",
        "=https",
        "--connect-timeout",
        "12",
        "--max-time",
        "420",
        "--max-filesize",
        &max_str,
        "-A",
        "LinDeck-NativePorts/1.0",
        "-o",
        &tmp.to_string_lossy(),
        current.as_str(),
    ])
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("启动 curl 失败：{}", e)))?;

    let mut cancelled = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            let _ = child.kill();
            break;
        }
        let cur_size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        update_progress(
            "downloading",
            source_label,
            cur_size,
            content_length,
            format!("正在通过 {} 下载 {}...", source_label, display_label),
        );
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err_buf = Vec::new();
                if let Some(s) = child.stderr.take() {
                    let _ = s.take(4096).read_to_end(&mut err_buf);
                }
                if !status.success() {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(CoreError::CommandFailed(format!(
                        "{} 下载失败：{}",
                        source_label,
                        String::from_utf8_lossy(&err_buf).trim()
                    )));
                }
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(180)),
            Err(e) => {
                let _ = child.kill();
                let _ = std::fs::remove_file(&tmp);
                return Err(CoreError::Io(e));
            }
        }
    }

    if cancelled {
        let _ = child.wait();
        let _ = std::fs::remove_file(&tmp);
        return Err(CoreError::InvalidInput("已取消下载".into()));
    }

    let final_size = asset.len;
    update_progress("verifying", source_label, final_size, final_size,
        format!("正在校验 {} SHA-256...", display_label));
    if let Err(error) = asset.verify(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    if cancel.load(Ordering::SeqCst) {
        let _ = std::fs::remove_file(&tmp);
        return Err(CoreError::InvalidInput("已取消下载".into()));
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        CoreError::Io(e)
    })?;
    Ok(final_size)
}

#[cfg(target_os = "linux")]
fn fetch_mirror_manifest_dual_source() -> Option<(NativePortsMirrorManifest, String)> {
    let candidates = [
        (
            "GitCode 国内镜像",
            format!(
                "https://gitcode.com/{}/releases/download/{}/{}",
                MIRROR_GITCODE_REPO, NATIVE_PORTS_MIRROR_TAG, NATIVE_PORTS_MANIFEST_FILE
            ),
        ),
        (
            "GitHub 镜像",
            format!(
                "https://github.com/{}/releases/download/{}/{}",
                MIRROR_GITHUB_REPO, NATIVE_PORTS_MIRROR_TAG, NATIVE_PORTS_MANIFEST_FILE
            ),
        ),
    ];
    for (label, url) in candidates {
        if let Ok(body) = curl_fetch_json_allowlisted(&url, 15) {
            if let Ok(manifest) = serde_json::from_str::<NativePortsMirrorManifest>(&body) {
                if manifest.schema_version == 1 && !manifest.ports.is_empty() {
                    return Some((manifest, label.into()));
                }
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn download_mirror_asset_verified(
    record: Option<&MirrorAssetRecord>,
    dest: &Path,
    max_bytes: u64,
    display_label: &str,
    cancel: &AtomicBool,
) -> CoreResult<Option<String>> {
    let Some(rec) = record else { return Ok(None) };
    let urls = [
        ("GitCode 国内镜像", rec.download_url_gitcode.as_str()),
        ("GitHub 镜像", rec.download_url_github.as_str()),
    ];
    let mut last_err = String::new();
    for (src_label, url) in urls {
        if url.trim().is_empty() {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(CoreError::InvalidInput("已取消下载".into()));
        }
        let asset = DownloadAsset {
            url: url.into(),
            len: rec.size_bytes,
            sha256: rec.sha256.clone(),
        };
        match curl_download_allowlisted(&asset, dest, max_bytes, src_label, display_label, cancel) {
            Ok(_) => return Ok(Some(src_label.into())),
            Err(e) => {
                if cancel.load(Ordering::SeqCst) {
                    return Err(e);
                }
                last_err = e.to_string();
            }
        }
    }
    update_progress(
        "fetching_manifest",
        "GitHub 官方源",
        0,
        0,
        format!(
            "{} 镜像不可用，改用上游校验下载。{}",
            display_label, last_err
        ),
    );
    Ok(None)
}

#[cfg(target_os = "linux")]
fn fetch_upstream_release_asset(
    repo: &str,
    matcher: impl Fn(&str) -> bool,
) -> CoreResult<(String, String, DownloadAsset)> {
    let latest_url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let body = curl_fetch_json_allowlisted(&latest_url, 18).or_else(|_| {
        let list_url = format!("https://api.github.com/repos/{}/releases?per_page=5", repo);
        let raw = curl_fetch_json_allowlisted(&list_url, 18)?;
        let arr: Vec<Value> = serde_json::from_str(&raw)
            .map_err(|e| CoreError::CommandFailed(format!("解析上游 Release 列表失败：{}", e)))?;
        let first = arr
            .into_iter()
            .find(|v| !v.get("draft").and_then(|d| d.as_bool()).unwrap_or(false))
            .ok_or_else(|| CoreError::NotFound(format!("{} 无可用 Release", repo)))?;
        serde_json::to_string(&first)
            .map_err(|e| CoreError::CommandFailed(format!("序列化 Release 失败：{}", e)))
    })?;

    let val: Value = serde_json::from_str(&body)
        .map_err(|e| CoreError::CommandFailed(format!("解析上游 Release JSON 失败：{}", e)))?;
    let tag = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("latest")
        .to_string();
    let assets = val
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| CoreError::NotFound("上游 Release 缺少附件列表".into()))?;
    for asset in assets {
        let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let url = asset
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if matcher(name) && !url.is_empty() {
            return Ok((tag, name.to_string(), DownloadAsset::from_github(asset)?));
        }
    }
    Err(CoreError::NotFound(format!(
        "在 {} ({}) 中未找到匹配的文件",
        repo, tag
    )))
}

#[cfg(target_os = "linux")]
fn extract_single_suffix_from_zip_linux(
    zip_path: &Path,
    dest_path: &Path,
    suffix_lower: &str,
) -> CoreResult<()> {
    let mut archive = std::fs::File::open(zip_path)?;
    let (_, entries) =
        parse_zip_central_directory_with_limit(&mut archive, UPSTREAM_ZIP_POLICY.max_entries)?;
    let mut total = 0u64;
    let mut matched_rel: Option<(String, u64)> = None;
    for entry in &entries {
        let (clean, is_dir) = validate_zip_cd_entry_security(entry, &UPSTREAM_ZIP_POLICY)?;
        total = total.saturating_add(entry.uncompressed_size as u64);
        if total > UPSTREAM_ZIP_POLICY.max_total_uncompressed_bytes {
            return Err(CoreError::SecurityViolation(
                "压缩包声明解压体积超出安全上限".into(),
            ));
        }
        if !is_dir && clean.to_ascii_lowercase().ends_with(suffix_lower) {
            let sz = entry.uncompressed_size as u64;
            if matched_rel.as_ref().map(|(_, best)| sz > *best).unwrap_or(true) {
                matched_rel = Some((clean, sz));
            }
        }
    }
    let (target_rel, _) = matched_rel.ok_or_else(|| {
        CoreError::InvalidInput(format!("压缩包中未找到 {} 文件", suffix_lower))
    })?;

    let parent = dest_path
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("无效目标路径".into()))?;
    let dest_name = dest_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CoreError::InvalidInput("无效目标文件名".into()))?;
    std::fs::create_dir_all(parent)?;
    let canon_parent = std::fs::canonicalize(parent)?;
    let staging = StagingDirGuard::create_with_prefix(parent, ".lindeck-np-extract-")?;
    extract_deflate_zip_to_staging_linux(
        zip_path,
        &staging.path,
        &UPSTREAM_ZIP_POLICY,
        &|_rel, _is_dir| Ok(()),
    )?;
    let staged_file = staging.path.join(&target_rel);
    if !staged_file.is_file() {
        return Err(CoreError::NotFound(format!(
            "解压后未找到目标文件：{}",
            target_rel
        )));
    }
    safe_install_staged_file(&staged_file, parent, &canon_parent, dest_name)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn run_native_port_install_worker(
    db: Arc<Database>,
    req: NativePortInstallRequest,
    cancel: Arc<AtomicBool>,
) {
    let res = run_native_port_install_inner(&req, &cancel);
    let mut p = install_state().progress.lock();
    p.active = false;
    match res {
        Ok(msg) => {
            p.stage = "done".into();
            p.percent = 100.0;
            p.message = msg.clone();
            p.error = None;
            let _ = db.record_audit("native_ports", "install_runtime", &req.port_id, &msg, 0, "ok");
        }
        Err(e) => {
            if cancel.load(Ordering::SeqCst) {
                p.stage = "cancelled".into();
                p.message = "已取消安装任务".into();
                p.error = None;
            } else {
                p.stage = "error".into();
                p.message = format!("安装失败：{}", e);
                p.error = Some(e.to_string());
                let _ = db.record_audit(
                    "native_ports",
                    "install_runtime",
                    &req.port_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn run_native_port_install_inner(
    req: &NativePortInstallRequest,
    cancel: &AtomicBool,
) -> CoreResult<String> {
    let pid = validate_port_id(&req.port_id)?;
    let roots = NativePortsRoots::resolve_system();
    let runtime_dir = roots.runtime_dir(pid)?;
    let data_dir = roots.game_data_dir(pid)?;
    std::fs::create_dir_all(&runtime_dir)?;
    std::fs::create_dir_all(&data_dir)?;

    update_progress(
        "fetching_manifest",
        "GitCode / GitHub",
        0,
        0,
        "正在查询 LinDeck 国内镜像与官方源...",
    );
    let mirror = fetch_mirror_manifest_dual_source();

    match pid {
        PORT_ID_DEVILUTIONX => {
            let app_dest = roots.appimage_path(pid)?;
            let mut version = String::new();
            let source_used: String;

            if !req.extras_only || !app_dest.is_file() {
                let tmp_app = runtime_dir.join(format!(".dev-{}.appimage", uuid::Uuid::new_v4()));
                let dev_mirror = mirror
                    .as_ref()
                    .and_then(|(m, _)| m.ports.get("devilutionx"));

                if let Some(source) = download_mirror_asset_verified(
                    dev_mirror.and_then(|p| p.runtime.as_ref()),
                    &tmp_app,
                    MAX_APPIMAGE_BYTES,
                    "DevilutionX 开源外壳",
                    cancel,
                )? {
                    source_used = source;
                    version = dev_mirror
                        .map(|p| p.version.clone())
                        .unwrap_or_else(|| "latest".into());
                } else {
                    let (tag, _, url) =
                        fetch_upstream_release_asset("diasurgical/DevilutionX", |n| {
                            n.eq_ignore_ascii_case("devilutionx-linux-x86_64.appimage")
                        })?;
                    curl_download_allowlisted(
                        &url,
                        &tmp_app,
                        MAX_APPIMAGE_BYTES,
                        "GitHub 官方源",
                        "DevilutionX 开源外壳",
                        cancel,
                    )?;
                    source_used = "GitHub 官方源".into();
                    version = tag;
                }

                update_progress(
                    "verifying",
                    &source_used,
                    0,
                    0,
                    "正在校验 ELF64 x86_64 外壳...",
                );
                let size =
                    validate_elf64_x86_64_file(&tmp_app, MIN_APPIMAGE_BYTES, MAX_APPIMAGE_BYTES)?;
                let sha = compute_file_sha256_hex(&tmp_app)?;
                set_mode_0755(&tmp_app)?;
                std::fs::rename(&tmp_app, &app_dest)?;
                write_wrapper_script(&roots, pid)?;

                let meta = NativePortRuntimeMeta {
                    port_id: pid.into(),
                    variant: "official".into(),
                    version: version.clone(),
                    source: source_used.clone(),
                    sha256: sha,
                    size_bytes: size,
                    installed_at: Utc::now().to_rfc3339(),
                };
                write_text_atomic(
                    &roots.runtime_meta_path(pid)?,
                    &serde_json::to_string_pretty(&meta).unwrap_or_default(),
                )?;
            }

            let mut installed_notes = Vec::new();
            if !version.is_empty() {
                installed_notes.push(format!("DevilutionX {}", version));
            }

            if req.include_extras {
                let fonts_dest = data_dir.join("fonts.mpq");
                let tmp_fonts = data_dir.join(format!(".fonts-{}.mpq", uuid::Uuid::new_v4()));
                let fonts_mirror = mirror
                    .as_ref()
                    .and_then(|(m, _)| m.ports.get("devilutionx"))
                    .and_then(|p| p.fonts_mpq.as_ref());
                if download_mirror_asset_verified(
                    fonts_mirror,
                    &tmp_fonts,
                    MAX_COMPANION_ASSET_BYTES,
                    "官方中文字库 fonts.mpq",
                    cancel,
                )?
                .is_none()
                {
                    let (_, _, url) =
                        fetch_upstream_release_asset("diasurgical/devilutionx-assets", |n| {
                            n.eq_ignore_ascii_case("fonts.mpq")
                        })?;
                    curl_download_allowlisted(
                        &url,
                        &tmp_fonts,
                        MAX_COMPANION_ASSET_BYTES,
                        "GitHub 官方源",
                        "官方中文字库 fonts.mpq",
                        cancel,
                    )?;
                }
                validate_mpq_file_header(&tmp_fonts)?;
                if let Some(dir) = install_companion_asset(&data_dir, &tmp_fonts, &fonts_dest)? {
                    installed_notes.push(format!("原字库备份于 {}", dir.display()));
                }
                installed_notes.push("中文字库 fonts.mpq".into());
            }

            if req.download_demo {
                let spawn_dest = data_dir.join("spawn.mpq");
                let tmp_spawn = data_dir.join(format!(".spawn-{}.mpq", uuid::Uuid::new_v4()));
                let spawn_mirror = mirror
                    .as_ref()
                    .and_then(|(m, _)| m.ports.get("devilutionx"))
                    .and_then(|p| p.spawn_mpq.as_ref());
                if download_mirror_asset_verified(
                    spawn_mirror,
                    &tmp_spawn,
                    MAX_COMPANION_ASSET_BYTES,
                    "暴雪官方免费试玩版 spawn.mpq",
                    cancel,
                )?
                .is_none()
                {
                    let (_, _, url) =
                        fetch_upstream_release_asset("diasurgical/devilutionx-assets", |n| {
                            n.eq_ignore_ascii_case("spawn.mpq")
                        })?;
                    curl_download_allowlisted(
                        &url,
                        &tmp_spawn,
                        MAX_COMPANION_ASSET_BYTES,
                        "GitHub 官方源",
                        "暴雪官方免费试玩版 spawn.mpq",
                        cancel,
                    )?;
                }
                validate_mpq_file_header(&tmp_spawn)?;
                if let Some(dir) = install_companion_asset(&data_dir, &tmp_spawn, &spawn_dest)? {
                    installed_notes.push(format!("原试玩素材备份于 {}", dir.display()));
                }
                installed_notes.push("免费试玩版 spawn.mpq".into());
            }

            // Apply golden preset automatically so Chinese + Fullscreen work out of the box
            let _ = apply_native_port_preset_with_roots(&roots, pid);
            Ok(format!("已完成安装：{}", installed_notes.join(" + ")))
        }
        PORT_ID_SOH_OOT => {
            let variant = match req.variant.as_deref() {
                Some("upstream") => "upstream",
                _ => "cn",
            };
            let mirror_key = if variant == "upstream" {
                "soh-upstream"
            } else {
                "soh-cn"
            };
            let app_dest = roots.appimage_path(pid)?;
            let mut version = String::new();
            let source_used: String;

            if !req.extras_only || !app_dest.is_file() {
                let tmp_app = runtime_dir.join(format!(".soh-{}.appimage", uuid::Uuid::new_v4()));
                let soh_mirror = mirror.as_ref().and_then(|(m, _)| m.ports.get(mirror_key));
                if let Some(source) = download_mirror_asset_verified(
                    soh_mirror.and_then(|p| p.runtime.as_ref()),
                    &tmp_app,
                    MAX_APPIMAGE_BYTES,
                    if variant == "cn" {
                        "Ship of Harkinian 中文版外壳"
                    } else {
                        "Ship of Harkinian 官方原版外壳"
                    },
                    cancel,
                )? {
                    source_used = source;
                    version = soh_mirror
                        .map(|p| p.version.clone())
                        .unwrap_or_else(|| "latest".into());
                } else {
                    let repo = if variant == "cn" {
                        "wonderfulnx/Shipwright-CN"
                    } else {
                        "HarbourMasters/Shipwright"
                    };
                    let (tag, name, url) = fetch_upstream_release_asset(repo, |n| {
                        let l = n.to_ascii_lowercase();
                        l.ends_with(".appimage") || (l.contains("linux") && l.ends_with(".zip"))
                    })?;
                    if name.to_ascii_lowercase().ends_with(".zip") {
                        let tmp_zip =
                            runtime_dir.join(format!(".soh-{}.zip", uuid::Uuid::new_v4()));
                        curl_download_allowlisted(
                            &url,
                            &tmp_zip,
                            MAX_APPIMAGE_BYTES,
                            "GitHub 官方源",
                            "Ship of Harkinian Linux 包",
                            cancel,
                        )?;
                        update_progress(
                            "installing",
                            "GitHub 官方源",
                            0,
                            0,
                            "正在安全解压 AppImage...",
                        );
                        let extract_res =
                            extract_single_suffix_from_zip_linux(&tmp_zip, &tmp_app, ".appimage");
                        let _ = std::fs::remove_file(&tmp_zip);
                        extract_res?;
                    } else {
                        curl_download_allowlisted(
                            &url,
                            &tmp_app,
                            MAX_APPIMAGE_BYTES,
                            "GitHub 官方源",
                            "Ship of Harkinian Linux 外壳",
                            cancel,
                        )?;
                    }
                    source_used = "GitHub 官方源".into();
                    version = tag;
                }

                update_progress(
                    "verifying",
                    &source_used,
                    0,
                    0,
                    "正在校验 ELF64 x86_64 外壳...",
                );
                let size =
                    validate_elf64_x86_64_file(&tmp_app, MIN_APPIMAGE_BYTES, MAX_APPIMAGE_BYTES)?;
                let sha = compute_file_sha256_hex(&tmp_app)?;
                set_mode_0755(&tmp_app)?;
                std::fs::rename(&tmp_app, &app_dest)?;
                write_wrapper_script(&roots, pid)?;

                let meta = NativePortRuntimeMeta {
                    port_id: pid.into(),
                    variant: variant.into(),
                    version: version.clone(),
                    source: source_used.clone(),
                    sha256: sha,
                    size_bytes: size,
                    installed_at: Utc::now().to_rfc3339(),
                };
                write_text_atomic(
                    &roots.runtime_meta_path(pid)?,
                    &serde_json::to_string_pretty(&meta).unwrap_or_default(),
                )?;
            }

            let mut installed_notes = Vec::new();
            if !version.is_empty() {
                installed_notes.push(format!(
                    "Ship of Harkinian {}（{}）",
                    version,
                    if variant == "cn" {
                        "简体中文版"
                    } else {
                        "官方原版"
                    }
                ));
            }

            if variant == "cn" && req.include_extras {
                let mods_dir = data_dir.join("mods");
                std::fs::create_dir_all(&mods_dir)?;
                let soh_cn_mirror = mirror.as_ref().and_then(|(m, _)| m.ports.get("soh-cn"));

                for (field_kind, target_name, label, upstream_substr) in [
                    ("font", SOH_HD_FONT_O2R, "高清中文字体包", "chinese_font_hd"),
                    ("menu", SOH_HD_MENU_O2R, "高清中文菜单包", "chinese_menu_hd"),
                ] {
                    let dest_o2r = mods_dir.join(target_name);
                    let mirror_rec = soh_cn_mirror.and_then(|p| {
                        if field_kind == "font" {
                            p.hd_font_o2r.as_ref()
                        } else {
                            p.hd_menu_o2r.as_ref()
                        }
                    });
                    let tmp = mods_dir.join(format!(".{}.part", uuid::Uuid::new_v4()));
                    if download_mirror_asset_verified(
                        mirror_rec,
                        &tmp,
                        MAX_COMPANION_ASSET_BYTES,
                        label,
                        cancel,
                    )?
                    .is_none()
                    {
                        let (_, _, url) =
                            fetch_upstream_release_asset("wonderfulnx/Shipwright-CN", |n| {
                                let l = n.to_ascii_lowercase();
                                l.contains(upstream_substr) && l.ends_with(".zip")
                            })?;
                        let tmp_zip = mods_dir.join(format!(".{}.zip", uuid::Uuid::new_v4()));
                        curl_download_allowlisted(
                            &url,
                            &tmp_zip,
                            MAX_COMPANION_ASSET_BYTES,
                            "GitHub 官方源",
                            label,
                            cancel,
                        )?;
                        let ex = extract_single_suffix_from_zip_linux(&tmp_zip, &tmp, ".o2r");
                        let _ = std::fs::remove_file(&tmp_zip);
                        ex?;
                    }
                    if let Some(dir) = install_companion_asset(&data_dir, &tmp, &dest_o2r)? {
                        installed_notes.push(format!("原 Mod 备份于 {}", dir.display()));
                    }
                    installed_notes.push(label.into());
                }
            }

            let _ = apply_native_port_preset_with_roots(&roots, pid);
            Ok(format!("已完成安装：{}", installed_notes.join(" + ")))
        }
        _ => unreachable!(),
    }
}

pub fn start_native_port_install(
    db: Arc<Database>,
    req: NativePortInstallRequest,
) -> CoreResult<NativePortInstallProgress> {
    let pid = validate_port_id(&req.port_id)?;
    #[cfg(target_os = "linux")]
    {
        let st = install_state();
        let mut p = st.progress.lock();
        if p.active {
            return Err(CoreError::InvalidInput(
                "当前已有原生移植下载任务正在进行中，请等待完成或先取消".into(),
            ));
        }
        st.cancel.store(false, Ordering::SeqCst);
        *p = NativePortInstallProgress {
            active: true,
            port_id: pid.into(),
            stage: "fetching_manifest".into(),
            source_label: "GitCode / GitHub".into(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            message: "正在初始化原生移植安装任务...".into(),
            error: None,
        };
        let snapshot = p.clone();
        drop(p);

        let cancel = Arc::clone(&st.cancel);
        std::thread::spawn(move || {
            run_native_port_install_worker(db, req, cancel);
        });
        Ok(snapshot)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (db, pid);
        Err(CoreError::UnsupportedPlatform(
            "原生 Linux 外壳一键安装仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn make_temp_roots() -> (PathBuf, NativePortsRoots) {
        let root = std::env::temp_dir().join(format!("lindeck_native_ports_{}", Uuid::new_v4()));
        let home = root.join("home");
        let data = root.join("data");
        let steam = root.join("steam");
        std::fs::create_dir_all(steam.join("userdata/12345/config")).unwrap();
        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::write(
            steam.join("config/loginusers.vdf"),
            "\"users\"\n{\n\t\"76561197960278073\"\n\t{\n\t\t\"PersonaName\"\t\t\"DeckTester\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t}\n}\n",
        )
        .unwrap();
        let roots = NativePortsRoots {
            home_dir: home,
            data_dir: data,
            steam_root: Some(steam),
        };
        (root, roots)
    }

    fn write_fake_elf_and_wrapper(roots: &NativePortsRoots, port_id: &str) {
        let app = roots.appimage_path(port_id).unwrap();
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        let mut hdr = vec![0u8; 128];
        hdr[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        hdr[4] = 2;
        hdr[5] = 1;
        hdr[18] = 62;
        std::fs::write(&app, &hdr).unwrap();
        set_mode_0755(&app).unwrap();
        write_wrapper_script(roots, port_id).unwrap();
    }

    fn fake_mpq(path: &Path, fill: u8) -> Vec<u8> {
        let mut data = vec![fill; MIN_MPQ_IMPORT_BYTES as usize];
        data[..4].copy_from_slice(MPQ_MAGIC);
        std::fs::write(path, &data).unwrap();
        data
    }

    #[test]
    fn mpq_in_place_case_conversion_keeps_original_and_reimport_is_a_noop() {
        let (root, roots) = make_temp_roots();
        let pid = PORT_ID_DEVILUTIONX;
        let dir = roots.game_data_dir(pid).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("diabdat.mpq");
        let bytes = fake_mpq(&src, 7);
        let import = |path: &Path| {
            import_native_port_assets_with_roots(&roots, pid, &[path.to_string_lossy().into()])
        };
        import(&src).unwrap();
        let backup = std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(std::fs::read(backup.join("diabdat.mpq")).unwrap(), bytes);
        let target = dir.join("DIABDAT.MPQ");
        import(&target).unwrap();
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1);
        let external = root.join("DiabDat.MpQ");
        let other = fake_mpq(&external, 9);
        assert!(import(&external).is_err());
        assert_eq!(std::fs::read(target).unwrap(), bytes);
        assert_eq!(std::fs::read(external).unwrap(), other);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejected_batch_and_failed_publication_leave_assets_intact() {
        let (root, roots) = make_temp_roots();
        let pid = PORT_ID_DEVILUTIONX;
        let dir = roots.game_data_dir(pid).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("FONTS.MPQ");
        let bytes = fake_mpq(&source, 9);
        let bad = root.join("spawn.mpq");
        std::fs::write(&bad, b"bad file").unwrap();
        let paths = [
            source.to_string_lossy().into(),
            bad.to_string_lossy().into(),
        ];
        assert!(import_native_port_assets_with_roots(&roots, pid, &paths).is_err());
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        assert!(!dir.join("backups").exists());
        assert!(!dir.join("diablo.ini").exists());

        let staging = StagingDirGuard::create_in(&dir).unwrap();
        let mut imports = Vec::new();
        stage_asset(
            &staging.path,
            &mut imports,
            &source,
            dir.join("fonts.mpq"),
            None,
        )
        .unwrap();
        let demo = dir.join("spawn.mpq");
        stage_asset(&staging.path, &mut imports, &bad, demo.clone(), None).unwrap();
        // A conflicting file appearing between preflight and publication must survive.
        std::fs::write(&demo, b"keep this").unwrap();
        assert!(publish_assets(&dir, &imports).is_err());
        assert_eq!(std::fs::read(demo).unwrap(), b"keep this");
        assert_eq!(std::fs::read(source).unwrap(), bytes);
        drop(staging);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rom_slot_preserves_other_versions_and_handles_in_place_conversion() {
        let (root, roots) = make_temp_roots();
        let pid = PORT_ID_SOH_OOT;
        let dir = roots.game_data_dir(pid).unwrap();
        let staging = StagingDirGuard::create_in(&dir).unwrap();
        let source = dir.join("my-game.v64");
        let external = root.join("other.z64");
        let target = dir.join("OoT_Test.z64");
        std::fs::write(&source, [2, 1, 4, 3]).unwrap();
        std::fs::write(&external, [5, 6, 7, 8]).unwrap();
        let paths = [
            source.to_string_lossy().into(),
            external.to_string_lossy().into(),
        ];
        let err = import_native_port_assets_with_roots(&roots, pid, &paths).unwrap_err();
        assert!(err.to_string().contains("一个原版 ROM"));
        // Exercise the post-SHA-1 conversion with synthetic words, no game data.
        let mut imports = Vec::new();
        let stage = |items: &mut Vec<AssetImport>, path: &Path, order| {
            stage_asset(&staging.path, items, path, target.clone(), Some(order))
        };
        assert!(stage(&mut imports, &external, N64RomByteOrder::Z64).is_err());
        assert_eq!(std::fs::read(&external).unwrap(), [5, 6, 7, 8]);
        stage(&mut imports, &source, N64RomByteOrder::V64).unwrap();
        let backup = publish_assets(&dir, &imports).unwrap().unwrap();
        assert_eq!(
            std::fs::read(backup.join("my-game.v64")).unwrap(),
            [2, 1, 4, 3]
        );
        imports.clear();
        stage(&mut imports, &target, N64RomByteOrder::Z64).unwrap();
        assert!(imports[0].staged.is_none());
        assert_eq!(std::fs::read(&target).unwrap(), [1, 2, 3, 4]);
        drop(staging);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shortcut_mutations_require_a_matching_account_wrapper_tags_and_unique_id() {
        use crate::core::steam_vdf::upsert_shortcut_file;
        let (root, roots) = make_temp_roots();
        let pid = PORT_ID_SOH_OOT;
        write_fake_elf_and_wrapper(&roots, pid);
        let steam = roots.steam_root.as_ref().unwrap();
        let path = steam.join("userdata/12345/config/shortcuts.vdf");
        let other = steam.join("userdata/456/config");
        std::fs::create_dir_all(&other).unwrap();
        let sync =
            |account| sync_native_port_steam_shortcut_with_roots(&roots, pid, account, false);
        let remove =
            |account| remove_native_port_steam_shortcut_with_roots(&roots, pid, account, false);
        let account = Some("12345");
        let mut params = UpsertShortcutParams {
            app_name: SOH_SHORTCUT_NAME.into(),
            exe: root.join(SOH_WRAPPER_NAME).to_string_lossy().into(),
            start_dir: root.to_string_lossy().into(),
            launch_options: Some("--keep-user-options".into()),
            tags: vec!["NativePort".into(), "SoH".into()],
            ..Default::default()
        };
        let user = upsert_shortcut_file(&path, &params).unwrap();
        let original = std::fs::read(&path).unwrap();
        assert!(remove(account).unwrap().ok);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let managed = sync(account).unwrap();
        assert_ne!(user.appid_u32, managed.appid_u32);
        let snapshot = std::fs::read(&path).unwrap();
        for invalid in [None, Some(""), Some("unknown")] {
            assert!(sync(invalid).is_err());
            assert!(remove(invalid).is_err());
        }
        assert!(inspect_native_ports_hub_with_roots(&roots, Some("unknown"))
            .active_account_id
            .is_none());
        assert!(!other.join("shortcuts.vdf").exists());
        assert_eq!(std::fs::read(&path).unwrap(), snapshot);

        let grid = path.parent().unwrap().join("grid");
        let custom = grid.join(SteamGridSlot::Hero.filename(managed.appid_u32, "png"));
        std::fs::write(&custom, b"user artwork").unwrap();
        upsert_shortcut_file(&path, &UpsertShortcutParams {
            existing_appid_u32: Some(managed.appid_u32),
            app_name: "Custom title".into(),
            exe: roots.wrapper_path(pid).unwrap().to_string_lossy().into(),
            start_dir: root.to_string_lossy().into(),
            launch_options: Some("--keep".into()),
            allow_overlay: false,
            ..Default::default()
        }).unwrap();
        let customized = std::fs::read(&path).unwrap();
        sync(account).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), customized);
        remove(account).unwrap();
        assert_eq!(std::fs::read(custom).unwrap(), b"user artwork");
        assert_eq!(std::fs::read(&path).unwrap(), original);

        // Same exact path and name, but no LinDeck identity. Upsert by
        // computed AppID must not accidentally adopt this user entry.
        params.exe = roots.wrapper_path(pid).unwrap().to_string_lossy().into();
        upsert_shortcut_file(&path, &params).unwrap();
        let unowned = std::fs::read(&path).unwrap();
        assert!(sync(account).is_err());
        assert!(remove(account).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), unowned);

        // A duplicate ID must be detected before the ordinary VDF view
        // deduplicates it and hides one of the two records.
        let mut doc = parse_binary_vdf(&snapshot).unwrap();
        let BinaryVdfValue::Map(slots) = &mut doc[0].1 else {
            panic!()
        };
        let BinaryVdfValue::Map(fields) = &mut slots[0].1 else {
            panic!()
        };
        fields.iter_mut().find(|(key, _)| key == "appid").unwrap().1 =
            BinaryVdfValue::Int32(managed.appid_u32 as i32);
        let duplicate = serialize_binary_vdf(&doc);
        std::fs::write(&path, &duplicate).unwrap();
        assert!(sync(account).is_err());
        assert!(remove(account).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), duplicate);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replacing_a_downloaded_companion_preserves_custom_files() {
        let (root, roots) = make_temp_roots();
        let dir = roots.game_data_dir(PORT_ID_DEVILUTIONX).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("fonts.mpq");
        let staged = dir.join("staged");
        std::fs::write(&dest, b"my custom font").unwrap();
        std::fs::write(&staged, b"new").unwrap();
        let backup = install_companion_asset(&dir, &staged, &dest).unwrap().unwrap();
        assert_eq!(std::fs::read(backup.join("fonts.mpq")).unwrap(), b"my custom font");
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
        assert!(!staged.exists());
        std::fs::write(&staged, b"new").unwrap();
        assert!(install_companion_asset(&dir, &staged, &dest).unwrap().is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn require_release_size_and_sha256_before_installing_runtime_or_archive() {
        let mut asset = serde_json::json!({
            "size": 3, "browser_download_url": "https://github.com/example/release.zip"
        });
        assert!(DownloadAsset::from_github(&asset).is_err());
        asset["digest"] = Value::String("sha256:".into());
        assert!(DownloadAsset::from_github(&asset).is_err());
        asset["digest"] = Value::String(
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        );
        let release = DownloadAsset::from_github(&asset).unwrap();
        assert!(release.check_metadata(2).is_err());
        let path = std::env::temp_dir().join(format!("lindeck-asset-{}", Uuid::new_v4()));
        std::fs::write(&path, b"abc").unwrap();
        release.verify(&path).unwrap();
        std::fs::write(&path, b"bad").unwrap();
        assert!(release.verify(&path).is_err());
        std::fs::write(&path, b"abcd").unwrap();
        assert!(release.verify(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn sha1_matches_rfc3174_standard_test_vectors() {
        assert_eq!(
            Sha1Hasher::new().finalize_hex(),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        let mut h = Sha1Hasher::new();
        h.update(b"abc");
        assert_eq!(h.finalize_hex(), "a9993e364706816aba3e25717850c26c9cd0d89d");

        let mut h2 = Sha1Hasher::new();
        h2.update(b"abcdbcdecdefdefgefghfghighijhijk");
        h2.update(b"ijkljklmklmnlmnomnopnopq");
        assert_eq!(
            h2.finalize_hex(),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    #[test]
    fn n64_byte_order_detection_and_normalization_roundtrip() {
        let z64 = [0x80u8, 0x37, 0x12, 0x40, 0x11, 0x22, 0x33, 0x44];
        let mut v64 = [0x37u8, 0x80, 0x40, 0x12, 0x22, 0x11, 0x44, 0x33];
        let mut n64 = [0x40u8, 0x12, 0x37, 0x80, 0x44, 0x33, 0x22, 0x11];

        assert_eq!(
            detect_n64_rom_byte_order(&[z64[0], z64[1], z64[2], z64[3]]),
            Some(N64RomByteOrder::Z64)
        );
        assert_eq!(
            detect_n64_rom_byte_order(&[v64[0], v64[1], v64[2], v64[3]]),
            Some(N64RomByteOrder::V64)
        );
        assert_eq!(
            detect_n64_rom_byte_order(&[n64[0], n64[1], n64[2], n64[3]]),
            Some(N64RomByteOrder::N64)
        );

        normalize_n64_rom_chunk(&mut v64, N64RomByteOrder::V64);
        normalize_n64_rom_chunk(&mut n64, N64RomByteOrder::N64);
        assert_eq!(v64, z64);
        assert_eq!(n64, z64);
    }

    #[test]
    fn soh_supported_hashes_contains_all_19_official_versions() {
        assert_eq!(SOH_SUPPORTED_ROM_HASHES.len(), 19);
        assert_eq!(
            lookup_soh_supported_hash("AD69C91157F6705E8AB06C79FE08AAD47BB57BA7"),
            Some(("NTSC 1.0 (US)", true))
        );
        assert_eq!(
            lookup_soh_supported_hash("328a1f1beba30ce5e178f031662019eb32c5f3b5"),
            Some(("PAL 1.0", false))
        );
        assert_eq!(lookup_soh_supported_hash("0000000000000000000000000000000000000000"), None);
    }

    #[test]
    fn soh_preset_json_merges_without_erasing_user_keys() {
        let existing = r#"{
            "CVars": {
                "gSettings": { "CustomUserKey": 42 },
                "gEnhancements": { "FastChests": 1 }
            }
        }"#;
        let merged = merge_soh_preset_json(Some(existing), true, true).unwrap();
        let val: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(val.pointer("/CVars/gSettings/CustomUserKey").and_then(|v| v.as_i64()), Some(42));
        assert_eq!(val.pointer("/CVars/gEnhancements/FastChests").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(val.pointer("/CVars/gSettings/Languages").and_then(|v| v.as_i64()), Some(4));
        assert_eq!(val.pointer("/CVars/gSettings/TitleScreenTranslation").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(val.pointer("/CVars/gSettings/MatchRefreshRate").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(val.pointer("/CVars/gSettings/FreeLook/Enabled").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(val.pointer("/CVars/gSettings/AltAssets").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(val.pointer("/Window/Fullscreen/Enabled").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(val.pointer("/Window/Fullscreen/Width").and_then(|v| v.as_i64()), Some(1280));
        assert_eq!(val.pointer("/Window/Fullscreen/Height").and_then(|v| v.as_i64()), Some(800));
    }

    #[test]
    fn devilutionx_ini_merge_uses_strict_1_0_booleans_and_preserves_other_sections() {
        let existing = "[Audio]\nSound Volume=-500\n\n[Graphics]\nFullscreen=0\nWidth=640\n";
        let merged = merge_devilutionx_ini(Some(existing), true);
        assert!(merged.contains("Sound Volume=-500"));
        assert!(merged.contains("Width=640"));
        assert!(merged.contains("Fullscreen=1"));
        assert!(merged.contains("Upscale=1"));
        assert!(merged.contains("Fit to Screen=1"));
        assert!(merged.contains("[Language]\nCode=zh_CN"));
        assert!(!merged.contains("=true"));
    }

    #[test]
    fn devilutionx_mpq_import_preset_shortcut_grid_and_backup_flow() {
        let (root, roots) = make_temp_roots();
        write_fake_elf_and_wrapper(&roots, PORT_ID_DEVILUTIONX);

        // Prepare valid MPQ files (diabdat + fonts)
        let incoming = root.join("incoming");
        std::fs::create_dir_all(&incoming).unwrap();
        let mut fake_mpq = vec![0u8; 80 * 1024];
        fake_mpq[0..4].copy_from_slice(MPQ_MAGIC);
        let diabdat_src = incoming.join("diabdat.mpq");
        let fonts_src = incoming.join("FONTS.MPQ");
        std::fs::write(&diabdat_src, &fake_mpq).unwrap();
        std::fs::write(&fonts_src, &fake_mpq).unwrap();

        let imp = import_native_port_assets_with_roots(
            &roots,
            PORT_ID_DEVILUTIONX,
            &[
                diabdat_src.to_string_lossy().into_owned(),
                fonts_src.to_string_lossy().into_owned(),
            ],
        )
        .unwrap();
        assert_eq!(imp.imported_files, vec!["DIABDAT.MPQ", "fonts.mpq"]);

        let preset = apply_native_port_preset_with_roots(&roots, PORT_ID_DEVILUTIONX).unwrap();
        assert!(preset.ok);

        // Sync Steam shortcut + offline PNG Grid covers
        let sync = sync_native_port_steam_shortcut_with_roots(
            &roots,
            PORT_ID_DEVILUTIONX,
            Some("12345"),
            false,
        )
        .unwrap();
        assert_eq!(sync.artwork_files_written, 4);

        // Create a dummy save and back it up
        let saves_dir = roots.saves_dir(PORT_ID_DEVILUTIONX).unwrap();
        std::fs::create_dir_all(&saves_dir).unwrap();
        std::fs::write(saves_dir.join("single_0.sv"), b"SAVEDATA").unwrap();
        let bk = backup_native_port_saves_with_roots(&roots, PORT_ID_DEVILUTIONX).unwrap();
        assert_eq!(bk.file_count, 1);
        assert!(Path::new(&bk.backup_path).is_file());

        // Inspect hub reflects full readiness, preset, Steam shortcut + Grid artwork + backup
        let hub = inspect_native_ports_hub_with_roots(&roots, Some("12345"));
        let d1 = hub
            .ports
            .iter()
            .find(|p| p.port_id == PORT_ID_DEVILUTIONX)
            .unwrap();
        assert!(d1.runtime_installed);
        assert!(d1.diablo_full_ready);
        assert!(d1.diablo_fonts_ready);
        assert!(d1.preset_applied);
        assert!(d1.steam_shortcut_present);
        assert!(d1.steam_artwork_synced);
        assert_eq!(d1.save_file_count, 1);
        assert_eq!(d1.backup_count, 1);

        // Remove Steam shortcut cleanly cleans Grid art too
        let rem = remove_native_port_steam_shortcut_with_roots(
            &roots,
            PORT_ID_DEVILUTIONX,
            Some("12345"),
            false,
        )
        .unwrap();
        assert!(rem.ok);
        let hub2 = inspect_native_ports_hub_with_roots(&roots, Some("12345"));
        let d1_after = hub2
            .ports
            .iter()
            .find(|p| p.port_id == PORT_ID_DEVILUTIONX)
            .unwrap();
        assert!(!d1_after.steam_shortcut_present);
        assert!(!d1_after.steam_artwork_synced);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bundled_png_covers_have_valid_png_headers() {
        for bytes in [
            SOH_GRID_PORTRAIT_PNG,
            SOH_GRID_LANDSCAPE_PNG,
            DEVILUTIONX_GRID_PORTRAIT_PNG,
            DEVILUTIONX_GRID_LANDSCAPE_PNG,
        ] {
            assert!(bytes.len() > 1000);
            assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
        }
    }

    #[test]
    fn soh_rom_validator_rejects_bad_size_and_bad_magic() {
        let root = std::env::temp_dir().join(format!("lindeck_rom_chk_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();

        let tiny = root.join("tiny.z64");
        std::fs::write(&tiny, b"\x80\x37\x12\x40abcd").unwrap();
        let res_tiny = validate_soh_rom_file(&tiny).unwrap();
        assert!(!res_tiny.valid);

        let bad_magic = root.join("bad.z64");
        let f = std::fs::File::create(&bad_magic).unwrap();
        f.set_len(32 * 1024 * 1024).unwrap();
        drop(f);
        let res_magic = validate_soh_rom_file(&bad_magic).unwrap();
        assert!(!res_magic.valid);
        assert_eq!(res_magic.byte_order, "unknown");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn games_classifier_recognizes_native_ports_as_native_linux() {
        use crate::core::games::classify_shortcut_recipe;

        let soh_sc = SteamShortcutEntry {
            app_name: SOH_SHORTCUT_NAME.into(),
            exe_unquoted: "/home/deck/.local/share/lindeck/runtimes/native_ports/soh-oot/launch-soh.sh".into(),
            tags: vec!["LinDeck".into(), "NativeLinux".into(), "NativePort".into(), "SoH".into()],
            ..Default::default()
        };
        let (recipe, edition, is_cloud, is_native) = classify_shortcut_recipe(&soh_sc);
        assert_eq!(recipe.as_deref(), Some("native-port-soh-oot"));
        assert_eq!(edition.as_deref(), Some("native-linux"));
        assert!(!is_cloud);
        assert!(is_native);

        let d1_sc = SteamShortcutEntry {
            app_name: DEVILUTIONX_SHORTCUT_NAME.into(),
            exe_unquoted: "/home/deck/.local/share/lindeck/runtimes/native_ports/devilutionx-diablo/launch-devilutionx.sh".into(),
            tags: vec!["LinDeck".into(), "NativeLinux".into(), "NativePort".into(), "DevilutionX".into()],
            ..Default::default()
        };
        let (recipe2, edition2, is_cloud2, is_native2) = classify_shortcut_recipe(&d1_sc);
        assert_eq!(recipe2.as_deref(), Some("native-port-devilutionx"));
        assert_eq!(edition2.as_deref(), Some("native-linux"));
        assert!(!is_cloud2);
        assert!(is_native2);
    }
}
