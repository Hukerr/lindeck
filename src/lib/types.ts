export type SessionMode = "desktop" | "gamescope" | "unknown";
export type ThemeMode = "dark" | "light" | "system";
export type DarkTint = "dusk" | "titanium" | "warm";
export type UpdateSourcePref = "auto" | "gitcode" | "github";
export type NavTab =
  | "overview"
  | "files"
  | "storage"
  | "gamemode"
  | "streaming"
  | "games"
  | "software"
  | "mods"
  | "network"
  | "audit"
  | "settings";

export interface EnvironmentInfo {
  os_name: string;
  os_version: string;
  is_steamos: boolean;
  kernel_version: string;
  arch: string;
  session_mode: SessionMode;
  desktop_env: string;
  is_wayland: boolean;
  is_appimage: boolean;
  data_dir: string;
  home_dir: string;
  platform: string;
}

export interface AppSettings {
  theme: ThemeMode;
  dark_tint: DarkTint;
  minimize_to_tray_on_close: boolean;
  overview_refresh_ms: number;
  preferred_speedtest_node: string;
  ping_target: string;
  update_source_pref: UpdateSourcePref;
  gitcode_repo: string;
  gitcode_token: string;
}

export interface RuntimeBootstrap {
  env: EnvironmentInfo;
  settings: AppSettings;
  tray_available: boolean;
  app_version: string;
}

export interface CpuInfo {
  model: string;
  cores: number;
  usage_pct: number;
  load_1m: number;
  load_5m: number;
  load_15m: number;
  uptime_secs: number;
}

export interface MemoryInfo {
  total_bytes: number;
  available_bytes: number;
  used_bytes: number;
  usage_pct: number;
  swap_total_bytes: number;
  swap_used_bytes: number;
}

export interface HwmonSensorItem {
  chip: string;
  label: string;
  kind: "temp" | "fan" | "power" | string;
  value: number;
  unit: string;
}

export interface HwmonTelemetry {
  apu_temp_c: number | null;
  cpu_temp_c: number | null;
  gpu_temp_c: number | null;
  fan_rpm: number | null;
  apu_power_w: number | null;
  sensors: HwmonSensorItem[];
}

export interface BatteryInfo {
  present: boolean;
  name: string;
  status: string;
  capacity_pct: number | null;
  health_pct: number | null;
  power_now_w: number | null;
  energy_now_wh: number | null;
  energy_full_wh: number | null;
  energy_design_wh: number | null;
  cycle_count: number | null;
  charge_limit_pct: number | null;
}

export interface MountUsage {
  device: string;
  mount_point: string;
  fs_type: string;
  kind: "root" | "home" | "microsd" | "external" | string;
  label: string;
  total_bytes: number;
  used_bytes: number;
  available_bytes: number;
  usage_pct: number;
  read_only: boolean;
}

export interface BlockDeviceInfo {
  name: string;
  model: string;
  size_bytes: number;
  transport: string;
  removable: boolean;
  rotational: boolean;
  media_kind: "nvme" | "microsd" | "ssd" | "hdd" | "usb" | "disk" | string;
  mount_points: string[];
}

export interface OverviewSnapshot {
  cpu: CpuInfo;
  memory: MemoryInfo;
  hwmon: HwmonTelemetry;
  battery: BatteryInfo;
  mounts: MountUsage[];
}

export interface SshStatus {
  unit_name: string;
  active: boolean;
  enabled: boolean;
  available: boolean;
  detail: string;
}

export interface InhibitStatus {
  active: boolean;
  since: string | null;
  reason: string;
  pid: number | null;
}

export type ShortcutKind = "directory" | "appimage" | "desktop" | "script";

export interface BentoShortcut {
  id: string;
  title: string;
  subtitle: string;
  kind: ShortcutKind | string;
  target: string;
  icon: string;
  sort_order: number;
  created_at: string;
}

export interface SteamLibraryInfo {
  path: string;
  is_removable: boolean;
  installed_games: number;
  shadercache_bytes: number;
  compatdata_bytes: number;
}

export interface SteamCleanupEntry {
  appid: number;
  game_name: string;
  library_path: string;
  is_removable_lib: boolean;
  installed: boolean;
  protected_runtime: boolean;
  is_orphaned_compatdata: boolean;
  shadercache_bytes: number;
  shadercache_path: string | null;
  compatdata_bytes: number;
  compatdata_path: string | null;
  total_bytes: number;
}

export interface SystemCacheItem {
  id: string;
  label: string;
  category: "user_cache" | "flatpak_cache" | string;
  path: string;
  size_bytes: number;
  description: string;
}

export interface InstalledGameSize {
  appid: number;
  game_name: string;
  library_path: string;
  is_removable_lib: boolean;
  install_dir_path: string | null;
  game_bytes: number;
  shadercache_bytes: number;
  compatdata_bytes: number;
  total_bytes: number;
}

export interface StorageSteamScan {
  libraries: SteamLibraryInfo[];
  entries: SteamCleanupEntry[];
  cache_items: SystemCacheItem[];
  installed_games?: InstalledGameSize[];
  total_games_bytes?: number;
  total_shadercache_bytes: number;
  total_compatdata_bytes: number;
  orphaned_compatdata_bytes: number;
  orphaned_compatdata_count: number;
  total_user_cache_bytes: number;
}

export interface StorageOverviewPayload {
  mounts: MountUsage[];
  block_devices: BlockDeviceInfo[];
  steam_scan: StorageSteamScan;
}

export interface CleanupResult {
  target_path: string;
  freed_bytes: number;
  kind: string;
  label: string;
}

export interface BatchCleanupResult {
  cleaned_count: number;
  failed_count: number;
  total_freed_bytes: number;
  cleaned_labels: string[];
  errors: string[];
}

export interface ChannelIpResult {
  channel: "cn_direct" | "global_proxy" | string;
  ok: boolean;
  ip: string;
  country: string;
  region: string;
  city: string;
  isp: string;
  provider: string;
  latency_ms: number;
  error: string | null;
}

export interface ProxyOverlayStatus {
  split_active: boolean;
  tunnel_interfaces: string[];
  proxy_processes: string[];
  env_proxies: string[];
  summary: string;
}

export interface DualIpReport {
  cn_direct: ChannelIpResult;
  global_proxy: ChannelIpResult;
  overlay: ProxyOverlayStatus;
  is_split_routed: boolean;
}

export interface PingSample {
  seq: number;
  target: string;
  ok: boolean;
  responder_ip: string | null;
  rtt_ms: number | null;
  ttl: number | null;
  error: string | null;
}

export interface TraceHop {
  ttl: number;
  ip: string | null;
  rtt_ms: number | null;
  reached: boolean;
  timeout: boolean;
}

export interface SpeedtestResult {
  node_id: string;
  node_label: string;
  streams: number;
  total_bytes: number;
  elapsed_ms: number;
  mbps: number;
  mb_per_sec: number;
  stream_mbps: number[];
}

export interface NetworkInterfaceInfo {
  name: string;
  kind: string;
  state: string;
  connection: string;
  ipv4: string;
  gateway: string;
  dns: string[];
  is_tunnel: boolean;
}

export interface ListeningPort {
  proto: string;
  local_addr: string;
  port: number;
  process: string;
  pid: number | null;
  is_loopback: boolean;
}

export interface NetworkSnapshot {
  interfaces: NetworkInterfaceInfo[];
  dns_servers: string[];
  listening_ports: ListeningPort[];
  overlay: ProxyOverlayStatus;
}

export interface AuditEntry {
  id: number;
  timestamp: string;
  category: string;
  action: string;
  target: string;
  detail: string;
  freed_bytes: number;
  status: "ok" | "error" | string;
}

export interface DbStats {
  db_path: string;
  db_size_bytes: number;
  journal_mode: string;
  audit_count: number;
  shortcut_count: number;
  total_freed_bytes: number;
}

export interface ConfigExport {
  schema_version: number;
  exported_at: string;
  settings: AppSettings;
  bento_shortcuts: BentoShortcut[];
}

export interface QuickPlace {
  id: string;
  title: string;
  windows_hint: string;
  path: string;
  icon: string;
  exists: boolean;
  is_removable: boolean;
  subtitle: string;
}

export interface SteamGameFolders {
  appid: number;
  game_name: string;
  library_path: string;
  is_removable_lib: boolean;
  install_path: string | null;
  proton_drive_c_path: string | null;
  proton_saves_path: string | null;
  size_on_disk: number;
}

export interface FileEntry {
  name: string;
  path: string;
  parent_dir: string;
  is_dir: boolean;
  size_bytes: number;
  modified_at: string;
  modified_ts: number;
  category: string;
  extension: string;
  location_badge: string;
  is_executable: boolean;
  needs_chmod_x: boolean;
}

export interface FileFinderBootstrap {
  quick_places: QuickPlace[];
  game_folders: SteamGameFolders[];
  recent_files: FileEntry[];
}

export interface FileSearchRequest {
  query: string;
  scope: "all" | "home" | "downloads" | "microsd" | "steam";
  category: "all" | "appimage" | "save" | "archive" | "image" | "video" | "doc" | "large";
  include_hidden: boolean;
  min_size_mb: number;
  max_results: number;
}

export interface FileSearchResponse {
  items: FileEntry[];
  scanned_entries: number;
  truncated: boolean;
  elapsed_ms: number;
}

export interface SourceProbeResult {
  source: "gitcode" | "github" | string;
  label: string;
  ok: boolean;
  latency_ms: number;
  version: string | null;
  tag_name: string | null;
  release_notes: string;
  published_at: string | null;
  html_url: string | null;
  appimage_name: string | null;
  appimage_url: string | null;
  checksum_url: string | null;
  appimage_sha256?: string | null;
  cached_at?: string | null;
  retry_at?: string | null;
  error: string | null;
}

export interface UpdateCheckReport {
  current_version: string;
  latest_version: string | null;
  has_update: boolean;
  suppressed_by_user: boolean;
  checked_at: string;
  overlay: ProxyOverlayStatus;
  source_pref: UpdateSourcePref | string;
  selected_source: "gitcode" | "gitcode-direct" | "github" | string | null;
  selected_label: string | null;
  decision_reason: string;
  release_notes: string;
  html_url: string | null;
  appimage_name: string | null;
  appimage_url: string | null;
  checksum_url: string | null;
  probes: SourceProbeResult[];
  running_as_appimage: boolean;
  appimage_path: string | null;
}

export interface ApplyUpdateResult {
  replaced_in_place: boolean;
  will_restart: boolean;
  target_path: string;
  new_version: string;
  source_used: string;
  sha256_hex: string;
  size_bytes: number;
  message: string;
}

export interface DesktopShortcutStatus {
  is_appimage: boolean;
  current_exec_path: string;
  desktop_file_path: string;
  menu_file_path: string;
  icon_file_path: string;
  desktop_exists: boolean;
  menu_exists: boolean;
  desktop_exec_matches: boolean;
}

export interface DesktopShortcutResult {
  desktop_path: string;
  menu_path: string | null;
  icon_path: string | null;
  exec_target: string;
  trusted_applied: boolean;
  message: string;
}
