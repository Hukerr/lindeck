<script lang="ts">
  import {
    AlertTriangle,
    ArrowLeftRight,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    Cloud,
    Copy,
    Cpu,
    Download,
    ExternalLink,
    FolderOpen,
    Gamepad2,
    Globe,
    HardDrive,
    Info,
    Monitor,
    Play,
    RefreshCw,
    Rocket,
    ShieldAlert,
    ShieldCheck,
    Sparkles,
    Stethoscope,
    Wrench,
    X,
  } from "lucide-svelte";
  import { formatBytes } from "../format";
  import {
    applyGameDisplayFix,
    createGameDesktopShortcut,
    diagnoseGenshinCrashLogs,
    downloadGameOfficialInstaller,
    getCommunityProtonInstallProgress,
    getGameInstallerDownloadProgress,
    installCommunityProtonRuntime,
    launchGameSmartProton,
    launchGameUpdaterInPrefix,
    launchManagedGame,
    openGameOfficialUrl,
    pickGameExePath,
    registerCloudWebShortcut,
    registerNonSteamGame,
    repairManagedGameShortcut,
    retargetNonSteamShortcut,
    updateGameProtonTool,
    type CommunityProtonInstallProgress,
    type DetectedGameBinary,
    type GameCrashDiagnosis,
    type GameEdition,
    type GameHubOverview,
    type GameInstallerDownloadProgress,
    type GameRecipe,
    type ManagedGameShortcut,
    type SmartProtonLaunchResult,
  } from "../games_api";
  import { toast } from "../toast.svelte";

  interface Props {
    overview: GameHubOverview | null;
    selectedAccountId: string;
    coverUrl?: string;
    refreshHub: (showToast?: boolean) => Promise<void>;
    openRetargetModal: (sc: ManagedGameShortcut, prefillPath?: string) => void;
    onOpenShortcutsTab: () => void;
  }

  let {
    overview,
    selectedAccountId,
    coverUrl,
    refreshHub,
    openRetargetModal,
    onOpenShortcutsTab,
  }: Props = $props();

  // ==================== Local HSR Section State ====================

  let activeEditionId = $state<string>("cn-official");
  let selectedProtonTool = $state<string>("proton_experimental");
  let hsrExePath = $state<string>("");
  let hsrAppName = $state<string>("崩坏：星穹铁道 (国服官服)");
  let hsrMountSd = $state<boolean>(false);
  let hsrRestartSteam = $state<boolean>(true);
  let hsrCreateDesktop = $state<boolean>(true);
  let initializedDefaults = $state<boolean>(false);

  // Collapsible 4-step setup wizard (auto-collapsed once HSR + DW-Proton are ready)
  let showSetupWizard = $state<boolean>(true);
  let setupWizardInitialized = $state<boolean>(false);

  // Cloud HSR state
  let cloudDisplayName = $state<string>("云·星穹铁道 (官方云游戏)");
  let cloudRestartSteam = $state<boolean>(true);
  let cloudCreateDesktop = $state<boolean>(true);
  let busyCloudRegister = $state<boolean>(false);

  // Action busy flags
  let busyRegisterHsr = $state<boolean>(false);
  let busyLaunchAppId = $state<number | null>(null);
  let busySmartLaunchAppId = $state<number | null>(null);
  let busyUpdaterLaunch = $state<boolean>(false);
  let busyReuseHoYoPlay = $state<boolean>(false);
  let busyRepairAppId = $state<number | null>(null);
  let busyDesktopAppId = $state<number | null>(null);
  let busyProtonAppId = $state<number | null>(null);
  let busyOpeningUrl = $state<boolean>(false);
  let busyDownloadingInstaller = $state<boolean>(false);
  let downloadProgress = $state<GameInstallerDownloadProgress | null>(null);
  let busyPickingExe = $state<boolean>(false);
  let busyInstallingDwProton = $state<boolean>(false);
  let dwProtonProgress = $state<CommunityProtonInstallProgress | null>(null);
  let busyDiagnosingCrashAppId = $state<number | null>(null);
  let crashDiagnosisReport = $state<GameCrashDiagnosis | null>(null);
  let showCrashExcerpt = $state<boolean>(false);
  let busyDisplayFixAppId = $state<number | null>(null);
  let busyQuickSwitchAppId = $state<number | null>(null);
  let smartLaunchReport = $state<SmartProtonLaunchResult | null>(null);
  let showSmartLaunchLogs = $state<boolean>(false);
  let customUpdaterPath = $state<string>("");
  let copiedKey = $state<string | null>(null);

  // ==================== Derived Data ====================

  let hsrRecipe = $derived<GameRecipe | null>(
    overview?.recipes.find((r) => r.id === "honkai-star-rail") ?? null,
  );

  let activeEdition = $derived<GameEdition | null>(
    hsrRecipe?.editions.find((e) => e.id === activeEditionId) ??
      hsrRecipe?.editions[0] ??
      null,
  );

  let hsrShortcuts = $derived<ManagedGameShortcut[]>(
    (overview?.managed_shortcuts ?? []).filter((s) => s.recipe_id === "honkai-star-rail"),
  );

  let primaryHsrShortcut = $derived<ManagedGameShortcut | null>(
    hsrShortcuts.find((s) => s.edition_id === activeEditionId) ??
      hsrShortcuts.find((s) => !s.is_cloud_shortcut) ??
      hsrShortcuts[0] ??
      null,
  );

  // Reusable HoYoPlay host prefix (either HSR shortcut itself or an existing Genshin shortcut)
  let reusableHoYoPlayShortcut = $derived<ManagedGameShortcut | null>(
    (overview?.managed_shortcuts ?? []).find(
      (s) =>
        !s.is_cloud_shortcut &&
        (s.recipe_id === "honkai-star-rail" || s.recipe_id === "genshin-impact"),
    ) ?? null,
  );

  let installedCloudBrowser = $derived(
    (overview?.cloud_browsers ?? []).find((b) => b.installed) ?? null,
  );

  let recommendedHsrWinePath = $derived.by(() => {
    const base = overview?.recommended_install_volume ?? "Z:\\home\\deck\\Games\\GenshinImpact";
    if (base.toLowerCase().endsWith("genshinimpact")) {
      return `${base.slice(0, base.length - "GenshinImpact".length)}StarRail`;
    }
    return "Z:\\home\\deck\\Games\\StarRail";
  });

  let filteredInstallers = $derived.by(() => {
    const all = (overview?.detected_installers ?? []).filter(
      (i) => i.recipe_hint === "honkai-star-rail" || i.recipe_hint === "hoyoplay" || !i.recipe_hint,
    );
    if (activeEditionId === "global") {
      const exact = all.filter((i) => i.edition_hint === "global");
      return exact.length > 0 ? exact : all;
    }
    return all;
  });

  let filteredInstallations = $derived.by(() => {
    const all = (overview?.detected_installations ?? []).filter(
      (i) =>
        i.recipe_hint === "honkai-star-rail" ||
        i.recipe_hint === "hoyoplay" ||
        i.file_name.toLowerCase() === "launcher.exe" ||
        i.file_name.toLowerCase() === "starrail.exe",
    );
    if (activeEditionId === "global") {
      const exact = all.filter(
        (i) => i.edition_hint === "global" || i.file_name.toLowerCase() === "launcher.exe",
      );
      return exact.length > 0 ? exact : all;
    }
    return all;
  });

  let detectedGameExe = $derived<DetectedGameBinary | null>(
    filteredInstallations.find((b) => b.kind === "game_exe") ?? null,
  );

  let detectedLauncherExe = $derived<DetectedGameBinary | null>(
    filteredInstallations.find((b) => b.kind === "launcher") ?? null,
  );

  let resolvedUpdaterExePath = $derived<string>(
    customUpdaterPath.trim() || detectedLauncherExe?.path || "",
  );

  let currentShortcutMode = $derived.by<
    "unregistered" | "installer" | "launcher" | "direct_game" | "cloud"
  >(() => {
    const sc = primaryHsrShortcut;
    if (!sc) return "unregistered";
    if (sc.is_cloud_shortcut) return "cloud";
    if (sc.is_installer_target) return "installer";
    const lower = sc.exe_path.toLowerCase();
    if (lower.endsWith("starrail.exe")) return "direct_game";
    if (lower.endsWith("launcher.exe")) return "launcher";
    return "direct_game";
  });

  let hsrReadyToPlay = $derived<boolean>(
    Boolean(
      overview?.has_dwproton_installed &&
        primaryHsrShortcut &&
        !primaryHsrShortcut.is_installer_target &&
        !primaryHsrShortcut.is_cloud_shortcut &&
        !primaryHsrShortcut.needs_dwproton_for_hsr &&
        !primaryHsrShortcut.needs_auto_repair,
    ),
  );

  let hasSufficientDiskForHsr = $derived<boolean>(
    (overview?.storage_volumes ?? []).some((v) => v.available_bytes >= 100 * 1024 * 1024 * 1024),
  );

  // Sync defaults once overview loads
  $effect(() => {
    const data = overview;
    if (!data) return;

    if (!initializedDefaults) {
      hsrMountSd = data.has_removable_storage;
      initializedDefaults = true;
    }

    if (data.recommended_proton_tool) {
      const curInstalled = data.proton_tools.some(
        (t) => t.tool_id === selectedProtonTool && t.installed,
      );
      if (
        !curInstalled ||
        (data.has_dwproton_installed && !selectedProtonTool.toLowerCase().includes("dwproton"))
      ) {
        selectedProtonTool = data.recommended_proton_tool;
      }
    }

    const hsrGame = data.detected_installations.find(
      (b) => b.recipe_hint === "honkai-star-rail" && b.kind === "game_exe",
    );
    const hsrInst = data.detected_installers.find(
      (b) => b.recipe_hint === "honkai-star-rail" || b.recipe_hint === "hoyoplay",
    );
    if (!hsrExePath && hsrGame) {
      hsrExePath = hsrGame.path;
    } else if (!hsrExePath && hsrInst) {
      hsrExePath = hsrInst.path;
    }

    if (!setupWizardInitialized) {
      showSetupWizard = !hsrReadyToPlay;
      setupWizardInitialized = true;
    }
  });

  // ==================== Handlers ====================

  function switchEdition(editionId: string) {
    activeEditionId = editionId;
    const ed = hsrRecipe?.editions.find((e) => e.id === editionId);
    if (ed && ed.supports_proton_install) {
      hsrAppName = ed.recommended_shortcut_name;
    }
  }

  async function copyText(key: string, text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      copiedKey = key;
      toast.ok(`已复制${label}：${text}`);
      setTimeout(() => {
        if (copiedKey === key) copiedKey = null;
      }, 1800);
    } catch {
      toast.warn("无法访问系统剪贴板，请手动选中复制");
    }
  }

  function pickDetectedBinaryForHsr(bin: DetectedGameBinary) {
    hsrExePath = bin.path;
    if (
      !hsrAppName.trim() ||
      hsrAppName.startsWith("崩坏") ||
      hsrAppName.startsWith("Honkai")
    ) {
      hsrAppName =
        activeEditionId === "global"
          ? "Honkai: Star Rail (国际服)"
          : "崩坏：星穹铁道 (国服官服)";
    }
    toast.info(`已选中：${bin.file_name}`);
  }

  async function handleOpenOfficialUrl(editionId: string) {
    if (busyOpeningUrl) return;
    busyOpeningUrl = true;
    try {
      const res = await openGameOfficialUrl({ recipeId: "honkai-star-rail", editionId });
      toast.ok(res.message);
    } catch (e) {
      toast.error(String(e));
    } finally {
      busyOpeningUrl = false;
    }
  }

  async function handleDownloadOfficialInstaller(editionId: string) {
    if (busyDownloadingInstaller) return;
    busyDownloadingInstaller = true;
    downloadProgress = {
      active: true,
      recipe_id: "honkai-star-rail",
      edition_id: editionId,
      file_name: "",
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 0,
      speed_bps: 0,
      stage: "resolving",
      message: "正在直连米哈游官方接口解析最新版安装包…",
      error: null,
    };

    const timer = setInterval(async () => {
      try {
        const snap = await getGameInstallerDownloadProgress();
        if (snap.active || snap.stage === "downloading" || snap.stage === "verifying") {
          downloadProgress = snap;
        }
      } catch {
        // Ignore transient poll errors
      }
    }, 400);

    try {
      const res = await downloadGameOfficialInstaller({
        recipeId: "honkai-star-rail",
        editionId,
      });
      downloadProgress = {
        active: false,
        recipe_id: "honkai-star-rail",
        edition_id: editionId,
        file_name: res.file_name,
        downloaded_bytes: res.size_bytes,
        total_bytes: res.size_bytes,
        percent: 100,
        speed_bps: 0,
        stage: "done",
        message: res.message,
        error: null,
      };
      hsrExePath = res.file_path;
      const ed = hsrRecipe?.editions.find((e) => e.id === editionId);
      if (ed && ed.supports_proton_install) {
        hsrAppName = ed.recommended_shortcut_name;
      }
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      downloadProgress = {
        active: false,
        recipe_id: "honkai-star-rail",
        edition_id: editionId,
        file_name: downloadProgress?.file_name ?? "",
        downloaded_bytes: downloadProgress?.downloaded_bytes ?? 0,
        total_bytes: downloadProgress?.total_bytes ?? 0,
        percent: downloadProgress?.percent ?? 0,
        speed_bps: 0,
        stage: "error",
        message: String(e),
        error: String(e),
      };
      toast.error(`官方安装包下载失败：${String(e)}`);
    } finally {
      clearInterval(timer);
      busyDownloadingInstaller = false;
    }
  }

  async function handlePickExe(target: "hsr" | "updater") {
    if (busyPickingExe) return;
    busyPickingExe = true;
    try {
      const picked = await pickGameExePath(target === "hsr");
      if (!picked) return;
      if (target === "hsr") {
        hsrExePath = picked;
      } else {
        customUpdaterPath = picked;
      }
      toast.info(`已选择：${picked.split("/").pop() ?? picked}`);
    } catch (e) {
      toast.error(`打开文件选择器失败：${String(e)}`);
    } finally {
      busyPickingExe = false;
    }
  }

  async function handleRegisterHsr() {
    if (busyRegisterHsr) return;
    const exe = hsrExePath.trim();
    const name = hsrAppName.trim();
    if (!exe) {
      toast.warn("请先选择 StarRail.exe 或下载官方安装包");
      return;
    }
    if (!name) {
      toast.warn("请输入 Steam 快捷方式显示名称");
      return;
    }
    busyRegisterHsr = true;
    try {
      const res = await registerNonSteamGame({
        exe_path: exe,
        app_name: name,
        proton_tool: selectedProtonTool,
        account_id: selectedAccountId || null,
        recipe_id: "honkai-star-rail",
        edition_id: activeEditionId,
        enable_microsd_mount: hsrMountSd,
        extra_launch_options: null,
        create_desktop_shortcut: hsrCreateDesktop,
        restart_steam: hsrRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`接入 Steam 失败：${String(e)}`);
    } finally {
      busyRegisterHsr = false;
    }
  }

  async function handleRegisterCloudHsr() {
    if (busyCloudRegister) return;
    busyCloudRegister = true;
    try {
      const res = await registerCloudWebShortcut({
        recipeId: "honkai-star-rail",
        displayName: cloudDisplayName.trim() || "云·星穹铁道 (官方云游戏)",
        accountId: selectedAccountId || null,
        restartSteam: cloudRestartSteam,
        createDesktopShortcut: cloudCreateDesktop,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`注册《云·星穹铁道》快捷方式失败：${String(e)}`);
    } finally {
      busyCloudRegister = false;
    }
  }

  async function handleInstallDwProton(bindAppid: number | null) {
    if (busyInstallingDwProton) return;
    busyInstallingDwProton = true;
    dwProtonProgress = {
      active: true,
      runtime_id: "dwproton",
      version: "",
      source_used: "gitcode",
      part_index: 0,
      part_count: 0,
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 2,
      speed_bps: 0,
      stage: "fetching_manifest",
      message: "正在直连国内镜像获取最新开源 DW-Proton 清单…",
      error: null,
    };

    const timer = setInterval(async () => {
      try {
        const snap = await getCommunityProtonInstallProgress();
        if (snap.active || snap.stage !== "idle") {
          dwProtonProgress = snap;
        }
      } catch {
        // Ignore transient poll errors
      }
    }, 450);

    try {
      const res = await installCommunityProtonRuntime({
        runtimeId: "dwproton",
        bindAppidU32: bindAppid,
        restartSteam: hsrRestartSteam,
      });
      dwProtonProgress = {
        active: false,
        runtime_id: res.runtime_id,
        version: res.version,
        source_used: res.source_used,
        part_index: dwProtonProgress?.part_count ?? 1,
        part_count: dwProtonProgress?.part_count ?? 1,
        downloaded_bytes: dwProtonProgress?.total_bytes ?? 0,
        total_bytes: dwProtonProgress?.total_bytes ?? 0,
        percent: 100,
        speed_bps: 0,
        stage: "done",
        message: res.message,
        error: null,
      };
      selectedProtonTool = res.tool_id;
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      dwProtonProgress = {
        active: false,
        runtime_id: "dwproton",
        version: dwProtonProgress?.version ?? "",
        source_used: dwProtonProgress?.source_used ?? "",
        part_index: dwProtonProgress?.part_index ?? 0,
        part_count: dwProtonProgress?.part_count ?? 0,
        downloaded_bytes: dwProtonProgress?.downloaded_bytes ?? 0,
        total_bytes: dwProtonProgress?.total_bytes ?? 0,
        percent: dwProtonProgress?.percent ?? 0,
        speed_bps: 0,
        stage: "error",
        message: String(e),
        error: String(e),
      };
      toast.error(`安装 DW-Proton 失败：${String(e)}`);
    } finally {
      clearInterval(timer);
      busyInstallingDwProton = false;
    }
  }

  async function handleBindInstalledDwProton(sc: ManagedGameShortcut) {
    const dwId = overview?.installed_dwproton_tool_id;
    if (!dwId || busyProtonAppId !== null) return;
    busyProtonAppId = sc.appid_u32;
    try {
      const res = await updateGameProtonTool({
        appidU32: sc.appid_u32,
        protonToolName: dwId,
        restartSteam: hsrRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`绑定 DW-Proton 失败：${String(e)}`);
    } finally {
      busyProtonAppId = null;
    }
  }

  async function handleReuseExistingHoYoPlay() {
    const hostSc = reusableHoYoPlayShortcut;
    const launcherPath = resolvedUpdaterExePath;
    if (!hostSc || !launcherPath || busyReuseHoYoPlay) return;
    busyReuseHoYoPlay = true;
    showSmartLaunchLogs = false;
    try {
      const res = await launchGameUpdaterInPrefix({
        appidU32: hostSc.appid_u32,
        updaterExePath: launcherPath,
        preferredProton: overview?.installed_dwproton_tool_id ?? hostSc.proton_tool ?? selectedProtonTool,
        accountId: selectedAccountId || null,
        ensureBorderless: true,
      });
      smartLaunchReport = res;
      if (res.launched) {
        toast.ok("已拉起本机米哈游启动器！请在左侧切到《崩坏：星穹铁道》，安装路径改到 Z:\\home\\deck\\Games\\StarRail");
      } else {
        showSmartLaunchLogs = Boolean(res.log_excerpt);
        toast.warn(res.diagnosis_summary || res.message);
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`拉起米哈游启动器失败：${String(e)}`);
    } finally {
      busyReuseHoYoPlay = false;
    }
  }

  async function handleLaunchUpdaterInPrefix() {
    const sc = primaryHsrShortcut;
    if (!sc || busyUpdaterLaunch) return;
    const launcherPath = resolvedUpdaterExePath;
    if (!launcherPath) {
      toast.warn("尚未自动识别到 launcher.exe，请先点击「浏览定位 launcher.exe」");
      return;
    }
    busyUpdaterLaunch = true;
    showSmartLaunchLogs = false;
    try {
      const res = await launchGameUpdaterInPrefix({
        appidU32: sc.appid_u32,
        updaterExePath: launcherPath,
        preferredProton: overview?.installed_dwproton_tool_id ?? sc.proton_tool ?? selectedProtonTool,
        accountId: selectedAccountId || null,
        ensureBorderless: true,
      });
      smartLaunchReport = res;
      if (res.launched) {
        toast.ok(res.message);
      } else {
        showSmartLaunchLogs = Boolean(res.log_excerpt);
        toast.warn(res.diagnosis_summary || res.message);
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`原前缀拉起米哈游启动器失败：${String(e)}`);
    } finally {
      busyUpdaterLaunch = false;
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
        restartSteam: hsrRestartSteam,
      });
      toast.ok(`已一键切换为「${label}」：${res.message}`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换目标失败：${String(e)}`);
    } finally {
      busyQuickSwitchAppId = null;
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
    showSmartLaunchLogs = false;
    try {
      const res = await launchGameSmartProton({
        appidU32: sc.appid_u32,
        preferredProton: sc.proton_tool || selectedProtonTool || null,
        accountId: selectedAccountId || null,
        autoFallback: true,
      });
      smartLaunchReport = res;
      if (res.launched) {
        toast.ok(res.message);
      } else {
        showSmartLaunchLogs = Boolean(res.log_excerpt);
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
        preferredProton: overview?.installed_dwproton_tool_id ?? selectedProtonTool ?? null,
        resetPrefix,
        accountId: selectedAccountId || null,
        restartSteam: hsrRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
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
        restartSteam: hsrRestartSteam,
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
</script>

<section class="ld-glass-card p-4 space-y-4 min-w-0">
  <!-- ==================== HSR Header & 4-Edition Switcher ==================== -->
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="min-w-0 space-y-1">
      <div class="flex flex-wrap items-center gap-3">
        {#if coverUrl}
          <div
            class="h-12 w-22 sm:h-13 sm:w-24 rounded-xl overflow-hidden border border-border bg-black/30 shrink-0 shadow-sm"
          >
            <img
              src={coverUrl}
              alt="《崩坏：星穹铁道》官方封面"
              class="h-full w-full object-cover object-center"
            />
          </div>
        {:else}
          <span
            class="inline-flex h-8 w-8 items-center justify-center rounded-xl bg-accent-soft text-accent border border-accent/25 shrink-0"
          >
            <Sparkles class="h-4 w-4" />
          </span>
        {/if}
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-base font-semibold text-ink tracking-tight">《崩坏：星穹铁道》</h2>
            <span
              class="inline-flex items-center gap-1 rounded-full bg-amber-500/12 border border-amber-500/30 px-2 py-0.5 text-[10px] font-medium text-warn"
            >
              <span class="h-1.5 w-1.5 rounded-full bg-warn"></span>
              <span>DW-Proton 可玩 · 含官方零风险云游戏</span>
            </span>
          </div>
          <p class="text-[11px] text-ink-muted">
            Steam 商店未上架 · 支持复用本机米哈游启动器与 DW-Proton · 大版本原前缀无损更新
          </p>
        </div>
      </div>
    </div>

    {#if hsrRecipe}
      <div
        class="ld-seg inline-flex flex-wrap items-center gap-1 shrink-0"
        role="tablist"
        aria-label="崩坏：星穹铁道服务器与游玩方式切换"
      >
        {#each hsrRecipe.editions as ed}
          <button
            type="button"
            role="tab"
            aria-selected={activeEditionId === ed.id}
            onclick={() => switchEdition(ed.id)}
            class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeEditionId === ed.id
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            {#if ed.id === "cn-official"}
              <Rocket class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-accent' : ''}" />
            {:else if ed.id === "cn-cloud"}
              <Cloud class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-accent' : ''}" />
            {:else if ed.id === "global"}
              <Globe class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-accent' : ''}" />
            {:else}
              <AlertTriangle class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-warn' : ''}" />
            {/if}
            <span>{ed.label}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if activeEdition}
    <!-- ==================== Local Proton Editions (CN Official / Global) ==================== -->
    {#if activeEdition.supports_proton_install}
      <!-- Honest Non-Official Wine Compatibility Notice Banner -->
      <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3.5 space-y-2">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="flex items-start gap-2 min-w-0 flex-1">
            <ShieldAlert class="h-4 w-4 text-warn shrink-0 mt-0.5" />
            <div class="space-y-1 min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-xs font-semibold text-ink">诚实兼容与合规边界提示（装前必读）</span>
                <span class="rounded bg-amber-500/15 border border-amber-500/30 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                  非官方 Wine 兼容层机制
                </span>
              </div>
              <p class="text-[11px] text-ink-muted leading-relaxed">
                与《原神》原生允许 Proton 不同，《崩坏：星穹铁道》在 Valve 原版 Proton 下无法直接通过客户端校验。开源
                <code class="font-mono text-ink">DW-Proton 11.0-10+</code> 内置了 Wine 层签名兼容机制（不修改任何游戏本体文件、零破解启动器），虽已广泛实机可玩，但仍属社区非官方方案，理论上存在版本大更新短暂失效或协议风险。
              </p>
            </div>
          </div>

          <button
            type="button"
            onclick={() => switchEdition("cn-cloud")}
            class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-accent cursor-pointer"
          >
            <Cloud class="h-3.5 w-3.5" />
            <span>改用零风险《云·星穹铁道》</span>
          </button>
        </div>
      </div>

      <!-- ==================== Active Shortcut Status & Big-Version Update Center ==================== -->
      {#if primaryHsrShortcut && !primaryHsrShortcut.is_cloud_shortcut}
        <div class="rounded-xl border border-accent/30 bg-panel-alt/70 p-3.5 space-y-3">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="space-y-1 min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-xs font-semibold text-ink">{primaryHsrShortcut.app_name}</span>
                {#if currentShortcutMode === "direct_game"}
                  <span class="rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                    本体直启模式 (StarRail.exe)
                  </span>
                {:else if currentShortcutMode === "launcher"}
                  <span class="rounded bg-accent-soft border border-accent/30 px-1.5 py-0.5 text-[10px] font-medium text-accent">
                    米哈游启动器模式 (launcher.exe)
                  </span>
                {:else if currentShortcutMode === "installer"}
                  <span class="rounded bg-amber-500/15 border border-amber-500/30 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                    安装器阶段 · 装完请切到 StarRail.exe
                  </span>
                {/if}
                <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                  {primaryHsrShortcut.proton_tool ?? "未绑定兼容层"}
                </span>
                {#if primaryHsrShortcut.needs_dwproton_for_hsr}
                  <span class="rounded bg-rose-500/15 border border-rose-500/35 px-1.5 py-0.5 text-[10px] font-medium text-danger">
                    必须绑定 DW-Proton 才可进游戏
                  </span>
                {/if}
              </div>
              <p class="font-mono text-[11px] text-ink-muted truncate" title={primaryHsrShortcut.exe_path}>
                {primaryHsrShortcut.exe_path}
              </p>
            </div>

            <div class="flex flex-wrap items-center gap-1.5 shrink-0">
              {#if primaryHsrShortcut.needs_dwproton_for_hsr && overview?.installed_dwproton_tool_id}
                <button
                  type="button"
                  onclick={() => handleBindInstalledDwProton(primaryHsrShortcut!)}
                  disabled={busyProtonAppId === primaryHsrShortcut.appid_u32}
                  class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <ShieldCheck class="h-3.5 w-3.5" />
                  <span>{busyProtonAppId === primaryHsrShortcut.appid_u32 ? "绑定中…" : "一键绑定 DW-Proton"}</span>
                </button>
              {/if}

              {#if primaryHsrShortcut.needs_auto_repair}
                <button
                  type="button"
                  onclick={() => handleRepairShortcut(primaryHsrShortcut!, false)}
                  disabled={busyRepairAppId === primaryHsrShortcut.appid_u32}
                  class="rounded-lg border border-rose-500/40 bg-rose-500/15 hover:bg-rose-500/25 text-danger inline-flex items-center gap-1 px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Wrench class="h-3 w-3" />
                  <span>{busyRepairAppId === primaryHsrShortcut.appid_u32 ? "修复中…" : "一键修复配置"}</span>
                </button>
              {/if}

              <button
                type="button"
                onclick={() => handleSmartProtonLaunch(primaryHsrShortcut!)}
                disabled={busySmartLaunchAppId === primaryHsrShortcut.appid_u32}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <Rocket class="h-3.5 w-3.5" />
                <span>{busySmartLaunchAppId === primaryHsrShortcut.appid_u32 ? "启动中…" : "智能启动"}</span>
              </button>

              <button
                type="button"
                onclick={() => handleLaunchGame(primaryHsrShortcut!)}
                disabled={busyLaunchAppId === primaryHsrShortcut.appid_u32}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <Play class="h-3 w-3" />
                <span>Steam 启动</span>
              </button>

              <button
                type="button"
                onclick={() => handleCreateDesktopIcon(primaryHsrShortcut!)}
                disabled={busyDesktopAppId === primaryHsrShortcut.appid_u32}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <Monitor class="h-3 w-3" />
                <span>{primaryHsrShortcut.desktop_shortcut_exists ? "刷新桌面图标" : "桌面图标"}</span>
              </button>

              <button
                type="button"
                onclick={() => openRetargetModal(primaryHsrShortcut!)}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
              >
                <ArrowLeftRight class="h-3 w-3" />
                <span>切换目标 EXE</span>
              </button>
            </div>
          </div>

          <!-- Big-Version Update Center -->
          <div class="rounded-xl border border-border bg-panel p-3 space-y-2.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-1.5">
                <RefreshCw class="h-3.5 w-3.5 text-accent" />
                <h3 class="text-xs font-semibold text-ink">大版本更新与模式切换中心（免改直启 · 免重启 Steam）</h3>
              </div>
              <span class="text-[10px] text-ink-subtle">
                每 6 周版本更新时：先同步 DW-Proton → 原前缀拉起启动器更新 → 回游戏模式直启
              </span>
            </div>

            <div class="grid grid-cols-1 lg:grid-cols-3 gap-2.5">
              <!-- Update Step 1 -->
              <div class="ld-sub-tile p-2.5 flex flex-col justify-between gap-2">
                <div class="space-y-1">
                  <div class="text-[11px] font-semibold text-ink">① 同步最新 DW-Proton（可选）</div>
                  <p class="text-[10px] text-ink-muted leading-relaxed">
                    若星铁大版本更新后提示异常，优先拉取最新开源 DW-Proton 镜像并自动绑定。
                  </p>
                </div>
                <button
                  type="button"
                  onclick={() => handleInstallDwProton(primaryHsrShortcut?.appid_u32 ?? null)}
                  disabled={busyInstallingDwProton}
                  class="ld-btn-ghost w-full justify-center inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Download class="h-3 w-3 text-accent" />
                  <span>{busyInstallingDwProton ? "同步中…" : "检查并更新 DW-Proton"}</span>
                </button>
              </div>

              <!-- Update Step 2 -->
              <div class="ld-sub-tile p-2.5 flex flex-col justify-between gap-2">
                <div class="space-y-1">
                  <div class="text-[11px] font-semibold text-ink">② 原前缀无损拉起米哈游启动器</div>
                  <p class="text-[10px] text-ink-muted leading-relaxed">
                    不修改游戏模式直启目标，直接在当前前缀启动 <code class="font-mono">launcher.exe</code> 下载更新包。
                  </p>
                  {#if resolvedUpdaterExePath}
                    <p class="font-mono text-[10px] text-ink-subtle truncate" title={resolvedUpdaterExePath}>
                      {resolvedUpdaterExePath}
                    </p>
                  {/if}
                </div>
                <div class="flex items-center gap-1.5">
                  <button
                    type="button"
                    onclick={handleLaunchUpdaterInPrefix}
                    disabled={busyUpdaterLaunch || !resolvedUpdaterExePath}
                    class="ld-btn-pri flex-1 justify-center inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Download class="h-3 w-3" />
                    <span>{busyUpdaterLaunch ? "拉起中…" : "一键启动更新器"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() => handlePickExe("updater")}
                    disabled={busyPickingExe}
                    title="手动定位 launcher.exe"
                    class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] cursor-pointer"
                  >
                    <FolderOpen class="h-3 w-3 text-accent" />
                  </button>
                </div>
              </div>

              <!-- Update Step 3 -->
              <div class="ld-sub-tile p-2.5 flex flex-col justify-between gap-2">
                <div class="space-y-1">
                  <div class="text-[11px] font-semibold text-ink">③ 更新完毕 → 确认直启目标</div>
                  <p class="text-[10px] text-ink-muted leading-relaxed">
                    日常保持 <code class="font-mono">StarRail.exe</code> 直启最省内存且手柄最稳。
                  </p>
                </div>
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if detectedGameExe && primaryHsrShortcut.exe_path.toLowerCase() !== detectedGameExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() =>
                        handleInstantSwitchTarget(primaryHsrShortcut!, detectedGameExe!.path, "星穹铁道本体直启")}
                      disabled={busyQuickSwitchAppId === primaryHsrShortcut.appid_u32}
                      class="ld-btn-pri flex-1 justify-center inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Play class="h-3 w-3" />
                      <span>切回 StarRail.exe 直启</span>
                    </button>
                  {:else}
                    <span class="inline-flex items-center gap-1 text-[11px] text-ok font-medium">
                      <CheckCircle2 class="h-3.5 w-3.5" />
                      <span>已是直启模式，直接回游戏模式开玩</span>
                    </span>
                  {/if}
                </div>
              </div>
            </div>

            <!-- Maintenance mini-toolbar -->
            <div class="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-border/60">
              <div class="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onclick={() => handleApplyDisplayFix(primaryHsrShortcut!, true, null)}
                  disabled={busyDisplayFixAppId === primaryHsrShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                >
                  {#if primaryHsrShortcut.wine_borderless_applied}
                    <Check class="h-3 w-3 text-ok" />
                  {:else}
                    <Monitor class="h-3 w-3 text-accent" />
                  {/if}
                  <span>{primaryHsrShortcut.wine_borderless_applied ? "已修启动器顶部裁切" : "修复启动器裁切 (无边框)"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => handleDiagnoseCrashLogs(primaryHsrShortcut!)}
                  disabled={busyDiagnosingCrashAppId === primaryHsrShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Stethoscope class="h-3 w-3 text-accent" />
                  <span>{busyDiagnosingCrashAppId === primaryHsrShortcut.appid_u32 ? "分析中…" : "诊断星铁日志"}</span>
                </button>
              </div>
              <button
                type="button"
                onclick={onOpenShortcutsTab}
                class="text-[11px] text-accent hover:underline cursor-pointer"
              >
                前往「已托管快捷方式」查看全部条目 →
              </button>
            </div>
          </div>
        </div>
      {/if}

      <!-- Smart Launch / Crash Diagnosis Reports -->
      {#if smartLaunchReport}
        <div class="rounded-xl border border-border bg-panel-alt p-3 space-y-2 text-[11px]">
          <div class="flex items-start justify-between gap-2">
            <div class="space-y-0.5 min-w-0">
              <div class="font-semibold {smartLaunchReport.launched ? 'text-ok' : 'text-danger'}">
                {smartLaunchReport.message}
              </div>
              <p class="text-ink-muted leading-relaxed">{smartLaunchReport.diagnosis_summary}</p>
            </div>
            <button
              type="button"
              onclick={() => (smartLaunchReport = null)}
              class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer shrink-0"
              aria-label="关闭启动反馈"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
          {#if smartLaunchReport.log_excerpt}
            <button
              type="button"
              onclick={() => (showSmartLaunchLogs = !showSmartLaunchLogs)}
              class="ld-btn-ghost rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer"
            >
              {showSmartLaunchLogs ? "收起启动日志" : "查看启动日志"}
            </button>
            {#if showSmartLaunchLogs}
              <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/45 p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{smartLaunchReport.log_excerpt}</pre>
            {/if}
          {/if}
        </div>
      {/if}

      {#if crashDiagnosisReport}
        <div class="rounded-xl border border-border bg-panel-alt p-3 space-y-2 text-[11px]">
          <div class="flex items-start justify-between gap-2">
            <div class="space-y-1 min-w-0">
              <div class="flex items-center gap-2">
                <Stethoscope class="h-3.5 w-3.5 text-accent" />
                <span class="font-semibold text-ink">日志自动诊断结果</span>
                <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                  {crashDiagnosisReport.detected_issue_code}
                </span>
              </div>
              <p class="text-ink font-medium">{crashDiagnosisReport.summary}</p>
              <p class="text-ink-muted">{crashDiagnosisReport.recommendation}</p>
            </div>
            <button
              type="button"
              onclick={() => (crashDiagnosisReport = null)}
              class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer shrink-0"
              aria-label="关闭日志诊断"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
          {#if crashDiagnosisReport.excerpt}
            <button
              type="button"
              onclick={() => (showCrashExcerpt = !showCrashExcerpt)}
              class="ld-btn-ghost rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer"
            >
              {showCrashExcerpt ? "收起日志片段" : "查看日志片段"}
            </button>
            {#if showCrashExcerpt}
              <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/45 p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{crashDiagnosisReport.excerpt}</pre>
            {/if}
          {/if}
        </div>
      {/if}

      <!-- ==================== 4-Step Zero-Pitfall Setup Playbook ==================== -->
      <div class="rounded-xl border border-border bg-panel-alt/40 overflow-hidden">
        <button
          type="button"
          onclick={() => (showSetupWizard = !showSetupWizard)}
          class="w-full flex items-center justify-between gap-2 px-3.5 py-2.5 text-left hover:bg-panel-alt/80 transition-colors cursor-pointer"
        >
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <span class="text-xs font-semibold text-ink">
              《崩坏：星穹铁道》3 步零踩坑安装部署（已装《原神》可直复米哈游启动器）
            </span>
            {#if hsrReadyToPlay}
              <span class="rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                已就绪 · 已自动折叠
              </span>
            {:else if overview?.has_dwproton_installed && detectedLauncherExe}
              <span class="rounded bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-[10px] font-medium text-accent">
                已检测到 DW-Proton 与米哈游启动器 · 第 1/2 步可秒过
              </span>
            {/if}
          </div>
          {#if showSetupWizard}
            <ChevronUp class="h-4 w-4 text-ink-muted shrink-0" />
          {:else}
            <ChevronDown class="h-4 w-4 text-ink-muted shrink-0" />
          {/if}
        </button>

        {#if showSetupWizard}
          <div class="border-t border-border p-3.5 space-y-3">
            <!-- Step 1: DW-Proton -->
            <div class="ld-sub-tile p-3 space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span
                    class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold shrink-0 {overview?.has_dwproton_installed
                      ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                      : 'bg-accent-soft text-accent border border-accent/30'}"
                  >
                    1
                  </span>
                  <div class="min-w-0">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="text-xs font-semibold text-ink">安装开源 DW-Proton（11.0-10+ · 国内镜像直连）</span>
                      {#if overview?.has_dwproton_installed}
                        <span class="inline-flex items-center gap-1 rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                          <Check class="h-3 w-3" />
                          <span>已就绪 · {overview.installed_dwproton_display_name ?? overview.installed_dwproton_tool_id}</span>
                        </span>
                      {/if}
                    </div>
                    <p class="text-[11px] text-ink-muted">
                      《星穹铁道》本地直玩必须使用 DW-Proton；若你之前已为《原神》安装过，此步自动复用无需重下。
                    </p>
                  </div>
                </div>

                <button
                  type="button"
                  onclick={() => handleInstallDwProton(primaryHsrShortcut?.appid_u32 ?? null)}
                  disabled={busyInstallingDwProton}
                  class="{overview?.has_dwproton_installed
                    ? 'ld-btn-ghost'
                    : 'ld-btn-pri'} inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
                >
                  <Cpu class="h-3.5 w-3.5" />
                  <span>
                    {busyInstallingDwProton
                      ? "镜像安装中…"
                      : overview?.has_dwproton_installed
                        ? "重新检查 / 升级 DW-Proton"
                        : "一键国内直连安装 DW-Proton"}
                  </span>
                </button>
              </div>

              {#if dwProtonProgress && dwProtonProgress.stage !== "idle"}
                <div class="rounded-lg border border-border bg-panel p-2.5 space-y-1.5 text-[11px]">
                  <div class="flex items-start justify-between gap-2">
                    <span
                      class="font-medium break-words leading-relaxed min-w-0 flex-1 {dwProtonProgress.stage === 'error'
                        ? 'text-danger'
                        : dwProtonProgress.stage === 'done'
                          ? 'text-ok'
                          : 'text-ink'}"
                    >
                      {dwProtonProgress.message}
                    </span>
                    <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                      {Math.round(dwProtonProgress.percent)}%
                    </span>
                  </div>
                  {#if dwProtonProgress.stage !== "error"}
                    <div class="h-1.5 w-full overflow-hidden rounded-full bg-panel-alt">
                      <div
                        class="h-full rounded-full bg-accent transition-all duration-300"
                        style={`width: ${Math.min(100, Math.max(2, dwProtonProgress.percent))}%`}
                      ></div>
                    </div>
                  {/if}
                </div>
              {/if}
            </div>

            <!-- Step 2: Reuse existing HoYoPlay OR Download official installer -->
            <div class="ld-sub-tile p-3 space-y-2.5">
              <div class="flex flex-wrap items-start justify-between gap-2">
                <div class="flex items-start gap-2 min-w-0 flex-1">
                  <span
                    class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold shrink-0 mt-0.5 {detectedGameExe
                      ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                      : 'bg-accent-soft text-accent border border-accent/30'}"
                  >
                    2
                  </span>
                  <div class="min-w-0 space-y-1">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="text-xs font-semibold text-ink">下载《星穹铁道》本体至内置 SSD（强烈建议复用已有米哈游启动器）</span>
                      {#if detectedGameExe}
                        <span class="rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                          已扫描到 StarRail.exe
                        </span>
                      {/if}
                    </div>
                    <p class="text-[11px] text-ink-muted leading-relaxed">
                      安装本体约需 <strong class="text-ink">100 GB</strong> 可用空间（当前磁盘：{hasSufficientDiskForHsr ? "空间充足" : "建议先清理存储"}）。切勿装在默认 C 盘（<code class="font-mono">compatdata</code> 内），务必在启动器中改为下方外置路径：
                    </p>
                  </div>
                </div>
              </div>

              <!-- Recommended Wine install path copy pill -->
              <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-panel px-2.5 py-2">
                <div class="flex items-center gap-2 min-w-0">
                  <HardDrive class="h-3.5 w-3.5 text-accent shrink-0" />
                  <span class="text-[11px] text-ink-muted shrink-0">推荐安装路径：</span>
                  <code class="font-mono text-[11px] text-ink truncate">{recommendedHsrWinePath}</code>
                </div>
                <button
                  type="button"
                  onclick={() => copyText("hsr-wine-path", recommendedHsrWinePath, "推荐安装路径")}
                  class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-md px-2 py-1 text-[10px] font-medium cursor-pointer"
                >
                  {#if copiedKey === "hsr-wine-path"}
                    <Check class="h-3 w-3 text-ok" />
                    <span class="text-ok">已复制</span>
                  {:else}
                    <Copy class="h-3 w-3" />
                    <span>一键复制路径</span>
                  {/if}
                </button>
              </div>

              <!-- Smart Reuse HoYoPlay Fast-Path -->
              {#if detectedLauncherExe && reusableHoYoPlayShortcut && activeEditionId === "cn-official"}
                <div class="rounded-lg border border-emerald-500/30 bg-emerald-500/8 p-2.5 flex flex-wrap items-center justify-between gap-2">
                  <div class="min-w-0 space-y-0.5">
                    <div class="text-[11px] font-semibold text-ink">
                      已检测到本机米哈游启动器（无需重下安装器！）
                    </div>
                    <p class="text-[10px] text-ink-muted truncate" title={detectedLauncherExe.path}>
                      复用 {detectedLauncherExe.path} → 打开后点左侧《崩坏：星穹铁道》并填入上方路径下载即可
                    </p>
                  </div>
                  <button
                    type="button"
                    onclick={handleReuseExistingHoYoPlay}
                    disabled={busyReuseHoYoPlay}
                    class="ld-btn-pri shrink-0 inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Rocket class="h-3.5 w-3.5" />
                    <span>{busyReuseHoYoPlay ? "正在拉起…" : "拉起已有米哈游启动器下载星铁"}</span>
                  </button>
                </div>
              {/if}

              <!-- Fresh Official CDN Installer Download Fallback -->
              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onclick={() => handleDownloadOfficialInstaller(activeEditionId)}
                  disabled={busyDownloadingInstaller}
                  class="{detectedLauncherExe && reusableHoYoPlayShortcut
                    ? 'ld-btn-ghost'
                    : 'ld-btn-pri'} inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Download class="h-3.5 w-3.5" />
                  <span>
                    {busyDownloadingInstaller
                      ? "正在直连官方 CDN 下载…"
                      : activeEditionId === "global"
                        ? "内置直连下载 HoYoPlay 国际服安装器"
                        : "未装启动器？内置直连下载星铁官方安装器"}
                  </span>
                </button>
                <button
                  type="button"
                  onclick={() => handleOpenOfficialUrl(activeEditionId)}
                  disabled={busyOpeningUrl}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <ExternalLink class="h-3 w-3" />
                  <span>打开官网页面</span>
                </button>
              </div>

              {#if downloadProgress && downloadProgress.stage !== "idle"}
                <div class="rounded-lg border border-border bg-panel p-2.5 space-y-1.5 text-[11px]">
                  <div class="flex items-start justify-between gap-2">
                    <span
                      class="font-medium break-words min-w-0 flex-1 {downloadProgress.stage === 'error'
                        ? 'text-danger'
                        : downloadProgress.stage === 'done'
                          ? 'text-ok'
                          : 'text-ink'}"
                    >
                      {downloadProgress.message}
                    </span>
                    <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                      {downloadProgress.total_bytes > 0
                        ? `${formatBytes(downloadProgress.downloaded_bytes)} / ${formatBytes(downloadProgress.total_bytes)}`
                        : `${Math.round(downloadProgress.percent)}%`}
                    </span>
                  </div>
                  {#if downloadProgress.stage !== "error"}
                    <div class="h-1.5 w-full overflow-hidden rounded-full bg-panel-alt">
                      <div
                        class="h-full rounded-full bg-accent transition-all duration-300"
                        style={`width: ${Math.min(100, Math.max(2, downloadProgress.percent))}%`}
                      ></div>
                    </div>
                  {/if}
                </div>
              {/if}
            </div>

            <!-- Step 3: Register StarRail.exe (or Installer) into Steam -->
            <div class="ld-sub-tile p-3 space-y-2.5">
              <div class="flex items-center gap-2">
                <span
                  class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold shrink-0 {primaryHsrShortcut
                    ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                    : 'bg-accent-soft text-accent border border-accent/30'}"
                >
                  3
                </span>
                <span class="text-xs font-semibold text-ink">
                  将 <code class="font-mono">StarRail.exe</code>（或安装包）一键接入 Steam 并绑定 DW-Proton
                </span>
              </div>

              {#if filteredInstallations.length > 0 || filteredInstallers.length > 0}
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-[10px] text-ink-subtle">已自动扫描：</span>
                  {#each [...filteredInstallations, ...filteredInstallers] as bin (bin.path)}
                    <button
                      type="button"
                      onclick={() => pickDetectedBinaryForHsr(bin)}
                      class="rounded-md border px-2 py-1 text-[10px] font-medium cursor-pointer transition-colors {hsrExePath === bin.path
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      {bin.file_name}
                      {#if bin.kind === "game_exe"}
                        <span class="text-ok ml-1">· 推荐直启</span>
                      {/if}
                    </button>
                  {/each}
                </div>
              {/if}

              <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                <label class="space-y-1 min-w-0">
                  <span class="text-[11px] text-ink-muted">目标 .exe 路径（下完本体后直接选 StarRail.exe）</span>
                  <div class="flex items-center gap-1.5">
                    <input
                      type="text"
                      bind:value={hsrExePath}
                      placeholder="/home/deck/Games/StarRail/Games/StarRail.exe"
                      class="flex-1 min-w-0 rounded-lg border border-border bg-panel px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                    />
                    <button
                      type="button"
                      onclick={() => handlePickExe("hsr")}
                      disabled={busyPickingExe}
                      class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] cursor-pointer"
                    >
                      <FolderOpen class="h-3.5 w-3.5 text-accent" />
                      <span>浏览</span>
                    </button>
                  </div>
                </label>

                <label class="space-y-1 min-w-0">
                  <span class="text-[11px] text-ink-muted">Steam 快捷方式名称</span>
                  <input
                    type="text"
                    bind:value={hsrAppName}
                    class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                  />
                </label>

                <label class="space-y-1 min-w-0">
                  <span class="text-[11px] text-ink-muted">绑定兼容层（强烈建议选 DW-Proton）</span>
                  <select
                    bind:value={selectedProtonTool}
                    class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                  >
                    {#each overview?.proton_tools ?? [] as tool}
                      <option value={tool.tool_id}>{tool.display_name}</option>
                    {/each}
                  </select>
                </label>

                <div class="flex flex-wrap items-end justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-3 text-[11px] text-ink-muted pb-1">
                    <label class="flex items-center gap-1.5 cursor-pointer">
                      <input type="checkbox" bind:checked={hsrRestartSteam} class="accent-accent rounded" />
                      <span>自动安全重启 Steam</span>
                    </label>
                    <label class="flex items-center gap-1.5 cursor-pointer">
                      <input type="checkbox" bind:checked={hsrCreateDesktop} class="accent-accent rounded" />
                      <span>生成桌面图标</span>
                    </label>
                  </div>
                  <button
                    type="button"
                    onclick={handleRegisterHsr}
                    disabled={busyRegisterHsr}
                    class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Rocket class="h-3.5 w-3.5" />
                    <span>{busyRegisterHsr ? "正在接入 Steam…" : "一键接入 Steam 游戏库"}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        {/if}
      </div>

      <!-- ==================== Real-Device Controller & 60 FPS Playbook ==================== -->
      {#if hsrRecipe}
        <div class="grid grid-cols-1 lg:grid-cols-2 gap-3">
          <div class="ld-sub-tile p-3.5 space-y-2">
            <div class="flex items-center gap-2">
              <Gamepad2 class="h-4 w-4 text-accent" />
              <h3 class="text-xs font-semibold text-ink">Steam Deck 手柄切入与按键保护指南</h3>
            </div>
            <ul class="space-y-1.5 text-[11px] text-ink-muted leading-relaxed">
              {#each hsrRecipe.gamepad_checklist as item}
                <li>• {item}</li>
              {/each}
            </ul>
          </div>

          <div class="ld-sub-tile p-3.5 space-y-2">
            <div class="flex items-center gap-2">
              <Sparkles class="h-4 w-4 text-accent" />
              <h3 class="text-xs font-semibold text-ink">60 帧画质预设与大版本更新闭环</h3>
            </div>
            <ul class="space-y-1.5 text-[11px] text-ink-muted leading-relaxed">
              {#each hsrRecipe.first_boot_checklist as item}
                <li>• {item}</li>
              {/each}
            </ul>
          </div>
        </div>
      {/if}

    <!-- ==================== Cloud HSR Edition (Official Zero-Risk) ==================== -->
    {:else if activeEdition.supports_cloud_shortcut}
      <div class="ld-sub-tile p-4 space-y-3.5">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="space-y-1 min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-2">
              <Cloud class="h-4 w-4 text-accent" />
              <h3 class="text-sm font-semibold text-ink">官方《云·星穹铁道》 · 零风险免 100 GB 硬盘</h3>
              <span class="rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                官方直连 · 零封号顾虑
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">{activeEdition.summary}</p>
          </div>
          <button
            type="button"
            onclick={() => handleOpenOfficialUrl("cn-cloud")}
            disabled={busyOpeningUrl}
            class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer"
          >
            <ExternalLink class="h-3.5 w-3.5" />
            <span>打开网页版</span>
          </button>
        </div>

        <ul class="space-y-1 text-[11px] text-ink-muted">
          {#each activeEdition.caveats as note}
            <li>• {note}</li>
          {/each}
        </ul>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1 border-t border-border">
          <label class="space-y-1">
            <span class="text-[11px] text-ink-muted">Steam 快捷方式显示名称</span>
            <input
              type="text"
              bind:value={cloudDisplayName}
              class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
            />
          </label>
          <div class="flex flex-col justify-end gap-2">
            <div class="text-[11px] text-ink-muted">
              检测到云游戏容器：{installedCloudBrowser
                ? installedCloudBrowser.display_name
                : "未安装 Chrome/Edge Flatpak（将直接用系统浏览器打开）"}
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-4 text-[11px] text-ink-muted">
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={cloudRestartSteam} class="accent-accent rounded" />
              <span>自动安全重启 Steam</span>
            </label>
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={cloudCreateDesktop} class="accent-accent rounded" />
              <span>同时生成桌面图标</span>
            </label>
          </div>
          <button
            type="button"
            onclick={handleRegisterCloudHsr}
            disabled={busyCloudRegister}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Cloud class="h-3.5 w-3.5" />
            <span>{busyCloudRegister ? "正在注册…" : "一键将《云·星穹铁道》加入 Steam"}</span>
          </button>
        </div>
      </div>

    <!-- ==================== Bilibili Edition (Honest Advisory) ==================== -->
    {:else}
      <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-4 space-y-2.5">
        <div class="flex items-center gap-2">
          <Info class="h-4 w-4 text-warn" />
          <h3 class="text-sm font-semibold text-ink">{activeEdition.label} · 兼容说明</h3>
        </div>
        <p class="text-xs text-ink-muted leading-relaxed">{activeEdition.summary}</p>
        <ul class="space-y-1 text-[11px] text-ink-muted">
          {#each activeEdition.caveats as note}
            <li>• {note}</li>
          {/each}
        </ul>
      </div>
    {/if}
  {/if}
</section>
