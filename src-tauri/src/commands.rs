use crate::core::archive::{
    compress_entries_windows_style, extract_archive_windows_style, inspect_archive,
    ArchiveInspection, CompressArchiveResult, ExtractArchiveResult,
};
use crate::core::bloodborne::{
    apply_bloodborne_steamdeck_preset as core_apply_bloodborne_steamdeck_preset,
    backup_bloodborne_saves as core_backup_bloodborne_saves,
    cancel_bloodborne_runtime_install as core_cancel_bloodborne_runtime_install,
    get_bloodborne_install_progress as core_get_bloodborne_install_progress,
    inspect_bloodborne_backup_zip as core_inspect_bloodborne_backup_zip,
    inspect_bloodborne_game_dir as core_inspect_bloodborne_game_dir,
    inspect_bloodborne_hub as core_inspect_bloodborne_hub,
    inspect_bloodborne_saves as core_inspect_bloodborne_saves,
    launch_bloodborne as core_launch_bloodborne,
    migrate_bloodborne_saves_to_ssd as core_migrate_bloodborne_saves_to_ssd,
    open_bloodborne_folder as core_open_bloodborne_folder,
    pick_bloodborne_folder as core_pick_bloodborne_folder,
    preview_bloodborne_preset_diff as core_preview_bloodborne_preset_diff,
    read_bloodborne_recent_log as core_read_bloodborne_recent_log,
    remove_bloodborne_steam_shortcut as core_remove_bloodborne_steam_shortcut,
    repair_bloodborne_runtime_permissions as core_repair_bloodborne_runtime_permissions,
    restore_bloodborne_saves_backup as core_restore_bloodborne_saves_backup,
    revert_bloodborne_preset as core_revert_bloodborne_preset,
    rollback_bloodborne_runtime as core_rollback_bloodborne_runtime,
    set_bloodborne_game_paths as core_set_bloodborne_game_paths,
    skip_bloodborne_remote_version as core_skip_bloodborne_remote_version,
    start_bloodborne_runtime_install as core_start_bloodborne_runtime_install,
    sync_bloodborne_steam_shortcut as core_sync_bloodborne_steam_shortcut,
    BloodborneBackupInspectResult, BloodborneGameDirCheck, BloodborneGamePathsResult,
    BloodborneHubOverview, BloodborneInstallProgress, BloodborneLaunchResult,
    BloodborneMigrateSavesResult, BloodbornePresetApplyResult, BloodbornePresetDiff,
    BloodborneRecentLog, BloodborneRepairResult, BloodborneRollbackResult,
    BloodborneSaveBackupResult, BloodborneSaveRestoreResult, BloodborneSavesOverview,
    BloodborneShortcutSyncResult,
};
use crate::core::db::{AppSettings, AuditEntry, BentoShortcut, ConfigExport, Database, DbStats};
use crate::core::desktop_shortcut::{
    create_app_desktop_shortcut as core_create_app_desktop_shortcut,
    create_lindeck_desktop_shortcut as core_create_lindeck_desktop_shortcut,
    get_lindeck_desktop_shortcut_status as core_get_lindeck_desktop_shortcut_status,
    remove_lindeck_desktop_shortcut as core_remove_lindeck_desktop_shortcut,
    DesktopShortcutResult, DesktopShortcutStatus,
};
use crate::core::emulators::{
    add_psp_custom_rom_dir as core_add_psp_custom_rom_dir,
    apply_psp_golden_preset as core_apply_psp_golden_preset,
    backup_psp_saves as core_backup_psp_saves,
    delete_psp_game_file as core_delete_psp_game_file,
    delete_psp_savestate as core_delete_psp_savestate,
    get_emulator_install_progress as core_get_emulator_install_progress,
    import_psp_game_files as core_import_psp_game_files,
    inspect_psp_hub as core_inspect_psp_hub,
    inspect_psp_saves as core_inspect_psp_saves,
    install_psp_runtime as core_install_psp_runtime,
    launch_psp_desktop as core_launch_psp_desktop,
    migrate_psp_game_to_library as core_migrate_psp_game_to_library,
    open_psp_folder as core_open_psp_folder,
    pick_psp_backup_zip as core_pick_psp_backup_zip,
    pick_psp_game_files as core_pick_psp_game_files,
    pick_psp_rom_dir as core_pick_psp_rom_dir,
    psp_lan_drop_config as core_psp_lan_drop_config,
    remove_psp_custom_rom_dir as core_remove_psp_custom_rom_dir,
    remove_psp_steam_shortcut as core_remove_psp_steam_shortcut,
    repair_psp_runtime_permissions as core_repair_psp_runtime_permissions,
    restore_psp_saves_backup as core_restore_psp_saves_backup,
    set_psp_active_rom_dir as core_set_psp_active_rom_dir,
    set_psp_internal_resolution as core_set_psp_internal_resolution,
    sync_psp_steam_shortcut as core_sync_psp_steam_shortcut, ApplyPspPresetRequest,
    ApplyPspPresetResult, DeletePspGameResult, EmulatorInstallProgress,
    InstallEmulatorRuntimeResult, PspHubOverview, PspImportResult, PspMigrateGameResult,
    PspRomLibraryDir, PspSaveBackupResult, PspSaveRestoreResult, PspSavesOverview,
    SyncPspShortcutRequest, SyncPspShortcutResult,
};
use crate::core::env::{collect_environment_info, EnvironmentInfo};
use crate::core::epic::{
    cancel_epic_game_task as core_cancel_epic_game_task,
    cancel_epic_runtime_install as core_cancel_epic_runtime_install,
    extract_epic_callback_code_from_url as core_extract_epic_callback_code_from_url,
    get_epic_auto_login_status as core_get_epic_auto_login_status,
    get_epic_game_task_progress as core_get_epic_game_task_progress,
    get_epic_runtime_install_progress as core_get_epic_runtime_install_progress,
    import_existing_epic_session as core_import_existing_epic_session,
    inspect_epic_game_size as core_inspect_epic_game_size,
    inspect_epic_hub as core_inspect_epic_hub,
    launch_epic_game_via_steam as core_launch_epic_game_via_steam,
    login_epic_with_code as core_login_epic_with_code,
    logout_epic_account as core_logout_epic_account,
    mark_epic_auto_login_closed_if_waiting as core_mark_epic_auto_login_closed_if_waiting,
    open_epic_folder as core_open_epic_folder,
    open_epic_login_in_browser as core_open_epic_login_in_browser,
    pick_epic_install_dir as core_pick_epic_install_dir,
    refresh_epic_library as core_refresh_epic_library,
    remove_epic_game_from_steam as core_remove_epic_game_from_steam,
    repair_epic_runtime as core_repair_epic_runtime,
    reset_epic_auto_login_waiting as core_reset_epic_auto_login_waiting,
    set_epic_auto_login_error as core_set_epic_auto_login_error,
    set_epic_auto_login_logging_in as core_set_epic_auto_login_logging_in,
    set_epic_auto_login_success as core_set_epic_auto_login_success,
    start_epic_game_install as core_start_epic_game_install,
    start_epic_game_maintenance as core_start_epic_game_maintenance,
    start_epic_runtime_install as core_start_epic_runtime_install,
    stream_epic_cards as core_stream_epic_cards,
    sync_all_installed_epic_to_steam as core_sync_all_installed_epic_to_steam,
    sync_epic_game_saves as core_sync_epic_game_saves,
    sync_epic_game_to_steam as core_sync_epic_game_to_steam,
    uninstall_epic_game as core_uninstall_epic_game,
    update_epic_settings as core_update_epic_settings, EpicActionResult, EpicAutoLoginStatus,
    EpicBatchSteamSyncResult, EpicCardEvent, EpicGameSizeInfo, EpicGameTaskProgress,
    EpicHubOverview, EpicInstallGameReq, EpicLibraryRefreshResult, EpicLoginResult,
    EpicPersistedConfig, EpicRuntimeInstallProgress, EpicSettingsUpdateReq, EpicSteamSyncRequest,
    EpicSteamSyncResult, EPIC_OFFICIAL_LOGIN_URL, EPIC_SWITCH_ACCOUNT_LOGIN_URL,
};
use crate::core::files::{
    copy_or_move_entries, create_directory_in, get_entry_properties, list_directory_contents,
    list_virtual_drives, load_file_finder_bootstrap, make_appimage_executable, open_path_default,
    read_text_file_preview, rename_entry_safe, reveal_path_in_file_manager, run_file_search,
    set_entry_executable, trash_entries_safe, DirectoryListing, EntryProperties, FileEntry,
    FileFinderBootstrap, FileOpResult, FileSearchRequest, FileSearchResponse, TextFilePreview,
    TrashResult, VirtualDrive,
};
use crate::core::gamemode::{
    backup_decky_settings as core_backup_decky_settings,
    batch_update_installed_plugins as core_batch_update_installed_plugins,
    deploy_lsfg_vk_v2 as core_deploy_lsfg_vk_v2,
    diagnose_decky_recovery as core_diagnose_decky_recovery,
    diagnose_steam_login as core_diagnose_steam_login,
    fetch_plugin_catalog as core_fetch_plugin_catalog,
    inspect_decky_environment as core_inspect_decky_environment,
    install_catalog_plugin as core_install_catalog_plugin,
    install_local_plugin_zip as core_install_local_plugin_zip,
    install_or_switch_decky_loader as core_install_or_switch_decky_loader,
    localize_installed_plugins as core_localize_installed_plugins,
    optimize_wifi_for_steam as core_optimize_wifi_for_steam,
    repair_decky_service_and_cef as core_repair_decky_service_and_cef,
    repair_steam_login_cache as core_repair_steam_login_cache,
    restore_installed_plugin_i18n as core_restore_installed_plugin_i18n,
    set_decky_passwordless_mode as core_set_decky_passwordless_mode,
    set_decky_safe_mode as core_set_decky_safe_mode,
    set_decky_service_state as core_set_decky_service_state,
    toggle_cef_debugging as core_toggle_cef_debugging,
    toggle_decky_plugin as core_toggle_decky_plugin,
    uninstall_decky_plugin as core_uninstall_decky_plugin, BatchI18nResult,
    BatchPluginUpdateResult, DeckyActionResult, DeckyBackupResult, DeckyEnvironmentStatus,
    DeckyPasswordlessResult, DeckyRecoveryActionResult, DeckyRecoveryReport, DeckySafeModeResult,
    DeckyServiceResult, InstalledDeckyPlugin, LsfgDeployResult, PluginCatalogReport,
    PluginInstallResult, SteamCacheRepairResult, SteamLoginDiagnostics, WifiOptimizeResult,
};
use crate::core::games::{
    apply_game_display_fix as core_apply_game_display_fix,
    clean_proton_logs as core_clean_proton_logs,
    create_game_desktop_shortcut as core_create_game_desktop_shortcut,
    diagnose_genshin_crash_logs as core_diagnose_genshin_crash_logs,
    download_game_official_installer as core_download_game_official_installer,
    get_community_proton_install_progress as core_get_community_proton_install_progress,
    get_game_installer_download_progress as core_get_game_installer_download_progress,
    inspect_game_hub_for_account as core_inspect_game_hub_for_account,
    install_community_proton_runtime as core_install_community_proton_runtime,
    install_steam_runtime_tool as core_install_steam_runtime_tool,
    launch_game_smart_proton as core_launch_game_smart_proton,
    launch_game_updater_in_prefix as core_launch_game_updater_in_prefix,
    launch_managed_game as core_launch_managed_game,
    open_game_official_url as core_open_game_official_url,
    pick_game_exe_path as core_pick_game_exe_path,
    register_cloud_web_shortcut as core_register_cloud_web_shortcut,
    register_non_steam_game as core_register_non_steam_game,
    repair_managed_game_shortcut as core_repair_managed_game_shortcut,
    retarget_non_steam_shortcut as core_retarget_non_steam_shortcut,
    update_game_proton_tool as core_update_game_proton_tool, ApplyGameDisplayFixResult,
    CleanProtonLogsResult, CloudShortcutResult, CommunityProtonInstallProgress,
    DownloadOfficialInstallerResult, GameCrashDiagnosis, GameHubOverview,
    GameInstallerDownloadProgress, InstallCommunityProtonResult, InstallSteamRuntimeResult,
    LaunchGameResult, OpenOfficialUrlResult, RegisterNonSteamGameRequest,
    RegisterNonSteamGameResult, RepairGameShortcutResult, SmartProtonLaunchResult,
    UpdateProtonToolResult,
};
use crate::core::hardware::{
    collect_hardware_spec, export_hardware_spec_to_file, HardwareExportResult, HardwareSpecReport,
};
use crate::core::software::{
    apply_software_cjk_fonts as core_apply_software_cjk_fonts,
    backup_software_prefix as core_backup_software_prefix,
    check_software_update as core_check_software_update,
    clear_software_cache as core_clear_software_cache,
    download_software_installer as core_download_software_installer,
    get_software_download_progress as core_get_software_download_progress,
    inspect_software_hub as core_inspect_software_hub,
    launch_software_installer as core_launch_software_installer,
    launch_software_webapp as core_launch_software_webapp,
    launch_software_webapp_diagnostics as core_launch_software_webapp_diagnostics,
    launch_software_windows as core_launch_software_windows,
    open_software_folder as core_open_software_folder,
    pick_software_exe_path as core_pick_software_exe_path,
    remove_software_shortcut as core_remove_software_shortcut,
    rescan_software_windows_exe as core_rescan_software_windows_exe,
    reset_software_windows_prefix as core_reset_software_windows_prefix,
    sync_software_shortcut as core_sync_software_shortcut,
    uninstall_software_mode as core_uninstall_software_mode,
    update_software_profile as core_update_software_profile, SoftwareActionResult,
    SoftwareDownloadProgress, SoftwareDownloadResult, SoftwareHubOverview, SoftwareLaunchResult,
    SoftwareProfile, SoftwareProfileUpdateReq, SoftwareShortcutInfo, SoftwareWindowsCandidate,
};
use crate::core::ime::{
    apply_ime_config as core_apply_ime_config,
    configure_chromium_wayland_ime as core_configure_chromium_wayland_ime,
    deploy_rime_schema as core_deploy_rime_schema,
    get_ime_task_progress as core_get_ime_task_progress,
    inspect_ime_hub as core_inspect_ime_hub,
    manage_corekeyboard as core_manage_corekeyboard,
    open_fcitx5_configtool as core_open_fcitx5_configtool,
    read_system_clipboard as core_read_system_clipboard,
    restart_ime_daemon as core_restart_ime_daemon,
    start_ime_setup as core_start_ime_setup,
    uninstall_or_restore_ime as core_uninstall_or_restore_ime,
    write_system_clipboard as core_write_system_clipboard,
    ImeActionResult, ImeHubOverview, ImeSetupRequest, ImeTaskProgress, ImeUserConfig,
    RemoteInputManager, RemoteInputStatus,
};
use crate::core::lan_drop::{LanDropManager, LanDropStatus};
use crate::core::mods::{
    get_legitimate_mod_sources as core_get_legitimate_mod_sources,
    get_recommended_launch_options as core_get_recommended_launch_options,
    inspect_mod_source as core_inspect_mod_source,
    install_mod_from_source as core_install_mod_from_source,
    open_mod_external_url as core_open_mod_external_url,
    pick_mod_source_path as core_pick_mod_source_path,
    scan_download_mod_candidates as core_scan_download_mod_candidates,
    scan_moddable_games as core_scan_moddable_games, set_mod_enabled as core_set_mod_enabled,
    set_mod_priority as core_set_mod_priority, uninstall_mod as core_uninstall_mod,
    DownloadModCandidate, InstallModRequest, LaunchOptionRecommendation,
    LegitimateModSourcesReport, ModInstallResult, ModManagerOverview, ModSourceInspection,
    ModToggleResult, ModUninstallResult,
};
use crate::core::native_ports::{
    apply_native_port_preset as core_apply_native_port_preset,
    backup_native_port_saves as core_backup_native_port_saves,
    cancel_native_port_install as core_cancel_native_port_install,
    get_native_port_install_progress as core_get_native_port_install_progress,
    import_native_port_assets as core_import_native_port_assets,
    inspect_native_ports_hub as core_inspect_native_ports_hub,
    launch_native_port_desktop as core_launch_native_port_desktop,
    open_native_port_folder as core_open_native_port_folder,
    pick_native_port_asset_files as core_pick_native_port_asset_files,
    remove_native_port_steam_shortcut as core_remove_native_port_steam_shortcut,
    repair_native_port_runtime as core_repair_native_port_runtime,
    start_native_port_install as core_start_native_port_install,
    sync_native_port_steam_shortcut as core_sync_native_port_steam_shortcut,
    validate_soh_rom as core_validate_soh_rom, NativePortActionResult, NativePortBackupResult,
    NativePortImportResult, NativePortInstallProgress, NativePortInstallRequest,
    NativePortRomCheck, NativePortShortcutSyncResult, NativePortsHubOverview,
};
use crate::core::network::{
    collect_network_snapshot, probe_dual_channel_ip, run_https_speedtest, run_ping_once,
    run_ttl_traceroute, DualIpReport, NetworkSnapshot, PingSample, SpeedtestResult, TraceHop,
};
use crate::core::proc_sys::{BlockDeviceInfo, MountUsage, OverviewSnapshot, TelemetryCollector};
use crate::core::steam::{
    clean_all_allowlisted_caches, clean_all_orphaned_compatdata, clean_cache_target,
    clean_steam_target, scan_storage_and_steam, BatchCleanupResult, CleanupResult,
    StorageSteamScan,
};
use crate::core::system_ops::{
    launch_bento_shortcut, query_ssh_status, set_ssh_enabled, validate_bento_target,
    InhibitManager, InhibitStatus, SshStatus,
};
use crate::core::updater::{
    check_updates_dual_source, download_and_apply_update, should_auto_check, ApplyUpdateResult,
    UpdateCheckReport, UpdateProbeCache,
};
use chrono::{Duration, Utc};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, State};

pub struct AppState {
    pub db: Arc<Database>,
    pub telemetry: Arc<TelemetryCollector>,
    pub inhibit: Arc<InhibitManager>,
    pub lan_drop: Arc<LanDropManager>,
    pub remote_input: Arc<RemoteInputManager>,
    pub tray_available: Arc<AtomicBool>,
    pub is_gamescope: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeBootstrap {
    pub env: EnvironmentInfo,
    pub settings: AppSettings,
    pub tray_available: bool,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StorageOverviewPayload {
    pub mounts: Vec<MountUsage>,
    pub block_devices: Vec<BlockDeviceInfo>,
    pub steam_scan: StorageSteamScan,
}

fn map_err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[tauri::command]
pub async fn get_bootstrap(state: State<'_, AppState>) -> Result<RuntimeBootstrap, String> {
    let db = Arc::clone(&state.db);
    let tray_available = state.tray_available.load(Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let env = collect_environment_info();
        let settings = db.get_settings().map_err(map_err)?;
        Ok(RuntimeBootstrap {
            env,
            settings,
            tray_available,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        })
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_overview_snapshot(
    state: State<'_, AppState>,
) -> Result<OverviewSnapshot, String> {
    let telemetry = Arc::clone(&state.telemetry);
    tauri::async_runtime::spawn_blocking(move || Ok(telemetry.collect_overview()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn get_hardware_spec(state: State<'_, AppState>) -> Result<HardwareSpecReport, String> {
    let telemetry = Arc::clone(&state.telemetry);
    tauri::async_runtime::spawn_blocking(move || Ok(collect_hardware_spec(&telemetry)))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn export_hardware_spec_txt(
    state: State<'_, AppState>,
) -> Result<HardwareExportResult, String> {
    let telemetry = Arc::clone(&state.telemetry);
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = export_hardware_spec_to_file(&telemetry);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "hardware",
                    "export_spec_txt",
                    &done.filename,
                    &done.path,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "hardware",
                    "export_spec_txt",
                    "hardware_spec.txt",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_ssh_status() -> Result<SshStatus, String> {
    tauri::async_runtime::spawn_blocking(query_ssh_status)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn toggle_ssh(state: State<'_, AppState>, enable: bool) -> Result<SshStatus, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = set_ssh_enabled(enable);
        match &res {
            Ok(st) => {
                let _ = db.record_audit(
                    "system",
                    if enable { "sshd_enable" } else { "sshd_disable" },
                    &st.unit_name,
                    &format!("SSH service active={}, enabled={}", st.active, st.enabled),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "system",
                    if enable { "sshd_enable" } else { "sshd_disable" },
                    "sshd.service",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_inhibit_status(state: State<'_, AppState>) -> Result<InhibitStatus, String> {
    let inhibit = Arc::clone(&state.inhibit);
    tauri::async_runtime::spawn_blocking(move || Ok(inhibit.status()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn toggle_inhibit(
    state: State<'_, AppState>,
    enable: bool,
    reason: Option<String>,
) -> Result<InhibitStatus, String> {
    let inhibit = Arc::clone(&state.inhibit);
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = inhibit.set_enabled(enable, reason.as_deref());
        match &res {
            Ok(st) => {
                let _ = db.record_audit(
                    "system",
                    if enable {
                        "inhibit_start"
                    } else {
                        "inhibit_stop"
                    },
                    "systemd-inhibit",
                    if st.active {
                        "Temporary keep-awake active (released automatically on app exit)"
                    } else {
                        "Temporary keep-awake released"
                    },
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "system",
                    "inhibit_toggle",
                    "systemd-inhibit",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn list_bento_shortcuts(
    state: State<'_, AppState>,
) -> Result<Vec<BentoShortcut>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || db.list_shortcuts().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn save_bento_shortcut(
    state: State<'_, AppState>,
    shortcut: BentoShortcut,
) -> Result<BentoShortcut, String> {
    validate_bento_target(&shortcut.kind, &shortcut.target).map_err(map_err)?;
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let saved = db.upsert_shortcut(shortcut).map_err(map_err)?;
        let _ = db.record_audit(
            "bento",
            "shortcut_save",
            &saved.title,
            &format!("[{}] {}", saved.kind, saved.target),
            0,
            "ok",
        );
        Ok(saved)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn delete_bento_shortcut(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let ok = db.delete_shortcut(&id).map_err(map_err)?;
        if ok {
            let _ = db.record_audit("bento", "shortcut_delete", &id, "Removed Bento shortcut", 0, "ok");
        }
        Ok(ok)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_shortcut(
    state: State<'_, AppState>,
    kind: String,
    target: String,
    title: String,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = launch_bento_shortcut(&kind, &target);
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(msg) => msg.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("bento", "shortcut_launch", &title, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn scan_storage_overview(
    state: State<'_, AppState>,
) -> Result<StorageOverviewPayload, String> {
    let telemetry = Arc::clone(&state.telemetry);
    tauri::async_runtime::spawn_blocking(move || {
        let mounts = telemetry.collect_mounts();
        let block_devices = telemetry.collect_block_devices();
        let steam_scan = scan_storage_and_steam();
        Ok(StorageOverviewPayload {
            mounts,
            block_devices,
            steam_scan,
        })
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn clean_steam_entry(
    state: State<'_, AppState>,
    target_path: String,
    kind: String,
    game_name: String,
) -> Result<CleanupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = clean_steam_target(&target_path, &kind);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "steam",
                    &format!("clean_{}", kind),
                    &game_name,
                    &done.target_path,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "steam",
                    &format!("clean_{}", kind),
                    &game_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn clean_user_cache_entry(
    state: State<'_, AppState>,
    target_path: String,
    label: String,
) -> Result<CleanupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = clean_cache_target(&target_path);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "cache",
                    "clean_user_cache",
                    &label,
                    &done.target_path,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "cache",
                    "clean_user_cache",
                    &label,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn clean_all_orphaned_steam(
    state: State<'_, AppState>,
) -> Result<BatchCleanupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = clean_all_orphaned_compatdata();
        match &res {
            Ok(done) => {
                let target = format!("{} 个孤立 Proton 前缀", done.cleaned_count);
                let detail = if done.cleaned_labels.is_empty() && done.errors.is_empty() {
                    "No orphaned compatdata entries found".to_string()
                } else if done.errors.is_empty() {
                    done.cleaned_labels.join(", ")
                } else {
                    format!(
                        "cleaned=[{}]; errors=[{}]",
                        done.cleaned_labels.join(", "),
                        done.errors.join("; ")
                    )
                };
                let status = if done.failed_count == 0 { "ok" } else { "error" };
                let _ = db.record_audit(
                    "steam",
                    "clean_all_orphaned_compatdata",
                    &target,
                    &detail,
                    done.total_freed_bytes,
                    status,
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "steam",
                    "clean_all_orphaned_compatdata",
                    "orphaned_compatdata",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn clean_all_user_caches(
    state: State<'_, AppState>,
) -> Result<BatchCleanupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = clean_all_allowlisted_caches();
        match &res {
            Ok(done) => {
                let target = format!("{} 项系统/Flatpak 缓存", done.cleaned_count);
                let detail = if done.cleaned_labels.is_empty() && done.errors.is_empty() {
                    "No allowlisted user caches found".to_string()
                } else if done.errors.is_empty() {
                    done.cleaned_labels.join(", ")
                } else {
                    format!(
                        "cleaned=[{}]; errors=[{}]",
                        done.cleaned_labels.join(", "),
                        done.errors.join("; ")
                    )
                };
                let status = if done.failed_count == 0 { "ok" } else { "error" };
                let _ = db.record_audit(
                    "cache",
                    "clean_all_user_caches",
                    &target,
                    &detail,
                    done.total_freed_bytes,
                    status,
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "cache",
                    "clean_all_user_caches",
                    "allowlisted_user_caches",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn probe_dual_ip() -> Result<DualIpReport, String> {
    tauri::async_runtime::spawn_blocking(probe_dual_channel_ip)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn get_network_snapshot() -> Result<NetworkSnapshot, String> {
    tauri::async_runtime::spawn_blocking(collect_network_snapshot)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn ping_once(host: String, seq: u32) -> Result<PingSample, String> {
    tauri::async_runtime::spawn_blocking(move || run_ping_once(&host, seq).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn ttl_traceroute(host: String, max_hops: u8) -> Result<Vec<TraceHop>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_ttl_traceroute(&host, max_hops).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn speedtest_https(
    state: State<'_, AppState>,
    node_id: String,
) -> Result<SpeedtestResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = run_https_speedtest(&node_id);
        if let Ok(ref ok) = res {
            let _ = db.record_audit(
                "network",
                "speedtest_https",
                &ok.node_label,
                &format!(
                    "{:.1} Mbps ({:.1} MB/s, {} streams, zero-disk)",
                    ok.mbps, ok.mb_per_sec, ok.streams
                ),
                0,
                "ok",
            );
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn list_audit_logs(
    state: State<'_, AppState>,
    category: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<AuditEntry>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        db.list_audit(category.as_deref(), limit.unwrap_or(200))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || db.get_settings().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let saved = db.save_settings(&settings).map_err(map_err)?;
        let _ = db.record_audit(
            "settings",
            "settings_update",
            "app_settings",
            &format!(
                "theme={}, tint={}, minimize_to_tray={}",
                saved.theme, saved.dark_tint, saved.minimize_to_tray_on_close
            ),
            0,
            "ok",
        );
        Ok(saved)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_db_stats(state: State<'_, AppState>) -> Result<DbStats, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || db.get_stats().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn export_config_json(state: State<'_, AppState>) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || db.export_config().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn import_config_json(
    state: State<'_, AppState>,
    json_str: String,
) -> Result<ConfigExport, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || db.import_config(&json_str).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn get_file_finder_bootstrap() -> Result<FileFinderBootstrap, String> {
    tauri::async_runtime::spawn_blocking(load_file_finder_bootstrap)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn search_files(request: FileSearchRequest) -> Result<FileSearchResponse, String> {
    tauri::async_runtime::spawn_blocking(move || run_file_search(&request))
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn reveal_in_file_manager(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || reveal_path_in_file_manager(&path).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn open_file_default(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || open_path_default(&path).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn chmod_appimage_executable(
    state: State<'_, AppState>,
    path: String,
    launch: bool,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = make_appimage_executable(&path, launch);
        match &res {
            Ok(msg) => {
                let _ = db.record_audit(
                    "files",
                    if launch {
                        "appimage_chmod_launch"
                    } else {
                        "appimage_chmod_x"
                    },
                    &path,
                    msg,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "appimage_chmod_x",
                    &path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_virtual_drives() -> Result<Vec<VirtualDrive>, String> {
    tauri::async_runtime::spawn_blocking(list_virtual_drives)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn explorer_list_dir(
    path: String,
    include_hidden: bool,
    sort_by: String,
    sort_desc: bool,
) -> Result<DirectoryListing, String> {
    tauri::async_runtime::spawn_blocking(move || {
        list_directory_contents(&path, include_hidden, &sort_by, sort_desc).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_mkdir(
    state: State<'_, AppState>,
    parent_dir: String,
    folder_name: String,
) -> Result<FileEntry, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = create_directory_in(&parent_dir, &folder_name);
        match &res {
            Ok(entry) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_mkdir",
                    &entry.name,
                    &entry.path,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_mkdir",
                    &folder_name,
                    &format!("parent={} err={}", parent_dir, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_rename(
    state: State<'_, AppState>,
    target_path: String,
    new_name: String,
) -> Result<FileEntry, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = rename_entry_safe(&target_path, &new_name);
        match &res {
            Ok(entry) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_rename",
                    &entry.name,
                    &format!("{} -> {}", target_path, entry.path),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_rename",
                    &target_path,
                    &format!("new_name={} err={}", new_name, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_copy_move(
    state: State<'_, AppState>,
    sources: Vec<String>,
    dest_dir: String,
    is_move: bool,
) -> Result<FileOpResult, String> {
    let db = Arc::clone(&state.db);
    let action = if is_move {
        "explorer_move"
    } else {
        "explorer_copy"
    };
    tauri::async_runtime::spawn_blocking(move || {
        let res = copy_or_move_entries(&sources, &dest_dir, is_move);
        match &res {
            Ok(done) => {
                let status = if done.errors.is_empty() { "ok" } else { "error" };
                let detail = if done.errors.is_empty() {
                    format!(
                        "{} item(s) -> {} (skipped={}, bytes={})",
                        done.succeeded.len(),
                        dest_dir,
                        done.skipped.len(),
                        done.total_bytes
                    )
                } else {
                    format!(
                        "succeeded={}, skipped={}, errors=[{}]",
                        done.succeeded.len(),
                        done.skipped.len(),
                        done.errors.join("; ")
                    )
                };
                let _ = db.record_audit("files", action, &dest_dir, &detail, 0, status);
            }
            Err(e) => {
                let _ = db.record_audit("files", action, &dest_dir, &e.to_string(), 0, "error");
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_trash(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<TrashResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let target_label = if paths.len() == 1 {
            paths[0].clone()
        } else {
            format!("{} 个项目", paths.len())
        };
        let res = trash_entries_safe(&paths);
        match &res {
            Ok(done) => {
                let status = if done.errors.is_empty() { "ok" } else { "error" };
                let detail = if done.errors.is_empty() {
                    format!(
                        "trashed={} -> {}",
                        done.trashed_count, done.trash_dir
                    )
                } else {
                    format!(
                        "trashed={}, errors=[{}]",
                        done.trashed_count,
                        done.errors.join("; ")
                    )
                };
                let _ = db.record_audit(
                    "files",
                    "explorer_trash",
                    &target_label,
                    &detail,
                    0,
                    status,
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_trash",
                    &target_label,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_preview_text(
    path: String,
    max_bytes: Option<usize>,
) -> Result<TextFilePreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        read_text_file_preview(&path, max_bytes.unwrap_or(65_536)).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_inspect_archive(path: String) -> Result<ArchiveInspection, String> {
    tauri::async_runtime::spawn_blocking(move || inspect_archive(&path).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_extract_archive(
    state: State<'_, AppState>,
    path: String,
    mode: String,
    custom_dest_dir: Option<String>,
    create_subfolder: bool,
) -> Result<ExtractArchiveResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = extract_archive_windows_style(
            &path,
            &mode,
            custom_dest_dir.as_deref(),
            create_subfolder,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_extract",
                    &done.archive_path,
                    &format!(
                        "mode={} tool={} -> {} ({} items)",
                        done.mode_used, done.tool_used, done.output_dir, done.extracted_count
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_extract",
                    &path,
                    &format!("mode={} err={}", mode, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_compress_entries(
    state: State<'_, AppState>,
    sources: Vec<String>,
    dest_dir: String,
    archive_name: String,
    format: String,
) -> Result<CompressArchiveResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = compress_entries_windows_style(&sources, &dest_dir, &archive_name, &format);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_compress",
                    &done.output_name,
                    &format!(
                        "format={} tool={} sources={} -> {}",
                        done.format, done.tool_used, done.source_count, done.output_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_compress",
                    &archive_name,
                    &format!("format={} err={}", format, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_entry_properties(path: String) -> Result<EntryProperties, String> {
    tauri::async_runtime::spawn_blocking(move || get_entry_properties(&path).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn explorer_set_executable(
    state: State<'_, AppState>,
    path: String,
    executable: bool,
) -> Result<EntryProperties, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = set_entry_executable(&path, executable);
        match &res {
            Ok(props) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_set_executable",
                    &props.name,
                    &format!(
                        "executable={} mode={} path={}",
                        props.is_executable, props.permissions_octal, props.path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "explorer_set_executable",
                    &path,
                    &format!("executable={} err={}", executable, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn check_for_updates(
    state: State<'_, AppState>,
    force: bool,
) -> Result<Option<UpdateCheckReport>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        // Coalesce concurrent foreground and startup checks without holding SQLite open.
        static CHECK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _check = CHECK.lock();
        let mut prefs = db.get_update_prefs_state().map_err(map_err)?;
        let now = Utc::now();
        if !force && !should_auto_check(&prefs, now) {
            return Ok(None);
        }

        let settings = db.get_settings().map_err(map_err)?;
        let mut cache = db.get_kv::<UpdateProbeCache>(UpdateProbeCache::KEY).unwrap_or_default();
        let report = check_updates_dual_source(
            env!("CARGO_PKG_VERSION"),
            &settings.update_source_pref,
            &settings.gitcode_repo,
            &settings.gitcode_token,
            &prefs,
            &mut cache,
        );
        let _ = db.set_kv(UpdateProbeCache::KEY, &cache);

        prefs.last_checked_at = Some(now.to_rfc3339());
        let _ = db.save_update_prefs_state(&prefs);
        Ok(Some(report))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn snooze_update(state: State<'_, AppState>, days: i64) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let mut prefs = db.get_update_prefs_state().map_err(map_err)?;
        let until = (Utc::now() + Duration::days(days.clamp(1, 30))).to_rfc3339();
        prefs.snooze_until = Some(until.clone());
        db.save_update_prefs_state(&prefs).map_err(map_err)?;
        Ok(until)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn skip_update_version(
    state: State<'_, AppState>,
    version: String,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let mut prefs = db.get_update_prefs_state().map_err(map_err)?;
        prefs.skipped_version = Some(version.trim().trim_start_matches(['v', 'V']).to_string());
        db.save_update_prefs_state(&prefs).map_err(map_err)?;
        Ok(true)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn apply_update(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    new_version: String,
    appimage_name: String,
    appimage_url: String,
    checksum_url: String,
    restart_now: bool,
) -> Result<ApplyUpdateResult, String> {
    let db = Arc::clone(&state.db);
    let inhibit = Arc::clone(&state.inhibit);
    let lan_drop = Arc::clone(&state.lan_drop);

    let result = tauri::async_runtime::spawn_blocking(move || {
        let settings = db.get_settings().map_err(map_err)?;
        let cache = db.get_kv::<UpdateProbeCache>(UpdateProbeCache::KEY).unwrap_or_default();
        let res = download_and_apply_update(
            &source,
            &new_version,
            &appimage_name,
            &appimage_url,
            &checksum_url,
            &settings.gitcode_token,
            cache.github_release(),
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "update",
                    if done.replaced_in_place {
                        "self_update_replace"
                    } else {
                        "self_update_download"
                    },
                    &format!("v{} ({})", done.new_version, done.source_used),
                    &format!("sha256={} path={}", done.sha256_hex, done.target_path),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "update",
                    "self_update_failed",
                    &format!("v{} ({})", new_version, source),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    if result.replaced_in_place && restart_now {
        let target_path = result.target_path.clone();
        let old_pid = std::process::id();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            inhibit.release();
            let _ = lan_drop.stop();
            let _ = spawn_detached_relaunch_waiter(&target_path, old_pid);
            app.exit(0);
        });
    }

    Ok(result)
}

// ==================== Game Mode, Steam Login Rescue & Decky Plugin Center ====================

#[tauri::command]
pub async fn diagnose_steam_login() -> Result<SteamLoginDiagnostics, String> {
    tauri::async_runtime::spawn_blocking(core_diagnose_steam_login)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn repair_steam_login_cache(
    state: State<'_, AppState>,
) -> Result<SteamCacheRepairResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_repair_steam_login_cache();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "repair_steam_login_cache",
                    "Steam 登录与更新缓存",
                    &format!(
                        "steam_stopped={} paths={} ({})",
                        done.steam_stopped,
                        done.cleared_paths.len(),
                        done.message
                    ),
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "repair_steam_login_cache",
                    "Steam 登录与更新缓存",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn optimize_wifi_for_steam(
    state: State<'_, AppState>,
    connection_name: String,
    mode: String,
) -> Result<WifiOptimizeResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_optimize_wifi_for_steam(&connection_name, &mode);
        let action = if mode == "restore_auto" {
            "wifi_restore_auto"
        } else {
            "wifi_optimize_cn_ipv4"
        };
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    &done.connection_name,
                    &format!(
                        "ipv6={} dns={} ({})",
                        done.applied_ipv6_method, done.applied_dns, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    &connection_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_decky_environment() -> Result<DeckyEnvironmentStatus, String> {
    tauri::async_runtime::spawn_blocking(core_inspect_decky_environment)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn set_decky_service_state(
    state: State<'_, AppState>,
    action: String,
) -> Result<DeckyServiceResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_decky_service_state(&action);
        let audit_action = format!("decky_service_{}", action.trim());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    &audit_action,
                    "plugin_loader.service",
                    &format!(
                        "active={} enabled={} ({})",
                        done.service_active, done.service_enabled, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    &audit_action,
                    "plugin_loader.service",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn toggle_cef_debugging(
    state: State<'_, AppState>,
    enable: bool,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_toggle_cef_debugging(enable);
        let action = if enable { "cef_enable" } else { "cef_disable" };
        match &res {
            Ok(enabled) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    ".cef-enable-remote-debugging",
                    if *enabled {
                        "Enabled Steam CEF remote debugging marker"
                    } else {
                        "Removed Steam CEF remote debugging marker"
                    },
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    ".cef-enable-remote-debugging",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn fetch_plugin_catalog(
    state: State<'_, AppState>,
) -> Result<PluginCatalogReport, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let settings = db.get_settings().map_err(map_err)?;
        Ok(core_fetch_plugin_catalog(
            &settings.gitcode_repo,
            &settings.gitcode_token,
        ))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn install_catalog_plugin(
    state: State<'_, AppState>,
    plugin_id: String,
    source: String,
    download_url: String,
    expected_sha256: String,
    auto_localize: Option<bool>,
) -> Result<PluginInstallResult, String> {
    let db = Arc::clone(&state.db);
    let do_localize = auto_localize.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let settings = db.get_settings().map_err(map_err)?;
        let res = core_install_catalog_plugin(
            &plugin_id,
            &source,
            &download_url,
            &expected_sha256,
            &settings.gitcode_token,
            do_localize,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_install_catalog",
                    &done.plugin_name,
                    &format!(
                        "dir={} ver={} source={} sha256={} root={} restarted={} localized={} i18n_entries={}",
                        done.plugin_dir,
                        done.version,
                        done.source_used,
                        done.sha256_hex.as_deref().unwrap_or(""),
                        done.requires_root,
                        done.restarted_decky,
                        done.localized,
                        done.i18n_entries
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_install_catalog",
                    &plugin_id,
                    &format!("source={} err={}", source, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn install_local_plugin_zip(
    state: State<'_, AppState>,
    zip_path: String,
    auto_localize: Option<bool>,
) -> Result<PluginInstallResult, String> {
    let db = Arc::clone(&state.db);
    let do_localize = auto_localize.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_install_local_plugin_zip(&zip_path, do_localize);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_install_local_zip",
                    &done.plugin_name,
                    &format!(
                        "dir={} ver={} sha256={} root={} restarted={} localized={} i18n_entries={} zip={}",
                        done.plugin_dir,
                        done.version,
                        done.sha256_hex.as_deref().unwrap_or(""),
                        done.requires_root,
                        done.restarted_decky,
                        done.localized,
                        done.i18n_entries,
                        zip_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_install_local_zip",
                    &zip_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn toggle_decky_plugin(
    state: State<'_, AppState>,
    dir_name: String,
    enable: bool,
) -> Result<InstalledDeckyPlugin, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_toggle_decky_plugin(&dir_name, enable);
        let action = if enable {
            "plugin_enable"
        } else {
            "plugin_disable"
        };
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    &done.dir_name,
                    &format!("name={} enabled={} path={}", done.name, done.enabled, done.path),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    &dir_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn uninstall_decky_plugin(
    state: State<'_, AppState>,
    dir_name: String,
    remove_settings: bool,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_uninstall_decky_plugin(&dir_name, remove_settings);
        match &res {
            Ok(_) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_uninstall",
                    &dir_name,
                    &format!("Uninstalled Decky plugin (remove_settings={})", remove_settings),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_uninstall",
                    &dir_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn backup_decky_settings(
    state: State<'_, AppState>,
) -> Result<DeckyBackupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_backup_decky_settings();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "decky_backup_settings",
                    &done.filename,
                    &format!(
                        "plugins={} size={} path={}",
                        done.plugin_count, done.size_bytes, done.output_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "decky_backup_settings",
                    "~/homebrew/settings",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Desktop Shortcuts & LSFG-VK v2.0 Deployment ====================

#[tauri::command]
pub async fn get_desktop_shortcut_status() -> Result<DesktopShortcutStatus, String> {
    tauri::async_runtime::spawn_blocking(core_get_lindeck_desktop_shortcut_status)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn create_lindeck_desktop_shortcut(
    state: State<'_, AppState>,
) -> Result<DesktopShortcutResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_create_lindeck_desktop_shortcut();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "system",
                    "create_desktop_shortcut",
                    &done.desktop_path,
                    &format!(
                        "exec={} menu={} icon={} trusted={}",
                        done.exec_target,
                        done.menu_path.as_deref().unwrap_or(""),
                        done.icon_path.as_deref().unwrap_or(""),
                        done.trusted_applied
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "system",
                    "create_desktop_shortcut",
                    "LinDeck.desktop",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_lindeck_desktop_shortcut(
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_remove_lindeck_desktop_shortcut();
        match &res {
            Ok(removed) => {
                let _ = db.record_audit(
                    "system",
                    "remove_desktop_shortcut",
                    "LinDeck.desktop",
                    if *removed {
                        "Removed LinDeck desktop and application menu shortcuts"
                    } else {
                        "No LinDeck desktop or menu shortcuts found"
                    },
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "system",
                    "remove_desktop_shortcut",
                    "LinDeck.desktop",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn create_app_desktop_shortcut(
    state: State<'_, AppState>,
    target_path: String,
    display_name: Option<String>,
) -> Result<DesktopShortcutResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_create_app_desktop_shortcut(&target_path, display_name.as_deref());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "files",
                    "send_to_desktop_shortcut",
                    &done.desktop_path,
                    &format!(
                        "exec={} trusted={} ({})",
                        done.exec_target, done.trusted_applied, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "files",
                    "send_to_desktop_shortcut",
                    &target_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn manage_mako(
    state: State<'_, AppState>,
    request: crate::core::gamemode::mako::Request,
) -> Result<crate::core::gamemode::mako::Status, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || crate::core::gamemode::mako::run(&db, request))
        .await
        .map_err(map_err)?
        .map_err(map_err)
}

#[tauri::command]
pub async fn open_remote_play_page(page: crate::core::streaming::SteamPage) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || page.open())
        .await
        .map_err(map_err)?
        .map_err(map_err)
}

#[tauri::command]
pub async fn manage_pc_streaming(
    state: State<'_, AppState>,
    request: crate::core::streaming::Request,
) -> Result<crate::core::streaming::Status, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || crate::core::streaming::run(&db, request))
        .await
        .map_err(map_err)?
        .map_err(map_err)
}

#[tauri::command]
pub async fn deploy_lsfg_vk_v2(
    state: State<'_, AppState>,
) -> Result<LsfgDeployResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_deploy_lsfg_vk_v2();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "deploy_lsfg_vk_v2",
                    "lsfg-vk v2.0",
                    &format!(
                        "from={} cleaned={} conf={} dll={}",
                        done.extracted_from,
                        done.cleaned_legacy_items.len(),
                        done.config_path,
                        done.dll_configured.as_deref().unwrap_or("none")
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "deploy_lsfg_vk_v2",
                    "lsfg-vk v2.0",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn set_decky_passwordless_mode(
    state: State<'_, AppState>,
    enable: bool,
) -> Result<DeckyPasswordlessResult, String> {
    let db = Arc::clone(&state.db);
    let action = if enable {
        "decky_passwordless_enable"
    } else {
        "decky_passwordless_disable"
    };
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_decky_passwordless_mode(enable);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    "/etc/polkit-1/rules.d/49-lindeck-decky.rules",
                    &format!(
                        "enabled={} steamos_persist={} helper={} msg={}",
                        done.enabled,
                        done.steamos_persist,
                        done.status.helper_path,
                        done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    "/etc/polkit-1/rules.d/49-lindeck-decky.rules",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Decky Plugin Localization & Post-Update Recovery (v0.8.0) ====================

#[tauri::command]
pub async fn localize_installed_plugins(
    state: State<'_, AppState>,
    dir_names: Vec<String>,
) -> Result<BatchI18nResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let target_label = if dir_names.is_empty() {
            "全部可汉化插件".to_string()
        } else if dir_names.len() == 1 {
            dir_names[0].clone()
        } else {
            format!("{} 款插件", dir_names.len())
        };
        let res = core_localize_installed_plugins(dir_names);
        match &res {
            Ok(done) => {
                let status = if done.failed_count == 0 { "ok" } else { "error" };
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_i18n_apply",
                    &target_label,
                    &format!(
                        "patched={} skipped={} failed={} restarted={} ({})",
                        done.patched_count,
                        done.skipped_count,
                        done.failed_count,
                        done.restarted_decky,
                        done.message
                    ),
                    0,
                    status,
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_i18n_apply",
                    &target_label,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn restore_installed_plugin_i18n(
    state: State<'_, AppState>,
    dir_name: String,
) -> Result<DeckyActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_restore_installed_plugin_i18n(&dir_name);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_i18n_restore",
                    &done.dir_name,
                    &format!("restarted={} ({})", done.restarted_decky, done.message),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_i18n_restore",
                    &dir_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_decky_diagnostics() -> Result<crate::core::decky_diagnostics::DeckyDiagnostics, String> {
    tauri::async_runtime::spawn_blocking(|| crate::core::decky_diagnostics::inspect().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn set_decky_isolated(
    state: State<'_, AppState>,
    isolate: bool,
    expected: Vec<String>,
) -> Result<crate::core::decky_diagnostics::DeckyDiagnostics, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let result = crate::core::gamemode::change_decky_isolation(isolate, &expected);
        let _ = db.record_audit(
            "gamemode",
            if isolate { "decky_isolate_errors" } else { "decky_restore_isolated" },
            "homebrew/settings/loader.json",
            &match &result {
                Ok(report) => format!("count={} {}", expected.len(), report.note),
                Err(e) => e.to_string(),
            },
            0,
            if result.is_ok() { "ok" } else { "error" },
        );
        result.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn diagnose_decky_recovery(
    state: State<'_, AppState>,
    local_only: Option<bool>,
) -> Result<DeckyRecoveryReport, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        if local_only.unwrap_or(false) {
            return Ok(core_diagnose_decky_recovery(None));
        }
        let settings = db.get_settings().map_err(map_err)?;
        Ok(core_diagnose_decky_recovery(Some((
            &settings.gitcode_repo,
            &settings.gitcode_token,
        ))))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn repair_decky_service_and_cef(
    state: State<'_, AppState>,
) -> Result<DeckyRecoveryActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_repair_decky_service_and_cef();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    "decky_repair_service_cef",
                    "plugin_loader.service",
                    &format!(
                        "active={} enabled={} cef={} keep={} ({})",
                        done.service_active,
                        done.service_enabled,
                        done.cef_enabled,
                        done.atomic_keep_written,
                        done.message
                    ),
                    0,
                    if done.ok { "ok" } else { "error" },
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "decky_repair_service_cef",
                    "plugin_loader.service",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn install_or_switch_decky_loader(
    state: State<'_, AppState>,
    channel: String,
    expected_version: Option<String>,
) -> Result<DeckyRecoveryActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let settings = db.get_settings().map_err(map_err)?;
        let action = format!("decky_loader_install_{}", channel.trim().to_ascii_lowercase());
        let res = core_install_or_switch_decky_loader(
            &channel,
            expected_version.as_deref(),
            &settings.gitcode_repo,
            &settings.gitcode_token,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    &action,
                    done.version.as_deref().unwrap_or("PluginLoader"),
                    &format!(
                        "channel={} source={} sha256={} active={} keep={} ({})",
                        done.channel.as_deref().unwrap_or(&channel),
                        done.source_used.as_deref().unwrap_or(""),
                        done.sha256_hex.as_deref().unwrap_or(""),
                        done.service_active,
                        done.atomic_keep_written,
                        done.message
                    ),
                    0,
                    if done.ok { "ok" } else { "error" },
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    &action,
                    "PluginLoader",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn batch_update_installed_plugins(
    state: State<'_, AppState>,
    plugin_ids: Vec<String>,
    auto_localize: Option<bool>,
) -> Result<BatchPluginUpdateResult, String> {
    let db = Arc::clone(&state.db);
    let do_localize = auto_localize.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let settings = db.get_settings().map_err(map_err)?;
        let target_label = if plugin_ids.is_empty() {
            "全部可更新插件".to_string()
        } else {
            format!("{} 款指定插件", plugin_ids.len())
        };
        let res = core_batch_update_installed_plugins(
            plugin_ids,
            do_localize,
            &settings.gitcode_repo,
            &settings.gitcode_token,
        );
        match &res {
            Ok(done) => {
                let status = if done.failed_count == 0 { "ok" } else { "error" };
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_batch_update",
                    &target_label,
                    &format!(
                        "updated={} failed={} localized={} restarted={} ({})",
                        done.updated_count,
                        done.failed_count,
                        done.localized_count,
                        done.restarted_decky,
                        done.message
                    ),
                    0,
                    status,
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    "plugin_batch_update",
                    &target_label,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn set_decky_safe_mode(
    state: State<'_, AppState>,
    enable: bool,
    target_dirs: Option<Vec<String>>,
) -> Result<DeckySafeModeResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let action = if enable {
            "decky_safe_mode_enable"
        } else {
            "decky_safe_mode_restore"
        };
        let target_label = match &target_dirs {
            Some(dirs) if !dirs.is_empty() => dirs.join(", "),
            _ => "Decky 安全模式快照".to_string(),
        };
        let res = core_set_decky_safe_mode(enable, target_dirs);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    &target_label,
                    &format!(
                        "safe_mode_active={} affected={} restarted={} ({})",
                        done.safe_mode_active,
                        done.affected_dirs.len(),
                        done.restarted_decky,
                        done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "gamemode",
                    action,
                    &target_label,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Game Hub (游戏专区 · 原神与非 Steam 游戏) ====================

#[tauri::command]
pub async fn inspect_game_hub(account_id: Option<String>) -> Result<GameHubOverview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_game_hub_for_account(account_id.as_deref())
    })
    .await
    .map_err(map_err)
}

#[tauri::command]
pub async fn open_game_official_url(
    state: State<'_, AppState>,
    recipe_id: String,
    edition_id: String,
) -> Result<OpenOfficialUrlResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_open_game_official_url(&recipe_id, &edition_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "open_official_url",
                    &format!("{}:{}", done.recipe_id, done.edition_id),
                    &done.url,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "open_official_url",
                    &format!("{}:{}", recipe_id, edition_id),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn download_game_official_installer(
    state: State<'_, AppState>,
    recipe_id: String,
    edition_id: String,
) -> Result<DownloadOfficialInstallerResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_download_game_official_installer(&recipe_id, &edition_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "download_official_installer",
                    &done.file_name,
                    &format!(
                        "recipe={} edition={} size={} reused={} path={}",
                        done.recipe_id,
                        done.edition_id,
                        done.size_bytes,
                        done.reused_existing,
                        done.file_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "download_official_installer",
                    &format!("{}:{}", recipe_id, edition_id),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub fn get_game_installer_download_progress() -> GameInstallerDownloadProgress {
    core_get_game_installer_download_progress()
}

#[tauri::command]
pub async fn pick_game_exe_path(start_in_downloads: Option<bool>) -> Result<Option<String>, String> {
    let in_dl = start_in_downloads.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || core_pick_game_exe_path(in_dl).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn register_non_steam_game(
    state: State<'_, AppState>,
    req: RegisterNonSteamGameRequest,
) -> Result<RegisterNonSteamGameResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let target_name = req.app_name.clone();
        let res = core_register_non_steam_game(req);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "register_non_steam_game",
                    &done.app_name,
                    &format!(
                        "appid={} proton={} exe={} restarted={}",
                        done.appid_u32, done.proton_tool, done.exe_path, done.steam_restarted
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "register_non_steam_game",
                    &target_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn retarget_non_steam_shortcut(
    state: State<'_, AppState>,
    appid_u32: u32,
    new_exe_path: String,
    new_name: Option<String>,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<RegisterNonSteamGameResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_retarget_non_steam_shortcut(
            appid_u32,
            &new_exe_path,
            new_name.as_deref(),
            account_id.as_deref(),
            restart_steam,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "retarget_non_steam_shortcut",
                    &done.app_name,
                    &format!(
                        "appid={} exe={} restarted={}",
                        done.appid_u32, done.exe_path, done.steam_restarted
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "retarget_non_steam_shortcut",
                    &format!("appid:{}", appid_u32),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn update_game_proton_tool(
    state: State<'_, AppState>,
    appid_u32: u32,
    proton_tool_name: String,
    restart_steam: bool,
) -> Result<UpdateProtonToolResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_update_game_proton_tool(appid_u32, &proton_tool_name, restart_steam);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "update_game_proton_tool",
                    &format!("appid:{}", done.appid_u32),
                    &format!(
                        "proton={} restarted={} ({})",
                        done.proton_tool, done.steam_restarted, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "update_game_proton_tool",
                    &format!("appid:{}", appid_u32),
                    &format!("proton={} err={}", proton_tool_name, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_managed_game(
    state: State<'_, AppState>,
    appid_u32: u32,
) -> Result<LaunchGameResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_managed_game(appid_u32);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "launch_managed_game",
                    &format!("appid:{}", done.appid_u32),
                    &done.steam_uri,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "launch_managed_game",
                    &format!("appid:{}", appid_u32),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn register_cloud_web_shortcut(
    state: State<'_, AppState>,
    recipe_id: String,
    display_name: String,
    account_id: Option<String>,
    restart_steam: bool,
    create_desktop_shortcut: bool,
) -> Result<CloudShortcutResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_register_cloud_web_shortcut(
            &recipe_id,
            &display_name,
            account_id.as_deref(),
            restart_steam,
            create_desktop_shortcut,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "register_cloud_web_shortcut",
                    &display_name,
                    &format!(
                        "mode={} browser={} url={} restarted={}",
                        done.mode,
                        done.browser_app_id.as_deref().unwrap_or("default"),
                        done.url,
                        done.steam_restarted
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "register_cloud_web_shortcut",
                    &display_name,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn create_game_desktop_shortcut(
    state: State<'_, AppState>,
    appid_u32: u32,
    display_name: String,
) -> Result<DesktopShortcutResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_create_game_desktop_shortcut(appid_u32, &display_name);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "create_game_desktop_shortcut",
                    &display_name,
                    &format!(
                        "appid={} desktop={} exec={} trusted={}",
                        appid_u32, done.desktop_path, done.exec_target, done.trusted_applied
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "create_game_desktop_shortcut",
                    &display_name,
                    &format!("appid={} err={}", appid_u32, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn repair_managed_game_shortcut(
    state: State<'_, AppState>,
    appid_u32: u32,
    preferred_proton: Option<String>,
    reset_prefix: bool,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<RepairGameShortcutResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_repair_managed_game_shortcut(
            appid_u32,
            preferred_proton.as_deref(),
            reset_prefix,
            account_id.as_deref(),
            restart_steam,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "repair_managed_game_shortcut",
                    &done.app_name,
                    &format!(
                        "appid={} proton={} prefix_reset={} fixed={}",
                        done.appid_u32,
                        done.proton_tool,
                        done.prefix_reset,
                        done.fixed_items.join(" | ")
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "repair_managed_game_shortcut",
                    &appid_u32.to_string(),
                    &format!("reset_prefix={} err={}", reset_prefix, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_game_smart_proton(
    state: State<'_, AppState>,
    appid_u32: u32,
    preferred_proton: Option<String>,
    account_id: Option<String>,
    auto_fallback: bool,
) -> Result<SmartProtonLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_game_smart_proton(
            appid_u32,
            preferred_proton.as_deref(),
            account_id.as_deref(),
            auto_fallback,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "launch_game_smart_proton",
                    &done.app_name,
                    &format!(
                        "appid={} launched={} tool={} sniper={} attempts={}",
                        done.appid_u32,
                        done.launched,
                        done.selected_proton_tool.as_deref().unwrap_or("none"),
                        done.used_sniper_runtime,
                        done.tried_tools.len()
                    ),
                    0,
                    if done.launched { "ok" } else { "warn" },
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "launch_game_smart_proton",
                    &appid_u32.to_string(),
                    &format!("err={}", e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_game_updater_in_prefix(
    state: State<'_, AppState>,
    appid_u32: u32,
    updater_exe_path: String,
    preferred_proton: Option<String>,
    account_id: Option<String>,
    ensure_borderless: bool,
) -> Result<SmartProtonLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_game_updater_in_prefix(
            appid_u32,
            &updater_exe_path,
            preferred_proton.as_deref(),
            account_id.as_deref(),
            ensure_borderless,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "launch_game_updater_in_prefix",
                    &done.app_name,
                    &format!(
                        "appid={} exe={} launched={} tool={} borderless={}",
                        done.appid_u32,
                        done.exe_path,
                        done.launched,
                        done.selected_proton_tool.as_deref().unwrap_or("none"),
                        ensure_borderless
                    ),
                    0,
                    if done.launched { "ok" } else { "warn" },
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "launch_game_updater_in_prefix",
                    &appid_u32.to_string(),
                    &format!("exe={} err={}", updater_exe_path, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn install_steam_runtime_tool(
    state: State<'_, AppState>,
    appid: u64,
) -> Result<InstallSteamRuntimeResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_install_steam_runtime_tool(appid);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "install_steam_runtime_tool",
                    &done.steam_uri,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "install_steam_runtime_tool",
                    &appid.to_string(),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub fn get_community_proton_install_progress() -> CommunityProtonInstallProgress {
    core_get_community_proton_install_progress()
}

#[tauri::command]
pub async fn install_community_proton_runtime(
    state: State<'_, AppState>,
    runtime_id: String,
    bind_appid_u32: Option<u32>,
    restart_steam: bool,
) -> Result<InstallCommunityProtonResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_install_community_proton_runtime(&runtime_id, bind_appid_u32, restart_steam);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "install_community_proton_runtime",
                    &done.tool_id,
                    &format!(
                        "ver={} src={} bound={:?} restarted={} dir={}",
                        done.version,
                        done.source_used,
                        done.bound_appid_u32,
                        done.steam_restarted,
                        done.install_dir
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "install_community_proton_runtime",
                    &runtime_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn diagnose_genshin_crash_logs(appid_u32: u32) -> Result<GameCrashDiagnosis, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_diagnose_genshin_crash_logs(appid_u32).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[derive(Clone, Copy)]
struct GenshinPlugin {
    dir: &'static str,
    label: &'static str,
    audit: &'static str,
    zip: &'static [u8],
}

const GENSHIN_ROUTES: GenshinPlugin = GenshinPlugin {
    dir: "LinDeckGenshinRoutes",
    label: "原神跑图助手",
    audit: "install_genshin_routes",
    zip: include_bytes!(concat!(env!("OUT_DIR"), "/lindeck-genshin.zip")),
};
const GENSHIN_VIDEO: GenshinPlugin = GenshinPlugin {
    dir: "LinDeckGenshinVideo",
    label: "原神视频跟跑助手",
    audit: "install_genshin_video",
    zip: include_bytes!(concat!(env!("OUT_DIR"), "/lindeck-genshin-video.zip")),
};

#[derive(Debug, Serialize)]
pub struct GenshinPluginStatus {
    bundled: bool,
    decky_ready: bool,
    restart_blocker: Option<String>,
    installed_version: Option<String>,
    enabled: bool,
    safe_mode: bool,
}

fn genshin_plugin_status(plugin: GenshinPlugin) -> GenshinPluginStatus {
    genshin_plugin_status_in(
        plugin,
        &crate::core::env::resolve_home_dir().join("homebrew"),
        std::path::Path::new(crate::core::gamemode::DECKY_SYSTEMD_UNIT_PATH),
    )
}

// Opening the game detail must not scan every plugin or launch system utilities.
fn genshin_plugin_status_in(
    plugin: GenshinPlugin,
    homebrew: &std::path::Path,
    unit: &std::path::Path,
) -> GenshinPluginStatus {
    use crate::core::gamemode::{parse_plugin_manifest, DECKY_SAFEMODE_MANIFEST_FILE};
    let mut installed_version = None;
    let mut enabled = false;
    for slot in ["plugins", "plugins_disabled"] {
        let dir = homebrew.join(slot).join(plugin.dir);
        let path = dir.join("plugin.json");
        if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir())
            && std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 65536)
        {
            installed_version = std::fs::read_to_string(path)
                .ok()
                .and_then(|raw| parse_plugin_manifest(plugin.dir, &raw, None).ok())
                .map(|manifest| manifest.version);
            if installed_version.is_some() {
                enabled = slot == "plugins";
                break;
            }
        }
    }
    let restart_blocker = homebrew.parent()
        .and_then(|home| crate::core::gamemode::decky_restart_blocker(home, unit));
    GenshinPluginStatus {
        bundled: plugin.zip.starts_with(b"PK\x03\x04"),
        decky_ready: restart_blocker.is_none()
            && std::fs::symlink_metadata(homebrew.join("services/PluginLoader"))
                .is_ok_and(|m| m.is_file())
            && unit.is_file(),
        restart_blocker,
        installed_version,
        enabled,
        safe_mode: homebrew
            .join("plugins_disabled")
            .join(DECKY_SAFEMODE_MANIFEST_FILE)
            .exists(),
    }
}

#[tauri::command]
pub async fn inspect_genshin_routes_plugin() -> Result<GenshinPluginStatus, String> {
    tauri::async_runtime::spawn_blocking(|| genshin_plugin_status(GENSHIN_ROUTES))
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn inspect_genshin_video_plugin() -> Result<GenshinPluginStatus, String> {
    tauri::async_runtime::spawn_blocking(|| genshin_plugin_status(GENSHIN_VIDEO))
        .await
        .map_err(map_err)
}

/// Only stage the embedded payload. No caller-supplied archive path enters this command.
fn install_bundled_genshin_plugin(plugin: GenshinPlugin) -> Result<PluginInstallResult, String> {
    use crate::core::save_archive::{parse_zip_central_directory_with_limit, StagingDirGuard};
    use std::io::Write;

    static INSTALL: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _lock = INSTALL.try_lock().ok_or("正在安装原神插件，请稍候")?;
    let label = plugin.label;
    let status = genshin_plugin_status(plugin);
    if !status.bundled {
        return Err(format!(
            "当前版本未内置{label}，请在「游戏模式与插件」导入本地 {} 插件压缩包。",
            plugin.dir
        ));
    }
    if let Some(reason) = status.restart_blocker {
        return Err(format!("Decky 暂时无法安全重启，未更改{label}。{reason}"));
    }
    if !status.decky_ready {
        return Err("请先在「游戏模式与插件 → 找回小插头」安装或修复 Decky Loader。".into());
    }
    if status.safe_mode || (status.installed_version.is_some() && !status.enabled) {
        return Err(format!("请先在「游戏模式与插件」退出安全模式或重新启用{label}。"));
    }

    let path = std::env::temp_dir().join(format!("lindeck-genshin-{}", uuid::Uuid::new_v4()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(map_err)?;
    }
    #[cfg(not(unix))]
    std::fs::create_dir(&path).map_err(map_err)?;
    let staging = StagingDirGuard { path };
    let zip = staging.path.join(format!("{}.zip", plugin.dir));
    std::fs::File::create_new(&zip)
        .and_then(|mut f| f.write_all(plugin.zip))
        .map_err(map_err)?;
    let mut file = std::fs::File::open(&zip).map_err(map_err)?;
    let (_, entries) = parse_zip_central_directory_with_limit(&mut file, 4096).map_err(map_err)?;
    let prefix = format!("{}/", plugin.dir);
    if entries.is_empty() || entries.iter().any(|e| !e.name.starts_with(&prefix)) {
        return Err(format!("内置{label}的插件目录不匹配，已取消安装。"));
    }
    drop(file);
    core_install_local_plugin_zip(zip.to_str().ok_or("临时目录路径无效")?, false).map_err(map_err)
}

#[tauri::command]
pub async fn install_genshin_routes_plugin(
    state: State<'_, AppState>,
    confirm_restart: bool,
) -> Result<PluginInstallResult, String> {
    install_genshin_plugin(state, confirm_restart, GENSHIN_ROUTES).await
}

#[tauri::command]
pub async fn install_genshin_video_plugin(
    state: State<'_, AppState>,
    confirm_restart: bool,
) -> Result<PluginInstallResult, String> {
    install_genshin_plugin(state, confirm_restart, GENSHIN_VIDEO).await
}

async fn install_genshin_plugin(
    state: State<'_, AppState>,
    confirm_restart: bool,
    plugin: GenshinPlugin,
) -> Result<PluginInstallResult, String> {
    if !confirm_restart {
        return Err("安装助手将重启 Decky，请先确认。".into());
    }
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let result = install_bundled_genshin_plugin(plugin);
        let (status, detail) = match &result {
            Ok(done) => ("ok", done.message.as_str()),
            Err(error) => ("error", error.as_str()),
        };
        let _ = db.record_audit("games", plugin.audit, plugin.dir, detail, 0, status);
        result
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn clean_proton_logs(
    state: State<'_, AppState>,
) -> Result<CleanProtonLogsResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_clean_proton_logs();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "clean_proton_logs",
                    "proton-logs",
                    &done.message,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "clean_proton_logs",
                    "proton-logs",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn apply_game_display_fix(
    state: State<'_, AppState>,
    appid_u32: u32,
    disable_wine_window_decorations: bool,
    enable_unity_borderless_1280x800: Option<bool>,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<ApplyGameDisplayFixResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_apply_game_display_fix(
            appid_u32,
            disable_wine_window_decorations,
            enable_unity_borderless_1280x800,
            account_id.as_deref(),
            restart_steam,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "apply_game_display_fix",
                    &format!("appid:{}", done.appid_u32),
                    &format!(
                        "wine_borderless={} opts={:?} restarted={}",
                        done.wine_borderless_written,
                        done.borderless_launch_options,
                        done.steam_restarted
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "apply_game_display_fix",
                    &format!("appid:{}", appid_u32),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Desktop Foolproof Mod Manager (模组管理) ====================

#[tauri::command]
pub async fn scan_moddable_games() -> Result<ModManagerOverview, String> {
    tauri::async_runtime::spawn_blocking(|| core_scan_moddable_games().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn scan_download_mod_candidates() -> Result<Vec<DownloadModCandidate>, String> {
    tauri::async_runtime::spawn_blocking(|| core_scan_download_mod_candidates().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_mod_source(source_path: String) -> Result<ModSourceInspection, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_mod_source(&source_path).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn install_mod_from_source(
    state: State<'_, AppState>,
    req: InstallModRequest,
) -> Result<ModInstallResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let target_label = if req.mod_name.trim().is_empty() {
            req.source_path.clone()
        } else {
            req.mod_name.clone()
        };
        let appid_log = req.appid.clone();
        let res = core_install_mod_from_source(req);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "mods",
                    "mod_install",
                    &done.mod_entry.name,
                    &format!(
                        "appid={} id={} deployed={} hardlink={} copy={} backup={} staged_only={}",
                        done.appid,
                        done.mod_entry.id,
                        done.deployed_count,
                        done.hardlink_count,
                        done.copy_count,
                        done.backup_count,
                        done.staged_only_game_running
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "mods",
                    "mod_install",
                    &target_label,
                    &format!("appid={} err={}", appid_log, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn set_mod_enabled(
    state: State<'_, AppState>,
    appid: String,
    mod_id: String,
    enabled: bool,
) -> Result<ModToggleResult, String> {
    let db = Arc::clone(&state.db);
    let action = if enabled { "mod_enable" } else { "mod_disable" };
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_mod_enabled(&appid, &mod_id, enabled);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "mods",
                    action,
                    &format!("{}:{}", done.appid, done.mod_id),
                    &format!(
                        "enabled={} deployed={} restored={} ({})",
                        done.enabled, done.deployed_count, done.restored_backup_count, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "mods",
                    action,
                    &format!("{}:{}", appid, mod_id),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn set_mod_priority(
    state: State<'_, AppState>,
    appid: String,
    mod_id: String,
    priority: i32,
) -> Result<ModToggleResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_mod_priority(&appid, &mod_id, priority);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "mods",
                    "mod_set_priority",
                    &format!("{}:{}", done.appid, done.mod_id),
                    &format!(
                        "priority={} deployed={} ({})",
                        done.priority, done.deployed_count, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "mods",
                    "mod_set_priority",
                    &format!("{}:{}", appid, mod_id),
                    &format!("priority={} err={}", priority, e),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn uninstall_mod(
    state: State<'_, AppState>,
    appid: String,
    mod_id: String,
) -> Result<ModUninstallResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_uninstall_mod(&appid, &mod_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "mods",
                    "mod_uninstall",
                    &done.mod_name,
                    &format!(
                        "appid={} id={} restored_backups={} ({})",
                        done.appid, done.mod_id, done.restored_backup_count, done.message
                    ),
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "mods",
                    "mod_uninstall",
                    &format!("{}:{}", appid, mod_id),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_recommended_launch_options(
    appid: String,
) -> Result<LaunchOptionRecommendation, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_get_recommended_launch_options(&appid).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_legitimate_mod_sources() -> Result<LegitimateModSourcesReport, String> {
    tauri::async_runtime::spawn_blocking(|| core_get_legitimate_mod_sources().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_mod_source_path(pick_folder: bool) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_pick_mod_source_path(pick_folder).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_mod_external_url(
    state: State<'_, AppState>,
    url: String,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_open_mod_external_url(&url);
        match &res {
            Ok(msg) => {
                let _ = db.record_audit("mods", "open_external_url", &url, msg, 0, "ok");
            }
            Err(e) => {
                let _ = db.record_audit(
                    "mods",
                    "open_external_url",
                    &url,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Classic Emulators Hub (PSP / PPSSPP) & Pure-LAN QR Drop ====================

#[tauri::command]
pub async fn inspect_psp_hub(
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<PspHubOverview, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_psp_hub(&db, account_id.as_deref()).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub fn get_emulator_install_progress() -> EmulatorInstallProgress {
    core_get_emulator_install_progress()
}

#[tauri::command]
pub async fn install_psp_runtime(
    state: State<'_, AppState>,
) -> Result<InstallEmulatorRuntimeResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_install_psp_runtime();
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_install_runtime",
                    "PPSSPP",
                    &format!(
                        "ver={} src={} sha256={} bytes={} path={}",
                        done.version, done.source, done.sha256, done.size_bytes, done.appimage_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_install_runtime",
                    "PPSSPP",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn apply_psp_golden_preset(
    state: State<'_, AppState>,
    req: ApplyPspPresetRequest,
) -> Result<ApplyPspPresetResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_apply_psp_golden_preset(req);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_apply_preset",
                    "ppsspp.ini",
                    &format!(
                        "res={}x backend={} config={} controls={}",
                        done.internal_resolution,
                        done.graphics_backend,
                        done.config_path,
                        done.controls_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_apply_preset",
                    "ppsspp.ini",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_psp_game_files() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| core_pick_psp_game_files().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn import_psp_game_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
    target_dir: Option<String>,
) -> Result<PspImportResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let input_count = paths.len();
        let res = core_import_psp_game_files(&db, paths, target_dir.as_deref());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_import_games",
                    &format!("{} 个 PSP 镜像", done.imported_games.len()),
                    &format!(
                        "imported={} skipped={} extracted={} ({})",
                        done.imported_games.len(),
                        done.skipped_files.len(),
                        done.extracted_archives,
                        done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_import_games",
                    &format!("{} 个候选文件", input_count),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_psp_folder(
    state: State<'_, AppState>,
    kind: String,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || core_open_psp_folder(&db, &kind).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_psp_desktop(
    state: State<'_, AppState>,
    game_path: Option<String>,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let target_label = game_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("PPSSPP 掌机界面")
            .to_string();
        let res = core_launch_psp_desktop(&db, game_path.as_deref());
        match &res {
            Ok(msg) => {
                let _ = db.record_audit("emulators", "psp_launch_desktop", &target_label, msg, 0, "ok");
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_launch_desktop",
                    &target_label,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_psp_steam_shortcut(
    state: State<'_, AppState>,
    req: SyncPspShortcutRequest,
) -> Result<SyncPspShortcutResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let fallback_target = req
            .custom_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                req.game_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("PPSSPP · PSP 掌机模式")
            .to_string();
        let res = core_sync_psp_steam_shortcut(&db, req);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_sync_steam_shortcut",
                    &done.app_name,
                    &format!(
                        "appid={} per_game={} restarted={} cleared_stale_proton={} ({})",
                        done.appid_u32,
                        done.is_per_game,
                        done.steam_restarted,
                        done.cleared_stale_proton,
                        done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_sync_steam_shortcut",
                    &fallback_target,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_psp_steam_shortcut(
    state: State<'_, AppState>,
    appid_u32: u32,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_remove_psp_steam_shortcut(appid_u32, account_id.as_deref(), restart_steam);
        match &res {
            Ok(removed) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_remove_steam_shortcut",
                    &format!("appid:{}", appid_u32),
                    &format!("removed={} restart_steam={}", removed, restart_steam),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_remove_steam_shortcut",
                    &format!("appid:{}", appid_u32),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn delete_psp_game_file(
    state: State<'_, AppState>,
    game_path: String,
    remove_shortcut: bool,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<DeletePspGameResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_delete_psp_game_file(
            &db,
            &game_path,
            remove_shortcut,
            account_id.as_deref(),
            restart_steam,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_trash_game_file",
                    &done.trashed_path,
                    &format!("shortcut_removed={} ({})", done.shortcut_removed, done.message),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_trash_game_file",
                    &game_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn start_psp_lan_drop(
    state: State<'_, AppState>,
    preferred_ip: Option<String>,
    target_dir: Option<String>,
) -> Result<LanDropStatus, String> {
    let db = Arc::clone(&state.db);
    let lan_drop = Arc::clone(&state.lan_drop);
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = core_psp_lan_drop_config(&db, preferred_ip, target_dir.as_deref()).map_err(map_err)?;
        let res = lan_drop.start(cfg);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_lan_drop_start",
                    done.selected_ip.as_deref().unwrap_or("lan"),
                    &format!("port={} target={}", done.port, done.target_dir),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_lan_drop_start",
                    "psp_lan_drop",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn set_psp_internal_resolution(
    state: State<'_, AppState>,
    resolution: u32,
) -> Result<ApplyPspPresetResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_psp_internal_resolution(resolution);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_set_resolution",
                    "ppsspp.ini",
                    &format!("res={}x config={}", done.internal_resolution, done.config_path),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_set_resolution",
                    "ppsspp.ini",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn repair_psp_runtime_permissions(
    state: State<'_, AppState>,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_repair_psp_runtime_permissions();
        match &res {
            Ok(msg) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_repair_runtime",
                    "PPSSPP",
                    msg,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_repair_runtime",
                    "PPSSPP",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_psp_saves() -> Result<PspSavesOverview, String> {
    tauri::async_runtime::spawn_blocking(|| core_inspect_psp_saves().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn backup_psp_saves(
    state: State<'_, AppState>,
    scope: String,
    target_dir: Option<String>,
) -> Result<PspSaveBackupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_backup_psp_saves(&scope, target_dir.as_deref());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_backup_saves",
                    &done.file_name,
                    &format!(
                        "scope={} entries={} bytes={} path={}",
                        done.scope, done.included_entries, done.size_bytes, done.backup_path
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_backup_saves",
                    &scope,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn restore_psp_saves_backup(
    state: State<'_, AppState>,
    backup_path: String,
    confirmed: bool,
) -> Result<PspSaveRestoreResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_restore_psp_saves_backup(&backup_path, confirmed);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_restore_saves",
                    &backup_path,
                    &format!(
                        "restored={} pre_snapshot={}",
                        done.restored_entries,
                        done.pre_restore_backup_path.as_deref().unwrap_or("none")
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_restore_saves",
                    &backup_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn delete_psp_savestate(
    state: State<'_, AppState>,
    state_path: String,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_delete_psp_savestate(&state_path);
        match &res {
            Ok(msg) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_trash_savestate",
                    &state_path,
                    msg,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_trash_savestate",
                    &state_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_psp_backup_zip() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| core_pick_psp_backup_zip().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn set_psp_active_rom_dir(
    state: State<'_, AppState>,
    path: String,
) -> Result<PspRomLibraryDir, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_psp_active_rom_dir(&db, &path);
        match &res {
            Ok(lib) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_set_active_rom_dir",
                    &lib.path,
                    &format!("label={} kind={}", lib.label, lib.kind),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_set_active_rom_dir",
                    &path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_psp_rom_dir() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| core_pick_psp_rom_dir().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn add_psp_custom_rom_dir(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<PspRomLibraryDir>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_add_psp_custom_rom_dir(&db, &path);
        match &res {
            Ok(libs) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_add_custom_rom_dir",
                    &path,
                    &format!("total_libraries={}", libs.len()),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_add_custom_rom_dir",
                    &path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_psp_custom_rom_dir(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<PspRomLibraryDir>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_remove_psp_custom_rom_dir(&db, &path);
        match &res {
            Ok(libs) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_remove_custom_rom_dir",
                    &path,
                    &format!("remaining_libraries={}", libs.len()),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_remove_custom_rom_dir",
                    &path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn migrate_psp_game_to_library(
    state: State<'_, AppState>,
    game_path: String,
    target_dir: String,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<PspMigrateGameResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_migrate_psp_game_to_library(
            &db,
            &game_path,
            &target_dir,
            account_id.as_deref(),
            restart_steam,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_migrate_game",
                    &done.new_path,
                    &format!(
                        "from={} shortcut_updated={} restarted={} ({})",
                        done.old_path, done.steam_shortcut_updated, done.steam_restarted, done.message
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_migrate_game",
                    &game_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_psp_lan_drop_status(state: State<'_, AppState>) -> Result<LanDropStatus, String> {
    let lan_drop = Arc::clone(&state.lan_drop);
    tauri::async_runtime::spawn_blocking(move || Ok(lan_drop.status()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn switch_psp_lan_drop_ip(
    state: State<'_, AppState>,
    ip: String,
) -> Result<LanDropStatus, String> {
    let db = Arc::clone(&state.db);
    let lan_drop = Arc::clone(&state.lan_drop);
    tauri::async_runtime::spawn_blocking(move || {
        let res = lan_drop.switch_ip(&ip);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_lan_drop_switch_ip",
                    done.selected_ip.as_deref().unwrap_or(&ip),
                    &format!("port={} target={}", done.port, done.target_dir),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "emulators",
                    "psp_lan_drop_switch_ip",
                    &ip,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn stop_psp_lan_drop(state: State<'_, AppState>) -> Result<LanDropStatus, String> {
    let db = Arc::clone(&state.db);
    let lan_drop = Arc::clone(&state.lan_drop);
    tauri::async_runtime::spawn_blocking(move || {
        let prev = lan_drop.status();
        let st = lan_drop.stop();
        let _ = db.record_audit(
            "emulators",
            "psp_lan_drop_stop",
            "psp_lan_drop",
            &format!("uploaded_count={} target={}", prev.uploaded_count, prev.target_dir),
            0,
            "ok",
        );
        Ok(st)
    })
    .await
    .map_err(map_err)?
}

// ==================== Software Hub (软件专区 · Bilibili Dual-Mode) ====================

#[tauri::command]
pub async fn inspect_software_hub(state: State<'_, AppState>) -> Result<SoftwareHubOverview, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || core_inspect_software_hub(&db).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn check_software_update(app_id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_check_software_update(&app_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_software_download_progress() -> Result<SoftwareDownloadProgress, String> {
    Ok(core_get_software_download_progress())
}

#[tauri::command]
pub async fn download_software_installer(
    state: State<'_, AppState>,
    app_id: String,
    force_redownload: bool,
    update_target: Option<String>,
) -> Result<SoftwareDownloadResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_download_software_installer(
            &db,
            &app_id,
            force_redownload,
            update_target.as_deref(),
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "download_installer",
                    &done.app_id,
                    &format!(
                        "version={} size={} reused={}",
                        done.version.as_deref().unwrap_or("unknown"),
                        done.size_bytes,
                        done.reused_cached
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "download_installer",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn update_software_profile(
    state: State<'_, AppState>,
    req: SoftwareProfileUpdateReq,
) -> Result<SoftwareProfile, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let app_id = req.app_id.clone();
        let res = core_update_software_profile(&db, req);
        match &res {
            Ok(prof) => {
                let _ = db.record_audit(
                    "software",
                    "update_profile",
                    &prof.app_id,
                    &format!(
                        "default_mode={} render={:?} proton={} browser={} verified={}",
                        prof.default_mode,
                        prof.render_mode,
                        prof.proton_tool_id.as_deref().unwrap_or("auto"),
                        prof.preferred_browser_id.as_deref().unwrap_or("auto"),
                        prof.playback_verified
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "update_profile",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn apply_software_cjk_fonts(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<SoftwareActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_apply_software_cjk_fonts(&db, &app_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "apply_cjk_fonts",
                    &done.app_id,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "apply_cjk_fonts",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_software_installer(
    state: State<'_, AppState>,
    app_id: String,
    update_target: Option<String>,
) -> Result<SoftwareLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_software_installer(&db, &app_id, update_target.as_deref());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "launch_installer",
                    &done.app_id,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "launch_installer",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn rescan_software_windows_exe(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<Vec<SoftwareWindowsCandidate>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_rescan_software_windows_exe(&db, &app_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_software_exe_path(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<Option<String>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_pick_software_exe_path(&db, &app_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_software_windows(
    state: State<'_, AppState>,
    app_id: String,
    diagnostic_no_sandbox: Option<bool>,
) -> Result<SoftwareLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res =
            core_launch_software_windows(&db, &app_id, diagnostic_no_sandbox.unwrap_or(false));
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "launch_windows",
                    &done.app_id,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "launch_windows",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_software_webapp(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<SoftwareLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_software_webapp(&db, &app_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "launch_webapp",
                    &done.app_id,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "launch_webapp",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_software_webapp_diagnostics(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<SoftwareLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_software_webapp_diagnostics(&db, &app_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "launch_webapp_diagnostics",
                    &done.app_id,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "launch_webapp_diagnostics",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_software_shortcut(
    state: State<'_, AppState>,
    app_id: String,
    mode: String,
    create_desktop: bool,
) -> Result<SoftwareShortcutInfo, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_sync_software_shortcut(&db, &app_id, &mode, create_desktop);
        match &res {
            Ok(info) => {
                let _ = db.record_audit(
                    "software",
                    "sync_shortcut",
                    &format!("{}:{}", app_id, mode),
                    &format!(
                        "desktop={} menu={} wm_class={}",
                        info.desktop_exists, info.menu_exists, info.wm_class
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "sync_shortcut",
                    &format!("{}:{}", app_id, mode),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_software_shortcut(
    state: State<'_, AppState>,
    app_id: String,
    mode: String,
) -> Result<SoftwareActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_remove_software_shortcut(&db, &app_id, &mode);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "remove_shortcut",
                    &format!("{}:{}", app_id, mode),
                    &done.message,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "remove_shortcut",
                    &format!("{}:{}", app_id, mode),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn clear_software_cache(
    state: State<'_, AppState>,
    app_id: String,
    target: String,
    expected_profile_dir: Option<String>,
) -> Result<SoftwareActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_clear_software_cache(&db, &app_id, &target, expected_profile_dir.as_deref());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "clear_cache",
                    &format!("{}:{}", app_id, target),
                    &done.message,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "clear_cache",
                    &format!("{}:{}", app_id, target),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn backup_software_prefix(
    state: State<'_, AppState>,
    app_id: String,
) -> Result<SoftwareActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_backup_software_prefix(&db, &app_id);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "backup_prefix",
                    &done.app_id,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "backup_prefix",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn reset_software_windows_prefix(
    state: State<'_, AppState>,
    app_id: String,
    confirmed: bool,
) -> Result<SoftwareActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_reset_software_windows_prefix(&db, &app_id, confirmed);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "reset_windows_prefix",
                    &done.app_id,
                    &done.message,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "reset_windows_prefix",
                    &app_id,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn uninstall_software_mode(
    state: State<'_, AppState>,
    app_id: String,
    mode: String,
    confirmed: bool,
    expected_profile_dir: Option<String>,
) -> Result<SoftwareActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_uninstall_software_mode(
            &db,
            &app_id,
            &mode,
            confirmed,
            expected_profile_dir.as_deref(),
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "software",
                    "uninstall_mode",
                    &format!("{}:{}", app_id, mode),
                    &done.message,
                    done.freed_bytes,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "software",
                    "uninstall_mode",
                    &format!("{}:{}", app_id, mode),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_software_folder(
    state: State<'_, AppState>,
    app_id: String,
    kind: String,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_open_software_folder(&db, &app_id, &kind).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Bloodborne (ayozetr/bloodborne_linux LinDeck No-DLSS Hub) ====================

#[tauri::command]
pub async fn inspect_bloodborne_hub(
    state: State<'_, AppState>,
    check_remote: Option<bool>,
) -> Result<BloodborneHubOverview, String> {
    let db = Arc::clone(&state.db);
    let do_remote = check_remote.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_bloodborne_hub(&db, do_remote).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_bloodborne_game_dir(
    game_dir: String,
    dlc_dir: Option<String>,
) -> Result<BloodborneGameDirCheck, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_bloodborne_game_dir(&game_dir, dlc_dir.as_deref()).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_bloodborne_folder(kind: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_pick_bloodborne_folder(&kind).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn set_bloodborne_game_paths(
    state: State<'_, AppState>,
    game_dir: String,
    dlc_dir: Option<String>,
) -> Result<BloodborneGamePathsResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_set_bloodborne_game_paths(&db, &game_dir, dlc_dir.as_deref());
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_set_game_paths",
                    &done.game_dir,
                    &format!(
                        "ready={} title_id={} ver={} dlc_set={}",
                        done.game_check.ready_to_play,
                        done.game_check.title_id.as_deref().unwrap_or("unknown"),
                        done.game_check.app_version.as_deref().unwrap_or("unknown"),
                        done.dlc_dir.is_some()
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_set_game_paths",
                    &game_dir,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn start_bloodborne_runtime_install(
    state: State<'_, AppState>,
) -> Result<BloodborneInstallProgress, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_start_bloodborne_runtime_install(Arc::clone(&db));
        match &res {
            Ok(prog) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_install_start",
                    "Bloodborne-bbport.AppImage",
                    &format!("stage={} active={}", prog.stage, prog.active),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_install_start",
                    "Bloodborne-bbport.AppImage",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub fn get_bloodborne_install_progress() -> BloodborneInstallProgress {
    core_get_bloodborne_install_progress()
}

#[tauri::command]
pub async fn cancel_bloodborne_runtime_install(
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let was_active = core_cancel_bloodborne_runtime_install();
        let _ = db.record_audit(
            "games",
            "bloodborne_install_cancel",
            "Bloodborne-bbport.AppImage",
            &format!("requested_cancel was_active={}", was_active),
            0,
            "ok",
        );
        Ok(was_active)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn rollback_bloodborne_runtime(
    state: State<'_, AppState>,
) -> Result<BloodborneRollbackResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_rollback_bloodborne_runtime(&db);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_rollback_runtime",
                    &done.active_version,
                    &format!(
                        "seq={} max_seen={} prev={}",
                        done.release_sequence,
                        done.max_seen_release_sequence,
                        done.previous_version.as_deref().unwrap_or("none")
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_rollback_runtime",
                    "Bloodborne-bbport.previous.AppImage",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn repair_bloodborne_runtime_permissions(
    state: State<'_, AppState>,
    use_extract_and_run: Option<bool>,
) -> Result<BloodborneRepairResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_repair_bloodborne_runtime_permissions(&db, use_extract_and_run);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_repair_permissions",
                    "Bloodborne-bbport.AppImage",
                    &format!(
                        "health={} extract_and_run={}",
                        done.runtime_health, done.use_extract_and_run
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_repair_permissions",
                    "Bloodborne-bbport.AppImage",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn skip_bloodborne_remote_version(
    state: State<'_, AppState>,
    version: Option<String>,
) -> Result<Option<String>, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_skip_bloodborne_remote_version(&db, version.clone());
        match &res {
            Ok(stored) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_skip_version",
                    stored.as_deref().unwrap_or("cleared"),
                    "Updated Bloodborne skipped remote build version",
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_skip_version",
                    version.as_deref().unwrap_or("cleared"),
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn preview_bloodborne_preset_diff(
    state: State<'_, AppState>,
) -> Result<BloodbornePresetDiff, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_preview_bloodborne_preset_diff(&db).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn apply_bloodborne_steamdeck_preset(
    state: State<'_, AppState>,
) -> Result<BloodbornePresetApplyResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_apply_bloodborne_steamdeck_preset(&db);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_apply_preset",
                    "Steam Deck OLED 40Hz 均衡预设",
                    &format!(
                        "changed={} snapshot_saved={} can_revert={}",
                        done.changed_count, done.snapshot_saved, done.can_revert
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_apply_preset",
                    "Steam Deck OLED 40Hz 均衡预设",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn revert_bloodborne_preset(
    state: State<'_, AppState>,
) -> Result<BloodbornePresetApplyResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_revert_bloodborne_preset(&db);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_revert_preset",
                    "bbport.ini + settings.json",
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_revert_preset",
                    "bbport.ini + settings.json",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_bloodborne(
    state: State<'_, AppState>,
    mode: String,
) -> Result<BloodborneLaunchResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_bloodborne(&db, &mode);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_launch",
                    &done.mode,
                    &done.message,
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_launch",
                    &mode,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_bloodborne_steam_shortcut(
    state: State<'_, AppState>,
    account_id: Option<String>,
    restart_steam: Option<bool>,
) -> Result<BloodborneShortcutSyncResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_sync_bloodborne_steam_shortcut(&db, account_id.as_deref(), restart_steam);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_sync_steam_shortcut",
                    &done.app_name,
                    &format!(
                        "appid={} acct={} restarted={} cleared_proton={}",
                        done.appid_u32,
                        done.account_id,
                        done.steam_restarted,
                        done.cleared_stale_proton
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_sync_steam_shortcut",
                    "血源诅咒 · LinDeck",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_bloodborne_steam_shortcut(
    state: State<'_, AppState>,
    account_id: Option<String>,
    restart_steam: Option<bool>,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_remove_bloodborne_steam_shortcut(&db, account_id.as_deref(), restart_steam);
        match &res {
            Ok(removed) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_remove_steam_shortcut",
                    "血源诅咒 · LinDeck",
                    &format!("removed={} restart_steam={}", removed, restart_steam.unwrap_or(true)),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_remove_steam_shortcut",
                    "血源诅咒 · LinDeck",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_bloodborne_saves(
    state: State<'_, AppState>,
) -> Result<BloodborneSavesOverview, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_bloodborne_saves(&db).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn backup_bloodborne_saves(
    state: State<'_, AppState>,
    format: String,
    include_bbport_ini: bool,
    export_dir: Option<String>,
) -> Result<BloodborneSaveBackupResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_backup_bloodborne_saves(
            &db,
            &format,
            include_bbport_ini,
            export_dir.as_deref(),
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_backup_saves",
                    &done.file_name,
                    &format!(
                        "format={} entries={} ini={} bytes={}",
                        done.format, done.included_entries, done.included_bbport_ini, done.size_bytes
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_backup_saves",
                    &format,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_bloodborne_backup_zip(
    state: State<'_, AppState>,
    zip_path: String,
) -> Result<BloodborneBackupInspectResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_bloodborne_backup_zip(&db, &zip_path).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn restore_bloodborne_saves_backup(
    state: State<'_, AppState>,
    zip_path: String,
    restore_bbport_ini: bool,
    source_save_id: Option<String>,
    target_save_id: Option<String>,
    confirm_cross_region: Option<bool>,
) -> Result<BloodborneSaveRestoreResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_restore_bloodborne_saves_backup(
            &db,
            &zip_path,
            restore_bbport_ini,
            source_save_id,
            target_save_id,
            confirm_cross_region,
        );
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_restore_saves",
                    &zip_path,
                    &format!(
                        "format={} entries={} ini={} pre_backup={} src={} tgt={} cross_region={}",
                        done.detected_format,
                        done.restored_entries,
                        done.restored_bbport_ini,
                        done.pre_restore_backup_path.is_some(),
                        done.source_save_id.as_deref().unwrap_or("-"),
                        done.target_save_id.as_deref().unwrap_or("-"),
                        done.cross_region_mapped
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_restore_saves",
                    &zip_path,
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn migrate_bloodborne_saves_to_ssd(
    state: State<'_, AppState>,
) -> Result<BloodborneMigrateSavesResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_migrate_bloodborne_saves_to_ssd(&db);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_migrate_saves_to_ssd",
                    &done.target_user_dir,
                    &format!("files={} bytes={}", done.migrated_files, done.migrated_bytes),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "games",
                    "bloodborne_migrate_saves_to_ssd",
                    "bbport/user",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn read_bloodborne_recent_log(
    state: State<'_, AppState>,
) -> Result<BloodborneRecentLog, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_read_bloodborne_recent_log(&db).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_bloodborne_folder(
    state: State<'_, AppState>,
    kind: String,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_open_bloodborne_folder(&db, &kind).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Epic Games Hub (Legendary) Commands ====================

#[tauri::command]
pub async fn inspect_epic_hub(
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<EpicHubOverview, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        Ok(core_inspect_epic_hub(&db, account_id.as_deref()))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn start_epic_runtime_install(
    state: State<'_, AppState>,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_start_epic_runtime_install();
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "install_runtime", "legendary", &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_epic_runtime_install_progress() -> Result<EpicRuntimeInstallProgress, String> {
    Ok(core_get_epic_runtime_install_progress())
}

#[tauri::command]
pub async fn cancel_epic_runtime_install() -> Result<EpicActionResult, String> {
    Ok(core_cancel_epic_runtime_install())
}

#[tauri::command]
pub async fn repair_epic_runtime(state: State<'_, AppState>) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_repair_epic_runtime();
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "repair_runtime", "legendary", &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_epic_login_in_browser() -> Result<EpicActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || core_open_epic_login_in_browser().map_err(map_err))
        .await
        .map_err(map_err)?
}

static EPIC_LOGIN_CODE_CAPTURED: std::sync::OnceLock<Arc<AtomicBool>> =
    std::sync::OnceLock::new();

fn epic_login_captured_flag() -> Arc<AtomicBool> {
    Arc::clone(EPIC_LOGIN_CODE_CAPTURED.get_or_init(|| Arc::new(AtomicBool::new(false))))
}

/// Minimal zero-IPC script evaluated ONLY after Epic finishes redirecting to `/id/api/redirect`.
/// Reads the `authorizationCode` JSON rendered on screen and triggers an intercepted
/// `https://localhost/lindeck-epic-callback?code=...` navigation so Steam Deck users NEVER need
/// to select, copy, or paste anything!
const EPIC_AUTO_CAPTURE_JS: &str = r#"(function(){
  if (window.__lindeckCaptured) return;
  var LOGIN_URL = "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode";
  var tries = 0;
  function showRetry(title, detail) {
    window.__lindeckCaptured = true;
    try {
      document.body.innerHTML = '<div style="font-family:sans-serif;padding:48px 24px;text-align:center;color:#0f172a;background:#f8fafc;min-height:100vh;box-sizing:border-box;"><h2 style="margin:0 0 12px;font-size:21px;color:#b45309;">' + title + '</h2><p style="margin:0 0 22px;font-size:15px;color:#334155;line-height:1.6;">' + detail + '</p><button id="ld-epic-retry" style="background:#0066dc;color:#fff;border:none;border-radius:10px;padding:11px 22px;font-size:15px;font-weight:600;cursor:pointer;">重新打开 Epic 登录页</button></div>';
      var btn = document.getElementById("ld-epic-retry");
      if (btn) btn.addEventListener("click", function(){ window.location.href = LOGIN_URL; });
    } catch (_) {}
  }
  function scan() {
    tries++;
    var raw = (document.body && (document.body.innerText || document.body.textContent)) || "";
    var code = "";
    var parsed = null;
    try {
      parsed = JSON.parse(raw.trim());
      if (parsed && typeof parsed.authorizationCode === "string" && parsed.authorizationCode.trim().length >= 16) {
        code = parsed.authorizationCode.trim();
      } else if (parsed && typeof parsed.redirectUrl === "string") {
        var m = parsed.redirectUrl.match(/[?&]code=([A-Za-z0-9_-]{16,128})/);
        if (m) code = m[1];
      }
    } catch (_) {
      var m2 = raw.match(/"authorizationCode"\s*:\s*"([A-Za-z0-9_-]{16,128})"/);
      if (m2) code = m2[1];
    }
    if (code) {
      window.__lindeckCaptured = true;
      try { sessionStorage.removeItem("__lindeckEpicNullRetry"); } catch (_) {}
      try {
        document.body.innerHTML = '<div style="font-family:sans-serif;padding:56px 24px;text-align:center;color:#0f172a;background:#f8fafc;min-height:100vh;box-sizing:border-box;"><h2 style="margin:0 0 12px;font-size:22px;color:#15803d;">Epic 登录成功！</h2><p style="margin:0;font-size:15px;color:#334155;">已自动捕获登录授权，正在关闭窗口并同步您的 Epic 游戏库（无需手动复制粘贴）…</p></div>';
      } catch (_) {}
      window.location.href = "https://localhost/lindeck-epic-callback?code=" + encodeURIComponent(code);
      return;
    }
    if (parsed && typeof parsed === "object") {
      if (parsed.errorCode || parsed.errorMessage) {
        showRetry("Epic 登录校验返回异常", "请点击下方按钮重新登录，或关闭窗口后使用备用手机扫码方式完成登录。");
        return;
      }
      if (parsed.authorizationCode === null) {
        var alreadyRetried = false;
        try { alreadyRetried = sessionStorage.getItem("__lindeckEpicNullRetry") === "1"; } catch (_) {}
        if (!alreadyRetried) {
          try { sessionStorage.setItem("__lindeckEpicNullRetry", "1"); } catch (_) {}
          window.location.href = LOGIN_URL;
          return;
        }
        showRetry("当前尚未检测到已登录的 Epic 会话", "Epic 重定向页返回了空授权码（可能是登录态尚未生效或 Cookie 已失效）。请点击下方按钮重新输入账号密码登录。");
        return;
      }
    }
    if (tries < 40) setTimeout(scan, 250);
  }
  scan();
})();"#;

#[tauri::command]
pub async fn get_epic_auto_login_status() -> Result<EpicAutoLoginStatus, String> {
    Ok(core_get_epic_auto_login_status())
}

#[tauri::command]
pub async fn open_epic_login_window(
    app: AppHandle,
    state: State<'_, AppState>,
    force_logout: Option<bool>,
) -> Result<EpicActionResult, String> {
    use tauri::webview::PageLoadEvent;
    use tauri::{Manager, Url, WebviewUrl, WebviewWindowBuilder};

    let target_url = if force_logout.unwrap_or(false) {
        EPIC_SWITCH_ACCOUNT_LOGIN_URL
    } else {
        EPIC_OFFICIAL_LOGIN_URL
    };
    let url = Url::parse(target_url).map_err(|e| format!("解析 Epic 登录链接失败：{}", e))?;

    let captured_flag = epic_login_captured_flag();
    captured_flag.store(false, Ordering::SeqCst);
    core_reset_epic_auto_login_waiting(
        "请在弹出的 Epic 官方登录窗口中完成登录；登录成功后系统将自动捕获并拉取游戏库，无需手动复制粘贴！",
    );

    if let Some(existing) = app.get_webview_window("epic-login") {
        let _ = existing.navigate(url);
        let _ = existing.show();
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(EpicActionResult {
            ok: true,
            message: "已唤起 Epic 自动登录窗口，完成登录后将自动同步游戏库（无需复制粘贴）".into(),
        });
    }

    let db_for_nav = Arc::clone(&state.db);
    let app_for_nav = app.clone();
    let flag_for_nav = Arc::clone(&captured_flag);

    let win = WebviewWindowBuilder::new(&app, "epic-login", WebviewUrl::External(url))
        .title("Epic Games 官方登录 — 登录成功后自动完成，无需复制粘贴")
        .inner_size(860.0, 660.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .on_page_load(|window, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                let loaded = payload.url();
                if matches!(
                    loaded.host_str(),
                    Some("www.epicgames.com") | Some("epicgames.com")
                ) && loaded.path().starts_with("/id/api/redirect")
                {
                    let _ = window.eval(EPIC_AUTO_CAPTURE_JS);
                }
            }
        })
        .on_navigation(move |nav_url| {
            if let Some(code) = core_extract_epic_callback_code_from_url(nav_url.as_str()) {
                if flag_for_nav
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
                {
                    core_set_epic_auto_login_logging_in();

                    // Defer closing the login WebView slightly so WebKitGTK's decide-policy handler exits cleanly
                    let app_close = app_for_nav.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(180));
                        if let Some(w) = app_close.get_webview_window("epic-login") {
                            let _ = w.close();
                        }
                        if let Some(main_w) = app_close.get_webview_window("main") {
                            let _ = main_w.show();
                            let _ = main_w.unminimize();
                            let _ = main_w.set_focus();
                        }
                    });

                    // Exchange the fresh code with Legendary immediately (within milliseconds, never expires!)
                    let db_worker = Arc::clone(&db_for_nav);
                    std::thread::spawn(move || match core_login_epic_with_code(&db_worker, &code) {
                        Ok(done) => {
                            let _ = db_worker.record_audit(
                                "epic",
                                "auto_login",
                                &done.display_name,
                                &format!(
                                    "games={} installed={}",
                                    done.library_count, done.installed_count
                                ),
                                0,
                                "ok",
                            );
                            core_set_epic_auto_login_success(&done);
                        }
                        Err(err) => {
                            let msg = err.to_string();
                            let _ = db_worker.record_audit(
                                "epic",
                                "auto_login",
                                "epic_account",
                                &msg,
                                0,
                                "error",
                            );
                            core_set_epic_auto_login_error(msg);
                        }
                    });
                }
                return false;
            }
            true
        })
        .build()
        .map_err(|e| format!("创建 Epic 自动登录窗口失败：{}", e))?;

    win.on_window_event(|event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            core_mark_epic_auto_login_closed_if_waiting();
        }
    });

    Ok(EpicActionResult {
        ok: true,
        message: "已打开 Epic 安全登录窗口，登录成功后系统将自动捕获并拉取游戏库（全程免复制粘贴）".into(),
    })
}

#[tauri::command]
pub async fn login_epic_with_code(
    state: State<'_, AppState>,
    raw_input: String,
) -> Result<EpicLoginResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        // NEVER record raw_input / authorizationCode in audit logs!
        let res = core_login_epic_with_code(&db, &raw_input);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "epic",
                    "login",
                    &done.display_name,
                    &format!("games={} installed={}", done.library_count, done.installed_count),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit("epic", "login", "epic_account", &e.to_string(), 0, "error");
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn import_existing_epic_session(
    state: State<'_, AppState>,
) -> Result<EpicLoginResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_import_existing_epic_session(&db);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "epic",
                    "import_session",
                    &done.display_name,
                    &format!("games={} installed={}", done.library_count, done.installed_count),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit(
                    "epic",
                    "import_session",
                    "heroic_or_legendary",
                    &e.to_string(),
                    0,
                    "error",
                );
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn logout_epic_account(state: State<'_, AppState>) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_logout_epic_account();
        let _ = db.record_audit("epic", "logout", "epic_account", "signed out", 0, "ok");
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn refresh_epic_library(
    state: State<'_, AppState>,
    account_id: Option<String>,
    force_refresh: Option<bool>,
) -> Result<EpicLibraryRefreshResult, String> {
    let db = Arc::clone(&state.db);
    let force = force_refresh.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        core_refresh_epic_library(&db, account_id.as_deref(), force).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// Track each IPC channel independently. Rapid page changes can schedule
// adjacent requests out of order, and an older one cannot cancel a newer page.
static EPIC_CARD_CHANNELS: parking_lot::Mutex<Vec<u32>> = parking_lot::Mutex::new(Vec::new());

#[tauri::command]
pub fn cancel_epic_cards(channel_id: u32) {
    EPIC_CARD_CHANNELS.lock().retain(|&id| id != channel_id);
}

#[tauri::command]
pub async fn stream_epic_cards(
    app_names: Vec<String>,
    cached_covers: Vec<String>,
    force: bool,
    on_event: tauri::ipc::Channel<EpicCardEvent>,
) -> Result<(), String> {
    let id = on_event.id();
    EPIC_CARD_CHANNELS.lock().push(id);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let failed = AtomicBool::new(false);
        core_stream_epic_cards(
            &app_names,
            &cached_covers,
            force,
            || !failed.load(Ordering::Relaxed) && EPIC_CARD_CHANNELS.lock().contains(&id),
            |event| {
                if on_event.send(event).is_err() {
                    failed.store(true, Ordering::Relaxed);
                }
            },
        );
        if failed.load(Ordering::Relaxed) {
            return Err("Epic 游戏资料传输失败".to_string());
        }
        Ok(())
    })
    .await;
    cancel_epic_cards(id);
    result.map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_epic_game_size(
    state: State<'_, AppState>,
    app_name: String,
    install_base_dir: Option<String>,
    with_dlcs: Option<bool>,
) -> Result<EpicGameSizeInfo, String> {
    let db = Arc::clone(&state.db);
    let include_dlcs = with_dlcs.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        core_inspect_epic_game_size(&db, &app_name, install_base_dir.as_deref(), include_dlcs)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn start_epic_game_install(
    state: State<'_, AppState>,
    req: EpicInstallGameReq,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    let app_name = req.app_name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_start_epic_game_install(Arc::clone(&db), req);
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "install_game", &app_name, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_epic_game_task_progress() -> Result<EpicGameTaskProgress, String> {
    Ok(core_get_epic_game_task_progress())
}

#[tauri::command]
pub async fn cancel_epic_game_task() -> Result<EpicActionResult, String> {
    Ok(core_cancel_epic_game_task())
}

#[tauri::command]
pub async fn start_epic_game_maintenance(
    state: State<'_, AppState>,
    app_name: String,
    mode: String,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_start_epic_game_maintenance(&app_name, &mode);
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", &format!("game_{}", mode), &app_name, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_epic_game_saves(
    state: State<'_, AppState>,
    app_name: String,
    account_id: Option<String>,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_sync_epic_game_saves(&db, &app_name, account_id.as_deref());
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "sync_saves", &app_name, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn uninstall_epic_game(
    state: State<'_, AppState>,
    app_name: String,
    remove_steam_shortcut: bool,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_uninstall_epic_game(
            &db,
            &app_name,
            remove_steam_shortcut,
            account_id.as_deref(),
            restart_steam,
        );
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "uninstall_game", &app_name, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_epic_game_to_steam(
    state: State<'_, AppState>,
    req: EpicSteamSyncRequest,
) -> Result<EpicSteamSyncResult, String> {
    let db = Arc::clone(&state.db);
    let app_name = req.app_name.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_sync_epic_game_to_steam(&db, &req);
        match &res {
            Ok(done) => {
                let _ = db.record_audit(
                    "epic",
                    "sync_to_steam",
                    &done.app_title,
                    &format!(
                        "appid={} proton={} art={}",
                        done.appid_u32, done.proton_tool, done.artwork_files_written
                    ),
                    0,
                    "ok",
                );
            }
            Err(e) => {
                let _ = db.record_audit("epic", "sync_to_steam", &app_name, &e.to_string(), 0, "error");
            }
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_all_installed_epic_to_steam(
    state: State<'_, AppState>,
    account_id: Option<String>,
    proton_tool: Option<String>,
    restart_steam: bool,
) -> Result<EpicBatchSteamSyncResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_sync_all_installed_epic_to_steam(
            &db,
            account_id.as_deref(),
            proton_tool.as_deref(),
            restart_steam,
        );
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "batch_sync_to_steam", "all_installed", &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_epic_game_from_steam(
    state: State<'_, AppState>,
    app_name: String,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_remove_epic_game_from_steam(&db, &app_name, account_id.as_deref(), restart_steam);
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "remove_from_steam", &app_name, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_epic_game_via_steam(
    state: State<'_, AppState>,
    app_name: String,
    account_id: Option<String>,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_launch_epic_game_via_steam(&db, &app_name, account_id.as_deref());
        let status = if res.is_ok() { "ok" } else { "error" };
        let detail = match &res {
            Ok(r) => r.message.clone(),
            Err(e) => e.to_string(),
        };
        let _ = db.record_audit("epic", "launch_via_steam", &app_name, &detail, 0, status);
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn update_epic_settings(
    state: State<'_, AppState>,
    req: EpicSettingsUpdateReq,
) -> Result<EpicPersistedConfig, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_update_epic_settings(&db, &req);
        if res.is_ok() {
            let _ = db.record_audit("epic", "update_settings", "epic_config", "updated", 0, "ok");
        }
        res.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_epic_install_dir(current_dir: Option<String>) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_pick_epic_install_dir(current_dir.as_deref()).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_epic_folder(
    state: State<'_, AppState>,
    target: String,
    app_name: Option<String>,
) -> Result<EpicActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_open_epic_folder(&target, app_name.as_deref(), &db).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

// ==================== Input Method & Remote Phone Keyboard Hub ====================

#[tauri::command]
pub async fn inspect_ime_hub(state: State<'_, AppState>) -> Result<ImeHubOverview, String> {
    let db = Arc::clone(&state.db);
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || Ok(core_inspect_ime_hub(&db, &remote)))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn touch_keyboard(
    action: crate::core::touch_keyboard::Action,
    authorize: bool,
) -> Result<crate::core::touch_keyboard::Status, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::core::touch_keyboard::control(action, authorize)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn inspect_steam_keyboard(
    state: State<'_, AppState>,
) -> Result<crate::core::steam_keyboard::SteamKeyboardReport, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        crate::core::steam_keyboard::inspect(&db).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn configure_steam_keyboard(
    state: State<'_, AppState>,
    action: String,
) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let result = crate::core::steam_keyboard::configure(&db, &action);
        let outcome = match &result {
            Ok(r) if r.ok => "ok",
            _ => "error",
        };
        let _ = db.record_audit("ime", "steam_keyboard", "desktop", &action, 0, outcome);
        result.map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn start_ime_setup(
    state: State<'_, AppState>,
    req: ImeSetupRequest,
) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || core_start_ime_setup(db, req).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub fn get_ime_task_progress() -> ImeTaskProgress {
    core_get_ime_task_progress()
}

#[tauri::command]
pub async fn apply_ime_config(
    state: State<'_, AppState>,
    config: ImeUserConfig,
) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || {
        core_apply_ime_config(&db, config, &remote).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn restart_ime_daemon(state: State<'_, AppState>) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || {
        core_restart_ime_daemon(&db, &remote).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn deploy_rime_schema(state: State<'_, AppState>) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || {
        core_deploy_rime_schema(&db, &remote).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn configure_chromium_wayland_ime(
    state: State<'_, AppState>,
    enable: bool,
) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_configure_chromium_wayland_ime(&db, enable).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_fcitx5_configtool(state: State<'_, AppState>) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || {
        core_open_fcitx5_configtool(&db, &remote).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn manage_corekeyboard(
    state: State<'_, AppState>,
    action: String,
) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_manage_corekeyboard(&db, &action).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn uninstall_or_restore_ime(
    state: State<'_, AppState>,
    remove_flatpak: bool,
    remove_rime_data: bool,
) -> Result<ImeActionResult, String> {
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        core_uninstall_or_restore_ime(&db, remove_flatpak, remove_rime_data).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_remote_input_status(
    state: State<'_, AppState>,
) -> Result<RemoteInputStatus, String> {
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || Ok(remote.status()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn start_remote_input_server(
    state: State<'_, AppState>,
    preferred_ip: Option<String>,
    terminal_mode_default: Option<bool>,
) -> Result<RemoteInputStatus, String> {
    let db = Arc::clone(&state.db);
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || {
        let term_default = terminal_mode_default
            .unwrap_or_else(|| crate::core::ime::load_ime_config(&db).auto_paste_terminal_mode);
        let status = remote.start(preferred_ip, term_default).map_err(map_err)?;
        let _ = db.record_audit(
            "ime",
            "remote_input_start",
            status.selected_ip.as_deref().unwrap_or("lan"),
            &format!("port={}", status.port),
            0,
            "ok",
        );
        Ok(status)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn stop_remote_input_server(
    state: State<'_, AppState>,
) -> Result<RemoteInputStatus, String> {
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || remote.stop().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn clear_remote_input_history(
    state: State<'_, AppState>,
) -> Result<RemoteInputStatus, String> {
    let remote = Arc::clone(&state.remote_input);
    tauri::async_runtime::spawn_blocking(move || Ok(remote.clear_history()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn read_deck_clipboard() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| core_read_system_clipboard().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn write_deck_clipboard(text: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || core_write_system_clipboard(&text).map_err(map_err))
        .await
        .map_err(map_err)?
}

// ==================== Classic Native Linux Game Ports (SoH & DevilutionX) ====================

#[tauri::command]
pub async fn inspect_native_ports_hub(
    account_id: Option<String>,
) -> Result<NativePortsHubOverview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(core_inspect_native_ports_hub(account_id.as_deref()))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn start_native_port_install(
    state: State<'_, AppState>,
    req: NativePortInstallRequest,
) -> Result<NativePortInstallProgress, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_start_native_port_install(db, req).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_native_port_install_progress() -> Result<NativePortInstallProgress, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(core_get_native_port_install_progress()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn cancel_native_port_install() -> Result<NativePortActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(core_cancel_native_port_install()))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn pick_native_port_asset_files(port_id: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_pick_native_port_asset_files(&port_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn validate_soh_rom(rom_path: String) -> Result<NativePortRomCheck, String> {
    tauri::async_runtime::spawn_blocking(move || core_validate_soh_rom(&rom_path).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn import_native_port_assets(
    state: State<'_, AppState>,
    port_id: String,
    paths: Vec<String>,
) -> Result<NativePortImportResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_import_native_port_assets(&db, &port_id, &paths).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn apply_native_port_preset(
    state: State<'_, AppState>,
    port_id: String,
) -> Result<NativePortActionResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_apply_native_port_preset(&db, &port_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn sync_native_port_steam_shortcut(
    state: State<'_, AppState>,
    port_id: String,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<NativePortShortcutSyncResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_sync_native_port_steam_shortcut(&db, &port_id, account_id.as_deref(), restart_steam)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn remove_native_port_steam_shortcut(
    state: State<'_, AppState>,
    port_id: String,
    account_id: Option<String>,
    restart_steam: bool,
) -> Result<NativePortActionResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_remove_native_port_steam_shortcut(&db, &port_id, account_id.as_deref(), restart_steam)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn launch_native_port_desktop(
    state: State<'_, AppState>,
    port_id: String,
) -> Result<NativePortActionResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_launch_native_port_desktop(&db, &port_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn repair_native_port_runtime(
    state: State<'_, AppState>,
    port_id: String,
) -> Result<NativePortActionResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_repair_native_port_runtime(&db, &port_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn backup_native_port_saves(
    state: State<'_, AppState>,
    port_id: String,
) -> Result<NativePortBackupResult, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        core_backup_native_port_saves(&db, &port_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn open_native_port_folder(port_id: String, kind: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_open_native_port_folder(&port_id, &kind).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

fn build_relaunch_waiter_script() -> &'static str {
    concat!(
        "old_pid=\"$1\"\n",
        "target=\"$2\"\n",
        "runner='old=\"$1\"; tgt=\"$2\"; i=0; ",
        "while [ \"$i\" -lt 100 ] && kill -0 \"$old\" 2>/dev/null; do ",
        "sleep 0.1; i=$((i + 1)); ",
        "done; ",
        "sleep 0.15; ",
        "exec \"$tgt\" --relaunch-wait-pid \"$old\"'\n",
        "if command -v setsid >/dev/null 2>&1; then\n",
        "  setsid /bin/sh -c \"$runner\" _ \"$old_pid\" \"$target\" </dev/null >/dev/null 2>&1 &\n",
        "else\n",
        "  /bin/sh -c \"$runner\" _ \"$old_pid\" \"$target\" </dev/null >/dev/null 2>&1 &\n",
        "fi\n",
    )
}

fn spawn_detached_relaunch_waiter(target_path: &str, old_pid: u32) -> std::io::Result<()> {
    let mut cmd = crate::core::host_cmd::host_command("/bin/sh");
    cmd.arg("-c")
        .arg(build_relaunch_waiter_script())
        .arg("_")
        .arg(old_pid.to_string())
        .arg(target_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = cmd.spawn()?;
    // Wait on the immediate outer /bin/sh launcher (which exits immediately after
    // backgrounding the detached setsid waiter) so no zombie shell lingers.
    let _ = child.wait();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::build_relaunch_waiter_script;

    #[test]
    fn genshin_routes_detects_missing_loader_and_preserves_disabled_state() {
        use super::{genshin_plugin_status_in, GENSHIN_ROUTES, GENSHIN_VIDEO};
        let temp = crate::core::save_archive::StagingDirGuard::create_in(&std::env::temp_dir()).unwrap();
        let hb = temp.path.join("homebrew");
        let unit = temp.path.join("plugin_loader.service");
        let disabled = hb.join("plugins_disabled");
        let dir = disabled.join(GENSHIN_ROUTES.dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            r#"{"name":"原神跑图助手","version":"0.2.0","flags":[]}"#,
        ).unwrap();
        std::fs::write(&unit, "[Service]").unwrap();
        let status = genshin_plugin_status_in(GENSHIN_ROUTES, &hb, &unit);
        assert!(!status.decky_ready);
        assert_eq!(status.installed_version.as_deref(), Some("0.2.0"));
        assert!(!status.enabled);

        let video = genshin_plugin_status_in(GENSHIN_VIDEO, &hb, &unit);
        assert_eq!(video.installed_version, None);
        let video_dir = hb.join("plugins").join(GENSHIN_VIDEO.dir);
        std::fs::create_dir_all(&video_dir).unwrap();
        std::fs::write(
            video_dir.join("plugin.json"),
            r#"{"name":"原神视频跟跑助手","version":"0.1.0","flags":[]}"#,
        ).unwrap();
        let video = genshin_plugin_status_in(GENSHIN_VIDEO, &hb, &unit);
        assert_eq!(video.installed_version.as_deref(), Some("0.1.0"));
        assert!(video.enabled && !video.safe_mode);

        std::fs::create_dir(hb.join("services")).unwrap();
        std::fs::write(hb.join("services/PluginLoader"), "fixture").unwrap();
        std::fs::write(disabled.join(crate::core::gamemode::DECKY_SAFEMODE_MANIFEST_FILE), "{}").unwrap();
        let status = genshin_plugin_status_in(GENSHIN_ROUTES, &hb, &unit);
        assert!(status.safe_mode && !status.enabled);
        assert!(genshin_plugin_status_in(GENSHIN_VIDEO, &hb, &unit).safe_mode);
        #[cfg(target_os = "linux")]
        assert!(!status.decky_ready && status.restart_blocker.is_some());
        #[cfg(not(target_os = "linux"))]
        assert!(status.decky_ready && status.restart_blocker.is_none());
    }

    #[test]
    fn relaunch_waiter_script_uses_setsid_bounded_poll_and_wait_pid_flag() {
        let script = build_relaunch_waiter_script();
        assert!(script.contains("setsid"));
        assert!(script.contains("kill -0"));
        assert!(script.contains("-lt 100"));
        assert!(script.contains("sleep 0.15"));
        assert!(script.contains("exec \"$tgt\" --relaunch-wait-pid \"$old\""));
    }
}
