import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import type { SteamAccountInfo } from "./games_api";

// ==================== Exact Tauri IPC Types (1:1 with core/native_ports.rs) ====================

export type NativePortId = "soh-oot" | "devilutionx-diablo";
export type NativePortRuntimeHealth =
  | "not_installed"
  | "ready"
  | "missing_exec_perm"
  | "missing_wrapper"
  | "corrupted";

export interface NativePortAssetItem {
  id: string;
  label: string;
  filename: string;
  required: boolean;
  present: boolean;
  size_bytes: number;
  detail: string;
}

export interface NativePortRomCheck {
  path: string;
  file_name: string;
  valid: boolean;
  sha1: string;
  byte_order: string;
  matched_version: string | null;
  is_ntsc_us: boolean;
  size_bytes: number;
  message: string;
}

export interface NativePortStatus {
  port_id: NativePortId | string;
  title: string;
  subtitle: string;
  engine_name: string;
  upstream_repo: string;
  license: string;
  runtime_health: NativePortRuntimeHealth | string;
  runtime_installed: boolean;
  runtime_variant: string;
  runtime_version: string | null;
  runtime_source: string | null;
  runtime_size_bytes: number;
  runtime_dir: string;
  data_dir: string;
  saves_dir: string;
  backups_dir: string;
  ready_to_play: boolean;
  status_label: string;
  readiness_tier:
    | "ready"
    | "demo_ready"
    | "needs_assets"
    | "needs_runtime"
    | "needs_repair"
    | string;
  chinese_ready: boolean;
  preset_applied: boolean;
  soh_o2r_ready: boolean;
  soh_rom_ready: boolean;
  soh_rom_version: string | null;
  soh_hd_font_installed: boolean;
  soh_hd_menu_installed: boolean;
  diablo_full_ready: boolean;
  diablo_demo_ready: boolean;
  diablo_hellfire_ready: boolean;
  diablo_fonts_ready: boolean;
  assets: NativePortAssetItem[];
  save_file_count: number;
  backup_count: number;
  latest_backup_at: string | null;
  steam_shortcut_present: boolean;
  steam_shortcut_appid: number | null;
  steam_uri: string | null;
  steam_artwork_synced: boolean;
}

export interface NativePortsHubOverview {
  ports: NativePortStatus[];
  steam_accounts: SteamAccountInfo[];
  active_account_id: string | null;
  steam_running: boolean;
  data_root: string;
  free_bytes: number;
}

export interface NativePortInstallRequest {
  port_id: NativePortId | string;
  variant?: "cn" | "upstream" | null;
  include_extras: boolean;
  download_demo: boolean;
  extras_only: boolean;
}

export interface NativePortInstallProgress {
  active: boolean;
  port_id: string;
  stage:
    | "idle"
    | "fetching_manifest"
    | "downloading"
    | "verifying"
    | "installing"
    | "done"
    | "cancelled"
    | "error"
    | string;
  source_label: string;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
  error: string | null;
}

export interface NativePortImportResult {
  port_id: string;
  imported_files: string[];
  skipped_files: string[];
  rom_check: NativePortRomCheck | null;
  message: string;
}

export interface NativePortShortcutSyncResult {
  port_id: string;
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  artwork_files_written: number;
  steam_restarted: boolean;
  message: string;
}

export interface NativePortBackupResult {
  port_id: string;
  backup_path: string;
  file_count: number;
  size_bytes: number;
  message: string;
}

export interface NativePortActionResult {
  ok: boolean;
  message: string;
}

// ==================== Browser Preview Stateful Mock ====================

let mockOverview: NativePortsHubOverview = {
  steam_running: true,
  active_account_id: "100861234",
  data_root: "/home/deck/Games/NativePorts",
  free_bytes: 186 * 1024 * 1024 * 1024,
  steam_accounts: [
    {
      account_id: "100861234",
      persona_name: "DeckPlayer",
      most_recent: true,
      timestamp: 1765000000,
      shortcuts_vdf_path: "/home/deck/.local/share/Steam/userdata/100861234/config/shortcuts.vdf",
      shortcuts_exists: true,
    },
  ],
  ports: [
    {
      port_id: "soh-oot",
      title: "《塞尔达传说：时之笛》",
      subtitle: "Ship of Harkinian · 原生 60/90 帧 · 16:10 宽屏 · 神游简中",
      engine_name: "Ship of Harkinian (简体中文分支)",
      upstream_repo: "wonderfulnx/Shipwright-CN",
      license: "MIT / 开源反编译引擎",
      runtime_health: "ready",
      runtime_installed: true,
      runtime_variant: "cn",
      runtime_version: "9.2.3-cn-rc2",
      runtime_source: "GitCode 国内镜像",
      runtime_size_bytes: 28_845_310,
      runtime_dir: "/home/deck/.local/share/lindeck/runtimes/native_ports/soh-oot",
      data_dir: "/home/deck/Games/NativePorts/OcarinaOfTime",
      saves_dir: "/home/deck/Games/NativePorts/OcarinaOfTime/Save",
      backups_dir: "/home/deck/Games/NativePorts/OcarinaOfTime/backups",
      ready_to_play: true,
      status_label: "已提取就绪 · 可直玩",
      readiness_tier: "ready",
      chinese_ready: true,
      preset_applied: true,
      soh_o2r_ready: true,
      soh_rom_ready: true,
      soh_rom_version: "OoT_NTSC_1_0_US",
      soh_hd_font_installed: true,
      soh_hd_menu_installed: true,
      diablo_full_ready: false,
      diablo_demo_ready: false,
      diablo_hellfire_ready: false,
      diablo_fonts_ready: false,
      assets: [
        {
          id: "oot-o2r",
          label: "已提取游戏数据包（oot.o2r）",
          filename: "oot.o2r",
          required: false,
          present: true,
          size_bytes: 34_200_000,
          detail: "已完成提取，可秒速直入游戏",
        },
        {
          id: "oot-rom",
          label: "原版《时之笛》ROM（玩家自备）",
          filename: "*.z64 / *.v64 / *.n64",
          required: false,
          present: true,
          size_bytes: 33_554_432,
          detail: "已通过 SHA-1 官方校验（NTSC 1.0 US）",
        },
        {
          id: "soh-hd-font",
          label: "高清中文字体包（可选 Mod）",
          filename: "chinese_font_hd.o2r",
          required: false,
          present: true,
          size_bytes: 10_040_752,
          detail: "已放入 mods/，配合中文分支清晰锐利",
        },
        {
          id: "soh-hd-menu",
          label: "高清中文 UI 贴图包（可选 Mod）",
          filename: "chinese_menu_hd.o2r",
          required: false,
          present: true,
          size_bytes: 13_062_320,
          detail: "已放入 mods/，菜单/标题/地图全高清中文",
        },
      ],
      save_file_count: 2,
      backup_count: 1,
      latest_backup_at: "2026-12-17T06:20:00Z",
      steam_shortcut_present: true,
      steam_shortcut_appid: 2491827361,
      steam_uri: "steam://rungameid/10702315460506484736",
      steam_artwork_synced: true,
    },
    {
      port_id: "devilutionx-diablo",
      title: "《暗黑破坏神 1》",
      subtitle: "DevilutionX · 原生手柄操控 · 宽屏 · 简体中文 · 支持免费试玩",
      engine_name: "DevilutionX (开源重制引擎)",
      upstream_repo: "diasurgical/DevilutionX",
      license: "Unlicense / 开源引擎",
      runtime_health: "not_installed",
      runtime_installed: false,
      runtime_variant: "official",
      runtime_version: null,
      runtime_source: null,
      runtime_size_bytes: 0,
      runtime_dir: "/home/deck/.local/share/lindeck/runtimes/native_ports/devilutionx-diablo",
      data_dir: "/home/deck/Games/NativePorts/Diablo",
      saves_dir: "/home/deck/Games/NativePorts/Diablo/saves",
      backups_dir: "/home/deck/Games/NativePorts/Diablo/backups",
      ready_to_play: false,
      status_label: "待安装开源外壳",
      readiness_tier: "needs_runtime",
      chinese_ready: false,
      preset_applied: false,
      soh_o2r_ready: false,
      soh_rom_ready: false,
      soh_rom_version: null,
      soh_hd_font_installed: false,
      soh_hd_menu_installed: false,
      diablo_full_ready: false,
      diablo_demo_ready: false,
      diablo_hellfire_ready: false,
      diablo_fonts_ready: false,
      assets: [
        {
          id: "diabdat-mpq",
          label: "完整版主素材（DIABDAT.MPQ）",
          filename: "DIABDAT.MPQ",
          required: true,
          present: false,
          size_bytes: 0,
          detail: "从你购买的 GOG / 光盘版《暗黑 1》导入（或先点下方一键下载免费试玩版）",
        },
        {
          id: "fonts-mpq",
          label: "官方中文字库（fonts.mpq）",
          filename: "fonts.mpq",
          required: false,
          present: false,
          size_bytes: 0,
          detail: "缺少此文件切换中文会不显示字，点步骤 ① 自动补齐",
        },
        {
          id: "spawn-mpq",
          label: "暴雪官方免费试玩版（spawn.mpq）",
          filename: "spawn.mpq",
          required: false,
          present: false,
          size_bytes: 0,
          detail: "没有完整版也可一键下载免费试玩第一章",
        },
        {
          id: "hellfire-mpq",
          label: "《地狱火》资料片（可选 4 文件）",
          filename: "hellfire.mpq + hfmonk/hfmusic/hfvoice.mpq",
          required: false,
          present: false,
          size_bytes: 0,
          detail: "可选：有 GOG 版资料片时可一并导入",
        },
      ],
      save_file_count: 0,
      backup_count: 0,
      latest_backup_at: null,
      steam_shortcut_present: false,
      steam_shortcut_appid: null,
      steam_uri: null,
      steam_artwork_synced: false,
    },
  ],
};

let mockProgress: NativePortInstallProgress = {
  active: false,
  port_id: "",
  stage: "idle",
  source_label: "",
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  message: "",
  error: null,
};

// ==================== IPC Wrappers ====================

export async function inspectNativePortsHub(
  accountId?: string | null,
): Promise<NativePortsHubOverview> {
  if (!isTauriRuntime()) {
    return structuredClone(mockOverview);
  }
  return invoke<NativePortsHubOverview>("inspect_native_ports_hub", {
    accountId: accountId ?? null,
  });
}

export async function startNativePortInstall(
  req: NativePortInstallRequest,
): Promise<NativePortInstallProgress> {
  if (!isTauriRuntime()) {
    const port = mockOverview.ports.find((p) => p.port_id === req.port_id);
    if (port) {
      port.runtime_health = "ready";
      port.runtime_installed = true;
      port.runtime_source = "GitCode 国内镜像";
      if (req.port_id === "devilutionx-diablo") {
        port.runtime_version = "1.5.5";
        port.runtime_size_bytes = 14_158_328;
        if (req.include_extras) {
          port.diablo_fonts_ready = true;
          port.chinese_ready = true;
          const fa = port.assets.find((a) => a.id === "fonts-mpq");
          if (fa) {
            fa.present = true;
            fa.size_bytes = 58_595_557;
            fa.detail = "简体中文 / 繁中字库已就绪";
          }
        }
        if (req.download_demo) {
          port.diablo_demo_ready = true;
          port.ready_to_play = true;
          port.readiness_tier = "demo_ready";
          port.status_label = "免费试玩版就绪 · 可直玩";
          const sa = port.assets.find((a) => a.id === "spawn-mpq");
          if (sa) {
            sa.present = true;
            sa.size_bytes = 25_448_219;
            sa.detail = "免费试玩版已就绪，可直接体验手柄操作与宽屏画面";
          }
        } else {
          port.readiness_tier = "needs_assets";
          port.status_label = "外壳已装 · 待导入素材或下试玩";
        }
        port.preset_applied = true;
      } else {
        port.runtime_variant = req.variant ?? "cn";
        port.runtime_version = port.runtime_variant === "cn" ? "9.2.3-cn-rc2" : "9.3.2";
        port.chinese_ready = port.runtime_variant === "cn";
      }
    }
    mockProgress = {
      active: false,
      port_id: req.port_id,
      stage: "done",
      source_label: "GitCode 国内镜像",
      downloaded_bytes: 14_158_328,
      total_bytes: 14_158_328,
      percent: 100,
      message: "预览模式：已完成开源外壳与中文包安装",
      error: null,
    };
    return structuredClone(mockProgress);
  }
  return invoke<NativePortInstallProgress>("start_native_port_install", { req });
}

export async function getNativePortInstallProgress(): Promise<NativePortInstallProgress> {
  if (!isTauriRuntime()) {
    return structuredClone(mockProgress);
  }
  return invoke<NativePortInstallProgress>("get_native_port_install_progress");
}

export async function cancelNativePortInstall(): Promise<NativePortActionResult> {
  if (!isTauriRuntime()) {
    mockProgress.active = false;
    mockProgress.stage = "cancelled";
    return { ok: true, message: "预览模式：已取消" };
  }
  return invoke<NativePortActionResult>("cancel_native_port_install");
}

export async function pickNativePortAssetFiles(portId: string): Promise<string[]> {
  if (!isTauriRuntime()) {
    return portId === "soh-oot"
      ? ["/home/deck/Downloads/Zelda_OoT_NTSC_1.0.z64"]
      : ["/home/deck/Downloads/DIABDAT.MPQ"];
  }
  return invoke<string[]>("pick_native_port_asset_files", { portId });
}

export async function validateSohRom(romPath: string): Promise<NativePortRomCheck> {
  if (!isTauriRuntime()) {
    return {
      path: romPath,
      file_name: romPath.split("/").pop() ?? romPath,
      valid: true,
      sha1: "ad69c91157f6705e8ab06c79fe08aad47bb57ba7",
      byte_order: "z64",
      matched_version: "NTSC 1.0 (US)",
      is_ntsc_us: true,
      size_bytes: 33_554_432,
      message: "校验通过：NTSC 1.0 (US)（SHA-1 匹配官方清单，完美兼容简体中文分支与原版）",
    };
  }
  return invoke<NativePortRomCheck>("validate_soh_rom", { romPath });
}

export async function importNativePortAssets(
  portId: string,
  paths: string[],
): Promise<NativePortImportResult> {
  if (!isTauriRuntime()) {
    return {
      port_id: portId,
      imported_files: paths.map((p) => p.split("/").pop() ?? p),
      skipped_files: [],
      rom_check: null,
      message: `预览模式：已校验并导入 ${paths.length} 个素材文件`,
    };
  }
  return invoke<NativePortImportResult>("import_native_port_assets", { portId, paths });
}

export async function applyNativePortPreset(portId: string): Promise<NativePortActionResult> {
  if (!isTauriRuntime()) {
    const port = mockOverview.ports.find((p) => p.port_id === portId);
    if (port) port.preset_applied = true;
    return { ok: true, message: "预览模式：已应用 Steam Deck 黄金预设" };
  }
  return invoke<NativePortActionResult>("apply_native_port_preset", { portId });
}

export async function syncNativePortSteamShortcut(
  portId: string,
  accountId: string | null,
  restartSteam: boolean,
): Promise<NativePortShortcutSyncResult> {
  if (!isTauriRuntime()) {
    const port = mockOverview.ports.find((p) => p.port_id === portId);
    if (port) {
      port.steam_shortcut_present = true;
      port.steam_shortcut_appid = 2500112233;
      port.steam_artwork_synced = true;
    }
    return {
      port_id: portId,
      appid_u32: 2500112233,
      rungameid: 10737898611752960000,
      steam_uri: "steam://rungameid/10737898611752960000",
      artwork_files_written: 4,
      steam_restarted: restartSteam,
      message: "预览模式：已写入 Steam 游戏模式并同步 4 张离线高清封面",
    };
  }
  return invoke<NativePortShortcutSyncResult>("sync_native_port_steam_shortcut", {
    portId,
    accountId,
    restartSteam,
  });
}

export async function removeNativePortSteamShortcut(
  portId: string,
  accountId: string | null,
  restartSteam: boolean,
): Promise<NativePortActionResult> {
  if (!isTauriRuntime()) {
    const port = mockOverview.ports.find((p) => p.port_id === portId);
    if (port) {
      port.steam_shortcut_present = false;
      port.steam_shortcut_appid = null;
      port.steam_artwork_synced = false;
    }
    return { ok: true, message: "预览模式：已移除 Steam 快捷方式与封面（素材与存档保留）" };
  }
  return invoke<NativePortActionResult>("remove_native_port_steam_shortcut", {
    portId,
    accountId,
    restartSteam,
  });
}

export async function launchNativePortDesktop(portId: string): Promise<NativePortActionResult> {
  if (!isTauriRuntime()) {
    return { ok: true, message: `预览模式：已拉起 ${portId} 原生 Linux 窗口` };
  }
  return invoke<NativePortActionResult>("launch_native_port_desktop", { portId });
}

export async function repairNativePortRuntime(portId: string): Promise<NativePortActionResult> {
  if (!isTauriRuntime()) {
    return { ok: true, message: "预览模式：已修复可执行权限与启动脚本" };
  }
  return invoke<NativePortActionResult>("repair_native_port_runtime", { portId });
}

export async function backupNativePortSaves(portId: string): Promise<NativePortBackupResult> {
  if (!isTauriRuntime()) {
    return {
      port_id: portId,
      backup_path: `/home/deck/Games/NativePorts/${portId}-saves.zip`,
      file_count: 2,
      size_bytes: 131_072,
      message: "预览模式：已备份 2 个存档文件至 backups/",
    };
  }
  return invoke<NativePortBackupResult>("backup_native_port_saves", { portId });
}

export async function openNativePortFolder(portId: string, kind: string): Promise<string> {
  if (!isTauriRuntime()) {
    return `/home/deck/Games/NativePorts/${portId}/${kind}`;
  }
  return invoke<string>("open_native_port_folder", { portId, kind });
}
