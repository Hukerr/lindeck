import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  ApplyUpdateResult,
  AuditEntry,
  BentoShortcut,
  CleanupResult,
  ConfigExport,
  DbStats,
  DesktopShortcutResult,
  DesktopShortcutStatus,
  DualIpReport,
  FileEntry,
  FileFinderBootstrap,
  FileSearchRequest,
  FileSearchResponse,
  InhibitStatus,
  NetworkSnapshot,
  OverviewSnapshot,
  PingSample,
  RuntimeBootstrap,
  SpeedtestResult,
  SshStatus,
  StorageOverviewPayload,
  TraceHop,
  UpdateCheckReport,
} from "./types";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

// ==================== Preview-Mode State (RFC 5737 & Generic SteamOS Fixtures) ====================

let mockSettings: AppSettings = {
  theme: "dark",
  dark_tint: "dusk",
  minimize_to_tray_on_close: true,
  overview_refresh_ms: 2000,
  preferred_speedtest_node: "cloudflare",
  ping_target: "1.1.1.1",
  update_source_pref: "auto",
  gitcode_repo: "alltogether/lindeck",
  gitcode_token: "",
};

let mockSsh: SshStatus = {
  unit_name: "sshd.service",
  active: true,
  enabled: true,
  available: true,
  detail: "active",
};

let mockInhibit: InhibitStatus = {
  active: false,
  since: null,
  reason: "",
  pid: null,
};

let mockShortcuts: BentoShortcut[] = [
  {
    id: "sc-1",
    title: "Steam 库目录",
    subtitle: "浏览内置盘 Steamapps 与前缀",
    kind: "directory",
    target: "~/.local/share/Steam",
    icon: "gamepad",
    sort_order: 10,
    created_at: new Date(Date.now() - 86400_000).toISOString(),
  },
  {
    id: "sc-2",
    title: "microSD 卡",
    subtitle: "进入 /run/media/mmcblk0p1",
    kind: "directory",
    target: "/run/media/mmcblk0p1",
    icon: "hard-drive",
    sort_order: 20,
    created_at: new Date(Date.now() - 86000_000).toISOString(),
  },
  {
    id: "sc-3",
    title: "Konsole 终端",
    subtitle: "打开 KDE 系统终端",
    kind: "desktop",
    target: "org.kde.konsole.desktop",
    icon: "terminal",
    sort_order: 30,
    created_at: new Date(Date.now() - 85000_000).toISOString(),
  },
  {
    id: "sc-4",
    title: "下载目录",
    subtitle: "管理 AppImage 与工具脚本",
    kind: "directory",
    target: "~/Downloads",
    icon: "download",
    sort_order: 40,
    created_at: new Date(Date.now() - 84000_000).toISOString(),
  },
];

let mockAudit: AuditEntry[] = [
  {
    id: 3,
    timestamp: new Date(Date.now() - 600_000).toISOString(),
    category: "steam",
    action: "clean_compatdata",
    target: "已卸载游戏 (AppID 2050650)",
    detail: "/home/deck/.local/share/Steam/steamapps/compatdata/2050650",
    freed_bytes: 1_840_000_000,
    status: "ok",
  },
  {
    id: 2,
    timestamp: new Date(Date.now() - 2_400_000).toISOString(),
    category: "system",
    action: "sshd_enable",
    target: "sshd.service",
    detail: "SSH service active=true, enabled=true",
    freed_bytes: 0,
    status: "ok",
  },
  {
    id: 1,
    timestamp: new Date(Date.now() - 5_400_000).toISOString(),
    category: "cache",
    action: "clean_user_cache",
    target: "Mesa 着色器缓存",
    detail: "/home/deck/.cache/mesa_shader_cache",
    freed_bytes: 412_000_000,
    status: "ok",
  },
];

let mockStorage: StorageOverviewPayload = {
  mounts: [
    {
      device: "/dev/nvme0n1p8",
      mount_point: "/home",
      fs_type: "ext4",
      kind: "home",
      label: "主目录分区 (/home)",
      total_bytes: 472_000_000_000,
      used_bytes: 318_400_000_000,
      available_bytes: 153_600_000_000,
      usage_pct: 67.5,
      read_only: false,
    },
    {
      device: "/dev/mmcblk0p1",
      mount_point: "/run/media/mmcblk0p1",
      fs_type: "ext4",
      kind: "microsd",
      label: "microSD / 外置卡 (mmcblk0p1)",
      total_bytes: 511_000_000_000,
      used_bytes: 389_200_000_000,
      available_bytes: 121_800_000_000,
      usage_pct: 76.2,
      read_only: false,
    },
    {
      device: "/dev/nvme0n1p5",
      mount_point: "/",
      fs_type: "btrfs",
      kind: "root",
      label: "系统根分区 (/)",
      total_bytes: 5_368_709_120,
      used_bytes: 3_650_000_000,
      available_bytes: 1_718_709_120,
      usage_pct: 68.0,
      read_only: true,
    },
  ],
  block_devices: [
    {
      name: "nvme0n1",
      model: "KIOXIA BG5 512GB NVMe",
      size_bytes: 512_110_190_592,
      transport: "nvme",
      removable: false,
      rotational: false,
      media_kind: "nvme",
      mount_points: ["/", "/home"],
    },
    {
      name: "mmcblk0",
      model: "SanDisk Extreme 512GB A2",
      size_bytes: 511_800_000_000,
      transport: "mmc",
      removable: true,
      rotational: false,
      media_kind: "microsd",
      mount_points: ["/run/media/mmcblk0p1"],
    },
  ],
  steam_scan: {
    libraries: [
      {
        path: "/home/deck/.local/share/Steam",
        is_removable: false,
        installed_games: 11,
        shadercache_bytes: 6_820_000_000,
        compatdata_bytes: 9_450_000_000,
      },
      {
        path: "/run/media/mmcblk0p1",
        is_removable: true,
        installed_games: 19,
        shadercache_bytes: 3_410_000_000,
        compatdata_bytes: 2_180_000_000,
      },
    ],
    entries: [
      {
        appid: 1091500,
        game_name: "已卸载游戏 (AppID 1091500)",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        installed: false,
        protected_runtime: false,
        is_orphaned_compatdata: true,
        shadercache_bytes: 1_240_000_000,
        shadercache_path: "/home/deck/.local/share/Steam/steamapps/shadercache/1091500",
        compatdata_bytes: 2_680_000_000,
        compatdata_path: "/home/deck/.local/share/Steam/steamapps/compatdata/1091500",
        total_bytes: 3_920_000_000,
      },
      {
        appid: 1174180,
        game_name: "已卸载游戏 (AppID 1174180)",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        installed: false,
        protected_runtime: false,
        is_orphaned_compatdata: true,
        shadercache_bytes: 890_000_000,
        shadercache_path: "/home/deck/.local/share/Steam/steamapps/shadercache/1174180",
        compatdata_bytes: 1_520_000_000,
        compatdata_path: "/home/deck/.local/share/Steam/steamapps/compatdata/1174180",
        total_bytes: 2_410_000_000,
      },
      {
        appid: 1245620,
        game_name: "ELDEN RING",
        library_path: "/run/media/mmcblk0p1",
        is_removable_lib: true,
        installed: true,
        protected_runtime: false,
        is_orphaned_compatdata: false,
        shadercache_bytes: 2_150_000_000,
        shadercache_path: "/run/media/mmcblk0p1/steamapps/shadercache/1245620",
        compatdata_bytes: 610_000_000,
        compatdata_path: "/run/media/mmcblk0p1/steamapps/compatdata/1245620",
        total_bytes: 2_760_000_000,
      },
      {
        appid: 2358720,
        game_name: "Black Myth: Wukong",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        installed: true,
        protected_runtime: false,
        is_orphaned_compatdata: false,
        shadercache_bytes: 1_960_000_000,
        shadercache_path: "/home/deck/.local/share/Steam/steamapps/shadercache/2358720",
        compatdata_bytes: 480_000_000,
        compatdata_path: "/home/deck/.local/share/Steam/steamapps/compatdata/2358720",
        total_bytes: 2_440_000_000,
      },
      {
        appid: 1493710,
        game_name: "Proton Experimental",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        installed: true,
        protected_runtime: true,
        is_orphaned_compatdata: false,
        shadercache_bytes: 0,
        shadercache_path: null,
        compatdata_bytes: 320_000_000,
        compatdata_path: "/home/deck/.local/share/Steam/steamapps/compatdata/1493710",
        total_bytes: 320_000_000,
      },
    ],
    cache_items: [
      {
        id: "user_cache:mesa_shader_cache_db",
        label: "Mesa 着色器数据库",
        category: "user_cache",
        path: "/home/deck/.cache/mesa_shader_cache_db",
        size_bytes: 642_000_000,
        description: "Mesa 单文件着色器缓存库（SteamOS 3.5+ 默认启用）",
      },
      {
        id: "user_cache:thumbnails",
        label: "KDE 缩略图缓存",
        category: "user_cache",
        path: "/home/deck/.cache/thumbnails",
        size_bytes: 128_000_000,
        description: "Dolphin 文件管理器生成的图片与视频缩略图",
      },
      {
        id: "flatpak_cache:org.mozilla.firefox",
        label: "Flatpak · org.mozilla.firefox",
        category: "flatpak_cache",
        path: "/home/deck/.var/app/org.mozilla.firefox/cache",
        size_bytes: 386_000_000,
        description: "Flatpak 应用运行缓存，不影响用户配置与存档",
      },
    ],
    installed_games: [
      {
        appid: 1086940,
        game_name: "Baldur's Gate 3",
        library_path: "/run/media/mmcblk0p1",
        is_removable_lib: true,
        install_dir_path: "/run/media/mmcblk0p1/steamapps/common/Baldurs Gate 3",
        game_bytes: 142_400_000_000,
        shadercache_bytes: 0,
        compatdata_bytes: 0,
        total_bytes: 142_400_000_000,
      },
      {
        appid: 2358720,
        game_name: "Black Myth: Wukong",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
        game_bytes: 128_500_000_000,
        shadercache_bytes: 1_960_000_000,
        compatdata_bytes: 480_000_000,
        total_bytes: 130_940_000_000,
      },
      {
        appid: 1245620,
        game_name: "ELDEN RING",
        library_path: "/run/media/mmcblk0p1",
        is_removable_lib: true,
        install_dir_path: "/run/media/mmcblk0p1/steamapps/common/ELDEN RING",
        game_bytes: 68_543_210_000,
        shadercache_bytes: 2_150_000_000,
        compatdata_bytes: 610_000_000,
        total_bytes: 71_303_210_000,
      },
      {
        appid: 1593500,
        game_name: "God of War",
        library_path: "/run/media/mmcblk0p1",
        is_removable_lib: true,
        install_dir_path: "/run/media/mmcblk0p1/steamapps/common/GodOfWar",
        game_bytes: 69_800_000_000,
        shadercache_bytes: 0,
        compatdata_bytes: 0,
        total_bytes: 69_800_000_000,
      },
      {
        appid: 582010,
        game_name: "Monster Hunter: World",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/Monster Hunter World",
        game_bytes: 54_200_000_000,
        shadercache_bytes: 0,
        compatdata_bytes: 0,
        total_bytes: 54_200_000_000,
      },
      {
        appid: 1145350,
        game_name: "Hades II",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/Hades II",
        game_bytes: 12_600_000_000,
        shadercache_bytes: 0,
        compatdata_bytes: 0,
        total_bytes: 12_600_000_000,
      },
      {
        appid: 1868140,
        game_name: "DAVE THE DIVER",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/Dave the Diver",
        game_bytes: 4_900_000_000,
        shadercache_bytes: 0,
        compatdata_bytes: 0,
        total_bytes: 4_900_000_000,
      },
    ],
    total_games_bytes: 480_943_210_000,
    total_shadercache_bytes: 6_240_000_000,
    total_compatdata_bytes: 5_610_000_000,
    orphaned_compatdata_bytes: 4_200_000_000,
    orphaned_compatdata_count: 2,
    total_user_cache_bytes: 1_156_000_000,
  },
};

function pushMockAudit(
  category: string,
  action: string,
  target: string,
  detail: string,
  freed_bytes = 0,
  status = "ok",
) {
  const nextId = (mockAudit[0]?.id ?? 0) + 1;
  mockAudit = [
    {
      id: nextId,
      timestamp: new Date().toISOString(),
      category,
      action,
      target,
      detail,
      freed_bytes,
      status,
    },
    ...mockAudit,
  ];
}

// ==================== Unified API Methods ====================

export async function getBootstrap(): Promise<RuntimeBootstrap> {
  if (isTauriRuntime()) return invoke("get_bootstrap");
  return {
    env: {
      os_name: "SteamOS",
      os_version: "3.6.20",
      is_steamos: true,
      kernel_version: "6.5.0-valve22-1-neptune-65",
      arch: "x86_64",
      session_mode: "desktop",
      desktop_env: "KDE Plasma",
      is_wayland: false,
      is_appimage: true,
      data_dir: "/home/deck/.local/share/lindeck",
      home_dir: "/home/deck",
      platform: "linux",
    },
    settings: { ...mockSettings },
    tray_available: true,
    app_version: "0.9.10",
  };
}

export async function getOverviewSnapshot(): Promise<OverviewSnapshot> {
  if (isTauriRuntime()) return invoke("get_overview_snapshot");
  const jitter = (Math.sin(Date.now() / 1600) + 1) * 4.2;
  return {
    cpu: {
      model: "AMD Custom APU 0932 (Van Gogh · Steam Deck OLED)",
      cores: 8,
      usage_pct: Number((22.4 + jitter).toFixed(1)),
      load_1m: 0.74,
      load_5m: 0.62,
      load_15m: 0.51,
      uptime_secs: 18420,
    },
    memory: {
      total_bytes: 15_700_000_000,
      available_bytes: 9_850_000_000,
      used_bytes: 5_850_000_000,
      usage_pct: 37.3,
      swap_total_bytes: 1_073_741_824,
      swap_used_bytes: 112_000_000,
    },
    hwmon: {
      apu_temp_c: Number((51.4 + jitter * 0.4).toFixed(1)),
      cpu_temp_c: Number((50.8 + jitter * 0.4).toFixed(1)),
      gpu_temp_c: Number((48.2 + jitter * 0.3).toFixed(1)),
      fan_rpm: Math.round(2480 + jitter * 45),
      apu_power_w: Number((8.6 + jitter * 0.25).toFixed(1)),
      sensors: [
        { chip: "galileo", label: "APU", kind: "temp", value: 51.4, unit: "°C" },
        { chip: "amdgpu", label: "edge", kind: "temp", value: 48.2, unit: "°C" },
        { chip: "galileo", label: "fan1", kind: "fan", value: 2480, unit: "RPM" },
        { chip: "amdgpu", label: "PPT avg", kind: "power", value: 8.6, unit: "W" },
      ],
    },
    battery: {
      present: true,
      name: "BAT1",
      status: "Discharging",
      capacity_pct: 84,
      health_pct: 97.4,
      power_now_w: 10.8,
      energy_now_wh: 40.9,
      energy_full_wh: 48.7,
      energy_design_wh: 50.0,
      cycle_count: null,
      charge_limit_pct: 80,
    },
    mounts: mockStorage.mounts,
  };
}

export async function getSshStatus(): Promise<SshStatus> {
  if (isTauriRuntime()) return invoke("get_ssh_status");
  return { ...mockSsh };
}

export async function toggleSsh(enable: boolean): Promise<SshStatus> {
  if (isTauriRuntime()) return invoke("toggle_ssh", { enable });
  mockSsh = {
    ...mockSsh,
    active: enable,
    enabled: enable,
    detail: enable ? "active" : "inactive",
  };
  pushMockAudit(
    "system",
    enable ? "sshd_enable" : "sshd_disable",
    "sshd.service",
    `SSH service active=${enable}, enabled=${enable}`,
  );
  return { ...mockSsh };
}

export async function getInhibitStatus(): Promise<InhibitStatus> {
  if (isTauriRuntime()) return invoke("get_inhibit_status");
  return { ...mockInhibit };
}

export async function toggleInhibit(
  enable: boolean,
  reason?: string,
): Promise<InhibitStatus> {
  if (isTauriRuntime()) return invoke("toggle_inhibit", { enable, reason });
  mockInhibit = enable
    ? {
        active: true,
        since: new Date().toISOString(),
        reason: reason || "LinDeck temporary keep-awake",
        pid: 4821,
      }
    : { active: false, since: null, reason: "", pid: null };
  pushMockAudit(
    "system",
    enable ? "inhibit_start" : "inhibit_stop",
    "systemd-inhibit",
    enable ? "Temporary keep-awake active" : "Temporary keep-awake released",
  );
  return { ...mockInhibit };
}

export async function listBentoShortcuts(): Promise<BentoShortcut[]> {
  if (isTauriRuntime()) return invoke("list_bento_shortcuts");
  return [...mockShortcuts];
}

export async function saveBentoShortcut(shortcut: BentoShortcut): Promise<BentoShortcut> {
  if (isTauriRuntime()) return invoke("save_bento_shortcut", { shortcut });
  const item = {
    ...shortcut,
    id: shortcut.id || `sc-${Date.now()}`,
    created_at: shortcut.created_at || new Date().toISOString(),
  };
  const idx = mockShortcuts.findIndex((s) => s.id === item.id);
  if (idx >= 0) mockShortcuts[idx] = item;
  else mockShortcuts = [...mockShortcuts, item];
  pushMockAudit("bento", "shortcut_save", item.title, `[${item.kind}] ${item.target}`);
  return item;
}

export async function deleteBentoShortcut(id: string): Promise<boolean> {
  if (isTauriRuntime()) return invoke("delete_bento_shortcut", { id });
  mockShortcuts = mockShortcuts.filter((s) => s.id !== id);
  pushMockAudit("bento", "shortcut_delete", id, "Removed Bento shortcut");
  return true;
}

export async function launchShortcut(
  kind: string,
  target: string,
  title: string,
): Promise<string> {
  if (isTauriRuntime()) return invoke("launch_shortcut", { kind, target, title });
  pushMockAudit("bento", "shortcut_launch", title, `Opened ${target}`);
  return `预览模式：已模拟启动 ${title} (${target})`;
}

export async function scanStorageOverview(): Promise<StorageOverviewPayload> {
  if (isTauriRuntime()) return invoke("scan_storage_overview");
  return JSON.parse(JSON.stringify(mockStorage));
}

export async function cleanSteamEntry(
  targetPath: string,
  kind: "shadercache" | "compatdata",
  gameName: string,
): Promise<CleanupResult> {
  if (isTauriRuntime()) {
    return invoke("clean_steam_entry", {
      targetPath,
      kind,
      gameName,
    });
  }
  let freed = 0;
  let cleanedAppId: number | null = null;
  mockStorage.steam_scan.entries = mockStorage.steam_scan.entries
    .map((e) => {
      if (kind === "shadercache" && e.shadercache_path === targetPath) {
        freed = e.shadercache_bytes;
        cleanedAppId = e.appid;
        return {
          ...e,
          shadercache_bytes: 0,
          shadercache_path: null,
          total_bytes: e.compatdata_bytes,
        };
      }
      if (kind === "compatdata" && e.compatdata_path === targetPath) {
        freed = e.compatdata_bytes;
        cleanedAppId = e.appid;
        return {
          ...e,
          compatdata_bytes: 0,
          compatdata_path: null,
          is_orphaned_compatdata: false,
          total_bytes: e.shadercache_bytes,
        };
      }
      return e;
    })
    .filter((e) => e.total_bytes > 0);

  if (cleanedAppId !== null && Array.isArray(mockStorage.steam_scan.installed_games)) {
    mockStorage.steam_scan.installed_games = mockStorage.steam_scan.installed_games
      .map((g) => {
        if (g.appid !== cleanedAppId) return g;
        const nextShader = kind === "shadercache" ? 0 : g.shadercache_bytes;
        const nextCompat = kind === "compatdata" ? 0 : g.compatdata_bytes;
        return {
          ...g,
          shadercache_bytes: nextShader,
          compatdata_bytes: nextCompat,
          total_bytes: g.game_bytes + nextShader + nextCompat,
        };
      })
      .sort((a, b) => b.total_bytes - a.total_bytes);
  }

  mockStorage.steam_scan.total_shadercache_bytes = mockStorage.steam_scan.entries.reduce(
    (acc, x) => acc + x.shadercache_bytes,
    0,
  );
  mockStorage.steam_scan.total_compatdata_bytes = mockStorage.steam_scan.entries.reduce(
    (acc, x) => acc + x.compatdata_bytes,
    0,
  );
  mockStorage.steam_scan.orphaned_compatdata_bytes = mockStorage.steam_scan.entries
    .filter((x) => x.is_orphaned_compatdata)
    .reduce((acc, x) => acc + x.compatdata_bytes, 0);
  mockStorage.steam_scan.orphaned_compatdata_count = mockStorage.steam_scan.entries.filter(
    (x) => x.is_orphaned_compatdata,
  ).length;

  pushMockAudit("steam", `clean_${kind}`, gameName, targetPath, freed);
  return { target_path: targetPath, freed_bytes: freed, kind, label: gameName };
}

export async function cleanUserCacheEntry(
  targetPath: string,
  label: string,
): Promise<CleanupResult> {
  if (isTauriRuntime()) {
    return invoke("clean_user_cache_entry", { targetPath, label });
  }
  const found = mockStorage.steam_scan.cache_items.find((c) => c.path === targetPath);
  const freed = found?.size_bytes ?? 0;
  mockStorage.steam_scan.cache_items = mockStorage.steam_scan.cache_items.filter(
    (c) => c.path !== targetPath,
  );
  mockStorage.steam_scan.total_user_cache_bytes = mockStorage.steam_scan.cache_items.reduce(
    (acc, c) => acc + c.size_bytes,
    0,
  );
  pushMockAudit("cache", "clean_user_cache", label, targetPath, freed);
  return { target_path: targetPath, freed_bytes: freed, kind: "cache", label };
}

export async function probeDualIp(): Promise<DualIpReport> {
  if (isTauriRuntime()) return invoke("probe_dual_ip");
  return {
    cn_direct: {
      channel: "cn_direct",
      ok: true,
      ip: "203.0.113.42",
      country: "中国",
      region: "上海",
      city: "上海",
      isp: "中国电信",
      provider: "ipip.net",
      latency_ms: 28,
      error: null,
    },
    global_proxy: {
      channel: "global_proxy",
      ok: true,
      ip: "198.51.100.88",
      country: "Japan",
      region: "Tokyo",
      city: "Tokyo",
      isp: "Cloudflare / TUN",
      provider: "ip.sb",
      latency_ms: 74,
      error: null,
    },
    overlay: {
      split_active: true,
      tunnel_interfaces: ["tun0", "tailscale0"],
      proxy_processes: ["mihomo", "tailscaled"],
      env_proxies: [],
      summary: "TUN 分流活跃 (tun0, tailscale0 · mihomo, tailscaled)",
    },
    is_split_routed: true,
  };
}

export async function getNetworkSnapshot(): Promise<NetworkSnapshot> {
  if (isTauriRuntime()) return invoke("get_network_snapshot");
  return {
    interfaces: [
      {
        name: "wlan0",
        kind: "wifi",
        state: "connected",
        connection: "HomeWiFi-6E",
        ipv4: "192.0.2.24/24",
        gateway: "192.0.2.1",
        dns: ["223.5.5.5", "119.29.29.29"],
        is_tunnel: false,
      },
      {
        name: "tun0",
        kind: "tun",
        state: "connected",
        connection: "mihomo-tun",
        ipv4: "198.18.0.1/16",
        gateway: "",
        dns: ["198.18.0.2"],
        is_tunnel: true,
      },
      {
        name: "tailscale0",
        kind: "tun",
        state: "connected",
        connection: "tailscale",
        ipv4: "100.64.0.12/32",
        gateway: "",
        dns: [],
        is_tunnel: true,
      },
    ],
    dns_servers: ["223.5.5.5", "1.1.1.1"],
    listening_ports: [
      { proto: "tcp", local_addr: "0.0.0.0", port: 22, process: "sshd", pid: 814, is_loopback: false },
      { proto: "tcp", local_addr: "127.0.0.1", port: 7890, process: "mihomo", pid: 1410, is_loopback: true },
      { proto: "tcp", local_addr: "0.0.0.0", port: 27036, process: "steam", pid: 2104, is_loopback: false },
      { proto: "udp", local_addr: "127.0.0.53", port: 53, process: "systemd-resolved", pid: 412, is_loopback: true },
    ],
    overlay: {
      split_active: true,
      tunnel_interfaces: ["tun0", "tailscale0"],
      proxy_processes: ["mihomo", "tailscaled"],
      env_proxies: [],
      summary: "TUN 分流活跃 (tun0, tailscale0 · mihomo, tailscaled)",
    },
  };
}

export async function pingOnce(host: string, seq: number): Promise<PingSample> {
  if (isTauriRuntime()) return invoke("ping_once", { host, seq });
  const base = host.includes("223.5") ? 14 : 38;
  const rtt = Number((base + Math.sin(seq * 0.9) * 5.2 + (seq % 4 === 0 ? 7.4 : 1.1)).toFixed(1));
  return {
    seq,
    target: host,
    ok: true,
    responder_ip: host,
    rtt_ms: rtt,
    ttl: 56,
    error: null,
  };
}

export async function ttlTraceroute(host: string, maxHops = 14): Promise<TraceHop[]> {
  if (isTauriRuntime()) return invoke("ttl_traceroute", { host, maxHops });
  return [
    { ttl: 1, ip: "192.0.2.1", rtt_ms: 1.4, reached: false, timeout: false },
    { ttl: 2, ip: "198.18.0.1", rtt_ms: 4.8, reached: false, timeout: false },
    { ttl: 3, ip: "203.0.113.1", rtt_ms: 16.2, reached: false, timeout: false },
    { ttl: 4, ip: null, rtt_ms: null, reached: false, timeout: true },
    { ttl: 5, ip: "198.51.100.25", rtt_ms: 34.7, reached: false, timeout: false },
    { ttl: 6, ip: host, rtt_ms: 39.2, reached: true, timeout: false },
  ];
}

export async function speedtestHttps(nodeId: string): Promise<SpeedtestResult> {
  if (isTauriRuntime()) return invoke("speedtest_https", { nodeId });
  await new Promise((r) => setTimeout(r, 450));
  const res: SpeedtestResult = {
    node_id: nodeId,
    node_label:
      nodeId === "cloudflare_lite"
        ? "Cloudflare Lite (4 MB × 4)"
        : "Cloudflare Global (10 MB × 4)",
    streams: 4,
    total_bytes: nodeId === "cloudflare_lite" ? 16_777_216 : 41_943_040,
    elapsed_ms: 1420,
    mbps: 236.4,
    mb_per_sec: 28.2,
    stream_mbps: [61.2, 58.9, 59.4, 56.9],
  };
  pushMockAudit(
    "network",
    "speedtest_https",
    res.node_label,
    `${res.mbps} Mbps (${res.mb_per_sec} MB/s, 4 streams, zero-disk)`,
  );
  return res;
}

export async function listAuditLogs(
  category?: string,
  limit = 200,
): Promise<AuditEntry[]> {
  if (isTauriRuntime()) return invoke("list_audit_logs", { category, limit });
  if (!category || category === "all") return [...mockAudit];
  return mockAudit.filter((a) => a.category === category);
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  if (isTauriRuntime()) return invoke("save_settings", { settings });
  mockSettings = { ...settings };
  pushMockAudit(
    "settings",
    "settings_update",
    "app_settings",
    `theme=${settings.theme}, tint=${settings.dark_tint}, minimize_to_tray=${settings.minimize_to_tray_on_close}`,
  );
  return { ...mockSettings };
}

export async function getDbStats(): Promise<DbStats> {
  if (isTauriRuntime()) return invoke("get_db_stats");
  return {
    db_path: "/home/deck/.local/share/lindeck/lindeck.db",
    db_size_bytes: 98_304,
    journal_mode: "wal",
    audit_count: mockAudit.length,
    shortcut_count: mockShortcuts.length,
    total_freed_bytes: mockAudit.reduce((acc, x) => acc + x.freed_bytes, 0),
  };
}

export async function exportConfigJson(): Promise<string> {
  if (isTauriRuntime()) return invoke("export_config_json");
  const payload: ConfigExport = {
    schema_version: 1,
    exported_at: new Date().toISOString(),
    settings: mockSettings,
    bento_shortcuts: mockShortcuts,
  };
  return JSON.stringify(payload, null, 2);
}

export async function importConfigJson(jsonStr: string): Promise<ConfigExport> {
  if (isTauriRuntime()) return invoke("import_config_json", { jsonStr });
  const parsed = JSON.parse(jsonStr) as ConfigExport;
  mockSettings = { ...mockSettings, ...parsed.settings };
  if (Array.isArray(parsed.bento_shortcuts)) {
    mockShortcuts = parsed.bento_shortcuts;
  }
  pushMockAudit("settings", "config_import", "kv_store", "Imported JSON config");
  return {
    schema_version: 1,
    exported_at: new Date().toISOString(),
    settings: mockSettings,
    bento_shortcuts: mockShortcuts,
  };
}

let mockFilesCatalog: FileEntry[] = [
  {
    name: "LinDeck-0.4.0-x86_64.AppImage",
    path: "/home/deck/Downloads/LinDeck-0.4.0-x86_64.AppImage",
    parent_dir: "/home/deck/Downloads",
    is_dir: false,
    size_bytes: 82_400_000,
    modified_at: new Date(Date.now() - 300_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 300_000) / 1000),
    category: "appimage",
    extension: "appimage",
    location_badge: "下载",
    is_executable: false,
    needs_chmod_x: true,
  },
  {
    name: "ER0000.sl2",
    path: "/home/deck/.local/share/Steam/steamapps/compatdata/1245620/pfx/drive_c/users/steamuser/AppData/Roaming/EldenRing/ER0000.sl2",
    parent_dir: "/home/deck/.local/share/Steam/steamapps/compatdata/1245620/pfx/drive_c/users/steamuser/AppData/Roaming/EldenRing",
    is_dir: false,
    size_bytes: 28_672_000,
    modified_at: new Date(Date.now() - 1_800_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 1_800_000) / 1000),
    category: "save",
    extension: "sl2",
    location_badge: "Steam / 应用数据",
    is_executable: false,
    needs_chmod_x: false,
  },
  {
    name: "Wukong_Performance_Mod_v2.zip",
    path: "/home/deck/Downloads/Wukong_Performance_Mod_v2.zip",
    parent_dir: "/home/deck/Downloads",
    is_dir: false,
    size_bytes: 164_500_000,
    modified_at: new Date(Date.now() - 4_200_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 4_200_000) / 1000),
    category: "archive",
    extension: "zip",
    location_badge: "下载",
    is_executable: false,
    needs_chmod_x: false,
  },
  {
    name: "SteamDeck_HDR_Capture_01.png",
    path: "/home/deck/Pictures/SteamDeck_HDR_Capture_01.png",
    parent_dir: "/home/deck/Pictures",
    is_dir: false,
    size_bytes: 4_850_000,
    modified_at: new Date(Date.now() - 7_200_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 7_200_000) / 1000),
    category: "image",
    extension: "png",
    location_badge: "图片",
    is_executable: false,
    needs_chmod_x: false,
  },
  {
    name: "RetroDeck_ROM_Archive.7z",
    path: "/run/media/mmcblk0p1/Emulation/RetroDeck_ROM_Archive.7z",
    parent_dir: "/run/media/mmcblk0p1/Emulation",
    is_dir: false,
    size_bytes: 1_920_000_000,
    modified_at: new Date(Date.now() - 86_400_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 86_400_000) / 1000),
    category: "archive",
    extension: "7z",
    location_badge: "microSD / 外置盘",
    is_executable: false,
    needs_chmod_x: false,
  },
];

export async function getFileFinderBootstrap(): Promise<FileFinderBootstrap> {
  if (isTauriRuntime()) return invoke("get_file_finder_bootstrap");
  return {
    quick_places: [
      {
        id: "downloads",
        title: "下载目录",
        windows_hint: "相当于 Windows 的「下载」",
        path: "/home/deck/Downloads",
        icon: "downloads",
        exists: true,
        is_removable: false,
        subtitle: "浏览器下载的压缩包、Mod 与 AppImage",
      },
      {
        id: "desktop",
        title: "桌面",
        windows_hint: "相当于 Windows 的「桌面」",
        path: "/home/deck/Desktop",
        icon: "desktop",
        exists: true,
        is_removable: false,
        subtitle: "KDE 桌面上的图标与文件",
      },
      {
        id: "home",
        title: "用户主目录",
        windows_hint: "相当于 Windows 的「C:\\Users\\你」",
        path: "/home/deck",
        icon: "home",
        exists: true,
        is_removable: false,
        subtitle: "所有个人文件与配置的总根目录",
      },
      {
        id: "removable:0",
        title: "外置存储 · mmcblk0p1",
        windows_hint: "相当于 Windows 的「D 盘 / E 盘」",
        path: "/run/media/mmcblk0p1",
        icon: "microsd",
        exists: true,
        is_removable: true,
        subtitle: "microSD 卡或外接 U 盘 / 移动硬盘",
      },
      {
        id: "steam_common:0",
        title: "Steam 游戏目录 (内置盘)",
        windows_hint: "相当于 Steam\\steamapps\\common",
        path: "/home/deck/.local/share/Steam/steamapps/common",
        icon: "steam_common",
        exists: true,
        is_removable: false,
        subtitle: "已安装游戏本体文件夹，打 Mod / 替换补丁入口",
      },
      {
        id: "steam_screenshots",
        title: "Steam 游戏截图",
        windows_hint: "Steam 截图原始目录",
        path: "/home/deck/.local/share/Steam/userdata/100001/760/remote",
        icon: "screenshots",
        exists: true,
        is_removable: false,
        subtitle: "免翻 6 层隐藏目录，直达所有游戏截图",
      },
      {
        id: "flatpak_apps",
        title: "发现商店应用数据",
        windows_hint: "相当于 Windows 的「AppData」",
        path: "/home/deck/.var/app",
        icon: "flatpak",
        exists: true,
        is_removable: false,
        subtitle: "Discover 商店安装的软件配置与存档位置",
      },
      {
        id: "documents",
        title: "文档",
        windows_hint: "相当于 Windows 的「文档」",
        path: "/home/deck/Documents",
        icon: "documents",
        exists: true,
        is_removable: false,
        subtitle: "个人文档与部分原生游戏配置",
      },
    ],
    game_folders: [
      {
        appid: 2358720,
        game_name: "Black Myth: Wukong",
        library_path: "/home/deck/.local/share/Steam",
        is_removable_lib: false,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
        proton_drive_c_path:
          "/home/deck/.local/share/Steam/steamapps/compatdata/2358720/pfx/drive_c",
        proton_saves_path:
          "/home/deck/.local/share/Steam/steamapps/compatdata/2358720/pfx/drive_c/users/steamuser",
        size_on_disk: 128_500_000_000,
      },
      {
        appid: 1245620,
        game_name: "ELDEN RING",
        library_path: "/run/media/mmcblk0p1",
        is_removable_lib: true,
        install_path: "/run/media/mmcblk0p1/steamapps/common/ELDEN RING",
        proton_drive_c_path:
          "/run/media/mmcblk0p1/steamapps/compatdata/1245620/pfx/drive_c",
        proton_saves_path:
          "/run/media/mmcblk0p1/steamapps/compatdata/1245620/pfx/drive_c/users/steamuser",
        size_on_disk: 68_543_210_000,
      },
    ],
    recent_files: [...mockFilesCatalog],
  };
}

export async function searchFiles(request: FileSearchRequest): Promise<FileSearchResponse> {
  if (isTauriRuntime()) return invoke("search_files", { request });
  const q = request.query.trim().toLowerCase();
  const minBytes =
    request.category === "large"
      ? Math.max(100, request.min_size_mb) * 1024 * 1024
      : request.min_size_mb * 1024 * 1024;
  const items = mockFilesCatalog.filter((f) => {
    if (request.scope === "downloads" && !f.path.includes("/Downloads/")) return false;
    if (request.scope === "microsd" && !f.path.startsWith("/run/media/")) return false;
    if (request.scope === "steam" && !f.path.includes("/steamapps/")) return false;
    if (minBytes > 0 && f.size_bytes < minBytes) return false;
    if (
      request.category !== "all" &&
      request.category !== "large" &&
      f.category !== request.category
    ) {
      return false;
    }
    if (q && !f.name.toLowerCase().includes(q) && !f.path.toLowerCase().includes(q)) {
      return false;
    }
    return true;
  });
  return {
    items,
    scanned_entries: 4218,
    truncated: false,
    elapsed_ms: 14,
  };
}

export async function revealInFileManager(path: string): Promise<string> {
  if (isTauriRuntime()) return invoke("reveal_in_file_manager", { path });
  return `预览模式：已在 Dolphin 中定位并选中 ${path}`;
}

export async function openFileDefault(path: string): Promise<string> {
  if (isTauriRuntime()) return invoke("open_file_default", { path });
  return `预览模式：已调用默认程序打开 ${path}`;
}

export async function chmodAppimageExecutable(path: string, launch: boolean): Promise<string> {
  if (isTauriRuntime()) return invoke("chmod_appimage_executable", { path, launch });
  mockFilesCatalog = mockFilesCatalog.map((f) =>
    f.path === path ? { ...f, is_executable: true, needs_chmod_x: false } : f,
  );
  pushMockAudit(
    "files",
    launch ? "appimage_chmod_launch" : "appimage_chmod_x",
    path,
    launch ? "Granted u+x and launched AppImage" : "Granted u+x permission",
  );
  return launch ? `预览模式：已赋予执行权限并启动 ${path}` : `预览模式：已赋予执行权限 (u+x)`;
}

let mockSkippedVer: string | null = null;
let mockSnoozeUntil: number = 0;

let mockDesktopShortcut: DesktopShortcutStatus = {
  is_appimage: true,
  current_exec_path: "/home/deck/Applications/LinDeck.AppImage",
  desktop_file_path: "/home/deck/Desktop/LinDeck.desktop",
  menu_file_path: "/home/deck/.local/share/applications/lindeck.desktop",
  icon_file_path: "/home/deck/.local/share/icons/hicolor/128x128/apps/lindeck.png",
  desktop_exists: false,
  menu_exists: false,
  desktop_exec_matches: false,
};

export async function getDesktopShortcutStatus(): Promise<DesktopShortcutStatus> {
  if (isTauriRuntime()) return invoke("get_desktop_shortcut_status");
  return { ...mockDesktopShortcut };
}

export async function createLindeckDesktopShortcut(): Promise<DesktopShortcutResult> {
  if (isTauriRuntime()) return invoke("create_lindeck_desktop_shortcut");
  await new Promise((r) => setTimeout(r, 180));
  mockDesktopShortcut = {
    ...mockDesktopShortcut,
    desktop_exists: true,
    menu_exists: true,
    desktop_exec_matches: true,
  };
  const res: DesktopShortcutResult = {
    desktop_path: mockDesktopShortcut.desktop_file_path,
    menu_path: mockDesktopShortcut.menu_file_path,
    icon_path: mockDesktopShortcut.icon_file_path,
    exec_target: mockDesktopShortcut.current_exec_path,
    trusted_applied: true,
    message: "已创建 LinDeck 桌面快捷方式与开始菜单图标（已授予可执行权限与桌面信任）",
  };
  pushMockAudit(
    "system",
    "create_desktop_shortcut",
    "LinDeck.desktop",
    `${res.desktop_path} -> ${res.exec_target}`,
  );
  return res;
}

export async function removeLindeckDesktopShortcut(): Promise<boolean> {
  if (isTauriRuntime()) return invoke("remove_lindeck_desktop_shortcut");
  await new Promise((r) => setTimeout(r, 140));
  mockDesktopShortcut = {
    ...mockDesktopShortcut,
    desktop_exists: false,
    menu_exists: false,
    desktop_exec_matches: false,
  };
  pushMockAudit(
    "system",
    "remove_desktop_shortcut",
    "LinDeck.desktop",
    "Removed desktop shortcut and application menu entry",
  );
  return true;
}

export async function createAppDesktopShortcut(
  targetPath: string,
  displayName?: string | null,
): Promise<DesktopShortcutResult> {
  if (isTauriRuntime()) {
    return invoke("create_app_desktop_shortcut", {
      targetPath,
      displayName: displayName ?? null,
    });
  }
  await new Promise((r) => setTimeout(r, 160));
  const lower = targetPath.toLowerCase();
  if (!lower.endsWith(".appimage") && !lower.endsWith(".sh")) {
    throw new Error("仅支持为 .AppImage 或 .sh 文件创建桌面快捷方式");
  }
  const rawName = targetPath.split(/[\\/]/).pop() || "App";
  const cleanedName =
    displayName?.trim() ||
    rawName
      .replace(/\.(appimage|sh)$/i, "")
      .replace(/[-_](x86_64|amd64|linux).*$/i, "")
      .replace(/[-_]v?\d+(\.\d+)+$/i, "")
      .trim() ||
    "App";
  const desktopPath = `/home/deck/Desktop/${cleanedName}.desktop`;
  const res: DesktopShortcutResult = {
    desktop_path: desktopPath,
    menu_path: null,
    icon_path: null,
    exec_target: targetPath,
    trusted_applied: true,
    message: `已为「${cleanedName}」创建桌面快捷方式并授予执行权限`,
  };
  pushMockAudit(
    "files",
    "send_to_desktop_shortcut",
    cleanedName,
    `${desktopPath} -> ${targetPath}`,
  );
  return res;
}

export async function checkForUpdates(force = false): Promise<UpdateCheckReport | null> {
  if (isTauriRuntime()) return invoke("check_for_updates", { force });
  await new Promise((r) => setTimeout(r, 220));
  const latest = "0.9.10";
  const pref = mockSettings.update_source_pref;
  const pickGitCode = pref === "gitcode" || pref === "auto";
  const suppressed =
    mockSkippedVer === latest || (mockSnoozeUntil > 0 && Date.now() < mockSnoozeUntil);

  const releaseNotes = [
    `### LinDeck v${latest} 《血源诅咒》专区稳定性深度审计修复`,
    "• 供应链与回滚安全加固：云端定时任务按版本号自然排序并强制校验历史清单 Ed25519 签名，彻底杜绝自动降级并将签名续签与重建分离；重复安装或修复损坏运行器时完整保留上一健康回滚版本，补齐运行器切换失败后的全量事务回滚。",
    "• 存档与跨区恢复加固：升级前备份不再吞掉真实磁盘/I/O 错误或未挂载自定义目录异常；存档恢复改用目标存储同盘 SPRJ0005 目录级事务替换与失败回滚，杜绝新旧角色存档混合；外部兼容 ZIP 导档支持按当前游戏有效存档 ID 自动匹配与跨区确认。",
    "• 路径与诊断体验修正：完整对齐上游 bbport_launcher.py 的 extra_env / user_dir / BB_USER_DIR 优先级，统一备份与恢复 ZIP 安全上限与写后校验，收紧 Steam 快捷方式归属识别，修复动态体积展示、日志误报（balanced/.prx/.dcx/CSV）及上游启动器运行期并发写保护。",
  ].join("\n");

  return {
    current_version: "0.9.10",
    latest_version: latest,
    has_update: false,
    suppressed_by_user: suppressed,
    checked_at: new Date().toISOString(),
    overlay: {
      split_active: true,
      tunnel_interfaces: ["tun0"],
      proxy_processes: ["mihomo"],
      env_proxies: [],
      summary: "TUN 分流活跃 (tun0 · mihomo)",
    },
    source_pref: pref,
    selected_source: pickGitCode ? "gitcode" : "github",
    selected_label: pickGitCode ? "GitCode 国内源" : "GitHub 国际源",
    decision_reason: pickGitCode
      ? "检测到代理/TUN 分流，但国内直连 GitCode 延迟更低（38 ms vs GitHub 74 ms），智能择优选用 GitCode"
      : "已按偏好选用 GitHub 国际源（74 ms vs GitCode 38 ms）",
    release_notes: releaseNotes,
    html_url: pickGitCode
      ? "https://gitcode.com/alltogether/lindeck/releases"
      : "https://github.com/Hukerr/lindeck/releases/latest",
    appimage_name: `LinDeck-${latest}-x86_64.AppImage`,
    appimage_url: pickGitCode
      ? `https://gitcode.com/alltogether/lindeck/releases/download/v${latest}/LinDeck-${latest}-x86_64.AppImage`
      : `https://github.com/Hukerr/lindeck/releases/download/v${latest}/LinDeck-${latest}-x86_64.AppImage`,
    checksum_url: pickGitCode
      ? `https://gitcode.com/alltogether/lindeck/releases/download/v${latest}/SHA256SUMS.txt`
      : `https://github.com/Hukerr/lindeck/releases/download/v${latest}/SHA256SUMS.txt`,
    probes: [
      {
        source: "gitcode",
        label: "GitCode 国内源",
        ok: true,
        latency_ms: 38,
        version: latest,
        tag_name: `v${latest}`,
        release_notes: releaseNotes,
        published_at: new Date().toISOString(),
        html_url: "https://gitcode.com/alltogether/lindeck/releases",
        appimage_name: `LinDeck-${latest}-x86_64.AppImage`,
        appimage_url: `https://gitcode.com/alltogether/lindeck/releases/download/v${latest}/LinDeck-${latest}-x86_64.AppImage`,
        checksum_url: `https://gitcode.com/alltogether/lindeck/releases/download/v${latest}/SHA256SUMS.txt`,
        error: null,
      },
      {
        source: "github",
        label: "GitHub 国际源",
        ok: true,
        latency_ms: 74,
        version: latest,
        tag_name: `v${latest}`,
        release_notes: releaseNotes,
        published_at: new Date().toISOString(),
        html_url: "https://github.com/Hukerr/lindeck/releases/latest",
        appimage_name: `LinDeck-${latest}-x86_64.AppImage`,
        appimage_url: `https://github.com/Hukerr/lindeck/releases/download/v${latest}/LinDeck-${latest}-x86_64.AppImage`,
        checksum_url: `https://github.com/Hukerr/lindeck/releases/download/v${latest}/SHA256SUMS.txt`,
        error: null,
      },
    ],
    running_as_appimage: true,
    appimage_path: "/home/deck/Applications/LinDeck.AppImage",
  };
}

export async function snoozeUpdate(days = 3): Promise<string> {
  if (isTauriRuntime()) return invoke("snooze_update", { days });
  mockSnoozeUntil = Date.now() + days * 86400_000;
  return new Date(mockSnoozeUntil).toISOString();
}

export async function skipUpdateVersion(version: string): Promise<boolean> {
  if (isTauriRuntime()) return invoke("skip_update_version", { version });
  mockSkippedVer = version.replace(/^v/i, "");
  return true;
}

export async function applyUpdate(params: {
  source: string;
  newVersion: string;
  appimageName: string;
  appimageUrl: string;
  checksumUrl: string;
  restartNow: boolean;
}): Promise<ApplyUpdateResult> {
  if (isTauriRuntime()) return invoke("apply_update", params);
  await new Promise((r) => setTimeout(r, 500));
  const res: ApplyUpdateResult = {
    replaced_in_place: true,
    will_restart: params.restartNow,
    target_path: "/home/deck/Applications/LinDeck.AppImage",
    new_version: params.newVersion,
    source_used: params.source === "gitcode" ? "GitCode 国内源" : "GitHub 国际源",
    sha256_hex: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    size_bytes: 82_100_000,
    message: `预览模式：已通过 ${params.source === "gitcode" ? "GitCode 国内源" : "GitHub 国际源"} 完成 SHA-256 与 ELF 校验`,
  };
  pushMockAudit("update", "self_update_replace", `v${res.new_version} (${res.source_used})`, res.message);
  return res;
}
