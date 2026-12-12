import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";

// ==================== Exact Tauri IPC Types (Matches src-tauri/src/core/mods.rs) ====================

export interface StagedModFile {
  rel_path: string;
  sha256: string;
  size: number;
}

export interface ManagedModEntry {
  id: string;
  name: string;
  enabled: boolean;
  priority: number;
  mod_type: string;
  target_root: string;
  target_rel_dir: string;
  staging_dir: string;
  files: StagedModFile[];
  dll_overrides: string[];
  source_archive: string;
  installed_at: string;
  notes: string;
}

export interface LaunchOptionRecommendation {
  appid: string;
  required: boolean;
  dll_overrides: string[];
  extra_args: string[];
  recommended_string: string;
  current_steam_launch_options: string | null;
  is_configured_in_steam: boolean;
  missing_items: string[];
  guide_steps: string[];
}

export interface ModItemView {
  id: string;
  name: string;
  enabled: boolean;
  priority: number;
  mod_type: string;
  target_root: string;
  target_rel_dir: string;
  target_full_dir: string;
  staging_dir: string;
  file_count: number;
  total_bytes: number;
  dll_overrides: string[];
  source_archive: string;
  installed_at: string;
  notes: string;
  conflict_file_count: number;
  conflicting_mod_names: string[];
  deploy_method: "hardlink" | "copy" | "staged" | string;
}

export interface ModdableGameView {
  appid: string;
  name: string;
  cn_name: string | null;
  install_path: string;
  proton_drive_c: string | null;
  library_root: string;
  is_removable_lib: boolean;
  engine: string;
  engine_label: string;
  ue_subdir: string | null;
  default_mod_rel_dir: string;
  default_mod_full_dir: string;
  is_running: boolean;
  workshop_supported: boolean;
  workshop_url: string | null;
  mods: ModItemView[];
  total_mods: number;
  enabled_mods: number;
  conflict_count: number;
  recommended_launch_options: LaunchOptionRecommendation;
  disk_size_bytes: number;
  staging_bytes: number;
  missing_proton_prefix: boolean;
  sd_card_unmounted: boolean;
}

export interface ModManagerOverview {
  games: ModdableGameView[];
  total_games: number;
  total_mods: number;
  enabled_mods: number;
  registry_path: string;
  decky_companion_installed: boolean;
}

export interface DownloadModCandidate {
  path: string;
  name: string;
  is_dir: boolean;
  extension: string;
  size_bytes: number;
  modified_at: string;
  modified_ts: number;
  quick_hint: string;
  guessed_game_hint: string | null;
}

export interface ModInspectionWarning {
  level: "danger" | "warn" | "info" | string;
  code: string;
  title: string;
  detail: string;
}

export type ModConfidence = "high" | "medium" | "manual";

export interface ModMatchCandidate {
  appid: string;
  game_name: string;
  cn_name: string | null;
  engine: string;
  engine_label: string;
  install_path: string;
  proton_drive_c: string | null;
  library_root: string;
  score: number;
  confidence: ModConfidence | string;
  match_reason: string;
  mod_type: string;
  target_root: string;
  target_rel_dir: string;
  target_preview_path: string;
  missing_proton_prefix: boolean;
}

export interface ModSourceInspection {
  source_path: string;
  source_name: string;
  source_kind: "archive" | "file" | "folder" | string;
  suggested_mod_name: string;
  detected_ecosystem: string;
  mod_type: string;
  strip_prefix: string | null;
  file_count: number;
  total_bytes: number;
  preview_files: string[];
  detected_dll_overrides: string[];
  detected_extra_launch_args: string[];
  candidates: ModMatchCandidate[];
  warnings: ModInspectionWarning[];
}

export interface InstallModRequest {
  source_path: string;
  appid: string;
  mod_name: string;
  mod_type: string;
  target_root: string;
  target_rel_dir: string;
  strip_prefix: string | null;
  dll_overrides: string[];
  enable_after_install: boolean;
  notes: string;
}

export interface ModInstallResult {
  appid: string;
  mod_entry: ManagedModEntry;
  deployed_count: number;
  hardlink_count: number;
  copy_count: number;
  backup_count: number;
  staged_only_game_running: boolean;
  recommended_launch_options: LaunchOptionRecommendation;
  message: string;
}

export interface ModToggleResult {
  appid: string;
  mod_id: string;
  enabled: boolean;
  priority: number;
  deployed_count: number;
  restored_backup_count: number;
  hardlink_count: number;
  copy_count: number;
  recommended_launch_options: LaunchOptionRecommendation;
  message: string;
}

export interface ModUninstallResult {
  appid: string;
  mod_id: string;
  mod_name: string;
  restored_backup_count: number;
  freed_bytes: number;
  message: string;
}

export interface WorkshopQuickLink {
  appid: string;
  game_name: string;
  cn_name: string | null;
  workshop_url: string;
  web_url: string;
}

export interface ModSourceGuideItem {
  id: string;
  name: string;
  badge: string;
  category: "official" | "international" | "community" | "advanced" | string;
  url: string;
  summary: string;
  best_for: string;
  tips: string;
}

export interface LegitimateModSourcesReport {
  workshop_games: WorkshopQuickLink[];
  sources: ModSourceGuideItem[];
  safety_rules: string[];
}

// ==================== Browser Preview Mock State (Chinese Steam Deck Fixtures) ====================

const DEFAULT_GUIDE_STEPS = [
  "点击上方「一键复制启动项」按钮",
  "在 Steam 游戏库右键该游戏 → 属性 → 通用 → 启动选项",
  "粘贴启动项并关闭窗口（重启游戏即可生效，Proton 升级也不会丢失）",
];

function computeMockLaunchRec(game: ModdableGameView): LaunchOptionRecommendation {
  const dllSet = new Set<string>();
  let hasEnabledPak = false;
  for (const m of game.mods) {
    if (!m.enabled) continue;
    for (const d of m.dll_overrides) {
      if (d.trim()) dllSet.add(d.trim().toLowerCase());
    }
    if (m.mod_type === "ue_pak") hasEnabledPak = true;
  }
  const dlls = Array.from(dllSet).sort();
  const extras: string[] = [];
  if (hasEnabledPak && (game.appid === "2358720" || game.appid === "3489700")) {
    extras.push("-fileopenlog");
  }

  const parts: string[] = [];
  if (dlls.length > 0) {
    parts.push(`WINEDLLOVERRIDES="${dlls.join(",")}=n,b"`);
  }
  if (dlls.length > 0 || extras.length > 0) {
    parts.push("%command%", ...extras);
  }
  const recommended_string = parts.join(" ");
  const required = recommended_string.length > 0;
  const current = game.recommended_launch_options.current_steam_launch_options;
  const missing: string[] = [];
  if (required) {
    for (const d of dlls) {
      if (!current || !current.toLowerCase().includes(d)) missing.push(`${d}.dll`);
    }
    for (const a of extras) {
      if (!current || !current.includes(a)) missing.push(a);
    }
  }
  return {
    appid: game.appid,
    required,
    dll_overrides: dlls,
    extra_args: extras,
    recommended_string,
    current_steam_launch_options: current,
    is_configured_in_steam: !required || missing.length === 0,
    missing_items: missing,
    guide_steps: required ? [...DEFAULT_GUIDE_STEPS] : [],
  };
}

let mockGames: ModdableGameView[] = [
  {
    appid: "2358720",
    name: "Black Myth: Wukong",
    cn_name: "黑神话：悟空",
    install_path: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
    proton_drive_c: "/home/deck/.local/share/Steam/steamapps/compatdata/2358720/pfx/drive_c",
    library_root: "/home/deck/.local/share/Steam",
    is_removable_lib: false,
    engine: "unreal",
    engine_label: "虚幻引擎 (UE4/5)",
    ue_subdir: "b1",
    default_mod_rel_dir: "b1/Content/Paks/~mods",
    default_mod_full_dir:
      "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong/b1/Content/Paks/~mods",
    is_running: false,
    workshop_supported: false,
    workshop_url: null,
    mods: [
      {
        id: "mod_wukong_map",
        name: "黑神话大地图与传送点增强 v2.4",
        enabled: true,
        priority: 120,
        mod_type: "ue_pak",
        target_root: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
        target_rel_dir: "b1/Content/Paks/~mods",
        target_full_dir:
          "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong/b1/Content/Paks/~mods",
        staging_dir:
          "/home/deck/.local/share/Steam/.lindeck-mods-staging/2358720/mod_wukong_map",
        file_count: 3,
        total_bytes: 18_420_000,
        dll_overrides: [],
        source_archive: "Wukong_MiniMap_v2.4.zip",
        installed_at: new Date(Date.now() - 3_600_000 * 6).toISOString(),
        notes: "已自动剥离压缩包套娃目录，保留 .pak/.utoc/.ucas 完整三件套",
        conflict_file_count: 1,
        conflicting_mod_names: ["UE5 掌机帧率去雾优化包"],
        deploy_method: "hardlink",
      },
      {
        id: "mod_wukong_ue4ss",
        name: "UE4SS v3.0 脚本加载框架",
        enabled: true,
        priority: 110,
        mod_type: "ue4ss",
        target_root: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
        target_rel_dir: "b1/Binaries/Win64",
        target_full_dir:
          "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong/b1/Binaries/Win64",
        staging_dir:
          "/home/deck/.local/share/Steam/.lindeck-mods-staging/2358720/mod_wukong_ue4ss",
        file_count: 14,
        total_bytes: 12_850_000,
        dll_overrides: ["dwmapi"],
        source_archive: "UE4SS_v3.0.1_Wukong.zip",
        installed_at: new Date(Date.now() - 3_600_000 * 18).toISOString(),
        notes: "已检测 dwmapi.dll，需配置 WINEDLLOVERRIDES",
        conflict_file_count: 0,
        conflicting_mod_names: [],
        deploy_method: "hardlink",
      },
      {
        id: "mod_wukong_perf",
        name: "UE5 掌机帧率去雾优化包",
        enabled: true,
        priority: 100,
        mod_type: "ue_pak",
        target_root: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
        target_rel_dir: "b1/Content/Paks/~mods",
        target_full_dir:
          "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong/b1/Content/Paks/~mods",
        staging_dir:
          "/home/deck/.local/share/Steam/.lindeck-mods-staging/2358720/mod_wukong_perf",
        file_count: 3,
        total_bytes: 4_120_000,
        dll_overrides: [],
        source_archive: "Wukong_Deck_NoFog_v1.8.zip",
        installed_at: new Date(Date.now() - 86_400_000).toISOString(),
        notes: "针对 1280×800 掌机优化体积雾与阴影距离",
        conflict_file_count: 1,
        conflicting_mod_names: ["黑神话大地图与传送点增强 v2.4"],
        deploy_method: "hardlink",
      },
    ],
    total_mods: 3,
    enabled_mods: 3,
    conflict_count: 2,
    recommended_launch_options: {
      appid: "2358720",
      required: true,
      dll_overrides: ["dwmapi"],
      extra_args: ["-fileopenlog"],
      recommended_string: 'WINEDLLOVERRIDES="dwmapi=n,b" %command% -fileopenlog',
      current_steam_launch_options: null,
      is_configured_in_steam: false,
      missing_items: ["dwmapi.dll", "-fileopenlog"],
      guide_steps: [...DEFAULT_GUIDE_STEPS],
    },
    disk_size_bytes: 128_500_000_000,
    staging_bytes: 35_390_000,
    missing_proton_prefix: false,
    sd_card_unmounted: false,
  },
  {
    appid: "1091500",
    name: "Cyberpunk 2077",
    cn_name: "赛博朋克 2077",
    install_path: "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077",
    proton_drive_c: "/home/deck/.local/share/Steam/steamapps/compatdata/1091500/pfx/drive_c",
    library_root: "/home/deck/.local/share/Steam",
    is_removable_lib: false,
    engine: "cyberpunk",
    engine_label: "REDengine 4 (2077)",
    ue_subdir: null,
    default_mod_rel_dir: "archive/pc/mod",
    default_mod_full_dir:
      "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077/archive/pc/mod",
    is_running: false,
    workshop_supported: false,
    workshop_url: null,
    mods: [
      {
        id: "mod_cp_cet",
        name: "Cyber Engine Tweaks (CET 1.35)",
        enabled: true,
        priority: 110,
        mod_type: "cyberpunk_root",
        target_root: "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077",
        target_rel_dir: "",
        target_full_dir: "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077",
        staging_dir:
          "/home/deck/.local/share/Steam/.lindeck-mods-staging/1091500/mod_cp_cet",
        file_count: 19,
        total_bytes: 24_600_000,
        dll_overrides: ["version"],
        source_archive: "cet_1_35_0.zip",
        installed_at: new Date(Date.now() - 86_400_000 * 2).toISOString(),
        notes: "2077 基础控制台与脚本框架",
        conflict_file_count: 0,
        conflicting_mod_names: [],
        deploy_method: "hardlink",
      },
      {
        id: "mod_cp_lut",
        name: "夜之城高清通透光影 LUT",
        enabled: true,
        priority: 100,
        mod_type: "cyberpunk_archive",
        target_root: "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077",
        target_rel_dir: "archive/pc/mod",
        target_full_dir:
          "/home/deck/.local/share/Steam/steamapps/common/Cyberpunk 2077/archive/pc/mod",
        staging_dir:
          "/home/deck/.local/share/Steam/.lindeck-mods-staging/1091500/mod_cp_lut",
        file_count: 1,
        total_bytes: 6_340_000,
        dll_overrides: [],
        source_archive: "NovaLUT_v2.archive",
        installed_at: new Date(Date.now() - 86_400_000 * 3).toISOString(),
        notes: "单文件 .archive 已自动归位至 archive/pc/mod/",
        conflict_file_count: 0,
        conflicting_mod_names: [],
        deploy_method: "hardlink",
      },
    ],
    total_mods: 2,
    enabled_mods: 2,
    conflict_count: 0,
    recommended_launch_options: {
      appid: "1091500",
      required: true,
      dll_overrides: ["version"],
      extra_args: [],
      recommended_string: 'WINEDLLOVERRIDES="version=n,b" %command%',
      current_steam_launch_options: 'WINEDLLOVERRIDES="version=n,b" %command%',
      is_configured_in_steam: true,
      missing_items: [],
      guide_steps: [...DEFAULT_GUIDE_STEPS],
    },
    disk_size_bytes: 72_400_000_000,
    staging_bytes: 30_940_000,
    missing_proton_prefix: false,
    sd_card_unmounted: false,
  },
  {
    appid: "413150",
    name: "Stardew Valley",
    cn_name: "星露谷物语",
    install_path: "/run/media/mmcblk0p1/steamapps/common/Stardew Valley",
    proton_drive_c: null,
    library_root: "/run/media/mmcblk0p1",
    is_removable_lib: true,
    engine: "stardew",
    engine_label: "星露谷 SMAPI",
    ue_subdir: null,
    default_mod_rel_dir: "Mods",
    default_mod_full_dir: "/run/media/mmcblk0p1/steamapps/common/Stardew Valley/Mods",
    is_running: false,
    workshop_supported: false,
    workshop_url: null,
    mods: [
      {
        id: "mod_sv_uiinfo",
        name: "UI Info Suite 2 (农作物与NPC信息)",
        enabled: true,
        priority: 110,
        mod_type: "stardew_smapi",
        target_root: "/run/media/mmcblk0p1/steamapps/common/Stardew Valley",
        target_rel_dir: "Mods",
        target_full_dir: "/run/media/mmcblk0p1/steamapps/common/Stardew Valley/Mods",
        staging_dir:
          "/run/media/mmcblk0p1/.lindeck-mods-staging/413150/mod_sv_uiinfo",
        file_count: 28,
        total_bytes: 3_150_000,
        dll_overrides: [],
        source_archive: "UIInfoSuite2_2.3.5.zip",
        installed_at: new Date(Date.now() - 86_400_000 * 4).toISOString(),
        notes: "SMAPI manifest.json 自动识别",
        conflict_file_count: 0,
        conflicting_mod_names: [],
        deploy_method: "hardlink",
      },
      {
        id: "mod_sv_tractor",
        name: "Tractor Mod (一键拖拉机耕种)",
        enabled: false,
        priority: 100,
        mod_type: "stardew_smapi",
        target_root: "/run/media/mmcblk0p1/steamapps/common/Stardew Valley",
        target_rel_dir: "Mods",
        target_full_dir: "/run/media/mmcblk0p1/steamapps/common/Stardew Valley/Mods",
        staging_dir:
          "/run/media/mmcblk0p1/.lindeck-mods-staging/413150/mod_sv_tractor",
        file_count: 16,
        total_bytes: 1_820_000,
        dll_overrides: [],
        source_archive: "TractorMod_4.19.zip",
        installed_at: new Date(Date.now() - 86_400_000 * 5).toISOString(),
        notes: "联机前已关闭",
        conflict_file_count: 0,
        conflicting_mod_names: [],
        deploy_method: "staged",
      },
    ],
    total_mods: 2,
    enabled_mods: 1,
    conflict_count: 0,
    recommended_launch_options: {
      appid: "413150",
      required: false,
      dll_overrides: [],
      extra_args: [],
      recommended_string: "",
      current_steam_launch_options: null,
      is_configured_in_steam: true,
      missing_items: [],
      guide_steps: [],
    },
    disk_size_bytes: 1_250_000_000,
    staging_bytes: 4_970_000,
    missing_proton_prefix: false,
    sd_card_unmounted: false,
  },
  {
    appid: "2246340",
    name: "Monster Hunter Wilds",
    cn_name: "怪物猎人：荒野",
    install_path: "/run/media/mmcblk0p1/steamapps/common/MonsterHunterWilds",
    proton_drive_c: "/home/deck/.local/share/Steam/steamapps/compatdata/2246340/pfx/drive_c",
    library_root: "/run/media/mmcblk0p1",
    is_removable_lib: true,
    engine: "re_engine",
    engine_label: "Capcom RE 引擎",
    ue_subdir: null,
    default_mod_rel_dir: "",
    default_mod_full_dir: "/run/media/mmcblk0p1/steamapps/common/MonsterHunterWilds",
    is_running: false,
    workshop_supported: false,
    workshop_url: null,
    mods: [
      {
        id: "mod_mhwilds_ref",
        name: "REFramework (dinput8.dll 散装加载器)",
        enabled: true,
        priority: 100,
        mod_type: "reframework",
        target_root: "/run/media/mmcblk0p1/steamapps/common/MonsterHunterWilds",
        target_rel_dir: "",
        target_full_dir: "/run/media/mmcblk0p1/steamapps/common/MonsterHunterWilds",
        staging_dir:
          "/run/media/mmcblk0p1/.lindeck-mods-staging/2246340/mod_mhwilds_ref",
        file_count: 2,
        total_bytes: 9_850_000,
        dll_overrides: ["dinput8"],
        source_archive: "REFramework_MHWilds.zip",
        installed_at: new Date(Date.now() - 86_400_000 * 1).toISOString(),
        notes: "开启游戏内 Loose File Loader 即可直接加载 natives/STM 模组",
        conflict_file_count: 0,
        conflicting_mod_names: [],
        deploy_method: "hardlink",
      },
    ],
    total_mods: 1,
    enabled_mods: 1,
    conflict_count: 0,
    recommended_launch_options: {
      appid: "2246340",
      required: true,
      dll_overrides: ["dinput8"],
      extra_args: [],
      recommended_string: 'WINEDLLOVERRIDES="dinput8=n,b" %command%',
      current_steam_launch_options: null,
      is_configured_in_steam: false,
      missing_items: ["dinput8.dll"],
      guide_steps: [...DEFAULT_GUIDE_STEPS],
    },
    disk_size_bytes: 76_200_000_000,
    staging_bytes: 9_850_000,
    missing_proton_prefix: false,
    sd_card_unmounted: false,
  },
  {
    appid: "292030",
    name: "The Witcher 3: Wild Hunt",
    cn_name: "巫师 3：狂猎",
    install_path: "/run/media/mmcblk0p1/steamapps/common/The Witcher 3",
    proton_drive_c: "/home/deck/.local/share/Steam/steamapps/compatdata/292030/pfx/drive_c",
    library_root: "/run/media/mmcblk0p1",
    is_removable_lib: true,
    engine: "generic",
    engine_label: "通用 Steam 游戏",
    ue_subdir: null,
    default_mod_rel_dir: "mods",
    default_mod_full_dir: "/run/media/mmcblk0p1/steamapps/common/The Witcher 3/mods",
    is_running: false,
    workshop_supported: true,
    workshop_url: "steam://url/SteamWorkshopPage/292030",
    mods: [],
    total_mods: 0,
    enabled_mods: 0,
    conflict_count: 0,
    recommended_launch_options: {
      appid: "292030",
      required: false,
      dll_overrides: [],
      extra_args: [],
      recommended_string: "",
      current_steam_launch_options: null,
      is_configured_in_steam: true,
      missing_items: [],
      guide_steps: [],
    },
    disk_size_bytes: 58_400_000_000,
    staging_bytes: 0,
    missing_proton_prefix: false,
    sd_card_unmounted: false,
  },
];

const mockDownloadCandidates: DownloadModCandidate[] = [
  {
    path: "/home/deck/Downloads/黑神话_大圣残躯武器特效_v2.3.zip",
    name: "黑神话_大圣残躯武器特效_v2.3.zip",
    is_dir: false,
    extension: "zip",
    size_bytes: 42_600_000,
    modified_at: new Date(Date.now() - 180_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 180_000) / 1000),
    quick_hint: "ZIP 模组压缩包",
    guessed_game_hint: "黑神话：悟空",
  },
  {
    path: "/home/deck/Downloads/CP2077_RED4ext_Core_1.25.zip",
    name: "CP2077_RED4ext_Core_1.25.zip",
    is_dir: false,
    extension: "zip",
    size_bytes: 8_940_000,
    modified_at: new Date(Date.now() - 1_500_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 1_500_000) / 1000),
    quick_hint: "ZIP 模组压缩包",
    guessed_game_hint: "赛博朋克 2077",
  },
  {
    path: "/home/deck/Downloads/MHWilds_显血与DPS统计插件.zip",
    name: "MHWilds_显血与DPS统计插件.zip",
    is_dir: false,
    extension: "zip",
    size_bytes: 3_120_000,
    modified_at: new Date(Date.now() - 4_800_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 4_800_000) / 1000),
    quick_hint: "ZIP 模组压缩包",
    guessed_game_hint: "怪物猎人：荒野",
  },
  {
    path: "/home/deck/Downloads/Stardew_Automate_2.1.zip",
    name: "Stardew_Automate_2.1.zip",
    is_dir: false,
    extension: "zip",
    size_bytes: 1_450_000,
    modified_at: new Date(Date.now() - 12_000_000).toISOString(),
    modified_ts: Math.floor((Date.now() - 12_000_000) / 1000),
    quick_hint: "ZIP 模组压缩包",
    guessed_game_hint: "星露谷物语",
  },
];

function refreshMockGameCounts(game: ModdableGameView) {
  game.total_mods = game.mods.length;
  game.enabled_mods = game.mods.filter((m) => m.enabled).length;
  game.staging_bytes = game.mods.reduce((acc, m) => acc + m.total_bytes, 0);
  game.mods.sort((a, b) => b.priority - a.priority);
  game.recommended_launch_options = computeMockLaunchRec(game);
}

// ==================== Unified Tauri IPC Functions ====================

export async function scanModdableGames(): Promise<ModManagerOverview> {
  if (isTauriRuntime()) {
    return invoke("scan_moddable_games");
  }
  const games = mockGames.map((g) => ({
    ...g,
    mods: g.mods.map((m) => ({ ...m })),
    recommended_launch_options: { ...g.recommended_launch_options },
  }));
  return {
    games,
    total_games: games.length,
    total_mods: games.reduce((acc, g) => acc + g.total_mods, 0),
    enabled_mods: games.reduce((acc, g) => acc + g.enabled_mods, 0),
    registry_path: "/home/deck/.local/share/lindeck/mods/registry.json",
    decky_companion_installed: true,
  };
}

export async function scanDownloadModCandidates(): Promise<DownloadModCandidate[]> {
  if (isTauriRuntime()) {
    return invoke("scan_download_mod_candidates");
  }
  return mockDownloadCandidates.map((c) => ({ ...c }));
}

export async function inspectModSource(sourcePath: string): Promise<ModSourceInspection> {
  if (isTauriRuntime()) {
    return invoke("inspect_mod_source", { sourcePath });
  }
  await new Promise((r) => setTimeout(r, 150));
  const lower = sourcePath.toLowerCase();
  const sourceName = sourcePath.split(/[\\/]/).pop() || sourcePath;

  if (lower.includes("2077") || lower.includes("red4ext") || lower.includes("cp2077")) {
    const g = mockGames.find((x) => x.appid === "1091500") ?? mockGames[0];
    return {
      source_path: sourcePath,
      source_name: sourceName,
      source_kind: "archive",
      suggested_mod_name: "RED4ext Core 1.25",
      detected_ecosystem: "cyberpunk",
      mod_type: "cyberpunk_root",
      strip_prefix: null,
      file_count: 6,
      total_bytes: 8_940_000,
      preview_files: [
        "bin/x64/winmm.dll",
        "red4ext/RED4ext.dll",
        "red4ext/config.ini",
        "red4ext/plugins/.keep",
      ],
      detected_dll_overrides: ["winmm"],
      detected_extra_launch_args: [],
      candidates: [
        {
          appid: g.appid,
          game_name: g.name,
          cn_name: g.cn_name,
          engine: g.engine,
          engine_label: g.engine_label,
          install_path: g.install_path,
          proton_drive_c: g.proton_drive_c,
          library_root: g.library_root,
          score: 98,
          confidence: "high",
          match_reason: "检测到赛博朋克 2077 目录结构（red4ext / bin/x64）",
          mod_type: "cyberpunk_root",
          target_root: g.install_path,
          target_rel_dir: "",
          target_preview_path: g.install_path,
          missing_proton_prefix: false,
        },
      ],
      warnings: [
        {
          level: "info",
          code: "launch_options_needed",
          title: "需在 Steam 启动选项中添加 Proton 参数",
          detail: '安装完成后请在 Steam 属性 → 启动选项粘贴：WINEDLLOVERRIDES="winmm=n,b" %command%',
        },
      ],
    };
  }

  if (lower.includes("wilds") || lower.includes("mhw") || lower.includes("怪猎")) {
    const g = mockGames.find((x) => x.appid === "2246340") ?? mockGames[0];
    return {
      source_path: sourcePath,
      source_name: sourceName,
      source_kind: "archive",
      suggested_mod_name: "MHWilds 显血与 DPS 统计",
      detected_ecosystem: "re_engine",
      mod_type: "reframework",
      strip_prefix: "MHWilds_Overlay",
      file_count: 4,
      total_bytes: 3_120_000,
      preview_files: [
        "reframework/autorun/MHWilds_Overlay.lua",
        "reframework/data/MHWilds_Overlay/zh-CN.json",
        "reframework/fonts/NotoSansSC.ttf",
      ],
      detected_dll_overrides: [],
      detected_extra_launch_args: [],
      candidates: [
        {
          appid: g.appid,
          game_name: g.name,
          cn_name: g.cn_name,
          engine: g.engine,
          engine_label: g.engine_label,
          install_path: g.install_path,
          proton_drive_c: g.proton_drive_c,
          library_root: g.library_root,
          score: 92,
          confidence: "high",
          match_reason: "检测到 REFramework Lua 插件并匹配游戏关键字（Monster Hunter Wilds）",
          mod_type: "reframework",
          target_root: g.install_path,
          target_rel_dir: "",
          target_preview_path: g.install_path,
          missing_proton_prefix: false,
        },
      ],
      warnings: [],
    };
  }

  if (lower.includes("stardew") || lower.includes("automate") || lower.includes("星露谷")) {
    const g = mockGames.find((x) => x.appid === "413150") ?? mockGames[0];
    return {
      source_path: sourcePath,
      source_name: sourceName,
      source_kind: "archive",
      suggested_mod_name: "Automate (箱子自动化生产)",
      detected_ecosystem: "stardew",
      mod_type: "stardew_smapi",
      strip_prefix: null,
      file_count: 9,
      total_bytes: 1_450_000,
      preview_files: [
        "Automate/manifest.json",
        "Automate/Automate.dll",
        "Automate/i18n/zh.json",
        "Automate/assets/data.json",
      ],
      detected_dll_overrides: [],
      detected_extra_launch_args: [],
      candidates: [
        {
          appid: g.appid,
          game_name: g.name,
          cn_name: g.cn_name,
          engine: g.engine,
          engine_label: g.engine_label,
          install_path: g.install_path,
          proton_drive_c: g.proton_drive_c,
          library_root: g.library_root,
          score: 99,
          confidence: "high",
          match_reason: "检测到 SMAPI manifest.json（星露谷物语模组清单）",
          mod_type: "stardew_smapi",
          target_root: g.install_path,
          target_rel_dir: "Mods",
          target_preview_path: `${g.install_path}/Mods`,
          missing_proton_prefix: false,
        },
      ],
      warnings: [],
    };
  }

  // Default preview inspection: Black Myth: Wukong UE5 mod
  const wukong = mockGames[0];
  return {
    source_path: sourcePath,
    source_name: sourceName,
    source_kind: "archive",
    suggested_mod_name: sourceName.replace(/\.(zip|7z|rar|pak)$/i, "") || "黑神话大圣残躯武器特效 v2.3",
    detected_ecosystem: "unreal",
    mod_type: "ue_pak",
    strip_prefix: "DashengWeapon_v2.3/~mods",
    file_count: 3,
    total_bytes: 42_600_000,
    preview_files: [
      "DashengWeapon_v23_P.pak",
      "DashengWeapon_v23_P.utoc",
      "DashengWeapon_v23_P.ucas",
    ],
    detected_dll_overrides: [],
    detected_extra_launch_args: ["-fileopenlog"],
    candidates: [
      {
        appid: wukong.appid,
        game_name: wukong.name,
        cn_name: wukong.cn_name,
        engine: wukong.engine,
        engine_label: wukong.engine_label,
        install_path: wukong.install_path,
        proton_drive_c: wukong.proton_drive_c,
        library_root: wukong.library_root,
        score: 94,
        confidence: "high",
        match_reason: "检测到虚幻引擎 .pak/.utoc/.ucas 三件套并匹配「黑神话：悟空」关键字",
        mod_type: "ue_pak",
        target_root: wukong.install_path,
        target_rel_dir: "b1/Content/Paks/~mods",
        target_preview_path: `${wukong.install_path}/b1/Content/Paks/~mods`,
        missing_proton_prefix: false,
      },
    ],
    warnings: [
      {
        level: "info",
        code: "launch_options_needed",
        title: "需在 Steam 启动选项中添加 Proton 参数",
        detail: "安装完成后请在 Steam 属性 → 启动选项粘贴：%command% -fileopenlog",
      },
    ],
  };
}

export async function installModFromSource(req: InstallModRequest): Promise<ModInstallResult> {
  if (isTauriRuntime()) {
    return invoke("install_mod_from_source", { req });
  }
  await new Promise((r) => setTimeout(r, 260));
  const game = mockGames.find((g) => g.appid === req.appid);
  if (!game) {
    throw new Error(`未找到目标游戏 AppID ${req.appid}`);
  }
  const modId = `mod_${Date.now().toString(36)}`;
  const nextPrio = game.mods.reduce((m, x) => Math.max(m, x.priority), 90) + 10;
  const fullDir = req.target_rel_dir
    ? `${req.target_root.replace(/\/$/, "")}/${req.target_rel_dir.replace(/^\//, "")}`
    : req.target_root;
  const item: ModItemView = {
    id: modId,
    name: req.mod_name || "新导入模组",
    enabled: req.enable_after_install,
    priority: nextPrio,
    mod_type: req.mod_type || "generic",
    target_root: req.target_root,
    target_rel_dir: req.target_rel_dir,
    target_full_dir: fullDir,
    staging_dir: `${game.library_root}/.lindeck-mods-staging/${game.appid}/${modId}`,
    file_count: 3,
    total_bytes: 12_400_000,
    dll_overrides: [...req.dll_overrides],
    source_archive: req.source_path.split(/[\\/]/).pop() || req.source_path,
    installed_at: new Date().toISOString(),
    notes: req.notes || "通过 LinDeck 自动识别安全导入",
    conflict_file_count: 0,
    conflicting_mod_names: [],
    deploy_method: req.enable_after_install ? "hardlink" : "staged",
  };
  game.mods = [item, ...game.mods];
  refreshMockGameCounts(game);

  return {
    appid: game.appid,
    mod_entry: {
      id: item.id,
      name: item.name,
      enabled: item.enabled,
      priority: item.priority,
      mod_type: item.mod_type,
      target_root: item.target_root,
      target_rel_dir: item.target_rel_dir,
      staging_dir: item.staging_dir,
      files: [],
      dll_overrides: item.dll_overrides,
      source_archive: item.source_archive,
      installed_at: item.installed_at,
      notes: item.notes,
    },
    deployed_count: req.enable_after_install ? 3 : 0,
    hardlink_count: req.enable_after_install ? 3 : 0,
    copy_count: 0,
    backup_count: 0,
    staged_only_game_running: false,
    recommended_launch_options: { ...game.recommended_launch_options },
    message: `已安全安装并${req.enable_after_install ? "启用" : "暂存"}「${item.name}」（预览模式）`,
  };
}

export async function setModEnabled(
  appid: string,
  modId: string,
  enabled: boolean,
): Promise<ModToggleResult> {
  if (isTauriRuntime()) {
    return invoke("set_mod_enabled", { appid, modId, enabled });
  }
  await new Promise((r) => setTimeout(r, 120));
  const game = mockGames.find((g) => g.appid === appid);
  const mod = game?.mods.find((m) => m.id === modId);
  if (!game || !mod) throw new Error("未找到指定模组");
  mod.enabled = enabled;
  mod.deploy_method = enabled ? "hardlink" : "staged";
  refreshMockGameCounts(game);
  return {
    appid,
    mod_id: modId,
    enabled,
    priority: mod.priority,
    deployed_count: enabled ? mod.file_count : 0,
    restored_backup_count: enabled ? 0 : 1,
    hardlink_count: enabled ? mod.file_count : 0,
    copy_count: 0,
    recommended_launch_options: { ...game.recommended_launch_options },
    message: enabled
      ? `已启用「${mod.name}」（硬链接部署 ${mod.file_count} 个文件）`
      : `已停用「${mod.name}」并无损还原原版文件`,
  };
}

export async function setModPriority(
  appid: string,
  modId: string,
  priority: number,
): Promise<ModToggleResult> {
  if (isTauriRuntime()) {
    return invoke("set_mod_priority", { appid, modId, priority });
  }
  await new Promise((r) => setTimeout(r, 100));
  const game = mockGames.find((g) => g.appid === appid);
  const mod = game?.mods.find((m) => m.id === modId);
  if (!game || !mod) throw new Error("未找到指定模组");
  mod.priority = priority;
  refreshMockGameCounts(game);
  return {
    appid,
    mod_id: modId,
    enabled: mod.enabled,
    priority,
    deployed_count: mod.enabled ? mod.file_count : 0,
    restored_backup_count: 0,
    hardlink_count: mod.enabled ? mod.file_count : 0,
    copy_count: 0,
    recommended_launch_options: { ...game.recommended_launch_options },
    message: `已将「${mod.name}」优先级调整为 ${priority}`,
  };
}

export async function uninstallMod(appid: string, modId: string): Promise<ModUninstallResult> {
  if (isTauriRuntime()) {
    return invoke("uninstall_mod", { appid, modId });
  }
  await new Promise((r) => setTimeout(r, 160));
  const game = mockGames.find((g) => g.appid === appid);
  const mod = game?.mods.find((m) => m.id === modId);
  if (!game || !mod) throw new Error("未找到指定模组");
  game.mods = game.mods.filter((m) => m.id !== modId);
  refreshMockGameCounts(game);
  return {
    appid,
    mod_id: modId,
    mod_name: mod.name,
    restored_backup_count: 1,
    freed_bytes: mod.total_bytes,
    message: `已彻底卸载「${mod.name}」并清理隔离暂存区`,
  };
}

export async function getRecommendedLaunchOptions(
  appid: string,
): Promise<LaunchOptionRecommendation> {
  if (isTauriRuntime()) {
    return invoke("get_recommended_launch_options", { appid });
  }
  const game = mockGames.find((g) => g.appid === appid);
  if (!game) {
    return {
      appid,
      required: false,
      dll_overrides: [],
      extra_args: [],
      recommended_string: "",
      current_steam_launch_options: null,
      is_configured_in_steam: true,
      missing_items: [],
      guide_steps: [],
    };
  }
  return computeMockLaunchRec(game);
}

export async function getLegitimateModSources(): Promise<LegitimateModSourcesReport> {
  if (isTauriRuntime()) {
    return invoke("get_legitimate_mod_sources");
  }
  return {
    workshop_games: [
      {
        appid: "292030",
        game_name: "The Witcher 3: Wild Hunt",
        cn_name: "巫师 3：狂猎",
        workshop_url: "steam://url/SteamWorkshopPage/292030",
        web_url: "https://steamcommunity.com/app/292030/workshop/",
      },
    ],
    sources: [
      {
        id: "steam_workshop",
        name: "Steam 创意工坊 (Steam Workshop)",
        badge: "最省心首选",
        category: "official",
        url: "https://steamcommunity.com/workshop/",
        summary:
          "Valve 官方模组平台，点「订阅」自动下载并跟随游戏版本自动更新，完全兼容 SteamOS 与云同步。",
        best_for: "巫师 3、环世界、饥荒、泰拉瑞亚、求生之路 2、文明 6、杀戮尖塔、骑马与砍杀 2 等",
        tips: "凡是支持创意工坊的游戏，优先直接用创意工坊，无需手动导入压缩包！",
      },
      {
        id: "nexus_mods",
        name: "Nexus Mods (N 网)",
        badge: "单机大作最全",
        category: "international",
        url: "https://www.nexusmods.com/",
        summary:
          "全球最大单机游戏 Mod 社区，版本清晰、更新日志与依赖说明规范，适合 Manual Download 下载压缩包后用 LinDeck 一键自动识别导入。",
        best_for:
          "黑神话：悟空、赛博朋克 2077、博德之门 3、星露谷、怪猎、生化危机、老头环、帕鲁、剑星",
        tips: "网页端选「Manual Download → Slow Download」下载到 ~/Downloads，再回到 LinDeck 一键导入！",
      },
      {
        id: "thunderstore",
        name: "Thunderstore",
        badge: "Unity / 联机首选",
        category: "international",
        url: "https://thunderstore.io/",
        summary: "专精 Unity / BepInEx 游戏的开源模组平台，提供标准 manifest.json 依赖描述。",
        best_for: "雨中冒险 2、英灵神殿、致命公司、戴森球计划、幻兽帕鲁等",
        tips: "单个模组可直接用 LinDeck 导入；百款以上多人联机整合包推荐搭配 Discover 的 r2modman。",
      },
      {
        id: "modrinth_curseforge",
        name: "Modrinth & CurseForge",
        badge: "沙盒与独立佳作",
        category: "international",
        url: "https://modrinth.com/",
        summary: "沙盒类与独立游戏主流正版模组库，开放透明、审核严格。",
        best_for: "Minecraft、方舟、Sims、各类沙盒与独立游戏",
        tips: "优先下载纯净 .zip / .jar / .pak 文件，远离第三方不明打包器。",
      },
      {
        id: "gamebanana",
        name: "GameBanana",
        badge: "外观与动作社区",
        category: "international",
        url: "https://gamebanana.com/",
        summary: "老牌动作、格斗与独立游戏外观替换、角色模型与音效模组社区。",
        best_for: "格斗游戏、空洞骑士、女神异闻录、各类独立动作游戏",
        tips: "下载后留意压缩包内层级，LinDeck 会自动剥离套娃目录并展示文件预览。",
      },
      {
        id: "cn_guides",
        name: "国内玩家攻略与汉化交流（小黑盒 / B站 / NGA / 3DM 论坛）",
        badge: "中文教程参考",
        category: "community",
        url: "https://www.bilibili.com/",
        summary: "适合查阅 Steam Deck 专属参数教程、国产大作 Mod 推荐与避坑指南。",
        best_for: "黑神话：悟空、剑星、怪猎荒野、星露谷中文整合攻略",
        tips: "警惕所谓「高速下载器 .exe」或倒卖免费开源 Mod！真正的 Mod 几乎都是 .zip/.7z/.rar/.pak 压缩包。",
      },
      {
        id: "limo_advanced",
        name: "进阶工具推荐：Limo (Discover Flatpak)",
        badge: "百款老滚/辐射专用",
        category: "advanced",
        url: "https://flathub.org/apps/io.github.limo_app.limo",
        summary:
          "面向重度 Bethesda 玩家的原生 Linux 管理器，完整支持 FOMOD 交互安装器与 LOOT 自动排序。",
        best_for: "需要安装 100+ 复杂 FOMOD 与插件排序的上古卷轴 5 / 辐射 4",
        tips: "日常几十款以内普通模组与掌机一键开关用 LinDeck 最顺手；超大型老滚整合包可交给 Limo。",
      },
    ],
    safety_rules: [
      "只下载 .zip / .7z / .rar / .pak / .archive 等模组文件包，切勿运行不明来源的「高速下载器.exe」或「一键安装器.exe」。",
      "LinDeck 采用「隔离暂存 + 原始文件自动备份」机制，绝不修改只读系统目录，关闭或卸载模组可无损还原原版文件。",
      "带有 EAC / BattlEye 等在线反作弊的游戏（如艾尔登法环），使用模组时请务必保持离线模式，避免账号封禁风险。",
      "所有需要 Proxy DLL（如 dinput8 / winhttp / dwmapi / version）的模组，请按提示把 WINEDLLOVERRIDES 复制到 Steam 启动选项。",
    ],
  };
}

export async function pickModSourcePath(pickFolder: boolean): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke("pick_mod_source_path", { pickFolder });
  }
  return pickFolder
    ? "/home/deck/Downloads/Stardew_Automate_2.1"
    : "/home/deck/Downloads/黑神话_大圣残躯武器特效_v2.3.zip";
}

export async function openModExternalUrl(url: string): Promise<string> {
  if (isTauriRuntime()) {
    return invoke("open_mod_external_url", { url });
  }
  return `预览模式：已模拟打开 ${url}`;
}
