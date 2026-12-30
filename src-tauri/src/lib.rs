pub mod commands;
pub mod core;

use crate::commands::AppState;
use crate::core::db::Database;
use crate::core::env::{is_gamescope_session, resolve_data_dir};
use crate::core::ime::RemoteInputManager;
use crate::core::lan_drop::LanDropManager;
use crate::core::proc_sys::TelemetryCollector;
use crate::core::system_ops::InhibitManager;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, RunEvent, WindowEvent};

fn setup_tray(app: &tauri::App, is_gamescope: bool) -> bool {
    if is_gamescope {
        return false;
    }

    let Ok(show_item) = MenuItem::with_id(app, "show", "显示 LinDeck", true, None::<&str>) else {
        return false;
    };
    let Ok(keyboard_item) = MenuItem::with_id(app, "keyboard", "打开触屏键盘", true, None::<&str>) else {
        return false;
    };
    let Ok(quit_item) = MenuItem::with_id(app, "quit", "退出 LinDeck", true, None::<&str>) else {
        return false;
    };
    let Ok(menu) = Menu::with_items(app, &[&show_item, &keyboard_item, &quit_item]) else {
        return false;
    };

    let mut builder = TrayIconBuilder::with_id("lindeck-tray")
        .tooltip("LinDeck · SteamOS & Linux Control Deck")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "keyboard" => {
                let handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    use crate::core::touch_keyboard::{control, Action};
                    if let Err(err) = control(Action::Show, false) {
                        eprintln!("触屏键盘未能打开，{err}");
                        if let Some(win) = handle.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.unminimize();
                        }
                    }
                });
            }
            "quit" => {
                if let Some(st) = app.try_state::<AppState>() {
                    st.inhibit.release();
                    let _ = st.lan_drop.stop();
                    let _ = st.remote_input.stop();
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    if win.is_visible().unwrap_or(false) {
                        let _ = win.hide();
                    } else {
                        let _ = win.show();
                        let _ = win.unminimize();
                        let _ = win.set_focus();
                    }
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app).is_ok()
}

pub fn parse_relaunch_wait_pid<I, S>(args: I) -> Option<u32>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let s = arg.as_ref();
        if s == "--relaunch-wait-pid" {
            if let Some(val) = iter.next() {
                if let Ok(pid) = val.as_ref().trim().parse::<u32>() {
                    if pid > 0 {
                        return Some(pid);
                    }
                }
            }
        } else if let Some(rest) = s.strip_prefix("--relaunch-wait-pid=") {
            if let Ok(pid) = rest.trim().parse::<u32>() {
                if pid > 0 {
                    return Some(pid);
                }
            }
        }
    }
    None
}

pub fn is_proc_stat_dead_or_zombie(stat_content: &str) -> bool {
    let Some(rparen_idx) = stat_content.rfind(')') else {
        return false;
    };
    let after = stat_content[rparen_idx + 1..].trim_start();
    matches!(after.chars().next(), Some('Z' | 'X' | 'x'))
}

fn wait_for_old_instance_exit_in_proc(
    proc_root: &std::path::Path,
    pid: u32,
    max_wait: std::time::Duration,
    settle: std::time::Duration,
) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let stat_path = proc_root.join(pid.to_string()).join("stat");
    let start = std::time::Instant::now();
    loop {
        match std::fs::read_to_string(&stat_path) {
            Ok(content) => {
                if is_proc_stat_dead_or_zombie(&content) {
                    if !settle.is_zero() {
                        std::thread::sleep(settle);
                    }
                    return true;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !settle.is_zero() {
                    std::thread::sleep(settle);
                }
                return true;
            }
            Err(_) => {
                #[cfg(target_os = "linux")]
                {
                    let alive = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0;
                    if !alive {
                        if !settle.is_zero() {
                            std::thread::sleep(settle);
                        }
                        return true;
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    return true;
                }
            }
        }
        if start.elapsed() >= max_wait {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

pub fn run() {
    if let Some(old_pid) = parse_relaunch_wait_pid(std::env::args().skip(1)) {
        wait_for_old_instance_exit_in_proc(
            std::path::Path::new("/proc"),
            old_pid,
            std::time::Duration::from_secs(10),
            std::time::Duration::from_millis(150),
        );
    }

    let data_dir = resolve_data_dir();
    let db_path = data_dir.join("lindeck.db");
    let db = Arc::new(Database::open(&db_path).expect("failed to initialize LinDeck SQLite database"));
    let telemetry = Arc::new(TelemetryCollector::new());
    let inhibit = Arc::new(InhibitManager::new());
    let lan_drop = Arc::new(LanDropManager::new());
    let remote_input = Arc::new(RemoteInputManager::new());
    let tray_available = Arc::new(AtomicBool::new(false));
    let is_gamescope = is_gamescope_session();

    let state = AppState {
        db: Arc::clone(&db),
        telemetry,
        inhibit: Arc::clone(&inhibit),
        lan_drop: Arc::clone(&lan_drop),
        remote_input: Arc::clone(&remote_input),
        tray_available: Arc::clone(&tray_available),
        is_gamescope,
    };

    let inhibit_on_exit = Arc::clone(&inhibit);
    let lan_drop_on_exit = Arc::clone(&lan_drop);
    let remote_input_on_exit = Arc::clone(&remote_input);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        .manage(state)
        .setup(move |app| {
            if let Err(err) = core::software::migrate_legacy_windows_wrapper(&data_dir) {
                eprintln!("无法更新旧版软件启动脚本，请重新生成 Windows 快捷方式：{err}");
            }
            let ok = setup_tray(app, is_gamescope);
            tray_available.store(ok, Ordering::Relaxed);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if let Some(st) = app.try_state::<AppState>() {
                    let has_tray = st.tray_available.load(Ordering::Relaxed);
                    let minimize = st
                        .db
                        .get_settings()
                        .map(|s| s.minimize_to_tray_on_close)
                        .unwrap_or(false);
                    if has_tray && !st.is_gamescope && minimize {
                        api.prevent_close();
                        let _ = window.hide();
                        return;
                    }
                    st.inhibit.release();
                    let _ = st.lan_drop.stop();
                    let _ = st.remote_input.stop();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::get_overview_snapshot,
            commands::get_hardware_spec,
            commands::export_hardware_spec_txt,
            commands::get_ssh_status,
            commands::toggle_ssh,
            commands::get_inhibit_status,
            commands::toggle_inhibit,
            commands::list_bento_shortcuts,
            commands::save_bento_shortcut,
            commands::delete_bento_shortcut,
            commands::launch_shortcut,
            commands::scan_storage_overview,
            commands::clean_steam_entry,
            commands::clean_user_cache_entry,
            commands::clean_all_orphaned_steam,
            commands::clean_all_user_caches,
            commands::probe_dual_ip,
            commands::get_network_snapshot,
            commands::ping_once,
            commands::ttl_traceroute,
            commands::speedtest_https,
            commands::list_audit_logs,
            commands::get_settings,
            commands::save_settings,
            commands::get_db_stats,
            commands::export_config_json,
            commands::import_config_json,
            commands::get_file_finder_bootstrap,
            commands::search_files,
            commands::reveal_in_file_manager,
            commands::open_file_default,
            commands::chmod_appimage_executable,
            commands::explorer_virtual_drives,
            commands::explorer_list_dir,
            commands::explorer_mkdir,
            commands::explorer_rename,
            commands::explorer_copy_move,
            commands::explorer_trash,
            commands::explorer_preview_text,
            commands::explorer_inspect_archive,
            commands::explorer_extract_archive,
            commands::explorer_compress_entries,
            commands::explorer_entry_properties,
            commands::explorer_set_executable,
            commands::check_for_updates,
            commands::snooze_update,
            commands::skip_update_version,
            commands::apply_update,
            commands::diagnose_steam_login,
            commands::repair_steam_login_cache,
            commands::optimize_wifi_for_steam,
            commands::inspect_decky_environment,
            commands::set_decky_service_state,
            commands::toggle_cef_debugging,
            commands::fetch_plugin_catalog,
            commands::install_catalog_plugin,
            commands::install_local_plugin_zip,
            commands::toggle_decky_plugin,
            commands::uninstall_decky_plugin,
            commands::backup_decky_settings,
            commands::get_desktop_shortcut_status,
            commands::create_lindeck_desktop_shortcut,
            commands::remove_lindeck_desktop_shortcut,
            commands::create_app_desktop_shortcut,
            commands::manage_mako,
            commands::open_remote_play_page,
            commands::manage_pc_streaming,
            commands::deploy_lsfg_vk_v2,
            commands::set_decky_passwordless_mode,
            commands::localize_installed_plugins,
            commands::restore_installed_plugin_i18n,
            commands::diagnose_decky_recovery,
            commands::inspect_decky_diagnostics,
            commands::set_decky_isolated,
            commands::repair_decky_service_and_cef,
            commands::install_or_switch_decky_loader,
            commands::batch_update_installed_plugins,
            commands::set_decky_safe_mode,
            commands::inspect_game_hub,
            commands::open_game_official_url,
            commands::download_game_official_installer,
            commands::get_game_installer_download_progress,
            commands::pick_game_exe_path,
            commands::register_non_steam_game,
            commands::retarget_non_steam_shortcut,
            commands::update_game_proton_tool,
            commands::launch_managed_game,
            commands::repair_managed_game_shortcut,
            commands::launch_game_smart_proton,
            commands::launch_game_updater_in_prefix,
            commands::install_steam_runtime_tool,
            commands::get_community_proton_install_progress,
            commands::install_community_proton_runtime,
            commands::diagnose_genshin_crash_logs,
            commands::inspect_genshin_routes_plugin,
            commands::install_genshin_routes_plugin,
            commands::inspect_genshin_video_plugin,
            commands::install_genshin_video_plugin,
            commands::clean_proton_logs,
            commands::apply_game_display_fix,
            commands::register_cloud_web_shortcut,
            commands::create_game_desktop_shortcut,
            commands::scan_moddable_games,
            commands::scan_download_mod_candidates,
            commands::inspect_mod_source,
            commands::install_mod_from_source,
            commands::set_mod_enabled,
            commands::set_mod_priority,
            commands::uninstall_mod,
            commands::get_recommended_launch_options,
            commands::get_legitimate_mod_sources,
            commands::pick_mod_source_path,
            commands::open_mod_external_url,
            commands::inspect_psp_hub,
            commands::get_emulator_install_progress,
            commands::install_psp_runtime,
            commands::apply_psp_golden_preset,
            commands::pick_psp_game_files,
            commands::import_psp_game_files,
            commands::open_psp_folder,
            commands::launch_psp_desktop,
            commands::sync_psp_steam_shortcut,
            commands::remove_psp_steam_shortcut,
            commands::delete_psp_game_file,
            commands::start_psp_lan_drop,
            commands::get_psp_lan_drop_status,
            commands::switch_psp_lan_drop_ip,
            commands::stop_psp_lan_drop,
            commands::set_psp_internal_resolution,
            commands::repair_psp_runtime_permissions,
            commands::inspect_psp_saves,
            commands::backup_psp_saves,
            commands::restore_psp_saves_backup,
            commands::delete_psp_savestate,
            commands::pick_psp_backup_zip,
            commands::set_psp_active_rom_dir,
            commands::pick_psp_rom_dir,
            commands::add_psp_custom_rom_dir,
            commands::remove_psp_custom_rom_dir,
            commands::migrate_psp_game_to_library,
            commands::inspect_software_hub,
            commands::check_software_update,
            commands::get_software_download_progress,
            commands::download_software_installer,
            commands::update_software_profile,
            commands::apply_software_cjk_fonts,
            commands::launch_software_installer,
            commands::rescan_software_windows_exe,
            commands::pick_software_exe_path,
            commands::launch_software_windows,
            commands::launch_software_webapp,
            commands::launch_software_webapp_diagnostics,
            commands::sync_software_shortcut,
            commands::remove_software_shortcut,
            commands::clear_software_cache,
            commands::backup_software_prefix,
            commands::reset_software_windows_prefix,
            commands::uninstall_software_mode,
            commands::open_software_folder,
            commands::inspect_bloodborne_hub,
            commands::inspect_bloodborne_game_dir,
            commands::pick_bloodborne_folder,
            commands::set_bloodborne_game_paths,
            commands::start_bloodborne_runtime_install,
            commands::get_bloodborne_install_progress,
            commands::cancel_bloodborne_runtime_install,
            commands::rollback_bloodborne_runtime,
            commands::repair_bloodborne_runtime_permissions,
            commands::skip_bloodborne_remote_version,
            commands::preview_bloodborne_preset_diff,
            commands::apply_bloodborne_steamdeck_preset,
            commands::revert_bloodborne_preset,
            commands::launch_bloodborne,
            commands::sync_bloodborne_steam_shortcut,
            commands::remove_bloodborne_steam_shortcut,
            commands::inspect_bloodborne_saves,
            commands::inspect_bloodborne_backup_zip,
            commands::backup_bloodborne_saves,
            commands::restore_bloodborne_saves_backup,
            commands::migrate_bloodborne_saves_to_ssd,
            commands::read_bloodborne_recent_log,
            commands::open_bloodborne_folder,
            commands::inspect_epic_hub,
            commands::start_epic_runtime_install,
            commands::get_epic_runtime_install_progress,
            commands::cancel_epic_runtime_install,
            commands::repair_epic_runtime,
            commands::open_epic_login_in_browser,
            commands::open_epic_login_window,
            commands::get_epic_auto_login_status,
            commands::login_epic_with_code,
            commands::import_existing_epic_session,
            commands::logout_epic_account,
            commands::refresh_epic_library,
            commands::stream_epic_cards,
            commands::cancel_epic_cards,
            commands::inspect_epic_game_size,
            commands::start_epic_game_install,
            commands::get_epic_game_task_progress,
            commands::cancel_epic_game_task,
            commands::start_epic_game_maintenance,
            commands::sync_epic_game_saves,
            commands::uninstall_epic_game,
            commands::sync_epic_game_to_steam,
            commands::sync_all_installed_epic_to_steam,
            commands::remove_epic_game_from_steam,
            commands::launch_epic_game_via_steam,
            commands::update_epic_settings,
            commands::pick_epic_install_dir,
            commands::open_epic_folder,
            commands::inspect_ime_hub,
            commands::touch_keyboard,
            commands::inspect_steam_keyboard,
            commands::configure_steam_keyboard,
            commands::start_ime_setup,
            commands::get_ime_task_progress,
            commands::apply_ime_config,
            commands::restart_ime_daemon,
            commands::deploy_rime_schema,
            commands::configure_chromium_wayland_ime,
            commands::open_fcitx5_configtool,
            commands::manage_corekeyboard,
            commands::uninstall_or_restore_ime,
            commands::get_remote_input_status,
            commands::start_remote_input_server,
            commands::stop_remote_input_server,
            commands::clear_remote_input_history,
            commands::read_deck_clipboard,
            commands::write_deck_clipboard,
            commands::inspect_native_ports_hub,
            commands::start_native_port_install,
            commands::get_native_port_install_progress,
            commands::cancel_native_port_install,
            commands::pick_native_port_asset_files,
            commands::validate_soh_rom,
            commands::import_native_port_assets,
            commands::apply_native_port_preset,
            commands::sync_native_port_steam_shortcut,
            commands::remove_native_port_steam_shortcut,
            commands::launch_native_port_desktop,
            commands::repair_native_port_runtime,
            commands::backup_native_port_saves,
            commands::open_native_port_folder,
        ])
        .build(tauri::generate_context!())
        .expect("error while building LinDeck Tauri application");

    app.run(move |_app_handle, event| {
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            inhibit_on_exit.release();
            let _ = lan_drop_on_exit.stop();
            let _ = remote_input_on_exit.stop();
            let _ = core::touch_keyboard::control(core::touch_keyboard::Action::Stop, false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        is_proc_stat_dead_or_zombie, parse_relaunch_wait_pid, wait_for_old_instance_exit_in_proc,
    };
    use std::time::Duration;

    #[test]
    fn parses_relaunch_wait_pid_space_and_equals_forms() {
        assert_eq!(
            parse_relaunch_wait_pid(["--foo", "--relaunch-wait-pid", "4210", "--bar"]),
            Some(4210)
        );
        assert_eq!(
            parse_relaunch_wait_pid(["--relaunch-wait-pid=9981"]),
            Some(9981)
        );
        assert_eq!(parse_relaunch_wait_pid(["--relaunch-wait-pid", "0"]), None);
        assert_eq!(
            parse_relaunch_wait_pid(["--relaunch-wait-pid=not-a-pid"]),
            None
        );
        assert_eq!(parse_relaunch_wait_pid(["--relaunch-wait-pid"]), None);
    }

    #[test]
    fn detects_dead_and_zombie_proc_stat_even_with_parens_in_comm() {
        assert!(is_proc_stat_dead_or_zombie(
            "1234 (LinDeck (App)) Z 1 1234 1234 0 -1 0 0 0 0 0"
        ));
        assert!(is_proc_stat_dead_or_zombie("1234 (lindeck) X 1 1234"));
        assert!(is_proc_stat_dead_or_zombie("1234 (lindeck) x 1 1234"));
        assert!(!is_proc_stat_dead_or_zombie(
            "1234 (LinDeck (App)) S 1 1234 1234"
        ));
        assert!(!is_proc_stat_dead_or_zombie("1234 (lindeck) R 1 1234"));
        assert!(!is_proc_stat_dead_or_zombie("malformed"));
    }

    #[test]
    fn wait_for_old_instance_returns_immediately_when_proc_missing_or_zombie() {
        let dir = std::env::temp_dir().join(format!(
            "lindeck-relaunch-wait-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Missing pid -> exits immediately
        assert!(wait_for_old_instance_exit_in_proc(
            &dir,
            999_991,
            Duration::from_millis(200),
            Duration::from_millis(0)
        ));

        // Zombie stat -> exits immediately
        let z_dir = dir.join("999992");
        std::fs::create_dir_all(&z_dir).unwrap();
        std::fs::write(z_dir.join("stat"), "999992 (lindeck) Z 1 1").unwrap();
        assert!(wait_for_old_instance_exit_in_proc(
            &dir,
            999_992,
            Duration::from_millis(200),
            Duration::from_millis(0)
        ));

        // Still running ('S') -> hits bounded timeout and returns false
        let s_dir = dir.join("999993");
        std::fs::create_dir_all(&s_dir).unwrap();
        std::fs::write(s_dir.join("stat"), "999993 (lindeck) S 1 1").unwrap();
        assert!(!wait_for_old_instance_exit_in_proc(
            &dir,
            999_993,
            Duration::from_millis(80),
            Duration::from_millis(0)
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
