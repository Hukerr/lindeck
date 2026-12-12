import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import type { DesktopShortcutResult } from "./types";

// ==================== Exact Tauri IPC Types (1:1 with core/steam_vdf.rs & core/games.rs) ====================

export type CompatTier =
  | "stock_proton_playable"
  | "stock_proton_caveats"
  | "native_steam_available"
  | "cloud_web_alternative"
  | "anti_cheat_blocked_on_stock_proton";

export interface SteamAccountInfo {
  account_id: string;
  persona_name: string;
  most_recent: boolean;
  timestamp: number;
  shortcuts_vdf_path: string;
  shortcuts_exists: boolean;
}

export interface ProtonToolOption {
  tool_id: string;
  display_name: string;
  source: "valve_builtin" | "custom_compat_tool" | string;
  installed: boolean;
  recommended: boolean;
  install_path: string | null;
  steam_appid: number | null;
  notes: string;
}

export interface GameEdition {
  id: string;
  label: string;
  badge: string;
  recommended: boolean;
  compat_tier: CompatTier | string;
  official_url: string;
  expected_exe_names: string[];
  recommended_shortcut_name: string;
  disk_required_gb: number;
  network_note: string;
  summary: string;
  caveats: string[];
  supports_proton_install: boolean;
  supports_cloud_shortcut: boolean;
}

export interface GameRecipe {
  id: string;
  name: string;
  subtitle: string;
  featured: boolean;
  roadmap_only: boolean;
  compat_tier: CompatTier | string;
  compat_label: string;
  disk_required_gb: number;
  default_edition_id: string;
  recommended_proton_order: string[];
  recommended_install_subpath: string;
  editions: GameEdition[];
  first_boot_checklist: string[];
  gamepad_checklist: string[];
  caveats: string[];
}

export interface StorageVolumeCheck {
  letter: string;
  label: string;
  mount_path: string;
  kind: "ssd" | "microsd" | "usb" | string;
  is_removable: boolean;
  total_bytes: number;
  available_bytes: number;
  meets_genshin_req: boolean;
  recommended_linux_install_path: string;
  recommended_wine_install_path: string;
}

export interface DetectedGameBinary {
  kind: "installer" | "launcher" | "game_exe" | string;
  recipe_hint: "genshin-impact" | "honkai-star-rail" | "hoyoplay" | string;
  edition_hint: "cn-official" | "global" | "generic" | string;
  label: string;
  file_name: string;
  path: string;
  parent_dir: string;
  size_bytes: number;
  inside_compatdata: boolean;
  recommended_shortcut_name: string;
}

export interface ManagedGameShortcut {
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  app_name: string;
  exe_path: string;
  start_dir: string;
  launch_options: string;
  proton_tool: string | null;
  has_microsd_mount: boolean;
  allow_desktop_config: boolean;
  allow_overlay: boolean;
  recipe_id: string | null;
  edition_id: string | null;
  is_installer_target: boolean;
  is_cloud_shortcut: boolean;
  desktop_shortcut_exists: boolean;
  compatdata_exists: boolean;
  compatdata_path: string | null;
  exe_exists: boolean;
  proton_is_installed: boolean;
  has_dead_microsd_mount: boolean;
  needs_auto_repair: boolean;
  launch_issues: string[];
  tags: string[];
  wine_borderless_applied: boolean;
  has_borderless_window_args: boolean;
  needs_dwproton_for_cn_genshin: boolean;
  needs_dwproton_for_hsr: boolean;
}

export interface CloudBrowserOption {
  app_id: string;
  display_name: string;
  installed: boolean;
}

export interface GameHubOverview {
  checked_at: string;
  steam_root: string | null;
  steam_running: boolean;
  accounts: SteamAccountInfo[];
  active_account_id: string | null;
  proton_tools: ProtonToolOption[];
  recommended_proton_tool: string;
  has_any_installed_proton: boolean;
  has_dwproton_installed: boolean;
  installed_dwproton_tool_id: string | null;
  installed_dwproton_display_name: string | null;
  proton_logs_file_count: number;
  proton_logs_total_bytes: number;
  sniper_runtime_installed: boolean;
  sniper_entry_point: string | null;
  has_removable_storage: boolean;
  storage_volumes: StorageVolumeCheck[];
  any_volume_meets_genshin_req: boolean;
  recommended_install_volume: string | null;
  detected_installers: DetectedGameBinary[];
  detected_installations: DetectedGameBinary[];
  managed_shortcuts: ManagedGameShortcut[];
  cloud_browsers: CloudBrowserOption[];
  recipes: GameRecipe[];
}

export interface RegisterNonSteamGameRequest {
  exe_path: string;
  app_name: string;
  proton_tool: string;
  account_id: string | null;
  recipe_id: string | null;
  edition_id: string | null;
  enable_microsd_mount: boolean;
  extra_launch_options: string | null;
  create_desktop_shortcut: boolean;
  restart_steam: boolean;
}

export interface RegisterNonSteamGameResult {
  appid_u32: number;
  rungameid: number;
  app_name: string;
  exe_path: string;
  proton_tool: string;
  launch_options: string;
  account_id: string;
  shortcuts_vdf_path: string;
  config_vdf_path: string;
  steam_was_running: boolean;
  steam_restarted: boolean;
  needs_steam_restart: boolean;
  desktop_shortcut_path: string | null;
  message: string;
}

export interface UpdateProtonToolResult {
  appid_u32: number;
  proton_tool: string;
  config_vdf_path: string;
  steam_was_running: boolean;
  steam_restarted: boolean;
  needs_steam_restart: boolean;
  message: string;
}

export interface LaunchGameResult {
  appid_u32: number;
  rungameid: number;
  steam_uri: string;
  message: string;
}

export interface CloudShortcutResult {
  mode: "steam_shortcut" | "opened_browser" | string;
  browser_app_id: string | null;
  appid_u32: number | null;
  rungameid: number | null;
  url: string;
  steam_restarted: boolean;
  needs_steam_restart: boolean;
  desktop_shortcut_path: string | null;
  message: string;
}

export interface OpenOfficialUrlResult {
  recipe_id: string;
  edition_id: string;
  url: string;
  message: string;
}

export interface GameInstallerDownloadProgress {
  active: boolean;
  recipe_id: string;
  edition_id: string;
  file_name: string;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  speed_bps: number;
  stage: "idle" | "resolving" | "downloading" | "verifying" | "done" | "error" | string;
  message: string;
  error: string | null;
}

export interface DownloadOfficialInstallerResult {
  recipe_id: string;
  edition_id: string;
  file_name: string;
  file_path: string;
  size_bytes: number;
  resolved_url: string;
  reused_existing: boolean;
  message: string;
}

export interface RepairGameShortcutResult {
  appid_u32: number;
  app_name: string;
  proton_tool: string;
  launch_options: string;
  fixed_items: string[];
  prefix_reset: boolean;
  steam_restarted: boolean;
  needs_steam_restart: boolean;
  message: string;
}

export interface ProtonLaunchAttempt {
  tool_id: string;
  display_name: string;
  used_sniper: boolean;
  status: "running" | "exited_ok" | "failed" | string;
  exit_code: number | null;
  diagnosis: string;
}

export interface SmartProtonLaunchResult {
  appid_u32: number;
  app_name: string;
  exe_path: string;
  launched: boolean;
  selected_proton_tool: string | null;
  selected_proton_name: string | null;
  used_sniper_runtime: boolean;
  pid: number | null;
  tried_tools: ProtonLaunchAttempt[];
  diagnosis_summary: string;
  log_excerpt: string;
  log_path: string | null;
  needs_proton_install: boolean;
  needs_sniper_install: boolean;
  recommended_steam_install_appid: number | null;
  message: string;
}

export interface InstallSteamRuntimeResult {
  appid: number;
  steam_uri: string;
  message: string;
}

export interface CommunityProtonInstallProgress {
  active: boolean;
  runtime_id: string;
  version: string;
  source_used: string;
  part_index: number;
  part_count: number;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  speed_bps: number;
  stage:
    | "idle"
    | "fetching_manifest"
    | "downloading"
    | "verifying"
    | "extracting"
    | "binding"
    | "done"
    | "error"
    | string;
  message: string;
  error: string | null;
}

export interface InstallCommunityProtonResult {
  runtime_id: string;
  tool_id: string;
  display_name: string;
  version: string;
  install_dir: string;
  source_used: string;
  sha256_verified: boolean;
  bound_appid_u32: number | null;
  steam_restarted: boolean;
  message: string;
}

export interface GameCrashDiagnosis {
  appid_u32: number;
  found_logs: boolean;
  detected_issue_code:
    | "none"
    | "genshin_cn_mhypbase_crypt32"
    | "hoyokprotect_c0000355"
    | "oom"
    | "x11_session_closed"
    | "unknown"
    | string;
  summary: string;
  recommendation: string;
  recommend_install_dwproton: boolean;
  log_files_checked: string[];
  excerpt: string;
}

export interface CleanProtonLogsResult {
  removed_files: number;
  freed_bytes: number;
  message: string;
}

export interface ApplyGameDisplayFixResult {
  appid_u32: number;
  wine_borderless_written: boolean;
  borderless_launch_options: string | null;
  steam_restarted: boolean;
  message: string;
}

// ==================== Stateful Preview-Mode Fixtures (!isTauriRuntime) ====================

const MOCK_RECIPES: GameRecipe[] = [
  {
    id: "genshin-impact",
    name: "《原神》",
    subtitle: "官方米哈游启动器 (HoYoPlay) + 原生 Proton 合规游玩引导 · 国服官服首选",
    featured: true,
    roadmap_only: false,
    compat_tier: "stock_proton_playable",
    compat_label: "原生 Proton 可玩（零破解）",
    disk_required_gb: 140,
    default_edition_id: "cn-official",
    recommended_proton_order: [
      "proton_experimental",
      "proton_10",
      "proton_11",
      "proton_9",
      "GE-Proton",
    ],
    recommended_install_subpath: "Games/GenshinImpact",
    editions: [
      {
        id: "cn-official",
        label: "国服官服 · 天空岛",
        badge: "推荐 · 国内直连满速",
        recommended: true,
        compat_tier: "stock_proton_playable",
        official_url: "https://ys.mihoyo.com/",
        expected_exe_names: ["launcher.exe", "YuanShen.exe"],
        recommended_shortcut_name: "原神 (国服官服)",
        disk_required_gb: 140,
        network_note: "国内 Wi-Fi 直连满速下载与登录（官方国内 CDN）",
        summary:
          "使用官方米哈游启动器（HoYoPlay 国服版）配合 Steam 原生 Proton / GE-Proton 直接运行，无需任何反作弊绕过或补丁；Steam Deck 1280×800 中画质约 40–55 FPS，低画质可稳 60 FPS。",
        caveats: [
          "游戏本体约 100–130 GB，安装与解压需预留至少 140 GB 可用空间。",
          "安装时务必改到外置路径（如 Z:\\home\\deck\\Games\\GenshinImpact 或 TF 卡 Z:\\run\\media\\mmcblk0p1\\Games\\GenshinImpact），切勿装在默认 C 盘（compatdata 内）！",
          "大版本更新后若遇 c0000355 或启动器白屏，在下方快捷方式一键切换 Proton Experimental / Proton 10 / GE-Proton 即可。",
        ],
        supports_proton_install: true,
        supports_cloud_shortcut: false,
      },
      {
        id: "cn-cloud",
        label: "《云·原神》 · 免 120 GB",
        badge: "官方云游戏 · 官服通行证",
        recommended: false,
        compat_tier: "cloud_web_alternative",
        official_url: "https://ys.mihoyo.com/cloud/",
        expected_exe_names: [],
        recommended_shortcut_name: "云·原神 (官方云游戏)",
        disk_required_gb: 1,
        network_note: "仅支持官服米哈游通行证（不支持 B 服），建议 5GHz Wi-Fi 稳定网络",
        summary:
          "内置硬盘与 TF 卡不足 140 GB 时的官方零空间方案：一键将官方《云·原神》网页版注册为 Steam 非 Steam 快捷方式（自动调用 Chrome/Edge Flatpak 应用窗口模式）。",
        caveats: [
          "官方免费时长规则：首次登录赠 5 小时（300 分钟），每日登录赠 15 分钟（累计上限 600 分钟）；大月卡「珍珠之歌」亦赠 30 天畅玩卡。",
          "Linux 浏览器原生手柄接口兼容性较弱，建议在 Steam 控制器模板选择键鼠映射；若需原生 XInput 手柄体验，可用下方「通用 Windows 导入」通过 Proton 运行约 100 MB 的官方 Windows 版《云·原神》客户端。",
        ],
        supports_proton_install: false,
        supports_cloud_shortcut: true,
      },
      {
        id: "global",
        label: "国际服 (Global)",
        badge: "HoYoPlay Global",
        recommended: false,
        compat_tier: "stock_proton_playable",
        official_url: "https://genshin.hoyoverse.com/",
        expected_exe_names: ["launcher.exe", "GenshinImpact.exe"],
        recommended_shortcut_name: "Genshin Impact (国际服)",
        disk_required_gb: 140,
        network_note: "国内直连海外节点下载与登录可能较慢，需依赖用户自有合规网络环境",
        summary:
          "使用官方 HoYoPlay 国际服启动器与原生 Proton / GE-Proton 运行，同样推荐将游戏安装至外置目录（~/Games 或 microSD 卡）防止前缀删除丢数据。",
        caveats: [
          "与国服官服账号不互通；安装解压同样需预留 140 GB 空间。",
          "安装完成后可一键将快捷方式切换为 launcher.exe 或直启 GenshinImpact.exe。",
        ],
        supports_proton_install: true,
        supports_cloud_shortcut: false,
      },
      {
        id: "cn-bilibili",
        label: "国服 B 服 · 世界树",
        badge: "原生 Proton 兼容受限",
        recommended: false,
        compat_tier: "stock_proton_caveats",
        official_url: "https://www.biligame.com/detail/?id=105667",
        expected_exe_names: [],
        recommended_shortcut_name: "原神 (B 服)",
        disk_required_gb: 140,
        network_note: "独立服务器与 B 站账号体系，与官服（天空岛）不互通",
        summary:
          "诚实提醒：官方米哈游启动器（国服版）不包含 B 服。B 站官方 PC 客户端依赖 B 站登录 SDK（PCGameSDK.dll）与图形验证码弹窗，在 SteamOS 原生 Proton 下极易登录失败或崩溃。",
        caveats: [
          "LinDeck 严格遵守官方合规红线，绝不提供、不集成任何 DLL 替换、反作弊绕过或非官方第三方启动器。",
          "如需稳定游玩 B 服，建议使用官方 Windows 双系统，或在 Windows 电脑运行 B 服客户端并通过 Steam Remote Play / Moonlight 局域网串流到 Steam Deck。",
        ],
        supports_proton_install: false,
        supports_cloud_shortcut: false,
      },
    ],
    first_boot_checklist: [
      "【60 帧实机黄金画质】设置 → 图像：帧率改 60、垂直同步关闭（游戏模式由 Gamescope 接管，开双层垂直同步掉帧会直接腰斩锁死 30 帧）、渲染精度 0.8–1.0、抗锯齿选 FSR 2（勿选 TAA 防糊）、阴影质量低、体积雾/动态模糊/泛光关闭、人群密度低。",
      "【大版本更新闭环】日常保持 YuanShen.exe 直启；每 6 周大版本来临时，在「大版本更新中心」可选先更新 DW-Proton，再一键原前缀拉起 launcher.exe 下完更新包（免改游戏模式直启、免重启 Steam），关掉启动器回游戏模式即可开玩新版本。",
      "【着色器编译与防丢 120 GB】刚装完或大版本更新后前 5–10 分钟会编译 Vulkan 着色器（机身偏热属正常，编完即回稳）；切勿将本体装在默认 C 盘（compatdata 内），务必装在外置路径 Z:\\home\\deck\\Games\\GenshinImpact！",
    ],
    gamepad_checklist: [
      "【首次进大世界解锁手柄（必看）】《原神》PC 版首次默认锁死键鼠视角并屏蔽所有手柄按键；此时按机身组合键 STEAM + 十字键左 (←)（即 Esc）立刻弹出派蒙菜单并解锁鼠标指针 → 手指点 设置 → 控制 → 控制设备 → 改为「手柄」，以后自动记住！",
      "【游戏模式原生 Xbox 键位】日常务必在【游戏模式】从 Steam 库启动 YuanShen.exe，控制器布局保持默认「游戏手柄与摇杆触控板」即可 100% 映射为 PC 原生手柄，Steam + X 虚拟键盘与扫码登录也最稳定。",
      "【老机子护正面按键过剧情（原生免插件）】对话内先开自动播放；再进 Steam 控制器设置 → 开启背面握把按钮 → 选 R4 绑定确认键 A → 点齿轮设置开启「切换」+「按住以重复（Turbo）」，频率调至 350–500 ms，按一下自动慢速点剧情、再按一下停止。",
      "【桌面模式应急】桌面运行米哈游启动器若顶部被标题栏裁切，点「修复启动器裁切（无边框）」即可一键消除；若右触控板暂不能移动鼠标，按住 STEAM + 右触控板或长按菜单键 ≡ 3 秒恢复。",
    ],
    caveats: [
      "米哈游尚未提供官方 Linux 原生版本，重大版本更新偶尔会出现短暂 Proton 回归，可通过一键切换 Proton 版本干净解决。",
    ],
  },
  {
    id: "honkai-star-rail",
    name: "《崩坏：星穹铁道》",
    subtitle: "米哈游启动器复用 + 开源 DW-Proton 实机方案 · 含官方零风险《云·星穹铁道》",
    featured: true,
    roadmap_only: false,
    compat_tier: "stock_proton_caveats",
    compat_label: "DW-Proton 可玩 · 含云游戏",
    disk_required_gb: 100,
    default_edition_id: "cn-official",
    recommended_proton_order: ["dwproton", "proton_experimental", "proton_10", "GE-Proton"],
    recommended_install_subpath: "Games/StarRail",
    editions: [
      {
        id: "cn-official",
        label: "国服官服 · 星穹列车",
        badge: "复用米哈游启动器 · DW-Proton",
        recommended: true,
        compat_tier: "stock_proton_caveats",
        official_url: "https://sr.mihoyo.com/",
        expected_exe_names: ["launcher.exe", "StarRail.exe"],
        recommended_shortcut_name: "崩坏：星穹铁道 (国服官服)",
        disk_required_gb: 100,
        network_note: "国内 Wi-Fi 直连满速下载与登录（官方国内 CDN；与《原神》共用米哈游启动器）",
        summary:
          "Steam 商店目前未上架《崩坏：星穹铁道》。若已按《原神》流程安装好米哈游启动器（HoYoPlay）与开源 DW-Proton（11.0-10+），可直接复用已有启动器把游戏本体下载至 Z:\\home\\deck\\Games\\StarRail，再将 StarRail.exe 独立接入 Steam 游戏模式。",
        caveats: [
          "【诚实兼容风险告知】与《原神》不同，Valve 原版 Proton 无法直接通过《星穹铁道》客户端校验；开源 DW-Proton（11.0-10+）内置了 Wine 层签名兼容机制（零修改游戏本体文件、无第三方魔改启动器），但仍属非官方社区兼容方案，理论上存在版本大更新短暂失效或协议风险。零风险玩家建议优先选右侧《云·星穹铁道》。",
          "安装本体约需 85–100 GB 可用空间，务必在米哈游启动器里把安装目录改到外置路径 Z:\\home\\deck\\Games\\StarRail，切勿装在默认 C 盘（compatdata 前缀内）！",
          "装完后日常将 Steam 快捷方式指向 StarRail.exe 直启；每 6 周大版本更新时在本页「大版本更新中心」一键原前缀拉起 launcher.exe 更新即可，免改游戏模式直启配置。",
        ],
        supports_proton_install: true,
        supports_cloud_shortcut: false,
      },
      {
        id: "cn-cloud",
        label: "《云·星穹铁道》 · 零风险免 100 GB",
        badge: "官方零风险 · 官服通行证",
        recommended: false,
        compat_tier: "cloud_web_alternative",
        official_url: "https://sr.mihoyo.com/cloud/",
        expected_exe_names: [],
        recommended_shortcut_name: "云·星穹铁道 (官方云游戏)",
        disk_required_gb: 1,
        network_note: "米哈游官方云端直连，完全共享官服星穹列车账号与存档（不支持 B 服），零封号风险",
        summary:
          "完全免占 100 GB 硬盘、且零任何兼容层协议顾虑的官方方案：一键将官方《云·星穹铁道》网页版注册为 Steam 非 Steam 快捷方式（自动调用 Chrome/Edge Flatpak 应用窗口模式）。",
        caveats: [
          "官方免费时长规则：每个大版本更新均赠 10 小时免费时长；购买 128 元大月卡「无名客的奖章」另赠 42 天畅玩卡。",
          "回合制玩法对网络延迟极度宽容，日常清体力、打模拟宇宙在 5GHz Wi-Fi 下体验极佳。",
        ],
        supports_proton_install: false,
        supports_cloud_shortcut: true,
      },
      {
        id: "global",
        label: "国际服 (Global)",
        badge: "HoYoPlay Global",
        recommended: false,
        compat_tier: "stock_proton_caveats",
        official_url: "https://hsr.hoyoverse.com/",
        expected_exe_names: ["launcher.exe", "StarRail.exe"],
        recommended_shortcut_name: "Honkai: Star Rail (国际服)",
        disk_required_gb: 100,
        network_note: "使用统一国际服 HoYoPlay 启动器；国内直连海外节点较慢，需依赖用户自有合规网络环境",
        summary:
          "使用官方 HoYoPlay 国际服启动器配合开源 DW-Proton（11.0-10+）运行，推荐同样安装至外置目录 Z:\\home\\deck\\Games\\StarRail，并将 StarRail.exe 单独接入 Steam。",
        caveats: [
          "与国服官服账号不互通；请同样留意 DW-Proton Wine 层非官方兼容风险提示。",
          "安装解压同样建议预留 100 GB 可用空间。",
        ],
        supports_proton_install: true,
        supports_cloud_shortcut: false,
      },
      {
        id: "cn-bilibili",
        label: "国服 B 服",
        badge: "原生 Proton 兼容受限",
        recommended: false,
        compat_tier: "stock_proton_caveats",
        official_url: "https://www.biligame.com/detail/?id=108340",
        expected_exe_names: [],
        recommended_shortcut_name: "崩坏：星穹铁道 (B 服)",
        disk_required_gb: 100,
        network_note: "独立 B 站账号体系，与官服米哈游通行证不互通",
        summary:
          "诚实提醒：官方米哈游启动器不包含 B 服。B 站渠道客户端依赖 B 站登录 SDK 与验证码组件，在 SteamOS Proton 下极易闪退或无法登录。",
        caveats: [
          "LinDeck 严格遵守合规红线，绝不提供任何 DLL 替换、反作弊绕过或第三方魔改启动器。",
          "B 服玩家建议使用 Windows 双系统，或通过 Steam Remote Play / Moonlight 从 PC 串流至 Steam Deck。",
        ],
        supports_proton_install: false,
        supports_cloud_shortcut: false,
      },
    ],
    first_boot_checklist: [
      "【60 帧流畅画质预设】设置 → 图像：帧率改为 60、垂直同步关闭（游戏模式由 Gamescope 接管，避免双层同步腰斩锁 30 帧）、渲染精度 0.8–1.0、阴影质量低、光效/反射中、泛光低；星铁回合制负载低于大世界，内置 SSD 可稳跑 60 帧。",
      "【复用米哈游启动器 + 大版本无损更新】若本机已因《原神》安装过米哈游启动器（launcher.exe），直接在本页拉起该启动器切到《星穹铁道》下载到 Z:\\home\\deck\\Games\\StarRail 即可；日常保持 StarRail.exe 直启，每 6 周大版本更新再一键原前缀拉起 launcher.exe 更新。",
      "【保护 100 GB 游戏本体】切勿把游戏装在默认 C 盘（compatdata 前缀内），务必改到外置路径 Z:\\home\\deck\\Games\\StarRail；LinDeck 已将 StarRail.exe 纳入前缀重置防误删白名单，绝不会误删本体。",
    ],
    gamepad_checklist: [
      "【首次进游戏切换手柄（必看）】PC 版首次启动默认键鼠模式；进主界面后按机身组合键 STEAM + 十字键左 (←)（即 Esc）打开手机菜单 → 点右侧齿轮「设置」→「其他设置」→ 将「控制模式」切换为「手柄」，重启或切回画面即生效！",
      "【游戏模式原生 Xbox 键位】日常在【游戏模式】从 Steam 库启动 StarRail.exe，控制器布局保持默认「游戏手柄与摇杆触控板」即可完美适配原生手柄键位（LB/RB 切角色、Y 放秘技、LT/RT 调倍速与自动战斗）。",
      "【自动战斗 + 原生背键省按键】回合制日常清体力可开启游戏内二倍速与自动战斗；如需过剧情自动慢速确认，可沿用 Steam 控制器原生背键 R4 绑定 A 键 + 开启「切换」与「按住以重复（Turbo 400ms）」，零插件护按键。",
    ],
    caveats: [
      "《崩坏：星穹铁道》暂无官方 Linux / Steam 原生版；本地直玩依赖开源 DW-Proton（11.0-10+），大版本更新后若出现短暂失效可同步更新 DW-Proton 或临时使用官方《云·星穹铁道》。",
    ],
  },
  {
    id: "custom-windows-game",
    name: "通用 Windows 游戏 / 启动器导入",
    subtitle: "任意正版 Windows .exe 安装包或已安装游戏一键接入 Steam + Proton + TF 卡挂载 + 手柄映射",
    featured: false,
    roadmap_only: false,
    compat_tier: "stock_proton_playable",
    compat_label: "通用非 Steam 自动化",
    disk_required_gb: 10,
    default_edition_id: "generic-exe",
    recommended_proton_order: ["proton_experimental", "proton_10", "proton_9", "GE-Proton"],
    recommended_install_subpath: "Games",
    editions: [],
    first_boot_checklist: [
      "支持两阶段无缝切换：先导入安装器 .exe 安装到外置目录，再一键切换目标为实际游戏/启动器 .exe，完整保留原 Proton 前缀。",
    ],
    gamepad_checklist: [
      "自动写入 AllowDesktopConfig=0 与 AllowOverlay=1，通过 Steam 启动即可在桌面模式与游戏模式均完整启用 Steam Input 手柄。",
    ],
    caveats: ["带内核级反作弊且未开启 Proton 支持的在线游戏无法通过原生 Proton 运行。"],
  },
  {
    id: "zzz",
    name: "《绝区零》",
    subtitle: "Zenless Zone Zero · 官方 Steam 版已上线 + 官服可玩",
    featured: false,
    roadmap_only: true,
    compat_tier: "native_steam_available",
    compat_label: "Steam 原生已上线",
    disk_required_gb: 110,
    default_edition_id: "steam-native",
    recommended_proton_order: ["proton_experimental", "proton_10"],
    recommended_install_subpath: "Games/ZenlessZoneZero",
    editions: [],
    first_boot_checklist: [],
    gamepad_checklist: [],
    caveats: [
      "已于 2026 年 6 月随 v3.0 正式登陆 Steam 商店（Steam Deck Playable 认证且支持跨平台存档）；国服官服也可沿用米哈游启动器 + 原生 Proton 方案，后续将作为独立游戏卡片接入。",
    ],
  },
  {
    id: "wuthering-waves",
    name: "《鸣潮》",
    subtitle: "Wuthering Waves · ACE 反作弊兼容波动提示",
    featured: false,
    roadmap_only: true,
    compat_tier: "stock_proton_caveats",
    compat_label: "ACE 反作弊易波动",
    disk_required_gb: 80,
    default_edition_id: "caveats",
    recommended_proton_order: ["proton_experimental", "proton_10"],
    recommended_install_subpath: "Games/WutheringWaves",
    editions: [],
    first_boot_checklist: [],
    gamepad_checklist: [],
    caveats: [
      "游戏采用 Anti-Cheat Expert (ACE) 反作弊；即便登陆 Steam，原生 Proton 在版本大更新后仍容易出现兼容中断，特此如实标注以免浪费时间与流量。",
    ],
  },
];

function mockSteamUri(appidU32: number): string {
  const id64 = (BigInt(appidU32 >>> 0) << 32n) | 0x02000000n;
  return `steam://rungameid/${id64.toString()}`;
}

let mockManagedShortcuts: ManagedGameShortcut[] = [
  {
    appid_u32: 2847912345,
    rungameid: 12231687314700075008,
    steam_uri: mockSteamUri(2847912345),
    app_name: "原神 (国服官服)",
    exe_path: "/run/media/mmcblk0p1/Games/GenshinImpact/launcher.exe",
    start_dir: "/run/media/mmcblk0p1/Games/GenshinImpact",
    launch_options: "STEAM_COMPAT_MOUNTS=/run/media/ %command%",
    proton_tool: "proton_experimental",
    has_microsd_mount: true,
    allow_desktop_config: false,
    allow_overlay: true,
    recipe_id: "genshin-impact",
    edition_id: "cn-official",
    is_installer_target: false,
    is_cloud_shortcut: false,
    desktop_shortcut_exists: true,
    compatdata_exists: true,
    compatdata_path: "/home/deck/.local/share/Steam/steamapps/compatdata/2847912345",
    exe_exists: true,
    proton_is_installed: true,
    has_dead_microsd_mount: false,
    needs_auto_repair: false,
    launch_issues: [],
    tags: ["LinDeck", "原神"],
    wine_borderless_applied: false,
    has_borderless_window_args: false,
    needs_dwproton_for_cn_genshin: true,
    needs_dwproton_for_hsr: false,
  },
];

let mockDwProtonInstalled = false;
let mockProtonLogsFiles = 2;
let mockProtonLogsBytes = 40_580_000;

function buildMockOverview(): GameHubOverview {
  return {
    checked_at: new Date().toISOString(),
    steam_root: "/home/deck/.local/share/Steam",
    steam_running: true,
    accounts: [
      {
        account_id: "102938475",
        persona_name: "DeckPlayer",
        most_recent: true,
        timestamp: Math.floor(Date.now() / 1000) - 600,
        shortcuts_vdf_path: "/home/deck/.local/share/Steam/userdata/102938475/config/shortcuts.vdf",
        shortcuts_exists: true,
      },
    ],
    active_account_id: "102938475",
    proton_tools: [
      ...(mockDwProtonInstalled
        ? [
            {
              tool_id: "dwproton-11.0-18",
              display_name: "dwproton-11.0-18",
              source: "custom_compat_tool",
              installed: true,
              recommended: true,
              install_path: "/home/deck/.local/share/Steam/compatibilitytools.d/dwproton-11.0-18",
              steam_appid: null,
              notes:
                "开源社区 DW-Proton（含上游 Wine crypt32.dll 证书排序修复），彻底解决《原神》国服约 1 分钟 mhypbase 闪退（零反作弊绕过）",
            },
          ]
        : []),
      {
        tool_id: "proton_experimental",
        display_name: "Proton Experimental",
        source: "valve_builtin",
        installed: true,
        recommended: !mockDwProtonInstalled,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton - Experimental",
        steam_appid: 1493710,
        notes: "Valve 官方滚动测试分支；通用单机兼容性好（注：《原神》国服当前请优先一键安装 DW-Proton）",
      },
      {
        tool_id: "proton_10",
        display_name: "Proton 10.0",
        source: "valve_builtin",
        installed: true,
        recommended: false,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton 10.0",
        steam_appid: 3658110,
        notes: "Valve 官方 Proton 10 稳定分支，适合作为 Experimental 回归时的首选回退",
      },
      {
        tool_id: "proton_11",
        display_name: "Proton 11.0",
        source: "valve_builtin",
        installed: true,
        recommended: false,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton 11.0",
        steam_appid: 4628710,
        notes: "Valve 官方 Proton 11 新一代分支",
      },
      {
        tool_id: "proton_9",
        display_name: "Proton 9.0",
        source: "valve_builtin",
        installed: true,
        recommended: false,
        install_path: "/home/deck/.local/share/Steam/steamapps/common/Proton 9.0",
        steam_appid: 2805730,
        notes: "Valve 官方经典长期稳定分支",
      },
      {
        tool_id: "GE-Proton9-27",
        display_name: "GE-Proton9-27",
        source: "custom_compat_tool",
        installed: true,
        recommended: false,
        install_path: "/home/deck/.local/share/Steam/compatibilitytools.d/GE-Proton9-27",
        steam_appid: null,
        notes: "社区维护 GE-Proton，内置丰富视频解码与 WebView2 补丁，对米哈游启动器兼容性极佳",
      },
    ],
    recommended_proton_tool: mockDwProtonInstalled ? "dwproton-11.0-18" : "proton_experimental",
    has_any_installed_proton: true,
    has_dwproton_installed: mockDwProtonInstalled,
    installed_dwproton_tool_id: mockDwProtonInstalled ? "dwproton-11.0-18" : null,
    installed_dwproton_display_name: mockDwProtonInstalled ? "dwproton-11.0-18" : null,
    proton_logs_file_count: mockProtonLogsFiles,
    proton_logs_total_bytes: mockProtonLogsBytes,
    sniper_runtime_installed: true,
    sniper_entry_point:
      "/home/deck/.local/share/Steam/steamapps/common/SteamLinuxRuntime_sniper/_v2-entry-point",
    has_removable_storage: true,
    storage_volumes: [
      {
        letter: "C:",
        label: "用户主盘 (内置 SSD)",
        mount_path: "/home/deck",
        kind: "ssd",
        is_removable: false,
        total_bytes: 472_000_000_000,
        available_bytes: 164_926_744_166,
        meets_genshin_req: true,
        recommended_linux_install_path: "/home/deck/Games/GenshinImpact",
        recommended_wine_install_path: "Z:\\home\\deck\\Games\\GenshinImpact",
      },
      {
        letter: "D:",
        label: "microSD 卡 (mmcblk0p1)",
        mount_path: "/run/media/mmcblk0p1",
        kind: "microsd",
        is_removable: true,
        total_bytes: 511_000_000_000,
        available_bytes: 266_717_469_081,
        meets_genshin_req: true,
        recommended_linux_install_path: "/run/media/mmcblk0p1/Games/GenshinImpact",
        recommended_wine_install_path: "Z:\\run\\media\\mmcblk0p1\\Games\\GenshinImpact",
      },
    ],
    any_volume_meets_genshin_req: true,
    recommended_install_volume: "Z:\\run\\media\\mmcblk0p1\\Games\\GenshinImpact",
    detected_installers: [
      {
        kind: "installer",
        recipe_hint: "hoyoplay",
        edition_hint: "cn-official",
        label: "检测到官方安装包 · miHoYoLauncher_install_1.4.0.exe",
        file_name: "miHoYoLauncher_install_1.4.0.exe",
        path: "/home/deck/Downloads/miHoYoLauncher_install_1.4.0.exe",
        parent_dir: "/home/deck/Downloads",
        size_bytes: 94_371_840,
        inside_compatdata: false,
        recommended_shortcut_name: "原神 (国服官服)",
      },
    ],
    detected_installations: [
      {
        kind: "launcher",
        recipe_hint: "hoyoplay",
        edition_hint: "cn-official",
        label: "官方米哈游启动器 (launcher.exe)",
        file_name: "launcher.exe",
        path: "/run/media/mmcblk0p1/Games/GenshinImpact/launcher.exe",
        parent_dir: "/run/media/mmcblk0p1/Games/GenshinImpact",
        size_bytes: 18_432_000,
        inside_compatdata: false,
        recommended_shortcut_name: "原神 (国服官服)",
      },
      {
        kind: "game_exe",
        recipe_hint: "genshin-impact",
        edition_hint: "cn-official",
        label: "国服官服本体直启 (YuanShen.exe)",
        file_name: "YuanShen.exe",
        path: "/run/media/mmcblk0p1/Games/GenshinImpact/Genshin Impact Game/YuanShen.exe",
        parent_dir: "/run/media/mmcblk0p1/Games/GenshinImpact/Genshin Impact Game",
        size_bytes: 34_603_008,
        inside_compatdata: false,
        recommended_shortcut_name: "原神 (国服官服)",
      },
    ],
    managed_shortcuts: mockManagedShortcuts.map((s) => ({ ...s, tags: [...s.tags] })),
    cloud_browsers: [
      {
        app_id: "com.google.Chrome",
        display_name: "Google Chrome (Flatpak)",
        installed: true,
      },
      {
        app_id: "com.microsoft.Edge",
        display_name: "Microsoft Edge (Flatpak)",
        installed: false,
      },
      {
        app_id: "org.chromium.Chromium",
        display_name: "Chromium (Flatpak)",
        installed: false,
      },
    ],
    recipes: MOCK_RECIPES,
  };
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function mockHashAppId(seed: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return ((h >>> 0) | 0x80000000) >>> 0;
}

// ==================== Public IPC Wrappers ====================

export async function inspectGameHub(): Promise<GameHubOverview> {
  if (isTauriRuntime()) {
    return invoke<GameHubOverview>("inspect_game_hub");
  }
  await delay(140);
  return buildMockOverview();
}

export async function openGameOfficialUrl(params: {
  recipeId: string;
  editionId: string;
}): Promise<OpenOfficialUrlResult> {
  if (isTauriRuntime()) {
    return invoke<OpenOfficialUrlResult>("open_game_official_url", {
      recipeId: params.recipeId,
      editionId: params.editionId,
    });
  }
  await delay(120);
  const recipe = MOCK_RECIPES.find((r) => r.id === params.recipeId);
  const edition = recipe?.editions.find((e) => e.id === params.editionId);
  const url = edition?.official_url ?? "https://ys.mihoyo.com/";
  if (typeof window !== "undefined") {
    window.open(url, "_blank", "noopener,noreferrer");
  }
  return {
    recipe_id: params.recipeId,
    edition_id: params.editionId,
    url,
    message: `已在浏览器打开官方页面：${url}`,
  };
}

export async function registerNonSteamGame(
  req: RegisterNonSteamGameRequest,
): Promise<RegisterNonSteamGameResult> {
  if (isTauriRuntime()) {
    return invoke<RegisterNonSteamGameResult>("register_non_steam_game", { req });
  }
  await delay(240);
  const appid = mockHashAppId(`${req.exe_path}:${req.app_name}`);
  const launchOpts = req.enable_microsd_mount
    ? req.extra_launch_options?.trim()
      ? `STEAM_COMPAT_MOUNTS=/run/media/ ${req.extra_launch_options.trim()}`
      : "STEAM_COMPAT_MOUNTS=/run/media/ %command%"
    : (req.extra_launch_options?.trim() ?? "");
  const startDir = req.exe_path.includes("/")
    ? req.exe_path.slice(0, req.exe_path.lastIndexOf("/")) || "/home/deck"
    : "/home/deck";
  const lower = req.exe_path.toLowerCase();
  const isInstaller = lower.includes("install") || lower.includes("setup");

  const next: ManagedGameShortcut = {
    appid_u32: appid,
    rungameid: appid * 4294967296 + 33554432,
    steam_uri: mockSteamUri(appid),
    app_name: req.app_name,
    exe_path: req.exe_path,
    start_dir: startDir,
    launch_options: launchOpts,
    proton_tool: req.proton_tool,
    has_microsd_mount: req.enable_microsd_mount,
    allow_desktop_config: false,
    allow_overlay: true,
    recipe_id: req.recipe_id,
    edition_id: req.edition_id,
    is_installer_target: isInstaller,
    is_cloud_shortcut: false,
    desktop_shortcut_exists: req.create_desktop_shortcut,
    compatdata_exists: false,
    compatdata_path: null,
    exe_exists: true,
    proton_is_installed: true,
    has_dead_microsd_mount: false,
    needs_auto_repair: false,
    launch_issues: [],
    tags:
      req.recipe_id === "genshin-impact"
        ? ["LinDeck", "原神"]
        : req.recipe_id === "honkai-star-rail"
          ? ["LinDeck", "星穹铁道"]
          : ["LinDeck"],
    wine_borderless_applied: false,
    has_borderless_window_args: launchOpts.includes("-popupwindow"),
    needs_dwproton_for_cn_genshin:
      req.recipe_id === "genshin-impact" &&
      req.edition_id === "cn-official" &&
      !req.proton_tool.toLowerCase().includes("dwproton"),
    needs_dwproton_for_hsr:
      req.recipe_id === "honkai-star-rail" && !req.proton_tool.toLowerCase().includes("dwproton"),
  };

  mockManagedShortcuts = [
    next,
    ...mockManagedShortcuts.filter((s) => s.appid_u32 !== appid),
  ];

  return {
    appid_u32: next.appid_u32,
    rungameid: next.rungameid,
    app_name: next.app_name,
    exe_path: next.exe_path,
    proton_tool: req.proton_tool,
    launch_options: launchOpts,
    account_id: req.account_id ?? "102938475",
    shortcuts_vdf_path: "/home/deck/.local/share/Steam/userdata/102938475/config/shortcuts.vdf",
    config_vdf_path: "/home/deck/.local/share/Steam/config/config.vdf",
    steam_was_running: true,
    steam_restarted: req.restart_steam,
    needs_steam_restart: !req.restart_steam,
    desktop_shortcut_path: req.create_desktop_shortcut
      ? `/home/deck/Desktop/${req.app_name}.desktop`
      : null,
    message: `已将「${req.app_name}」写入 Steam 并绑定 ${req.proton_tool}（预览模式模拟）`,
  };
}

export async function retargetNonSteamShortcut(params: {
  appidU32: number;
  newExePath: string;
  newName: string | null;
  accountId: string | null;
  restartSteam: boolean;
}): Promise<RegisterNonSteamGameResult> {
  if (isTauriRuntime()) {
    return invoke<RegisterNonSteamGameResult>("retarget_non_steam_shortcut", {
      appidU32: params.appidU32,
      newExePath: params.newExePath,
      newName: params.newName,
      accountId: params.accountId,
      restartSteam: params.restartSteam,
    });
  }
  await delay(200);
  const existing = mockManagedShortcuts.find((s) => s.appid_u32 === params.appidU32);
  if (!existing) {
    throw new Error(`未找到 AppID ${params.appidU32} 对应的快捷方式`);
  }
  const finalName = params.newName?.trim() || existing.app_name;
  const startDir = params.newExePath.includes("/")
    ? params.newExePath.slice(0, params.newExePath.lastIndexOf("/")) || existing.start_dir
    : existing.start_dir;
  const lower = params.newExePath.toLowerCase();
  const isInstaller = lower.includes("install") || lower.includes("setup");

  mockManagedShortcuts = mockManagedShortcuts.map((s) =>
    s.appid_u32 === params.appidU32
      ? {
          ...s,
          app_name: finalName,
          exe_path: params.newExePath,
          start_dir: startDir,
          is_installer_target: isInstaller,
        }
      : s,
  );

  return {
    appid_u32: existing.appid_u32,
    rungameid: existing.rungameid,
    app_name: finalName,
    exe_path: params.newExePath,
    proton_tool: existing.proton_tool ?? "proton_experimental",
    launch_options: existing.launch_options,
    account_id: params.accountId ?? "102938475",
    shortcuts_vdf_path: "/home/deck/.local/share/Steam/userdata/102938475/config/shortcuts.vdf",
    config_vdf_path: "/home/deck/.local/share/Steam/config/config.vdf",
    steam_was_running: true,
    steam_restarted: params.restartSteam,
    needs_steam_restart: !params.restartSteam,
    desktop_shortcut_path: null,
    message: `已无损切换「${finalName}」启动目标（保留原 AppID ${existing.appid_u32} 与 Proton 前缀）`,
  };
}

export async function updateGameProtonTool(params: {
  appidU32: number;
  protonToolName: string;
  restartSteam: boolean;
}): Promise<UpdateProtonToolResult> {
  if (isTauriRuntime()) {
    return invoke<UpdateProtonToolResult>("update_game_proton_tool", {
      appidU32: params.appidU32,
      protonToolName: params.protonToolName,
      restartSteam: params.restartSteam,
    });
  }
  await delay(180);
  mockManagedShortcuts = mockManagedShortcuts.map((s) =>
    s.appid_u32 === params.appidU32 ? { ...s, proton_tool: params.protonToolName } : s,
  );
  return {
    appid_u32: params.appidU32,
    proton_tool: params.protonToolName,
    config_vdf_path: "/home/deck/.local/share/Steam/config/config.vdf",
    steam_was_running: true,
    steam_restarted: params.restartSteam,
    needs_steam_restart: !params.restartSteam,
    message: `已将 AppID ${params.appidU32} 的 Proton 兼容层切换为 ${params.protonToolName}`,
  };
}

export async function launchManagedGame(appidU32: number): Promise<LaunchGameResult> {
  if (isTauriRuntime()) {
    return invoke<LaunchGameResult>("launch_managed_game", { appidU32 });
  }
  await delay(150);
  const entry = mockManagedShortcuts.find((s) => s.appid_u32 === appidU32);
  const rungameid = entry?.rungameid ?? appidU32 * 4294967296 + 33554432;
  const uri = entry?.steam_uri ?? mockSteamUri(appidU32);
  return {
    appid_u32: appidU32,
    rungameid,
    steam_uri: uri,
    message: `已通过 Steam Input 启动游戏（${uri}），手柄映射已激活（预览模式）`,
  };
}

export async function repairManagedGameShortcut(params: {
  appidU32: number;
  preferredProton: string | null;
  resetPrefix: boolean;
  accountId: string | null;
  restartSteam: boolean;
}): Promise<RepairGameShortcutResult> {
  if (isTauriRuntime()) {
    return invoke<RepairGameShortcutResult>("repair_managed_game_shortcut", {
      appidU32: params.appidU32,
      preferredProton: params.preferredProton,
      resetPrefix: params.resetPrefix,
      accountId: params.accountId,
      restartSteam: params.restartSteam,
    });
  }
  await delay(260);
  const existing = mockManagedShortcuts.find((s) => s.appid_u32 === params.appidU32);
  const targetProton = params.preferredProton || "proton_experimental";
  mockManagedShortcuts = mockManagedShortcuts.map((s) =>
    s.appid_u32 === params.appidU32
      ? {
          ...s,
          proton_tool: targetProton,
          proton_is_installed: true,
          has_dead_microsd_mount: false,
          needs_auto_repair: false,
          launch_issues: [],
        }
      : s,
  );
  return {
    appid_u32: params.appidU32,
    app_name: existing?.app_name ?? "原神 (国服官服)",
    proton_tool: targetProton,
    launch_options: "",
    fixed_items: [
      "已清理失效的 STEAM_COMPAT_MOUNTS 启动项",
      `已校验并绑定已安装的 ${targetProton}`,
    ],
    prefix_reset: params.resetPrefix,
    steam_restarted: params.restartSteam,
    needs_steam_restart: !params.restartSteam,
    message: `已完成「${existing?.app_name ?? "原神"}」一键自动修复（预览模式）`,
  };
}

export async function launchGameSmartProton(params: {
  appidU32: number;
  preferredProton: string | null;
  accountId: string | null;
  autoFallback: boolean;
}): Promise<SmartProtonLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<SmartProtonLaunchResult>("launch_game_smart_proton", {
      appidU32: params.appidU32,
      preferredProton: params.preferredProton,
      accountId: params.accountId,
      autoFallback: params.autoFallback,
    });
  }
  await delay(420);
  const existing = mockManagedShortcuts.find((s) => s.appid_u32 === params.appidU32);
  const tool = params.preferredProton || existing?.proton_tool || "proton_experimental";
  return {
    appid_u32: params.appidU32,
    app_name: existing?.app_name ?? "原神 (国服官服)",
    exe_path: existing?.exe_path ?? "/home/deck/Downloads/yuanshen_setup_20261027.exe",
    launched: true,
    selected_proton_tool: tool,
    selected_proton_name: "Proton Experimental",
    used_sniper_runtime: true,
    pid: 18422,
    tried_tools: [
      {
        tool_id: tool,
        display_name: "Proton Experimental",
        used_sniper: true,
        status: "running",
        exit_code: null,
        diagnosis: "已通过 Proton Experimental 成功拉起运行（PID 18422）",
      },
    ],
    diagnosis_summary: "已使用 Proton Experimental 成功启动，窗口正在初始化（预览模式）。",
    log_excerpt: "",
    log_path: "/home/deck/.local/share/lindeck/proton-logs/lindeck-launch-2847912345.log",
    needs_proton_install: false,
    needs_sniper_install: false,
    recommended_steam_install_appid: null,
    message: "已通过 Proton Experimental 成功拉起运行（预览模式）",
  };
}

export async function installSteamRuntimeTool(appid: number): Promise<InstallSteamRuntimeResult> {
  if (isTauriRuntime()) {
    return invoke<InstallSteamRuntimeResult>("install_steam_runtime_tool", { appid });
  }
  await delay(180);
  return {
    appid,
    steam_uri: `steam://install/${appid}`,
    message: `已拉起 Steam 安装运行时 ${appid}（预览模式）`,
  };
}

export async function registerCloudWebShortcut(params: {
  recipeId: string;
  displayName: string;
  accountId: string | null;
  restartSteam: boolean;
  createDesktopShortcut: boolean;
}): Promise<CloudShortcutResult> {
  if (isTauriRuntime()) {
    return invoke<CloudShortcutResult>("register_cloud_web_shortcut", {
      recipeId: params.recipeId,
      displayName: params.displayName,
      accountId: params.accountId,
      restartSteam: params.restartSteam,
      createDesktopShortcut: params.createDesktopShortcut,
    });
  }
  await delay(220);
  const isHsr = params.recipeId === "honkai-star-rail";
  const cloudUrl = isHsr ? "https://sr.mihoyo.com/cloud/" : "https://ys.mihoyo.com/cloud/";
  const name =
    params.displayName.trim() || (isHsr ? "云·星穹铁道 (官方云游戏)" : "云·原神 (官方云游戏)");
  const appid = mockHashAppId(`cloud:${params.recipeId}:${name}`);
  const rungameid = appid * 4294967296 + 33554432;
  const entry: ManagedGameShortcut = {
    appid_u32: appid,
    rungameid,
    steam_uri: mockSteamUri(appid),
    app_name: name,
    exe_path: "/usr/bin/flatpak",
    start_dir: "/usr/bin",
    launch_options: `run com.google.Chrome --app=${cloudUrl}`,
    proton_tool: null,
    has_microsd_mount: false,
    allow_desktop_config: false,
    allow_overlay: true,
    recipe_id: isHsr ? "honkai-star-rail" : "genshin-impact",
    edition_id: "cn-cloud",
    is_installer_target: false,
    is_cloud_shortcut: true,
    desktop_shortcut_exists: params.createDesktopShortcut,
    compatdata_exists: false,
    compatdata_path: null,
    exe_exists: true,
    proton_is_installed: true,
    has_dead_microsd_mount: false,
    needs_auto_repair: false,
    launch_issues: [],
    tags: ["LinDeck", "CloudGame"],
    wine_borderless_applied: false,
    has_borderless_window_args: false,
    needs_dwproton_for_cn_genshin: false,
    needs_dwproton_for_hsr: false,
  };
  mockManagedShortcuts = [
    ...mockManagedShortcuts.filter((s) => s.appid_u32 !== appid),
    entry,
  ];
  return {
    mode: "steam_shortcut",
    browser_app_id: "com.google.Chrome",
    appid_u32: appid,
    rungameid,
    url: cloudUrl,
    steam_restarted: params.restartSteam,
    needs_steam_restart: !params.restartSteam,
    desktop_shortcut_path: params.createDesktopShortcut
      ? `/home/deck/Desktop/${name}.desktop`
      : null,
    message: `已通过 Google Chrome (Flatpak) 将「${name}」注册为 Steam 云游戏快捷方式`,
  };
}

export async function createGameDesktopShortcut(params: {
  appidU32: number;
  displayName: string;
}): Promise<DesktopShortcutResult> {
  if (isTauriRuntime()) {
    return invoke<DesktopShortcutResult>("create_game_desktop_shortcut", {
      appidU32: params.appidU32,
      displayName: params.displayName,
    });
  }
  await delay(160);
  const entry = mockManagedShortcuts.find((s) => s.appid_u32 === params.appidU32);
  const uri = entry?.steam_uri ?? mockSteamUri(params.appidU32);
  mockManagedShortcuts = mockManagedShortcuts.map((s) =>
    s.appid_u32 === params.appidU32 ? { ...s, desktop_shortcut_exists: true } : s,
  );
  return {
    desktop_path: `/home/deck/Desktop/${params.displayName}.desktop`,
    menu_path: `/home/deck/.local/share/applications/lindeck-game-${params.appidU32}.desktop`,
    icon_path: null,
    exec_target: `steam ${uri}`,
    trusted_applied: true,
    message: `已为「${params.displayName}」生成桌面图标与开始菜单快捷方式（Steam Input 手柄已启用）`,
  };
}

let mockDownloadProgress: GameInstallerDownloadProgress = {
  active: false,
  recipe_id: "",
  edition_id: "",
  file_name: "",
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  speed_bps: 0,
  stage: "idle",
  message: "",
  error: null,
};

export async function getGameInstallerDownloadProgress(): Promise<GameInstallerDownloadProgress> {
  if (isTauriRuntime()) {
    return invoke<GameInstallerDownloadProgress>("get_game_installer_download_progress");
  }
  return { ...mockDownloadProgress };
}

export async function downloadGameOfficialInstaller(params: {
  recipeId: string;
  editionId: string;
}): Promise<DownloadOfficialInstallerResult> {
  if (isTauriRuntime()) {
    return invoke<DownloadOfficialInstallerResult>("download_game_official_installer", {
      recipeId: params.recipeId,
      editionId: params.editionId,
    });
  }
  const isGlobal = params.editionId === "global";
  const isHsr = params.recipeId === "honkai-star-rail";
  const fileName = isGlobal
    ? "GenshinImpact_install_20261027_hoyoverse.exe"
    : isHsr
      ? "StarRail_setup_1.20.1.392.exe"
      : "yuanshen_setup_20261027.exe";
  const totalBytes = isGlobal ? 229_659_960 : isHsr ? 242_810_240 : 236_005_344;
  const filePath = `/home/deck/Downloads/${fileName}`;
  mockDownloadProgress = {
    active: true,
    recipe_id: params.recipeId,
    edition_id: params.editionId,
    file_name: fileName,
    downloaded_bytes: Math.round(totalBytes * 0.42),
    total_bytes: totalBytes,
    percent: 42,
    speed_bps: 18_400_000,
    stage: "downloading",
    message: `正在直连官方 CDN 下载 ${fileName}…`,
    error: null,
  };
  await delay(420);
  mockDownloadProgress = {
    ...mockDownloadProgress,
    active: false,
    downloaded_bytes: totalBytes,
    percent: 100,
    speed_bps: 0,
    stage: "done",
    message: `已下载官方启动器 ${fileName} 到下载目录！`,
  };
  return {
    recipe_id: params.recipeId,
    edition_id: params.editionId,
    file_name: fileName,
    file_path: filePath,
    size_bytes: totalBytes,
    resolved_url: isGlobal
      ? "https://download-porter.hoyoverse.com/download-porter/2026/11/13/GenshinImpact_install_20261027_hoyoverse.exe"
      : "https://autopatchcn.yuanshen.com/client_app/download/launcher/20261109/mihoyo/yuanshen_setup_20261027.exe",
    reused_existing: false,
    message: `已从官方 CDN 下载 ${fileName} 到 ~/Downloads 并自动填入步骤 2！（预览模式）`,
  };
}

export async function pickGameExePath(startInDownloads = true): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("pick_game_exe_path", { startInDownloads });
  }
  await delay(100);
  return startInDownloads
    ? "/home/deck/Downloads/yuanshen_setup_20261027.exe"
    : "/run/media/mmcblk0p1/Games/GenshinImpact/launcher.exe";
}

let mockProtonInstallProgress: CommunityProtonInstallProgress = {
  active: false,
  runtime_id: "",
  version: "",
  source_used: "",
  part_index: 0,
  part_count: 0,
  downloaded_bytes: 0,
  total_bytes: 0,
  percent: 0,
  speed_bps: 0,
  stage: "idle",
  message: "",
  error: null,
};

export async function getCommunityProtonInstallProgress(): Promise<CommunityProtonInstallProgress> {
  if (isTauriRuntime()) {
    return invoke<CommunityProtonInstallProgress>("get_community_proton_install_progress");
  }
  return { ...mockProtonInstallProgress };
}

export async function installCommunityProtonRuntime(params: {
  runtimeId: string;
  bindAppidU32: number | null;
  restartSteam: boolean;
}): Promise<InstallCommunityProtonResult> {
  if (isTauriRuntime()) {
    return invoke<InstallCommunityProtonResult>("install_community_proton_runtime", {
      runtimeId: params.runtimeId,
      bindAppidU32: params.bindAppidU32,
      restartSteam: params.restartSteam,
    });
  }
  const totalBytes = 342_163_436;
  mockProtonInstallProgress = {
    active: true,
    runtime_id: params.runtimeId,
    version: "11.0-18",
    source_used: "gitcode",
    part_index: 2,
    part_count: 5,
    downloaded_bytes: Math.round(totalBytes * 0.45),
    total_bytes: totalBytes,
    percent: 45,
    speed_bps: 16_800_000,
    stage: "downloading",
    message: "正在从 GitCode 国内源下载 DW-Proton 11.0-18（分片 2/5）…",
    error: null,
  };
  await delay(420);
  mockDwProtonInstalled = true;
  if (params.bindAppidU32 !== null) {
    mockManagedShortcuts = mockManagedShortcuts.map((s) =>
      s.appid_u32 === params.bindAppidU32
        ? {
            ...s,
            proton_tool: "dwproton-11.0-18",
            needs_dwproton_for_cn_genshin: false,
          }
        : s,
    );
  }
  mockProtonInstallProgress = {
    ...mockProtonInstallProgress,
    active: false,
    part_index: 5,
    downloaded_bytes: totalBytes,
    percent: 100,
    speed_bps: 0,
    stage: "done",
    message: "已通过 GitCode 国内源安装开源 dwproton-11.0-18 并自动绑定到《原神》！（预览模式）",
  };
  return {
    runtime_id: params.runtimeId,
    tool_id: "dwproton-11.0-18",
    display_name: "dwproton-11.0-18",
    version: "11.0-18",
    install_dir: "/home/deck/.local/share/Steam/compatibilitytools.d/dwproton-11.0-18",
    source_used: "gitcode",
    sha256_verified: true,
    bound_appid_u32: params.bindAppidU32,
    steam_restarted: params.restartSteam,
    message: mockProtonInstallProgress.message,
  };
}

export async function diagnoseGenshinCrashLogs(appidU32: number): Promise<GameCrashDiagnosis> {
  if (isTauriRuntime()) {
    return invoke<GameCrashDiagnosis>("diagnose_genshin_crash_logs", { appidU32 });
  }
  await delay(180);
  return {
    appid_u32: appidU32,
    found_logs: true,
    detected_issue_code: "genshin_cn_mhypbase_crypt32",
    summary:
      "命中《原神》国服专属 Wine crypt32.dll 证书属性排序缺陷（崩溃栈停在 mhypbase.dll，通常在启动约 1 分钟时触发闪退）",
    recommendation:
      "Valve 原版 Proton（含 Proton 11 / Experimental / Hotfix）当前均未合入此修复。请直接点击「一键国内直连安装并绑定开源 DW-Proton」，无需任何反作弊绕过即可彻底根治！",
    recommend_install_dwproton: !mockDwProtonInstalled,
    log_files_checked: [
      `/home/deck/.local/share/Steam/steamapps/compatdata/${appidU32}/pfx/drive_c/users/steamuser/AppData/LocalLow/miHoYo/原神/output_log.txt`,
    ],
    excerpt:
      "0x00006FFFFC520E03 (mhypbase) (function-name not available)\n0x00006FFFFACD5714 (mhypbase) (function-name not available)\n========== END OF STACKTRACE ===========",
  };
}

export async function cleanProtonLogs(): Promise<CleanProtonLogsResult> {
  if (isTauriRuntime()) {
    return invoke<CleanProtonLogsResult>("clean_proton_logs");
  }
  await delay(140);
  const removed = mockProtonLogsFiles;
  const freed = mockProtonLogsBytes;
  mockProtonLogsFiles = 0;
  mockProtonLogsBytes = 0;
  return {
    removed_files: removed,
    freed_bytes: freed,
    message: `已清理 ${removed} 个 Proton 调试日志文件，释放 ${(freed / (1024 * 1024)).toFixed(1)} MB 空间（预览模式）`,
  };
}

export async function launchGameUpdaterInPrefix(params: {
  appidU32: number;
  updaterExePath: string;
  preferredProton: string | null;
  accountId: string | null;
  ensureBorderless: boolean;
}): Promise<SmartProtonLaunchResult> {
  if (isTauriRuntime()) {
    return invoke<SmartProtonLaunchResult>("launch_game_updater_in_prefix", {
      appidU32: params.appidU32,
      updaterExePath: params.updaterExePath,
      preferredProton: params.preferredProton,
      accountId: params.accountId,
      ensureBorderless: params.ensureBorderless,
    });
  }
  await delay(280);
  const tool = params.preferredProton || (mockDwProtonInstalled ? "dwproton-11.0-18" : "proton_experimental");
  if (params.ensureBorderless) {
    mockManagedShortcuts = mockManagedShortcuts.map((s) =>
      s.appid_u32 === params.appidU32 ? { ...s, wine_borderless_applied: true } : s,
    );
  }
  return {
    appid_u32: params.appidU32,
    app_name: "launcher.exe（原前缀更新器）",
    exe_path: params.updaterExePath,
    launched: true,
    selected_proton_tool: tool,
    selected_proton_name: tool,
    used_sniper_runtime: true,
    pid: 24680,
    tried_tools: [
      {
        tool_id: tool,
        display_name: tool,
        used_sniper: true,
        status: "running",
        exit_code: null,
        diagnosis: `已复用原前缀（AppID ${params.appidU32}）通过 ${tool} 成功拉起米哈游启动器（预览模式）`,
      },
    ],
    diagnosis_summary: `已复用原前缀（AppID ${params.appidU32}）通过 ${tool} 拉起「launcher.exe」！更新完成后关闭启动器窗口即可直接切回【游戏模式】游玩新版本，无需修改快捷方式或重启 Steam。`,
    log_excerpt: "",
    log_path: null,
    needs_proton_install: false,
    needs_sniper_install: false,
    recommended_steam_install_appid: null,
    message: `已原前缀拉起米哈游启动器更新（保留游戏模式 YuanShen.exe 直启）`,
  };
}

export async function applyGameDisplayFix(params: {
  appidU32: number;
  disableWineWindowDecorations: boolean;
  enableUnityBorderless1280x800: boolean | null;
  accountId: string | null;
  restartSteam: boolean;
}): Promise<ApplyGameDisplayFixResult> {
  if (isTauriRuntime()) {
    return invoke<ApplyGameDisplayFixResult>("apply_game_display_fix", {
      appidU32: params.appidU32,
      disableWineWindowDecorations: params.disableWineWindowDecorations,
      enableUnityBorderless1280x800: params.enableUnityBorderless1280x800,
      accountId: params.accountId,
      restartSteam: params.restartSteam,
    });
  }
  await delay(200);
  mockManagedShortcuts = mockManagedShortcuts.map((s) =>
    s.appid_u32 === params.appidU32
      ? {
          ...s,
          wine_borderless_applied:
            params.disableWineWindowDecorations || s.wine_borderless_applied,
          has_borderless_window_args:
            params.enableUnityBorderless1280x800 ?? s.has_borderless_window_args,
        }
      : s,
  );
  return {
    appid_u32: params.appidU32,
    wine_borderless_written: params.disableWineWindowDecorations,
    borderless_launch_options:
      params.enableUnityBorderless1280x800 === true
        ? "-popupwindow -screen-fullscreen 0 -screen-width 1280 -screen-height 800"
        : params.enableUnityBorderless1280x800 === false
          ? ""
          : null,
    steam_restarted: params.restartSteam,
    message: "已应用 Wine 无边框防裁切与显示配置（预览模式）",
  };
}
