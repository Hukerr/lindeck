//! Pure-Rust Input Method & Smart Typing Hub ("输入法与远程键盘") Engine.
//!
//! Architecture & Compliance:
//! - Strictly pure Rust: ZERO UI runtime framework imports; ALL external binaries execute via
//!   `crate::core::host_cmd::host_command`; ALL IPC & persisted structs carry `#[serde(default)]`.
//! - Immutable-SteamOS-safe: ZERO writes to `/usr` or rootfs. Manages Flathub `org.fcitx.Fcitx5`
//!   (+ `Addon.Rime` / `Addon.ChineseAddons`), open-source `iDvel/rime-ice` (雾凇拼音, GPL-3.0),
//!   optional `org.cubocore.CoreKeyboard`, Plasma X11/Wayland hooks (`~/.config/plasma-workspace/env/`,
//!   `~/.config/autostart/`, `~/.config/kwinrc`), and Decky `Better Keyboard` linkage strictly under
//!   the user's home/data directories.
//! - Pure-LAN Phone QR Remote Keyboard & Bidirectional Clipboard (`RemoteInputManager`):
//!   - Default OFF: zero sockets and zero threads until explicitly started.
//!   - Ephemeral 256-bit random token checked with constant-time equality (`subtle::ConstantTimeEq`).
//!   - Zero external CDN dependencies: offline QR SVG (`qrcodegen`) + inline mobile keyboard UI with
//!     per-request CSP nonces.
//!   - Clipboard via KDE Klipper D-Bus -> `wl-clipboard` -> `xclip` -> `xsel`.
//!   - Direct X11 auto-paste & keystroke injection via built-in `libX11.so.6` + `libXtst.so.6`
//!     through `python3` ctypes (requires zero extra SteamOS packages), with `xdotool`/`ydotool`
//!     support and graceful clipboard-only fallback on Wayland.

use crate::core::db::Database;
#[cfg(target_os = "linux")]
use crate::core::env::resolve_data_dir;
use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::lan_drop::{detect_lan_ipv4_candidates, generate_qr_svg_path, LanIpCandidate};
#[cfg(target_os = "linux")]
use crate::core::runtime_download::{compute_file_sha256_hex, ct_eq_sha256};
#[cfg(target_os = "linux")]
use crate::core::runtime_download::resolve_runtime_redirect_url;
use crate::core::save_archive::ensure_not_symlink;
use crate::core::steam_vdf::atomic_write_with_backup;
#[cfg(target_os = "linux")]
use crate::core::updater::{concise_curl_stderr, parse_http_redirect_header};
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use uuid::Uuid;

// ==================== Constants ====================

/// SQLite `kv_store` key for persisted LinDeck IME Hub preferences.
pub const IME_CONFIG_KV_KEY: &str = "ime_config_v1";

/// Dual-source LinDeck mirror tag & manifest filename for `iDvel/rime-ice` (GPL-3.0).
pub const IME_ASSETS_TAG: &str = "ime-assets";
pub const IME_ASSETS_MANIFEST_FILE: &str = "ime-assets.json";
pub const IME_MIRROR_GITCODE_REPO: &str = "alltogether/lindeck";
pub const IME_MIRROR_GITHUB_REPO: &str = "Hukerr/lindeck";
pub const RIME_ICE_ASSET_NAME: &str = "rime-ice.zip";
pub const RIME_ICE_UPSTREAM_ZIP_URL: &str =
    "https://github.com/iDvel/rime-ice/archive/refs/heads/main.zip";

/// Flatpak application IDs on Flathub.
pub const FLATPAK_FCITX5_ID: &str = "org.fcitx.Fcitx5";
pub const FLATPAK_FCITX5_RIME_ID: &str = "org.fcitx.Fcitx5.Addon.Rime";
pub const FLATPAK_FCITX5_CHINESE_ID: &str = "org.fcitx.Fcitx5.Addon.ChineseAddons";
pub const FLATPAK_COREKEYBOARD_ID: &str = "org.cubocore.CoreKeyboard";
pub const FLATHUB_REPO_URL: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// Managed file names under `~/.config`.
pub const PLASMA_ENV_SCRIPT_NAME: &str = "lindeck-fcitx5.sh";
pub const SYSTEMD_ENV_CONF_NAME: &str = "90-lindeck-fcitx5.conf";
pub const AUTOSTART_DESKTOP_NAME: &str = "org.fcitx.Fcitx5.desktop";
pub const LINDECK_MANAGED_MARKER: &str = "# Managed by LinDeck IME Hub";
pub const CHROMIUM_IME_BLOCK_BEGIN: &str = "# >>> LinDeck IME Wayland Flags >>>";
pub const CHROMIUM_IME_BLOCK_END: &str = "# <<< LinDeck IME Wayland Flags <<<";
pub const RIME_ICE_META_FILE: &str = ".lindeck-rime-ice.json";
/// Upstream `fcitx5-rime` deploy sub-config URI invoked via `org.fcitx.Fcitx.Controller1.SetConfig`.
pub const FCITX5_RIME_DEPLOY_CONFIG_URI: &str = "fcitx://config/addon/rime/deploy";

/// Bounds for `rime-ice.zip` archive downloads (1 MiB ..= 120 MiB).
pub const MIN_RIME_ICE_ZIP_BYTES: u64 = 1 * 1024 * 1024;
pub const MAX_RIME_ICE_ZIP_BYTES: u64 = 120 * 1024 * 1024;

/// Remote input LAN server limits & timeouts.
const MAX_REMOTE_CONNECTIONS: usize = 8;
const MAX_REMOTE_HEADER_BYTES: usize = 16 * 1024;
const MAX_REMOTE_BODY_BYTES: usize = 64 * 1024;
const MAX_REMOTE_TEXT_CHARS: usize = 8_192;
const REMOTE_HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const REMOTE_BODY_TIMEOUT: Duration = Duration::from_secs(15);
const REMOTE_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const REMOTE_POLL_TIMEOUT: Duration = Duration::from_millis(400);
const MAX_REMOTE_HISTORY: usize = 20;
const STRICT_API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'";

/// Python helper that safely extracts `rime-ice.zip` with Zip-Slip, symlink, and streamed size guards,
/// preserving user's `*.userdb` directories and `installation.yaml`, while clearing stale `build/`.
#[cfg(target_os = "linux")]
const RIME_SAFE_EXTRACT_PY: &str = r#"import os, shutil, stat, sys, zipfile

zip_path, target_dir = sys.argv[1], sys.argv[2]
MAX_ENTRIES = 12000
MAX_UNCOMPRESSED = 250 * 1024 * 1024
PRESERVE_ROOT_NAMES = {"installation.yaml", "user.yaml", "default.custom.yaml", "rime_ice.custom.yaml"}

os.makedirs(target_dir, exist_ok=True)
real_target = os.path.realpath(target_dir)

# Remove stale compiled build directory (non-symlink) so librime cleanly recompiles on Deploy
build_dir = os.path.join(real_target, "build")
if os.path.isdir(build_dir) and not os.path.islink(build_dir):
    shutil.rmtree(build_dir, ignore_errors=True)

with zipfile.ZipFile(zip_path, "r") as zf:
    infos = zf.infolist()
    if len(infos) > MAX_ENTRIES:
        raise SystemExit(f"Archive has too many entries: {len(infos)}")

    # Detect optional single top-level wrapper folder (e.g., rime-ice-main/)
    top_dirs = set()
    all_have_slash = True
    for info in infos:
        name = info.filename.replace("\\", "/")
        if not name or name.startswith("/") or name.startswith("../") or "/../" in name or name == "..":
            raise SystemExit(f"Unsafe archive entry path: {name}")
        parts = [p for p in name.split("/") if p]
        if not parts:
            continue
        top_dirs.add(parts[0])
        if len(parts) == 1 and not info.is_dir():
            all_have_slash = False

    strip_prefix = ""
    if len(top_dirs) == 1 and all_have_slash:
        only = next(iter(top_dirs))
        strip_prefix = only + "/"

    actual_bytes = 0
    extracted = 0
    has_schema = False

    for info in infos:
        # Reject symlinks stored inside zip
        unix_mode = (info.external_attr >> 16) & 0o170000
        if unix_mode == stat.S_IFLNK:
            continue
        raw_name = info.filename.replace("\\", "/")
        if strip_prefix and raw_name.startswith(strip_prefix):
            rel = raw_name[len(strip_prefix):]
        else:
            rel = raw_name
        rel = rel.lstrip("/")
        if not rel or rel.endswith("/"):
            continue
        parts = [p for p in rel.split("/") if p]
        if not parts or any(p in (".", "..") for p in parts):
            raise SystemExit(f"Unsafe relative path: {rel}")
        # Skip repository metadata/docs not needed by Rime runtime
        if parts[0] in (".git", ".github", "others", "build"):
            continue
        if parts[0].endswith(".userdb") or parts[0] in PRESERVE_ROOT_NAMES:
            continue

        # Check intermediate directories for symlinks before creating or writing
        cur = real_target
        for seg in parts[:-1]:
            cur = os.path.join(cur, seg)
            if os.path.islink(cur):
                raise SystemExit(f"Refusing symlink directory in path: {cur}")
            os.makedirs(cur, exist_ok=True)

        dest = os.path.realpath(os.path.join(real_target, *parts))
        if not (dest == real_target or dest.startswith(real_target + os.sep)):
            raise SystemExit(f"Path escape detected: {rel}")
        if os.path.islink(dest):
            raise SystemExit(f"Refusing to overwrite symlink: {dest}")

        with zf.open(info, "r") as src, open(dest, "wb") as dst:
            while True:
                chunk = src.read(65536)
                if not chunk:
                    break
                actual_bytes += len(chunk)
                if actual_bytes > MAX_UNCOMPRESSED:
                    raise SystemExit("Archive exceeds maximum safe uncompressed size")
                dst.write(chunk)
        extracted += 1
        if rel == "rime_ice.schema.yaml":
            has_schema = True

    if not has_schema:
        raise SystemExit("Archive does not contain rime_ice.schema.yaml")

print(f"OK:{extracted}")
"#;

/// Zero-dependency X11 XTest keystroke injector using SteamOS's built-in `libX11.so.6` & `libXtst.so.6`.
/// Always releases pressed modifiers inside `finally` so no key can ever get stuck.
#[cfg(target_os = "linux")]
const X11_XTEST_KEY_PY: &str = r#"import ctypes, sys, time

action = sys.argv[1] if len(sys.argv) > 1 else ""

try:
    x11 = ctypes.CDLL("libX11.so.6")
    xtst = ctypes.CDLL("libXtst.so.6")
except OSError as e:
    sys.stderr.write(f"missing_x11_libs:{e}\n")
    sys.exit(2)

x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
x11.XCloseDisplay.restype = ctypes.c_int
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XKeysymToKeycode.restype = ctypes.c_uint
x11.XFlush.argtypes = [ctypes.c_void_p]
x11.XFlush.restype = ctypes.c_int
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XSync.restype = ctypes.c_int

xtst.XTestQueryExtension.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(ctypes.c_int),
    ctypes.POINTER(ctypes.c_int),
    ctypes.POINTER(ctypes.c_int),
    ctypes.POINTER(ctypes.c_int),
]
xtst.XTestQueryExtension.restype = ctypes.c_int
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeKeyEvent.restype = ctypes.c_int

dpy = x11.XOpenDisplay(None)
if not dpy:
    sys.stderr.write("cannot_open_display\n")
    sys.exit(3)

try:
    ev, err, maj, mn = ctypes.c_int(), ctypes.c_int(), ctypes.c_int(), ctypes.c_int()
    if not xtst.XTestQueryExtension(dpy, ctypes.byref(ev), ctypes.byref(err), ctypes.byref(maj), ctypes.byref(mn)):
        sys.stderr.write("xtest_unavailable\n")
        sys.exit(4)

    if action == "--probe":
        print("ok")
        sys.exit(0)

    XK_CTRL_L = 0xFFE3
    XK_SHIFT_L = 0xFFE1
    XK_RETURN = 0xFF0D
    XK_BACKSPACE = 0xFF08
    XK_TAB = 0xFF09
    XK_ESCAPE = 0xFF1B
    XK_SPACE = 0x0020
    XK_DELETE = 0xFFFF
    XK_HOME = 0xFF50
    XK_END = 0xFF57
    XK_LEFT = 0xFF51
    XK_UP = 0xFF52
    XK_RIGHT = 0xFF53
    XK_DOWN = 0xFF54
    XK_A = 0x0061
    XK_C = 0x0063
    XK_V = 0x0076
    XK_X = 0x0078
    XK_Y = 0x0079
    XK_Z = 0x007A

    COMBOS = {
        "enter": ([], XK_RETURN),
        "backspace": ([], XK_BACKSPACE),
        "tab": ([], XK_TAB),
        "escape": ([], XK_ESCAPE),
        "space": ([], XK_SPACE),
        "delete": ([], XK_DELETE),
        "home": ([], XK_HOME),
        "end": ([], XK_END),
        "up": ([], XK_UP),
        "down": ([], XK_DOWN),
        "left": ([], XK_LEFT),
        "right": ([], XK_RIGHT),
        "ctrl_a": ([XK_CTRL_L], XK_A),
        "ctrl_c": ([XK_CTRL_L], XK_C),
        "ctrl_shift_c": ([XK_CTRL_L, XK_SHIFT_L], XK_C),
        "ctrl_v": ([XK_CTRL_L], XK_V),
        "ctrl_shift_v": ([XK_CTRL_L, XK_SHIFT_L], XK_V),
        "ctrl_x": ([XK_CTRL_L], XK_X),
        "ctrl_y": ([XK_CTRL_L], XK_Y),
        "ctrl_z": ([XK_CTRL_L], XK_Z),
        "shift_toggle": ([], XK_SHIFT_L),
    }

    if action not in COMBOS:
        sys.stderr.write(f"unsupported_key:{action}\n")
        sys.exit(5)

    mods, key_sym = COMBOS[action]
    mod_codes = [x11.XKeysymToKeycode(dpy, m) for m in mods]
    key_code = x11.XKeysymToKeycode(dpy, key_sym)
    if key_code == 0 or any(c == 0 for c in mod_codes):
        sys.stderr.write("keycode_lookup_failed\n")
        sys.exit(6)

    pressed_mods = []
    try:
        for mc in mod_codes:
            xtst.XTestFakeKeyEvent(dpy, mc, 1, 0)
            pressed_mods.append(mc)
        if pressed_mods:
            x11.XFlush(dpy)
            time.sleep(0.015)

        xtst.XTestFakeKeyEvent(dpy, key_code, 1, 0)
        x11.XFlush(dpy)
        time.sleep(0.018)
        xtst.XTestFakeKeyEvent(dpy, key_code, 0, 0)
        x11.XFlush(dpy)
        if pressed_mods:
            time.sleep(0.015)
    finally:
        for mc in reversed(pressed_mods):
            xtst.XTestFakeKeyEvent(dpy, mc, 0, 0)
        x11.XSync(dpy, 0)
finally:
    x11.XCloseDisplay(dpy)
"#;

// ==================== Public Data Models ====================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ImeUserConfig {
    /// Primary Chinese IME engine: `"rime_ice"` (雾凇拼音) | `"pinyin"` (Fcitx5 中文拼音).
    pub engine: String,
    /// Left Shift key switching behavior: `"commit_code"` | `"commit_text"` | `"disabled"`.
    pub shift_toggle_mode: String,
    /// Candidate items per page (5, 7, or 9).
    pub candidate_page_size: u8,
    /// Prefer Traditional Chinese output (default `false` -> Simplified Chinese).
    pub traditional_chinese: bool,
    /// Enable Cloud Pinyin for ChineseAddons (default `false` for privacy/offline speed).
    pub enable_cloud_pinyin: bool,
    /// Vertical candidate list vs horizontal (default `false` -> horizontal for Steam Deck wide screen).
    pub vertical_candidates: bool,
    /// Candidate popup font size in pt (10..=20, default 13 for Steam Deck 1280x800).
    pub font_size: u8,
    /// Default terminal paste mode (`Ctrl+Shift+V`) on Phone QR Remote Keyboard.
    pub auto_paste_terminal_mode: bool,
    /// Manage user-level Chromium / Electron Wayland IME flags (`--enable-wayland-ime`).
    pub chromium_wayland_ime_flags: bool,
}

impl Default for ImeUserConfig {
    fn default() -> Self {
        Self {
            engine: "rime_ice".into(),
            shift_toggle_mode: "commit_code".into(),
            candidate_page_size: 7,
            traditional_chinese: false,
            enable_cloud_pinyin: false,
            vertical_candidates: false,
            font_size: 13,
            auto_paste_terminal_mode: false,
            chromium_wayland_ime_flags: false,
        }
    }
}

impl ImeUserConfig {
    pub fn normalized(&self) -> Self {
        let engine = match self.engine.trim() {
            "pinyin" => "pinyin".to_string(),
            _ => "rime_ice".to_string(),
        };
        let shift_toggle_mode = match self.shift_toggle_mode.trim() {
            "commit_text" => "commit_text".to_string(),
            "disabled" => "disabled".to_string(),
            _ => "commit_code".to_string(),
        };
        let candidate_page_size = match self.candidate_page_size {
            5 => 5,
            9 => 9,
            _ => 7,
        };
        let font_size = self.font_size.clamp(10, 20);
        Self {
            engine,
            shift_toggle_mode,
            candidate_page_size,
            traditional_chinese: self.traditional_chinese,
            enable_cloud_pinyin: self.enable_cloud_pinyin,
            vertical_candidates: self.vertical_candidates,
            font_size,
            auto_paste_terminal_mode: self.auto_paste_terminal_mode,
            chromium_wayland_ime_flags: self.chromium_wayland_ime_flags,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImeDiagnosticItem {
    pub id: String,
    /// `"ok"` | `"warn"` | `"info"`
    pub severity: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImeTaskProgress {
    pub active: bool,
    pub task_id: String,
    pub stage: String,
    pub percent: f64,
    pub message: String,
    pub error: Option<String>,
    pub completed: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct RemoteInputHistoryItem {
    pub preview: String,
    pub mode: String,
    pub injected: bool,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct RemoteInputStatus {
    pub running: bool,
    pub port: u16,
    pub selected_ip: Option<String>,
    pub url: Option<String>,
    pub qr_size: usize,
    pub qr_svg_path: String,
    pub available_ips: Vec<LanIpCandidate>,
    pub clipboard_backend: String,
    pub key_injection_backend: String,
    pub key_injection_available: bool,
    pub sent_count: usize,
    pub recent_items: Vec<RemoteInputHistoryItem>,
    pub last_client_seen_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImeHubOverview {
    pub session_type: String,
    pub is_wayland: bool,
    pub is_steamos: bool,
    pub steamos_immutable: bool,
    pub flatpak_available: bool,
    pub flathub_scope: Option<String>,
    pub flathub_url: Option<String>,
    pub fcitx5_flatpak_installed: bool,
    pub fcitx5_flatpak_scope: Option<String>,
    pub fcitx5_native_installed: bool,
    pub fcitx5_rime_addon_installed: bool,
    pub fcitx5_chinese_addons_installed: bool,
    pub rime_ice_installed: bool,
    pub rime_ice_deployed: bool,
    pub rime_ice_version: Option<String>,
    pub fcitx5_running: bool,
    pub fcitx5_state_label: String,
    pub env_hook_configured: bool,
    pub env_hook_mode: String,
    pub systemd_env_configured: bool,
    pub autostart_configured: bool,
    pub kwin_wayland_ime_configured: bool,
    pub wayland_autostart_conflict: bool,
    pub chromium_wayland_ime_configured: bool,
    pub chromium_wayland_ime_targets: Vec<String>,
    pub corekeyboard_installed: bool,
    pub clipboard_backend: String,
    pub key_injection_backend: String,
    pub key_injection_available: bool,
    pub decky_installed: bool,
    pub better_keyboard_installed: bool,
    pub needs_relogin_hint: bool,
    pub config: ImeUserConfig,
    pub diagnostics: Vec<ImeDiagnosticItem>,
    pub task: ImeTaskProgress,
    pub remote: RemoteInputStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImeSetupRequest {
    /// `"rime_ice"` | `"pinyin"` | `"both"`
    pub engine: String,
    pub shift_toggle_mode: Option<String>,
    pub install_corekeyboard: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ImeActionResult {
    pub ok: bool,
    pub message: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct RimeIceMeta {
    version: String,
    source: String,
    sha256: Option<String>,
    installed_at: String,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct ImeAssetsManifest {
    schema_version: u32,
    rime_ice_version: String,
    rime_ice_commit: Option<String>,
    asset_name: String,
    sha256: String,
    size_bytes: u64,
    download_url_gitcode: Option<String>,
    download_url_github: Option<String>,
}

// ==================== Global Background Task Progress ====================

fn task_state() -> &'static Mutex<ImeTaskProgress> {
    static STATE: OnceLock<Mutex<ImeTaskProgress>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ImeTaskProgress::default()))
}

pub fn get_ime_task_progress() -> ImeTaskProgress {
    task_state().lock().clone()
}

fn set_task_progress(
    active: bool,
    task_id: &str,
    stage: &str,
    percent: f64,
    message: impl Into<String>,
    error: Option<String>,
    completed: bool,
) {
    let mut guard = task_state().lock();
    *guard = ImeTaskProgress {
        active,
        task_id: task_id.to_string(),
        stage: stage.to_string(),
        percent: percent.clamp(0.0, 100.0),
        message: message.into(),
        error,
        completed,
        updated_at: Utc::now().to_rfc3339(),
    };
}

// ==================== Config Persistence ====================

pub fn load_ime_config(db: &Database) -> ImeUserConfig {
    db.get_kv::<ImeUserConfig>(IME_CONFIG_KV_KEY)
        .unwrap_or_default()
        .normalized()
}

pub fn save_ime_config(db: &Database, cfg: &ImeUserConfig) -> CoreResult<ImeUserConfig> {
    let normalized = cfg.normalized();
    db.set_kv(IME_CONFIG_KV_KEY, &normalized)?;
    Ok(normalized)
}

// ==================== Pure Config & Script Generators ====================

/// Generate `~/.config/plasma-workspace/env/lindeck-fcitx5.sh` cleanly tailored for X11 vs Wayland.
pub fn build_plasma_env_script(is_wayland: bool) -> String {
    if is_wayland {
        format!(
            "#!/usr/bin/env sh\n\
             {marker}\n\
             # Session mode: wayland (Plasma 6 Wayland native text-input-v3 + XWayland XIM)\n\
             export XMODIFIERS='@im=fcitx'\n\
             export QT_IM_MODULES='wayland;fcitx;ibus'\n\
             export SDL_IM_MODULE='fcitx'\n\
             export GLFW_IM_MODULE='ibus'\n",
            marker = LINDECK_MANAGED_MARKER
        )
    } else {
        format!(
            "#!/usr/bin/env sh\n\
             {marker}\n\
             # Session mode: x11 (KDE Plasma X11 full IM module routing)\n\
             export GTK_IM_MODULE='fcitx'\n\
             export QT_IM_MODULE='fcitx'\n\
             export XMODIFIERS='@im=fcitx'\n\
             export XIM='fcitx'\n\
             export INPUT_METHOD='fcitx'\n\
             export SDL_IM_MODULE='fcitx'\n\
             export GLFW_IM_MODULE='ibus'\n",
            marker = LINDECK_MANAGED_MARKER
        )
    }
}

/// Generate `~/.config/environment.d/90-lindeck-fcitx5.conf` so `systemd --user` and
/// D-Bus-activated Flatpak apps on Plasma 6 also inherit the session-matched IM environment.
pub fn build_systemd_environment_d_conf(is_wayland: bool) -> String {
    if is_wayland {
        format!(
            "{marker}\n\
             # Session mode: wayland\n\
             XMODIFIERS=@im=fcitx\n\
             QT_IM_MODULES=wayland;fcitx;ibus\n\
             SDL_IM_MODULE=fcitx\n\
             GLFW_IM_MODULE=ibus\n",
            marker = LINDECK_MANAGED_MARKER
        )
    } else {
        format!(
            "{marker}\n\
             # Session mode: x11\n\
             GTK_IM_MODULE=fcitx\n\
             QT_IM_MODULE=fcitx\n\
             XMODIFIERS=@im=fcitx\n\
             XIM=fcitx\n\
             INPUT_METHOD=fcitx\n\
             SDL_IM_MODULE=fcitx\n\
             GLFW_IM_MODULE=ibus\n",
            marker = LINDECK_MANAGED_MARKER
        )
    }
}

/// Inspect an existing `lindeck-fcitx5.sh` to detect whether it targets `"wayland"`, `"x11"`, or `"none"`.
pub fn detect_env_script_mode(content: &str) -> String {
    if content.contains("Session mode: wayland") {
        "wayland".into()
    } else if content.contains("GTK_IM_MODULE") || content.contains("Session mode: x11") {
        "x11".into()
    } else if content.contains("XMODIFIERS") {
        "wayland".into()
    } else {
        "none".into()
    }
}

/// Generate `~/.config/autostart/org.fcitx.Fcitx5.desktop` for X11 sessions (Flatpak or native Fcitx5).
/// Note: on KDE Plasma 6 Wayland, KWin launches Fcitx5 directly via `kwinrc [Wayland] InputMethod`,
/// so an autostart entry MUST NOT be installed on Wayland (to avoid dual-instance socket races).
pub fn build_fcitx5_autostart_desktop(use_flatpak: bool) -> String {
    let exec_line = if use_flatpak {
        "flatpak run org.fcitx.Fcitx5 -d"
    } else {
        "fcitx5 -d"
    };
    format!(
        "{marker}\n\
         [Desktop Entry]\n\
         Type=Application\n\
         Name=Fcitx 5 (LinDeck)\n\
         GenericName=Input Method\n\
         Comment=Start Fcitx 5 Chinese Input Method\n\
         Exec={exec_line}\n\
         Icon=org.fcitx.Fcitx5\n\
         Terminal=false\n\
         Categories=System;Utility;\n\
         X-GNOME-Autostart-enabled=true\n\
         X-KDE-autostart-after=panel\n",
        marker = LINDECK_MANAGED_MARKER,
        exec_line = exec_line
    )
}

/// Generate Fcitx5 `profile` linking English `keyboard-us` with the chosen Chinese engine(s).
pub fn build_fcitx5_profile(
    cfg: &ImeUserConfig,
    has_rime: bool,
    has_chinese_addons: bool,
) -> String {
    let cfg = cfg.normalized();
    let primary_im = match cfg.engine.as_str() {
        "pinyin" if has_chinese_addons => "pinyin",
        "rime_ice" if has_rime => "rime",
        _ if has_rime => "rime",
        _ if has_chinese_addons => "pinyin",
        _ => "keyboard-us",
    };

    let mut items: Vec<&str> = vec!["keyboard-us"];
    if primary_im != "keyboard-us" {
        items.push(primary_im);
    }
    if has_rime && !items.contains(&"rime") {
        items.push("rime");
    }
    if has_chinese_addons && !items.contains(&"pinyin") {
        items.push("pinyin");
    }

    let mut out = String::new();
    out.push_str("[Groups/0]\n");
    out.push_str("# Group Name\n");
    out.push_str("Name=Default\n");
    out.push_str("# Layout\n");
    out.push_str("Default Layout=us\n");
    out.push_str("# Default Input Method\n");
    out.push_str(&format!("DefaultIM={primary_im}\n\n"));

    for (idx, item) in items.iter().enumerate() {
        out.push_str(&format!("[Groups/0/Items/{idx}]\n"));
        out.push_str("# Name\n");
        out.push_str(&format!("Name={item}\n"));
        out.push_str("# Layout\n");
        out.push_str("Layout=\n\n");
    }

    out.push_str("[GroupOrder]\n0=Default\n");
    out
}

/// Generate Fcitx5 global `config`.
///
/// Key UX guarantees:
/// - When `engine == "rime_ice"`, Rime itself handles `Shift_L` (`commit_code` / `commit_text`),
///   so we MUST explicitly emit `AltTriggerKeys=` under `[Hotkey]` (otherwise upstream Fcitx5
///   resets missing `Hotkey/AltTriggerKeys` back to its compiled default `Shift_L`!), AND set
///   `ActiveByDefault=True` when Left Shift switching is enabled so single-tapping Left Shift
///   works immediately in new windows (without needing `Ctrl+Space` first), while password fields
///   remain protected via `AllowInputMethodForPassword=False`.
/// - When `engine == "pinyin"` and `shift_toggle_mode != "disabled"`, `[Hotkey/AltTriggerKeys]`
///   binds `0=Shift_L` for instant single-tap Left Shift Chinese/English switching.
/// - `EnumerateForwardKeys` uses `Control+Alt+space` instead of `Control+Shift_L` so Konsole's
///   `Ctrl+Shift+V` / `Ctrl+Shift+C` shortcuts are never intercepted.
pub fn build_fcitx5_global_config(cfg: &ImeUserConfig, active_engine_is_rime: bool) -> String {
    let cfg = cfg.normalized();
    let bind_global_shift = !active_engine_is_rime && cfg.shift_toggle_mode != "disabled";
    let active_by_default = active_engine_is_rime && cfg.shift_toggle_mode != "disabled";

    let mut out = String::new();
    out.push_str("[Hotkey]\n");
    out.push_str("EnumerateWithTriggerKeys=True\n");
    if !bind_global_shift {
        // Explicit empty KeyList prevents Fcitx5 from resetting AltTriggerKeys to compiled default Shift_L
        out.push_str("AltTriggerKeys=\n");
    }
    out.push_str("EnumerateSkipFirst=False\n");
    out.push_str("ModifierOnlyKeyTimeout=250\n\n");

    out.push_str("[Hotkey/TriggerKeys]\n");
    out.push_str("0=Control+space\n\n");

    if bind_global_shift {
        out.push_str("[Hotkey/AltTriggerKeys]\n");
        out.push_str("0=Shift_L\n\n");
    }

    out.push_str("[Hotkey/EnumerateForwardKeys]\n");
    out.push_str("0=Control+Alt+space\n\n");

    out.push_str("[Hotkey/PrevPage]\n");
    out.push_str("0=Up\n1=minus\n2=Page_Up\n\n");

    out.push_str("[Hotkey/NextPage]\n");
    out.push_str("0=Down\n1=equal\n2=Page_Down\n\n");

    out.push_str("[Behavior]\n");
    out.push_str(&format!(
        "ActiveByDefault={}\n",
        if active_by_default { "True" } else { "False" }
    ));
    out.push_str("resetStateWhenFocusIn=No\n");
    out.push_str("ShareInputState=No\n");
    out.push_str("PreeditEnabledByDefault=True\n");
    out.push_str("ShowInputMethodInformation=True\n");
    out.push_str("showInputMethodInformationWhenFocusIn=False\n");
    out.push_str("CompactInputMethodInformation=True\n");
    out.push_str("ShowFirstInputMethodInformation=True\n");
    out.push_str(&format!("DefaultPageSize={}\n", cfg.candidate_page_size));
    out.push_str("OverrideXkbOption=False\n");
    out.push_str("PreloadInputMethod=True\n");
    out.push_str("AllowInputMethodForPassword=False\n");
    out
}

/// Preserve user options, particularly Behavior/EnabledAddons and DisabledAddons.
/// Fcitx writes a populated hotkey list as a section but an empty one as
/// a scalar. Replace both forms so changing engines cannot revive old keys.
fn merge_fcitx5_global_config(existing: &str, generated: &str) -> String {
    let mut blocks: Vec<(&str, Vec<&str>)> = vec![("", Vec::new())];
    for block in generated.trim_end().split("\n\n") {
        let mut lines = block.lines();
        let header = lines.next().unwrap();
        blocks.push((header, lines.collect()));
    }
    let managed_lengths: Vec<_> = blocks.iter().map(|(_, body)| body.len()).collect();
    let owned = managed_lengths.len();
    let mut current = Some(0);
    for line in existing.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let index = blocks[..owned]
                .iter()
                .position(|(name, _)| *name == trimmed);
            current = if matches!(trimmed, "[Hotkey]" | "[Behavior]") {
                index
            } else if index.is_some() || trimmed == "[Hotkey/AltTriggerKeys]" {
                None // Always replace the entire numbered list, including stale tail entries.
            } else {
                blocks.push((line, Vec::new()));
                Some(blocks.len() - 1)
            };
            continue;
        }
        let Some(i) = current else { continue };
        if i > 0 && i < owned {
            if let Some((key, _)) = trimmed.split_once('=') {
                let key = key.trim();
                let (header, body) = &blocks[i];
                let managed_list = *header == "[Hotkey]"
                    && blocks[..owned].iter().any(|(h, _)| {
                        h.strip_prefix("[Hotkey/").and_then(|s| s.strip_suffix(']')) == Some(key)
                    });
                if managed_list
                    || body[..managed_lengths[i]].iter().any(|l| {
                        l.split_once('=')
                            .is_some_and(|(k, _)| k.eq_ignore_ascii_case(key))
                    })
                {
                    continue;
                }
            }
        }
        blocks[i].1.push(line);
    }
    let mut output = Vec::new();
    for (header, mut body) in blocks {
        while body.last().is_some_and(|l| l.trim().is_empty()) {
            body.pop();
        }
        if !header.is_empty() {
            if !output.is_empty() {
                output.push("");
            }
            output.push(header);
        }
        output.extend(body);
    }
    output.push("");
    output.join("\n")
}

/// Generate Fcitx5 `conf/rime.conf` using real upstream `fcitx5-rime` option keys:
/// - `PreeditMode=Composing text` renders inline pinyin preedit inside applications
/// - `InputState=No` isolates Chinese/English state per input window instead of global `All`
/// - `PreeditCursorPositionAtBeginning=True` pins candidate popup placement to eliminate jitter
pub fn build_fcitx5_rime_addon_config() -> String {
    "PreeditMode=Composing text\n\
     InputState=No\n\
     PreeditCursorPositionAtBeginning=True\n"
        .to_string()
}

/// Build `dbus-send` arguments for upstream `fcitx5-rime` deploy (`Controller1.SetConfig`).
pub fn build_rime_deploy_dbus_send_args() -> Vec<&'static str> {
    vec![
        "--session",
        "--type=method_call",
        "--print-reply",
        "--dest=org.fcitx.Fcitx5",
        "/controller",
        "org.fcitx.Fcitx.Controller1.SetConfig",
        "string:fcitx://config/addon/rime/deploy",
        "variant:string:",
    ]
}

/// Build `busctl` fallback arguments for upstream `fcitx5-rime` deploy (`Controller1.SetConfig`).
pub fn build_rime_deploy_busctl_args() -> Vec<&'static str> {
    vec![
        "--user",
        "call",
        "org.fcitx.Fcitx5",
        "/controller",
        "org.fcitx.Fcitx.Controller1",
        "SetConfig",
        "sv",
        FCITX5_RIME_DEPLOY_CONFIG_URI,
        "s",
        "",
    ]
}

/// Generate Fcitx5 `conf/classicui.conf` tuned for Steam Deck 1280×800 readability.
pub fn build_fcitx5_classicui_config(cfg: &ImeUserConfig) -> String {
    let cfg = cfg.normalized();
    let vert = if cfg.vertical_candidates {
        "True"
    } else {
        "False"
    };
    let menu_size = cfg.font_size.saturating_sub(1).max(10);
    format!(
        "Vertical Candidate List={vert}\n\
         WheelForPaging=True\n\
         Font=\"Noto Sans CJK SC {fs}\"\n\
         MenuFont=\"Noto Sans CJK SC {menu_size}\"\n\
         TrayFont=\"Noto Sans CJK SC Bold 10\"\n\
         TrayOutlineColor=#000000\n\
         TrayTextColor=#ffffff\n\
         PreferTextIcon=False\n\
         ShowLayoutNameInIcon=True\n\
         UseInputMethodLanguageToDisplayText=True\n\
         Theme=default-dark\n\
         DarkTheme=default-dark\n\
         UseDarkTheme=True\n\
         FollowSystemAccentColor=True\n\
         ForceWaylandDPI=0\n\
         EnableFractionalScale=True\n",
        vert = vert,
        fs = cfg.font_size,
        menu_size = menu_size
    )
}

/// Generate Fcitx5 `conf/pinyin.conf` for `ChineseAddons`.
pub fn build_fcitx5_pinyin_config(cfg: &ImeUserConfig) -> String {
    let cfg = cfg.normalized();
    let cloud = if cfg.enable_cloud_pinyin {
        "True"
    } else {
        "False"
    };
    format!(
        "ShuangpinProfile=Ziranma\n\
         ShowShuangpinMode=True\n\
         PageSize={page}\n\
         SpellEnabled=True\n\
         SymbolsEnabled=True\n\
         ChaiziEnabled=True\n\
         ExtBEnabled=True\n\
         CloudPinyinEnabled={cloud}\n\
         CloudPinyinIndex=2\n\
         PreeditInApplication=True\n\
         PinyinInPreedit=False\n\
         Prediction=True\n\
         PredictionSize=10\n\
         SwitchInputMethodBehavior=Commit current preedit\n",
        page = cfg.candidate_page_size,
        cloud = cloud
    )
}

/// Generate Fcitx5 `conf/chttrans.conf` for Simplified/Traditional toggle in ChineseAddons.
pub fn build_fcitx5_chttrans_config(cfg: &ImeUserConfig) -> String {
    let enabled = if cfg.traditional_chinese {
        "True"
    } else {
        "False"
    };
    format!(
        "Engine=OpenCC\n\
         OpenCCS2TProfile=default\n\
         OpenCCT2SProfile=default\n\
         Enabled={enabled}\n"
    )
}

/// Generate Rime `default.custom.yaml` configuring 雾凇拼音 (`rime_ice`), Left Shift toggle, and page size.
pub fn build_rime_default_custom_yaml(cfg: &ImeUserConfig) -> String {
    let cfg = cfg.normalized();
    let shift_action = match cfg.shift_toggle_mode.as_str() {
        "commit_text" => "commit_text",
        "disabled" => "noop",
        _ => "commit_code",
    };
    format!(
        "{marker}\n\
         patch:\n\
         \x20\x20schema_list:\n\
         \x20\x20\x20\x20- schema: rime_ice\n\
         \x20\x20menu/page_size: {page}\n\
         \x20\x20ascii_composer:\n\
         \x20\x20\x20\x20good_old_caps_lock: true\n\
         \x20\x20\x20\x20switch_key:\n\
         \x20\x20\x20\x20\x20\x20Shift_L: {shift}\n\
         \x20\x20\x20\x20\x20\x20Shift_R: noop\n\
         \x20\x20\x20\x20\x20\x20Control_L: noop\n\
         \x20\x20\x20\x20\x20\x20Control_R: noop\n\
         \x20\x20\x20\x20\x20\x20Caps_Lock: clear\n",
        marker = LINDECK_MANAGED_MARKER,
        page = cfg.candidate_page_size,
        shift = shift_action
    )
}

/// Locate the 0-based index of a named entry (e.g., `"traditionalization"`) inside the top-level
/// `switches:` YAML sequence of `rime_ice.schema.yaml`, so `rime_ice.custom.yaml` never breaks if
/// upstream reorders `switches`.
pub fn find_rime_switch_index(schema_yaml: &str, switch_name: &str) -> Option<usize> {
    let mut in_switches = false;
    let mut item_indent: Option<usize> = None;
    let mut current_idx: Option<usize> = None;

    for raw_line in schema_yaml.lines() {
        let no_comment = raw_line.split('#').next().unwrap_or("");
        let trimmed = no_comment.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = no_comment.len() - no_comment.trim_start().len();

        if !in_switches {
            if indent == 0 && trimmed == "switches:" {
                in_switches = true;
            }
            continue;
        }

        // Left the top-level `switches:` block
        if indent == 0 && !trimmed.starts_with('-') {
            break;
        }

        if let Some(after_dash) = trimmed.strip_prefix('-') {
            let expected = *item_indent.get_or_insert(indent);
            if indent == expected {
                let next_idx = current_idx.map(|i| i + 1).unwrap_or(0);
                current_idx = Some(next_idx);
                let rest = after_dash.trim();
                if let Some(val) = rest.strip_prefix("name:") {
                    let clean = val.trim().trim_matches(|c| c == '\'' || c == '"');
                    if clean == switch_name {
                        return Some(next_idx);
                    }
                }
            }
        } else if let Some(idx) = current_idx {
            if let Some(val) = trimmed.strip_prefix("name:") {
                let clean = val.trim().trim_matches(|c| c == '\'' || c == '"');
                if clean == switch_name {
                    return Some(idx);
                }
            }
        }
    }
    None
}

/// Generate Rime `rime_ice.custom.yaml` targeting the resolved `traditionalization` switch index.
pub fn build_rime_ice_custom_yaml_with_index(cfg: &ImeUserConfig, trad_index: usize) -> String {
    let trad_reset = if cfg.traditional_chinese { 1 } else { 0 };
    format!(
        "{marker}\n\
         patch:\n\
         \x20\x20\"switches/@{trad_index}/reset\": {trad_reset}\n",
        marker = LINDECK_MANAGED_MARKER,
        trad_index = trad_index,
        trad_reset = trad_reset
    )
}

/// Generate Rime `rime_ice.custom.yaml` (fallback index 2 matching default `iDvel/rime-ice`).
pub fn build_rime_ice_custom_yaml(cfg: &ImeUserConfig) -> String {
    build_rime_ice_custom_yaml_with_index(cfg, 2)
}

/// Check if a Chromium/Electron `*-flags.conf` file contains the LinDeck Wayland IME block.
pub fn has_chromium_ime_flags_block(content: &str) -> bool {
    content.contains(CHROMIUM_IME_BLOCK_BEGIN) && content.contains("--enable-wayland-ime")
}

/// Add or cleanly strip the LinDeck Wayland IME flags block from a Chromium/Electron `*-flags.conf`
/// file while preserving all user-authored flags outside the managed delimiters.
pub fn patch_chromium_ime_flags_block(existing: &str, enable: bool) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed == CHROMIUM_IME_BLOCK_BEGIN {
            skipping = true;
            continue;
        }
        if trimmed == CHROMIUM_IME_BLOCK_END {
            skipping = false;
            continue;
        }
        if !skipping {
            kept.push(line);
        }
    }

    while kept.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        kept.pop();
    }

    if enable {
        if !kept.is_empty() {
            kept.push("");
        }
        kept.push(CHROMIUM_IME_BLOCK_BEGIN);
        kept.push("--ozone-platform-hint=auto");
        kept.push("--enable-wayland-ime");
        kept.push("--wayland-text-input-version=3");
        kept.push(CHROMIUM_IME_BLOCK_END);
    }

    if kept.is_empty() {
        String::new()
    } else {
        let mut out = kept.join("\n");
        out.push('\n');
        out
    }
}

/// Strict HTTPS-443 allowlist validator for `rime-ice` downloads & redirects.
/// Rejects control chars, whitespace, non-HTTPS schemes, `@` userinfo spoofs, query/fragment
/// authority spoofs, non-443 ports, and any host outside `allowed_hosts`.
pub fn validate_ime_download_url(url: &str, allowed_hosts: &[&str]) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "下载地址包含非法空白或控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation("仅允许 HTTPS 下载地址".into()));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(
            "下载地址域名或凭证格式非法".into(),
        ));
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝非 443 端口的下载地址：{port}"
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
            "下载域名格式非法：{host}"
        )));
    }

    let ok = allowed_hosts
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")));
    if !ok {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝访问未在白名单内的下载主机：{host}"
        )));
    }
    Ok(host)
}

/// Extra IME-side virtual/VPN interface & subnet filter layered over `detect_lan_ipv4_candidates()`.
pub fn filter_remote_lan_candidates(candidates: Vec<LanIpCandidate>) -> Vec<LanIpCandidate> {
    const EXTRA_VIRTUAL_PREFIXES: &[&str] = &[
        "lo", "tun", "utun", "wg", "tailscale", "mihomo", "sing", "clash", "tap", "zt", "zerotier",
        "nebula", "docker", "veth", "virbr", "br-", "cni", "podman", "flannel", "cali", "lxc",
        "lxd", "incus", "waydroid", "anbox", "vmnet", "vboxnet", "nordlynx", "mullvad", "proton",
        "ham", "kube", "vxlan", "dummy", "sit", "gre", "ip6tnl",
    ];

    candidates
        .into_iter()
        .filter(|c| {
            let iface = c.iface.trim().to_ascii_lowercase();
            if iface == "meta"
                || EXTRA_VIRTUAL_PREFIXES
                    .iter()
                    .any(|p| iface == *p || iface.starts_with(p))
            {
                return false;
            }
            let Ok(ip) = c.ip.trim().parse::<Ipv4Addr>() else {
                return false;
            };
            if ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast()
            {
                return false;
            }
            let [a, b, _, _] = ip.octets();
            if (a == 198 && (b == 18 || b == 19)) || (a == 100 && (64..=127).contains(&b)) {
                return false;
            }
            true
        })
        .collect()
}

/// Allow only loopback or local private LAN clients to talk to the Phone Remote Keyboard server.
pub fn is_allowed_remote_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            if v4.is_loopback() {
                return true;
            }
            let [a, b, _, _] = v4.octets();
            if (a == 198 && (b == 18 || b == 19)) || (a == 100 && (64..=127).contains(&b)) {
                return false;
            }
            v4.is_private() || v4.is_link_local()
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_allowed_remote_peer(IpAddr::V4(v4));
            }
            let seg0 = v6.segments()[0];
            // Unique Local Address (fc00::/7) or Link-Local (fe80::/10)
            (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

/// Minimal HTML text escaper for embedded mobile web UI values.
pub fn escape_html_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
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

/// Patch `~/.config/kwinrc` cleanly so Plasma 6 Wayland binds KWin's VirtualKeyboard to Fcitx5.
pub fn patch_kwinrc_wayland_ime(existing: &str, desktop_path: Option<&str>) -> String {
    let mut lines: Vec<String> = existing.lines().map(|l| l.to_string()).collect();
    let mut in_wayland = false;
    let mut found_wayland = false;
    let mut updated_im = false;
    let mut updated_vk = false;
    let mut wayland_end_idx = lines.len();

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 4);
    for line in lines.drain(..) {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_wayland {
                if let Some(dp) = desktop_path {
                    if !updated_im {
                        out.push(format!("InputMethod[$e]={dp}"));
                        updated_im = true;
                    }
                    if !updated_vk {
                        out.push("VirtualKeyboardEnabled=true".to_string());
                        updated_vk = true;
                    }
                }
            }
            in_wayland = trimmed == "[Wayland]";
            if in_wayland {
                found_wayland = true;
            }
            out.push(line);
            continue;
        }

        if in_wayland {
            if trimmed.starts_with("InputMethod") && trimmed.contains('=') {
                if let Some(dp) = desktop_path {
                    if !updated_im {
                        out.push(format!("InputMethod[$e]={dp}"));
                        updated_im = true;
                    }
                }
                continue;
            }
            if trimmed.starts_with("VirtualKeyboardEnabled=") {
                if desktop_path.is_some() {
                    if !updated_vk {
                        out.push("VirtualKeyboardEnabled=true".to_string());
                        updated_vk = true;
                    }
                    continue;
                } else {
                    out.push("VirtualKeyboardEnabled=false".to_string());
                    updated_vk = true;
                    continue;
                }
            }
            wayland_end_idx = out.len() + 1;
        }
        out.push(line);
    }

    if in_wayland {
        if let Some(dp) = desktop_path {
            if !updated_im {
                out.push(format!("InputMethod[$e]={dp}"));
            }
            if !updated_vk {
                out.push("VirtualKeyboardEnabled=true".to_string());
            }
        }
    } else if !found_wayland {
        if let Some(dp) = desktop_path {
            if !out.is_empty() && !out.last().map(|s| s.is_empty()).unwrap_or(true) {
                out.push(String::new());
            }
            out.push("[Wayland]".to_string());
            out.push(format!("InputMethod[$e]={dp}"));
            out.push("VirtualKeyboardEnabled=true".to_string());
        }
    } else {
        let _ = wayland_end_idx;
    }

    let mut rendered = out.join("\n");
    if !rendered.ends_with('\n') && !rendered.is_empty() {
        rendered.push('\n');
    }
    rendered
}

/// Check if `~/.config/kwinrc` has Fcitx5 configured under `[Wayland]`.
pub fn is_kwinrc_fcitx5_configured(content: &str) -> bool {
    let mut in_wayland = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_wayland = trimmed == "[Wayland]";
            continue;
        }
        if in_wayland
            && trimmed.starts_with("InputMethod")
            && trimmed.to_ascii_lowercase().contains("fcitx")
        {
            return true;
        }
    }
    false
}

/// Parse `flatpak remotes --columns=name,options,url` output to locate `flathub` scope & URL.
pub fn parse_flatpak_remotes_output(stdout: &str) -> (Option<String>, Option<String>) {
    let mut found_system: Option<String> = None;
    let mut found_user: Option<String> = None;

    for line in stdout.lines() {
        let parts: Vec<&str> = line.split('\t').map(|s| s.trim()).collect();
        if parts.is_empty() {
            continue;
        }
        let name = parts[0];
        if !name.eq_ignore_ascii_case("flathub") {
            continue;
        }
        let options = parts.get(1).copied().unwrap_or("");
        let url = parts
            .get(2)
            .copied()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if options.contains("user") {
            found_user = url.or_else(|| Some("https://dl.flathub.org/repo/".into()));
        } else {
            found_system = url.or_else(|| Some("https://dl.flathub.org/repo/".into()));
        }
    }

    // Prefer existing system remote on SteamOS (matches Discover & offloaded /var/lib/flatpak),
    // otherwise use user remote.
    if let Some(url) = found_system {
        (Some("system".into()), Some(url))
    } else if let Some(url) = found_user {
        (Some("user".into()), Some(url))
    } else {
        (None, None)
    }
}

/// Parse `flatpak list --columns=application,installation` output into `(app_id, installation_scope)`.
pub fn parse_flatpak_installed_list(stdout: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split('\t');
        let Some(app_id) = cols.next().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let scope = cols
            .next()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "system".into());
        out.push((app_id.to_string(), scope));
    }
    out
}

/// Parse `dbus-send --print-reply=literal` string response (which prefixes payload with 3 spaces).
pub fn parse_dbus_literal_string_reply(stdout: &str) -> String {
    let without_trailing = stdout
        .strip_suffix("\r\n")
        .or_else(|| stdout.strip_suffix('\n'))
        .unwrap_or(stdout);
    without_trailing
        .strip_prefix("   ")
        .unwrap_or(without_trailing)
        .to_string()
}

/// Parse `dbus-send --print-reply` `int32 N` output for `org.fcitx.Fcitx.Controller1.State`.
pub fn parse_fcitx5_dbus_state(stdout: &str) -> Option<i32> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("int32 ") {
            if let Ok(val) = rest.trim().parse::<i32>() {
                return Some(val);
            }
        }
    }
    None
}

// ==================== Host Probing Helpers ====================

/// Public cross-module helper so `core::software` can also recognize Flatpak `org.fcitx.Fcitx5`.
pub fn probe_fcitx5_runtime_status() -> (bool, String) {
    #[cfg(target_os = "linux")]
    {
        // 1. Session D-Bus controller probe works identically for Flatpak & native Fcitx5
        let mut dbus_cmd = host_command("dbus-send");
        dbus_cmd.args([
            "--session",
            "--print-reply",
            "--dest=org.fcitx.Fcitx5",
            "/controller",
            "org.fcitx.Fcitx.Controller1.State",
        ]);
        if let Ok(out) = run_command_with_timeout(dbus_cmd, Duration::from_secs(2)) {
            if out.status.success() {
                let state = parse_fcitx5_dbus_state(&String::from_utf8_lossy(&out.stdout));
                let label = match state {
                    Some(2) => "运行中（中文输入激活）".to_string(),
                    Some(1) => "运行中（待命/英文态）".to_string(),
                    _ => "运行中".to_string(),
                };
                return (true, label);
            }
        }

        // 2. Native `fcitx5-remote` probe
        let cmd = host_command("fcitx5-remote");
        if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(2)) {
            if out.status.success() {
                let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let label = match code.as_str() {
                    "2" => "运行中（中文输入激活）".to_string(),
                    "1" => "运行中（待命/英文态）".to_string(),
                    _ => "运行中".to_string(),
                };
                return (true, label);
            }
        }

        // 3. Flatpak active process probe
        let mut ps_cmd = host_command("flatpak");
        ps_cmd.args(["ps", "--columns=application"]);
        if let Ok(out) = run_command_with_timeout(ps_cmd, Duration::from_secs(2)) {
            if out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .any(|l| l.trim() == FLATPAK_FCITX5_ID)
            {
                return (true, "运行中（Flatpak 后台守护）".to_string());
            }
        }

        (false, "未运行".to_string())
    }
    #[cfg(not(target_os = "linux"))]
    {
        (false, "未运行（非 Linux 预览）".to_string())
    }
}

#[cfg(target_os = "linux")]
fn command_exists_on_host(bin: &str) -> bool {
    let mut cmd = host_command("sh");
    cmd.args(["-c", "command -v \"$1\" >/dev/null 2>&1", "sh", bin]);
    run_command_with_timeout(cmd, Duration::from_secs(2))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn probe_klipper_available() -> bool {
    let mut cmd = host_command("dbus-send");
    cmd.args([
        "--session",
        "--print-reply",
        "--dest=org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus.NameHasOwner",
        "string:org.kde.klipper",
    ]);
    run_command_with_timeout(cmd, Duration::from_secs(2))
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("boolean true"))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn probe_x11_xtest_available() -> bool {
    if std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    let mut cmd = host_command("python3");
    cmd.args(["-c", X11_XTEST_KEY_PY, "--probe"]);
    run_command_with_timeout(cmd, Duration::from_secs(2))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn probe_ydotool_available() -> bool {
    if !command_exists_on_host("ydotool") {
        return false;
    }
    if let Ok(sock) = std::env::var("YDOTOOL_SOCKET") {
        let trimmed = sock.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            return true;
        }
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if Path::new(&runtime_dir).join(".ydotool_socket").exists() {
            return true;
        }
    }
    Path::new("/tmp/.ydotool_socket").exists()
}

#[cfg(target_os = "linux")]
fn run_command_with_stdin_timeout(
    mut cmd: std::process::Command,
    input: &[u8],
    timeout: Duration,
) -> bool {
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let payload = input.to_vec();
        let writer = thread::spawn(move || {
            let _ = stdin.write_all(&payload);
            let _ = stdin.flush();
        });
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let _ = writer.join();
                    return status.success();
                }
                Ok(None) => {
                    if started.elapsed() >= timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return false;
                    }
                    thread::sleep(Duration::from_millis(15));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

pub fn detect_clipboard_and_injection_backends(is_wayland: bool) -> (String, String, bool) {
    #[cfg(target_os = "linux")]
    {
        let clipboard_backend = if probe_klipper_available() {
            "KDE Klipper (D-Bus)".to_string()
        } else if is_wayland
            && std::env::var_os("WAYLAND_DISPLAY").is_some()
            && command_exists_on_host("wl-copy")
        {
            "wl-clipboard".to_string()
        } else if std::env::var_os("DISPLAY").is_some() && command_exists_on_host("xclip") {
            "xclip".to_string()
        } else if std::env::var_os("DISPLAY").is_some() && command_exists_on_host("xsel") {
            "xsel".to_string()
        } else {
            "不可用".to_string()
        };

        let (key_backend, key_ok) = if !is_wayland && probe_x11_xtest_available() {
            ("X11 XTest (免装工具直输)".to_string(), true)
        } else if !is_wayland && std::env::var_os("DISPLAY").is_some() && command_exists_on_host("xdotool") {
            ("xdotool (X11)".to_string(), true)
        } else if is_wayland && probe_ydotool_available() {
            ("ydotool (Wayland 全局直输)".to_string(), true)
        } else if is_wayland && probe_x11_xtest_available() {
            ("XWayland 直输 + 剪贴板同步（原生 Wayland 窗口点粘贴）".to_string(), true)
        } else if is_wayland {
            ("Wayland 剪贴板直传（请轻点粘贴）".to_string(), false)
        } else {
            ("剪贴板同步模式".to_string(), false)
        };

        (clipboard_backend, key_backend, key_ok)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = is_wayland;
        (
            "KDE Klipper (D-Bus)".to_string(),
            "X11 XTest (免装工具直输)".to_string(),
            true,
        )
    }
}

// ==================== Clipboard & Keystroke Injection ====================

/// Read current Steam Deck desktop clipboard text.
pub fn read_system_clipboard() -> CoreResult<String> {
    #[cfg(target_os = "linux")]
    {
        // 1. KDE Klipper via qdbus6 / qdbus / dbus-send (works on both X11 & Wayland)
        for qdbus_bin in ["qdbus6", "qdbus", "qdbus-qt5"] {
            let mut cmd = host_command(qdbus_bin);
            cmd.args([
                "org.kde.klipper",
                "/klipper",
                "org.kde.klipper.klipper.getClipboardContents",
            ]);
            if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(2)) {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout);
                    let trimmed = s
                        .strip_suffix("\r\n")
                        .or_else(|| s.strip_suffix('\n'))
                        .unwrap_or(&s);
                    return Ok(trimmed.to_string());
                }
            }
        }

        let mut dbus_cmd = host_command("dbus-send");
        dbus_cmd.args([
            "--session",
            "--print-reply=literal",
            "--dest=org.kde.klipper",
            "/klipper",
            "org.kde.klipper.klipper.getClipboardContents",
        ]);
        if let Ok(out) = run_command_with_timeout(dbus_cmd, Duration::from_secs(2)) {
            if out.status.success() {
                return Ok(parse_dbus_literal_string_reply(&String::from_utf8_lossy(
                    &out.stdout,
                )));
            }
        }

        // 2. Wayland wl-paste
        let mut wl = host_command("wl-paste");
        wl.arg("--no-newline");
        if let Ok(out) = run_command_with_timeout(wl, Duration::from_secs(2)) {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
        }

        // 3. X11 xclip / xsel
        let mut xc = host_command("xclip");
        xc.args(["-o", "-selection", "clipboard"]);
        if let Ok(out) = run_command_with_timeout(xc, Duration::from_secs(2)) {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
        }

        let mut xs = host_command("xsel");
        xs.args(["--clipboard", "--output"]);
        if let Ok(out) = run_command_with_timeout(xs, Duration::from_secs(2)) {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
        }

        Err(CoreError::CommandFailed(
            "当前桌面未检测到可用的剪贴板服务（Klipper / wl-paste / xclip）".into(),
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(String::new())
    }
}

/// Write UTF-8 text to Steam Deck desktop clipboard (persistent via KDE Klipper D-Bus).
pub fn write_system_clipboard(text: &str) -> CoreResult<String> {
    if text.contains('\0') {
        return Err(CoreError::InvalidInput("剪贴板文本包含非法空字节".into()));
    }
    #[cfg(target_os = "linux")]
    {
        // 1. KDE Klipper D-Bus (`dbus-send` avoids leading-dash arg ambiguity and keeps content alive)
        let dbus_text_arg = format!("string:{text}");
        let mut dbus_cmd = host_command("dbus-send");
        dbus_cmd.args([
            "--session",
            "--type=method_call",
            "--print-reply",
            "--dest=org.kde.klipper",
            "/klipper",
            "org.kde.klipper.klipper.setClipboardContents",
            dbus_text_arg.as_str(),
        ]);
        if let Ok(out) = run_command_with_timeout(dbus_cmd, Duration::from_secs(2)) {
            if out.status.success() {
                return Ok("KDE Klipper (D-Bus)".into());
            }
        }

        // 2. Fallback qdbus6 / qdbus (skip leading '-' payloads so qdbus never treats text as a CLI flag)
        if !text.starts_with('-') {
            for qdbus_bin in ["qdbus6", "qdbus", "qdbus-qt5"] {
                let mut cmd = host_command(qdbus_bin);
                cmd.args([
                    "org.kde.klipper",
                    "/klipper",
                    "org.kde.klipper.klipper.setClipboardContents",
                    text,
                ]);
                if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(2)) {
                    if out.status.success() {
                        return Ok(format!("KDE Klipper ({qdbus_bin})"));
                    }
                }
            }
        }

        // 3. wl-copy (Wayland, bounded timeout so a stalled compositor can never block workers)
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            let cmd = host_command("wl-copy");
            if run_command_with_stdin_timeout(cmd, text.as_bytes(), Duration::from_secs(2)) {
                return Ok("wl-copy".into());
            }
        }

        // 4. xclip / xsel (X11, bounded timeout)
        if std::env::var_os("DISPLAY").is_some() {
            for (bin, args) in [
                ("xclip", vec!["-selection", "clipboard"]),
                ("xsel", vec!["--clipboard", "--input"]),
            ] {
                let mut cmd = host_command(bin);
                cmd.args(&args);
                if run_command_with_stdin_timeout(cmd, text.as_bytes(), Duration::from_secs(2)) {
                    return Ok(bin.into());
                }
            }
        }

        Err(CoreError::CommandFailed(
            "未能写入 Steam Deck 剪贴板（请确认处于 KDE 桌面模式）".into(),
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok("preview".into())
    }
}

/// Validate an allowlisted remote key action identifier.
pub fn is_valid_remote_key_action(key: &str) -> bool {
    matches!(
        key,
        "enter"
            | "backspace"
            | "tab"
            | "escape"
            | "space"
            | "delete"
            | "home"
            | "end"
            | "up"
            | "down"
            | "left"
            | "right"
            | "ctrl_a"
            | "ctrl_c"
            | "ctrl_shift_c"
            | "ctrl_v"
            | "ctrl_shift_v"
            | "ctrl_x"
            | "ctrl_y"
            | "ctrl_z"
            | "shift_toggle"
    )
}

/// Map an allowlisted key action to Linux evdev `ydotool key` press/release tokens (`<code>:1` / `<code>:0`).
pub fn ydotool_key_args_for_action(key: &str) -> Option<Vec<&'static str>> {
    // Linux input-event-codes.h keycodes:
    // ESC=1, BS=14, TAB=15, Y=21, ENTER=28, LCTRL=29, A=30, LSHIFT=42, Z=44, X=45, C=46, V=47,
    // SPACE=57, HOME=102, UP=103, LEFT=105, RIGHT=106, END=107, DOWN=108, DELETE=111
    let seq: &[&str] = match key {
        "enter" => &["28:1", "28:0"],
        "backspace" => &["14:1", "14:0"],
        "tab" => &["15:1", "15:0"],
        "escape" => &["1:1", "1:0"],
        "space" => &["57:1", "57:0"],
        "delete" => &["111:1", "111:0"],
        "home" => &["102:1", "102:0"],
        "end" => &["107:1", "107:0"],
        "up" => &["103:1", "103:0"],
        "down" => &["108:1", "108:0"],
        "left" => &["105:1", "105:0"],
        "right" => &["106:1", "106:0"],
        "ctrl_a" => &["29:1", "30:1", "30:0", "29:0"],
        "ctrl_c" => &["29:1", "46:1", "46:0", "29:0"],
        "ctrl_shift_c" => &["29:1", "42:1", "46:1", "46:0", "42:0", "29:0"],
        "ctrl_v" => &["29:1", "47:1", "47:0", "29:0"],
        "ctrl_shift_v" => &["29:1", "42:1", "47:1", "47:0", "42:0", "29:0"],
        "ctrl_x" => &["29:1", "45:1", "45:0", "29:0"],
        "ctrl_y" => &["29:1", "21:1", "21:0", "29:0"],
        "ctrl_z" => &["29:1", "44:1", "44:0", "29:0"],
        "shift_toggle" => &["42:1", "42:0"],
        _ => return None,
    };
    Some(seq.to_vec())
}

/// Inject an allowlisted key or shortcut into the currently focused Steam Deck window.
/// Returns `Ok(backend_name)` if injected, or `Err(...)` if unavailable (e.g., native Wayland without ydotool).
pub fn inject_remote_key(key: &str) -> CoreResult<String> {
    if !is_valid_remote_key_action(key) {
        return Err(CoreError::InvalidInput(format!("不支持的按键指令：{key}")));
    }
    #[cfg(target_os = "linux")]
    {
        let is_wayland = std::env::var("XDG_SESSION_TYPE")
            .map(|s| s.trim().eq_ignore_ascii_case("wayland"))
            .unwrap_or_else(|_| std::env::var_os("WAYLAND_DISPLAY").is_some());

        // 1. On Wayland, prefer real ydotool (works across native Wayland & XWayland windows)
        if is_wayland && probe_ydotool_available() {
            if let Some(ev_args) = ydotool_key_args_for_action(key) {
                let mut cmd = host_command("ydotool");
                cmd.arg("key").args(&ev_args);
                if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(2)) {
                    if out.status.success() {
                        return Ok("ydotool".into());
                    }
                }
            }
        }

        // 2. Built-in X11 XTest via SteamOS libX11 + libXtst (zero external binary installs!)
        if std::env::var_os("DISPLAY").is_some() {
            let mut cmd = host_command("python3");
            cmd.args(["-c", X11_XTEST_KEY_PY, key]);
            if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(3)) {
                if out.status.success() {
                    return Ok(if is_wayland {
                        "XWayland XTest".into()
                    } else {
                        "X11 XTest".into()
                    });
                }
            }
        }

        // 3. Optional xdotool fallback
        let xdo_key = match key {
            "enter" => Some("Return"),
            "backspace" => Some("BackSpace"),
            "tab" => Some("Tab"),
            "escape" => Some("Escape"),
            "space" => Some("space"),
            "delete" => Some("Delete"),
            "home" => Some("Home"),
            "end" => Some("End"),
            "up" => Some("Up"),
            "down" => Some("Down"),
            "left" => Some("Left"),
            "right" => Some("Right"),
            "ctrl_a" => Some("ctrl+a"),
            "ctrl_c" => Some("ctrl+c"),
            "ctrl_shift_c" => Some("ctrl+shift+c"),
            "ctrl_v" => Some("ctrl+v"),
            "ctrl_shift_v" => Some("ctrl+shift+v"),
            "ctrl_x" => Some("ctrl+x"),
            "ctrl_y" => Some("ctrl+y"),
            "ctrl_z" => Some("ctrl+z"),
            "shift_toggle" => Some("Shift_L"),
            _ => None,
        };
        if std::env::var_os("DISPLAY").is_some() {
            if let Some(xk) = xdo_key {
                let mut cmd = host_command("xdotool");
                cmd.args(["key", "--clearmodifiers", xk]);
                if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(2)) {
                    if out.status.success() {
                        return Ok("xdotool".into());
                    }
                }
            }
        }

        Err(CoreError::CommandFailed(
            "当前会话不支持后台自动按键注入（Wayland 原生窗口请手动点击粘贴）".into(),
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok("preview".into())
    }
}

// ==================== Path Resolution & Inspection ====================

fn flatpak_fcitx5_config_dir(home_dir: &Path) -> PathBuf {
    home_dir.join(".var/app/org.fcitx.Fcitx5/config/fcitx5")
}

fn flatpak_fcitx5_rime_dir(home_dir: &Path) -> PathBuf {
    home_dir.join(".var/app/org.fcitx.Fcitx5/data/fcitx5/rime")
}

fn native_fcitx5_config_dir(home_dir: &Path) -> PathBuf {
    home_dir.join(".config/fcitx5")
}

fn native_fcitx5_rime_dir(home_dir: &Path) -> PathBuf {
    home_dir.join(".local/share/fcitx5/rime")
}

fn plasma_env_script_path(home_dir: &Path) -> PathBuf {
    home_dir
        .join(".config/plasma-workspace/env")
        .join(PLASMA_ENV_SCRIPT_NAME)
}

fn systemd_env_conf_path(home_dir: &Path) -> PathBuf {
    home_dir
        .join(".config/environment.d")
        .join(SYSTEMD_ENV_CONF_NAME)
}

fn autostart_desktop_path(home_dir: &Path) -> PathBuf {
    home_dir.join(".config/autostart").join(AUTOSTART_DESKTOP_NAME)
}

fn kwinrc_path(home_dir: &Path) -> PathBuf {
    home_dir.join(".config/kwinrc")
}

/// Resolve user-home Chromium / Electron `*-flags.conf` paths.
/// Always includes standard `~/.config/` targets; includes Flatpak browser/Electron targets ONLY
/// when their `~/.var/app/<app_id>` directory already exists so we never create phantom folders.
fn resolve_chromium_wayland_flag_targets(home_dir: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut out = vec![
        ("Chrome", home_dir.join(".config/chrome-flags.conf")),
        ("Chromium", home_dir.join(".config/chromium-flags.conf")),
        ("Edge", home_dir.join(".config/edge-flags.conf")),
        ("VS Code", home_dir.join(".config/code-flags.conf")),
        ("Electron", home_dir.join(".config/electron-flags.conf")),
    ];

    let flatpak_targets: &[(&str, &str, &str)] = &[
        ("Chrome (Flatpak)", "com.google.Chrome", "config/chrome-flags.conf"),
        ("Chromium (Flatpak)", "org.chromium.Chromium", "config/chromium-flags.conf"),
        ("Edge (Flatpak)", "com.microsoft.Edge", "config/edge-flags.conf"),
        ("Brave (Flatpak)", "com.brave.Browser", "config/brave-flags.conf"),
        ("VS Code (Flatpak)", "com.visualstudio.code", "config/code-flags.conf"),
        ("Discord (Flatpak)", "com.discordapp.Discord", "config/electron-flags.conf"),
        ("Obsidian (Flatpak)", "md.obsidian.Obsidian", "config/electron-flags.conf"),
    ];
    for (label, app_id, rel) in flatpak_targets {
        let app_root = home_dir.join(".var/app").join(app_id);
        if app_root.is_dir() {
            out.push((label, app_root.join(rel)));
        }
    }
    out
}

fn detect_chromium_wayland_ime_status(home_dir: &Path) -> (bool, Vec<String>) {
    let mut configured_labels = Vec::new();
    for (label, path) in resolve_chromium_wayland_flag_targets(home_dir) {
        if let Ok(content) = fs::read_to_string(&path) {
            if has_chromium_ime_flags_block(&content) {
                configured_labels.push(label.to_string());
            }
        }
    }
    (!configured_labels.is_empty(), configured_labels)
}

/// Apply or cleanly strip LinDeck Wayland IME flags across user Chromium/Electron/Flatpak targets.
pub fn sync_chromium_wayland_ime_flags_with_roots(
    home_dir: &Path,
    enable: bool,
) -> CoreResult<Vec<String>> {
    let mut touched = Vec::new();
    for (label, path) in resolve_chromium_wayland_flag_targets(home_dir) {
        if enable {
            if let Some(parent) = path.parent() {
                ensure_not_symlink(parent)?;
                fs::create_dir_all(parent)?;
            }
            ensure_not_symlink(&path)?;
            let existing = fs::read_to_string(&path).unwrap_or_default();
            let patched = patch_chromium_ime_flags_block(&existing, true);
            atomic_write_with_backup(&path, patched.as_bytes())?;
            touched.push(label.to_string());
        } else if path.is_file() {
            ensure_not_symlink(&path)?;
            if let Ok(existing) = fs::read_to_string(&path) {
                if existing.contains(CHROMIUM_IME_BLOCK_BEGIN) {
                    let cleaned = patch_chromium_ime_flags_block(&existing, false);
                    if cleaned.trim().is_empty() {
                        let _ = fs::remove_file(&path);
                    } else {
                        atomic_write_with_backup(&path, cleaned.as_bytes())?;
                    }
                    touched.push(label.to_string());
                }
            }
        }
    }
    Ok(touched)
}

fn resolve_fcitx5_desktop_file_for_kwin(
    home_dir: &Path,
    flatpak_scope: Option<&str>,
) -> String {
    if flatpak_scope == Some("user") {
        let p = home_dir
            .join(".local/share/flatpak/exports/share/applications")
            .join(AUTOSTART_DESKTOP_NAME);
        return p.to_string_lossy().to_string();
    }
    if flatpak_scope == Some("system") {
        return format!("/var/lib/flatpak/exports/share/applications/{AUTOSTART_DESKTOP_NAME}");
    }
    let user_candidate = home_dir
        .join(".local/share/flatpak/exports/share/applications")
        .join(AUTOSTART_DESKTOP_NAME);
    if user_candidate.is_file() {
        return user_candidate.to_string_lossy().to_string();
    }
    let sys_candidate = Path::new("/var/lib/flatpak/exports/share/applications")
        .join(AUTOSTART_DESKTOP_NAME);
    if sys_candidate.is_file() {
        return sys_candidate.to_string_lossy().to_string();
    }
    format!("/usr/share/applications/{AUTOSTART_DESKTOP_NAME}")
}

fn detect_rime_ice_in_dir(dir: &Path) -> (bool, bool, Option<String>) {
    let schema = dir.join("rime_ice.schema.yaml");
    if !schema.is_file() {
        return (false, false, None);
    }
    let build_dir = dir.join("build");
    let deployed = build_dir.join("rime_ice.schema.yaml").is_file()
        || build_dir.join("rime_ice.prism.bin").is_file()
        || build_dir.join("default.yaml").is_file();
    let version = fs::read_to_string(dir.join(RIME_ICE_META_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<RimeIceMeta>(&s).ok())
        .map(|m| m.version)
        .filter(|v| !v.is_empty())
        .or_else(|| Some("已安装".into()));
    (true, deployed, version)
}

fn detect_better_keyboard_in_home(home_dir: &Path) -> (bool, bool) {
    let plugins_dir = home_dir.join("homebrew/plugins");
    if !plugins_dir.is_dir() {
        return (false, false);
    }
    let mut found = false;
    if let Ok(entries) = fs::read_dir(&plugins_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains("betterkeyboard") || name.contains("better-keyboard") || name == "better keyboard" {
                found = true;
                break;
            }
        }
    }
    (true, found)
}

/// Inspect full input method, virtual keyboard, clipboard, and Decky linkage status.
pub fn inspect_ime_hub(db: &Database, remote_mgr: &RemoteInputManager) -> ImeHubOverview {
    let home = resolve_home_dir();
    inspect_ime_hub_with_roots(db, &home, remote_mgr.status())
}

pub fn inspect_ime_hub_with_roots(
    db: &Database,
    home_dir: &Path,
    remote_status: RemoteInputStatus,
) -> ImeHubOverview {
    let config = load_ime_config(db);

    let session_type = std::env::var("XDG_SESSION_TYPE")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                "wayland".into()
            } else if std::env::var_os("DISPLAY").is_some() {
                "x11".into()
            } else {
                "unknown".into()
            }
        });
    let is_wayland = session_type == "wayland";

    #[cfg(target_os = "linux")]
    let is_steamos = fs::read_to_string("/etc/os-release")
        .map(|c| crate::core::env::parse_os_release(&c).2)
        .unwrap_or(false);
    #[cfg(not(target_os = "linux"))]
    let is_steamos = false;

    let steamos_immutable = is_steamos;

    #[cfg(target_os = "linux")]
    let (
        flatpak_available,
        flathub_scope,
        flathub_url,
        fcitx5_flatpak_installed,
        fcitx5_flatpak_scope,
        fcitx5_rime_addon_installed,
        fcitx5_chinese_addons_installed,
        corekeyboard_installed,
        fcitx5_native_installed,
    ) = {
        let fp_avail = command_exists_on_host("flatpak");
        let (fh_scope, fh_url) = if fp_avail {
            let mut cmd = host_command("flatpak");
            cmd.args(["remotes", "--columns=name,options,url"]);
            run_command_with_timeout(cmd, Duration::from_secs(3))
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_flatpak_remotes_output(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or((None, None))
        } else {
            (None, None)
        };

        let installed = if fp_avail {
            let mut cmd = host_command("flatpak");
            cmd.args(["list", "--columns=application,installation"]);
            run_command_with_timeout(cmd, Duration::from_secs(4))
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_flatpak_installed_list(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let find_scope = |id: &str| -> Option<String> {
            installed
                .iter()
                .find(|(app, _)| app == id)
                .map(|(_, sc)| sc.clone())
        };

        let f5_scope = find_scope(FLATPAK_FCITX5_ID);
        let f5_inst = f5_scope.is_some();
        let rime_inst = find_scope(FLATPAK_FCITX5_RIME_ID).is_some();
        let zh_inst = find_scope(FLATPAK_FCITX5_CHINESE_ID).is_some();
        let ck_inst = find_scope(FLATPAK_COREKEYBOARD_ID).is_some();
        let native_inst = command_exists_on_host("fcitx5");

        (
            fp_avail,
            fh_scope,
            fh_url,
            f5_inst,
            f5_scope,
            rime_inst,
            zh_inst,
            ck_inst,
            native_inst,
        )
    };

    #[cfg(not(target_os = "linux"))]
    let (
        flatpak_available,
        flathub_scope,
        flathub_url,
        fcitx5_flatpak_installed,
        fcitx5_flatpak_scope,
        fcitx5_rime_addon_installed,
        fcitx5_chinese_addons_installed,
        corekeyboard_installed,
        fcitx5_native_installed,
    ) = (
        false,
        None,
        None,
        flatpak_fcitx5_config_dir(home_dir).is_dir(),
        None,
        flatpak_fcitx5_rime_dir(home_dir).is_dir(),
        false,
        false,
        native_fcitx5_config_dir(home_dir).is_dir(),
    );

    let (rime_ice_fp, rime_dep_fp, rime_ver_fp) =
        detect_rime_ice_in_dir(&flatpak_fcitx5_rime_dir(home_dir));
    let (rime_ice_nat, rime_dep_nat, rime_ver_nat) =
        detect_rime_ice_in_dir(&native_fcitx5_rime_dir(home_dir));
    let rime_ice_installed = rime_ice_fp || rime_ice_nat;
    let rime_ice_deployed = rime_dep_fp || rime_dep_nat;
    let rime_ice_version = rime_ver_fp.or(rime_ver_nat);

    let env_path = plasma_env_script_path(home_dir);
    let env_content = fs::read_to_string(&env_path).ok();
    let env_hook_configured = env_content.is_some();
    let env_hook_mode = env_content
        .as_deref()
        .map(detect_env_script_mode)
        .unwrap_or_else(|| "none".into());
    let systemd_env_configured = systemd_env_conf_path(home_dir).is_file();

    let autostart_configured = autostart_desktop_path(home_dir).is_file();
    let kwin_wayland_ime_configured = fs::read_to_string(kwinrc_path(home_dir))
        .map(|c| is_kwinrc_fcitx5_configured(&c))
        .unwrap_or(false);
    let wayland_autostart_conflict =
        is_wayland && kwin_wayland_ime_configured && autostart_configured;

    // Avoid implicitly starting Fcitx via D-Bus during the status check
    // before a KWin-managed reload. Only KWin can pass the Wayland socket.
    #[cfg(target_os = "linux")]
    let (fcitx5_running, fcitx5_state_label) =
        if kwin_manages_fcitx(is_wayland, kwin_wayland_ime_configured) {
            match kwin_fcitx_call(&["State"]) {
                Some(state) if state == "i 2" => (true, "运行中（输入法激活）".to_string()),
                Some(state) if state == "i 1" => (true, "运行中（待命）".to_string()),
                Some(_) => (true, "运行中".to_string()),
                None => (false, "未连接到 Fcitx5".to_string()),
            }
        } else {
            probe_fcitx5_runtime_status()
        };
    #[cfg(not(target_os = "linux"))]
    let (fcitx5_running, fcitx5_state_label) = probe_fcitx5_runtime_status();

    let (chromium_wayland_ime_configured, chromium_wayland_ime_targets) =
        detect_chromium_wayland_ime_status(home_dir);

    let (clipboard_backend, key_injection_backend, key_injection_available) =
        detect_clipboard_and_injection_backends(is_wayland);

    let (decky_installed, better_keyboard_installed) = detect_better_keyboard_in_home(home_dir);

    // Check if current running session already has XMODIFIERS=@im=fcitx exported
    let session_has_xmodifiers = std::env::var("XMODIFIERS")
        .map(|v| v.contains("fcitx"))
        .unwrap_or(false);
    let session_has_legacy_wayland_im = is_wayland
        && (std::env::var("GTK_IM_MODULE")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
            || std::env::var("QT_IM_MODULE")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false));
    let fcitx5_installed_any = fcitx5_flatpak_installed || fcitx5_native_installed;
    let needs_relogin_hint =
        fcitx5_installed_any && env_hook_configured && !session_has_xmodifiers;

    // Build actionable diagnostic checklist
    let mut diagnostics = Vec::new();
    if fcitx5_flatpak_installed {
        diagnostics.push(ImeDiagnosticItem {
            id: "fcitx5_install".into(),
            severity: "ok".into(),
            title: "Fcitx5 主框架已通过 Flatpak 安装".into(),
            detail: format!(
                "作用域：{}（位于持久化目录，SteamOS 系统升级不会丢失）",
                fcitx5_flatpak_scope.as_deref().unwrap_or("system")
            ),
        });
    } else if fcitx5_native_installed {
        diagnostics.push(ImeDiagnosticItem {
            id: "fcitx5_install".into(),
            severity: "info".into(),
            title: "检测到宿主机原生 Fcitx5".into(),
            detail: "建议在 SteamOS 只读系统上改用 Flatpak 版本，防止系统大更新后被清空。".into(),
        });
    } else {
        diagnostics.push(ImeDiagnosticItem {
            id: "fcitx5_install".into(),
            severity: "warn".into(),
            title: "尚未安装 Fcitx5 中文输入法框架".into(),
            detail: "点击上方「一键安装并自动配置」即可免密码自动部署，不影响系统只读分区。".into(),
        });
    }

    if rime_ice_installed {
        diagnostics.push(ImeDiagnosticItem {
            id: "rime_ice".into(),
            severity: if rime_ice_deployed { "ok" } else { "warn" }.into(),
            title: if rime_ice_deployed {
                "雾凇拼音 (rime-ice) 词库已编译部署".into()
            } else {
                "雾凇拼音词库已解压，等待 Rime 首次编译部署".into()
            },
            detail: if rime_ice_deployed {
                format!(
                    "版本：{} · build/ 词库缓存已就绪，支持左 Shift 秒切中英与智能联想",
                    rime_ice_version.as_deref().unwrap_or("已安装")
                )
            } else {
                format!(
                    "版本：{} · 请点击「部署词库」触发 Fcitx5 Rime 编译部署（或重启输入法）以让新词库与左 Shift 生效。",
                    rime_ice_version.as_deref().unwrap_or("已安装")
                )
            },
        });
    } else if fcitx5_chinese_addons_installed {
        diagnostics.push(ImeDiagnosticItem {
            id: "rime_ice".into(),
            severity: "info".into(),
            title: "已安装 Fcitx5 原生拼音插件（ChineseAddons）".into(),
            detail: "如需更庞大的现代中文词库，可随时补装「雾凇拼音 (Rime)」。".into(),
        });
    }

    if is_wayland {
        if wayland_autostart_conflict {
            diagnostics.push(ImeDiagnosticItem {
                id: "kwin_wayland".into(),
                severity: "warn".into(),
                title: "检测到 Plasma 6 Wayland 双重启动冲突".into(),
                detail: "kwinrc 与 ~/.config/autostart/org.fcitx.Fcitx5.desktop 同时启用会抢占 Wayland 输入法接口；点击「保存并热生效」将自动移除冗余 autostart 并由 KWin 接管。".into(),
            });
        } else if kwin_wayland_ime_configured {
            diagnostics.push(ImeDiagnosticItem {
                id: "kwin_wayland".into(),
                severity: "ok".into(),
                title: "Plasma 6 Wayland KWin 虚拟键盘接口已绑定 Fcitx5".into(),
                detail: "由 KWin 原生拉起并透传 text-input-v3，原生 Wayland 窗口（Konsole/Dolphin/Firefox）可精准跟随光标。".into(),
            });
        } else if fcitx5_installed_any {
            diagnostics.push(ImeDiagnosticItem {
                id: "kwin_wayland".into(),
                severity: "warn".into(),
                title: "尚未在 kwinrc 中绑定 Wayland 输入法".into(),
                detail: "当前为 Plasma Wayland 会话，点击「保存并热生效」可自动写入 kwinrc [Wayland] InputMethod 并触发 KWin 重载。".into(),
            });
        }
    }

    if env_hook_configured {
        let mode_matches = (is_wayland && env_hook_mode == "wayland")
            || (!is_wayland && env_hook_mode == "x11");
        diagnostics.push(ImeDiagnosticItem {
            id: "plasma_env".into(),
            severity: if mode_matches && !session_has_legacy_wayland_im && !needs_relogin_hint {
                "ok"
            } else {
                "warn"
            }
            .into(),
            title: format!(
                "会话环境变量钩子已写入（{} · environment.d {}）",
                env_hook_mode.to_uppercase(),
                if systemd_env_configured { "已同步" } else { "待同步" }
            ),
            detail: if !mode_matches {
                format!(
                    "当前会话为 {session_type}，但环境脚本为 {env_hook_mode}，建议点「保存并热生效」自动同步。"
                )
            } else if session_has_legacy_wayland_im {
                "当前 Wayland 会话存在遗留的 GTK_IM_MODULE / QT_IM_MODULE 全局变量，可能导致原生 Wayland 候选框错位；请排查 ~/.xprofile 或 /etc/environment。".into()
            } else if needs_relogin_hint {
                "已配置完成；当前桌面会话尚未加载新环境变量，重新切回桌面模式或重启一次后所有应用生效。".into()
            } else {
                "当前桌面会话与 systemd --user 均已就绪。".into()
            },
        });
    }

    if is_wayland && fcitx5_installed_any {
        diagnostics.push(ImeDiagnosticItem {
            id: "chromium_wayland".into(),
            severity: if chromium_wayland_ime_configured { "ok" } else { "info" }.into(),
            title: if chromium_wayland_ime_configured {
                format!(
                    "浏览器 / Electron Wayland 输入法参数已启用（{} 项）",
                    chromium_wayland_ime_targets.len()
                )
            } else {
                "浏览器 / Electron Wayland 输入法参数未启用".into()
            },
            detail: if chromium_wayland_ime_configured {
                format!(
                    "已写入 --enable-wayland-ime 与 --wayland-text-input-version=3：{}",
                    chromium_wayland_ime_targets.join("、")
                )
            } else {
                "若 Chrome / Edge / VS Code / Discord 在 Wayland 下无法打中文，可在上方一键开启浏览器 Wayland IME 适配。".into()
            },
        });
    }

    diagnostics.push(ImeDiagnosticItem {
        id: "remote_backend".into(),
        severity: if key_injection_available { "ok" } else { "info" }.into(),
        title: format!("手机扫码打字通道：{clipboard_backend} / {key_injection_backend}"),
        detail: if key_injection_available {
            "支持手机直接输入中文并自动模拟粘贴上屏，同时支持方向键、回车、Shift 切中英与 Ctrl+C 拷回手机。".into()
        } else {
            "支持实时双向剪贴板同步（手机发字后在 Steam Deck 输入框点一下粘贴即可上屏）。".into()
        },
    });

    ImeHubOverview {
        session_type,
        is_wayland,
        is_steamos,
        steamos_immutable,
        flatpak_available,
        flathub_scope,
        flathub_url,
        fcitx5_flatpak_installed,
        fcitx5_flatpak_scope,
        fcitx5_native_installed,
        fcitx5_rime_addon_installed,
        fcitx5_chinese_addons_installed,
        rime_ice_installed,
        rime_ice_deployed,
        rime_ice_version,
        fcitx5_running,
        fcitx5_state_label,
        env_hook_configured,
        env_hook_mode,
        systemd_env_configured,
        autostart_configured,
        kwin_wayland_ime_configured,
        wayland_autostart_conflict,
        chromium_wayland_ime_configured,
        chromium_wayland_ime_targets,
        corekeyboard_installed,
        clipboard_backend,
        key_injection_backend,
        key_injection_available,
        decky_installed,
        better_keyboard_installed,
        needs_relogin_hint,
        config,
        diagnostics,
        task: get_ime_task_progress(),
        remote: remote_status,
    }
}

// ==================== Configuration Writers & Reload ====================

/// Write all Fcitx5 + Rime + Plasma env + Autostart (+ Wayland kwinrc) files atomically.
pub fn write_ime_config_files_with_roots(
    home_dir: &Path,
    cfg: &ImeUserConfig,
    use_flatpak: bool,
    flatpak_scope: Option<&str>,
    has_rime: bool,
    has_chinese_addons: bool,
    is_wayland: bool,
) -> CoreResult<()> {
    let cfg = cfg.normalized();

    let fcitx_cfg_dir = if use_flatpak {
        flatpak_fcitx5_config_dir(home_dir)
    } else {
        native_fcitx5_config_dir(home_dir)
    };
    let fcitx_conf_dir = fcitx_cfg_dir.join("conf");
    let rime_dir = if use_flatpak {
        flatpak_fcitx5_rime_dir(home_dir)
    } else {
        native_fcitx5_rime_dir(home_dir)
    };

    for dir in [&fcitx_cfg_dir, &fcitx_conf_dir, &rime_dir] {
        ensure_not_symlink(dir)?;
        fs::create_dir_all(dir)?;
    }

    let active_engine_is_rime = match cfg.engine.as_str() {
        "pinyin" if has_chinese_addons => false,
        _ => has_rime,
    };

    // Read before writing any file. An unreadable config is not an empty one.
    let global_path = fcitx_cfg_dir.join("config");
    ensure_not_symlink(&global_path)?;
    let existing = match fs::read_to_string(&global_path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let global_cfg_text = merge_fcitx5_global_config(
        &existing,
        &build_fcitx5_global_config(&cfg, active_engine_is_rime),
    );

    // 1. Fcitx5 profile, global config, classicui, pinyin, chttrans
    let profile_text = build_fcitx5_profile(&cfg, has_rime, has_chinese_addons);
    atomic_write_with_backup(&fcitx_cfg_dir.join("profile"), profile_text.as_bytes())?;

    atomic_write_with_backup(&global_path, global_cfg_text.as_bytes())?;

    let ui_cfg_text = build_fcitx5_classicui_config(&cfg);
    atomic_write_with_backup(&fcitx_conf_dir.join("classicui.conf"), ui_cfg_text.as_bytes())?;

    let pinyin_cfg_text = build_fcitx5_pinyin_config(&cfg);
    atomic_write_with_backup(&fcitx_conf_dir.join("pinyin.conf"), pinyin_cfg_text.as_bytes())?;

    let chttrans_text = build_fcitx5_chttrans_config(&cfg);
    atomic_write_with_backup(
        &fcitx_conf_dir.join("chttrans.conf"),
        chttrans_text.as_bytes(),
    )?;

    // 2. Rime addon conf + custom patch files (dynamically resolves `traditionalization` index!)
    if has_rime || rime_dir.join("rime_ice.schema.yaml").is_file() {
        let rime_addon_cfg = build_fcitx5_rime_addon_config();
        atomic_write_with_backup(&fcitx_conf_dir.join("rime.conf"), rime_addon_cfg.as_bytes())?;

        let def_yaml = build_rime_default_custom_yaml(&cfg);
        atomic_write_with_backup(&rime_dir.join("default.custom.yaml"), def_yaml.as_bytes())?;

        let trad_idx = fs::read_to_string(rime_dir.join("rime_ice.schema.yaml"))
            .ok()
            .and_then(|s| find_rime_switch_index(&s, "traditionalization"))
            .unwrap_or(2);
        let ice_yaml = build_rime_ice_custom_yaml_with_index(&cfg, trad_idx);
        atomic_write_with_backup(&rime_dir.join("rime_ice.custom.yaml"), ice_yaml.as_bytes())?;
    }

    // 3. Plasma env script (~/.config/plasma-workspace/env/lindeck-fcitx5.sh)
    let env_path = plasma_env_script_path(home_dir);
    if let Some(parent) = env_path.parent() {
        ensure_not_symlink(parent)?;
        fs::create_dir_all(parent)?;
    }
    let env_script = build_plasma_env_script(is_wayland);
    atomic_write_with_backup(&env_path, env_script.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&env_path, fs::Permissions::from_mode(0o755));
    }

    // 3b. systemd user environment.d (~/.config/environment.d/90-lindeck-fcitx5.conf)
    // Ensures Flatpak / D-Bus-activated apps on Plasma 6 inherit the exact IM env vars too.
    let sysd_env_path = systemd_env_conf_path(home_dir);
    if let Some(parent) = sysd_env_path.parent() {
        ensure_not_symlink(parent)?;
        fs::create_dir_all(parent)?;
    }
    let sysd_env_conf = build_systemd_environment_d_conf(is_wayland);
    atomic_write_with_backup(&sysd_env_path, sysd_env_conf.as_bytes())?;

    // 4. Wayland vs X11 daemon startup hook:
    // - On KDE Plasma 6 Wayland, KWin launches Fcitx5 directly via `kwinrc [Wayland] InputMethod`
    //   so we bind `kwinrc` AND remove any LinDeck-managed autostart entry to avoid socket races.
    // - On X11, write `~/.config/autostart/org.fcitx.Fcitx5.desktop`.
    let autostart_path = autostart_desktop_path(home_dir);
    if is_wayland {
        if autostart_path.is_file() {
            if let Ok(content) = fs::read_to_string(&autostart_path) {
                if content.contains(LINDECK_MANAGED_MARKER) {
                    let _ = fs::remove_file(&autostart_path);
                }
            }
        }
        let kwin = kwinrc_path(home_dir);
        if let Some(parent) = kwin.parent() {
            ensure_not_symlink(parent)?;
            fs::create_dir_all(parent)?;
        }
        let existing = fs::read_to_string(&kwin).unwrap_or_default();
        let desktop_file = resolve_fcitx5_desktop_file_for_kwin(home_dir, flatpak_scope);
        let patched = patch_kwinrc_wayland_ime(&existing, Some(&desktop_file));
        atomic_write_with_backup(&kwin, patched.as_bytes())?;
    } else {
        if let Some(parent) = autostart_path.parent() {
            ensure_not_symlink(parent)?;
            fs::create_dir_all(parent)?;
        }
        let autostart_text = build_fcitx5_autostart_desktop(use_flatpak);
        atomic_write_with_backup(&autostart_path, autostart_text.as_bytes())?;
    }

    // 5. Optional reversible Chromium / Electron Wayland IME flags
    if cfg.chromium_wayland_ime_flags {
        let _ = sync_chromium_wayland_ime_flags_with_roots(home_dir, true);
    }

    Ok(())
}

/// Apply updated user IME settings, write config files, and hot-reload Fcitx5 + Rime.
pub fn apply_ime_config(
    db: &Database,
    cfg: ImeUserConfig,
    remote_mgr: &RemoteInputManager,
) -> CoreResult<ImeActionResult> {
    let saved = save_ime_config(db, &cfg)?;
    let home = resolve_home_dir();
    let overview = inspect_ime_hub_with_roots(db, &home, remote_mgr.status());

    let use_flatpak = overview.fcitx5_flatpak_installed || !overview.fcitx5_native_installed;
    let has_rime = overview.fcitx5_rime_addon_installed || overview.rime_ice_installed;
    let has_zh = overview.fcitx5_chinese_addons_installed;

    write_ime_config_files_with_roots(
        &home,
        &saved,
        use_flatpak,
        overview.fcitx5_flatpak_scope.as_deref(),
        has_rime,
        has_zh,
        overview.is_wayland,
    )?;

    // Keep Chromium/Electron Wayland IME flags synced with toggle state (both enable & disable)
    let _ = sync_chromium_wayland_ime_flags_with_roots(&home, saved.chromium_wayland_ime_flags);

    // The Wayland writer above has just bound the KWin input method.
    let reload_note = reload_or_start_fcitx5_daemon(
        use_flatpak, has_rime, kwin_manages_fcitx(overview.is_wayland, true),
    );

    let shift_label = match saved.shift_toggle_mode.as_str() {
        "commit_code" => "左 Shift 秒切中英（上屏字母）",
        "commit_text" => "左 Shift 秒切中英（上屏汉字）",
        _ => "仅 Ctrl+Space 切换",
    };
    let engine_label = if saved.engine == "pinyin" {
        "Fcitx5 中文拼音"
    } else {
        "雾凇拼音 (Rime)"
    };
    let msg = format!(
        "已保存输入法配置：{engine_label} · {shift_label} · 每页 {} 个候选词",
        saved.candidate_page_size
    );

    let _ = db.record_audit("ime", "apply_config", &saved.engine, &msg, 0, "ok");
    Ok(ImeActionResult {
        ok: true,
        message: msg,
        detail: Some(reload_note),
    })
}

#[cfg(target_os = "linux")]
fn notify_kwin_reconfigure() -> bool {
    let mut cmd = host_command("dbus-send");
    cmd.args([
        "--session",
        "--type=method_call",
        "--dest=org.kde.KWin",
        "/KWin",
        "org.kde.KWin.reconfigure",
    ]);
    run_command_with_timeout(cmd, Duration::from_secs(2))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn trigger_rime_dbus_deploy() -> bool {
    let mut deploy = host_command("dbus-send");
    deploy.args(build_rime_deploy_dbus_send_args());
    if run_command_with_timeout(deploy, Duration::from_secs(12))
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return true;
    }

    // Fallback to systemd `busctl` if `dbus-send` is unavailable or failed
    let mut bus = host_command("busctl");
    bus.args(build_rime_deploy_busctl_args());
    run_command_with_timeout(bus, Duration::from_secs(12))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn wait_for_fcitx5_dbus_ready(max_wait: Duration) -> (bool, String) {
    let start = Instant::now();
    loop {
        let (running, label) = probe_fcitx5_runtime_status();
        if running {
            return (true, label);
        }
        if start.elapsed() >= max_wait {
            return (false, label);
        }
        thread::sleep(Duration::from_millis(200));
    }
}

fn kwin_manages_fcitx(is_wayland: bool, configured: bool) -> bool {
    if !is_wayland || !configured {
        return false;
    }
    // A user may have a kwinrc left behind after switching desktops.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    desktop.is_empty() || desktop.contains("kde") || desktop.contains("plasma")
}

#[cfg(any(target_os = "linux", test))]
fn kwin_fcitx_args<'a>(method: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "--user",
        "--auto-start=no",
        "call",
        "org.fcitx.Fcitx5",
        "/controller",
        "org.fcitx.Fcitx.Controller1",
    ];
    args.extend_from_slice(method);
    args
}

#[cfg(target_os = "linux")]
fn kwin_fcitx_call(method: &[&str]) -> Option<String> {
    let mut cmd = host_command("busctl");
    cmd.args(kwin_fcitx_args(method));
    let timeout = if method.first() == Some(&"SetConfig") {
        12
    } else {
        3
    };
    let out = run_command_with_timeout(cmd, Duration::from_secs(timeout)).ok()?;
    let reply = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && reply != "b false").then_some(reply)
}

#[cfg(any(target_os = "linux", test))]
const KWIN_RIME_DEPLOY: &[&str] = &["SetConfig", "sv", FCITX5_RIME_DEPLOY_CONFIG_URI, "s", ""];

/// With KWin, a restart must never terminate or replace the current process.
/// A missing controller is a reason to re-enter Plasma, not to spawn a daemon.
#[cfg(any(target_os = "linux", test))]
fn reload_kwin_fcitx(
    deploy_rime: bool,
    mut call: impl FnMut(&[&str]) -> bool,
) -> CoreResult<String> {
    if !call(&["ReloadConfig"]) {
        return Err(CoreError::CommandFailed(
            "无法热重载 KWin 托管的 Fcitx5，请注销并重新进入桌面模式。".into(),
        ));
    }
    if deploy_rime && (!call(&["ReloadAddonConfig", "s", "rime"]) || !call(KWIN_RIME_DEPLOY)) {
        return Err(CoreError::CommandFailed(
            "Fcitx5 已热重载，Rime 部署未确认。请检查 Rime 插件，必要时重新登录桌面。".into(),
        ));
    }
    let action = if deploy_rime {
        "并请求部署 Rime 词库"
    } else {
        ""
    };
    Ok(format!(
        "KWin 托管的 Fcitx5 已热重载{action}。若更改尚未生效，请重新登录桌面。"
    ))
}

fn reload_or_start_fcitx5_daemon(
    use_flatpak: bool,
    deploy_rime: bool,
    kwin_managed: bool,
) -> String {
    #[cfg(target_os = "linux")]
    {
        if kwin_managed {
            let _ = notify_kwin_reconfigure();
            thread::sleep(Duration::from_millis(250));
            return reload_kwin_fcitx(deploy_rime, |args| kwin_fcitx_call(args).is_some())
                .unwrap_or_else(|e| e.to_string());
        }

        let (running, _) = probe_fcitx5_runtime_status();
        if running {
            let mut reload = host_command("dbus-send");
            reload.args([
                "--session",
                "--type=method_call",
                "--dest=org.fcitx.Fcitx5",
                "/controller",
                "org.fcitx.Fcitx.Controller1.ReloadConfig",
            ]);
            let _ = run_command_with_timeout(reload, Duration::from_secs(3));

            if deploy_rime {
                let mut rime_reload = host_command("dbus-send");
                rime_reload.args([
                    "--session",
                    "--type=method_call",
                    "--dest=org.fcitx.Fcitx5",
                    "/controller",
                    "org.fcitx.Fcitx.Controller1.ReloadAddonConfig",
                    "string:rime",
                ]);
                let _ = run_command_with_timeout(rime_reload, Duration::from_secs(4));
                let deployed = trigger_rime_dbus_deploy();
                return if deployed {
                    "已推送 Fcitx5 热重载并触发 Rime 雾凇词库重新编译部署。".into()
                } else {
                    "已推送 Fcitx5 热重载（若新词库未生效，请点击「部署词库」或切回桌面重载）。"
                        .into()
                };
            }
            "已向运行中的 Fcitx5 推送热重载信号。".into()
        } else {
            let mut cmd = if use_flatpak {
                let mut c = host_command("flatpak");
                c.args(["run", FLATPAK_FCITX5_ID, "-d"]);
                c
            } else {
                let mut c = host_command("fcitx5");
                c.arg("-d");
                c
            };
            cmd.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            match cmd.spawn() {
                Ok(_) => {
                    let (up, _) = wait_for_fcitx5_dbus_ready(Duration::from_millis(1600));
                    if up && deploy_rime {
                        let _ = trigger_rime_dbus_deploy();
                        "已在后台拉起 Fcitx5 并触发 Rime 词库编译部署。".into()
                    } else {
                        "已在后台拉起 Fcitx5 守护进程。".into()
                    }
                }
                Err(e) => format!("配置已写入，但拉起 Fcitx5 失败（{e}），请重新进入桌面模式。"),
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (use_flatpak, deploy_rime, kwin_managed);
        "配置已写入（非 Linux 预览模式）。".into()
    }
}

/// Explicitly restart Fcitx5 daemon and redeploy Rime schemas.
pub fn restart_ime_daemon(db: &Database, remote_mgr: &RemoteInputManager) -> CoreResult<ImeActionResult> {
    let home = resolve_home_dir();
    let overview = inspect_ime_hub_with_roots(db, &home, remote_mgr.status());
    let use_flatpak = overview.fcitx5_flatpak_installed || !overview.fcitx5_native_installed;
    let has_rime = overview.fcitx5_rime_addon_installed || overview.rime_ice_installed;

    #[cfg(target_os = "linux")]
    {
        if kwin_manages_fcitx(overview.is_wayland, overview.kwin_wayland_ime_configured) {
            let msg = reload_kwin_fcitx(has_rime, |args| kwin_fcitx_call(args).is_some())?;
            let _ = db.record_audit("ime", "reload", "fcitx5", &msg, 0, "ok");
            return Ok(ImeActionResult { ok: true, message: msg, detail: None });
        }

        // Ask running Fcitx5 to exit cleanly via D-Bus first
        let mut exit_cmd = host_command("dbus-send");
        exit_cmd.args([
            "--session",
            "--type=method_call",
            "--dest=org.fcitx.Fcitx5",
            "/controller",
            "org.fcitx.Fcitx.Controller1.Exit",
        ]);
        let _ = run_command_with_timeout(exit_cmd, Duration::from_secs(2));
        thread::sleep(Duration::from_millis(450));

        let mut start_cmd = if use_flatpak {
            let mut c = host_command("flatpak");
            c.args(["run", FLATPAK_FCITX5_ID, "-d", "-r"]);
            c
        } else {
            let mut c = host_command("fcitx5");
            c.args(["-d", "-r"]);
            c
        };
        start_cmd
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        start_cmd
            .spawn()
            .map_err(|e| CoreError::CommandFailed(format!("启动 Fcitx5 失败：{e}")))?;
        let (running, label) = wait_for_fcitx5_dbus_ready(Duration::from_millis(1600));

        let mut rime_deployed = false;
        if running && has_rime {
            let mut reload = host_command("dbus-send");
            reload.args([
                "--session",
                "--type=method_call",
                "--dest=org.fcitx.Fcitx5",
                "/controller",
                "org.fcitx.Fcitx.Controller1.ReloadAddonConfig",
                "string:rime",
            ]);
            let _ = run_command_with_timeout(reload, Duration::from_secs(4));
            rime_deployed = trigger_rime_dbus_deploy();
        }

        let msg = if running {
            if rime_deployed {
                format!("Fcitx5 已重启并完成 Rime 词库部署（{label}）")
            } else {
                format!("Fcitx5 已重启并就绪（{label}）")
            }
        } else {
            "已发送 Fcitx5 启动请求；如托盘未出现图标，请注销并重新进入桌面模式。".into()
        };
        let _ = db.record_audit("ime", "restart", "fcitx5", &msg, 0, "ok");
        Ok(ImeActionResult {
            ok: true,
            message: msg,
            detail: None,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (use_flatpak, has_rime);
        Ok(ImeActionResult {
            ok: true,
            message: "已模拟重启 Fcitx5 并部署 Rime 词库（非 Linux 预览模式）".into(),
            detail: None,
        })
    }
}

/// Explicitly rewrite Rime custom patches and trigger `Controller1.SetConfig`
/// (`fcitx://config/addon/rime/deploy`) via D-Bus.
pub fn deploy_rime_schema(
    db: &Database,
    remote_mgr: &RemoteInputManager,
) -> CoreResult<ImeActionResult> {
    let home = resolve_home_dir();
    let overview = inspect_ime_hub_with_roots(db, &home, remote_mgr.status());
    let use_flatpak = overview.fcitx5_flatpak_installed || !overview.fcitx5_native_installed;
    let rime_dir = if use_flatpak {
        flatpak_fcitx5_rime_dir(&home)
    } else {
        native_fcitx5_rime_dir(&home)
    };
    let fcitx_conf_dir = if use_flatpak {
        flatpak_fcitx5_config_dir(&home).join("conf")
    } else {
        native_fcitx5_config_dir(&home).join("conf")
    };
    ensure_not_symlink(&rime_dir)?;
    fs::create_dir_all(&rime_dir)?;
    ensure_not_symlink(&fcitx_conf_dir)?;
    fs::create_dir_all(&fcitx_conf_dir)?;

    let cfg = load_ime_config(db);
    let rime_addon_cfg = build_fcitx5_rime_addon_config();
    atomic_write_with_backup(&fcitx_conf_dir.join("rime.conf"), rime_addon_cfg.as_bytes())?;
    let def_yaml = build_rime_default_custom_yaml(&cfg);
    atomic_write_with_backup(&rime_dir.join("default.custom.yaml"), def_yaml.as_bytes())?;
    let trad_idx = fs::read_to_string(rime_dir.join("rime_ice.schema.yaml"))
        .ok()
        .and_then(|s| find_rime_switch_index(&s, "traditionalization"))
        .unwrap_or(2);
    let ice_yaml = build_rime_ice_custom_yaml_with_index(&cfg, trad_idx);
    atomic_write_with_backup(&rime_dir.join("rime_ice.custom.yaml"), ice_yaml.as_bytes())?;

    #[cfg(target_os = "linux")]
    {
        let ok = if kwin_manages_fcitx(overview.is_wayland, overview.kwin_wayland_ime_configured) {
            if !overview.fcitx5_running {
                return Err(CoreError::CommandFailed(
                    "未连接到 KWin 托管的 Fcitx5，请重新登录桌面后再部署词库。".into(),
                ));
            }
            kwin_fcitx_call(KWIN_RIME_DEPLOY).is_some()
        } else {
            if !probe_fcitx5_runtime_status().0 {
                let _ = reload_or_start_fcitx5_daemon(use_flatpak, false, false);
                if !wait_for_fcitx5_dbus_ready(Duration::from_millis(1200)).0 {
                    return Err(CoreError::CommandFailed(
                        "Fcitx5 未在运行，无法触发 Rime 词库部署；请先点击「重启」或重新进入桌面模式。".into(),
                    ));
                }
            }
            trigger_rime_dbus_deploy()
        };
        if !ok {
            return Err(CoreError::CommandFailed(
                "调用 Fcitx5 Controller1.SetConfig (addon/rime/deploy) 失败（请确认已安装 Fcitx5 Rime 插件）".into(),
            ));
        }
        let msg = "已触发 Rime 重新编译部署，雾凇拼音词库与左 Shift 配置已生效".to_string();
        let _ = db.record_audit("ime", "deploy_rime", "rime_ice", &msg, 0, "ok");
        Ok(ImeActionResult {
            ok: true,
            message: msg,
            detail: None,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let msg = "已更新 Rime 自定义补丁并模拟触发 Rime 词库部署（非 Linux 预览模式）".to_string();
        let _ = db.record_audit("ime", "deploy_rime", "rime_ice", &msg, 0, "ok");
        Ok(ImeActionResult {
            ok: true,
            message: msg,
            detail: None,
        })
    }
}

/// Enable or cleanly disable LinDeck-managed Chromium / Electron / Flatpak Wayland IME flags.
pub fn configure_chromium_wayland_ime(db: &Database, enable: bool) -> CoreResult<ImeActionResult> {
    let home = resolve_home_dir();
    let touched = sync_chromium_wayland_ime_flags_with_roots(&home, enable)?;
    let mut cfg = load_ime_config(db);
    cfg.chromium_wayland_ime_flags = enable;
    let _ = save_ime_config(db, &cfg)?;

    let msg = if enable {
        format!(
            "已为 {} 个浏览器/Electron 配置写入 Wayland 输入法参数（重启浏览器生效）",
            touched.len()
        )
    } else if touched.is_empty() {
        "未发现需要清理的浏览器 Wayland 输入法参数".to_string()
    } else {
        format!(
            "已安全移除 {} 个浏览器/Electron 配置文件中的 LinDeck Wayland 输入法参数",
            touched.len()
        )
    };
    let detail = if touched.is_empty() {
        None
    } else {
        Some(touched.join("、"))
    };
    let _ = db.record_audit(
        "ime",
        "chromium_wayland_ime",
        if enable { "enable" } else { "disable" },
        &msg,
        0,
        "ok",
    );
    Ok(ImeActionResult {
        ok: true,
        message: msg,
        detail,
    })
}

/// Launch `fcitx5-configtool` GUI for power users.
pub fn open_fcitx5_configtool(db: &Database, remote_mgr: &RemoteInputManager) -> CoreResult<ImeActionResult> {
    let home = resolve_home_dir();
    let overview = inspect_ime_hub_with_roots(db, &home, remote_mgr.status());

    #[cfg(target_os = "linux")]
    {
        let mut cmd = if overview.fcitx5_flatpak_installed {
            let mut c = host_command("flatpak");
            c.args(["run", "--command=fcitx5-configtool", FLATPAK_FCITX5_ID]);
            c
        } else if overview.fcitx5_native_installed {
            host_command("fcitx5-configtool")
        } else {
            return Err(CoreError::InvalidInput(
                "请先安装 Fcitx5 中文输入法后再打开高级配置界面".into(),
            ));
        };
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        cmd.spawn()
            .map_err(|e| CoreError::CommandFailed(format!("无法打开 Fcitx5 配置界面：{e}")))?;

        Ok(ImeActionResult {
            ok: true,
            message: "已打开 Fcitx5 高级配置窗口".into(),
            detail: None,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = overview;
        Ok(ImeActionResult {
            ok: true,
            message: "已请求打开 Fcitx5 高级配置（非 Linux 预览模式）".into(),
            detail: None,
        })
    }
}

// ==================== One-Click Background Installer ====================

#[cfg(target_os = "linux")]
fn is_gitcode_direct_host(host: &str) -> bool {
    host == "gitcode.com"
        || host.ends_with(".gitcode.com")
        || host == "gitcode.net"
        || host.ends_with(".gitcode.net")
        || host.ends_with(".myhuaweicloud.com")
        || host.ends_with(".huaweicloud.com")
        || host.ends_with(".aliyuncs.com")
}

#[cfg(target_os = "linux")]
fn curl_download_https_allowlisted(
    url: &str,
    dest: &Path,
    allowed_hosts: &[&str],
    max_bytes: u64,
) -> CoreResult<u64> {
    let mut current_url = url.trim().to_string();

    // Step 1: Resolve every redirect hop via `GET -r 0-0 --max-redirs 0` (GitCode's ELB answers
    // HEAD `-I` with synthetic 200 OK without Location, whereas GET returns the real 302).
    // Every hop is strictly validated against HTTPS-443 + `allowed_hosts`.
    let mut final_url: Option<String> = None;
    for _hop in 0..=8 {
        let host = validate_ime_download_url(&current_url, allowed_hosts)?;
        let mut probe = host_command("curl");
        if is_gitcode_direct_host(&host) {
            probe.args(["--noproxy", "*"]);
        }
        probe.args([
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
            "12",
            "--max-time",
            "25",
            "-A",
            "LinDeck-IME/1.0",
            current_url.as_str(),
        ]);
        let out = run_command_with_timeout(probe, Duration::from_secs(30))
            .map_err(|e| CoreError::CommandFailed(format!("探测下载跳转失败：{e}")))?;
        if !out.status.success() {
            let err = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
            return Err(CoreError::CommandFailed(format!("探测下载源失败：{err}")));
        }

        let header_str = String::from_utf8_lossy(&out.stdout);
        let (code, loc) = parse_http_redirect_header(&header_str);
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            let Some(raw_loc) = loc else {
                return Err(CoreError::CommandFailed(format!(
                    "下载源返回 HTTP {code} 但缺少 Location 跳转头"
                )));
            };
            let next = resolve_runtime_redirect_url(&current_url, &raw_loc)?;
            validate_ime_download_url(&next, allowed_hosts)?;
            current_url = next;
            continue;
        }
        if matches!(code, 200 | 206) {
            final_url = Some(current_url);
            break;
        }
        return Err(CoreError::CommandFailed(format!(
            "下载源返回异常 HTTP 状态码 {code}"
        )));
    }

    let target_url = final_url.ok_or_else(|| CoreError::CommandFailed("重定向次数过多".into()))?;
    let final_host = validate_ime_download_url(&target_url, allowed_hosts)?;

    // Step 2: Download from the final validated URL with `--max-redirs 0` (never follow unvalidated hops)
    let tmp = dest.with_extension("part");
    let _ = fs::remove_file(&tmp);
    ensure_not_symlink(&tmp)?;
    let max_bytes_str = max_bytes.to_string();
    let tmp_str = tmp.to_string_lossy().to_string();
    let mut dl = host_command("curl");
    if is_gitcode_direct_host(&final_host) {
        dl.args(["--noproxy", "*"]);
    }
    dl.args([
        "-sS",
        "--fail",
        "--max-redirs",
        "0",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--http1.1",
        "--connect-timeout",
        "15",
        "--max-time",
        "180",
        "--max-filesize",
        max_bytes_str.as_str(),
        "-A",
        "LinDeck-IME/1.0",
        "-o",
        tmp_str.as_str(),
        target_url.as_str(),
    ]);
    let out = run_command_with_timeout(dl, Duration::from_secs(190)).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        CoreError::CommandFailed(format!("下载失败：{e}"))
    })?;
    if !out.status.success() {
        let _ = fs::remove_file(&tmp);
        let err = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        return Err(CoreError::CommandFailed(format!("下载失败：{err}")));
    }

    let size = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if size == 0 || size > max_bytes {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::CommandFailed(format!(
            "下载文件大小异常（{size} 字节）"
        )));
    }
    fs::rename(&tmp, dest)?;
    Ok(size)
}

#[cfg(target_os = "linux")]
fn download_and_install_rime_ice(
    home_dir: &Path,
    data_dir: &Path,
    use_flatpak: bool,
    task_id: &str,
) -> CoreResult<String> {
    let cache_dir = data_dir.join("ime-cache");
    fs::create_dir_all(&cache_dir)?;
    let manifest_path = cache_dir.join(IME_ASSETS_MANIFEST_FILE);
    let zip_path = cache_dir.join(RIME_ICE_ASSET_NAME);

    let allowed_hosts: &[&str] = &[
        "gitcode.com",
        "raw.gitcode.com",
        "cdn-static.gitcode.com",
        "gitcode.net",
        "myhuaweicloud.com",
        "huaweicloud.com",
        "aliyuncs.com",
        "github.com",
        "githubusercontent.com",
        "codeload.github.com",
    ];

    set_task_progress(
        true,
        task_id,
        "download_rime_ice",
        62.0,
        "正在探测雾凇拼音 (rime-ice) 国内镜像清单…",
        None,
        false,
    );

    let manifest_urls = [
        format!(
            "https://gitcode.com/{IME_MIRROR_GITCODE_REPO}/releases/download/{IME_ASSETS_TAG}/{IME_ASSETS_MANIFEST_FILE}"
        ),
        format!(
            "https://github.com/{IME_MIRROR_GITHUB_REPO}/releases/download/{IME_ASSETS_TAG}/{IME_ASSETS_MANIFEST_FILE}"
        ),
    ];

    let mut manifest: Option<ImeAssetsManifest> = None;
    for url in &manifest_urls {
        if curl_download_https_allowlisted(url, &manifest_path, allowed_hosts, 512 * 1024).is_ok() {
            if let Ok(raw) = fs::read_to_string(&manifest_path) {
                if let Ok(parsed) = serde_json::from_str::<ImeAssetsManifest>(&raw) {
                    if !parsed.sha256.is_empty() {
                        manifest = Some(parsed);
                        break;
                    }
                }
            }
        }
    }

    // Build prioritized download candidates: GitCode CN direct -> GitHub mirror -> Upstream rime-ice main.zip
    let mut candidates: Vec<(String, Option<String>, String)> = Vec::new();
    if let Some(ref m) = manifest {
        let ver = if m.rime_ice_version.is_empty() {
            "latest".to_string()
        } else {
            m.rime_ice_version.clone()
        };
        if let Some(ref u) = m.download_url_gitcode {
            if !u.trim().is_empty() {
                candidates.push((u.clone(), Some(m.sha256.clone()), format!("GitCode 国内镜像 ({ver})")));
            }
        }
        candidates.push((
            format!(
                "https://gitcode.com/{IME_MIRROR_GITCODE_REPO}/releases/download/{IME_ASSETS_TAG}/{RIME_ICE_ASSET_NAME}"
            ),
            Some(m.sha256.clone()),
            format!("GitCode 国内直连 ({ver})"),
        ));
        if let Some(ref u) = m.download_url_github {
            if !u.trim().is_empty() {
                candidates.push((u.clone(), Some(m.sha256.clone()), format!("GitHub 镜像 ({ver})")));
            }
        }
        candidates.push((
            format!(
                "https://github.com/{IME_MIRROR_GITHUB_REPO}/releases/download/{IME_ASSETS_TAG}/{RIME_ICE_ASSET_NAME}"
            ),
            Some(m.sha256.clone()),
            format!("GitHub 镜像 ({ver})"),
        ));
    } else {
        candidates.push((
            format!(
                "https://gitcode.com/{IME_MIRROR_GITCODE_REPO}/releases/download/{IME_ASSETS_TAG}/{RIME_ICE_ASSET_NAME}"
            ),
            None,
            "GitCode 国内镜像".into(),
        ));
        candidates.push((
            format!(
                "https://github.com/{IME_MIRROR_GITHUB_REPO}/releases/download/{IME_ASSETS_TAG}/{RIME_ICE_ASSET_NAME}"
            ),
            None,
            "GitHub 镜像".into(),
        ));
    }
    candidates.push((
        RIME_ICE_UPSTREAM_ZIP_URL.to_string(),
        None,
        "GitHub 上游 iDvel/rime-ice".into(),
    ));

    let mut downloaded_source: Option<(String, Option<String>)> = None;
    let mut last_err = String::new();

    for (url, expected_sha, label) in &candidates {
        set_task_progress(
            true,
            task_id,
            "download_rime_ice",
            68.0,
            format!("正在下载雾凇拼音词库：{label}…"),
            None,
            false,
        );
        match curl_download_https_allowlisted(url, &zip_path, allowed_hosts, MAX_RIME_ICE_ZIP_BYTES)
        {
            Ok(size) if size >= MIN_RIME_ICE_ZIP_BYTES => {
                let actual_sha = compute_file_sha256_hex(&zip_path)?;
                if let Some(ref exp) = expected_sha {
                    if !ct_eq_sha256(&actual_sha, exp) {
                        last_err = format!("{label} SHA-256 校验不匹配");
                        let _ = fs::remove_file(&zip_path);
                        continue;
                    }
                }
                downloaded_source = Some((label.clone(), Some(actual_sha)));
                break;
            }
            Ok(size) => {
                last_err = format!("{label} 压缩包体积过小（{size} 字节）");
                let _ = fs::remove_file(&zip_path);
            }
            Err(e) => {
                last_err = format!("{label}: {e}");
            }
        }
    }

    let (source_label, sha_hex) = downloaded_source.ok_or_else(|| {
        CoreError::CommandFailed(format!(
            "下载雾凇拼音词库失败（已尝试国内镜像与上游源）：{last_err}"
        ))
    })?;

    set_task_progress(
        true,
        task_id,
        "extract_rime_ice",
        82.0,
        "正在安全校验并解压雾凇拼音词库至 Rime 目录…",
        None,
        false,
    );

    let rime_dir = if use_flatpak {
        flatpak_fcitx5_rime_dir(home_dir)
    } else {
        native_fcitx5_rime_dir(home_dir)
    };
    ensure_not_symlink(&rime_dir)?;
    fs::create_dir_all(&rime_dir)?;

    let zip_str = zip_path.to_string_lossy().to_string();
    let rime_str = rime_dir.to_string_lossy().to_string();
    let mut py = host_command("python3");
    py.args(["-c", RIME_SAFE_EXTRACT_PY, zip_str.as_str(), rime_str.as_str()]);
    let out = run_command_with_timeout(py, Duration::from_secs(60))
        .map_err(|e| CoreError::CommandFailed(format!("解压雾凇拼音失败：{e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(CoreError::CommandFailed(format!(
            "解压雾凇拼音校验失败：{stderr}"
        )));
    }

    let version = manifest
        .as_ref()
        .map(|m| m.rime_ice_version.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| Utc::now().format("%Y.%m.%d").to_string());

    let meta = RimeIceMeta {
        version: version.clone(),
        source: source_label.clone(),
        sha256: sha_hex,
        installed_at: Utc::now().to_rfc3339(),
    };
    if let Ok(meta_json) = serde_json::to_string_pretty(&meta) {
        let _ = atomic_write_with_backup(&rime_dir.join(RIME_ICE_META_FILE), meta_json.as_bytes());
    }
    let _ = fs::remove_file(&zip_path);
    Ok(format!("雾凇拼音 {version}（来源：{source_label}）"))
}

/// Start asynchronous one-click Fcitx5 + 雾凇拼音 / 中文拼音 setup.
pub fn start_ime_setup(db: Arc<Database>, req: ImeSetupRequest) -> CoreResult<ImeActionResult> {
    {
        let guard = task_state().lock();
        if guard.active {
            return Err(CoreError::InvalidInput(
                "当前已有输入法安装任务正在执行，请等待完成".into(),
            ));
        }
    }

    let engine_choice = match req.engine.trim() {
        "pinyin" => "pinyin".to_string(),
        "both" => "both".to_string(),
        _ => "rime_ice".to_string(),
    };
    let install_corekeyboard = req.install_corekeyboard;

    let mut cfg = load_ime_config(&db);
    cfg.engine = if engine_choice == "pinyin" {
        "pinyin".into()
    } else {
        "rime_ice".into()
    };
    if let Some(ref st) = req.shift_toggle_mode {
        cfg.shift_toggle_mode = st.clone();
    }
    let cfg = save_ime_config(&db, &cfg)?;

    let task_id = format!("ime-{}", Uuid::new_v4().simple());
    set_task_progress(
        true,
        &task_id,
        "prepare",
        4.0,
        "正在检查 SteamOS Flatpak 与 Flathub 软件源…",
        None,
        false,
    );

    let tid = task_id.clone();
    thread::spawn(move || {
        #[cfg(target_os = "linux")]
        {
            let res: CoreResult<String> = (|| {
                let home = resolve_home_dir();
                let data_dir = resolve_data_dir();
                let is_wayland = std::env::var("XDG_SESSION_TYPE")
                    .map(|s| s.trim().eq_ignore_ascii_case("wayland"))
                    .unwrap_or_else(|_| std::env::var_os("WAYLAND_DISPLAY").is_some());

                if !command_exists_on_host("flatpak") {
                    return Err(CoreError::CommandFailed(
                        "系统未检测到 flatpak 命令，无法自动安装沙盒版 Fcitx5".into(),
                    ));
                }

                // 1. Detect existing Flathub scope (do NOT modify existing system remote!)
                let mut rem_cmd = host_command("flatpak");
                rem_cmd.args(["remotes", "--columns=name,options,url"]);
                let (mut scope, _) = run_command_with_timeout(rem_cmd, Duration::from_secs(5))
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| parse_flatpak_remotes_output(&String::from_utf8_lossy(&o.stdout)))
                    .unwrap_or((None, None));

                if scope.is_none() {
                    set_task_progress(
                        true,
                        &tid,
                        "flathub",
                        10.0,
                        "正在添加用户级 Flathub 软件源（免密码）…",
                        None,
                        false,
                    );
                    let mut add_cmd = host_command("flatpak");
                    add_cmd.args([
                        "remote-add",
                        "--user",
                        "--if-not-exists",
                        "flathub",
                        FLATHUB_REPO_URL,
                    ]);
                    let out = run_command_with_timeout(add_cmd, Duration::from_secs(30))
                        .map_err(|e| CoreError::CommandFailed(format!("添加 Flathub 失败：{e}")))?;
                    if !out.status.success() {
                        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        return Err(CoreError::CommandFailed(format!(
                            "添加 Flathub 软件源失败：{err}"
                        )));
                    }
                    scope = Some("user".into());
                }

                // 2. Build Flatpak package install list
                let want_rime = engine_choice == "rime_ice" || engine_choice == "both";
                let want_pinyin = engine_choice == "pinyin" || engine_choice == "both";

                let mut pkgs: Vec<(&str, &str, f64)> = vec![(
                    FLATPAK_FCITX5_ID,
                    "Fcitx5 中文输入法主程序",
                    32.0,
                )];
                if want_rime {
                    pkgs.push((
                        FLATPAK_FCITX5_RIME_ID,
                        "Fcitx5 Rime 引擎插件（雾凇拼音底座）",
                        48.0,
                    ));
                }
                if want_pinyin {
                    pkgs.push((
                        FLATPAK_FCITX5_CHINESE_ID,
                        "Fcitx5 中文拼音插件 (ChineseAddons)",
                        54.0,
                    ));
                }
                if install_corekeyboard {
                    pkgs.push((
                        FLATPAK_COREKEYBOARD_ID,
                        "CoreKeyboard 桌面悬浮软键盘",
                        58.0,
                    ));
                }

                // Recompute `scope_flag` on EVERY iteration so if `--system` falls back to `--user`,
                // Fcitx5 and all its Rime/ChineseAddons extensions stay in the SAME Flatpak scope!
                for (idx, (pkg_id, label, pct)) in pkgs.iter().copied().enumerate() {
                    let scope_flag = if scope.as_deref() == Some("user") {
                        "--user"
                    } else {
                        "--system"
                    };
                    set_task_progress(
                        true,
                        &tid,
                        "flatpak_install",
                        pct,
                        format!("正在通过 Flatpak 安装 {label}（{pkg_id}）…"),
                        None,
                        false,
                    );
                    let mut inst = host_command("flatpak");
                    inst.args(["install", scope_flag, "-y", "--noninteractive", "flathub", pkg_id]);
                    let out = run_command_with_timeout(inst, Duration::from_secs(420))
                        .map_err(|e| CoreError::CommandFailed(format!("安装 {pkg_id} 超时或失败：{e}")))?;
                    if !out.status.success() {
                        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        // Retry with --user if system scope lacked polkit auth on non-SteamOS distro
                        if scope_flag == "--system"
                            && (stderr.contains("permission")
                                || stderr.contains("polkit")
                                || stderr.contains("Not authorized"))
                        {
                            let mut add_u = host_command("flatpak");
                            add_u.args([
                                "remote-add",
                                "--user",
                                "--if-not-exists",
                                "flathub",
                                FLATHUB_REPO_URL,
                            ]);
                            let _ = run_command_with_timeout(add_u, Duration::from_secs(20));

                            // If a previous package (e.g. Fcitx5 base app) was installed under --system,
                            // ensure the base app also exists under --user so addon extensions mount cleanly.
                            if idx > 0 && pkg_id != FLATPAK_COREKEYBOARD_ID {
                                let mut base_u = host_command("flatpak");
                                base_u.args([
                                    "install",
                                    "--user",
                                    "-y",
                                    "--noninteractive",
                                    "flathub",
                                    FLATPAK_FCITX5_ID,
                                ]);
                                let _ = run_command_with_timeout(base_u, Duration::from_secs(420));
                            }

                            let mut inst_u = host_command("flatpak");
                            inst_u.args(["install", "--user", "-y", "--noninteractive", "flathub", pkg_id]);
                            let out_u = run_command_with_timeout(inst_u, Duration::from_secs(420))
                                .map_err(|e| CoreError::CommandFailed(format!("安装 {pkg_id} 失败：{e}")))?;
                            if !out_u.status.success() {
                                let err_u = String::from_utf8_lossy(&out_u.stderr).trim().to_string();
                                return Err(CoreError::CommandFailed(format!(
                                    "安装 {label} 失败：{err_u}"
                                )));
                            }
                            scope = Some("user".into());
                        } else {
                            return Err(CoreError::CommandFailed(format!(
                                "安装 {label} 失败（请检查网络连接或稍后重试）：{stderr}"
                            )));
                        }
                    }
                }

                // 3. Download & extract 雾凇拼音 (rime-ice) if requested
                let mut rime_note = String::new();
                if want_rime {
                    rime_note = download_and_install_rime_ice(&home, &data_dir, true, &tid)?;
                }

                // 4. Write golden Fcitx5 + Rime + Plasma env + environment.d + Wayland/X11 startup hooks
                set_task_progress(
                    true,
                    &tid,
                    "configure",
                    90.0,
                    "正在写入左 Shift 中英切换配置、会话环境变量与开机自启…",
                    None,
                    false,
                );
                write_ime_config_files_with_roots(
                    &home,
                    &cfg,
                    true,
                    scope.as_deref(),
                    want_rime,
                    want_pinyin,
                    is_wayland,
                )?;

                // 5. Start or reload Fcitx5 immediately and trigger Rime deploy via Controller1.SetConfig
                set_task_progress(
                    true,
                    &tid,
                    "start_daemon",
                    96.0,
                    "正在应用 Fcitx5 配置与词库设置…",
                    None,
                    false,
                );
                let daemon_note = reload_or_start_fcitx5_daemon(
                    true, want_rime, kwin_manages_fcitx(is_wayland, true),
                );
                let summary = if rime_note.is_empty() {
                    format!("Fcitx5 中文输入法已安装并配置完成！{daemon_note}")
                } else {
                    format!("Fcitx5 + {rime_note} 已安装配置完成！{daemon_note}")
                };
                let _ = db.record_audit("ime", "setup", &engine_choice, &summary, 0, "ok");
                Ok(summary)
            })();

            match res {
                Ok(msg) => set_task_progress(false, &tid, "done", 100.0, msg, None, true),
                Err(e) => set_task_progress(
                    false,
                    &tid,
                    "error",
                    0.0,
                    format!("安装未完成：{e}"),
                    Some(e.to_string()),
                    false,
                ),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (db, engine_choice, install_corekeyboard, cfg);
            set_task_progress(
                false,
                &tid,
                "done",
                100.0,
                "非 Linux 预览环境：已跳过系统 Flatpak 安装。",
                None,
                true,
            );
        }
    });

    Ok(ImeActionResult {
        ok: true,
        message: "已启动 Fcitx5 中文输入法一键安装任务".into(),
        detail: Some(task_id),
    })
}

/// Install or launch desktop floating touch keyboard (`org.cubocore.CoreKeyboard`).
pub fn manage_corekeyboard(db: &Database, action: &str) -> CoreResult<ImeActionResult> {
    #[cfg(target_os = "linux")]
    {
        match action {
            "launch" => {
                let mut cmd = host_command("flatpak");
                cmd.args(["run", FLATPAK_COREKEYBOARD_ID])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                cmd.spawn().map_err(|e| {
                    CoreError::CommandFailed(format!("拉起 CoreKeyboard 失败：{e}"))
                })?;
                Ok(ImeActionResult {
                    ok: true,
                    message: "已唤起 CoreKeyboard 桌面悬浮软键盘".into(),
                    detail: None,
                })
            }
            "install" => {
                let mut rem = host_command("flatpak");
                rem.args(["remotes", "--columns=name,options,url"]);
                let (mut scope, _) = run_command_with_timeout(rem, Duration::from_secs(4))
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| parse_flatpak_remotes_output(&String::from_utf8_lossy(&o.stdout)))
                    .unwrap_or((None, None));
                if scope.is_none() {
                    let mut add_cmd = host_command("flatpak");
                    add_cmd.args([
                        "remote-add",
                        "--user",
                        "--if-not-exists",
                        "flathub",
                        FLATHUB_REPO_URL,
                    ]);
                    let out = run_command_with_timeout(add_cmd, Duration::from_secs(30))
                        .map_err(|e| CoreError::CommandFailed(format!("添加 Flathub 失败：{e}")))?;
                    if !out.status.success() {
                        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        return Err(CoreError::CommandFailed(format!(
                            "添加 Flathub 软件源失败：{err}"
                        )));
                    }
                    scope = Some("user".into());
                }
                let scope_flag = if scope.as_deref() == Some("user") {
                    "--user"
                } else {
                    "--system"
                };
                let mut cmd = host_command("flatpak");
                cmd.args([
                    "install",
                    scope_flag,
                    "-y",
                    "--noninteractive",
                    "flathub",
                    FLATPAK_COREKEYBOARD_ID,
                ]);
                let out = run_command_with_timeout(cmd, Duration::from_secs(240))
                    .map_err(|e| CoreError::CommandFailed(format!("安装 CoreKeyboard 失败：{e}")))?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if scope_flag == "--system"
                        && (err.contains("permission")
                            || err.contains("polkit")
                            || err.contains("Not authorized"))
                    {
                        let mut add_u = host_command("flatpak");
                        add_u.args([
                            "remote-add",
                            "--user",
                            "--if-not-exists",
                            "flathub",
                            FLATHUB_REPO_URL,
                        ]);
                        let _ = run_command_with_timeout(add_u, Duration::from_secs(20));
                        let mut retry = host_command("flatpak");
                        retry.args([
                            "install",
                            "--user",
                            "-y",
                            "--noninteractive",
                            "flathub",
                            FLATPAK_COREKEYBOARD_ID,
                        ]);
                        let out_u = run_command_with_timeout(retry, Duration::from_secs(240))
                            .map_err(|e| CoreError::CommandFailed(format!("安装 CoreKeyboard 失败：{e}")))?;
                        if !out_u.status.success() {
                            let err_u = String::from_utf8_lossy(&out_u.stderr).trim().to_string();
                            return Err(CoreError::CommandFailed(format!(
                                "安装 CoreKeyboard 失败：{err_u}"
                            )));
                        }
                    } else {
                        return Err(CoreError::CommandFailed(format!(
                            "安装 CoreKeyboard 失败：{err}"
                        )));
                    }
                }
                let _ = db.record_audit(
                    "ime",
                    "corekeyboard_install",
                    FLATPAK_COREKEYBOARD_ID,
                    "已安装 CoreKeyboard 桌面悬浮软键盘",
                    0,
                    "ok",
                );
                Ok(ImeActionResult {
                    ok: true,
                    message: "CoreKeyboard 桌面悬浮软键盘安装完成，点击「立即唤起软键盘」即可使用".into(),
                    detail: None,
                })
            }
            "uninstall" => {
                let mut removed = false;
                for scope_flag in ["--user", "--system"] {
                    let mut cmd = host_command("flatpak");
                    cmd.args([
                        "uninstall",
                        scope_flag,
                        "-y",
                        "--noninteractive",
                        FLATPAK_COREKEYBOARD_ID,
                    ]);
                    if let Ok(out) = run_command_with_timeout(cmd, Duration::from_secs(60)) {
                        if out.status.success() {
                            removed = true;
                        }
                    }
                }
                let _ = db.record_audit(
                    "ime",
                    "corekeyboard_uninstall",
                    FLATPAK_COREKEYBOARD_ID,
                    if removed {
                        "已卸载 CoreKeyboard 桌面悬浮软键盘"
                    } else {
                        "已尝试卸载 CoreKeyboard"
                    },
                    0,
                    "ok",
                );
                Ok(ImeActionResult {
                    ok: true,
                    message: if removed {
                        "已卸载 CoreKeyboard 桌面悬浮软键盘".into()
                    } else {
                        "未检测到可卸载的 CoreKeyboard Flatpak 包".into()
                    },
                    detail: None,
                })
            }
            _ => Err(CoreError::InvalidInput("未知的 CoreKeyboard 操作".into())),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = db;
        let msg = match action {
            "install" => "非 Linux 预览模式：已模拟安装 CoreKeyboard",
            "launch" => "非 Linux 预览模式：已模拟唤起 CoreKeyboard",
            "uninstall" => "非 Linux 预览模式：已模拟卸载 CoreKeyboard",
            _ => return Err(CoreError::InvalidInput("未知的 CoreKeyboard 操作".into())),
        };
        Ok(ImeActionResult {
            ok: true,
            message: msg.into(),
            detail: None,
        })
    }
}

/// Safely revert LinDeck's Plasma env/autostart/kwinrc hooks and optionally uninstall Flatpak Fcitx5.
pub fn uninstall_or_restore_ime(
    db: &Database,
    remove_flatpak: bool,
    remove_rime_data: bool,
) -> CoreResult<ImeActionResult> {
    let home = resolve_home_dir();
    uninstall_or_restore_ime_with_roots(&home, remove_flatpak, remove_rime_data)?;

    let msg: String = if remove_flatpak {
        "已彻底还原系统输入法钩子并卸载 Flatpak 版 Fcitx5，注销重进桌面模式即可恢复原状".into()
    } else {
        "已移除 LinDeck 输入法环境变量与自启动钩子（保留词库与包），注销重进桌面模式生效".into()
    };
    let _ = db.record_audit(
        "ime",
        "restore",
        if remove_flatpak { "uninstall" } else { "hooks_only" },
        &msg,
        0,
        "ok",
    );
    Ok(ImeActionResult {
        ok: true,
        message: msg,
        detail: None,
    })
}

pub fn uninstall_or_restore_ime_with_roots(
    home_dir: &Path,
    remove_flatpak: bool,
    remove_rime_data: bool,
) -> CoreResult<()> {
    // 1. Stop Fcitx5 daemon if running
    #[cfg(target_os = "linux")]
    {
        let mut exit_cmd = host_command("dbus-send");
        exit_cmd.args([
            "--session",
            "--type=method_call",
            "--dest=org.fcitx.Fcitx5",
            "/controller",
            "org.fcitx.Fcitx.Controller1.Exit",
        ]);
        let _ = run_command_with_timeout(exit_cmd, Duration::from_secs(2));
    }

    // 2. Remove LinDeck-managed Plasma env script, systemd environment.d conf, & managed autostart entry
    let env_path = plasma_env_script_path(home_dir);
    if env_path.is_file() {
        let _ = fs::remove_file(&env_path);
    }

    let sysd_env_path = systemd_env_conf_path(home_dir);
    if sysd_env_path.is_file() {
        let _ = fs::remove_file(&sysd_env_path);
    }

    // Preserve user-authored autostart entries unless managed by LinDeck or fully uninstalling Flatpak
    let autostart_path = autostart_desktop_path(home_dir);
    if autostart_path.is_file() {
        let is_managed = fs::read_to_string(&autostart_path)
            .map(|c| c.contains(LINDECK_MANAGED_MARKER))
            .unwrap_or(false);
        if is_managed || remove_flatpak {
            let _ = fs::remove_file(&autostart_path);
        }
    }

    // 2b. Clean any LinDeck-managed Chromium/Electron Wayland IME flags while keeping user flags
    let _ = sync_chromium_wayland_ime_flags_with_roots(home_dir, false);

    // 3. Clean KWin Wayland InputMethod entry if present & notify KWin
    let kwin = kwinrc_path(home_dir);
    let mut cleaned_kwin = false;
    if kwin.is_file() {
        if let Ok(existing) = fs::read_to_string(&kwin) {
            if is_kwinrc_fcitx5_configured(&existing) {
                let cleaned = patch_kwinrc_wayland_ime(&existing, None);
                if atomic_write_with_backup(&kwin, cleaned.as_bytes()).is_ok() {
                    cleaned_kwin = true;
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    if cleaned_kwin {
        let _ = notify_kwin_reconfigure();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = cleaned_kwin;

    // 4. Optional Flatpak uninstall across both --user and --system scopes
    #[cfg(target_os = "linux")]
    if remove_flatpak && command_exists_on_host("flatpak") {
        for pkg in [
            FLATPAK_FCITX5_RIME_ID,
            FLATPAK_FCITX5_CHINESE_ID,
            FLATPAK_FCITX5_ID,
        ] {
            for scope_flag in ["--user", "--system"] {
                let mut cmd = host_command("flatpak");
                cmd.args(["uninstall", scope_flag, "-y", "--noninteractive", pkg]);
                let _ = run_command_with_timeout(cmd, Duration::from_secs(60));
            }
        }
    }

    // 5. Optional Rime data removal
    if remove_rime_data {
        let fp_rime = flatpak_fcitx5_rime_dir(home_dir);
        if fp_rime.is_dir() && !fp_rime.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(true) {
            let _ = fs::remove_dir_all(&fp_rime);
        }
    }

    Ok(())
}

// ==================== Pure-LAN Phone QR Remote Keyboard Server ====================

struct RemoteSessionShared {
    token: String,
    port: u16,
    selected_ip: String,
    url: String,
    qr_size: usize,
    qr_svg_path: String,
    available_ips: Vec<LanIpCandidate>,
    clipboard_backend: String,
    key_injection_backend: String,
    key_injection_available: bool,
    terminal_mode_default: bool,
    stop_flag: AtomicBool,
    active_connections: AtomicUsize,
    sent_count: AtomicUsize,
    req_counter: AtomicU64,
    recent_items: Mutex<VecDeque<RemoteInputHistoryItem>>,
    last_client_seen_at: Mutex<Option<String>>,
    last_error: Mutex<Option<String>>,
}

struct RunningRemoteServer {
    shared: Arc<RemoteSessionShared>,
    accept_thread: Option<JoinHandle<()>>,
}

pub struct RemoteInputManager {
    inner: Mutex<Option<RunningRemoteServer>>,
}

impl Default for RemoteInputManager {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteInputManager {
    /// Default OFF: allocates zero sockets and spawns zero threads.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    pub fn status(&self) -> RemoteInputStatus {
        let live_ips = filter_remote_lan_candidates(detect_lan_ipv4_candidates());
        let guard = self.inner.lock();
        if let Some(ref srv) = *guard {
            let s = &srv.shared;
            let available_ips = if live_ips.is_empty() {
                s.available_ips.clone()
            } else {
                live_ips
            };
            RemoteInputStatus {
                running: !s.stop_flag.load(Ordering::Relaxed),
                port: s.port,
                selected_ip: Some(s.selected_ip.clone()),
                url: Some(s.url.clone()),
                qr_size: s.qr_size,
                qr_svg_path: s.qr_svg_path.clone(),
                available_ips,
                clipboard_backend: s.clipboard_backend.clone(),
                key_injection_backend: s.key_injection_backend.clone(),
                key_injection_available: s.key_injection_available,
                sent_count: s.sent_count.load(Ordering::Relaxed),
                recent_items: s.recent_items.lock().iter().cloned().collect(),
                last_client_seen_at: s.last_client_seen_at.lock().clone(),
                last_error: s.last_error.lock().clone(),
            }
        } else {
            let is_wayland = std::env::var("XDG_SESSION_TYPE")
                .map(|s| s.trim().eq_ignore_ascii_case("wayland"))
                .unwrap_or_else(|_| std::env::var_os("WAYLAND_DISPLAY").is_some());
            let (clip, inj, inj_ok) = detect_clipboard_and_injection_backends(is_wayland);
            RemoteInputStatus {
                running: false,
                available_ips: live_ips,
                clipboard_backend: clip,
                key_injection_backend: inj,
                key_injection_available: inj_ok,
                ..Default::default()
            }
        }
    }

    pub fn clear_history(&self) -> RemoteInputStatus {
        {
            let guard = self.inner.lock();
            if let Some(ref srv) = *guard {
                srv.shared.recent_items.lock().clear();
                srv.shared.sent_count.store(0, Ordering::Relaxed);
                *srv.shared.last_error.lock() = None;
            }
        }
        self.status()
    }

    pub fn start(
        &self,
        preferred_ip: Option<String>,
        terminal_mode_default: bool,
    ) -> CoreResult<RemoteInputStatus> {
        let _ = self.stop();

        let available_ips = filter_remote_lan_candidates(detect_lan_ipv4_candidates());
        let selected_ip = preferred_ip
            .as_deref()
            .map(str::trim)
            .filter(|ip| available_ips.iter().any(|c| c.ip == *ip))
            .map(ToOwned::to_owned)
            .or_else(|| available_ips.first().map(|c| c.ip.clone()))
            .ok_or_else(|| {
                CoreError::InvalidInput(
                    "未检测到可用的局域网 IPv4 地址，请确认 Steam Deck 已连接 Wi-Fi 或有线网".into(),
                )
            })?;

        let listener = TcpListener::bind("0.0.0.0:0").map_err(|e| {
            CoreError::CommandFailed(format!("无法启动局域网扫码键盘服务：{e}"))
        })?;
        listener.set_nonblocking(true).map_err(|e| {
            CoreError::CommandFailed(format!("配置监听套接字失败：{e}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| CoreError::CommandFailed(format!("获取监听端口失败：{e}")))?
            .port();

        // 256-bit ephemeral URL token (two UUID v4 values concatenated in hex)
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let url = format!("http://{selected_ip}:{port}/?t={token}");
        let (qr_size, qr_svg_path) = generate_qr_svg_path(&url)?;

        let is_wayland = std::env::var("XDG_SESSION_TYPE")
            .map(|s| s.trim().eq_ignore_ascii_case("wayland"))
            .unwrap_or_else(|_| std::env::var_os("WAYLAND_DISPLAY").is_some());
        let (clipboard_backend, key_injection_backend, key_injection_available) =
            detect_clipboard_and_injection_backends(is_wayland);

        let shared = Arc::new(RemoteSessionShared {
            token,
            port,
            selected_ip,
            url,
            qr_size,
            qr_svg_path,
            available_ips,
            clipboard_backend,
            key_injection_backend,
            key_injection_available,
            terminal_mode_default,
            stop_flag: AtomicBool::new(false),
            active_connections: AtomicUsize::new(0),
            sent_count: AtomicUsize::new(0),
            req_counter: AtomicU64::new(0),
            recent_items: Mutex::new(VecDeque::with_capacity(MAX_REMOTE_HISTORY)),
            last_client_seen_at: Mutex::new(None),
            last_error: Mutex::new(None),
        });

        let thread_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("lindeck-remote-ime".into())
            .spawn(move || remote_accept_loop(listener, thread_shared))
            .map_err(|e| {
                CoreError::CommandFailed(format!("创建扫码键盘服务线程失败：{e}"))
            })?;

        *self.inner.lock() = Some(RunningRemoteServer {
            shared,
            accept_thread: Some(handle),
        });

        Ok(self.status())
    }

    pub fn stop(&self) -> CoreResult<RemoteInputStatus> {
        let running = self.inner.lock().take();
        if let Some(mut srv) = running {
            srv.shared.stop_flag.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect_timeout(
                &SocketAddr::from(([127, 0, 0, 1], srv.shared.port)),
                Duration::from_millis(120),
            );
            if let Some(handle) = srv.accept_thread.take() {
                let _ = handle.join();
            }
        }
        Ok(self.status())
    }
}

impl Drop for RemoteInputManager {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn remote_accept_loop(listener: TcpListener, shared: Arc<RemoteSessionShared>) {
    while !shared.stop_flag.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if shared.stop_flag.load(Ordering::Relaxed) {
                    let _ = stream.shutdown(Shutdown::Both);
                    break;
                }
                if !is_allowed_remote_peer(peer.ip()) {
                    let mut s = stream;
                    let _ = write_http_response(
                        &mut s,
                        403,
                        "Forbidden",
                        "application/json; charset=utf-8",
                        STRICT_API_CSP,
                        r#"{"ok":false,"message":"仅允许同一局域网设备访问"}"#.as_bytes(),
                    );
                    continue;
                }
                let prev = shared.active_connections.fetch_add(1, Ordering::AcqRel);
                if prev >= MAX_REMOTE_CONNECTIONS {
                    shared.active_connections.fetch_sub(1, Ordering::AcqRel);
                    let mut s = stream;
                    let _ = write_http_response(
                        &mut s,
                        503,
                        "Service Unavailable",
                        "text/plain; charset=utf-8",
                        STRICT_API_CSP,
                        b"Too many concurrent connections",
                    );
                    continue;
                }
                let conn_shared = Arc::clone(&shared);
                let _ = thread::Builder::new()
                    .name("lindeck-remote-ime-conn".into())
                    .spawn(move || {
                        handle_remote_connection(stream, &conn_shared);
                        conn_shared.active_connections.fetch_sub(1, Ordering::AcqRel);
                    });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(45));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(80));
            }
        }
    }
}

fn verify_token_ct(expected: &str, provided: Option<&str>) -> bool {
    let Some(p) = provided else {
        return false;
    };
    if expected.len() != p.len() {
        return false;
    }
    bool::from(expected.as_bytes().ct_eq(p.as_bytes()))
}

fn extract_query_param<'a>(target: &'a str, key: &str) -> Option<&'a str> {
    let (_, query) = target.split_once('?')?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(v);
        }
    }
    None
}

enum HttpReadError {
    BadRequest(&'static str),
    PayloadTooLarge,
    Closed,
}

struct ParsedHttpRequest {
    method: String,
    target: String,
    header_token: Option<String>,
    body: Vec<u8>,
}

fn read_http_request(
    stream: &mut TcpStream,
    stop_flag: &AtomicBool,
) -> Result<ParsedHttpRequest, HttpReadError> {
    stream.set_nonblocking(false).map_err(|_| HttpReadError::Closed)?;
    stream
        .set_read_timeout(Some(REMOTE_POLL_TIMEOUT))
        .map_err(|_| HttpReadError::Closed)?;
    stream
        .set_write_timeout(Some(REMOTE_WRITE_TIMEOUT))
        .map_err(|_| HttpReadError::Closed)?;

    let start = Instant::now();
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let header_end;

    loop {
        if stop_flag.load(Ordering::Relaxed) || start.elapsed() > REMOTE_HEADER_TIMEOUT {
            return Err(HttpReadError::Closed);
        }
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() >= MAX_REMOTE_HEADER_BYTES {
            return Err(HttpReadError::PayloadTooLarge);
        }
        match stream.read(&mut tmp) {
            Ok(0) => return Err(HttpReadError::Closed),
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                continue;
            }
            Err(_) => return Err(HttpReadError::Closed),
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = header_str.split("\r\n");
    let req_line = lines.next().ok_or(HttpReadError::BadRequest("empty request"))?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    if method.is_empty() || target.is_empty() {
        return Err(HttpReadError::BadRequest("malformed request line"));
    }

    let mut content_length: usize = 0;
    let mut header_token: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-length") {
                content_length = val
                    .parse::<usize>()
                    .map_err(|_| HttpReadError::BadRequest("invalid content-length"))?;
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                return Err(HttpReadError::BadRequest("chunked transfer not supported"));
            } else if key.eq_ignore_ascii_case("x-lindeck-token") && !val.is_empty() {
                header_token = Some(val.to_string());
            }
        }
    }
    if content_length > MAX_REMOTE_BODY_BYTES {
        return Err(HttpReadError::PayloadTooLarge);
    }

    let mut body = buf[header_end..].to_vec();
    let body_start = Instant::now();
    while body.len() < content_length {
        if stop_flag.load(Ordering::Relaxed) || body_start.elapsed() > REMOTE_BODY_TIMEOUT {
            return Err(HttpReadError::Closed);
        }
        let need = (content_length - body.len()).min(tmp.len());
        match stream.read(&mut tmp[..need]) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                continue;
            }
            Err(_) => return Err(HttpReadError::Closed),
        }
    }
    body.truncate(content_length);

    Ok(ParsedHttpRequest {
        method,
        target,
        header_token,
        body,
    })
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    csp: &str,
    body: &[u8],
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store, max-age=0\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: {csp}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn write_json_response(stream: &mut TcpStream, status: u16, payload: &serde_json::Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let bytes = serde_json::to_vec(payload).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    let _ = write_http_response(
        stream,
        status,
        reason,
        "application/json; charset=utf-8",
        STRICT_API_CSP,
        &bytes,
    );
}

#[derive(Deserialize)]
struct RemoteTypePayload {
    text: String,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    terminal_paste: bool,
}

#[derive(Deserialize)]
struct RemoteKeyPayload {
    key: String,
}

#[derive(Deserialize)]
struct RemoteClipboardPayload {
    text: String,
}

fn make_text_preview(text: &str) -> String {
    let single_line: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let trimmed = single_line.trim();
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(36).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn record_remote_history(shared: &RemoteSessionShared, preview: String, mode: &str, injected: bool) {
    shared.sent_count.fetch_add(1, Ordering::Relaxed);
    let mut hist = shared.recent_items.lock();
    if hist.len() >= MAX_REMOTE_HISTORY {
        hist.pop_back();
    }
    hist.push_front(RemoteInputHistoryItem {
        preview,
        mode: mode.to_string(),
        injected,
        received_at: Utc::now().to_rfc3339(),
    });
}

fn handle_remote_connection(mut stream: TcpStream, shared: &RemoteSessionShared) {
    let parsed = match read_http_request(&mut stream, &shared.stop_flag) {
        Ok(p) => p,
        Err(HttpReadError::BadRequest(msg)) => {
            write_json_response(
                &mut stream,
                400,
                &serde_json::json!({ "ok": false, "message": msg }),
            );
            return;
        }
        Err(HttpReadError::PayloadTooLarge) => {
            write_json_response(
                &mut stream,
                413,
                &serde_json::json!({ "ok": false, "message": "请求体超过 64 KiB 限制" }),
            );
            return;
        }
        Err(HttpReadError::Closed) => return,
    };

    let ParsedHttpRequest {
        method,
        target,
        header_token,
        body,
    } = parsed;
    let path = target.split('?').next().unwrap_or("/");

    if method == "GET" && path == "/favicon.ico" {
        let _ = write_http_response(
            &mut stream,
            204,
            "No Content",
            "image/x-icon",
            STRICT_API_CSP,
            b"",
        );
        return;
    }

    let token = header_token
        .as_deref()
        .or_else(|| extract_query_param(&target, "t"));
    if !verify_token_ct(&shared.token, token) {
        write_json_response(
            &mut stream,
            403,
            &serde_json::json!({ "ok": false, "message": "无效或已过期的配对令牌，请重新扫码" }),
        );
        return;
    }

    *shared.last_client_seen_at.lock() = Some(Utc::now().to_rfc3339());

    match (method.as_str(), path) {
        ("GET", "/") => {
            let nonce = format!(
                "{:016x}{}",
                shared.req_counter.fetch_add(1, Ordering::Relaxed),
                &Uuid::new_v4().simple().to_string()[..16]
            );
            let html = render_mobile_keyboard_html(
                &shared.token,
                &nonce,
                &shared.clipboard_backend,
                &shared.key_injection_backend,
                shared.key_injection_available,
                shared.terminal_mode_default,
            );
            let csp = format!(
                "default-src 'none'; style-src 'nonce-{nonce}'; script-src 'nonce-{nonce}'; \
                 connect-src 'self'; frame-ancestors 'none'; base-uri 'none'"
            );
            let _ = write_http_response(
                &mut stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                &csp,
                html.as_bytes(),
            );
        }
        ("GET", "/api/ping") => {
            write_json_response(
                &mut stream,
                200,
                &serde_json::json!({
                    "ok": true,
                    "clipboard_backend": shared.clipboard_backend,
                    "key_injection_backend": shared.key_injection_backend,
                    "key_injection_available": shared.key_injection_available
                }),
            );
        }
        ("GET", "/api/clipboard") => match read_system_clipboard() {
            Ok(text) => write_json_response(
                &mut stream,
                200,
                &serde_json::json!({ "ok": true, "text": text }),
            ),
            Err(e) => {
                *shared.last_error.lock() = Some(e.to_string());
                write_json_response(
                    &mut stream,
                    200,
                    &serde_json::json!({ "ok": false, "text": "", "message": e.to_string() }),
                );
            }
        },
        ("POST", "/api/clipboard") => {
            let Ok(req) = serde_json::from_slice::<RemoteClipboardPayload>(&body) else {
                write_json_response(
                    &mut stream,
                    400,
                    &serde_json::json!({ "ok": false, "message": "请求格式错误" }),
                );
                return;
            };
            if req.text.chars().count() > MAX_REMOTE_TEXT_CHARS {
                write_json_response(
                    &mut stream,
                    400,
                    &serde_json::json!({ "ok": false, "message": "文本超出长度限制（最多 8192 字符）" }),
                );
                return;
            }
            match write_system_clipboard(&req.text) {
                Ok(backend) => {
                    record_remote_history(shared, make_text_preview(&req.text), "clipboard", false);
                    write_json_response(
                        &mut stream,
                        200,
                        &serde_json::json!({
                            "ok": true,
                            "clipboard_synced": true,
                            "injected": false,
                            "backend": backend,
                            "message": "已写入 Steam Deck 剪贴板"
                        }),
                    );
                }
                Err(e) => {
                    *shared.last_error.lock() = Some(e.to_string());
                    write_json_response(
                        &mut stream,
                        500,
                        &serde_json::json!({ "ok": false, "message": e.to_string() }),
                    );
                }
            }
        }
        ("POST", "/api/type") => {
            let Ok(req) = serde_json::from_slice::<RemoteTypePayload>(&body) else {
                write_json_response(
                    &mut stream,
                    400,
                    &serde_json::json!({ "ok": false, "message": "请求格式错误" }),
                );
                return;
            };
            if req.text.is_empty() {
                write_json_response(
                    &mut stream,
                    400,
                    &serde_json::json!({ "ok": false, "message": "发送内容不能为空" }),
                );
                return;
            }
            if req.text.chars().count() > MAX_REMOTE_TEXT_CHARS {
                write_json_response(
                    &mut stream,
                    400,
                    &serde_json::json!({ "ok": false, "message": "单次发送最多 8192 字符" }),
                );
                return;
            }

            let mode = match req.mode.as_str() {
                "paste_enter" => "paste_enter",
                "clipboard_only" => "clipboard_only",
                _ => "paste",
            };

            match write_system_clipboard(&req.text) {
                Ok(clip_backend) => {
                    if mode == "clipboard_only" {
                        record_remote_history(shared, make_text_preview(&req.text), mode, false);
                        write_json_response(
                            &mut stream,
                            200,
                            &serde_json::json!({
                                "ok": true,
                                "clipboard_synced": true,
                                "injected": false,
                                "backend": clip_backend,
                                "message": "已写入 Steam Deck 剪贴板"
                            }),
                        );
                        return;
                    }

                    thread::sleep(Duration::from_millis(45));
                    let paste_key = if req.terminal_paste {
                        "ctrl_shift_v"
                    } else {
                        "ctrl_v"
                    };
                    match inject_remote_key(paste_key) {
                        Ok(inj_backend) => {
                            if mode == "paste_enter" {
                                thread::sleep(Duration::from_millis(55));
                                let _ = inject_remote_key("enter");
                            }
                            record_remote_history(shared, make_text_preview(&req.text), mode, true);
                            write_json_response(
                                &mut stream,
                                200,
                                &serde_json::json!({
                                    "ok": true,
                                    "clipboard_synced": true,
                                    "injected": true,
                                    "backend": format!("{clip_backend} + {inj_backend}"),
                                    "message": if mode == "paste_enter" { "已直接上屏并回车" } else { "已直接上屏到 Steam Deck" }
                                }),
                            );
                        }
                        Err(_) => {
                            record_remote_history(shared, make_text_preview(&req.text), mode, false);
                            write_json_response(
                                &mut stream,
                                200,
                                &serde_json::json!({
                                    "ok": true,
                                    "clipboard_synced": true,
                                    "injected": false,
                                    "backend": clip_backend,
                                    "message": "已同步到 Deck 剪贴板（当前会话请手动点一下粘贴）"
                                }),
                            );
                        }
                    }
                }
                Err(e) => {
                    *shared.last_error.lock() = Some(e.to_string());
                    write_json_response(
                        &mut stream,
                        500,
                        &serde_json::json!({ "ok": false, "message": e.to_string() }),
                    );
                }
            }
        }
        ("POST", "/api/key") => {
            let Ok(req) = serde_json::from_slice::<RemoteKeyPayload>(&body) else {
                write_json_response(
                    &mut stream,
                    400,
                    &serde_json::json!({ "ok": false, "message": "按键参数格式错误" }),
                );
                return;
            };
            match inject_remote_key(&req.key) {
                Ok(backend) => {
                    let copied =
                        if req.key == "ctrl_c" || req.key == "ctrl_shift_c" || req.key == "ctrl_x" {
                            thread::sleep(Duration::from_millis(90));
                            read_system_clipboard().ok()
                        } else {
                            None
                        };
                    record_remote_history(shared, format!("[快捷键] {}", req.key), "key", true);
                    write_json_response(
                        &mut stream,
                        200,
                        &serde_json::json!({
                            "ok": true,
                            "injected": true,
                            "backend": backend,
                            "clipboard": copied,
                            "message": format!("已发送按键：{}", req.key)
                        }),
                    );
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        200,
                        &serde_json::json!({
                            "ok": false,
                            "injected": false,
                            "message": e.to_string()
                        }),
                    );
                }
            }
        }
        _ => {
            write_json_response(
                &mut stream,
                404,
                &serde_json::json!({ "ok": false, "message": "Not Found" }),
            );
        }
    }
}

/// Render the zero-CDN, nonce-CSP mobile remote Chinese keyboard & clipboard page.
pub fn render_mobile_keyboard_html(
    token: &str,
    nonce: &str,
    clipboard_backend: &str,
    key_backend: &str,
    key_available: bool,
    terminal_mode_default: bool,
) -> String {
    let mode_badge = escape_html_text(&if key_available {
        format!("自动上屏 · {key_backend}")
    } else {
        format!("双向剪贴板 · {clipboard_backend}")
    });
    let term_checked = if terminal_mode_default { "checked" } else { "" };

    format!(
        r##"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover">
<title>LinDeck · 手机远程中文键盘</title>
<style nonce="{nonce}">
:root{{--bg:#0b0f17;--card:#131a26;--card2:#1b2638;--input:#0c1220;--border:rgba(255,255,255,.11);--text:#f1f5f9;--muted:#94a3b8;--pri:#3b82f6;--pri2:#2563eb;--ok:#10b981;--ok-ink:#6ee7b7;--err-ink:#fca5a5;--accent-ink:#93c5fd;}}
@media (prefers-color-scheme: light){{:root{{--bg:#edf2f7;--card:#ffffff;--card2:#f1f5f9;--input:#f8fafc;--border:rgba(15,23,42,.12);--text:#0f172a;--muted:#475569;--pri:#0066dc;--pri2:#0052b3;--ok:#0f8a4b;--ok-ink:#047857;--err-ink:#dc2626;--accent-ink:#0066dc;}}}}
*{{box-sizing:border-box;-webkit-tap-highlight-color:transparent;}}
body{{margin:0;padding:12px 12px max(28px,env(safe-area-inset-bottom));background:var(--bg);color:var(--text);font-family:-apple-system,BlinkMacSystemFont,"PingFang SC","Microsoft YaHei",sans-serif;}}
.wrap{{max-width:560px;margin:0 auto;display:flex;flex-direction:column;gap:11px;}}
.hdr{{display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;}}
.title{{font-size:16px;font-weight:700;letter-spacing:-.2px;display:flex;align-items:center;gap:7px;}}
.dot{{width:8px;height:8px;border-radius:999px;background:var(--ok);display:inline-block;}}
.dot.off{{background:#ef4444;}}
.badge{{font-size:12px;padding:4px 9px;border-radius:999px;background:rgba(16,185,129,.14);color:var(--ok-ink);border:1px solid rgba(16,185,129,.3);max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;}}
.card{{background:var(--card);border:1px solid var(--border);border-radius:16px;padding:12px;display:flex;flex-direction:column;gap:9px;}}
.hint{{font-size:12px;color:var(--muted);line-height:1.5;}}
.ta-wrap{{position:relative;}}
textarea{{width:100%;min-height:104px;border-radius:12px;border:1px solid rgba(59,130,246,.38);background:var(--input);color:var(--text);padding:11px 12px;font-size:16px;line-height:1.5;resize:vertical;outline:none;}}
textarea:focus{{border-color:var(--pri);box-shadow:0 0 0 3px rgba(59,130,246,.18);}}
.ta-meta{{display:flex;justify-content:space-between;align-items:center;font-size:12px;color:var(--muted);margin-top:4px;}}
.link-btn{{background:none;border:none;color:var(--accent-ink);font-size:12px;font-weight:600;padding:2px 6px;cursor:pointer;}}
.row{{display:flex;gap:8px;flex-wrap:wrap;align-items:center;}}
.btn{{border:1px solid var(--border);background:var(--card2);color:var(--text);border-radius:12px;padding:11px 12px;font-size:14px;font-weight:600;cursor:pointer;flex:1;min-width:92px;min-height:44px;text-align:center;transition:transform .06s,opacity .12s;}}
.btn:active{{transform:scale(.97);}}
.btn:disabled{{opacity:.55;cursor:default;}}
.btn-pri{{background:var(--pri);border-color:transparent;color:#fff;}}
.btn-pri:active{{background:var(--pri2);}}
.btn-ok{{background:rgba(16,185,129,.16);border-color:rgba(16,185,129,.35);color:var(--ok-ink);}}
.btn-sm{{padding:8px 6px;font-size:12px;min-width:0;min-height:40px;border-radius:10px;}}
.btn-chip{{flex:none;min-width:auto;min-height:34px;padding:6px 10px;font-size:12px;border-radius:999px;}}
.grid4{{display:grid;grid-template-columns:repeat(4,1fr);gap:6px;}}
.status{{font-size:12px;min-height:18px;color:var(--accent-ink);}}
.status.ok{{color:var(--ok-ink);}}
.status.err{{color:var(--err-ink);}}
.chk{{display:flex;align-items:center;gap:6px;font-size:12px;color:var(--muted);}}
.clip-box{{background:var(--input);border:1px solid var(--border);border-radius:10px;padding:10px;font-size:13px;white-space:pre-wrap;word-break:break-all;max-height:120px;overflow:auto;color:var(--text);user-select:text;-webkit-user-select:text;}}
.sec-title{{font-size:12px;font-weight:600;color:var(--muted);display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;}}
.snip-row{{display:flex;gap:6px;flex-wrap:wrap;align-items:center;}}
.hist-list{{display:flex;flex-wrap:wrap;gap:6px;}}
</style>
</head>
<body>
<div class="wrap">
  <div class="hdr">
    <div class="title"><span class="dot" id="connDot"></span>LinDeck 远程中文键盘</div>
    <div class="badge">{mode_badge}</div>
  </div>

  <div class="card">
    <div class="hint">用手机搜狗 / 讯飞 / 微信键盘或<b>语音听写</b>输入，点一下即可上屏到 Steam Deck 当前光标处。</div>
    <div class="ta-wrap">
      <textarea id="txt" placeholder="点这里开始打字或语音听写…" autocomplete="off" maxlength="8192"></textarea>
      <div class="ta-meta">
        <span id="charCount">0 / 8192</span>
        <button type="button" class="link-btn" id="btnClearTxt">清空输入</button>
      </div>
    </div>
    <div class="row">
      <button type="button" class="btn btn-pri" id="btnPaste">发送并上屏</button>
      <button type="button" class="btn btn-ok" id="btnPasteEnter">上屏 + 回车</button>
      <button type="button" class="btn" id="btnClipOnly">仅传剪贴板</button>
    </div>
    <div class="row" style="justify-content:space-between;">
      <label class="chk"><input type="checkbox" id="chkTerm" {term_checked}> Konsole 终端模式 (^⇧C/^⇧V)</label>
      <label class="chk"><input type="checkbox" id="chkEnterSend"> 回车即发送</label>
      <label class="chk"><input type="checkbox" id="chkClear" checked> 发后清空</label>
    </div>
    <div class="status" id="st">已连接 Steam Deck · 局域网零云端直连</div>
  </div>

  <div class="card">
    <div class="sec-title">
      <span>常用快捷键（免外接键盘）</span>
      <span id="termKeyHint" style="font-weight:500;">标准模式</span>
    </div>
    <div class="grid4">
      <button type="button" class="btn btn-sm" data-key="enter">回车 ↵</button>
      <button type="button" class="btn btn-sm" data-key="backspace">退格 ⌫</button>
      <button type="button" class="btn btn-sm" data-key="space">空格 ␣</button>
      <button type="button" class="btn btn-sm" data-key="delete">删除 Del</button>
      <button type="button" class="btn btn-sm" data-key="shift_toggle">中/英 Shift</button>
      <button type="button" class="btn btn-sm" data-key="tab">Tab ⇥</button>
      <button type="button" class="btn btn-sm" data-key="escape">Esc</button>
      <button type="button" class="btn btn-sm" data-key="ctrl_a">全选 ^A</button>
      <button type="button" class="btn btn-sm" id="btnKeyCopy" data-key="ctrl_c">复制 ^C</button>
      <button type="button" class="btn btn-sm" id="btnKeyPaste" data-key="ctrl_v">粘贴 ^V</button>
      <button type="button" class="btn btn-sm" data-key="ctrl_z">撤销 ^Z</button>
      <button type="button" class="btn btn-sm" data-key="ctrl_y">重做 ^Y</button>
      <button type="button" class="btn btn-sm" data-key="left">← 左</button>
      <button type="button" class="btn btn-sm" data-key="up">↑ 上</button>
      <button type="button" class="btn btn-sm" data-key="down">↓ 下</button>
      <button type="button" class="btn btn-sm" data-key="right">→ 右</button>
    </div>
  </div>

  <div class="card">
    <div class="sec-title">
      <span>常用短语 / 命令片段</span>
      <button type="button" class="link-btn" id="btnSaveSnippet">+ 保存当前文字为短语</button>
    </div>
    <div class="snip-row" id="snippetBox"></div>
    <div class="hist-list" id="histBox"></div>
  </div>

  <div class="card">
    <div class="sec-title">
      <span>Steam Deck 剪贴板（双向同步）</span>
      <div class="row" style="gap:6px;">
        <button type="button" class="btn btn-chip" id="btnPull">拉取 Deck 剪贴板</button>
        <button type="button" class="btn btn-chip btn-ok" id="btnCopyPhone">复制到手机</button>
      </div>
    </div>
    <div class="clip-box" id="clipBox">点击「拉取 Deck 剪贴板」查看 Steam Deck 当前剪贴板（或点上方「复制」一键拷回手机）。</div>
  </div>
</div>

<script nonce="{nonce}">
(function(){{
  const TOKEN = "{token}";
  if (window.history && typeof window.history.replaceState === "function") {{
    try {{ window.history.replaceState(null, "", "/"); }} catch (_) {{}}
  }}
  const txt = document.getElementById("txt");
  const st = document.getElementById("st");
  const connDot = document.getElementById("connDot");
  const charCount = document.getElementById("charCount");
  const chkTerm = document.getElementById("chkTerm");
  const chkClear = document.getElementById("chkClear");
  const chkEnterSend = document.getElementById("chkEnterSend");
  const btnKeyCopy = document.getElementById("btnKeyCopy");
  const btnKeyPaste = document.getElementById("btnKeyPaste");
  const termKeyHint = document.getElementById("termKeyHint");
  const clipBox = document.getElementById("clipBox");
  const snippetBox = document.getElementById("snippetBox");
  const histBox = document.getElementById("histBox");
  const DEFAULT_SNIPPETS = ["/home/deck/", "sudo ", "flatpak ", "steam://"];
  const SNIP_KEY = "lindeck_ime_snippets_v1";
  let lastDeckClip = "";
  let sending = false;
  let localHist = [];

  function buzz() {{
    try {{ if (navigator.vibrate) navigator.vibrate(12); }} catch (_) {{}}
  }}

  function setStatus(msg, cls) {{
    st.textContent = msg;
    st.className = "status " + (cls || "");
  }}

  function updateCount() {{
    charCount.textContent = txt.value.length + " / 8192";
  }}

  function syncTerminalLabels() {{
    const t = !!chkTerm.checked;
    btnKeyCopy.setAttribute("data-key", t ? "ctrl_shift_c" : "ctrl_c");
    btnKeyCopy.textContent = t ? "终端复制 ^⇧C" : "复制 ^C";
    btnKeyPaste.setAttribute("data-key", t ? "ctrl_shift_v" : "ctrl_v");
    btnKeyPaste.textContent = t ? "终端粘贴 ^⇧V" : "粘贴 ^V";
    termKeyHint.textContent = t ? "Konsole 终端模式" : "标准模式";
  }}

  function loadSnippets() {{
    try {{
      const raw = localStorage.getItem(SNIP_KEY);
      if (raw) {{
        const arr = JSON.parse(raw);
        if (Array.isArray(arr) && arr.length > 0) return arr.slice(0, 12);
      }}
    }} catch (_) {{}}
    return DEFAULT_SNIPPETS.slice();
  }}

  function saveSnippets(list) {{
    try {{ localStorage.setItem(SNIP_KEY, JSON.stringify(list.slice(0, 12))); }} catch (_) {{}}
  }}

  function renderSnippets() {{
    const list = loadSnippets();
    snippetBox.innerHTML = "";
    list.forEach((item, idx) => {{
      const b = document.createElement("button");
      b.type = "button";
      b.className = "btn btn-chip";
      b.textContent = item.length > 18 ? item.slice(0, 18) + "…" : item;
      b.addEventListener("click", () => {{
        buzz();
        txt.value = (txt.value || "") + item;
        updateCount();
        txt.focus();
      }});
      if (idx >= DEFAULT_SNIPPETS.length) {{
        b.addEventListener("contextmenu", (ev) => {{
          ev.preventDefault();
          const next = loadSnippets().filter((_, i) => i !== idx);
          saveSnippets(next);
          renderSnippets();
        }});
      }}
      snippetBox.appendChild(b);
    }});
  }}

  function renderHistory() {{
    histBox.innerHTML = "";
    localHist.slice(0, 5).forEach((item) => {{
      const b = document.createElement("button");
      b.type = "button";
      b.className = "btn btn-chip";
      b.textContent = "重发: " + (item.length > 12 ? item.slice(0, 12) + "…" : item);
      b.addEventListener("click", () => {{
        txt.value = item;
        updateCount();
        txt.focus();
      }});
      histBox.appendChild(b);
    }});
  }}

  async function api(path, method, payload) {{
    const opts = {{
      method: method || "GET",
      headers: {{ "X-LinDeck-Token": TOKEN }}
    }};
    if (payload !== undefined) {{
      opts.headers["Content-Type"] = "application/json";
      opts.body = JSON.stringify(payload);
    }}
    const res = await fetch(path, opts);
    if (res.ok) connDot.classList.remove("off");
    return await res.json();
  }}

  async function sendText(mode) {{
    if (sending) return;
    const val = txt.value;
    if (!val) {{ setStatus("请先输入要发送的文字", "err"); txt.focus(); return; }}
    sending = true;
    buzz();
    setStatus("正在发送…");
    try {{
      const data = await api("/api/type", "POST", {{
        text: val,
        mode: mode,
        terminal_paste: !!chkTerm.checked
      }});
      if (data.ok) {{
        setStatus(data.message || "发送成功", "ok");
        localHist = [val, ...localHist.filter((x) => x !== val)].slice(0, 6);
        renderHistory();
        if (chkClear.checked) {{
          txt.value = "";
          updateCount();
        }}
        txt.focus();
      }} else {{
        setStatus(data.message || "发送失败", "err");
      }}
    }} catch (e) {{
      connDot.classList.add("off");
      setStatus("连接中断，请确认手机与 Steam Deck 在同一 Wi-Fi", "err");
    }} finally {{
      sending = false;
    }}
  }}

  txt.addEventListener("input", updateCount);
  txt.addEventListener("keydown", (e) => {{
    if (chkEnterSend.checked && e.key === "Enter" && !e.shiftKey && !e.isComposing) {{
      e.preventDefault();
      sendText("paste");
    }}
  }});
  chkTerm.addEventListener("change", syncTerminalLabels);
  document.getElementById("btnClearTxt").addEventListener("click", () => {{
    txt.value = "";
    updateCount();
    txt.focus();
  }});
  document.getElementById("btnSaveSnippet").addEventListener("click", () => {{
    const val = txt.value.trim();
    if (!val) {{ setStatus("先在上方输入文字再保存为短语", "err"); return; }}
    const list = loadSnippets();
    if (!list.includes(val)) {{
      list.push(val);
      saveSnippets(list);
      renderSnippets();
      setStatus("已保存常用短语（长按自定义短语可删除）", "ok");
    }}
  }});

  document.getElementById("btnPaste").addEventListener("click", () => sendText("paste"));
  document.getElementById("btnPasteEnter").addEventListener("click", () => sendText("paste_enter"));
  document.getElementById("btnClipOnly").addEventListener("click", () => sendText("clipboard_only"));

  document.querySelectorAll("[data-key]").forEach((btn) => {{
    btn.addEventListener("click", async () => {{
      const key = btn.getAttribute("data-key");
      buzz();
      setStatus("发送按键 " + key + " …");
      try {{
        const data = await api("/api/key", "POST", {{ key }});
        setStatus(data.message || (data.ok ? "已发送" : "发送失败"), data.ok ? "ok" : "err");
        if (typeof data.clipboard === "string" && data.clipboard.length > 0) {{
          lastDeckClip = data.clipboard;
          clipBox.textContent = data.clipboard;
        }}
      }} catch (e) {{
        connDot.classList.add("off");
        setStatus("发送按键失败，请检查网络连接", "err");
      }}
    }});
  }});

  document.getElementById("btnPull").addEventListener("click", async () => {{
    buzz();
    setStatus("正在读取 Steam Deck 剪贴板…");
    try {{
      const data = await api("/api/clipboard", "GET");
      if (data.ok) {{
        lastDeckClip = data.text || "";
        clipBox.textContent = lastDeckClip || "（Steam Deck 当前剪贴板为空）";
        setStatus("已读取 Steam Deck 剪贴板", "ok");
      }} else {{
        setStatus(data.message || "读取剪贴板失败", "err");
      }}
    }} catch (e) {{
      connDot.classList.add("off");
      setStatus("读取失败，请检查网络连接", "err");
    }}
  }});

  document.getElementById("btnCopyPhone").addEventListener("click", async () => {{
    if (!lastDeckClip) {{ setStatus("请先拉取 Steam Deck 剪贴板内容", "err"); return; }}
    buzz();
    let copied = false;
    try {{
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {{
        await navigator.clipboard.writeText(lastDeckClip);
        copied = true;
      }}
    }} catch (_) {{ copied = false; }}
    if (!copied) {{
      try {{
        const ta = document.createElement("textarea");
        ta.value = lastDeckClip;
        ta.setAttribute("readonly", "");
        ta.contentEditable = "true";
        ta.style.cssText = "position:fixed;top:0;left:0;opacity:0;font-size:16px;";
        document.body.appendChild(ta);
        ta.focus();
        ta.select();
        ta.setSelectionRange(0, 999999);
        copied = !!document.execCommand("copy");
        document.body.removeChild(ta);
      }} catch (_) {{ copied = false; }}
    }}
    if (copied) {{
      setStatus("已复制到手机剪贴板！", "ok");
    }} else {{
      setStatus("当前浏览器限制自动复制，请长按下方剪贴板框手动复制", "err");
    }}
  }});

  setInterval(async () => {{
    if (document.hidden) return;
    try {{
      const res = await api("/api/ping", "GET");
      if (res && res.ok) connDot.classList.remove("off");
    }} catch (_) {{
      connDot.classList.add("off");
    }}
  }}, 15000);

  syncTerminalLabels();
  renderSnippets();
  updateCount();
}})();
</script>
</body>
</html>"##,
        nonce = nonce,
        mode_badge = mode_badge,
        term_checked = term_checked,
        token = token
    )
}

// ==================== Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_normalization_clamps_and_defaults_safely() {
        let raw = ImeUserConfig {
            engine: "unknown".into(),
            shift_toggle_mode: "bogus".into(),
            candidate_page_size: 42,
            traditional_chinese: true,
            enable_cloud_pinyin: true,
            vertical_candidates: true,
            font_size: 99,
            auto_paste_terminal_mode: true,
            chromium_wayland_ime_flags: true,
        };
        let norm = raw.normalized();
        assert_eq!(norm.engine, "rime_ice");
        assert_eq!(norm.shift_toggle_mode, "commit_code");
        assert_eq!(norm.candidate_page_size, 7);
        assert_eq!(norm.font_size, 20);
        assert!(norm.traditional_chinese);
        assert!(norm.chromium_wayland_ime_flags);
    }

    #[test]
    fn plasma_env_and_systemd_conf_differentiate_x11_and_wayland() {
        let x11 = build_plasma_env_script(false);
        assert!(x11.contains("export GTK_IM_MODULE='fcitx'"));
        assert!(x11.contains("export QT_IM_MODULE='fcitx'"));
        assert!(x11.contains("export XMODIFIERS='@im=fcitx'"));
        assert!(x11.contains("export GLFW_IM_MODULE='ibus'"));
        assert_eq!(detect_env_script_mode(&x11), "x11");

        let wl = build_plasma_env_script(true);
        assert!(wl.contains("export XMODIFIERS='@im=fcitx'"));
        assert!(wl.contains("export QT_IM_MODULES='wayland;fcitx;ibus'"));
        assert!(!wl.contains("GTK_IM_MODULE"));
        assert!(!wl.contains("QT_IM_MODULE="));
        assert_eq!(detect_env_script_mode(&wl), "wayland");

        let sysd_wl = build_systemd_environment_d_conf(true);
        assert!(sysd_wl.contains("XMODIFIERS=@im=fcitx"));
        assert!(sysd_wl.contains("QT_IM_MODULES=wayland;fcitx;ibus"));
        assert!(!sysd_wl.contains("export "));
        assert!(!sysd_wl.contains("GTK_IM_MODULE="));

        let sysd_x11 = build_systemd_environment_d_conf(false);
        assert!(sysd_x11.contains("GTK_IM_MODULE=fcitx"));
        assert!(sysd_x11.contains("QT_IM_MODULE=fcitx"));
    }

    #[test]
    fn fcitx5_profile_shift_and_rime_configs_avoid_conflicts() {
        let cfg_rime = ImeUserConfig {
            engine: "rime_ice".into(),
            shift_toggle_mode: "commit_code".into(),
            ..Default::default()
        };
        let prof = build_fcitx5_profile(&cfg_rime, true, true);
        assert!(prof.contains("DefaultIM=rime"));
        assert!(prof.contains("Name=keyboard-us"));
        assert!(prof.contains("Name=rime"));
        assert!(prof.contains("Name=pinyin"));

        // When Rime is active with Left Shift enabled:
        // - MUST emit explicit empty `AltTriggerKeys=` so Fcitx5 does not revert to compiled default Shift_L
        // - MUST NOT emit `[Hotkey/AltTriggerKeys]`
        // - ActiveByDefault=True so Left Shift works immediately, and no Control+Shift_L Konsole clash.
        let gcfg_rime = build_fcitx5_global_config(&cfg_rime, true);
        assert!(gcfg_rime.contains("AltTriggerKeys=\n"));
        assert!(!gcfg_rime.contains("[Hotkey/AltTriggerKeys]"));
        assert!(!gcfg_rime.contains("0=Control+Shift_L"));
        assert!(gcfg_rime.contains("ActiveByDefault=True"));
        let rime_yaml = build_rime_default_custom_yaml(&cfg_rime);
        assert!(rime_yaml.contains("Shift_L: commit_code"));
        assert!(rime_yaml.contains("menu/page_size: 7"));

        // Real upstream `fcitx5-rime` conf keys (prevents candidate popup jitter & global state leak)
        let rime_addon = build_fcitx5_rime_addon_config();
        assert!(rime_addon.contains("PreeditMode=Composing text"));
        assert!(rime_addon.contains("InputState=No"));
        assert!(rime_addon.contains("PreeditCursorPositionAtBeginning=True"));

        // Real upstream `fcitx5-rime` D-Bus deploy invocation via Controller1.SetConfig
        let dbus_args = build_rime_deploy_dbus_send_args();
        assert!(dbus_args.contains(&"org.fcitx.Fcitx.Controller1.SetConfig"));
        assert!(dbus_args.contains(&"string:fcitx://config/addon/rime/deploy"));
        assert!(dbus_args.contains(&"variant:string:"));
        let busctl_args = build_rime_deploy_busctl_args();
        assert!(busctl_args.contains(&"SetConfig"));
        assert!(busctl_args.contains(&FCITX5_RIME_DEPLOY_CONFIG_URI));

        // When shift toggle is disabled under Pinyin, AltTriggerKeys= must also be explicitly empty
        let cfg_py_disabled = ImeUserConfig {
            engine: "pinyin".into(),
            shift_toggle_mode: "disabled".into(),
            ..Default::default()
        };
        let gcfg_py_dis = build_fcitx5_global_config(&cfg_py_disabled, false);
        assert!(gcfg_py_dis.contains("AltTriggerKeys=\n"));
        assert!(!gcfg_py_dis.contains("[Hotkey/AltTriggerKeys]"));

        // When Pinyin is active with Left Shift enabled, AltTriggerKeys SHOULD bind Shift_L
        let cfg_py = ImeUserConfig {
            engine: "pinyin".into(),
            shift_toggle_mode: "commit_code".into(),
            candidate_page_size: 9,
            ..Default::default()
        };
        let gcfg_py = build_fcitx5_global_config(&cfg_py, false);
        assert!(!gcfg_py.contains("AltTriggerKeys=\n"));
        assert!(gcfg_py.contains("[Hotkey/AltTriggerKeys]\n0=Shift_L"));
        assert!(gcfg_py.contains("ActiveByDefault=False"));
        assert!(gcfg_py.contains("DefaultPageSize=9"));
    }

    #[test]
    fn global_config_preserves_addons_and_preferences_across_engine_changes() {
        let existing = "\u{feff}# user preferences\r\n\
            [Hotkey]\r\nAltTriggerKeys=\r\nTriggerKeys=\r\nUserShortcut=Keep\r\n\
            [Hotkey/AltTriggerKeys]\n0=Shift_L\n1=Shift_R\n\
            [Hotkey/EnumerateForwardKeys]\n0=Control+Shift_L\n\
            [Hotkey/TogglePreedit]\n0=Control+Alt+p\n\
            [Behavior]\nDefaultPageSize = 99\nCustomXkbOption=keep=me\n\
            [Behavior/DisabledAddons]\n0=ibusfrontend\n1=emoji\n\
            [Behavior/EnabledAddons]\n0=my-addon\n\
            [Other]\n# unrelated\nEnabled=True\n";
        let cfg = ImeUserConfig::default();
        let rime = build_fcitx5_global_config(&cfg, true);
        let pinyin = build_fcitx5_global_config(&cfg, false);
        let merged = merge_fcitx5_global_config(existing, &rime);
        assert_eq!(merge_fcitx5_global_config("", &rime), rime);
        assert_eq!(merge_fcitx5_global_config(&merged, &rime), merged);
        assert_eq!(merged.matches("AltTriggerKeys=\n").count(), 1);
        assert!(!merged.contains("[Hotkey/AltTriggerKeys]"));
        assert!(!merged.contains("Shift_L"));
        assert!(!merged.contains("Shift_R"));
        assert!(!merged.contains("\nTriggerKeys="));
        assert!(merged.contains("0=Control+Alt+space"));
        assert_eq!(merged.matches("DefaultPageSize").count(), 1);
        let switched = merge_fcitx5_global_config(&merged, &pinyin);
        assert!(!switched.contains("AltTriggerKeys="));
        assert_eq!(
            switched
                .matches("[Hotkey/AltTriggerKeys]\n0=Shift_L")
                .count(),
            1
        );
        assert_eq!(merge_fcitx5_global_config(&switched, &rime), merged);
        for preference in [
            "# user preferences",
            "UserShortcut=Keep",
            "[Hotkey/TogglePreedit]\n0=Control+Alt+p",
            "CustomXkbOption=keep=me",
            "[Behavior/DisabledAddons]\n0=ibusfrontend\n1=emoji",
            "[Behavior/EnabledAddons]\n0=my-addon",
            "[Other]\n# unrelated\nEnabled=True",
        ] {
            assert!(switched.contains(preference), "lost {preference}");
        }
    }

    #[test]
    fn global_config_writer_preserves_flatpak_and_native_files_and_rejects_invalid_utf8() {
        let dir =
            crate::core::save_archive::StagingDirGuard::create_in(&std::env::temp_dir()).unwrap();
        let home = &dir.path;
        for flatpak in [false, true] {
            let config = if flatpak {
                flatpak_fcitx5_config_dir(home)
            } else {
                native_fcitx5_config_dir(home)
            };
            fs::create_dir_all(&config).unwrap();
            let path = config.join("config");
            let save = || {
                write_ime_config_files_with_roots(
                    home,
                    &ImeUserConfig::default(),
                    flatpak,
                    Some("system"),
                    true,
                    true,
                    true,
                )
            };
            fs::write(&path, [0xff, 0xfe]).unwrap();
            assert!(save().is_err());
            assert_eq!(fs::read(&path).unwrap(), [0xff, 0xfe]);
            assert!(!config.join("profile").exists());
            let prefs = "[Behavior/DisabledAddons]\n0=ibusfrontend\n";
            fs::write(&path, prefs).unwrap();
            save().unwrap();
            assert!(fs::read_to_string(&path).unwrap().contains(prefs));
            assert_eq!(
                fs::read_to_string(config.join("config.lindeck.bak")).unwrap(),
                prefs
            );
        }
    }

    #[test]
    fn kwin_reload_only_calls_existing_controller_and_handles_missing_daemon() {
        let mut commands = Vec::new();
        let message = reload_kwin_fcitx(true, |method| {
            let args = kwin_fcitx_args(method);
            assert!(args.contains(&"--auto-start=no"));
            assert!(args.contains(&"org.fcitx.Fcitx.Controller1"));
            commands.push(method.join(" "));
            true
        })
        .unwrap();
        assert!(message.contains("热重载"));
        assert_eq!(
            commands,
            [
                "ReloadConfig",
                "ReloadAddonConfig s rime",
                "SetConfig sv fcitx://config/addon/rime/deploy s ",
            ]
        );
        let mut calls = 0;
        let failure = reload_kwin_fcitx(true, |method| {
            calls += 1;
            assert_eq!(method, &["ReloadConfig"]);
            false
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(failure.to_string().contains("重新进入桌面"));
        assert!(reload_kwin_fcitx(false, |method| method == ["ReloadConfig"]).is_ok());
        assert!(reload_kwin_fcitx(true, |method| method != KWIN_RIME_DEPLOY).is_err());
        assert!(!kwin_manages_fcitx(false, true));
        assert!(!kwin_manages_fcitx(true, false));
    }

    #[test]
    fn finds_rime_traditionalization_switch_index_dynamically() {
        let default_schema = "\
schema:
  schema_id: rime_ice
switches:
  - name: ascii_mode
    states: [ 中, A ]
  - name: ascii_punct
    states: [ ¥, $ ]
  - name: traditionalization # 简繁切换
    states: [ 简, 繁 ]
  - name: emoji
    reset: 1
";
        assert_eq!(
            find_rime_switch_index(default_schema, "traditionalization"),
            Some(2)
        );

        let reordered_schema = "\
switches:
  - name: ascii_mode
  - name: emoji
  - name: full_shape
  - name: traditionalization
engine:
  translators: []
";
        assert_eq!(
            find_rime_switch_index(reordered_schema, "traditionalization"),
            Some(3)
        );
        let custom = build_rime_ice_custom_yaml_with_index(
            &ImeUserConfig {
                traditional_chinese: true,
                ..Default::default()
            },
            3,
        );
        assert!(custom.contains(r#""switches/@3/reset": 1"#));
    }

    #[test]
    fn chromium_wayland_ime_flags_block_preserves_user_flags_and_cleans_up() {
        let user_existing = "--force-dark-mode\n--enable-gpu-rasterization\n";
        let enabled = patch_chromium_ime_flags_block(user_existing, true);
        assert!(has_chromium_ime_flags_block(&enabled));
        assert!(enabled.contains("--force-dark-mode"));
        assert!(enabled.contains("--enable-wayland-ime"));
        assert!(enabled.contains("--wayland-text-input-version=3"));

        // Idempotent re-apply
        let enabled_again = patch_chromium_ime_flags_block(&enabled, true);
        assert_eq!(enabled, enabled_again);

        // Clean strip restores exact user flags
        let stripped = patch_chromium_ime_flags_block(&enabled, false);
        assert!(!has_chromium_ime_flags_block(&stripped));
        assert_eq!(stripped, user_existing);

        // Empty when file had only LinDeck block
        let only_block = patch_chromium_ime_flags_block("", true);
        assert_eq!(patch_chromium_ime_flags_block(&only_block, false), "");
    }

    #[test]
    fn download_url_validator_blocks_spoofs_and_allows_gitcode_cdn() {
        let hosts: &[&str] = &[
            "gitcode.com",
            "myhuaweicloud.com",
            "github.com",
            "githubusercontent.com",
            "codeload.github.com",
        ];
        assert!(validate_ime_download_url(
            "https://gitcode.com/alltogether/lindeck/releases/download/ime-assets/rime-ice.zip",
            hosts
        )
        .is_ok());
        assert!(validate_ime_download_url(
            "https://obs.cn-north-4.myhuaweicloud.com/bucket/rime-ice.zip",
            hosts
        )
        .is_ok());
        assert!(validate_ime_download_url(
            "https://codeload.github.com/iDvel/rime-ice/zip/refs/heads/main",
            hosts
        )
        .is_ok());

        for evil in [
            "http://gitcode.com/rime-ice.zip",
            "https://gitcode.com:8443/rime-ice.zip",
            "https://gitcode.com@evil.example/rime-ice.zip",
            "https://evil.example?.gitcode.com/rime-ice.zip",
            "https://evil.example#.github.com/rime-ice.zip",
            "https://gitcode.com/foo\nX-Inject: 1",
            "https://untrusted.example.com/rime-ice.zip",
        ] {
            assert!(
                validate_ime_download_url(evil, hosts).is_err(),
                "expected {evil} to be rejected"
            );
        }
    }

    #[test]
    fn remote_lan_filter_and_peer_guard_block_virtual_nics_and_wan() {
        let filtered = filter_remote_lan_candidates(vec![
            LanIpCandidate {
                iface: "wlan0".into(),
                ip: "192.168.1.42".into(),
                kind: "wifi".into(),
                label: "Wi-Fi".into(),
            },
            LanIpCandidate {
                iface: "tailscale0".into(),
                ip: "100.88.1.2".into(),
                kind: "other".into(),
                label: "TS".into(),
            },
            LanIpCandidate {
                iface: "tun0".into(),
                ip: "198.18.0.1".into(),
                kind: "other".into(),
                label: "FakeIP".into(),
            },
            LanIpCandidate {
                iface: "mullvad0".into(),
                ip: "10.64.0.2".into(),
                kind: "other".into(),
                label: "VPN".into(),
            },
            LanIpCandidate {
                iface: "docker0".into(),
                ip: "172.17.0.1".into(),
                kind: "other".into(),
                label: "Docker".into(),
            },
        ]);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].iface, "wlan0");

        assert!(is_allowed_remote_peer("127.0.0.1".parse().unwrap()));
        assert!(is_allowed_remote_peer("192.168.1.20".parse().unwrap()));
        assert!(is_allowed_remote_peer("10.0.0.5".parse().unwrap()));
        assert!(is_allowed_remote_peer("::ffff:192.168.1.20".parse().unwrap()));
        assert!(!is_allowed_remote_peer("8.8.8.8".parse().unwrap()));
        assert!(!is_allowed_remote_peer("198.18.0.1".parse().unwrap()));
        assert!(!is_allowed_remote_peer("100.64.0.10".parse().unwrap()));
    }

    #[test]
    fn kwinrc_wayland_patch_and_cleanup_preserve_other_sections() {
        let initial = "[Windows]\nFocusPolicy=ClickToFocus\n\n[Wayland]\nEnablePrimarySelection=true\n";
        let patched = patch_kwinrc_wayland_ime(
            initial,
            Some("/var/lib/flatpak/exports/share/applications/org.fcitx.Fcitx5.desktop"),
        );
        assert!(patched.contains("[Windows]\nFocusPolicy=ClickToFocus"));
        assert!(patched.contains("EnablePrimarySelection=true"));
        assert!(patched.contains("InputMethod[$e]=/var/lib/flatpak/exports/share/applications/org.fcitx.Fcitx5.desktop"));
        assert!(patched.contains("VirtualKeyboardEnabled=true"));
        assert!(is_kwinrc_fcitx5_configured(&patched));

        let cleaned = patch_kwinrc_wayland_ime(&patched, None);
        assert!(!is_kwinrc_fcitx5_configured(&cleaned));
        assert!(cleaned.contains("VirtualKeyboardEnabled=false"));
        assert!(cleaned.contains("EnablePrimarySelection=true"));
    }

    #[test]
    fn flatpak_and_dbus_parsers_handle_real_outputs() {
        let remotes = "flathub\tsystem\thttps://dl.flathub.org/repo/\nflathub\tuser\thttps://mirror.sjtu.edu.cn/flathub\n";
        let (scope, url) = parse_flatpak_remotes_output(remotes);
        assert_eq!(scope.as_deref(), Some("system"));
        assert_eq!(url.as_deref(), Some("https://dl.flathub.org/repo/"));

        let list = "org.fcitx.Fcitx5\tsystem\norg.fcitx.Fcitx5.Addon.Rime\tsystem\norg.cubocore.CoreKeyboard\tuser\n";
        let parsed = parse_flatpak_installed_list(list);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[2], ("org.cubocore.CoreKeyboard".into(), "user".into()));

        let dbus_state = "method return time=1234 sender=:1.42 -> destination=:1.99\n   int32 2\n";
        assert_eq!(parse_fcitx5_dbus_state(dbus_state), Some(2));

        let dbus_clip = "   你好 Steam Deck\n";
        assert_eq!(parse_dbus_literal_string_reply(dbus_clip), "你好 Steam Deck");
    }

    #[test]
    fn token_ct_verification_key_allowlist_and_ydotool_mapping() {
        assert!(verify_token_ct("abcdef123456", Some("abcdef123456")));
        assert!(!verify_token_ct("abcdef123456", Some("abcdef123457")));
        assert!(!verify_token_ct("abcdef123456", Some("short")));
        assert!(!verify_token_ct("abcdef123456", None));

        for valid in [
            "ctrl_v",
            "ctrl_shift_v",
            "ctrl_shift_c",
            "shift_toggle",
            "space",
            "delete",
            "home",
            "end",
            "ctrl_y",
            "enter",
        ] {
            assert!(is_valid_remote_key_action(valid));
            assert!(
                ydotool_key_args_for_action(valid).is_some(),
                "missing ydotool keycode mapping for {valid}"
            );
        }
        assert!(!is_valid_remote_key_action("rm -rf /"));
        assert!(!is_valid_remote_key_action("alt_f4"));
        assert!(ydotool_key_args_for_action("alt_f4").is_none());
    }

    #[test]
    fn write_and_restore_ime_files_respects_wayland_vs_x11_and_user_files() {
        let tmp = std::env::temp_dir().join(format!("lindeck-ime-test-{}", Uuid::new_v4().simple()));
        let db = Database::open(&tmp.join("test.db")).unwrap();

        // Seed a reordered rime_ice.schema.yaml to verify dynamic switch index resolution
        let rime_dir = flatpak_fcitx5_rime_dir(&tmp);
        fs::create_dir_all(&rime_dir).unwrap();
        fs::write(
            rime_dir.join("rime_ice.schema.yaml"),
            "switches:\n  - name: ascii_mode\n  - name: emoji\n  - name: full_shape\n  - name: traditionalization\n",
        )
        .unwrap();

        let cfg = ImeUserConfig {
            engine: "rime_ice".into(),
            shift_toggle_mode: "commit_text".into(),
            candidate_page_size: 5,
            traditional_chinese: true,
            chromium_wayland_ime_flags: true,
            ..Default::default()
        };
        save_ime_config(&db, &cfg).unwrap();

        // 1. X11 mode writes autostart + plasma env + systemd environment.d
        write_ime_config_files_with_roots(&tmp, &cfg, true, Some("system"), true, false, false)
            .unwrap();
        assert!(autostart_desktop_path(&tmp).is_file());
        assert!(systemd_env_conf_path(&tmp).is_file());
        assert!(flatpak_fcitx5_config_dir(&tmp).join("conf/rime.conf").is_file());
        assert!(fs::read_to_string(rime_dir.join("rime_ice.custom.yaml"))
            .unwrap()
            .contains(r#""switches/@3/reset": 1"#));

        // 2. Switching to Wayland removes LinDeck autostart (no KWin dual-launch conflict!) and binds kwinrc
        write_ime_config_files_with_roots(&tmp, &cfg, true, Some("system"), true, false, true)
            .unwrap();
        assert!(plasma_env_script_path(&tmp).is_file());
        assert!(systemd_env_conf_path(&tmp).is_file());
        assert!(
            !autostart_desktop_path(&tmp).exists(),
            "LinDeck autostart must be removed on Wayland to avoid KWin race"
        );
        assert!(is_kwinrc_fcitx5_configured(
            &fs::read_to_string(kwinrc_path(&tmp)).unwrap()
        ));

        let ov = inspect_ime_hub_with_roots(&db, &tmp, RemoteInputStatus::default());
        assert!(ov.env_hook_configured);
        assert!(ov.systemd_env_configured);
        assert_eq!(ov.env_hook_mode, "wayland");
        assert!(!ov.autostart_configured);
        assert!(ov.kwin_wayland_ime_configured);
        assert!(ov.chromium_wayland_ime_configured);
        assert_eq!(ov.config.candidate_page_size, 5);

        // 3. Preserve user-authored autostart entry on hooks-only restore
        fs::create_dir_all(autostart_desktop_path(&tmp).parent().unwrap()).unwrap();
        fs::write(
            autostart_desktop_path(&tmp),
            "[Desktop Entry]\nName=Custom User Fcitx\n",
        )
        .unwrap();

        uninstall_or_restore_ime_with_roots(&tmp, false, false).unwrap();
        assert!(!plasma_env_script_path(&tmp).exists());
        assert!(!systemd_env_conf_path(&tmp).exists());
        assert!(
            autostart_desktop_path(&tmp).is_file(),
            "user-authored autostart should be preserved on hooks-only restore"
        );
        assert!(!is_kwinrc_fcitx5_configured(
            &fs::read_to_string(kwinrc_path(&tmp)).unwrap()
        ));
        assert!(!detect_chromium_wayland_ime_status(&tmp).0);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn mobile_html_embeds_nonce_escapes_labels_and_has_ios_copy_and_shift() {
        let html = render_mobile_keyboard_html(
            "tok123",
            "nonce999",
            "KDE Klipper",
            "X11 <script>alert(1)</script>",
            true,
            false,
        );
        assert!(html.contains(r#"<style nonce="nonce999">"#));
        assert!(html.contains(r#"<script nonce="nonce999">"#));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains(r#"data-key="shift_toggle""#));
        assert!(html.contains("setSelectionRange(0, 999999)"));
        assert!(html.contains("X-LinDeck-Token"));
        assert!(html.contains("history.replaceState"));
        assert!(!html.contains("http://"));
        assert!(!html.contains("https://"));
    }

    #[test]
    fn remote_input_manager_enforces_auth_header_limits_and_stops_cleanly() {
        let mgr = RemoteInputManager::new();
        assert!(!mgr.status().running);

        let Ok(st) = mgr.start(None, false) else {
            // Skip in network-isolated environments without LAN IPv4
            return;
        };
        assert!(st.running);
        assert!(st.port > 0);
        let url = st.url.as_deref().unwrap();
        let token = extract_query_param(url, "t").unwrap().to_string();

        // 1. Wrong token -> 403
        let mut bad = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        bad.write_all(b"GET /api/ping?t=wrong HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp_bad = String::new();
        let _ = bad.read_to_string(&mut resp_bad);
        assert!(resp_bad.starts_with("HTTP/1.1 403"));

        // 2. /favicon.ico -> 204 No Content
        let mut fav = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        fav.write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp_fav = String::new();
        let _ = fav.read_to_string(&mut resp_fav);
        assert!(resp_fav.starts_with("HTTP/1.1 204"));

        // 3. Valid token -> 200 HTML with nonce CSP
        let mut ok_req = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        ok_req
            .write_all(format!("GET /?t={token} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .unwrap();
        let mut resp_ok = String::new();
        let _ = ok_req.read_to_string(&mut resp_ok);
        assert!(resp_ok.starts_with("HTTP/1.1 200"));
        assert!(resp_ok.contains("Content-Security-Policy:"));
        assert!(resp_ok.contains("LinDeck 远程中文键盘"));

        // 4. Header token auth on GET /api/ping -> 200 JSON + records last_client_seen_at
        let mut ping_req = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        ping_req
            .write_all(
                format!("GET /api/ping HTTP/1.1\r\nHost: localhost\r\nX-LinDeck-Token: {token}\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut resp_ping = String::new();
        let _ = ping_req.read_to_string(&mut resp_ping);
        assert!(resp_ping.starts_with("HTTP/1.1 200"));
        assert!(resp_ping.contains("\"ok\":true"));
        assert!(mgr.status().last_client_seen_at.is_some());

        // 5. Malformed Content-Length -> 400; Oversize Content-Length -> 413
        let mut bad_cl = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        bad_cl
            .write_all(
                format!("POST /api/type HTTP/1.1\r\nHost: localhost\r\nX-LinDeck-Token: {token}\r\nContent-Length: nope\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut resp_bad_cl = String::new();
        let _ = bad_cl.read_to_string(&mut resp_bad_cl);
        assert!(resp_bad_cl.starts_with("HTTP/1.1 400"));

        let mut big_cl = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        big_cl
            .write_all(
                format!("POST /api/type HTTP/1.1\r\nHost: localhost\r\nX-LinDeck-Token: {token}\r\nContent-Length: 999999\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut resp_big_cl = String::new();
        let _ = big_cl.read_to_string(&mut resp_big_cl);
        assert!(resp_big_cl.starts_with("HTTP/1.1 413"));

        // 6. Empty text POST /api/type -> 400 Bad Request
        let empty_payload = r#"{"text":"","mode":"paste"}"#;
        let mut empty_req = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        empty_req
            .write_all(
                format!(
                    "POST /api/type HTTP/1.1\r\nHost: localhost\r\nX-LinDeck-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{empty_payload}",
                    empty_payload.len()
                )
                .as_bytes(),
            )
            .unwrap();
        let mut resp_empty = String::new();
        let _ = empty_req.read_to_string(&mut resp_empty);
        assert!(resp_empty.starts_with("HTTP/1.1 400"));
        assert!(resp_empty.contains("\"ok\":false"));

        // 7. Valid POST /api/type -> 200 JSON when clipboard backend active, or graceful 500 on headless CI
        let payload = r#"{"text":"你好SteamDeck","mode":"paste"}"#;
        let mut post_req = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        post_req
            .write_all(
                format!(
                    "POST /api/type HTTP/1.1\r\nHost: localhost\r\nX-LinDeck-Token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
                    payload.len()
                )
                .as_bytes(),
            )
            .unwrap();
        let mut resp_post = String::new();
        let _ = post_req.read_to_string(&mut resp_post);
        let after = mgr.status();
        if st.clipboard_backend != "不可用" {
            assert!(resp_post.starts_with("HTTP/1.1 200"), "resp_post={resp_post}");
            assert!(resp_post.contains("\"ok\":true"));
            assert_eq!(after.sent_count, 1);
            assert_eq!(after.recent_items[0].preview, "你好SteamDeck");

            let cleared = mgr.clear_history();
            assert_eq!(cleared.sent_count, 0);
            assert!(cleared.recent_items.is_empty());
        } else {
            assert!(resp_post.starts_with("HTTP/1.1 500"), "resp_post={resp_post}");
            assert!(resp_post.contains("\"ok\":false"));
            assert!(after.last_error.is_some());
        }

        let stopped = mgr.stop().unwrap();
        assert!(!stopped.running);
    }
}
