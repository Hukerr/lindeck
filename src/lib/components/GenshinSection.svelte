<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import {
    AlertTriangle,
    ArrowLeft,
    ArrowLeftRight,
    ArrowRight,
    Check,
    CheckCircle2,
    ClipboardCheck,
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
    ListOrdered,
    Monitor,
    Play,
    RefreshCw,
    Rocket,
    ShieldAlert,
    ShieldCheck,
    Sparkles,
    Stethoscope,
    Trash2,
    Wrench,
    X,
  } from "lucide-svelte";
  import { formatBytes } from "../format";
  import {
    applyGameDisplayFix,
    cleanProtonLogs,
    createGameDesktopShortcut,
    diagnoseGenshinCrashLogs,
    downloadGameOfficialInstaller,
    getCommunityProtonInstallProgress,
    getGameInstallerDownloadProgress,
    installCommunityProtonRuntime,
    installSteamRuntimeTool,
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

  type GenshinStageId = "prereq" | "setup" | "runtime";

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

  // ==================== Local Genshin Section State ====================

  let activeEditionId = $state<string>("cn-official");
  let activeStage = $state<GenshinStageId>("prereq");
  let stageInitialized = $state<boolean>(false);

  let selectedProtonTool = $state<string>("proton_experimental");
  let genshinExePath = $state<string>("");
  let genshinAppName = $state<string>("原神 (国服官服)");
  let genshinMountSd = $state<boolean>(false);
  let genshinRestartSteam = $state<boolean>(true);
  let genshinCreateDesktop = $state<boolean>(true);
  let initializedDefaults = $state<boolean>(false);
  let protonToolInitialized = false;
  let exePathInitialized = false;
  let destroyed = false;
  let installerPollTimer: ReturnType<typeof setInterval> | null = null;
  let dwProtonPollTimer: ReturnType<typeof setInterval> | null = null;
  let installerRunToken = 0;
  let dwProtonRunToken = 0;

  // Cloud Genshin state
  let cloudDisplayName = $state<string>("云·原神 (官方云游戏)");
  let cloudRestartSteam = $state<boolean>(true);
  let cloudCreateDesktop = $state<boolean>(true);
  let busyCloudRegister = $state<boolean>(false);

  // Action busy flags
  let busyRegisterGenshin = $state<boolean>(false);
  let busyLaunchAppId = $state<number | null>(null);
  let busySmartLaunchAppId = $state<number | null>(null);
  let busyUpdaterLaunch = $state<boolean>(false);
  let busyRepairAppId = $state<number | null>(null);
  let busyInstallRuntimeId = $state<number | null>(null);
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
  let busyCleaningLogs = $state<boolean>(false);
  let busyDisplayFixAppId = $state<number | null>(null);
  let busyQuickSwitchAppId = $state<number | null>(null);
  let smartLaunchReport = $state<SmartProtonLaunchResult | null>(null);
  let showSmartLaunchLogs = $state<boolean>(false);
  let customUpdaterPath = $state<string>("");
  let copiedKey = $state<string | null>(null);

  // ==================== Derived Data ====================

  let genshinRecipe = $derived<GameRecipe | null>(
    overview?.recipes.find((r) => r.id === "genshin-impact") ?? null,
  );

  let activeEdition = $derived<GameEdition | null>(
    genshinRecipe?.editions.find((e) => e.id === activeEditionId) ??
      genshinRecipe?.editions[0] ??
      null,
  );

  let genshinShortcuts = $derived<ManagedGameShortcut[]>(
    (overview?.managed_shortcuts ?? []).filter((s) => s.recipe_id === "genshin-impact"),
  );

  let primaryGenshinShortcut = $derived<ManagedGameShortcut | null>(
    genshinShortcuts.find((s) => s.edition_id === activeEditionId) ??
      genshinShortcuts.find((s) => !s.is_cloud_shortcut) ??
      genshinShortcuts[0] ??
      null,
  );

  let installedCloudBrowser = $derived(
    (overview?.cloud_browsers ?? []).find((b) => b.installed) ?? null,
  );

  let recommendedWinePath = $derived(
    overview?.recommended_install_volume ?? "Z:\\home\\deck\\Games\\GenshinImpact",
  );

  let filteredInstallers = $derived.by(() => {
    const all = overview?.detected_installers ?? [];
    if (activeEditionId === "global") {
      const exact = all.filter((i) => i.edition_hint === "global");
      return exact.length > 0 ? exact : all;
    }
    return all;
  });

  let filteredInstallations = $derived.by(() => {
    const all = overview?.detected_installations ?? [];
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

  let detectedLauncherExe = $derived.by<DetectedGameBinary | null>(() => {
    const launchers = filteredInstallations.filter((b) => b.kind === "launcher");
    if (launchers.length === 0) return null;
    const sc = primaryGenshinShortcut;
    if (sc && !sc.is_cloud_shortcut && sc.appid_u32 > 0) {
      const prefixNeedle = `/compatdata/${sc.appid_u32}/`;
      const samePrefix = launchers.find(
        (b) => b.path.includes(prefixNeedle) && b.file_name.toLowerCase() === "launcher.exe",
      );
      if (samePrefix) return samePrefix;
      const samePrefixAny = launchers.find((b) => b.path.includes(prefixNeedle));
      if (samePrefixAny) return samePrefixAny;
    }
    return launchers.find((b) => b.file_name.toLowerCase() === "launcher.exe") ?? launchers[0];
  });

  let resolvedUpdaterExePath = $derived<string>(
    customUpdaterPath.trim() || detectedLauncherExe?.path || "",
  );

  let currentShortcutMode = $derived.by<
    "unregistered" | "installer" | "launcher" | "direct_game" | "cloud"
  >(() => {
    const sc = primaryGenshinShortcut;
    if (!sc) return "unregistered";
    if (sc.is_cloud_shortcut) return "cloud";
    if (sc.is_installer_target) return "installer";
    const lower = sc.exe_path.toLowerCase();
    if (lower.endsWith("yuanshen.exe") || lower.endsWith("genshinimpact.exe")) {
      return "direct_game";
    }
    if (lower.endsWith("launcher.exe")) {
      return "launcher";
    }
    return "direct_game";
  });

  let prereqAllGreen = $derived<boolean>(
    Boolean(
      overview?.any_volume_meets_genshin_req &&
        overview?.has_dwproton_installed &&
        overview?.sniper_runtime_installed,
    ),
  );

  let cnReadyToPlay = $derived<boolean>(
    Boolean(
      overview?.has_dwproton_installed &&
        primaryGenshinShortcut &&
        !primaryGenshinShortcut.is_installer_target &&
        !primaryGenshinShortcut.is_cloud_shortcut &&
        !primaryGenshinShortcut.needs_dwproton_for_cn_genshin &&
        !primaryGenshinShortcut.needs_auto_repair,
    ),
  );

  onDestroy(() => {
    destroyed = true;
    installerRunToken += 1;
    dwProtonRunToken += 1;
    if (installerPollTimer) {
      clearInterval(installerPollTimer);
      installerPollTimer = null;
    }
    if (dwProtonPollTimer) {
      clearInterval(dwProtonPollTimer);
      dwProtonPollTimer = null;
    }
  });

  // Sync defaults once overview loads
  $effect(() => {
    const data = overview;
    if (!data) return;

    untrack(() => {
      if (!initializedDefaults) {
        genshinMountSd = data.has_removable_storage;
        initializedDefaults = true;
      }

      if (!protonToolInitialized && data.recommended_proton_tool) {
        const curInstalled = data.proton_tools.some(
          (t) => t.tool_id === selectedProtonTool && t.installed,
        );
        if (!curInstalled || data.has_dwproton_installed) {
          selectedProtonTool = data.recommended_proton_tool;
        }
        protonToolInitialized = true;
      }

      if (!exePathInitialized) {
        if (!genshinExePath) {
          if (data.detected_installers.length > 0) {
            genshinExePath = data.detected_installers[0].path;
          } else if (data.detected_installations.length > 0) {
            genshinExePath = data.detected_installations[0].path;
          }
        }
        exePathInitialized = true;
      }

      // Smart initial stage: ready users land in "运行与更新", new users start at "前提检查"
      if (!stageInitialized) {
        activeStage = cnReadyToPlay ? "runtime" : "prereq";
        stageInitialized = true;
      }
    });
  });

  // ==================== Handlers ====================

  function switchEdition(editionId: string) {
    activeEditionId = editionId;
    const ed = genshinRecipe?.editions.find((e) => e.id === editionId);
    if (ed && ed.supports_proton_install) {
      genshinAppName = ed.recommended_shortcut_name;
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

  function pickDetectedBinaryForGenshin(bin: DetectedGameBinary) {
    genshinExePath = bin.path;
    if (
      !genshinAppName.trim() ||
      genshinAppName.startsWith("原神") ||
      genshinAppName.startsWith("Genshin")
    ) {
      genshinAppName =
        activeEditionId === "global"
          ? "Genshin Impact (国际服)"
          : bin.recommended_shortcut_name || "原神 (国服官服)";
    }
    toast.info(`已选中：${bin.file_name}`);
  }

  async function handleOpenOfficialUrl(editionId: string) {
    if (busyOpeningUrl) return;
    busyOpeningUrl = true;
    try {
      const res = await openGameOfficialUrl({ recipeId: "genshin-impact", editionId });
      toast.ok(res.message);
    } catch (e) {
      toast.error(String(e));
    } finally {
      busyOpeningUrl = false;
    }
  }

  async function handleDownloadOfficialInstaller(editionId: string) {
    if (busyDownloadingInstaller || destroyed) return;
    if (installerPollTimer) {
      clearInterval(installerPollTimer);
      installerPollTimer = null;
    }
    const token = ++installerRunToken;
    busyDownloadingInstaller = true;
    downloadProgress = {
      active: true,
      recipe_id: "genshin-impact",
      edition_id: editionId,
      file_name: "",
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 0,
      speed_bps: 0,
      stage: "resolving",
      message: "正在直连官方接口解析最新版安装包…",
      error: null,
    };

    installerPollTimer = setInterval(async () => {
      if (destroyed || token !== installerRunToken || !busyDownloadingInstaller) return;
      try {
        const snap = await getGameInstallerDownloadProgress();
        if (destroyed || token !== installerRunToken || !busyDownloadingInstaller) return;
        if (snap.active || snap.stage === "downloading" || snap.stage === "verifying") {
          downloadProgress = snap;
        }
      } catch {
        // Ignore transient poll errors
      }
    }, 400);

    try {
      const res = await downloadGameOfficialInstaller({ recipeId: "genshin-impact", editionId });
      if (destroyed || token !== installerRunToken) return;
      downloadProgress = {
        active: false,
        recipe_id: "genshin-impact",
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
      genshinExePath = res.file_path;
      exePathInitialized = true;
      const ed = genshinRecipe?.editions.find((e) => e.id === editionId);
      if (ed && ed.supports_proton_install) {
        genshinAppName = ed.recommended_shortcut_name;
      }
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      if (destroyed || token !== installerRunToken) return;
      downloadProgress = {
        active: false,
        recipe_id: "genshin-impact",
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
      toast.error(`官方启动器下载失败：${String(e)}`);
    } finally {
      if (token === installerRunToken) {
        if (installerPollTimer) {
          clearInterval(installerPollTimer);
          installerPollTimer = null;
        }
        if (!destroyed) {
          busyDownloadingInstaller = false;
        }
      }
    }
  }

  async function handlePickExe(target: "genshin" | "updater") {
    if (busyPickingExe) return;
    busyPickingExe = true;
    try {
      const picked = await pickGameExePath(target === "genshin");
      if (!picked) return;
      if (target === "genshin") {
        genshinExePath = picked;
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

  async function handleRegisterGenshin() {
    if (busyRegisterGenshin) return;
    const exe = genshinExePath.trim();
    const name = genshinAppName.trim();
    if (!exe) {
      toast.warn("请先完成步骤 2 下载安装包，或手动选择 .exe 路径");
      return;
    }
    if (!name) {
      toast.warn("请输入 Steam 快捷方式显示名称");
      return;
    }
    busyRegisterGenshin = true;
    try {
      const res = await registerNonSteamGame({
        exe_path: exe,
        app_name: name,
        proton_tool: selectedProtonTool,
        account_id: selectedAccountId || null,
        recipe_id: "genshin-impact",
        edition_id: activeEditionId,
        enable_microsd_mount: genshinMountSd,
        extra_launch_options: null,
        create_desktop_shortcut: genshinCreateDesktop,
        restart_steam: genshinRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`接入 Steam 失败：${String(e)}`);
    } finally {
      busyRegisterGenshin = false;
    }
  }

  async function handleRegisterCloudGenshin() {
    if (busyCloudRegister) return;
    busyCloudRegister = true;
    try {
      const res = await registerCloudWebShortcut({
        recipeId: "genshin-impact",
        displayName: cloudDisplayName.trim() || "云·原神 (官方云游戏)",
        accountId: selectedAccountId || null,
        restartSteam: cloudRestartSteam,
        createDesktopShortcut: cloudCreateDesktop,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`注册《云·原神》快捷方式失败：${String(e)}`);
    } finally {
      busyCloudRegister = false;
    }
  }

  async function handleInstallDwProton(bindAppid: number | null) {
    if (busyInstallingDwProton || destroyed) return;
    if (dwProtonPollTimer) {
      clearInterval(dwProtonPollTimer);
      dwProtonPollTimer = null;
    }
    const token = ++dwProtonRunToken;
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

    dwProtonPollTimer = setInterval(async () => {
      if (destroyed || token !== dwProtonRunToken || !busyInstallingDwProton) return;
      try {
        const snap = await getCommunityProtonInstallProgress();
        if (destroyed || token !== dwProtonRunToken || !busyInstallingDwProton) return;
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
        restartSteam: genshinRestartSteam,
      });
      if (destroyed || token !== dwProtonRunToken) return;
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
      protonToolInitialized = true;
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      if (destroyed || token !== dwProtonRunToken) return;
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
      if (token === dwProtonRunToken) {
        if (dwProtonPollTimer) {
          clearInterval(dwProtonPollTimer);
          dwProtonPollTimer = null;
        }
        if (!destroyed) {
          busyInstallingDwProton = false;
        }
      }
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
        restartSteam: genshinRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`绑定 DW-Proton 失败：${String(e)}`);
    } finally {
      busyProtonAppId = null;
    }
  }

  async function handleLaunchUpdaterInPrefix() {
    const sc = primaryGenshinShortcut;
    if (!sc || busyUpdaterLaunch) return;
    const launcherPath = resolvedUpdaterExePath;
    if (!launcherPath) {
      toast.warn("尚未自动识别到 launcher.exe，请先点击「定位」选择米哈游启动器");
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

  async function handleRepairLauncherOverlay() {
    const sc = primaryGenshinShortcut;
    if (!sc || busyUpdaterLaunch) return;
    let installerPath = filteredInstallers[0]?.path ?? "";
    if (!installerPath) {
      await handleDownloadOfficialInstaller(
        activeEditionId === "global" ? "global" : "cn-official",
      );
      installerPath = filteredInstallers[0]?.path ?? "";
      if (!installerPath) return;
    }
    busyUpdaterLaunch = true;
    showSmartLaunchLogs = false;
    try {
      const res = await launchGameUpdaterInPrefix({
        appidU32: sc.appid_u32,
        updaterExePath: installerPath,
        preferredProton: overview?.installed_dwproton_tool_id ?? sc.proton_tool ?? selectedProtonTool,
        accountId: selectedAccountId || null,
        ensureBorderless: true,
      });
      smartLaunchReport = res;
      if (res.launched) {
        toast.ok("已拉起官方米哈游启动器安装包（覆盖修复 HYP.exe，不会删除原神 120 GB 本体）");
      } else {
        showSmartLaunchLogs = Boolean(res.log_excerpt);
        toast.warn(res.diagnosis_summary || res.message);
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`拉起安装包修复启动器失败：${String(e)}`);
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
        restartSteam: genshinRestartSteam,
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
        restartSteam: genshinRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`自动修复失败：${String(e)}`);
    } finally {
      busyRepairAppId = null;
    }
  }

  async function handleInstallRuntimeTool(appid: number, label: string) {
    if (busyInstallRuntimeId !== null) return;
    busyInstallRuntimeId = appid;
    try {
      const res = await installSteamRuntimeTool(appid);
      toast.ok(res.message || `已拉起 Steam 安装 ${label}`);
    } catch (e) {
      toast.error(`拉起 Steam 安装 ${label} 失败：${String(e)}`);
    } finally {
      busyInstallRuntimeId = null;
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

  async function handleCleanProtonLogs() {
    if (busyCleaningLogs) return;
    busyCleaningLogs = true;
    try {
      const res = await cleanProtonLogs();
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`清理旧日志失败：${String(e)}`);
    } finally {
      busyCleaningLogs = false;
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
        restartSteam: genshinRestartSteam,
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

  function handleQuickRetargetGenshin(bin: DetectedGameBinary) {
    const sc = primaryGenshinShortcut;
    if (!sc) {
      pickDetectedBinaryForGenshin(bin);
      toast.info(`已填入 ${bin.file_name}，点击步骤 3 按钮即可直接接入 Steam`);
      return;
    }
    openRetargetModal(sc, bin.path);
  }
</script>

<section class="ld-glass-card p-4 space-y-4 min-w-0">
  <!-- ==================== Header & 4-Edition Switcher ==================== -->
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="min-w-0 space-y-1">
      <div class="flex flex-wrap items-center gap-3">
        {#if coverUrl}
          <div
            class="h-12 w-22 sm:h-13 sm:w-24 rounded-xl overflow-hidden border border-border bg-black/30 shrink-0 shadow-sm"
          >
            <img src={coverUrl} alt="《原神》官方封面" class="h-full w-full object-cover object-center" />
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
            <h2 class="text-base font-semibold text-ink tracking-tight">《原神》</h2>
            <span
              class="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 border border-emerald-500/30 px-2 py-0.5 text-[10px] font-medium text-ok"
            >
              <span class="h-1.5 w-1.5 rounded-full bg-ok"></span>
              <span>Steam Deck 实机通关验证 · 零破解</span>
            </span>
          </div>
          <p class="text-[11px] text-ink-muted">
            按「前提检查 → 安装步骤 → 运行与更新」三阶段清晰分区，新手照顺序做即通关
          </p>
        </div>
      </div>
    </div>

    <!-- 4-Edition Segmented Switcher -->
    {#if genshinRecipe}
      <div
        class="ld-seg inline-flex flex-wrap items-center gap-1 shrink-0"
        role="tablist"
        aria-label="原神服务器与游玩方式切换"
      >
        {#each genshinRecipe.editions as ed}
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
            <span>
              {ed.id === "cn-official"
                ? "国服官服"
                : ed.id === "cn-cloud"
                  ? "《云·原神》"
                  : ed.id === "global"
                    ? "国际服"
                    : "B 服说明"}
            </span>
            {#if ed.recommended}
              <span class="rounded bg-accent-soft px-1 py-0.2 text-[9px] font-semibold text-accent">推荐</span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <!-- ==================== Local Proton Editions: Clear 3-Stage Architecture ==================== -->
  {#if activeEdition && activeEdition.supports_proton_install}
    <!-- 3-Stage Stepper Navigation Bar -->
    <div
      class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 pt-1"
      role="tablist"
      aria-label="原神三阶段操作切换"
    >
      <!-- Stage 1: Prerequisites -->
      <button
        type="button"
        role="tab"
        aria-selected={activeStage === "prereq"}
        onclick={() => (activeStage = "prereq")}
        class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {activeStage === 'prereq'
          ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
          : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <span
              class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeStage === 'prereq'
                ? 'bg-accent text-accent-ink'
                : prereqAllGreen
                  ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                  : 'bg-panel border border-border text-ink-muted'}"
            >
              1
            </span>
            <span class="text-xs font-semibold text-ink truncate">前提检查</span>
          </div>
          <span
            class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {prereqAllGreen
              ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
              : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
          >
            {prereqAllGreen ? "条件就绪" : "装前体检"}
          </span>
        </div>
        <p class="text-[11px] text-ink-muted mt-1 truncate">
          磁盘空间 · 兼容层与运行时 · 当前运行模式
        </p>
      </button>

      <!-- Stage 2: Installation Steps -->
      <button
        type="button"
        role="tab"
        aria-selected={activeStage === "setup"}
        onclick={() => (activeStage = "setup")}
        class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {activeStage === 'setup'
          ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
          : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <span
              class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeStage === 'setup'
                ? 'bg-accent text-accent-ink'
                : cnReadyToPlay
                  ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                  : 'bg-panel border border-border text-ink-muted'}"
            >
              2
            </span>
            <span class="text-xs font-semibold text-ink truncate">安装步骤</span>
          </div>
          <span
            class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {cnReadyToPlay
              ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
              : 'bg-accent-soft border-accent/25 text-accent'}"
          >
            {cnReadyToPlay ? "已完成部署" : "标准 4 步"}
          </span>
        </div>
        <p class="text-[11px] text-ink-muted mt-1 truncate">
          从零部署 4 步零踩坑流程（装镜像 → 下启动器 → 接入 → 切直启）
        </p>
      </button>

      <!-- Stage 3: Daily Run & Big-Version Update -->
      <button
        type="button"
        role="tab"
        aria-selected={activeStage === "runtime"}
        onclick={() => (activeStage = "runtime")}
        class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {activeStage === 'runtime'
          ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
          : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <span
              class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeStage === 'runtime'
                ? 'bg-accent text-accent-ink'
                : primaryGenshinShortcut && !primaryGenshinShortcut.is_cloud_shortcut
                  ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                  : 'bg-panel border border-border text-ink-muted'}"
            >
              3
            </span>
            <span class="text-xs font-semibold text-ink truncate">运行与更新</span>
          </div>
          <span
            class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {currentShortcutMode === 'direct_game'
              ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
              : currentShortcutMode === 'launcher' || currentShortcutMode === 'installer'
                ? 'bg-amber-500/12 border-amber-500/30 text-warn'
                : 'bg-panel-alt border-border text-ink-muted'}"
          >
            {currentShortcutMode === "direct_game"
              ? "本体直启"
              : currentShortcutMode === "launcher"
                ? "启动器模式"
                : currentShortcutMode === "installer"
                  ? "安装器阶段"
                  : "装完使用"}
          </span>
        </div>
        <p class="text-[11px] text-ink-muted mt-1 truncate">
          大版本更新中心 · 日常启动切换 · 手柄与 60 帧实机指南
        </p>
      </button>
    </div>

    <!-- ========================================================================
         STAGE 1: 前提检查（磁盘空间体检 · 兼容层与运行时 · 当前运行模式 · 120 GB 防丢铁律）
         ======================================================================== -->
    {#if activeStage === "prereq"}
      <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3.5 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <ClipboardCheck class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">阶段一 · 装前前提与本机环境体检</h3>
          </div>
          <span class="text-[11px] text-ink-subtle">确认以下 3 项前提无误后再开始安装，可避开 99% 常见坑</span>
        </div>

        <!-- 3-Tile Live Environment & Mode Strip -->
        <div class="grid grid-cols-1 lg:grid-cols-3 gap-3 min-w-0">
          <!-- Tile 1: Disk Space Health Check -->
          <div class="ld-sub-tile p-3.5 space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <HardDrive class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>磁盘空间体检（需 ≥ 140 GB）</span>
              </div>
              {#if overview}
                <span
                  class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border {overview.any_volume_meets_genshin_req
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                >
                  {overview.any_volume_meets_genshin_req ? "空间充足" : "建议云·原神"}
                </span>
              {/if}
            </div>

            {#if overview && overview.storage_volumes.length > 0}
              <div class="space-y-1.5">
                {#each overview.storage_volumes.slice(0, 3) as vol}
                  <div class="flex items-center justify-between gap-2 text-[11px] min-w-0">
                    <div class="flex items-center gap-1.5 min-w-0 truncate">
                      <span class="font-mono font-semibold text-ink shrink-0">{vol.letter}</span>
                      <span class="text-ink-muted truncate" title={vol.label}>{vol.label}</span>
                    </div>
                    <div class="flex items-center gap-1.5 shrink-0 font-mono tabular-nums">
                      <span class={vol.meets_genshin_req ? "text-ok font-medium" : "text-warn font-medium"}>
                        余 {formatBytes(vol.available_bytes)}
                      </span>
                      {#if vol.meets_genshin_req}
                        <CheckCircle2 class="h-3 w-3 text-ok" />
                      {:else}
                        <AlertTriangle class="h-3 w-3 text-warn" />
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            {:else}
              <p class="text-[11px] text-ink-subtle">正在检测内置 SSD 与外置存储剩余空间…</p>
            {/if}
          </div>

          <!-- Tile 2: DW-Proton & Sniper Runtime Readiness -->
          <div class="ld-sub-tile p-3.5 space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <Cpu class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>兼容层与运行时</span>
              </div>
              <div class="flex flex-wrap items-center gap-1 text-[10px]">
                <span
                  class="rounded px-1.5 py-0.5 border {overview?.has_dwproton_installed
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                >
                  {overview?.has_dwproton_installed ? "DW-Proton 已就绪" : "国服必装 DW-Proton"}
                </span>
                <span
                  class="rounded px-1.5 py-0.5 border {overview?.sniper_runtime_installed
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                >
                  {overview?.sniper_runtime_installed ? "Sniper 就绪" : "缺 Sniper"}
                </span>
              </div>
            </div>

            <select
              bind:value={selectedProtonTool}
              aria-label="选择原神默认 Proton 兼容层"
              class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
            >
              {#each overview?.proton_tools ?? [] as tool}
                <option value={tool.tool_id}>
                  {tool.display_name}{tool.recommended ? "（推荐）" : ""}{tool.installed ? "" : " [未安装]"}
                </option>
              {/each}
            </select>

            {#if overview && (!overview.sniper_runtime_installed || overview.proton_logs_total_bytes > 1024 * 1024)}
              <div class="flex flex-wrap items-center gap-1.5">
                {#if !overview.sniper_runtime_installed}
                  <button
                    type="button"
                    onclick={() => handleInstallRuntimeTool(1628350, "Steam Linux Runtime 3.0 (sniper)")}
                    disabled={busyInstallRuntimeId !== null}
                    class="ld-btn-ghost rounded-md px-2 py-1 text-[10px] font-medium text-warn cursor-pointer disabled:opacity-50"
                  >
                    {busyInstallRuntimeId === 1628350 ? "拉起中…" : "一键安装 Sniper 运行时"}
                  </button>
                {/if}
                {#if overview.proton_logs_total_bytes > 1024 * 1024}
                  <button
                    type="button"
                    onclick={handleCleanProtonLogs}
                    disabled={busyCleaningLogs}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-1 text-[10px] font-medium text-ink-muted cursor-pointer disabled:opacity-50"
                    title="清理旧版调试留下的大体积 Proton 日志"
                  >
                    <Trash2 class="h-3 w-3 text-warn" />
                    <span>
                      {busyCleaningLogs
                        ? "清理中…"
                        : `清理旧日志 (${formatBytes(overview.proton_logs_total_bytes)})`}
                    </span>
                  </button>
                {/if}
              </div>
            {:else}
              <p class="text-[10px] text-ink-subtle leading-snug">
                国服必须使用含 crypt32 修复的开源 DW-Proton（可在「② 安装步骤」第 1 步国内镜像一键装）
              </p>
            {/if}
          </div>

          <!-- Tile 3: Current Genshin Installation Mode -->
          <div class="ld-sub-tile p-3.5 space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <Gamepad2 class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>当前《原神》运行模式</span>
              </div>
              {#if currentShortcutMode === "direct_game"}
                <span class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border bg-emerald-500/12 border-emerald-500/25 text-ok">
                  日常直启 (YuanShen)
                </span>
              {:else if currentShortcutMode === "launcher"}
                <span class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border bg-amber-500/12 border-amber-500/30 text-warn">
                  启动器更新模式
                </span>
              {:else if currentShortcutMode === "installer"}
                <span class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border bg-amber-500/12 border-amber-500/30 text-warn">
                  安装器阶段
                </span>
              {:else if currentShortcutMode === "cloud"}
                <span class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border bg-accent-soft border-accent/25 text-accent">
                  云·原神已就绪
                </span>
              {:else}
                <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted">
                  尚未接入
                </span>
              {/if}
            </div>

            {#if primaryGenshinShortcut}
              <p class="text-[11px] font-mono text-ink-muted truncate" title={primaryGenshinShortcut.exe_path}>
                {primaryGenshinShortcut.app_name} · {primaryGenshinShortcut.proton_tool ?? "原生 Linux"}
              </p>
              <div class="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onclick={() => (activeStage = "runtime")}
                  class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
                >
                  <Play class="h-3 w-3" />
                  <span>前往运行与更新</span>
                </button>
                <button
                  type="button"
                  onclick={onOpenShortcutsTab}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-ink-muted cursor-pointer"
                >
                  <span>快捷方式管理</span>
                </button>
              </div>
            {:else}
              <p class="text-[11px] text-ink-muted leading-snug">
                当前 Steam 库尚未接入《原神》。请先确认左侧空间充足，再点下方按钮按标准 4 步部署。
              </p>
            {/if}
          </div>
        </div>

        <!-- Prerequisite Iron Rule: External Install Path (120 GB Data-Loss Prevention) -->
        <div class="rounded-xl border border-rose-500/35 bg-rose-500/10 p-3 flex flex-wrap items-start justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <ShieldAlert class="h-4 w-4 text-danger shrink-0 mt-0.5" />
            <div class="min-w-0 space-y-1">
              <p class="text-xs font-semibold text-danger">
                装前必读铁律（防丢 120 GB）：安装时务必改为外置路径，严禁装在默认 C 盘！
              </p>
              <p class="text-[11px] text-ink-muted leading-relaxed">
                默认 <code class="font-mono text-ink">C:\Program Files</code> 位于 Steam
                <code class="font-mono text-ink">compatdata/&lt;AppID&gt;</code> 内，删快捷方式会连同 120 GB 本体清空。请预先复制并改选：
                <code class="font-mono font-semibold text-ink break-all">{recommendedWinePath}</code>
              </p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-1.5 shrink-0">
            {#each overview?.storage_volumes.slice(0, 2) ?? [] as vol}
              <button
                type="button"
                onclick={() =>
                  copyText(
                    `wine-${vol.letter}`,
                    vol.recommended_wine_install_path,
                    `${vol.letter} 推荐安装路径`,
                  )}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
                title={vol.recommended_wine_install_path}
              >
                {#if copiedKey === `wine-${vol.letter}`}
                  <Check class="h-3 w-3 text-ok" />
                {:else}
                  <Copy class="h-3 w-3" />
                {/if}
                <span>复制 {vol.is_removable ? "TF 卡" : "SSD"} 路径</span>
              </button>
            {/each}
          </div>
        </div>

        <!-- Stage 1 Footer CTA -->
        <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
          <span class="text-[11px] text-ink-muted">
            {#if cnReadyToPlay}
              本机已具备全部前提并已部署《原神》，可直接进入「运行与更新」启动或大版本更新。
            {:else}
              磁盘空间与路径铁律确认无误后，进入「② 安装步骤」按 1→2→3→4 顺序一键部署。
            {/if}
          </span>
          <div class="flex flex-wrap items-center gap-2 shrink-0">
            <button
              type="button"
              onclick={() => (activeStage = "setup")}
              class="{cnReadyToPlay ? 'ld-btn-ghost' : 'ld-btn-pri'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
            >
              <span>下一步：进入「② 安装步骤」</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </button>
            {#if primaryGenshinShortcut && !primaryGenshinShortcut.is_cloud_shortcut}
              <button
                type="button"
                onclick={() => (activeStage = "runtime")}
                class="{cnReadyToPlay ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
              >
                <span>直接进入「③ 运行与更新」</span>
                <ArrowRight class="h-3.5 w-3.5" />
              </button>
            {/if}
          </div>
        </div>
      </div>

    <!-- ========================================================================
         STAGE 2: 安装步骤（从零部署《原神》标准 4 步零踩坑流程）
         ======================================================================== -->
    {:else if activeStage === "setup"}
      <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3.5 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <ListOrdered class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">阶段二 · 从零部署《原神》标准 4 步流程</h3>
            {#if cnReadyToPlay}
              <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                本机已完成部署
              </span>
            {/if}
          </div>
          <div class="flex items-center gap-1.5 text-[11px] shrink-0">
            <span class="text-ink-subtle hidden md:inline">安装路径：</span>
            <code class="font-mono text-[10px] text-ink bg-panel border border-border rounded px-1.5 py-0.5 max-w-[240px] truncate" title={recommendedWinePath}>
              {recommendedWinePath}
            </code>
            <button
              type="button"
              onclick={() => copyText("setup-wine-path", recommendedWinePath, "推荐安装路径")}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer"
            >
              {#if copiedKey === "setup-wine-path"}
                <Check class="h-3 w-3 text-ok" />
                <span class="text-ok">已复制</span>
              {:else}
                <Copy class="h-3 w-3" />
                <span>复制</span>
              {/if}
            </button>
          </div>
        </div>

        <!-- 4-Step Playbook Grid (2x2) -->
        <div class="grid grid-cols-1 xl:grid-cols-2 gap-3 min-w-0">
          <!-- STEP 1: Install DW-Proton First (Avoids Valve Proton 1-min Crash!) -->
          <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-2 min-w-0">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                    1
                  </span>
                  <h4 class="text-xs font-semibold text-ink truncate">先装开源 DW-Proton 兼容层（避坑核心）</h4>
                </div>
                <span class="text-[10px] shrink-0 {overview?.has_dwproton_installed ? 'text-ok font-medium' : 'text-warn font-medium'}">
                  {overview?.has_dwproton_installed ? "已完成" : "国服必装"}
                </span>
              </div>
              <p class="text-[11px] text-ink-muted leading-relaxed">
                <strong>直接跳过原版 Valve Proton（11 / Experimental / Hotfix）的 1 分钟闪退坑！</strong>
                LinDeck 专属 GitCode 国内分片镜像（支持断点续传与逐片 SHA-256 校验）一键装好含
                <code class="font-mono text-ink">crypt32</code> 补丁的开源 DW-Proton。
              </p>

              {#if dwProtonProgress && (busyInstallingDwProton || dwProtonProgress.stage === "done" || dwProtonProgress.stage === "error")}
                <div class="rounded-lg border border-border bg-panel p-2.5 space-y-1.5 text-[11px]">
                  <div class="flex items-start justify-between gap-2 min-w-0">
                    <span
                      class="font-medium {dwProtonProgress.stage === 'error'
                        ? 'text-danger break-words leading-relaxed'
                        : dwProtonProgress.stage === 'done'
                          ? 'text-ok truncate'
                          : 'text-ink truncate'}"
                    >
                      {dwProtonProgress.message}
                    </span>
                    <span class="font-mono text-[10px] text-ink-muted shrink-0 tabular-nums">
                      {#if dwProtonProgress.part_count > 0 && dwProtonProgress.stage === "downloading"}
                        分片 {dwProtonProgress.part_index}/{dwProtonProgress.part_count} ·
                      {/if}
                      {dwProtonProgress.percent.toFixed(0)}%
                    </span>
                  </div>
                  {#if busyInstallingDwProton || dwProtonProgress.stage === "done"}
                    <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                      <div
                        class="h-full rounded-full transition-all duration-300 {dwProtonProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
                        style="width: {Math.max(4, Math.min(100, dwProtonProgress.percent))}%"
                      ></div>
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
            <button
              type="button"
              onclick={() => handleInstallDwProton(primaryGenshinShortcut?.appid_u32 ?? null)}
              disabled={busyInstallingDwProton}
              class="{overview?.has_dwproton_installed ? 'ld-btn-ghost' : 'ld-btn-pri'} w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
            >
              <Download class="h-3.5 w-3.5 {busyInstallingDwProton ? 'animate-bounce' : ''}" />
              <span>
                {busyInstallingDwProton
                  ? "正在从 GitCode 镜像安装 DW-Proton…"
                  : overview?.has_dwproton_installed
                    ? `已装 ${overview.installed_dwproton_display_name ?? "DW-Proton"} · 点此可更新`
                    : "一键国内直连安装开源 DW-Proton（约 326 MB）"}
              </span>
            </button>
          </div>

          <!-- STEP 2: Direct CDN Download Official HoYoPlay Installer (Zero Browser Needed) -->
          <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-2.5 min-w-0">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                    2
                  </span>
                  <h4 class="text-xs font-semibold text-ink truncate">免浏览器直下官方米哈游启动器</h4>
                </div>
                <span class="text-[10px] text-ink-subtle shrink-0">官方国内 CDN</span>
              </div>

              <p class="text-[11px] text-ink-muted leading-relaxed">
                跳过 SteamOS Discover 伪浏览器占位，直接从官方 CDN 下载最新 <code class="font-mono text-ink">.exe</code> 到
                <code class="font-mono text-ink">~/Downloads</code>（校验 PE 文件头并自动填入步骤 3）。
              </p>

              <button
                type="button"
                onclick={() => activeEdition && handleDownloadOfficialInstaller(activeEdition.id)}
                disabled={busyDownloadingInstaller}
                class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
              >
                <Download class="h-3.5 w-3.5 {busyDownloadingInstaller ? 'animate-bounce' : ''}" />
                <span>
                  {busyDownloadingInstaller
                    ? "正在直连官方 CDN 下载…"
                    : activeEdition.id === "global"
                      ? "一键直接下载官方 HoYoPlay（免浏览器 · 约 220 MB）"
                      : "一键直接下载官方米哈游启动器（免浏览器 · 约 225 MB）"}
                </span>
              </button>

              {#if downloadProgress && (busyDownloadingInstaller || downloadProgress.stage === "done" || downloadProgress.stage === "error")}
                <div class="rounded-lg border border-border bg-panel-alt p-2 space-y-1.5 text-[11px]">
                  <div class="flex items-start justify-between gap-2 min-w-0">
                    <span
                      class="font-medium {downloadProgress.stage === 'error'
                        ? 'text-danger break-words'
                        : downloadProgress.stage === 'done'
                          ? 'text-ok truncate'
                          : 'text-ink truncate'}"
                    >
                      {downloadProgress.stage === "done"
                        ? `下载就绪 · ${downloadProgress.file_name}`
                        : downloadProgress.message}
                    </span>
                    {#if downloadProgress.total_bytes > 0}
                      <span class="font-mono text-[10px] text-ink-muted shrink-0 tabular-nums">
                        {downloadProgress.percent.toFixed(0)}%
                      </span>
                    {/if}
                  </div>
                  {#if busyDownloadingInstaller || downloadProgress.stage === "done"}
                    <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                      <div
                        class="h-full rounded-full transition-all duration-300 {downloadProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
                        style="width: {Math.max(4, Math.min(100, downloadProgress.percent))}%"
                      ></div>
                    </div>
                  {/if}
                </div>
              {/if}

              {#if filteredInstallers.length > 0}
                <div class="space-y-1">
                  <span class="text-[10px] text-ink-subtle">已扫描 ~/Downloads 安装包（点选自动填入步骤 3）：</span>
                  {#each filteredInstallers.slice(0, 2) as inst}
                    <button
                      type="button"
                      onclick={() => pickDetectedBinaryForGenshin(inst)}
                      class="w-full text-left rounded-lg border px-2.5 py-1 text-[11px] transition-colors cursor-pointer {genshinExePath === inst.path
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
                    >
                      <div class="flex items-center justify-between gap-2 min-w-0">
                        <span class="font-mono font-medium truncate" title={inst.path}>{inst.file_name}</span>
                        <span class="text-[10px] text-ink-subtle shrink-0">{formatBytes(inst.size_bytes)}</span>
                      </div>
                    </button>
                  {/each}
                </div>
              {/if}
            </div>

            <div class="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onclick={() => activeEdition && handleOpenOfficialUrl(activeEdition.id)}
                disabled={busyOpeningUrl}
                class="ld-btn-ghost flex-1 inline-flex items-center justify-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <ExternalLink class="h-3 w-3 text-accent" />
                <span>浏览器打开官网</span>
              </button>
              <button
                type="button"
                onclick={() => activeEdition && copyText("official-url", activeEdition.official_url, "官网链接")}
                class="ld-btn-ghost inline-flex items-center justify-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer"
              >
                {#if copiedKey === "official-url"}
                  <Check class="h-3 w-3 text-ok" />
                {:else}
                  <Copy class="h-3 w-3" />
                {/if}
                <span>复制网址</span>
              </button>
            </div>
          </div>

          <!-- STEP 3: Register in Steam with DW-Proton & Clean Env -->
          <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-2.5 min-w-0">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                    3
                  </span>
                  <h4 class="text-xs font-semibold text-ink truncate">一键接入 Steam + 绑定 DW-Proton</h4>
                </div>
                <span class="text-[10px] text-ok shrink-0">自动备份 VDF</span>
              </div>

              <div class="space-y-2">
                <label class="block space-y-1">
                  <span class="text-[11px] text-ink-muted">安装包或已装程序 .exe 路径</span>
                  <div class="flex items-center gap-1.5">
                    <input
                      type="text"
                      bind:value={genshinExePath}
                      placeholder="/home/deck/Downloads/yuanshen_setup_20261027.exe"
                      class="flex-1 min-w-0 rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                    />
                    <button
                      type="button"
                      onclick={() => handlePickExe("genshin")}
                      disabled={busyPickingExe}
                      class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <FolderOpen class="h-3.5 w-3.5 text-accent" />
                      <span>浏览</span>
                    </button>
                  </div>
                </label>

                <label class="block space-y-1">
                  <span class="text-[11px] text-ink-muted">Steam 库显示名称</span>
                  <input
                    type="text"
                    bind:value={genshinAppName}
                    placeholder="原神 (国服官服)"
                    class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                  />
                </label>

                <div class="space-y-1 text-[11px] text-ink-muted">
                  <label class="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      bind:checked={genshinMountSd}
                      disabled={!overview?.has_removable_storage}
                      class="accent-accent rounded disabled:opacity-45"
                    />
                    <span>
                      挂载 TF 卡权限
                      {#if overview && !overview.has_removable_storage}
                        <span class="text-ok">（未插 TF 卡 · 已自动关闭防报错）</span>
                      {/if}
                    </span>
                  </label>
                  <label class="flex items-center gap-2 cursor-pointer">
                    <input type="checkbox" bind:checked={genshinRestartSteam} class="accent-accent rounded" />
                    <span>干净环境安全重启 Steam（杜绝 PYTHONHOME 污染）</span>
                  </label>
                  <label class="flex items-center gap-2 cursor-pointer">
                    <input type="checkbox" bind:checked={genshinCreateDesktop} class="accent-accent rounded" />
                    <span>同步生成桌面图标</span>
                  </label>
                </div>
              </div>
            </div>

            <button
              type="button"
              onclick={handleRegisterGenshin}
              disabled={busyRegisterGenshin}
              class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Download class="h-3.5 w-3.5" />
              <span>{busyRegisterGenshin ? "正在写入并绑定兼容层…" : "一键写入 Steam 并绑定兼容层"}</span>
            </button>
          </div>

          <!-- STEP 4: Run Installer -> Retarget to YuanShen.exe -> Gaming Mode -->
          <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-2.5 min-w-0">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                    4
                  </span>
                  <h4 class="text-xs font-semibold text-ink truncate">装完本体切 YuanShen.exe 直启</h4>
                </div>
                <span class="text-[10px] text-ink-subtle shrink-0">保留原前缀</span>
              </div>

              <p class="text-[11px] text-ink-muted leading-relaxed">
                点下方按钮运行安装器，把启动器与 120 GB 本体装到外置路径后，点下方识别出的
                <code class="font-mono text-ink">YuanShen.exe</code> 无损切换目标即可完成全部部署！
              </p>

              <div class="space-y-1.5">
                <div class="flex items-center justify-between text-[11px]">
                  <span class="text-ink-subtle">已扫描到的本机程序</span>
                  <span class="font-mono text-[10px] text-ink-muted">{filteredInstallations.length} 个</span>
                </div>
                {#if filteredInstallations.length > 0}
                  <div class="space-y-1.5">
                    {#each filteredInstallations.slice(0, 3) as bin}
                      <div class="rounded-lg border border-border bg-panel-alt p-2 space-y-1 min-w-0">
                        <div class="flex items-center justify-between gap-2 min-w-0">
                          <span class="text-[11px] font-medium text-ink truncate">{bin.label}</span>
                          <button
                            type="button"
                            onclick={() => handleQuickRetargetGenshin(bin)}
                            class="ld-btn-ghost shrink-0 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer text-accent"
                          >
                            {primaryGenshinShortcut ? "切换至此目标" : "填入步骤 3"}
                          </button>
                        </div>
                        <p class="font-mono text-[10px] text-ink-subtle truncate" title={bin.path}>
                          {bin.path}
                        </p>
                      </div>
                    {/each}
                  </div>
                {:else}
                  <p class="rounded-lg border border-dashed border-border px-2.5 py-2 text-[11px] text-ink-subtle">
                    装完后点右上角「刷新扫描」，自动识别 <code class="font-mono">launcher.exe</code> 与 <code class="font-mono">YuanShen.exe</code>。
                  </p>
                {/if}
              </div>
            </div>

            {#if primaryGenshinShortcut && !primaryGenshinShortcut.is_cloud_shortcut}
              <button
                type="button"
                onclick={() => primaryGenshinShortcut && handleSmartProtonLaunch(primaryGenshinShortcut)}
                disabled={busySmartLaunchAppId === primaryGenshinShortcut.appid_u32}
                class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Rocket class="h-3.5 w-3.5" />
                <span>
                  {busySmartLaunchAppId === primaryGenshinShortcut.appid_u32
                    ? "正在自动匹配兼容层并拉起…"
                    : primaryGenshinShortcut.is_installer_target
                      ? "智能启动官方安装器"
                      : "桌面测试拉起当前目标"}
                </span>
              </button>
            {:else}
              <div class="rounded-lg bg-panel-alt border border-border px-2.5 py-1.5 text-[11px] text-ink-subtle text-center">
                完成步骤 3 后即可在此拉起安装器
              </div>
            {/if}
          </div>
        </div>

        <!-- Live Launch Feedback during Step 4 -->
        {#if smartLaunchReport}
          <div
            class="rounded-xl border p-3.5 space-y-2 {smartLaunchReport.launched
              ? 'border-emerald-500/35 bg-emerald-500/10'
              : 'border-rose-500/35 bg-rose-500/10'}"
          >
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="space-y-1 min-w-0 flex-1">
                <span class="text-xs font-semibold {smartLaunchReport.launched ? 'text-ok' : 'text-danger'}">
                  {smartLaunchReport.launched
                    ? `已拉起 · ${smartLaunchReport.selected_proton_name ?? smartLaunchReport.selected_proton_tool}`
                    : "拉起未成功 · 已生成精准诊断"}
                </span>
                <p class="text-[11px] text-ink leading-relaxed">{smartLaunchReport.diagnosis_summary}</p>
              </div>
              <button
                type="button"
                onclick={() => (smartLaunchReport = null)}
                class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer shrink-0"
                aria-label="关闭诊断面板"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            </div>
            {#if smartLaunchReport.log_excerpt}
              <button
                type="button"
                onclick={() => (showSmartLaunchLogs = !showSmartLaunchLogs)}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                <span>{showSmartLaunchLogs ? "收起日志" : "查看 Proton 日志"}</span>
              </button>
              {#if showSmartLaunchLogs}
                <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/40 p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{smartLaunchReport.log_excerpt}</pre>
              {/if}
            {/if}
          </div>
        {/if}

        <!-- Stage 2 Footer Navigation -->
        <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
          <button
            type="button"
            onclick={() => (activeStage = "prereq")}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
          >
            <ArrowLeft class="h-3.5 w-3.5" />
            <span>返回「① 前提检查」</span>
          </button>
          <button
            type="button"
            onclick={() => (activeStage = "runtime")}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          >
            <span>安装完成 → 进入「③ 运行与更新」</span>
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

    <!-- ========================================================================
         STAGE 3: 运行与更新（日常启动 · 大版本更新与模式切换中心 · 手柄与 60 帧实机指南）
         ======================================================================== -->
    {:else}
      <div class="space-y-3.5 min-w-0">
        <!-- Empty Guidance Banner if Genshin isn't registered yet -->
        {#if !primaryGenshinShortcut || primaryGenshinShortcut.is_cloud_shortcut}
          <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3.5 flex flex-wrap items-center justify-between gap-3">
            <div class="flex items-start gap-2.5 min-w-0 flex-1">
              <Info class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              <div class="space-y-0.5 min-w-0">
                <p class="text-xs font-semibold text-ink">当前尚未接入本地《原神》快捷方式</p>
                <p class="text-[11px] text-ink-muted">
                  若你是首次在 Steam Deck 上安装《原神》，请先按「② 安装步骤」完成 4 步部署，再回到本页进行日常启动与大版本更新。
                </p>
              </div>
            </div>
            <button
              type="button"
              onclick={() => (activeStage = "setup")}
              class="ld-btn-pri shrink-0 inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
            >
              <span>前往「② 安装步骤」</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </button>
          </div>
        {:else}
          <!-- Quick Live Launch & Display Tweaks Strip -->
          <div class="rounded-xl border border-accent/30 bg-panel-alt/65 p-3.5 space-y-2.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <div class="min-w-0 space-y-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="text-xs font-semibold text-ink">{primaryGenshinShortcut.app_name}</span>
                  <span
                    class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border {currentShortcutMode === 'direct_game'
                      ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                      : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                  >
                    {currentShortcutMode === "direct_game"
                      ? "日常直启 (YuanShen.exe)"
                      : currentShortcutMode === "launcher"
                        ? "米哈游启动器模式"
                        : "安装器阶段"}
                  </span>
                  <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                    {primaryGenshinShortcut.proton_tool ?? "未绑定兼容层"}
                  </span>
                  <span class="font-mono text-[10px] text-ink-subtle">AppID {primaryGenshinShortcut.appid_u32}</span>
                </div>
                <p class="font-mono text-[11px] text-ink-muted truncate" title={primaryGenshinShortcut.exe_path}>
                  {primaryGenshinShortcut.exe_path}
                </p>
              </div>

              <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleLaunchGame(primaryGenshinShortcut)}
                  disabled={busyLaunchAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Play class="h-3.5 w-3.5" />
                  <span>{busyLaunchAppId === primaryGenshinShortcut.appid_u32 ? "启动中…" : "Steam 启动"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleSmartProtonLaunch(primaryGenshinShortcut)}
                  disabled={busySmartLaunchAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Rocket class="h-3.5 w-3.5 text-accent" />
                  <span>{busySmartLaunchAppId === primaryGenshinShortcut.appid_u32 ? "拉起中…" : "桌面智能启动"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleCreateDesktopIcon(primaryGenshinShortcut)}
                  disabled={busyDesktopAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Monitor class="h-3.5 w-3.5" />
                  <span>{primaryGenshinShortcut.desktop_shortcut_exists ? "刷新桌面图标" : "生成桌面图标"}</span>
                </button>
              </div>
            </div>

            <!-- Display Fixes & Diagnostics Toolbar -->
            <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border/70 pt-2">
              <div class="flex flex-wrap items-center gap-1.5">
                {#if primaryGenshinShortcut.needs_auto_repair && primaryGenshinShortcut.launch_issues.length > 0}
                  <button
                    type="button"
                    onclick={() => primaryGenshinShortcut && handleRepairShortcut(primaryGenshinShortcut, false)}
                    disabled={busyRepairAppId === primaryGenshinShortcut.appid_u32}
                    class="rounded-lg border border-rose-500/40 bg-rose-500/15 hover:bg-rose-500/25 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Wrench class="h-3 w-3" />
                    <span>
                      {busyRepairAppId === primaryGenshinShortcut.appid_u32
                        ? "修复中…"
                        : `一键修复 ${primaryGenshinShortcut.launch_issues.length} 项配置异常`}
                    </span>
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleApplyDisplayFix(primaryGenshinShortcut, true, null)}
                  disabled={busyDisplayFixAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                  title="向 Wine user.reg 写入 Decorated=N，消除桌面模式 KDE 标题栏裁切启动器顶部 30px"
                >
                  {#if primaryGenshinShortcut.wine_borderless_applied}
                    <Check class="h-3 w-3 text-ok" />
                  {:else}
                    <Monitor class="h-3 w-3 text-accent" />
                  {/if}
                  <span>{primaryGenshinShortcut.wine_borderless_applied ? "启动器无边框已生效" : "修复启动器裁切 (无边框)"}</span>
                </button>
                <button
                  type="button"
                  onclick={() =>
                    primaryGenshinShortcut &&
                    handleApplyDisplayFix(
                      primaryGenshinShortcut,
                      false,
                      !primaryGenshinShortcut.has_borderless_window_args,
                    )}
                  disabled={busyDisplayFixAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                  title="附加 -popupwindow -screen-fullscreen 0 -screen-width 1280 -screen-height 800（仅桌面模式需呼出键盘时开启）"
                >
                  <span>
                    {primaryGenshinShortcut.has_borderless_window_args
                      ? "还原默认全屏（推荐游戏模式）"
                      : "桌面键盘 1280×800 无边框"}
                  </span>
                </button>
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && openRetargetModal(primaryGenshinShortcut)}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer"
                >
                  <Wrench class="h-3 w-3" />
                  <span>手动改目标 EXE</span>
                </button>
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleDiagnoseCrashLogs(primaryGenshinShortcut)}
                  disabled={busyDiagnosingCrashAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                  title="读取当前前缀内《原神》Unity output_log.txt 自动分析闪退原因"
                >
                  <Stethoscope class="h-3 w-3 text-accent" />
                  <span>{busyDiagnosingCrashAppId === primaryGenshinShortcut.appid_u32 ? "分析中…" : "诊断闪退日志"}</span>
                </button>
              </div>
              <button
                type="button"
                onclick={onOpenShortcutsTab}
                class="text-[11px] text-accent hover:underline cursor-pointer"
              >
                快捷方式管理 →
              </button>
            </div>
          </div>
        {/if}

        <!-- Big-Version Update & Mode Switch Center -->
        <div class="rounded-xl border border-border bg-panel-alt/55 p-3.5 space-y-3 min-w-0">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="flex items-start gap-2.5 min-w-0 flex-1">
              {#if activeEdition.id === "cn-official" && (!overview?.has_dwproton_installed || primaryGenshinShortcut?.needs_dwproton_for_cn_genshin)}
                <ShieldAlert class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              {:else}
                <RefreshCw class="h-4 w-4 text-accent shrink-0 mt-0.5" />
              {/if}
              <div class="min-w-0 space-y-0.5">
                <div class="flex flex-wrap items-center gap-2">
                  <h3 class="text-xs font-semibold text-ink">
                    大版本更新与模式切换中心（日常直启 ↔ 启动器更新）
                  </h3>
                  <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                    复用原前缀 · 不丢配置 · 不重编着色器
                  </span>
                </div>
                <p class="text-[11px] text-ink-muted leading-relaxed">
                  日常保持 <code class="font-mono text-ink">YuanShen.exe</code> 游戏模式直启；每逢 6 周大版本更新，依次
                  <strong>同步兼容层 → 原前缀拉起米哈游启动器下更新包 → 确认直启后回游戏模式开玩</strong> 即可无痛完成。
                </p>
              </div>
            </div>
          </div>

          <div class="grid grid-cols-1 lg:grid-cols-3 gap-2.5 min-w-0">
            <!-- Update Action 1: DW-Proton Sync -->
            <div
              class="rounded-xl border p-3 flex flex-col justify-between gap-2.5 min-w-0 {overview?.has_dwproton_installed && !primaryGenshinShortcut?.needs_dwproton_for_cn_genshin
                ? 'border-emerald-500/30 bg-emerald-500/8'
                : 'border-amber-500/40 bg-amber-500/10'}"
            >
              <div class="space-y-1.5">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs font-semibold text-ink truncate">A. 兼容层同步（DW-Proton）</span>
                  <span
                    class="text-[10px] font-medium shrink-0 {overview?.has_dwproton_installed && !primaryGenshinShortcut?.needs_dwproton_for_cn_genshin
                      ? 'text-ok'
                      : 'text-warn'}"
                  >
                    {overview?.has_dwproton_installed
                      ? primaryGenshinShortcut?.needs_dwproton_for_cn_genshin
                        ? "待绑定"
                        : "已生效"
                      : "国服必装"}
                  </span>
                </div>
                <p class="text-[11px] text-ink-muted leading-snug">
                  {#if overview?.has_dwproton_installed}
                    当前已装 <code class="font-mono text-ink">{overview.installed_dwproton_display_name ?? "DW-Proton"}</code>（含国服
                    <code class="font-mono text-ink">crypt32</code> 防闪退补丁）。大更前可检查拉取最新镜像。
                  {:else}
                    Valve 原版 Proton 运行国服约 1 分钟触发 <code class="font-mono text-ink">mhypbase</code> 闪退；请一键装开源 DW-Proton。
                  {/if}
                </p>
              </div>

              {#if overview?.has_dwproton_installed && primaryGenshinShortcut?.needs_dwproton_for_cn_genshin}
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleBindInstalledDwProton(primaryGenshinShortcut)}
                  disabled={busyProtonAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <CheckCircle2 class="h-3.5 w-3.5" />
                  <span>{busyProtonAppId === primaryGenshinShortcut.appid_u32 ? "正在绑定…" : "一键绑定已装 DW-Proton"}</span>
                </button>
              {:else if !overview?.has_dwproton_installed}
                <button
                  type="button"
                  onclick={() => handleInstallDwProton(primaryGenshinShortcut?.appid_u32 ?? null)}
                  disabled={busyInstallingDwProton}
                  class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-60"
                >
                  <Download class="h-3.5 w-3.5 {busyInstallingDwProton ? 'animate-bounce' : ''}" />
                  <span>
                    {busyInstallingDwProton
                      ? "正在直连镜像安装 DW-Proton…"
                      : "一键国内直连安装并绑定 DW-Proton"}
                  </span>
                </button>
              {:else}
                <button
                  type="button"
                  onclick={() => handleInstallDwProton(primaryGenshinShortcut?.appid_u32 ?? null)}
                  disabled={busyInstallingDwProton}
                  class="ld-btn-ghost w-full inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw class="h-3 w-3 {busyInstallingDwProton ? 'animate-spin' : ''}" />
                  <span>{busyInstallingDwProton ? "检查更新中…" : "检查并更新 DW-Proton 镜像"}</span>
                </button>
              {/if}
            </div>

            <!-- Update Action 2: Non-destructive In-Prefix HoYoPlay Launcher -->
            <div class="rounded-xl border border-border bg-panel p-3 flex flex-col justify-between gap-2.5 min-w-0">
              <div class="space-y-1.5">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs font-semibold text-ink truncate">B. 米哈游启动器下载更新</span>
                  <span class="text-[10px] text-accent shrink-0">免改直启</span>
                </div>
                <p class="text-[11px] text-ink-muted leading-snug">
                  直接复用现有前缀临时拉起无边框 <code class="font-mono text-ink">launcher.exe</code> 下载大版本，<strong>无需改动 Steam 快捷方式或重启 Steam</strong>。
                </p>
                {#if resolvedUpdaterExePath}
                  <p class="font-mono text-[10px] text-ink-subtle truncate" title={resolvedUpdaterExePath}>
                    启动器：{resolvedUpdaterExePath}
                  </p>
                {/if}
              </div>

              <div class="flex flex-wrap items-center gap-1.5">
                {#if primaryGenshinShortcut && !primaryGenshinShortcut.is_cloud_shortcut}
                  <button
                    type="button"
                    onclick={handleLaunchUpdaterInPrefix}
                    disabled={busyUpdaterLaunch || !resolvedUpdaterExePath}
                    class="ld-btn-pri flex-1 inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Download class="h-3.5 w-3.5" />
                    <span>
                      {busyUpdaterLaunch
                        ? "正在原前缀拉起启动器…"
                        : "一键拉起启动器更新（不改直启）"}
                    </span>
                  </button>
                  <button
                    type="button"
                    onclick={() => handlePickExe("updater")}
                    disabled={busyPickingExe}
                    class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    title="若自动扫描未找到 launcher.exe，可手动浏览选择"
                  >
                    <FolderOpen class="h-3.5 w-3.5 text-accent" />
                    <span>定位</span>
                  </button>
                  <button
                    type="button"
                    onclick={handleRepairLauncherOverlay}
                    disabled={busyUpdaterLaunch || busyDownloadingInstaller}
                    class="ld-btn-ghost w-full inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[10px] font-medium text-ink-muted hover:text-ink cursor-pointer disabled:opacity-50"
                    title="若启动器曾报 HYP.exe 2-0 找不到文件，可一键覆盖重装启动器核心（保留 120 GB 游戏本体）"
                  >
                    <Wrench class="h-3 w-3 text-accent" />
                    <span>报 2-0 找不到 HYP.exe？一键覆盖修复启动器（不删本体）</span>
                  </button>
                {:else}
                  <span class="text-[11px] text-ink-subtle">完成「② 安装步骤」后自动解锁</span>
                {/if}
              </div>
            </div>

            <!-- Update Action 3: Verify Direct Boot & Gaming Mode Return -->
            <div class="rounded-xl border border-border bg-panel p-3 flex flex-col justify-between gap-2.5 min-w-0">
              <div class="space-y-1.5">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs font-semibold text-ink truncate">C. 切回直启 → 回游戏模式</span>
                  <span
                    class="text-[10px] font-medium shrink-0 {currentShortcutMode === 'direct_game'
                      ? 'text-ok'
                      : 'text-ink-subtle'}"
                  >
                    {currentShortcutMode === "direct_game" ? "已是直启" : "可一键切换"}
                  </span>
                </div>
                <p class="text-[11px] text-ink-muted leading-snug">
                  {#if currentShortcutMode === "direct_game"}
                    当前 Steam 快捷方式已锁定为 <code class="font-mono text-ink">YuanShen.exe</code> 直启。启动器更完关窗后，直接切回 <strong>游戏模式</strong> 开玩！
                  {:else if currentShortcutMode === "launcher"}
                    当前指向启动器，大版本更新完后点下方按钮无损切回 <code class="font-mono text-ink">YuanShen.exe</code>，省 1 GB 内存且手柄最稳。
                  {:else}
                    装完本体后在此一键切到 <code class="font-mono text-ink">YuanShen.exe</code> 直启；也支持按需显式互切双入口。
                  {/if}
                </p>
              </div>

              {#if primaryGenshinShortcut && !primaryGenshinShortcut.is_cloud_shortcut}
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if detectedGameExe && primaryGenshinShortcut.exe_path.toLowerCase() !== detectedGameExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() =>
                        primaryGenshinShortcut &&
                        detectedGameExe &&
                        handleInstantSwitchTarget(primaryGenshinShortcut, detectedGameExe.path, "游戏本体直启")}
                      disabled={busyQuickSwitchAppId === primaryGenshinShortcut.appid_u32}
                      class="ld-btn-pri w-full inline-flex items-center justify-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <ArrowLeftRight class="h-3.5 w-3.5" />
                      <span>
                        {busyQuickSwitchAppId === primaryGenshinShortcut.appid_u32
                          ? "切换中…"
                          : "更新完 · 一键切回本体直启"}
                      </span>
                    </button>
                  {:else if detectedLauncherExe && primaryGenshinShortcut.exe_path.toLowerCase() !== detectedLauncherExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() =>
                        primaryGenshinShortcut &&
                        detectedLauncherExe &&
                        handleInstantSwitchTarget(primaryGenshinShortcut, detectedLauncherExe.path, "米哈游启动器")}
                      disabled={busyQuickSwitchAppId === primaryGenshinShortcut.appid_u32}
                      class="ld-btn-ghost w-full inline-flex items-center justify-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <ArrowLeftRight class="h-3 w-3" />
                      <span>
                        {busyQuickSwitchAppId === primaryGenshinShortcut.appid_u32
                          ? "切换中…"
                          : "备选：改快捷方式为启动器"}
                      </span>
                    </button>
                  {:else}
                    <span class="inline-flex items-center gap-1 text-[11px] text-ok font-medium">
                      <CheckCircle2 class="h-3.5 w-3.5" />
                      <span>已是直启模式，直接回游戏模式开玩</span>
                    </span>
                  {/if}
                </div>
              {:else}
                <span class="text-[11px] text-ink-subtle">等待完成接入后自动启用双入口管理</span>
              {/if}
            </div>
          </div>

          <!-- Live DW-Proton Mirror Progress Bar -->
          {#if dwProtonProgress && (busyInstallingDwProton || dwProtonProgress.stage === "done" || dwProtonProgress.stage === "error")}
            <div class="rounded-lg border border-border bg-panel p-2.5 space-y-1.5 text-[11px]">
              <div class="flex items-start justify-between gap-2 min-w-0">
                <span
                  class="font-medium {dwProtonProgress.stage === 'error'
                    ? 'text-danger break-words leading-relaxed'
                    : dwProtonProgress.stage === 'done'
                      ? 'text-ok truncate'
                      : 'text-ink truncate'}"
                >
                  {dwProtonProgress.message}
                </span>
                <span class="font-mono text-[10px] text-ink-muted shrink-0 tabular-nums">
                  {#if dwProtonProgress.part_count > 0 && dwProtonProgress.stage === "downloading"}
                    分片 {dwProtonProgress.part_index}/{dwProtonProgress.part_count} ·
                  {/if}
                  {dwProtonProgress.percent.toFixed(0)}%
                </span>
              </div>
              {#if busyInstallingDwProton || dwProtonProgress.stage === "done"}
                <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                  <div
                    class="h-full rounded-full transition-all duration-300 {dwProtonProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
                    style="width: {Math.max(4, Math.min(100, dwProtonProgress.percent))}%"
                  ></div>
                </div>
                <div class="flex items-center justify-between text-[10px] font-mono text-ink-subtle tabular-nums">
                  <span>
                    {formatBytes(dwProtonProgress.downloaded_bytes)}{dwProtonProgress.total_bytes > 0
                      ? ` / ${formatBytes(dwProtonProgress.total_bytes)}`
                      : ""}
                  </span>
                  {#if dwProtonProgress.speed_bps > 0 && busyInstallingDwProton}
                    <span>{formatBytes(dwProtonProgress.speed_bps)}/s</span>
                  {/if}
                </div>
              {/if}
            </div>
          {/if}
        </div>

        <!-- Smart Launch / Updater Live Feedback Panel -->
        {#if smartLaunchReport}
          <div
            class="rounded-xl border p-3.5 space-y-2.5 {smartLaunchReport.launched
              ? 'border-emerald-500/35 bg-emerald-500/10'
              : 'border-rose-500/35 bg-rose-500/10'}"
          >
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="space-y-1 min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="text-xs font-semibold {smartLaunchReport.launched ? 'text-ok' : 'text-danger'}">
                    {smartLaunchReport.launched
                      ? `已拉起 · ${smartLaunchReport.selected_proton_name ?? smartLaunchReport.selected_proton_tool}`
                      : "拉起未成功 · 已生成精准诊断"}
                  </span>
                  {#if smartLaunchReport.used_sniper_runtime}
                    <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                      SteamLinuxRuntime_sniper
                    </span>
                  {/if}
                </div>
                <p class="text-[11px] text-ink leading-relaxed">{smartLaunchReport.diagnosis_summary}</p>
              </div>
              <button
                type="button"
                onclick={() => (smartLaunchReport = null)}
                class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer shrink-0"
                aria-label="关闭诊断面板"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            </div>

            {#if smartLaunchReport.tried_tools.length > 0}
              <div class="flex flex-wrap items-center gap-1.5 text-[10px]">
                {#each smartLaunchReport.tried_tools as att}
                  <span
                    class="rounded-md border px-2 py-0.5 font-mono {att.status === 'failed'
                      ? 'border-rose-500/30 bg-rose-500/10 text-danger'
                      : 'border-emerald-500/30 bg-emerald-500/10 text-ok'}"
                  >
                    {att.display_name}: {att.status === "failed" ? `退出 ${att.exit_code ?? "?"}` : "运行中"}
                  </span>
                {/each}
              </div>
            {/if}

            {#if !smartLaunchReport.launched}
              <div class="flex flex-wrap items-center gap-2">
                {#if smartLaunchReport.needs_sniper_install}
                  <button
                    type="button"
                    onclick={() => handleInstallRuntimeTool(1628350, "Steam Linux Runtime 3.0 (sniper)")}
                    disabled={busyInstallRuntimeId !== null}
                    class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Download class="h-3.5 w-3.5" />
                    <span>一键安装 Sniper 运行时</span>
                  </button>
                {/if}
                {#if primaryGenshinShortcut}
                  <button
                    type="button"
                    onclick={() => primaryGenshinShortcut && handleRepairShortcut(primaryGenshinShortcut, true)}
                    disabled={busyRepairAppId === primaryGenshinShortcut.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Wrench class="h-3.5 w-3.5" />
                    <span>一键修复并重建损坏前缀（保护外置本体）</span>
                  </button>
                {/if}
                {#if smartLaunchReport.log_excerpt}
                  <button
                    type="button"
                    onclick={() => (showSmartLaunchLogs = !showSmartLaunchLogs)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                  >
                    <span>{showSmartLaunchLogs ? "收起日志" : "查看 Proton 日志"}</span>
                  </button>
                {/if}
              </div>
            {/if}

            {#if showSmartLaunchLogs && smartLaunchReport.log_excerpt}
              <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/40 p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{smartLaunchReport.log_excerpt}</pre>
            {/if}
          </div>
        {/if}

        <!-- Unity Crash Forensics Report Card -->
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
                  <span class="text-xs font-semibold text-ink">《原神》Unity 闪退日志诊断结果</span>
                  <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                    {crashDiagnosisReport.detected_issue_code}
                  </span>
                </div>
                <p class="text-[11px] font-medium text-ink leading-relaxed">{crashDiagnosisReport.summary}</p>
                <p class="text-[11px] text-ink-muted leading-relaxed">{crashDiagnosisReport.recommendation}</p>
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
                  onclick={() => handleInstallDwProton(crashDiagnosisReport?.appid_u32 ?? null)}
                  disabled={busyInstallingDwProton}
                  class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Download class="h-3.5 w-3.5" />
                  <span>{busyInstallingDwProton ? "安装中…" : "一键国内直连安装并绑定 DW-Proton"}</span>
                </button>
              {/if}
              {#if crashDiagnosisReport.excerpt}
                <button
                  type="button"
                  onclick={() => (showCrashExcerpt = !showCrashExcerpt)}
                  class="ld-btn-ghost rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
                >
                  {showCrashExcerpt ? "收起原始崩溃栈" : "查看原始崩溃栈"}
                </button>
              {/if}
            </div>

            {#if showCrashExcerpt && crashDiagnosisReport.excerpt}
              <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/45 p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{crashDiagnosisReport.excerpt}</pre>
            {/if}
          </div>
        {/if}

        <!-- Real-Device Playbook: Gamepad & 60 FPS Tuning -->
        <div class="grid grid-cols-1 lg:grid-cols-2 gap-3 min-w-0">
          <div class="ld-sub-tile p-3.5 space-y-2 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 text-xs font-semibold text-ink">
                <Gamepad2 class="h-4 w-4 text-accent shrink-0" />
                <span>手柄解锁 & 护正面按键过剧情指南</span>
              </div>
              <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted">
                实机验证
              </span>
            </div>
            <ul class="space-y-1.5 text-[11px] text-ink-muted leading-relaxed">
              {#each genshinRecipe?.gamepad_checklist ?? [] as tip, idx}
                <li class="flex items-start gap-2">
                  <span class="inline-flex h-4 w-4 items-center justify-center rounded-full bg-accent-soft text-accent font-mono text-[10px] font-semibold shrink-0 mt-0.5">
                    {idx + 1}
                  </span>
                  <span>{tip}</span>
                </li>
              {/each}
            </ul>
          </div>

          <div class="ld-sub-tile p-3.5 space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 text-xs font-semibold text-ink">
                <ShieldCheck class="h-4 w-4 text-ok shrink-0" />
                <span>60 帧实机画质 & 已内置防坑清单</span>
              </div>
              <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] text-ok">
                零踩坑复用
              </span>
            </div>
            <ul class="space-y-1.5 text-[11px] text-ink-muted leading-relaxed">
              {#each genshinRecipe?.first_boot_checklist ?? [] as tip}
                <li class="flex items-start gap-2">
                  <span class="h-1.5 w-1.5 rounded-full bg-ok shrink-0 mt-1.5"></span>
                  <span>{tip}</span>
                </li>
              {/each}
            </ul>
            <div class="flex flex-wrap items-center gap-1.5 border-t border-border/70 pt-2 text-[10px]">
              <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-ink-muted">DW-Proton 优先绑定</span>
              <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-ink-muted">无 TF 卡防死挂载</span>
              <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-ink-muted">PYTHONHOME 强隔离</span>
              <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-ink-muted">常规零 PROTON_LOG</span>
              <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-ink-muted">120 GB 前缀保护</span>
            </div>
          </div>
        </div>
      </div>
    {/if}

  <!-- ==================== 《云·原神》 Zero-Storage Official Cloud Panel ==================== -->
  {:else if activeEdition && activeEdition.supports_cloud_shortcut}
    <div class="grid grid-cols-1 lg:grid-cols-12 gap-3 min-w-0">
      <div class="lg:col-span-7 ld-sub-tile p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Cloud class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">《云·原神》官方云游戏（免 120 GB 存储）</h3>
          </div>
          <span class="rounded-md bg-accent-soft border border-accent/25 px-2 py-0.5 text-[10px] font-medium text-accent">
            官服米哈游通行证
          </span>
        </div>

        <p class="text-xs text-ink-muted leading-relaxed">{activeEdition.summary}</p>

        <div class="flex flex-wrap items-center gap-1.5">
          {#each overview?.cloud_browsers ?? [] as browser}
            <span
              class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[10px] font-medium {browser.installed
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-panel-alt border-border text-ink-subtle'}"
            >
              <span class="h-1.5 w-1.5 rounded-full {browser.installed ? 'bg-ok' : 'bg-ink-subtle'}"></span>
              <span>{browser.display_name}</span>
            </span>
          {/each}
        </div>

        <div class="space-y-2 pt-1">
          <label class="block space-y-1">
            <span class="text-[11px] text-ink-muted">Steam 快捷方式名称</span>
            <input
              type="text"
              bind:value={cloudDisplayName}
              class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
            />
          </label>
          <div class="flex flex-wrap items-center gap-4 text-[11px] text-ink-muted">
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={cloudRestartSteam} class="accent-accent rounded" />
              <span>自动重启 Steam 生效</span>
            </label>
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={cloudCreateDesktop} class="accent-accent rounded" />
              <span>同步创建桌面图标</span>
            </label>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 pt-1">
          <button
            type="button"
            onclick={handleRegisterCloudGenshin}
            disabled={busyCloudRegister}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Cloud class="h-3.5 w-3.5" />
            <span>
              {busyCloudRegister
                ? "正在注册云游戏快捷方式…"
                : installedCloudBrowser
                  ? `一键加入 Steam（使用 ${installedCloudBrowser.display_name}）`
                  : "在默认浏览器打开《云·原神》"}
            </span>
          </button>
          <button
            type="button"
            onclick={() => handleOpenOfficialUrl("cn-cloud")}
            disabled={busyOpeningUrl}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer"
          >
            <ExternalLink class="h-3.5 w-3.5" />
            <span>直接打开 ys.mihoyo.com/cloud/</span>
          </button>
        </div>
      </div>

      <div class="lg:col-span-5 ld-sub-tile p-4 space-y-2.5 min-w-0">
        <div class="flex items-center gap-2 text-xs font-semibold text-ink">
          <Info class="h-4 w-4 text-accent shrink-0" />
          <span>官方时长规则与 Steam Deck 手柄建议</span>
        </div>
        <ul class="space-y-2 text-[11px] text-ink-muted leading-relaxed">
          {#each activeEdition.caveats as tip}
            <li class="flex items-start gap-2">
              <span class="h-1.5 w-1.5 rounded-full bg-accent shrink-0 mt-1.5"></span>
              <span>{tip}</span>
            </li>
          {/each}
        </ul>
      </div>
    </div>

  <!-- ==================== Honest Bilibili Server Advisory ==================== -->
  {:else if activeEdition}
    <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-4 space-y-3">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="flex items-start gap-2.5 min-w-0 flex-1">
          <AlertTriangle class="h-5 w-5 text-warn shrink-0 mt-0.5" />
          <div class="space-y-1.5 min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h3 class="text-sm font-semibold text-ink">{activeEdition.label} — 原生 Proton 兼容限制说明</h3>
              <span class="rounded-md bg-amber-500/20 px-2 py-0.5 text-[10px] font-medium text-warn">
                如实告知 · 不推荐原生 Proton
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">{activeEdition.summary}</p>
          </div>
        </div>
        <button
          type="button"
          onclick={() => handleOpenOfficialUrl("cn-bilibili")}
          disabled={busyOpeningUrl}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer shrink-0"
        >
          <ExternalLink class="h-3.5 w-3.5" />
          <span>B 站官方详情页</span>
        </button>
      </div>

      <ul class="space-y-1.5 text-[11px] text-ink-muted pl-7">
        {#each activeEdition.caveats as c}
          <li class="list-disc">{c}</li>
        {/each}
      </ul>
    </div>
  {/if}
</section>
