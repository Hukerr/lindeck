//! Pure Rust core modules for LinDeck.
//!
//! Architecture invariant: NO module under `core/` may depend on the Tauri runtime crate.

pub mod archive;
pub mod bloodborne;
pub mod daemon;
pub mod db;
pub mod decky_diagnostics;
pub mod decky_i18n;
pub mod desktop_shortcut;
pub mod emulators;
pub mod env;
pub mod epic;
pub mod epic_deck;
pub mod epic_zh_titles;
pub mod error;
pub mod files;
pub mod gamemode;
pub mod games;
pub mod hardware;
pub mod host_cmd;
pub mod ime;
pub mod lan_drop;
pub mod mods;
pub mod native_ports;
pub mod network;
pub mod param_sfo;
pub mod proc_sys;
pub mod runtime_download;
pub mod save_archive;
pub mod software;
pub mod steam;
pub mod steam_keyboard;
pub mod steam_vdf;
pub mod streaming;
pub mod system_ops;
pub mod touch_keyboard;
pub mod updater;
