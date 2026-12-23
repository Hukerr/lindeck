import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";

export interface LanIpCandidate {
  iface: string;
  ip: string;
  kind: string;
  label: string;
}

export interface ImeUserConfig {
  engine: "rime_ice" | "pinyin" | string;
  shift_toggle_mode: "commit_code" | "commit_text" | "disabled" | string;
  candidate_page_size: number;
  traditional_chinese: boolean;
  enable_cloud_pinyin: boolean;
  vertical_candidates: boolean;
  font_size: number;
  auto_paste_terminal_mode: boolean;
  chromium_wayland_ime_flags: boolean;
}

export interface ImeDiagnosticItem {
  id: string;
  severity: "ok" | "warn" | "info" | string;
  title: string;
  detail: string;
}

export interface ImeTaskProgress {
  active: boolean;
  task_id: string;
  stage: string;
  percent: number;
  message: string;
  error: string | null;
  completed: boolean;
  updated_at: string;
}

export interface RemoteInputHistoryItem {
  preview: string;
  mode: string;
  injected: boolean;
  received_at: string;
}

export interface RemoteInputStatus {
  running: boolean;
  port: number;
  selected_ip: string | null;
  url: string | null;
  qr_size: number;
  qr_svg_path: string;
  available_ips: LanIpCandidate[];
  clipboard_backend: string;
  key_injection_backend: string;
  key_injection_available: boolean;
  sent_count: number;
  recent_items: RemoteInputHistoryItem[];
  last_client_seen_at: string | null;
  last_error: string | null;
}

export interface ImeHubOverview {
  session_type: string;
  is_wayland: boolean;
  is_steamos: boolean;
  steamos_immutable: boolean;
  flatpak_available: boolean;
  flathub_scope: string | null;
  flathub_url: string | null;
  fcitx5_flatpak_installed: boolean;
  fcitx5_flatpak_scope: string | null;
  fcitx5_native_installed: boolean;
  fcitx5_rime_addon_installed: boolean;
  fcitx5_chinese_addons_installed: boolean;
  rime_ice_installed: boolean;
  rime_ice_deployed: boolean;
  rime_ice_version: string | null;
  fcitx5_running: boolean;
  fcitx5_state_label: string;
  env_hook_configured: boolean;
  env_hook_mode: string;
  systemd_env_configured: boolean;
  autostart_configured: boolean;
  kwin_wayland_ime_configured: boolean;
  wayland_autostart_conflict: boolean;
  chromium_wayland_ime_configured: boolean;
  chromium_wayland_ime_targets: string[];
  corekeyboard_installed: boolean;
  clipboard_backend: string;
  key_injection_backend: string;
  key_injection_available: boolean;
  decky_installed: boolean;
  better_keyboard_installed: boolean;
  needs_relogin_hint: boolean;
  config: ImeUserConfig;
  diagnostics: ImeDiagnosticItem[];
  task: ImeTaskProgress;
  remote: RemoteInputStatus;
}

export interface ImeSetupRequest {
  engine: "rime_ice" | "pinyin" | "both";
  shift_toggle_mode?: "commit_code" | "commit_text" | "disabled";
  install_corekeyboard: boolean;
}

export interface ImeActionResult {
  ok: boolean;
  message: string;
  detail: string | null;
}

export type SteamKeyboardAction = "isolate" | "start" | "repair_stale" | "restore";

export interface SteamKeyboardReport {
  state: "ready" | "conflict" | "relogin" | "inactive" | "stale" | "missing" | "unknown" | "unsupported";
  message: string;
  ibus_present: boolean;
  pinyin_installed: boolean;
  pinyin_registered: boolean;
  fcitx_owns_ibus: boolean;
  ibus_frontend: boolean | null;
  can_restore: boolean;
  action: Exclude<SteamKeyboardAction, "restore"> | "none";
}

// ==================== Browser Preview Mock State ====================

let mockConfig: ImeUserConfig = {
  engine: "rime_ice",
  shift_toggle_mode: "commit_code",
  candidate_page_size: 7,
  traditional_chinese: false,
  enable_cloud_pinyin: false,
  vertical_candidates: false,
  font_size: 13,
  auto_paste_terminal_mode: false,
  chromium_wayland_ime_flags: false,
};

let mockInstalled = false;
let mockRimeDeployed = false;
let mockCoreKeyboard = false;
let mockChromiumFlags = false;
let mockRemoteRunning = false;
let mockRemoteIp = "192.168.1.108";
let mockRemoteHistory: RemoteInputHistoryItem[] = [];
let mockClipboard = "欢迎使用 LinDeck 远程中文键盘";

const MOCK_IPS: LanIpCandidate[] = [
  { iface: "wlan0", ip: "192.168.1.108", kind: "wifi", label: "Wi-Fi (wlan0) · 192.168.1.108" },
  { iface: "eth0", ip: "192.168.1.215", kind: "ethernet", label: "有线网 (eth0) · 192.168.1.215" },
];

function mockRemoteStatus(): RemoteInputStatus {
  const activeItems = mockRemoteRunning ? mockRemoteHistory : [];
  return {
    running: mockRemoteRunning,
    port: mockRemoteRunning ? 48721 : 0,
    selected_ip: mockRemoteRunning ? mockRemoteIp : null,
    url: mockRemoteRunning ? `http://${mockRemoteIp}:48721/?t=preview_token_demo` : null,
    qr_size: mockRemoteRunning ? 29 : 0,
    qr_svg_path: mockRemoteRunning
      ? "M4,4h7v7h-7zM5,5h5v5h-5zM6,6h3v3h-3zM18,4h7v7h-7zM19,5h5v5h-5zM20,6h3v3h-3zM4,18h7v7h-7zM5,19h5v5h-5zM6,20h3v3h-3zM13,13h3v3h-3zM18,18h3v3h-3zM22,22h3v3h-3z"
      : "",
    available_ips: MOCK_IPS,
    clipboard_backend: "KDE Klipper (D-Bus)",
    key_injection_backend: "XWayland 直输 + 剪贴板同步（原生 Wayland 窗口点粘贴）",
    key_injection_available: true,
    sent_count: activeItems.length,
    recent_items: activeItems,
    last_client_seen_at: mockRemoteRunning ? new Date().toISOString() : null,
    last_error: null,
  };
}

function buildMockOverview(): ImeHubOverview {
  return {
    session_type: "wayland",
    is_wayland: true,
    is_steamos: true,
    steamos_immutable: true,
    flatpak_available: true,
    flathub_scope: "system",
    flathub_url: "https://dl.flathub.org/repo/",
    fcitx5_flatpak_installed: mockInstalled,
    fcitx5_flatpak_scope: mockInstalled ? "system" : null,
    fcitx5_native_installed: false,
    fcitx5_rime_addon_installed: mockInstalled,
    fcitx5_chinese_addons_installed: mockInstalled,
    rime_ice_installed: mockInstalled,
    rime_ice_deployed: mockInstalled && mockRimeDeployed,
    rime_ice_version: mockInstalled ? "2026.12.17" : null,
    fcitx5_running: mockInstalled,
    fcitx5_state_label: mockInstalled ? "运行中（待命/英文态）" : "未运行",
    env_hook_configured: mockInstalled,
    env_hook_mode: mockInstalled ? "wayland" : "none",
    systemd_env_configured: mockInstalled,
    autostart_configured: false,
    kwin_wayland_ime_configured: mockInstalled,
    wayland_autostart_conflict: false,
    chromium_wayland_ime_configured: mockChromiumFlags,
    chromium_wayland_ime_targets: mockChromiumFlags
      ? ["Chrome", "Chromium", "Edge", "VS Code", "Electron"]
      : [],
    corekeyboard_installed: mockCoreKeyboard,
    clipboard_backend: "KDE Klipper (D-Bus)",
    key_injection_backend: "XWayland 直输 + 剪贴板同步（原生 Wayland 窗口点粘贴）",
    key_injection_available: true,
    decky_installed: true,
    better_keyboard_installed: false,
    needs_relogin_hint: false,
    config: { ...mockConfig, chromium_wayland_ime_flags: mockChromiumFlags },
    diagnostics: [
      {
        id: "fcitx5_install",
        severity: mockInstalled ? "ok" : "warn",
        title: mockInstalled ? "Fcitx5 主框架已通过 Flatpak 安装" : "尚未安装 Fcitx5 中文输入法框架",
        detail: mockInstalled
          ? "作用域：system（SteamOS 系统升级不会丢失）"
          : "点击上方一键安装即可免密码自动部署，不影响系统只读分区。",
      },
      ...(mockInstalled
        ? [
            {
              id: "rime_ice",
              severity: mockRimeDeployed ? "ok" : "warn",
              title: mockRimeDeployed
                ? "雾凇拼音 (rime-ice) 词库已编译部署"
                : "雾凇拼音词库等待 Rime 首次编译部署",
              detail: mockRimeDeployed
                ? "版本：2026.12.17 · build/ 词库缓存已就绪，支持左 Shift 秒切中英"
                : "点击「部署词库」即可触发 Fcitx5 Rime 编译部署词库。",
            },
            {
              id: "kwin_wayland",
              severity: "ok",
              title: "Plasma 6 Wayland KWin 虚拟键盘接口已绑定 Fcitx5",
              detail: "已避免 autostart 重复拉起冲突，原生 Wayland 窗口可精准跟随光标。",
            },
          ]
        : []),
      {
        id: "remote_backend",
        severity: "ok",
        title: "手机扫码打字通道：KDE Klipper (D-Bus) / XWayland 直输 + 剪贴板同步",
        detail: "支持手机直接输入中文并自动模拟粘贴上屏，同时支持方向键、回车、Shift 切中英与 Ctrl+C 拷回手机。",
      },
    ],
    task: {
      active: false,
      task_id: "",
      stage: mockInstalled ? "done" : "",
      percent: mockInstalled ? 100 : 0,
      message: mockInstalled ? "Fcitx5 + 雾凇拼音已就绪（预览模式）" : "",
      error: null,
      completed: mockInstalled,
      updated_at: new Date().toISOString(),
    },
    remote: mockRemoteStatus(),
  };
}

// ==================== Public IPC API ====================

export interface TouchKeyboardStatus {
  running: boolean;
  wayland: boolean;
  unavailable: string | null;
}

export async function touchKeyboard(
  action: "status" | "show" | "stop",
  authorize = false,
): Promise<TouchKeyboardStatus> {
  if (!isTauriRuntime()) {
    return { running: false, wayland: false, unavailable: "请在 Linux 桌面版 LinDeck 打开浮窗，浏览器预览仅支持试打框。" };
  }
  return invoke("touch_keyboard", { action, authorize });
}

export async function inspectImeHub(): Promise<ImeHubOverview> {
  if (!isTauriRuntime()) return buildMockOverview();
  return invoke<ImeHubOverview>("inspect_ime_hub");
}

export async function inspectSteamKeyboard(): Promise<SteamKeyboardReport> {
  if (isTauriRuntime()) return invoke<SteamKeyboardReport>("inspect_steam_keyboard");
  return {
    state: "unsupported",
    message: "浏览器预览无法检查系统 IBus，请在 SteamOS 桌面模式中打开 LinDeck。",
    ibus_present: false,
    pinyin_installed: false,
    pinyin_registered: false,
    fcitx_owns_ibus: false,
    ibus_frontend: null,
    can_restore: false,
    action: "none",
  };
}

export async function configureSteamKeyboard(action: SteamKeyboardAction): Promise<ImeActionResult> {
  if (!isTauriRuntime()) throw new Error("浏览器预览无法更改系统输入法。");
  return invoke<ImeActionResult>("configure_steam_keyboard", { action });
}

export async function startImeSetup(req: ImeSetupRequest): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    mockInstalled = true;
    mockRimeDeployed = true;
    if (req.install_corekeyboard) mockCoreKeyboard = true;
    mockConfig.engine = req.engine === "pinyin" ? "pinyin" : "rime_ice";
    return {
      ok: true,
      message: "已模拟完成 Fcitx5 + 雾凇拼音安装并部署词库（预览模式）",
      detail: "mock-task",
    };
  }
  return invoke<ImeActionResult>("start_ime_setup", { req });
}

export async function getImeTaskProgress(): Promise<ImeTaskProgress> {
  if (!isTauriRuntime()) {
    return buildMockOverview().task;
  }
  return invoke<ImeTaskProgress>("get_ime_task_progress");
}

export async function applyImeConfig(config: ImeUserConfig): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    mockConfig = { ...config };
    mockChromiumFlags = Boolean(config.chromium_wayland_ime_flags);
    mockRimeDeployed = true;
    return { ok: true, message: "已保存输入法配置并触发 Rime 热部署（预览模式）", detail: null };
  }
  return invoke<ImeActionResult>("apply_ime_config", { config });
}

export async function restartImeDaemon(): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    mockRimeDeployed = true;
    return { ok: true, message: "已重载桌面 Fcitx5 配置（预览模式）", detail: null };
  }
  return invoke<ImeActionResult>("restart_ime_daemon");
}

export async function deployRimeSchema(): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    mockRimeDeployed = true;
    return { ok: true, message: "已触发 Fcitx5 Rime 编译部署，雾凇拼音词库与左 Shift 已生效（预览模式）", detail: null };
  }
  return invoke<ImeActionResult>("deploy_rime_schema");
}

export async function configureChromiumWaylandIme(enable: boolean): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    mockChromiumFlags = enable;
    mockConfig.chromium_wayland_ime_flags = enable;
    return {
      ok: true,
      message: enable
        ? "已为 5 个浏览器/Electron 配置写入 Wayland 输入法参数（预览模式）"
        : "已移除浏览器 Wayland 输入法参数（预览模式）",
      detail: enable ? "Chrome、Chromium、Edge、VS Code、Electron" : null,
    };
  }
  return invoke<ImeActionResult>("configure_chromium_wayland_ime", { enable });
}

export async function openFcitx5Configtool(): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    return { ok: true, message: "已打开 Fcitx5 高级设置（预览模式）", detail: null };
  }
  return invoke<ImeActionResult>("open_fcitx5_configtool");
}

export async function manageCorekeyboard(
  action: "install" | "launch" | "uninstall",
): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    if (action === "install") mockCoreKeyboard = true;
    if (action === "uninstall") mockCoreKeyboard = false;
    return {
      ok: true,
      message:
        action === "install"
          ? "CoreKeyboard 安装完成（预览模式）"
          : action === "uninstall"
            ? "已卸载 CoreKeyboard（预览模式）"
            : "已唤起 CoreKeyboard 桌面悬浮软键盘（预览模式）",
      detail: null,
    };
  }
  return invoke<ImeActionResult>("manage_corekeyboard", { action });
}

export async function uninstallOrRestoreIme(
  removeFlatpak: boolean,
  removeRimeData: boolean,
): Promise<ImeActionResult> {
  if (!isTauriRuntime()) {
    if (removeFlatpak) mockInstalled = false;
    mockChromiumFlags = false;
    return { ok: true, message: "已还原系统输入法钩子（预览模式）", detail: null };
  }
  return invoke<ImeActionResult>("uninstall_or_restore_ime", {
    removeFlatpak,
    removeRimeData,
  });
}

export async function getRemoteInputStatus(): Promise<RemoteInputStatus> {
  if (!isTauriRuntime()) return mockRemoteStatus();
  return invoke<RemoteInputStatus>("get_remote_input_status");
}

export async function startRemoteInputServer(
  preferredIp?: string | null,
  terminalModeDefault?: boolean,
): Promise<RemoteInputStatus> {
  if (!isTauriRuntime()) {
    mockRemoteRunning = true;
    if (preferredIp) mockRemoteIp = preferredIp;
    if (mockRemoteHistory.length === 0) {
      mockRemoteHistory = [
        {
          preview: "艾尔登法环 黄金树幽影",
          mode: "paste",
          injected: true,
          received_at: new Date().toISOString(),
        },
      ];
    }
    return mockRemoteStatus();
  }
  return invoke<RemoteInputStatus>("start_remote_input_server", {
    preferredIp: preferredIp ?? null,
    terminalModeDefault: terminalModeDefault ?? false,
  });
}

export async function stopRemoteInputServer(): Promise<RemoteInputStatus> {
  if (!isTauriRuntime()) {
    mockRemoteRunning = false;
    mockRemoteHistory = [];
    return mockRemoteStatus();
  }
  return invoke<RemoteInputStatus>("stop_remote_input_server");
}

export async function clearRemoteInputHistory(): Promise<RemoteInputStatus> {
  if (!isTauriRuntime()) {
    mockRemoteHistory = [];
    return mockRemoteStatus();
  }
  return invoke<RemoteInputStatus>("clear_remote_input_history");
}

export async function readDeckClipboard(): Promise<string> {
  if (!isTauriRuntime()) return mockClipboard;
  return invoke<string>("read_deck_clipboard");
}

export async function writeDeckClipboard(text: string): Promise<string> {
  if (!isTauriRuntime()) {
    mockClipboard = text;
    return "preview";
  }
  return invoke<string>("write_deck_clipboard", { text });
}
