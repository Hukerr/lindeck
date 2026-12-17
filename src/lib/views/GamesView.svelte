<script lang="ts">
  import { onMount } from "svelte";
  import {
    ArrowLeft,
    ArrowRight,
    Check,
    CheckCircle2,
    Cpu,
    Disc3,
    Download,
    FolderOpen,
    Gamepad2,
    HardDrive,
    Layers,
    LayoutGrid,
    Monitor,
    Play,
    Plus,
    RefreshCw,
    Rocket,
    ShieldCheck,
    Sparkles,
    Stethoscope,
    Wrench,
    X,
  } from "lucide-svelte";
  import bloodborneCover from "../../assets/games/bloodborne-cover.svg";
  import genshinCover from "../../assets/games/genshin-cover.webp";
  import pspCover from "../../assets/games/psp-cover.svg";
  import wuwaCover from "../../assets/games/wuwa-cover.webp";
  import zzzCover from "../../assets/games/zzz-cover.webp";
  import {
    inspectBloodborneHub,
    type BloodborneHubOverview,
  } from "../bloodborne_api";
  import BloodborneSection from "../components/BloodborneSection.svelte";
  import EpicSection from "../components/EpicSection.svelte";
  import GenshinSection from "../components/GenshinSection.svelte";
  import NativePortsSection from "../components/NativePortsSection.svelte";
  import PspSection from "../components/PspSection.svelte";
  import { inspectPspHub, type PspHubOverview } from "../emulators_api";
  import { inspectEpicHub, type EpicHubOverview } from "../epic_api";
  import {
    inspectNativePortsHub,
    type NativePortId,
    type NativePortsHubOverview,
  } from "../native_ports_api";
  import { formatBytes } from "../format";
  import {
    applyGameDisplayFix,
    createGameDesktopShortcut,
    diagnoseGenshinCrashLogs,
    inspectGameHub,
    installCommunityProtonRuntime,
    launchGameSmartProton,
    launchManagedGame,
    pickGameExePath,
    registerNonSteamGame,
    repairManagedGameShortcut,
    retargetNonSteamShortcut,
    updateGameProtonTool,
    type DetectedGameBinary,
    type GameCrashDiagnosis,
    type GameHubOverview,
    type GameRecipe,
    type ManagedGameShortcut,
    type SmartProtonLaunchResult,
  } from "../games_api";
  import { portal } from "../portal";
  import { toast } from "../toast.svelte";

  type GameHubSectionId =
    | "non-steam"
    | "epic"
    | "native-ports"
    | "emulators"
    | "shortcuts"
    | "generic";
  type InteractiveGameId = "genshin-impact" | "bloodborne";
  type InteractiveEmulatorId = "psp";

  // ==================== Static Cover Art Registry (Bundled Local WebP · Zero External CSP) ====================

  const GAME_COVER_ART: Record<string, string> = {
    "genshin-impact": genshinCover,
    bloodborne: bloodborneCover,
    zzz: zzzCover,
    "wuthering-waves": wuwaCover,
  };

  interface FeaturedCardMeta {
    id: InteractiveGameId;
    title: string;
    englishTitle: string;
    cover: string;
    badgeLabel: string;
    summary: string;
    chips: string[];
    diskGb: number;
  }

  const FEATURED_GAME_CARDS: FeaturedCardMeta[] = [
    {
      id: "genshin-impact",
      title: "《原神》",
      englishTitle: "Genshin Impact · 国服天空岛 / 国际服 / 云·原神",
      cover: genshinCover,
      badgeLabel: "实机通关 · 零破解",
      summary:
        "内置「前提检查 → 4 步安装 → 运行与更新」三阶段向导，配套 DW-Proton 国内直连镜像与 60 帧原生手柄参数。",
      chips: ["三阶段向导", "DW-Proton 国内镜像", "大版本无损更新"],
      diskGb: 140,
    },
    {
      id: "bloodborne",
      title: "《血源诅咒》",
      englishTitle: "Bloodborne · 原生 Linux 掌机优化版 (无 DLSS)",
      cover: bloodborneCover,
      badgeLabel: "实验性 · 掌机无 DLSS",
      summary:
        "基于开源 bloodborne_linux 原生 x86-64 / Vulkan 1.3 构建，支持 FSR 3.1 掌机 16:10、Ed25519 验签镜像与 TF 卡存档备份。",
      chips: ["原生 x86-64", "FSR 3.1 镜像", "TF 卡 + 存档备份"],
      diskGb: 35,
    },
  ];

  interface RoadmapEmulatorMeta {
    id: string;
    consoleName: string;
    runtimeName: string;
    shortTag: string;
    biosNote: string;
    summary: string;
    formats: string;
  }

  const UPCOMING_EMULATOR_CARDS: RoadmapEmulatorMeta[] = [
    {
      id: "ps2-pcsx2",
      consoleName: "PlayStation 2",
      runtimeName: "PCSX2",
      shortTag: "PS2",
      biosNote: "需用户自备合法主机 BIOS",
      summary:
        "原生 Linux AppImage · Vulkan 3× 超清与 Steam Deck 黄金预设接入规划中，延续 ~/Games/PS2 便携目录与局域网直传体验。",
      formats: "支持 .chd / .iso / .gz",
    },
    {
      id: "ps1-duckstation",
      consoleName: "PlayStation",
      runtimeName: "DuckStation",
      shortTag: "PS1",
      biosNote: "需用户自备合法主机 BIOS",
      summary:
        "原生 Linux 轻量化复古主机模拟 · PGXP 几何防抖、高帧宽屏与 Steam 游戏模式直启方案接入规划中。",
      formats: "支持 .chd / .pbp / .cue",
    },
  ];

  // ==================== Core State ====================

  let activeSection = $state<GameHubSectionId>("non-steam");
  let selectedGameId = $state<InteractiveGameId | null>(null);
  let selectedEmulatorId = $state<InteractiveEmulatorId | null>(null);
  let selectedNativePortId = $state<NativePortId | null>(null);
  let overview = $state<GameHubOverview | null>(null);
  let pspOverview = $state<PspHubOverview | null>(null);
  let bloodborneOverview = $state<BloodborneHubOverview | null>(null);
  let epicOverview = $state<EpicHubOverview | null>(null);
  let nativePortsOverview = $state<NativePortsHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let loadingPspOverview = $state<boolean>(false);
  let loadingBloodborneOverview = $state<boolean>(false);
  let selectedAccountId = $state<string>("");
  let hubReqSeq = 0;
  let pspReqSeq = 0;
  let bbReqSeq = 0;
  let epicReqSeq = 0;
  let nativePortsReqSeq = 0;

  // Generic Windows Game importer state
  let customAppName = $state<string>("");
  let customExePath = $state<string>("");
  let customProtonTool = $state<string>("proton_experimental");
  let customExtraLaunch = $state<string>("");
  let customMountSd = $state<boolean>(false);
  let customRestartSteam = $state<boolean>(true);
  let customCreateDesktop = $state<boolean>(false);
  let initializedCustomDefaults = $state<boolean>(false);
  let busyRegisterCustom = $state<boolean>(false);

  // Per-shortcut actions in "已托管快捷方式" section
  let shortcutProtonDrafts = $state<Record<number, string>>({});
  let busyLaunchAppId = $state<number | null>(null);
  let busySmartLaunchAppId = $state<number | null>(null);
  let busyRepairAppId = $state<number | null>(null);
  let busyDesktopAppId = $state<number | null>(null);
  let busyProtonAppId = $state<number | null>(null);
  let busyDisplayFixAppId = $state<number | null>(null);
  let busyQuickSwitchAppId = $state<number | null>(null);
  let busyDiagnosingCrashAppId = $state<number | null>(null);
  let busyInstallingDwProton = $state<boolean>(false);
  let busyPickingExe = $state<boolean>(false);
  let crashDiagnosisReport = $state<GameCrashDiagnosis | null>(null);
  let showCrashExcerpt = $state<boolean>(false);
  let shortcutLaunchReport = $state<SmartProtonLaunchResult | null>(null);

  // Shared Retarget Modal (portaled to document.body)
  let retargetModalTarget = $state<ManagedGameShortcut | null>(null);
  let retargetExePath = $state<string>("");
  let retargetNewName = $state<string>("");
  let retargetRestartSteam = $state<boolean>(true);
  let busyRetarget = $state<boolean>(false);
  let showWatchlist = $state<boolean>(false);

  // ==================== Derived Data ====================

  let roadmapRecipes = $derived<GameRecipe[]>(
    (overview?.recipes ?? []).filter((r) => r.roadmap_only),
  );

  let detectedInstallations = $derived<DetectedGameBinary[]>(
    overview?.detected_installations ?? [],
  );

  let hasDetectedHoYoPlayLauncher = $derived<boolean>(
    detectedInstallations.some((b) => b.kind === "launcher"),
  );

  let maxAvailableBytes = $derived<number>(
    (overview?.storage_volumes ?? []).reduce(
      (best, vol) => Math.max(best, vol.available_bytes),
      0,
    ),
  );

  // ==================== Lifecycle & Shared Helpers ====================

  async function refreshHub(showToast = false) {
    const seq = ++hubReqSeq;
    loading = true;
    try {
      const requestedAccountId = selectedAccountId.trim() || null;
      const data = await inspectGameHub(requestedAccountId);
      if (seq !== hubReqSeq) return;
      overview = data;

      if (
        data.active_account_id &&
        (!selectedAccountId || !data.accounts.some((a) => a.account_id === selectedAccountId))
      ) {
        selectedAccountId = data.active_account_id;
      }

      if (!initializedCustomDefaults) {
        customMountSd = data.has_removable_storage;
        initializedCustomDefaults = true;
      }

      if (data.recommended_proton_tool) {
        const customInstalled = data.proton_tools.some(
          (t) => t.tool_id === customProtonTool && t.installed,
        );
        if (!customInstalled) {
          customProtonTool = data.recommended_proton_tool;
        }
      }

      const drafts: Record<number, string> = {};
      for (const sc of data.managed_shortcuts) {
        if (!sc.is_cloud_shortcut && !sc.is_native_linux) {
          drafts[sc.appid_u32] = sc.proton_tool ?? data.recommended_proton_tool;
        }
      }
      shortcutProtonDrafts = drafts;

      if (showToast) {
        toast.ok(
          `游戏专区环境已刷新（${data.proton_tools.filter((p) => p.installed).length} 个已装兼容层 · ${data.managed_shortcuts.length} 个非 Steam 快捷方式）`,
        );
      }
    } catch (e) {
      if (seq !== hubReqSeq) return;
      toast.error(`扫描游戏专区环境失败：${String(e)}`);
    } finally {
      if (seq === hubReqSeq) {
        loading = false;
      }
    }
  }

  async function refreshPspOverview() {
    const seq = ++pspReqSeq;
    loadingPspOverview = true;
    try {
      const requestedAccountId = selectedAccountId.trim() || null;
      const data = await inspectPspHub(requestedAccountId);
      if (seq !== pspReqSeq) return;
      pspOverview = data;
    } catch {
      if (seq !== pspReqSeq) return;
    } finally {
      if (seq === pspReqSeq) {
        loadingPspOverview = false;
      }
    }
  }

  async function refreshBloodborneOverview() {
    const seq = ++bbReqSeq;
    loadingBloodborneOverview = true;
    try {
      const data = await inspectBloodborneHub({ checkRemote: false });
      if (seq !== bbReqSeq) return;
      bloodborneOverview = data;
    } catch {
      if (seq !== bbReqSeq) return;
    } finally {
      if (seq === bbReqSeq) {
        loadingBloodborneOverview = false;
      }
    }
  }

  async function refreshEpicOverview() {
    const seq = ++epicReqSeq;
    try {
      const requestedAccountId = selectedAccountId.trim() || null;
      const data = await inspectEpicHub(requestedAccountId);
      if (seq !== epicReqSeq) return;
      epicOverview = data;
    } catch {
      if (seq !== epicReqSeq) return;
    }
  }

  async function refreshNativePortsOverview() {
    const seq = ++nativePortsReqSeq;
    try {
      const requestedAccountId = selectedAccountId.trim() || null;
      const data = await inspectNativePortsHub(requestedAccountId);
      if (seq !== nativePortsReqSeq) return;
      nativePortsOverview = data;
    } catch {
      if (seq !== nativePortsReqSeq) return;
    }
  }

  onMount(() => {
    refreshHub(false);
    refreshPspOverview();
    refreshBloodborneOverview();
    refreshEpicOverview();
    refreshNativePortsOverview();
  });

  function openNonSteamGallery() {
    activeSection = "non-steam";
    selectedGameId = null;
    refreshBloodborneOverview();
  }

  function openEpicSection() {
    activeSection = "epic";
  }

  function openNativePortsSection(portId: NativePortId | null = null) {
    activeSection = "native-ports";
    selectedNativePortId = portId;
    refreshNativePortsOverview();
  }

  function openGameCardDetail(id: InteractiveGameId) {
    activeSection = "non-steam";
    selectedGameId = id;
  }

  function openEmulatorsGallery() {
    activeSection = "emulators";
    selectedEmulatorId = null;
    refreshPspOverview();
  }

  function openEmulatorDetail(id: InteractiveEmulatorId) {
    activeSection = "emulators";
    selectedEmulatorId = id;
  }

  function getPspCardLiveStatus(): {
    pillText: string;
    pillClass: string;
    footerText: string;
    footerOk: boolean;
  } {
    if (!pspOverview) {
      return {
        pillText: "零 BIOS · 一键安装",
        pillClass: "bg-black/60 text-white/90 border-white/20",
        footerText: loadingPspOverview ? "正在读取 PSP 环境…" : "零 BIOS · 一键安装",
        footerOk: false,
      };
    }

    if (
      pspOverview.runtime_health === "corrupted" ||
      pspOverview.runtime_health === "missing_exec_perm" ||
      pspOverview.runtime_health === "missing_wrapper"
    ) {
      const label =
        pspOverview.runtime_health === "corrupted"
          ? "本体损坏 · 需重装"
          : pspOverview.runtime_health === "missing_exec_perm"
            ? "缺执行权限 · 可一键修复"
            : "缺启动脚本 · 可一键修复";
      return {
        pillText: label,
        pillClass: "bg-amber-500/85 text-black border-amber-300/60",
        footerText: pspOverview.runtime_health_detail ?? label,
        footerOk: false,
      };
    }

    if (pspOverview.runtime_installed) {
      const ver = pspOverview.runtime_version ?? "已安装";
      const gameCount = pspOverview.games.length;
      const sc = pspOverview.console_shortcut;
      if (sc?.has_stale_proton_mapping) {
        return {
          pillText: `${ver} · 待清除残留 Proton`,
          pillClass: "bg-amber-500/85 text-black border-amber-300/60",
          footerText: `${ver} · ${gameCount} 款游戏 · 建议清除残留 Proton`,
          footerOk: false,
        };
      }
      if (sc) {
        return {
          pillText: `${ver} · Steam 掌机模式就绪`,
          pillClass: "bg-emerald-500/85 text-black border-emerald-300/60",
          footerText: `${ver} · ${gameCount} 款游戏 · Steam 已接入`,
          footerOk: true,
        };
      }
      return {
        pillText: `已装 ${ver} · ${gameCount} 款游戏`,
        pillClass: "bg-sky-500/80 text-white border-sky-300/50",
        footerText: `${ver} · ${gameCount} 款游戏 · 待接入 Steam`,
        footerOk: true,
      };
    }

    return {
      pillText: "零 BIOS · 一键安装",
      pillClass: "bg-black/60 text-white/90 border-white/20",
      footerText:
        pspOverview.games.length > 0
          ? `检测到 ${pspOverview.games.length} 款镜像 · 点击一键安装 PPSSPP`
          : "零 BIOS · 一键安装 · 支持手机扫码直传",
      footerOk: false,
    };
  }

  function getBloodborneCardLiveStatus(): {
    pillText: string;
    pillClass: string;
    footerText: string;
    footerOk: boolean;
  } {
    const bb = bloodborneOverview;
    if (!bb) {
      return {
        pillText: "原生 Linux · 实验性",
        pillClass: "bg-black/60 text-white/90 border-white/20",
        footerText: loadingBloodborneOverview
          ? "正在读取血源环境…"
          : "需自备干净 v1.09 解包目录",
        footerOk: false,
      };
    }

    if (
      bb.runtime_health === "corrupted" ||
      bb.runtime_health === "missing_exec_perm" ||
      bb.runtime_health === "missing_wrapper"
    ) {
      const label =
        bb.runtime_health === "corrupted"
          ? "运行器异常 · 需重装"
          : bb.runtime_health === "missing_exec_perm"
            ? "缺执行权限 · 可一键修复"
            : "缺启动脚本 · 可一键修复";
      return {
        pillText: label,
        pillClass: "bg-amber-500/85 text-black border-amber-300/60",
        footerText: bb.runtime_health_detail ?? label,
        footerOk: false,
      };
    }

    if (bb.runtime_installed) {
      const ver = bb.runtime_version ?? "已安装";
      if (bb.saves_on_removable_warning) {
        return {
          pillText: `${ver} · 存档在外置盘`,
          pillClass: "bg-amber-500/85 text-black border-amber-300/60",
          footerText: "建议一键将存档迁回内置 SSD",
          footerOk: false,
        };
      }
      if (bb.managed_shortcut_has_stale_proton) {
        return {
          pillText: `${ver} · 待清除残留 Proton`,
          pillClass: "bg-amber-500/85 text-black border-amber-300/60",
          footerText: `${ver} · 建议一键清除残留 Proton`,
          footerOk: false,
        };
      }
      if (bb.game_check?.ready_to_play && bb.managed_shortcut_present) {
        return {
          pillText: `就绪 · ${ver}`,
          pillClass: "bg-emerald-500/85 text-black border-emerald-300/60",
          footerText: `${bb.game_check.title_id ?? "v1.09"} · 游戏模式直启就绪`,
          footerOk: true,
        };
      }
      if (bb.game_check?.ready_to_play) {
        return {
          pillText: `已装 ${ver} · 目录就绪`,
          pillClass: "bg-sky-500/80 text-white border-sky-300/50",
          footerText: `${bb.game_check.title_id ?? "v1.09"} · 待加入游戏模式`,
          footerOk: true,
        };
      }
      return {
        pillText: `已装 ${ver} · 待指定目录`,
        pillClass: "bg-sky-500/80 text-white border-sky-300/50",
        footerText: `${ver} · 点击指定 v1.09 解包目录`,
        footerOk: true,
      };
    }

    return {
      pillText: "待安装运行器",
      pillClass: "bg-black/60 text-white/90 border-white/20",
      footerText: "国内 Ed25519 镜像一键装 · 支持离线回滚",
      footerOk: false,
    };
  }

  function getCardLiveStatus(id: InteractiveGameId): {
    pillText: string;
    pillClass: string;
    footerText: string;
    footerOk: boolean;
  } {
    if (id === "bloodborne") {
      return getBloodborneCardLiveStatus();
    }

    const shortcuts = (overview?.managed_shortcuts ?? []).filter((s) => s.recipe_id === id);
    const localSc = shortcuts.find((s) => !s.is_cloud_shortcut) ?? null;
    const cloudSc = shortcuts.find((s) => s.is_cloud_shortcut) ?? null;

    if (localSc) {
      if (localSc.needs_dwproton_for_cn_genshin) {
        return {
          pillText: "已接入 · 待绑定 DW-Proton",
          pillClass: "bg-amber-500/85 text-black border-amber-300/60",
          footerText: "已接入 Steam · 建议切 DW-Proton",
          footerOk: false,
        };
      }
      const exeLower = localSc.exe_path.toLowerCase();
      const modeLabel = localSc.is_installer_target
        ? "安装器阶段"
        : exeLower.endsWith("launcher.exe")
          ? "启动器模式"
          : "本体直启就绪";
      return {
        pillText: `已接入 Steam · ${modeLabel}`,
        pillClass: "bg-emerald-500/85 text-black border-emerald-300/60",
        footerText: `${localSc.proton_tool ?? "Proton"} · ${modeLabel}`,
        footerOk: true,
      };
    }

    if (cloudSc) {
      return {
        pillText: "已接入官方云游戏",
        pillClass: "bg-sky-500/80 text-white border-sky-300/50",
        footerText: "官方云游戏快捷方式已就绪",
        footerOk: true,
      };
    }

    return {
      pillText: "未接入 · 点卡片部署",
      pillClass: "bg-black/60 text-white/90 border-white/20",
      footerText: overview?.has_dwproton_installed
        ? "DW-Proton 已就绪 · 随时可部署"
        : "内置三阶段零踩坑引导",
      footerOk: false,
    };
  }

  function openRetargetModal(sc: ManagedGameShortcut, prefillPath?: string) {
    retargetModalTarget = sc;
    retargetNewName = sc.app_name;
    const isGenshin = sc.recipe_id === "genshin-impact";
    retargetExePath =
      prefillPath ?? (isGenshin ? detectedInstallations[0]?.path : undefined) ?? sc.exe_path;
    retargetRestartSteam = true;
  }

  async function confirmRetarget() {
    if (!retargetModalTarget || busyRetarget) return;
    const targetPath = retargetExePath.trim();
    if (!targetPath) {
      toast.warn("请输入目标 .exe 文件路径");
      return;
    }
    busyRetarget = true;
    try {
      const res = await retargetNonSteamShortcut({
        appidU32: retargetModalTarget.appid_u32,
        newExePath: targetPath,
        newName: retargetNewName.trim() || null,
        accountId: selectedAccountId || null,
        restartSteam: retargetRestartSteam,
      });
      toast.ok(res.message);
      retargetModalTarget = null;
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换启动目标失败：${String(e)}`);
    } finally {
      busyRetarget = false;
    }
  }

  async function handlePickExe(target: "custom" | "retarget") {
    if (busyPickingExe) return;
    busyPickingExe = true;
    try {
      const picked = await pickGameExePath(target === "custom");
      if (!picked) return;
      if (target === "custom") {
        customExePath = picked;
      } else {
        retargetExePath = picked;
      }
      toast.info(`已选择：${picked.split("/").pop() ?? picked}`);
    } catch (e) {
      toast.error(`打开文件选择器失败：${String(e)}`);
    } finally {
      busyPickingExe = false;
    }
  }

  async function handleRegisterCustomGame() {
    if (busyRegisterCustom) return;
    const name = customAppName.trim();
    const exe = customExePath.trim();
    if (!name || !exe) {
      toast.warn("请填写游戏名称与 Windows .exe 文件路径");
      return;
    }
    busyRegisterCustom = true;
    try {
      const res = await registerNonSteamGame({
        exe_path: exe,
        app_name: name,
        proton_tool: customProtonTool,
        account_id: selectedAccountId || null,
        recipe_id: "custom-windows-game",
        edition_id: "generic-exe",
        enable_microsd_mount: customMountSd,
        extra_launch_options: customExtraLaunch.trim() || null,
        create_desktop_shortcut: customCreateDesktop,
        restart_steam: customRestartSteam,
      });
      toast.ok(res.message);
      customAppName = "";
      customExePath = "";
      customExtraLaunch = "";
      await refreshHub(false);
    } catch (e) {
      toast.error(`注册非 Steam 游戏失败：${String(e)}`);
    } finally {
      busyRegisterCustom = false;
    }
  }

  async function handleLaunchGame(sc: ManagedGameShortcut) {
    if (busyLaunchAppId !== null) return;
    busyLaunchAppId = sc.appid_u32;
    try {
      const res = await launchManagedGame(sc.appid_u32);
      toast.ok(res.message);
    } catch (e) {
      toast.error(`启动「${sc.app_name}」失败：${String(e)}`);
    } finally {
      busyLaunchAppId = null;
    }
  }

  async function handleSmartProtonLaunch(sc: ManagedGameShortcut) {
    if (busySmartLaunchAppId !== null) return;
    busySmartLaunchAppId = sc.appid_u32;
    try {
      const res = await launchGameSmartProton({
        appidU32: sc.appid_u32,
        preferredProton: shortcutProtonDrafts[sc.appid_u32] || sc.proton_tool || null,
        accountId: selectedAccountId || null,
        autoFallback: true,
      });
      shortcutLaunchReport = res;
      if (res.launched) {
        toast.ok(res.message);
      } else {
        toast.warn(res.diagnosis_summary || res.message);
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`智能启动「${sc.app_name}」失败：${String(e)}`);
    } finally {
      busySmartLaunchAppId = null;
    }
  }

  async function handleRepairShortcut(sc: ManagedGameShortcut, resetPrefix = false) {
    if (busyRepairAppId !== null) return;
    busyRepairAppId = sc.appid_u32;
    try {
      const res = await repairManagedGameShortcut({
        appidU32: sc.appid_u32,
        preferredProton: sc.is_native_linux
          ? null
          : shortcutProtonDrafts[sc.appid_u32] || overview?.recommended_proton_tool || null,
        resetPrefix,
        accountId: selectedAccountId || null,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
      if (sc.is_native_linux) {
        refreshPspOverview();
        refreshBloodborneOverview();
      }
    } catch (e) {
      toast.error(`自动修复失败：${String(e)}`);
    } finally {
      busyRepairAppId = null;
    }
  }

  async function handleCreateDesktopIcon(sc: ManagedGameShortcut) {
    if (busyDesktopAppId !== null) return;
    busyDesktopAppId = sc.appid_u32;
    try {
      const res = await createGameDesktopShortcut({
        appidU32: sc.appid_u32,
        displayName: sc.app_name,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`生成桌面快捷方式失败：${String(e)}`);
    } finally {
      busyDesktopAppId = null;
    }
  }

  async function handleSwitchProton(sc: ManagedGameShortcut) {
    if (busyProtonAppId !== null) return;
    const nextTool = shortcutProtonDrafts[sc.appid_u32];
    if (!nextTool) return;
    busyProtonAppId = sc.appid_u32;
    try {
      const res = await updateGameProtonTool({
        appidU32: sc.appid_u32,
        protonToolName: nextTool,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换 Proton 兼容层失败：${String(e)}`);
    } finally {
      busyProtonAppId = null;
    }
  }

  async function handleInstantSwitchTarget(
    sc: ManagedGameShortcut,
    targetExePath: string,
    label: string,
  ) {
    if (busyQuickSwitchAppId !== null) return;
    busyQuickSwitchAppId = sc.appid_u32;
    try {
      const res = await retargetNonSteamShortcut({
        appidU32: sc.appid_u32,
        newExePath: targetExePath,
        newName: sc.app_name,
        accountId: selectedAccountId || null,
        restartSteam: true,
      });
      toast.ok(`已一键切换为「${label}」：${res.message}`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换目标失败：${String(e)}`);
    } finally {
      busyQuickSwitchAppId = null;
    }
  }

  async function handleApplyDisplayFix(
    sc: ManagedGameShortcut,
    disableWineDecor: boolean,
    unityBorderless: boolean | null,
  ) {
    if (busyDisplayFixAppId !== null) return;
    busyDisplayFixAppId = sc.appid_u32;
    try {
      const res = await applyGameDisplayFix({
        appidU32: sc.appid_u32,
        disableWineWindowDecorations: disableWineDecor,
        enableUnityBorderless1280x800: unityBorderless,
        accountId: selectedAccountId || null,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`应用显示修复失败：${String(e)}`);
    } finally {
      busyDisplayFixAppId = null;
    }
  }

  async function handleDiagnoseCrashLogs(sc: ManagedGameShortcut) {
    if (busyDiagnosingCrashAppId !== null) return;
    busyDiagnosingCrashAppId = sc.appid_u32;
    showCrashExcerpt = false;
    try {
      const report = await diagnoseGenshinCrashLogs(sc.appid_u32);
      crashDiagnosisReport = report;
      if (report.recommend_install_dwproton) {
        toast.warn(report.summary);
      } else if (report.found_logs) {
        toast.info(report.summary);
      } else {
        toast.info("当前前缀尚未发现崩溃日志");
      }
    } catch (e) {
      toast.error(`读取崩溃日志失败：${String(e)}`);
    } finally {
      busyDiagnosingCrashAppId = null;
    }
  }

  async function handleInstallDwProtonFromDiag(appid: number | null) {
    if (busyInstallingDwProton) return;
    busyInstallingDwProton = true;
    try {
      const res = await installCommunityProtonRuntime({
        runtimeId: "dwproton",
        bindAppidU32: appid,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`安装 DW-Proton 失败：${String(e)}`);
    } finally {
      busyInstallingDwProton = false;
    }
  }

  function findDetectedGameExe(
    sc: ManagedGameShortcut,
    kind: "game_exe" | "launcher",
  ): DetectedGameBinary | null {
    if (sc.recipe_id !== "genshin-impact") return null;
    return detectedInstallations.find((b) => b.kind === kind) ?? null;
  }

  function compatBadgeMeta(tier: string): { pillClass: string; dotClass: string } {
    switch (tier) {
      case "stock_proton_playable":
      case "native_steam_available":
        return {
          pillClass: "bg-emerald-500/15 border-emerald-500/35 text-ok",
          dotClass: "bg-ok",
        };
      case "cloud_web_alternative":
        return {
          pillClass: "bg-accent-soft border-accent/30 text-accent",
          dotClass: "bg-accent",
        };
      case "anti_cheat_blocked_on_stock_proton":
        return {
          pillClass: "bg-rose-500/15 border-rose-500/35 text-danger",
          dotClass: "bg-danger",
        };
      default:
        return {
          pillClass: "bg-amber-500/15 border-amber-500/35 text-warn",
          dotClass: "bg-warn",
        };
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && retargetModalTarget && !busyRetarget) {
      retargetModalTarget = null;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4 min-w-0">
  <!-- ==================== Top Header ==================== -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0 flex flex-wrap items-center gap-2.5">
      <h1 class="ld-page-title">游戏专区</h1>
      {#if overview}
        <span
          class="ld-pill border {overview.steam_running
            ? 'bg-accent-soft border-accent/30 text-accent'
            : 'bg-panel-alt border-border text-ink-muted'}"
        >
          <span
            class="h-1.5 w-1.5 rounded-full {overview.steam_running ? 'bg-accent' : 'bg-ink-subtle'}"
          ></span>
          {overview.steam_running ? "Steam 运行中" : "Steam 未运行"}
        </span>
      {/if}
    </div>

    <div class="flex flex-wrap items-center gap-2 shrink-0">
      {#if overview && overview.accounts.length > 0}
        <label class="inline-flex items-center gap-1.5 text-xs text-ink-muted">
          <span class="hidden sm:inline">Steam 账号</span>
          <select
            bind:value={selectedAccountId}
            onchange={() => {
              refreshHub(false);
              refreshPspOverview();
              refreshBloodborneOverview();
              refreshEpicOverview();
              refreshNativePortsOverview();
            }}
            aria-label="选择 Steam 账号"
            class="rounded-xl border border-border bg-panel-alt px-3 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
          >
            {#each overview.accounts as acc}
              <option value={acc.account_id}>
                {acc.persona_name} ({acc.account_id}){acc.most_recent ? " · 最近登录" : ""}
              </option>
            {/each}
          </select>
        </label>
      {/if}

      <button
        type="button"
        onclick={() => {
          refreshHub(true);
          refreshPspOverview();
          refreshBloodborneOverview();
          refreshEpicOverview();
          refreshNativePortsOverview();
        }}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新</span>
      </button>
    </div>
  </div>

  <!-- ==================== Category-Level Section Switcher ==================== -->
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div
      class="ld-seg inline-flex flex-wrap items-center gap-1"
      role="tablist"
      aria-label="游戏专区分类板块切换"
    >
      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "non-steam"}
        onclick={openNonSteamGallery}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'non-steam'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <LayoutGrid class="h-3.5 w-3.5 {activeSection === 'non-steam' ? 'text-accent' : ''}" />
        <span>非 Steam 游戏</span>
        <span class="rounded-full bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-xs text-ink-muted tabular-nums">
          {FEATURED_GAME_CARDS.length}
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "epic"}
        onclick={openEpicSection}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'epic'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Gamepad2 class="h-3.5 w-3.5 {activeSection === 'epic' ? 'text-accent' : ''}" />
        <span>Epic 游戏库</span>
        <span class="rounded-full bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-xs text-ink-muted tabular-nums">
          {epicOverview?.account.logged_in
            ? epicOverview.library_total_count
            : "未登录"}
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "native-ports"}
        onclick={() => openNativePortsSection(null)}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'native-ports'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Sparkles class="h-3.5 w-3.5 {activeSection === 'native-ports' ? 'text-accent' : ''}" />
        <span>经典原生移植</span>
        <span class="rounded-full bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-xs text-ink-muted tabular-nums">
          {nativePortsOverview?.ports.length ?? 2}
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "emulators"}
        onclick={openEmulatorsGallery}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'emulators'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Disc3 class="h-3.5 w-3.5 {activeSection === 'emulators' ? 'text-accent' : ''}" />
        <span>经典模拟器</span>
        <span class="rounded-full bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-xs text-ink-muted tabular-nums">
          1
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "shortcuts"}
        onclick={() => (activeSection = "shortcuts")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'shortcuts'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Layers class="h-3.5 w-3.5 {activeSection === 'shortcuts' ? 'text-accent' : ''}" />
        <span>已托管快捷方式</span>
        <span class="rounded-full bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-xs text-ink-muted tabular-nums">
          {overview?.managed_shortcuts.length ?? 0}
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "generic"}
        onclick={() => (activeSection = "generic")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'generic'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Plus class="h-3.5 w-3.5 {activeSection === 'generic' ? 'text-accent' : ''}" />
        <span>通用 Windows 导入</span>
      </button>
    </div>
  </div>

  <!-- ==================== Section 1: Non-Steam Games (Cover Card Gallery -> Detail View) ==================== -->
  {#if activeSection === "non-steam"}
    {#if selectedGameId === null}
      <!-- Compact Environment Telemetry Strip -->
      {#if overview}
        <div class="ld-sub-tile px-4 py-2.5 flex flex-wrap items-center justify-between gap-3 text-xs">
          <div class="flex flex-wrap items-center gap-x-4 gap-y-1 min-w-0">
            <span class="inline-flex items-center gap-1.5">
              <Cpu class="h-3.5 w-3.5 {overview.has_dwproton_installed ? 'text-ok' : 'text-warn'}" />
              <span class="text-ink-muted">DW-Proton：</span>
              <span class="font-semibold {overview.has_dwproton_installed ? 'text-ok' : 'text-warn'}">
                {overview.has_dwproton_installed
                  ? overview.installed_dwproton_display_name ?? overview.installed_dwproton_tool_id
                  : "未安装"}
              </span>
            </span>

            <span class="inline-flex items-center gap-1.5">
              <CheckCircle2
                class="h-3.5 w-3.5 {overview.sniper_runtime_installed ? 'text-ok' : 'text-warn'}"
              />
              <span class="text-ink-muted">Sniper：</span>
              <span class="font-medium text-ink">
                {overview.sniper_runtime_installed ? "已就绪" : "待补齐"}
              </span>
            </span>

            {#if hasDetectedHoYoPlayLauncher}
              <span class="inline-flex items-center gap-1 text-ok font-medium whitespace-nowrap">
                <Check class="h-3.5 w-3.5" />
                <span>米哈游启动器已装</span>
              </span>
            {/if}

            {#if bloodborneOverview}
              <span class="inline-flex items-center gap-1.5">
                <Gamepad2
                  class="h-3.5 w-3.5 {bloodborneOverview.runtime_health === 'ready'
                    ? 'text-ok'
                    : 'text-ink-muted'}"
                />
                <span class="text-ink-muted">血源运行器：</span>
                <span
                  class="font-medium {bloodborneOverview.runtime_health === 'ready'
                    ? 'text-ok'
                    : 'text-ink'}"
                >
                  {bloodborneOverview.runtime_health === "ready"
                    ? bloodborneOverview.runtime_version ?? "已就绪"
                    : "待安装"}
                </span>
              </span>
            {/if}
          </div>

          {#if maxAvailableBytes > 0}
            <span class="inline-flex items-center gap-1.5 text-ink-muted shrink-0">
              <HardDrive class="h-3.5 w-3.5 text-accent" />
              <span>最大可用</span>
              <span class="font-mono font-semibold text-ink tabular-nums">
                {formatBytes(maxAvailableBytes)}
              </span>
            </span>
          {/if}
        </div>
      {/if}

      <!-- Featured Non-Steam Game Cover Cards + Companion Custom Importer Card -->
      <div class="space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Gamepad2 class="h-4 w-4 text-accent" />
            <h2 class="text-sm font-semibold text-ink">非 Steam 游戏卡片库</h2>
            <span class="text-xs text-ink-subtle">点击游戏封面卡片进入分阶段部署与运行控制台</span>
          </div>
        </div>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-4 min-w-0">
          {#each FEATURED_GAME_CARDS as card (card.id)}
            {@const live = getCardLiveStatus(card.id)}
            <button
              type="button"
              onclick={() => openGameCardDetail(card.id)}
              class="group text-left ld-glass-card overflow-hidden flex flex-col min-w-0 transition-all duration-200 hover:-translate-y-0.5 hover:border-accent/50 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent cursor-pointer"
            >
              <!-- Crisp Cinematic Game Cover Art (tuned height so bottom importer card sits cleanly above 800px fold) -->
              <div class="relative h-40 w-full overflow-hidden bg-black/50 shrink-0">
                <img
                  src={card.cover}
                  alt={`${card.title} 官方游戏封面`}
                  class="h-full w-full object-cover object-center transition-transform duration-500 ease-out group-hover:scale-[1.03]"
                />
                <div
                  class="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/88 via-black/25 to-black/20"
                ></div>

                <!-- Top Badges Row -->
                <div class="absolute top-2.5 inset-x-2.5 flex flex-wrap items-center justify-between gap-1.5">
                  <span
                    class="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-black/60 backdrop-blur-md px-2.5 py-0.5 text-xs font-medium text-white"
                  >
                    <span
                      class="h-1.5 w-1.5 rounded-full {card.id === 'bloodborne'
                        ? 'bg-amber-400'
                        : 'bg-emerald-400'}"
                    ></span>
                    <span>{card.badgeLabel}</span>
                  </span>

                  <span
                    class="inline-flex items-center rounded-full border backdrop-blur-md px-2.5 py-0.5 text-xs font-semibold {live.pillClass}"
                  >
                    {live.pillText}
                  </span>
                </div>

                <!-- Bottom Title Overlay -->
                <div class="absolute bottom-2.5 inset-x-3 space-y-0.5">
                  <h3 class="text-base sm:text-lg font-semibold tracking-tight text-white drop-shadow-sm">
                    {card.title}
                  </h3>
                  <p class="text-sm leading-relaxed text-white/80 truncate">{card.englishTitle}</p>
                </div>
              </div>

              <!-- Clean Titanium Glass Footer -->
              <div class="p-3.5 space-y-3 flex-1 flex flex-col justify-between min-w-0">
                <div class="space-y-2.5">
                  <p class="text-sm text-ink-muted leading-relaxed">
                    {card.summary}
                  </p>
                  <div class="flex flex-wrap items-center gap-1.5">
                    {#each card.chips as chip}
                      <span
                        class="rounded-md border border-border bg-panel-alt px-2 py-0.5 text-xs font-medium text-ink-muted"
                      >
                        {chip}
                      </span>
                    {/each}
                  </div>
                </div>

                <div class="pt-2.5 border-t border-border flex flex-wrap items-center justify-between gap-2 text-xs">
                  <div class="flex items-center gap-2 min-w-0">
                    <span class="font-mono text-xs text-ink-subtle shrink-0">约 {card.diskGb} GB</span>
                    <span class="text-border">·</span>
                    <span class="truncate {live.footerOk ? 'text-ok font-medium' : 'text-ink-muted'}">
                      {live.footerText}
                    </span>
                  </div>
                  <span
                    class="inline-flex items-center gap-1 font-medium text-accent shrink-0 group-hover:translate-x-0.5 transition-transform"
                  >
                    <span>进入管理</span>
                    <ArrowRight class="h-3.5 w-3.5" />
                  </span>
                </div>
              </div>
            </button>
          {/each}

          <!-- Balanced Companion Card: Custom Windows Game Importer (Spans Full Row when Card Count is Even) -->
          <button
            type="button"
            onclick={() => (activeSection = "generic")}
            class="group text-left ld-glass-card overflow-hidden flex flex-col justify-between min-w-0 border-dashed hover:border-accent/55 hover:-translate-y-0.5 transition-all duration-200 cursor-pointer {FEATURED_GAME_CARDS.length % 2 === 0
              ? 'md:col-span-2'
              : ''}"
          >
            <div
              class="p-4 sm:p-5 flex-1 flex flex-col justify-center gap-3.5 {FEATURED_GAME_CARDS.length % 2 === 0
                ? 'lg:flex-row lg:items-center lg:justify-between'
                : ''}"
            >
              <div class="flex items-start gap-3.5 min-w-0 flex-1">
                <div
                  class="h-11 w-11 rounded-2xl bg-accent-soft border border-accent/25 text-accent flex items-center justify-center shrink-0 group-hover:scale-105 transition-transform"
                >
                  <Plus class="h-5 w-5" />
                </div>
                <div class="space-y-1 min-w-0">
                  <div class="flex flex-wrap items-center gap-2">
                    <h3 class="text-sm sm:text-base font-semibold tracking-tight text-ink">
                      自定义导入其他 Windows 游戏
                    </h3>
                    <span class="rounded-full border border-border bg-panel-alt px-2 py-0.5 text-xs font-medium text-ink-muted">
                      通用非 Steam 自动化
                    </span>
                  </div>
                  <p class="text-xs text-ink-muted leading-relaxed">
                    有其他不在卡片库里的正版 Windows <code class="font-mono text-ink">.exe</code> 游戏或第三方平台启动器（Epic、GOG、战网、单机安装包等）？一键写入 Steam 并自动完成兼容层与手柄配置。
                  </p>
                </div>
              </div>

              <div class="grid grid-cols-2 gap-2 text-xs text-ink-muted shrink-0 lg:w-[340px]">
                <div class="ld-sub-tile px-2.5 py-1.5 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">自动绑定已装 Proton</span>
                </div>
                <div class="ld-sub-tile px-2.5 py-1.5 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">无 TF 卡防死挂载</span>
                </div>
                <div class="ld-sub-tile px-2.5 py-1.5 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">Steam Input 手柄</span>
                </div>
                <div class="ld-sub-tile px-2.5 py-1.5 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">两阶段切本体 EXE</span>
                </div>
              </div>
            </div>

            <div class="px-4 sm:px-5 py-3 border-t border-border flex items-center justify-between text-xs">
              <span class="text-ink-subtle">支持任意正版 .exe · 自动备份 VDF</span>
              <span
                class="inline-flex items-center gap-1 font-medium text-accent group-hover:translate-x-0.5 transition-transform"
              >
                <span>前往导入</span>
                <ArrowRight class="h-3.5 w-3.5" />
              </span>
            </div>
          </button>
        </div>
      </div>

      <!-- Secondary Watchlist Cards (Collapsible so primary game cards stay cleanly framed) -->
      {#if roadmapRecipes.length > 0}
        <div class="ld-glass-card overflow-hidden">
          <button
            type="button"
            onclick={() => (showWatchlist = !showWatchlist)}
            class="w-full px-5 py-3.5 flex items-center justify-between gap-3 text-left cursor-pointer hover:bg-panel-alt/50 transition-colors"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <Sparkles class="h-4 w-4 text-accent shrink-0" />
              <span class="text-sm font-semibold text-ink">更多游戏兼容观察（{roadmapRecipes.length} 款）</span>
              <span class="text-xs text-ink-muted truncate hidden sm:inline">
                {roadmapRecipes.map((r) => r.name).join(" · ")}
              </span>
            </div>
            <span class="text-xs font-medium text-accent shrink-0">
              {showWatchlist ? "收起 ▲" : "展开查看 ▼"}
            </span>
          </button>

          {#if showWatchlist}
            <div class="border-t border-border p-4 grid grid-cols-1 md:grid-cols-2 gap-4 min-w-0">
              {#each roadmapRecipes as item (item.id)}
                {@const badge = compatBadgeMeta(item.compat_tier)}
                {@const cover = GAME_COVER_ART[item.id]}
                <div class="ld-sub-tile overflow-hidden flex flex-col justify-between min-w-0">
                  {#if cover}
                    <div class="relative aspect-[16/9] w-full overflow-hidden bg-black/45 shrink-0">
                      <img
                        src={cover}
                        alt={`${item.name} 官方封面`}
                        class="h-full w-full object-cover object-center opacity-90"
                      />
                      <div
                        class="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/85 via-black/25 to-black/20"
                      ></div>
                      <div class="absolute top-2.5 right-2.5">
                        <span
                          class="inline-flex items-center gap-1 rounded-full border border-white/20 bg-black/65 backdrop-blur-md px-2.5 py-0.5 text-xs font-medium text-white"
                        >
                          <span class="h-1.5 w-1.5 rounded-full {badge.dotClass}"></span>
                          <span>{item.compat_label}</span>
                        </span>
                      </div>
                      <div class="absolute bottom-2.5 inset-x-3">
                        <h3 class="text-base font-semibold text-white">{item.name}</h3>
                        <p class="text-xs text-white/80 truncate">{item.subtitle}</p>
                      </div>
                    </div>
                  {/if}

                  <div class="p-4 space-y-2 flex-1 flex flex-col justify-between">
                    <div class="space-y-1.5">
                      {#each item.caveats as note}
                        <p class="text-sm text-ink-body leading-relaxed">{note}</p>
                      {/each}
                    </div>
                    <div class="flex items-center justify-between pt-2.5 border-t border-border text-xs text-ink-muted">
                      <span>参考空间：约 {item.disk_required_gb} GB</span>
                      <span>兼容观察中</span>
                    </div>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    {:else if selectedGameId === "bloodborne"}
      <BloodborneSection
        {selectedAccountId}
        onBack={() => {
          selectedGameId = null;
          refreshBloodborneOverview();
        }}
        onHubChanged={() => {
          refreshHub(false);
          refreshBloodborneOverview();
        }}
        onOpenShortcutsTab={() => (activeSection = "shortcuts")}
      />
    {:else}
      <!-- ==================== Game Detail View with Clean Back Breadcrumb ==================== -->
      <div class="ld-glass-card px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2 min-w-0">
          <button
            type="button"
            onclick={() => (selectedGameId = null)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer"
          >
            <ArrowLeft class="h-3.5 w-3.5" />
            <span>返回非 Steam 游戏</span>
          </button>
          <span class="text-xs text-ink-subtle hidden sm:inline">/</span>
          <span class="text-xs font-medium text-ink truncate hidden sm:inline">《原神》</span>
        </div>

        <button
          type="button"
          onclick={() => (activeSection = "shortcuts")}
          class="text-xs text-accent hover:underline cursor-pointer shrink-0"
        >
          查看全部已托管快捷方式 →
        </button>
      </div>

      <GenshinSection
        {overview}
        {selectedAccountId}
        coverUrl={genshinCover}
        {refreshHub}
        {openRetargetModal}
        onOpenShortcutsTab={() => (activeSection = "shortcuts")}
      />
    {/if}

  {:else if activeSection === "epic"}
    <!-- ==================== Section 2: Epic Games Library (Legendary Engine) ==================== -->
    <EpicSection
      {selectedAccountId}
      initialOverview={epicOverview}
      onInspected={(data) => {
        ++epicReqSeq;
        epicOverview = data;
      }}
      onMutated={() => {
        refreshHub(false);
      }}
    />

  {:else if activeSection === "native-ports"}
    <!-- ==================== Section 3: Classic Native Linux Game Ports (SoH & DevilutionX) ==================== -->
    <NativePortsSection
      {selectedAccountId}
      initialPortId={selectedNativePortId}
      onSelectPort={(pid) => (selectedNativePortId = pid)}
      onHubChanged={() => {
        refreshHub(false);
        refreshNativePortsOverview();
      }}
      onOpenShortcutsTab={() => (activeSection = "shortcuts")}
    />

  {:else if activeSection === "emulators"}
    <!-- ==================== Section 2: Classic Emulators (Card Gallery -> Detail View) ==================== -->
    {#if selectedEmulatorId === null}
      {@const pspLive = getPspCardLiveStatus()}
      <!-- Compact Emulators Telemetry Strip -->
      <div class="ld-glass-card px-4 py-2.5 flex flex-wrap items-center justify-between gap-2.5 text-xs">
        <div class="flex flex-wrap items-center gap-3 min-w-0">
          <span class="inline-flex items-center gap-1.5">
            <Cpu class="h-3.5 w-3.5 {pspOverview?.runtime_installed ? 'text-ok' : 'text-warn'}" />
            <span class="text-ink-muted">PPSSPP 本体：</span>
            <span class="font-medium {pspOverview?.runtime_installed ? 'text-ok' : 'text-warn'}">
              {pspOverview?.runtime_installed
                ? `${pspOverview.runtime_version ?? "已安装"}（原生 Linux）`
                : pspOverview?.runtime_health === "corrupted"
                  ? "本体损坏（点击卡片重新安装）"
                  : pspOverview?.runtime_health === "missing_exec_perm"
                    ? "缺少执行权限（点击卡片一键修复）"
                    : pspOverview?.runtime_health === "missing_wrapper"
                      ? "启动脚本缺失（点击卡片一键修复）"
                      : "未安装（进入卡片可一键国内镜像安装）"}
            </span>
          </span>

          <span class="text-border hidden sm:inline">|</span>

          <span class="inline-flex items-center gap-1.5">
            <CheckCircle2 class="h-3.5 w-3.5 text-ok" />
            <span class="text-ink-muted">固件依赖：</span>
            <span class="font-medium text-ink">PSP 零 BIOS（开箱即用）</span>
          </span>

          {#if pspOverview}
            <span class="text-border hidden sm:inline">|</span>
            <span class="inline-flex items-center gap-1.5">
              <Disc3 class="h-3.5 w-3.5 text-accent" />
              <span class="text-ink-muted">已扫自备游戏：</span>
              <span class="font-mono font-medium text-ink tabular-nums">
                {pspOverview.games.length} 款
              </span>
            </span>
          {/if}
        </div>

        {#if pspOverview && pspOverview.free_bytes > 0}
          <span class="inline-flex items-center gap-1.5 text-ink-muted shrink-0">
            <HardDrive class="h-3.5 w-3.5 text-accent" />
            <span>~/Games/PSP 可用：</span>
            <span class="font-mono font-medium text-ink tabular-nums">
              {formatBytes(pspOverview.free_bytes)}
            </span>
          </span>
        {/if}
      </div>

      <!-- Featured Interactive Emulator Gallery -->
      <div class="space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Disc3 class="h-4 w-4 text-accent" />
            <h2 class="text-sm font-semibold text-ink">经典模拟器专区</h2>
            <span class="text-xs text-ink-subtle">原生 Linux 开源模拟器 · 零 Proton 开销 · 便携存档永不丢失</span>
          </div>
        </div>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-4 min-w-0">
          <!-- Featured Interactive Card: PlayStation Portable · PPSSPP -->
          <button
            type="button"
            onclick={() => openEmulatorDetail("psp")}
            class="group text-left ld-glass-card overflow-hidden flex flex-col min-w-0 transition-all duration-200 hover:-translate-y-0.5 hover:border-accent/50 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent cursor-pointer"
          >
            <!-- 16:9 Bundled Local SVG Hardware Cover Art -->
            <div class="relative aspect-[16/9] w-full overflow-hidden bg-black/50 shrink-0">
              <img
                src={pspCover}
                alt="PlayStation Portable PPSSPP 硬件插画封面"
                class="h-full w-full object-cover object-center transition-transform duration-500 ease-out group-hover:scale-[1.03]"
              />
              <div
                class="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/88 via-black/25 to-black/20"
              ></div>

              <!-- Top Badges Row -->
              <div class="absolute top-2.5 inset-x-2.5 flex flex-wrap items-center justify-between gap-1.5">
                <span
                  class="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-black/60 backdrop-blur-md px-2.5 py-0.5 text-xs font-medium text-white"
                >
                  <span class="h-1.5 w-1.5 rounded-full bg-emerald-400"></span>
                  <span>开源原版 · 原生 Linux</span>
                </span>

                <span
                  class="inline-flex items-center rounded-full border backdrop-blur-md px-2.5 py-0.5 text-xs font-semibold {pspLive.pillClass}"
                >
                  {pspLive.pillText}
                </span>
              </div>

              <!-- Bottom Title Overlay -->
              <div class="absolute bottom-2.5 inset-x-3 space-y-0.5">
                <h3 class="text-base sm:text-lg font-semibold tracking-tight text-white drop-shadow-sm">
                  PlayStation Portable · PPSSPP
                </h3>
                <p class="text-sm leading-relaxed text-white/80 truncate">
                  GPLv2 官方 AppImage · 零 BIOS · Steam Deck 4× 超清 Vulkan
                </p>
              </div>
            </div>

            <!-- Clean Titanium Glass Footer -->
            <div class="p-3.5 space-y-3 flex-1 flex flex-col justify-between min-w-0">
              <div class="space-y-2.5">
                <p class="text-sm text-ink-muted leading-relaxed">
                  内置「① 前提体检 → ② 3 步零踩坑上手 → ③ 运行、纯局域网扫码传游戏与游戏库」全流程，自动修复 Steam Deck L1/R1 键位并原生直入游戏模式。
                </p>
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="rounded-md border border-border bg-panel-alt px-2 py-0.5 text-xs font-medium text-ink-muted">
                    零 BIOS 免固件
                  </span>
                  <span class="rounded-md border border-border bg-panel-alt px-2 py-0.5 text-xs font-medium text-ink-muted">
                    4× Vulkan 黄金预设
                  </span>
                  <span class="rounded-md border border-border bg-panel-alt px-2 py-0.5 text-xs font-medium text-ink-muted">
                    纯局域网扫码直传
                  </span>
                </div>
              </div>

              <div class="pt-2.5 border-t border-border flex flex-wrap items-center justify-between gap-2 text-xs">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="font-mono text-xs text-ink-subtle shrink-0">约 60 MB 本体</span>
                  <span class="text-border">·</span>
                  <span class="truncate {pspLive.footerOk ? 'text-ok font-medium' : 'text-ink-muted'}">
                    {pspLive.footerText}
                  </span>
                </div>
                <span
                  class="inline-flex items-center gap-1 font-medium text-accent shrink-0 group-hover:translate-x-0.5 transition-transform"
                >
                  <span>进入专区</span>
                  <ArrowRight class="h-3.5 w-3.5" />
                </span>
              </div>
            </div>
          </button>

          <!-- Balanced Companion Architecture & Compliance Card -->
          <div class="ld-glass-card overflow-hidden flex flex-col justify-between min-w-0 border-dashed">
            <div class="p-5 space-y-4 flex-1 flex flex-col justify-center">
              <div class="flex items-center justify-between gap-2">
                <div
                  class="h-12 w-12 rounded-2xl bg-emerald-500/12 border border-emerald-500/25 text-ok flex items-center justify-center"
                >
                  <ShieldCheck class="h-6 w-6" />
                </div>
                <span class="rounded-full border border-border bg-panel-alt px-2.5 py-0.5 text-xs font-medium text-ink-muted">
                  原生便携架构 · 合规设计
                </span>
              </div>

              <div class="space-y-1.5">
                <h3 class="text-base font-semibold tracking-tight text-ink">开源模拟器便携存储与局域网直传</h3>
                <p class="text-xs text-ink-muted leading-relaxed">
                  LinDeck 仅分发经 SHA-256 校验的开源模拟器官方运行时，不内置、不提供任何主机 BIOS 或游戏镜像。请导入您合法持有的个人备份文件。
                </p>
              </div>

              <div class="grid grid-cols-2 gap-2 pt-1 text-xs text-ink-muted">
                <div class="ld-sub-tile px-2.5 py-2 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">原生 Linux 零 Proton</span>
                </div>
                <div class="ld-sub-tile px-2.5 py-2 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">~/Games 便携不丢存档</span>
                </div>
                <div class="ld-sub-tile px-2.5 py-2 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">纯局域网扫码免线直传</span>
                </div>
                <div class="ld-sub-tile px-2.5 py-2 flex items-center gap-1.5">
                  <Check class="h-3.5 w-3.5 text-ok shrink-0" />
                  <span class="truncate">自动写入游戏模式入口</span>
                </div>
              </div>
            </div>

            <div class="px-5 py-3.5 border-t border-border flex items-center justify-between text-xs">
              <span class="text-ink-subtle">默认关闭局域网服务 · 退出即清理端口</span>
              <button
                type="button"
                onclick={() => openEmulatorDetail("psp")}
                class="inline-flex items-center gap-1 font-medium text-accent hover:underline cursor-pointer shrink-0"
              >
                <span>打开 PSP 专区</span>
                <ArrowRight class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Upcoming Classic Console Roadmap Preview Cards (Read-Only) -->
      <div class="space-y-2.5 pt-1">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Sparkles class="h-4 w-4 text-accent" />
            <h2 class="text-sm font-semibold text-ink">更多经典主机规划（只读）</h2>
          </div>
          <span class="text-xs text-ink-subtle">复用同一套便携目录、原生快捷方式与局域网扫码直传引擎</span>
        </div>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-3 min-w-0">
          {#each UPCOMING_EMULATOR_CARDS as emu (emu.id)}
            <div class="ld-glass-card overflow-hidden flex flex-col justify-between min-w-0 opacity-90">
              <div class="relative aspect-[16/9] w-full overflow-hidden bg-gradient-to-br from-zinc-900 via-zinc-900/95 to-zinc-800/90 border-b border-border shrink-0 p-4 flex flex-col justify-between">
                <div class="flex items-center justify-between gap-2">
                  <span class="inline-flex items-center gap-1.5 rounded-full border border-white/15 bg-white/5 px-2.5 py-0.5 font-mono text-xs font-semibold text-white/80">
                    {emu.shortTag} · {emu.runtimeName}
                  </span>
                  <span class="inline-flex items-center rounded-full border border-white/15 bg-black/50 px-2.5 py-0.5 text-xs font-medium text-white/75">
                    规划中
                  </span>
                </div>

                <div class="flex items-end justify-between gap-3">
                  <div class="space-y-0.5 min-w-0">
                    <h3 class="text-sm sm:text-base font-semibold tracking-tight text-white">
                      {emu.consoleName} · {emu.runtimeName}
                    </h3>
                    <p class="text-xs text-white/65 truncate">{emu.biosNote}</p>
                  </div>
                  <div class="h-9 w-9 rounded-xl border border-white/10 bg-white/5 text-white/45 flex items-center justify-center shrink-0">
                    <Disc3 class="h-4 w-4" />
                  </div>
                </div>
              </div>

              <div class="p-3 space-y-2 flex-1 flex flex-col justify-between">
                <p class="text-sm text-ink-muted leading-relaxed">{emu.summary}</p>
                <div class="flex items-center justify-between pt-2 border-t border-border text-xs text-ink-subtle">
                  <span class="font-mono">{emu.formats}</span>
                  <span>规划中 · 暂未上架</span>
                </div>
              </div>
            </div>
          {/each}
        </div>
      </div>
    {:else if selectedEmulatorId === "psp"}
      <PspSection
        selectedAccountId={selectedAccountId}
        onBack={() => {
          selectedEmulatorId = null;
          refreshPspOverview();
        }}
        onHubChanged={() => {
          refreshHub(false);
          refreshPspOverview();
        }}
      />
    {/if}

  {:else if activeSection === "shortcuts"}
    <!-- ==================== Section 2: Managed Non-Steam Shortcuts ==================== -->
    <section class="ld-glass-card p-4 space-y-3 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Layers class="h-4 w-4 text-accent" />
          <h2 class="text-sm font-semibold text-ink">已托管 Steam 非 Steam 快捷方式</h2>
          <span class="rounded-full bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted tabular-nums">
            {overview?.managed_shortcuts.length ?? 0}
          </span>
        </div>
        <span class="text-xs text-ink-subtle">
          每次修改 shortcuts.vdf / config.vdf 均自动留存 .lindeck.bak 备份并采用原子写入
        </span>
      </div>

      {#if overview && overview.managed_shortcuts.length > 0}
        <div class="space-y-2.5">
          {#each overview.managed_shortcuts as sc, idx (`${sc.appid_u32}:${sc.exe_path}:${idx}`)}
            <div class="ld-sub-tile p-3 flex flex-col gap-2.5 min-w-0">
              <div class="flex flex-wrap items-start justify-between gap-3">
                <div class="min-w-0 flex-1 space-y-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-xs font-semibold text-ink">{sc.app_name}</span>
                    {#if sc.is_native_linux || sc.recipe_id === "bloodborne-linux"}
                      <span class="rounded bg-emerald-500/12 border border-emerald-500/30 px-1.5 py-0.5 text-xs font-medium text-ok">
                        原生 Linux
                      </span>
                    {/if}
                    {#if sc.recipe_id === "epic-games"}
                      <button
                        type="button"
                        onclick={openEpicSection}
                        class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent hover:underline cursor-pointer"
                      >
                        Epic Games · 游戏模式直启
                      </button>
                    {/if}
                    {#if sc.recipe_id === "bloodborne-linux"}
                      <button
                        type="button"
                        onclick={() => openGameCardDetail("bloodborne")}
                        class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent hover:underline cursor-pointer"
                      >
                        血源诅咒 · 掌机无 DLSS
                      </button>
                    {/if}
                    {#if sc.recipe_id === "native-port-soh-oot"}
                      <button
                        type="button"
                        onclick={() => openNativePortsSection("soh-oot")}
                        class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent hover:underline cursor-pointer"
                      >
                        时之笛 · Ship of Harkinian
                      </button>
                    {/if}
                    {#if sc.recipe_id === "native-port-devilutionx"}
                      <button
                        type="button"
                        onclick={() => openNativePortsSection("devilutionx-diablo")}
                        class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent hover:underline cursor-pointer"
                      >
                        暗黑 1 · DevilutionX
                      </button>
                    {/if}
                    {#if sc.recipe_id === "genshin-impact"}
                      <button
                        type="button"
                        onclick={() => openGameCardDetail("genshin-impact")}
                        class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent hover:underline cursor-pointer"
                      >
                        {sc.is_cloud_shortcut ? "云·原神" : sc.edition_id === "global" ? "原神 · 国际服" : "原神 · 国服官服"}
                      </button>
                    {/if}
                    {#if !sc.is_native_linux && sc.is_installer_target}
                      <span class="rounded bg-amber-500/15 border border-amber-500/30 px-1.5 py-0.5 text-xs font-medium text-warn">
                        安装器阶段 · 装完请切换目标
                      </span>
                    {/if}
                    {#if !sc.is_native_linux && sc.has_microsd_mount}
                      <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-xs text-ok">
                        TF 卡已挂载
                      </span>
                    {/if}
                    {#if !sc.allow_desktop_config}
                      <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-xs text-ink-muted">
                        手柄优先
                      </span>
                    {/if}
                    {#if !sc.is_native_linux && sc.recipe_id === "genshin-impact" && sc.needs_dwproton_for_cn_genshin}
                      <span class="rounded bg-amber-500/15 border border-amber-500/35 px-1.5 py-0.5 text-xs font-medium text-warn">
                        建议绑定 DW-Proton 防 1 分钟闪退
                      </span>
                    {/if}
                    {#if !sc.is_native_linux && sc.wine_borderless_applied}
                      <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-xs text-ok">
                        启动器无边框
                      </span>
                    {/if}
                    <span class="font-mono text-xs text-ink-subtle">AppID {sc.appid_u32}</span>
                  </div>
                  <p class="font-mono text-sm leading-relaxed text-ink-muted truncate" title={sc.exe_path}>
                    {sc.exe_path}
                  </p>
                </div>

                <!-- Action Buttons -->
                <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                  {#if sc.needs_auto_repair && !sc.is_cloud_shortcut}
                    <button
                      type="button"
                      onclick={() => handleRepairShortcut(sc, false)}
                      disabled={busyRepairAppId === sc.appid_u32}
                      class="rounded-lg border border-rose-500/40 bg-rose-500/15 hover:bg-rose-500/25 text-danger inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Wrench class="h-3 w-3" />
                      <span>{busyRepairAppId === sc.appid_u32 ? "修复中…" : "一键修复"}</span>
                    </button>
                  {/if}

                  {#if sc.is_native_linux && sc.recipe_id === "psp-ppsspp"}
                    <button
                      type="button"
                      onclick={() => openEmulatorDetail("psp")}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-accent cursor-pointer"
                    >
                      <Disc3 class="h-3 w-3" />
                      <span>打开 PSP 专区</span>
                    </button>
                  {/if}

                  {#if sc.recipe_id === "bloodborne-linux"}
                    <button
                      type="button"
                      onclick={() => openGameCardDetail("bloodborne")}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-accent cursor-pointer"
                    >
                      <Gamepad2 class="h-3 w-3" />
                      <span>打开血源专区</span>
                    </button>
                  {/if}

                  {#if !sc.is_cloud_shortcut && !sc.is_native_linux}
                    <button
                      type="button"
                      onclick={() => handleSmartProtonLaunch(sc)}
                      disabled={busySmartLaunchAppId === sc.appid_u32}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Rocket class="h-3 w-3" />
                      <span>{busySmartLaunchAppId === sc.appid_u32 ? "匹配启动中…" : "智能启动"}</span>
                    </button>
                  {/if}

                  <button
                    type="button"
                    onclick={() => handleLaunchGame(sc)}
                    disabled={busyLaunchAppId === sc.appid_u32}
                    class="{sc.is_cloud_shortcut || sc.is_native_linux ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Play class="h-3 w-3" />
                    <span>{busyLaunchAppId === sc.appid_u32 ? "启动中…" : "Steam 启动"}</span>
                  </button>

                  <button
                    type="button"
                    onclick={() => handleCreateDesktopIcon(sc)}
                    disabled={busyDesktopAppId === sc.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Monitor class="h-3 w-3" />
                    <span>{sc.desktop_shortcut_exists ? "刷新桌面图标" : "桌面图标"}</span>
                  </button>

                  {#if !sc.is_cloud_shortcut && !sc.is_native_linux}
                    <button
                      type="button"
                      onclick={() => openRetargetModal(sc)}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer"
                    >
                      <Wrench class="h-3 w-3" />
                      <span>切换目标 EXE</span>
                    </button>
                  {/if}
                </div>
              </div>

              {#if sc.launch_issues.length > 0 && !sc.is_cloud_shortcut}
                <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-xs text-warn space-y-0.5">
                  {#each sc.launch_issues as iss}
                    <div>• {iss}</div>
                  {/each}
                </div>
              {/if}

              {#if sc.is_native_linux && sc.launch_options}
                <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-2 text-xs text-ink-subtle">
                  <span>原生 Linux 直接执行（无需 Proton 兼容层）</span>
                  <span class="font-mono truncate max-w-full sm:max-w-[380px]" title={sc.launch_options}>
                    启动项：{sc.launch_options}
                  </span>
                </div>
              {/if}

              {#if !sc.is_cloud_shortcut && !sc.is_native_linux}
                {@const detectedGameExe = findDetectedGameExe(sc, "game_exe")}
                {@const detectedLauncherExe = findDetectedGameExe(sc, "launcher")}
                <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-2">
                  <div class="flex flex-wrap items-center gap-2 min-w-0">
                    <span class="text-xs text-ink-subtle shrink-0">兼容层 Proton：</span>
                    <select
                      bind:value={shortcutProtonDrafts[sc.appid_u32]}
                      aria-label={`为 ${sc.app_name} 选择 Proton 版本`}
                      class="rounded-lg border border-border bg-panel-alt px-2 py-1 text-xs text-ink focus:outline-none focus:border-accent"
                    >
                      {#each overview.proton_tools as tool}
                        <option value={tool.tool_id}>{tool.display_name}</option>
                      {/each}
                    </select>
                    <button
                      type="button"
                      onclick={() => handleSwitchProton(sc)}
                      disabled={busyProtonAppId === sc.appid_u32 ||
                        shortcutProtonDrafts[sc.appid_u32] === sc.proton_tool}
                      class="ld-btn-ghost rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-45"
                    >
                      {busyProtonAppId === sc.appid_u32 ? "应用中…" : "应用 Proton"}
                    </button>
                  </div>

                  {#if sc.launch_options}
                    <span class="font-mono text-xs text-ink-subtle truncate max-w-full sm:max-w-[340px]" title={sc.launch_options}>
                      启动项：{sc.launch_options}
                    </span>
                  {/if}
                </div>

                <div class="flex flex-wrap items-center gap-1.5 border-t border-border/60 pt-2">
                  {#if detectedGameExe && sc.exe_path.toLowerCase() !== detectedGameExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() => handleInstantSwitchTarget(sc, detectedGameExe.path, "游戏本体直启")}
                      disabled={busyQuickSwitchAppId === sc.appid_u32}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-accent cursor-pointer disabled:opacity-50"
                    >
                      <Play class="h-3 w-3" />
                      <span>{busyQuickSwitchAppId === sc.appid_u32 ? "切换中…" : "一键切回本体直启 (YuanShen.exe)"}</span>
                    </button>
                  {/if}
                  {#if detectedLauncherExe && sc.exe_path.toLowerCase() !== detectedLauncherExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() => handleInstantSwitchTarget(sc, detectedLauncherExe.path, "官方启动器")}
                      disabled={busyQuickSwitchAppId === sc.appid_u32}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Download class="h-3 w-3" />
                      <span>{busyQuickSwitchAppId === sc.appid_u32 ? "切换中…" : "切回米哈游启动器更新 (launcher.exe)"}</span>
                    </button>
                  {/if}
                  <button
                    type="button"
                    onclick={() => handleApplyDisplayFix(sc, true, null)}
                    disabled={busyDisplayFixAppId === sc.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    {#if sc.wine_borderless_applied}
                      <Check class="h-3 w-3 text-ok" />
                    {:else}
                      <Monitor class="h-3 w-3 text-accent" />
                    {/if}
                    <span>{sc.wine_borderless_applied ? "已修启动器顶部裁切" : "修复启动器裁切 (无边框)"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() => handleApplyDisplayFix(sc, false, !sc.has_borderless_window_args)}
                    disabled={busyDisplayFixAppId === sc.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    <span>{sc.has_borderless_window_args ? "取消 1280×800 桌面无边框" : "桌面键盘 1280×800 无边框"}</span>
                  </button>
                  {#if sc.recipe_id === "genshin-impact"}
                    <button
                      type="button"
                      onclick={() => handleDiagnoseCrashLogs(sc)}
                      disabled={busyDiagnosingCrashAppId === sc.appid_u32}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Stethoscope class="h-3 w-3 text-accent" />
                      <span>{busyDiagnosingCrashAppId === sc.appid_u32 ? "分析中…" : "诊断闪退日志"}</span>
                    </button>
                  {/if}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {:else}
        <div class="rounded-xl border border-dashed border-border p-4 text-center text-xs text-ink-subtle">
          当前 Steam 账号暂无已托管的非 Steam 游戏快捷方式，可在「非 Steam 游戏」、「经典模拟器」或「通用 Windows 导入」中一键添加。
        </div>
      {/if}

      {#if shortcutLaunchReport}
        <div class="rounded-xl border border-border bg-panel-alt p-3 space-y-1.5 text-xs">
          <div class="flex items-center justify-between gap-2">
            <span class="font-semibold {shortcutLaunchReport.launched ? 'text-ok' : 'text-danger'}">
              {shortcutLaunchReport.message}
            </span>
            <button
              type="button"
              onclick={() => (shortcutLaunchReport = null)}
              class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer"
              aria-label="关闭启动反馈"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
          <p class="text-ink-muted">{shortcutLaunchReport.diagnosis_summary}</p>
        </div>
      {/if}

      {#if crashDiagnosisReport}
        <div
          class="rounded-xl border p-3.5 space-y-2 {crashDiagnosisReport.recommend_install_dwproton
            ? 'border-amber-500/40 bg-amber-500/10'
            : 'border-border bg-panel-alt'}"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="space-y-1 min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <Stethoscope class="h-3.5 w-3.5 text-accent shrink-0" />
                <span class="text-xs font-semibold text-ink">游戏崩溃日志自动诊断结果</span>
                <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-xs text-ink-muted">
                  {crashDiagnosisReport.detected_issue_code}
                </span>
              </div>
              <p class="text-sm font-medium text-ink leading-relaxed">{crashDiagnosisReport.summary}</p>
              <p class="text-sm text-ink-muted leading-relaxed">{crashDiagnosisReport.recommendation}</p>
            </div>
            <button
              type="button"
              onclick={() => (crashDiagnosisReport = null)}
              class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer shrink-0"
              aria-label="关闭崩溃诊断面板"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            {#if crashDiagnosisReport.recommend_install_dwproton && !overview?.has_dwproton_installed}
              <button
                type="button"
                onclick={() => handleInstallDwProtonFromDiag(crashDiagnosisReport?.appid_u32 ?? null)}
                disabled={busyInstallingDwProton}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Download class="h-3.5 w-3.5" />
                <span>{busyInstallingDwProton ? "安装中…" : "一键国内直连安装并绑定 DW-Proton"}</span>
              </button>
            {/if}
            {#if crashDiagnosisReport.excerpt}
              <button
                type="button"
                onclick={() => (showCrashExcerpt = !showCrashExcerpt)}
                class="ld-btn-ghost rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer"
              >
                {showCrashExcerpt ? "收起原始崩溃栈" : "查看原始崩溃栈"}
              </button>
            {/if}
          </div>

          {#if showCrashExcerpt && crashDiagnosisReport.excerpt}
            <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/45 p-2.5 font-mono text-xs text-ink-muted whitespace-pre-wrap break-all">{crashDiagnosisReport.excerpt}</pre>
          {/if}
        </div>
      {/if}
    </section>

  {:else}
    <!-- ==================== Section 3: Generic Windows Importer ==================== -->
    <section class="ld-glass-card p-4 space-y-3 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <span class="inline-flex h-7 w-7 items-center justify-center rounded-lg bg-panel-alt border border-border text-accent shrink-0">
            <Plus class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-sm font-semibold text-ink">通用 Windows 游戏 / 启动器导入</h2>
              <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-xs text-ink-muted">
                支持任意正版 .exe · 自动防死挂载 · Steam Input 手柄
              </span>
            </div>
            <p class="text-sm leading-relaxed text-ink-muted">
              一键将任意 Windows 安装包或单机/启动器 .exe（如 Epic、GOG、战网、官方《云·原神》PC 端等）注册至 Steam 并绑定 Proton
            </p>
          </div>
        </div>
      </div>

      <div class="border-t border-border pt-3 grid grid-cols-1 md:grid-cols-2 gap-3 min-w-0">
        <label class="space-y-1 min-w-0">
          <span class="text-xs text-ink-muted">游戏 / 启动器名称</span>
          <input
            type="text"
            bind:value={customAppName}
            placeholder="例如：官方云·原神客户端 / GOG Galaxy / 单机游戏名"
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
          />
        </label>

        <label class="space-y-1 min-w-0">
          <span class="text-xs text-ink-muted">Windows .exe 绝对路径（支持 ~ 缩写）</span>
          <div class="flex items-center gap-1.5">
            <input
              type="text"
              bind:value={customExePath}
              placeholder="/home/deck/Downloads/GameSetup.exe"
              class="flex-1 min-w-0 rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
            />
            <button
              type="button"
              onclick={() => handlePickExe("custom")}
              disabled={busyPickingExe}
              class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>浏览</span>
            </button>
          </div>
        </label>

        <label class="space-y-1 min-w-0">
          <span class="text-xs text-ink-muted">绑定 Proton 兼容层</span>
          <select
            bind:value={customProtonTool}
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
          >
            {#each overview?.proton_tools ?? [] as tool}
              <option value={tool.tool_id}>{tool.display_name}</option>
            {/each}
          </select>
        </label>

        <label class="space-y-1 min-w-0">
          <span class="text-xs text-ink-muted">附加启动选项（可选，例如 MANGOHUD=1 %command%）</span>
          <input
            type="text"
            bind:value={customExtraLaunch}
            placeholder="留空则按本机是否插 TF 卡自动处理挂载"
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
          />
        </label>

        <div class="md:col-span-2 flex flex-wrap items-center justify-between gap-3 pt-1">
          <div class="flex flex-wrap items-center gap-4 text-xs text-ink-muted">
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                bind:checked={customMountSd}
                disabled={!overview?.has_removable_storage}
                class="accent-accent rounded disabled:opacity-45"
              />
              <span>
                挂载 TF 卡权限
                {#if overview && !overview.has_removable_storage}
                  <span class="text-ok">（未插卡已关闭）</span>
                {/if}
              </span>
            </label>
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={customRestartSteam} class="accent-accent rounded" />
              <span>自动安全重启 Steam</span>
            </label>
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={customCreateDesktop} class="accent-accent rounded" />
              <span>同时生成桌面图标</span>
            </label>
          </div>

          <button
            type="button"
            onclick={handleRegisterCustomGame}
            disabled={busyRegisterCustom}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            <span>{busyRegisterCustom ? "正在写入 Steam…" : "一键注册到 Steam"}</span>
          </button>
        </div>
      </div>
    </section>
  {/if}
</div>

<!-- ==================== Shared Retarget Shortcut Modal (Portaled to document.body) ==================== -->
{#if retargetModalTarget}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="切换非 Steam 游戏启动目标"
  >
    <button
      type="button"
      aria-label="关闭切换目标弹窗"
      onclick={() => !busyRetarget && (retargetModalTarget = null)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>
    <div class="ld-popover relative z-10 w-full max-w-lg p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="space-y-0.5 min-w-0">
          <h3 class="text-sm font-semibold text-ink">
            切换「{retargetModalTarget.app_name}」启动目标
          </h3>
          <p class="text-sm leading-relaxed text-ink-muted">
            将保留原 AppID <code class="font-mono text-ink">{retargetModalTarget.appid_u32}</code> 与现有
            Proton 前缀（<code class="font-mono">compatdata</code>），不会重新下载或丢失数据。
          </p>
        </div>
        <button
          type="button"
          onclick={() => !busyRetarget && (retargetModalTarget = null)}
          aria-label="关闭弹窗"
          class="rounded-lg p-1 text-ink-muted hover:text-ink hover:bg-panel-alt cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      {#if retargetModalTarget.recipe_id === "genshin-impact" && detectedInstallations.length > 0}
        <div class="space-y-1.5">
          <span class="text-xs text-ink-subtle">快速选择已扫描到的可执行文件：</span>
          <div class="space-y-1 max-h-36 overflow-y-auto">
            {#each detectedInstallations as bin}
              <button
                type="button"
                onclick={() => (retargetExePath = bin.path)}
                class="w-full text-left rounded-lg border px-2.5 py-1.5 text-xs cursor-pointer transition-colors {retargetExePath === bin.path
                  ? 'border-accent bg-accent-soft text-ink'
                  : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
              >
                <div class="font-medium truncate">{bin.label}</div>
                <div class="font-mono text-xs text-ink-subtle truncate">{bin.path}</div>
              </button>
            {/each}
          </div>
        </div>
      {/if}

      <div class="space-y-2.5">
        <label class="block space-y-1">
          <span class="text-xs text-ink-muted">新的目标 .exe 路径</span>
          <div class="flex items-center gap-1.5">
            <input
              type="text"
              bind:value={retargetExePath}
              placeholder={retargetModalTarget.recipe_id === "genshin-impact"
                ? "/home/deck/Games/GenshinImpact/launcher.exe"
                : "/home/deck/Games/MyGame/Game.exe"}
              class="flex-1 min-w-0 rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-xs text-ink focus:outline-none focus:border-accent"
            />
            <button
              type="button"
              onclick={() => handlePickExe("retarget")}
              disabled={busyPickingExe}
              class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>浏览</span>
            </button>
          </div>
        </label>

        <label class="block space-y-1">
          <span class="text-xs text-ink-muted">显示名称（可选修改）</span>
          <input
            type="text"
            bind:value={retargetNewName}
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
          />
        </label>

        <label class="flex items-center gap-2 text-xs text-ink-muted cursor-pointer">
          <input type="checkbox" bind:checked={retargetRestartSteam} class="accent-accent rounded" />
          <span>自动安全重启 Steam 立即生效</span>
        </label>
      </div>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={() => !busyRetarget && (retargetModalTarget = null)}
          disabled={busyRetarget}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          onclick={confirmRetarget}
          disabled={busyRetarget}
          class="ld-btn-pri rounded-xl px-4 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          {busyRetarget ? "正在切换目标…" : "确认切换目标"}
        </button>
      </div>
    </div>
  </div>
{/if}
