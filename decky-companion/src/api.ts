import { callable } from "@decky/api";

export interface ActiveWifiInfo {
  ssid: string;
  uuid: string | null;
  signal: number;
  band: string;
  bands: string[];
  rate: string;
  security_label: string;
  ipv4: string;
  gateway: string;
  dns: string[];
  connectivity: "full" | "portal" | "limited" | "none" | "unknown";
  is_portal: boolean;
}

export interface NearbyWifiNetwork {
  in_use: boolean;
  bssid: string;
  ssid: string;
  channel: string;
  frequency: string;
  band: string;
  bands: string[];
  rate: string;
  signal: number;
  bars: string;
  security: string;
  security_type: string;
  security_label: string;
  is_open: boolean;
  is_enterprise: boolean;
  saved: boolean;
  saved_uuid: string | null;
  saved_name: string | null;
}

export interface SavedWifiNetwork {
  uuid: string;
  name: string;
  ssid: string;
  hidden: boolean;
  key_mgmt: string;
  timestamp: number;
  is_active: boolean;
  in_range: boolean;
  signal: number;
  bands: string[];
  security_label: string;
  is_enterprise: boolean;
}

export interface WifiStateResponse {
  ok: boolean;
  message?: string;
  radio_enabled: boolean;
  interface: string | null;
  interface_state?: string;
  connectivity?: string;
  active: ActiveWifiInfo | null;
  networks: NearbyWifiNetwork[];
  saved_networks: SavedWifiNetwork[];
}

export interface WifiActionResponse {
  ok: boolean;
  message: string;
  error_code?: string;
  needs_password?: boolean;
  uuid?: string;
  ssid?: string;
  radio_enabled?: boolean;
}

export interface ModItemSummary {
  id: string;
  name: string;
  enabled: boolean;
  priority: number;
  mod_type: string;
  file_count: number;
  total_bytes: number;
  dll_overrides: string[];
  conflict_count: number;
  overridden_count: number;
  notes: string;
  installed_at: string;
}

export interface ModGameSummary {
  appid: string;
  name: string;
  engine: string;
  install_path: string;
  storage_available: boolean;
  is_running: boolean;
  total_mods: number;
  enabled_mods: number;
  conflict_count: number;
  dll_overrides: string[];
  recommended_launch_options: string;
  mods: ModItemSummary[];
}

export interface ModsListResponse {
  ok: boolean;
  message?: string;
  error_code?: string;
  registry_path?: string;
  games: ModGameSummary[];
  running_appids?: string[];
}

export interface ModsToggleResponse {
  ok: boolean;
  message: string;
  error_code?: string;
  appid?: string;
  mod_id?: string;
  enabled?: boolean;
  game?: ModGameSummary;
}

export const wifiGetState = callable<[rescan?: boolean], WifiStateResponse>(
  "wifi_get_state"
);

export const wifiToggleRadio = callable<[enabled: boolean], WifiActionResponse>(
  "wifi_toggle_radio"
);

export const wifiConnect = callable<
  [ssid: string, password?: string | null, hidden?: boolean, security?: string | null],
  WifiActionResponse
>("wifi_connect");

export const wifiConnectSaved = callable<[uuid: string], WifiActionResponse>(
  "wifi_connect_saved"
);

export const wifiDisconnect = callable<[], WifiActionResponse>("wifi_disconnect");

export const wifiForget = callable<[uuid: string], WifiActionResponse>("wifi_forget");

export const modsList = callable<[], ModsListResponse>("mods_list");

export const modsToggle = callable<
  [appid: string, modId: string, enabled: boolean],
  ModsToggleResponse
>("mods_toggle");
