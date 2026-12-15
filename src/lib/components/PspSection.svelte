<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import {
    AlertTriangle,
    Archive,
    ArchiveRestore,
    ArrowLeft,
    ArrowLeftRight,
    ArrowRight,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    CircleStop,
    ClipboardCheck,
    Copy,
    Cpu,
    Disc3,
    Download,
    FolderOpen,
    FolderPlus,
    Gamepad2,
    HardDrive,
    Info,
    ListOrdered,
    Play,
    Plus,
    QrCode,
    RefreshCw,
    RotateCcw,
    Save,
    ShieldCheck,
    SlidersHorizontal,
    Smartphone,
    Trash2,
    Upload,
    Wifi,
    Wrench,
    X,
  } from "lucide-svelte";
  import pspCover from "../../assets/games/psp-cover.svg";
  import {
    addPspCustomRomDir,
    applyPspGoldenPreset,
    backupPspSaves,
    deletePspGameFile,
    deletePspSavestate,
    getEmulatorInstallProgress,
    getPspLanDropStatus,
    importPspGameFiles,
    inspectPspHub,
    inspectPspSaves,
    installPspRuntime,
    launchPspDesktop,
    migratePspGameToLibrary,
    openPspFolder,
    pickPspBackupZip,
    pickPspGameFiles,
    pickPspRomDir,
    removePspCustomRomDir,
    removePspSteamShortcut,
    repairPspRuntimePermissions,
    restorePspSavesBackup,
    setPspActiveRomDir,
    setPspInternalResolution,
    startPspLanDrop,
    stopPspLanDrop,
    switchPspLanDropIp,
    syncPspSteamShortcut,
    type EmulatorInstallProgress,
    type LanDropStatus,
    type PspFolderKind,
    type PspGameEntry,
    type PspHubOverview,
    type PspRomLibraryDir,
    type PspSavesOverview,
  } from "../emulators_api";
  import { formatBytes, formatTimeShort } from "../format";
  import { launchManagedGame } from "../games_api";
  import { toast } from "../toast.svelte";

  type PspStageId = "prereq" | "setup" | "runtime";
  type PspScaleOption = 1 | 2 | 3 | 4;
  type SaveTabId = "saves" | "states" | "backups";

  interface OrphanedShortcutAlert {
    appid: number;
    warning: string;
    gameTitle: string;
  }

  interface Props {
    selectedAccountId: string;
    onBack: () => void;
    onHubChanged?: () => void;
    coverUrl?: string;
  }

  let {
    selectedAccountId,
    onBack,
    onHubChanged,
    coverUrl = pspCover,
  }: Props = $props();

  // ==================== Core State ====================

  let hub = $state<PspHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let activeStage = $state<PspStageId>("prereq");
  let stageInitialized = false;
  let presetDraftInitialized = false;
  let hubLoadedOnce = false;
  let lastLoadedAccountId: string | null = null;
  let hubReqSeq = 0;

  // Step 2 Preset Draft Controls (1× / 2× / 3× / 4×)
  let draftResolution = $state<PspScaleOption>(3);
  let draftBackend = $state<"vulkan" | "opengl">("vulkan");
  let draftConfirmCross = $state<boolean>(true);

  // Step 3 Steam Sync Option
  let restartSteam = $state<boolean>(true);

  // Runtime Install Progress & Resumable Monitor (Fix P2-6)
  let busyInstall = $state<boolean>(false);
  let installProgress = $state<EmulatorInstallProgress | null>(null);
  let installPollTimer: ReturnType<typeof setInterval> | null = null;
  let installPollInFlight = false;
  let installRunToken = 0;

  // Runtime Health Repair & External Shortcut Adoption (Fix P2-4/P2-5/P1-2)
  let busyRepairRuntime = $state<boolean>(false);
  let busyAdoptAppId = $state<number | null>(null);

  // Orphaned Shortcut Cleanup Retry Banner (Fix P2-8)
  let orphanedShortcutAlert = $state<OrphanedShortcutAlert | null>(null);
  let busyRetryCleanup = $state<boolean>(false);

  // Pure-LAN QR Drop State (OFF by default)
  let lanDrop = $state<LanDropStatus | null>(null);
  let busyLanDrop = $state<boolean>(false);
  let busySwitchIp = $state<string | null>(null);
  let lanDropPollTimer: ReturnType<typeof setInterval> | null = null;
  let lanDropPollInFlight = false;
  let lastObservedUploads = 0;
  let lanDropCardEl = $state<HTMLElement | null>(null);

  // Multi-Library / MicroSD ROM Management & Migration (OLED #3)
  let busySetActiveLibPath = $state<string | null>(null);
  let busyAddCustomDir = $state<boolean>(false);
  let busyRemoveCustomDirPath = $state<string | null>(null);
  let migratingPromptPath = $state<string | null>(null);
  let busyMigratePath = $state<string | null>(null);
  let busyMigrateTargetDir = $state<string | null>(null);

  // Save Data & Savestate Backup/Restore Panel (OLED #1)
  let savesOverview = $state<PspSavesOverview | null>(null);
  let loadingSaves = $state<boolean>(false);
  let savesExpanded = $state<boolean>(true);
  let activeSaveTab = $state<SaveTabId>("saves");
  let busyBackupKey = $state<string | null>(null);
  let busyPickRestore = $state<boolean>(false);
  let busyRestorePath = $state<string | null>(null);
  let pendingRestorePath = $state<string | null>(null);
  let pendingExternalRestore = $state<{ path: string; name: string } | null>(null);
  let pendingDeleteStatePath = $state<string | null>(null);
  let busyDeleteStatePath = $state<string | null>(null);
  let savesReqSeq = 0;

  // Action Busy Flags
  let busyPreset = $state<boolean>(false);
  let busyQuickScale = $state<number | null>(null);
  let busyImport = $state<boolean>(false);
  let busyOpenFolder = $state<PspFolderKind | null>(null);
  let busyLaunchDesktop = $state<string | null>(null);
  let busyLaunchSteam = $state<boolean>(false);
  let busySyncConsole = $state<boolean>(false);
  let busyGameShortcutPath = $state<string | null>(null);
  let busyDeletePath = $state<string | null>(null);
  let pendingDeletePath = $state<string | null>(null);

  // Clipboard UI State
  let copiedKey = $state<string | null>(null);
  let copiedResetTimer: ReturnType<typeof setTimeout> | null = null;
  let destroyed = false;

  // ==================== Derived State ====================

  let games = $derived<PspGameEntry[]>(hub?.games ?? []);

  let romLibraries = $derived<PspRomLibraryDir[]>(hub?.rom_libraries ?? []);

  let mountedLibraries = $derived<PspRomLibraryDir[]>(
    romLibraries.filter((lib) => lib.mounted),
  );

  let activeRomLibrary = $derived<PspRomLibraryDir | null>(
    romLibraries.find((lib) => lib.is_active_import) ??
      romLibraries.find((lib) => lib.path === hub?.active_roms_dir) ??
      romLibraries[0] ??
      null,
  );

  let mountedMicroSd = $derived<PspRomLibraryDir | null>(
    mountedLibraries.find((lib) => lib.kind === "microsd") ?? null,
  );

  let runtimeHealth = $derived<string>(
    hub?.runtime_health || (hub?.runtime_installed ? "ready" : "not_installed"),
  );

  let runtimeHealthy = $derived<boolean>(runtimeHealth === "ready");

  let runtimeHealthMeta = $derived(getRuntimeHealthMeta(runtimeHealth));

  let externalShortcuts = $derived(hub?.external_shortcuts ?? []);

  let isBackendOpenGl = $derived<boolean>(
    (hub?.preset.graphics_backend ?? "").toUpperCase().includes("OPENGL"),
  );

  let backendShortLabel = $derived<string>(isBackendOpenGl ? "OpenGL" : "Vulkan");

  let currentScale = $derived<number>(hub?.preset.internal_resolution || draftResolution || 3);

  let prereqReady = $derived<boolean>(
    Boolean(runtimeHealthy && hub?.preset.golden_preset_applied),
  );

  let pspReadyToPlay = $derived<boolean>(
    Boolean(
      runtimeHealthy &&
        hub?.preset.golden_preset_applied &&
        hub?.console_shortcut &&
        !hub.console_shortcut.has_stale_proton_mapping,
    ),
  );

  let activeTransferPct = $derived.by<number>(() => {
    const t = lanDrop?.active_transfer;
    if (!t || t.total_bytes <= 0) return 0;
    return Math.max(0, Math.min(100, (t.received_bytes / t.total_bytes) * 100));
  });

  // ==================== Timers & Lifecycle ====================

  function stopInstallPoller() {
    if (installPollTimer) {
      clearInterval(installPollTimer);
      installPollTimer = null;
    }
    installPollInFlight = false;
  }

  function startInstallPoller(token: number, stopWhenInactive: boolean) {
    stopInstallPoller();
    installPollTimer = setInterval(async () => {
      if (destroyed || token !== installRunToken || !busyInstall || installPollInFlight) {
        return;
      }
      installPollInFlight = true;
      try {
        const snap = await getEmulatorInstallProgress();
        if (destroyed || token !== installRunToken) return;
        if (snap.active || snap.stage !== "idle") {
          installProgress = snap;
        }
        if (stopWhenInactive && !snap.active) {
          stopInstallPoller();
          busyInstall = false;
          if (snap.stage === "done") {
            toast.ok(snap.message || "PPSSPP 开源本体已安装就绪");
          } else if (snap.stage === "error") {
            toast.error(`安装 PPSSPP 失败：${snap.message || "未知错误"}`);
          }
          await refreshHub(false);
        }
      } catch {
        // Ignore transient poll errors
      } finally {
        installPollInFlight = false;
      }
    }, 500);
  }

  async function resumeInstallMonitor() {
    try {
      const snap = await getEmulatorInstallProgress();
      if (destroyed || !snap.active) return;
      const token = ++installRunToken;
      busyInstall = true;
      installProgress = snap;
      startInstallPoller(token, true);
    } catch {
      // Ignore transient poll errors on initial mount
    }
  }

  function stopLanDropPoller() {
    if (lanDropPollTimer) {
      clearInterval(lanDropPollTimer);
      lanDropPollTimer = null;
    }
    lanDropPollInFlight = false;
  }

  function ensureLanDropPoller() {
    if (destroyed || lanDropPollTimer) return;
    lanDropPollTimer = setInterval(async () => {
      if (destroyed || lanDropPollInFlight) return;
      lanDropPollInFlight = true;
      try {
        const snap = await getPspLanDropStatus();
        if (destroyed) return;
        lanDrop = snap;
        if (!snap.running) {
          stopLanDropPoller();
        }
        if (snap.uploaded_count > lastObservedUploads) {
          const delta = snap.uploaded_count - lastObservedUploads;
          lastObservedUploads = snap.uploaded_count;
          toast.ok(`局域网直传完成：新增 ${delta} 个文件，已自动刷新 PSP 游戏库`);
          await refreshHub(false);
        }
      } catch {
        // Ignore transient poll errors
      } finally {
        lanDropPollInFlight = false;
      }
    }, 1000);
  }

  onDestroy(() => {
    destroyed = true;
    installRunToken += 1;
    stopInstallPoller();
    stopLanDropPoller();
    if (copiedResetTimer) {
      clearTimeout(copiedResetTimer);
      copiedResetTimer = null;
    }
  });

  async function refreshSaves(showError = false) {
    const seq = ++savesReqSeq;
    loadingSaves = true;
    try {
      const data = await inspectPspSaves();
      if (destroyed || seq !== savesReqSeq) return;
      savesOverview = data;
    } catch (e) {
      if (destroyed || seq !== savesReqSeq) return;
      if (showError) {
        toast.error(`读取 PSP 存档与备份失败：${String(e)}`);
      }
    } finally {
      if (!destroyed && seq === savesReqSeq) {
        loadingSaves = false;
      }
    }
  }

  async function refreshHub(showToast = false) {
    const seq = ++hubReqSeq;
    const accountArg = selectedAccountId.trim() || null;
    hubLoadedOnce = true;
    lastLoadedAccountId = accountArg;
    loading = true;
    try {
      const data = await inspectPspHub(accountArg);
      if (destroyed || seq !== hubReqSeq) return;
      hub = data;

      if (!presetDraftInitialized) {
        const res = data.preset.internal_resolution;
        if (res === 1 || res === 2 || res === 3 || res === 4) {
          draftResolution = res;
        }
        draftBackend = data.preset.graphics_backend.toUpperCase().includes("OPENGL")
          ? "opengl"
          : "vulkan";
        presetDraftInitialized = true;
      }

      if (!stageInitialized) {
        const isHealthy =
          data.runtime_health === "ready" ||
          (data.runtime_installed && !data.runtime_health);
        const ready = Boolean(
          isHealthy &&
            data.preset.golden_preset_applied &&
            data.console_shortcut &&
            !data.console_shortcut.has_stale_proton_mapping,
        );
        activeStage = ready ? "runtime" : "prereq";
        stageInitialized = true;
      }

      if (showToast) {
        const healthMeta = getRuntimeHealthMeta(
          data.runtime_health || (data.runtime_installed ? "ready" : "not_installed"),
        );
        toast.ok(
          `PSP 模拟器状态已刷新（PPSSPP ${data.runtime_version ?? healthMeta.label} · ${data.games.length} 款游戏）`,
        );
      }
    } catch (e) {
      if (destroyed || seq !== hubReqSeq) return;
      toast.error(`读取 PSP 模拟器状态失败：${String(e)}`);
    } finally {
      if (!destroyed && seq === hubReqSeq) {
        loading = false;
      }
    }
  }

  async function handleRefreshAll(showToast = false) {
    await Promise.all([refreshHub(showToast), refreshSaves(false)]);
  }

  async function syncLanDropInitialState() {
    try {
      const snap = await getPspLanDropStatus();
      if (destroyed) return;
      lanDrop = snap;
      lastObservedUploads = snap.uploaded_count;
      if (snap.running) {
        ensureLanDropPoller();
      }
    } catch {
      // Ignore if backend LAN Drop hasn't started
    }
  }

  onMount(() => {
    void refreshHub(false);
    void refreshSaves(false);
    void syncLanDropInitialState();
    void resumeInstallMonitor();
  });

  $effect(() => {
    const accountArg = selectedAccountId.trim() || null;
    if (hubLoadedOnce && accountArg !== lastLoadedAccountId) {
      untrack(() => {
        void refreshHub(false);
      });
    }
  });

  // ==================== Helpers ====================

  async function copyText(key: string, text: string, label: string) {
    let copied = false;
    try {
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        await navigator.clipboard.writeText(text);
        copied = true;
      }
    } catch {
      copied = false;
    }

    if (!copied && typeof document !== "undefined") {
      try {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        copied = document.execCommand("copy");
        document.body.removeChild(ta);
      } catch {
        copied = false;
      }
    }

    if (copied) {
      copiedKey = key;
      toast.ok(`已复制${label}`);
      if (copiedResetTimer) clearTimeout(copiedResetTimer);
      copiedResetTimer = setTimeout(() => {
        if (copiedKey === key) copiedKey = null;
      }, 1800);
    } else {
      toast.warn("无法访问剪贴板，请手动选中复制");
    }
  }

  function getRuntimeHealthMeta(health: string): {
    label: string;
    badgeClass: string;
    textClass: string;
  } {
    switch (health) {
      case "ready":
        return {
          label: "已就绪",
          badgeClass: "bg-emerald-500/12 border-emerald-500/25 text-ok",
          textClass: "text-ok",
        };
      case "missing_exec_perm":
        return {
          label: "缺少执行权限",
          badgeClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          textClass: "text-warn",
        };
      case "missing_wrapper":
        return {
          label: "启动脚本缺失",
          badgeClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          textClass: "text-warn",
        };
      case "corrupted":
        return {
          label: "本体损坏",
          badgeClass: "bg-rose-500/12 border-rose-500/35 text-danger",
          textClass: "text-danger",
        };
      default:
        return {
          label: "未安装",
          badgeClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          textClass: "text-warn",
        };
    }
  }

  function resolutionLabel(scale: number): string {
    if (scale <= 1) return "1× 原生省电 (480×272)";
    if (scale === 2) return "2× 均衡续航 (960×544)";
    if (scale === 3) return "3× 掌机推荐 (1440×816)";
    return "4× 超清画质 (1920×1088)";
  }

  function formatBadgeClass(fmt: string): string {
    switch (fmt.toUpperCase()) {
      case "CHD":
        return "bg-emerald-500/12 border-emerald-500/30 text-ok";
      case "CSO":
        return "bg-accent-soft border-accent/30 text-accent";
      case "PBP":
        return "bg-amber-500/12 border-amber-500/30 text-warn";
      default:
        return "bg-panel border-border text-ink-muted";
    }
  }

  function storageKindBadge(kind: string): { text: string; cls: string } {
    switch (kind) {
      case "microsd":
        return {
          text: "TF 卡",
          cls: "bg-accent-soft border-accent/30 text-accent",
        };
      case "custom":
        return {
          text: "自定义",
          cls: "bg-amber-500/12 border-amber-500/30 text-warn",
        };
      default:
        return {
          text: "内置盘",
          cls: "bg-panel border-border text-ink-muted",
        };
    }
  }

  function backupScopeLabel(scope: string): string {
    if (scope === "all") return "全量备份";
    if (scope === "savedata") return "仅游戏存档";
    if (scope === "states") return "仅即时存档";
    if (scope.startsWith("slot:")) return `单游戏 · ${scope.slice(5)}`;
    return scope;
  }

  function deriveMicroSdBackupDir(lib: PspRomLibraryDir): string {
    const trimmed = lib.path.replace(/\/+$/, "");
    const lower = trimmed.toLowerCase();
    const emuSuffix = "/emulation/roms/psp";
    if (lower.endsWith(emuSuffix)) {
      return `${trimmed.slice(0, -emuSuffix.length)}/Games/PSP/backups`;
    }
    if (lower.endsWith("/roms")) {
      return `${trimmed.slice(0, -"/roms".length)}/backups`;
    }
    return `${trimmed}/backups`;
  }

  function otherMountedLibrariesFor(game: PspGameEntry): PspRomLibraryDir[] {
    return mountedLibraries.filter((lib) => {
      if (lib.id === game.library_id) return false;
      const prefix = `${lib.path.replace(/\/+$/, "")}/`;
      return !game.path.startsWith(prefix);
    });
  }

  // ==================== Actions ====================

  async function handleInstallRuntime() {
    if (busyInstall || destroyed) return;
    stopInstallPoller();
    const token = ++installRunToken;
    busyInstall = true;
    installProgress = {
      active: true,
      emulator_id: "psp",
      stage: "fetching_manifest",
      source_label: "GitCode 国内镜像",
      current_part: 1,
      total_parts: 1,
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 4,
      message: "正在连接国内镜像获取最新 PPSSPP 开源安装包…",
    };

    startInstallPoller(token, false);

    try {
      const res = await installPspRuntime();
      if (destroyed || token !== installRunToken) return;
      installProgress = {
        active: false,
        emulator_id: res.emulator_id,
        stage: "done",
        source_label: res.source,
        current_part: 1,
        total_parts: 1,
        downloaded_bytes: res.size_bytes,
        total_bytes: res.size_bytes,
        percent: 100,
        message: res.message,
      };
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      if (destroyed || token !== installRunToken) return;
      installProgress = {
        active: false,
        emulator_id: "psp",
        stage: "error",
        source_label: installProgress?.source_label ?? "",
        current_part: installProgress?.current_part ?? 0,
        total_parts: installProgress?.total_parts ?? 0,
        downloaded_bytes: installProgress?.downloaded_bytes ?? 0,
        total_bytes: installProgress?.total_bytes ?? 0,
        percent: installProgress?.percent ?? 0,
        message: String(e),
      };
      toast.error(`安装 PPSSPP 失败：${String(e)}`);
    } finally {
      if (token === installRunToken) {
        stopInstallPoller();
        if (!destroyed) {
          busyInstall = false;
        }
      }
    }
  }

  async function handleRepairRuntimePermissions() {
    if (busyRepairRuntime) return;
    busyRepairRuntime = true;
    try {
      const msg = await repairPspRuntimePermissions();
      toast.ok(msg);
      await refreshHub(false);
    } catch (e) {
      toast.error(`修复 PPSSPP 权限/脚本失败：${String(e)}`);
    } finally {
      busyRepairRuntime = false;
    }
  }

  async function handleReinstallCorrupted() {
    activeStage = "setup";
    await tick();
    await handleInstallRuntime();
  }

  async function handleApplyGoldenPreset() {
    if (busyPreset) return;
    busyPreset = true;
    try {
      const res = await applyPspGoldenPreset({
        internal_resolution: draftResolution,
        graphics_backend: draftBackend,
        button_confirm_cross: draftConfirmCross,
        apply_controls: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`写入黄金预设失败：${String(e)}`);
    } finally {
      busyPreset = false;
    }
  }

  async function handleQuickSwitchScale(scale: PspScaleOption) {
    if (busyQuickScale !== null || busyPreset) return;
    busyQuickScale = scale;
    try {
      const res = await setPspInternalResolution(scale);
      draftResolution = scale;
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换渲染分辨率失败：${String(e)}`);
    } finally {
      busyQuickScale = null;
    }
  }

  async function handlePickAndImportGames() {
    if (busyImport) return;
    busyImport = true;
    try {
      const picked = await pickPspGameFiles();
      if (!picked || picked.length === 0) return;
      const targetDir = activeRomLibrary?.path ?? hub?.active_roms_dir ?? null;
      const res = await importPspGameFiles(picked, targetDir);
      if (res.imported_games.length > 0) {
        toast.ok(res.message);
      } else {
        toast.warn(res.message || "未在所选文件中发现有效 PSP 游戏镜像");
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`导入游戏文件失败：${String(e)}`);
    } finally {
      busyImport = false;
    }
  }

  async function handleOpenFolder(kind: PspFolderKind) {
    if (busyOpenFolder !== null) return;
    busyOpenFolder = kind;
    try {
      const msg = await openPspFolder(kind);
      toast.info(msg);
    } catch (e) {
      toast.error(`打开目录失败：${String(e)}`);
    } finally {
      busyOpenFolder = null;
    }
  }

  async function handleLaunchDesktop(gamePath: string | null) {
    if (busyLaunchDesktop !== null) return;
    const key = gamePath ?? "__console__";
    busyLaunchDesktop = key;
    try {
      const msg = await launchPspDesktop(gamePath);
      toast.ok(msg);
    } catch (e) {
      toast.error(`启动 PPSSPP 失败：${String(e)}`);
    } finally {
      busyLaunchDesktop = null;
    }
  }

  async function handleLaunchConsoleViaSteam() {
    const appid = hub?.console_shortcut?.appid_u32;
    if (!appid || busyLaunchSteam) return;
    busyLaunchSteam = true;
    try {
      const res = await launchManagedGame(appid);
      toast.ok(res.message);
    } catch (e) {
      toast.error(`通过 Steam 启动失败：${String(e)}`);
    } finally {
      busyLaunchSteam = false;
    }
  }

  async function handleSyncConsoleShortcut() {
    if (busySyncConsole) return;
    busySyncConsole = true;
    try {
      const res = await syncPspSteamShortcut({
        account_id: selectedAccountId.trim() || null,
        game_path: null,
        custom_name: null,
        restart_steam: restartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`同步 Steam 游戏模式入口失败：${String(e)}`);
    } finally {
      busySyncConsole = false;
    }
  }

  async function handleAdoptExternalShortcut(appidU32: number) {
    if (busyAdoptAppId !== null) return;
    busyAdoptAppId = appidU32;
    try {
      const res = await syncPspSteamShortcut({
        account_id: selectedAccountId.trim() || null,
        game_path: null,
        custom_name: null,
        restart_steam: restartSteam,
        adopt_external_appid: appidU32,
      });
      toast.ok(res.message);
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`接管现有 PPSSPP 入口失败：${String(e)}`);
    } finally {
      busyAdoptAppId = null;
    }
  }

  async function handleAddGameShortcut(game: PspGameEntry) {
    if (busyGameShortcutPath !== null) return;
    busyGameShortcutPath = game.path;
    try {
      const res = await syncPspSteamShortcut({
        account_id: selectedAccountId.trim() || null,
        game_path: game.path,
        custom_name: null,
        restart_steam: restartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`将「${game.title}」加入 Steam 失败：${String(e)}`);
    } finally {
      busyGameShortcutPath = null;
    }
  }

  async function handleRemoveGameShortcut(game: PspGameEntry) {
    if (!game.steam_shortcut_appid || busyGameShortcutPath !== null) return;
    busyGameShortcutPath = game.path;
    try {
      const removed = await removePspSteamShortcut(
        game.steam_shortcut_appid,
        selectedAccountId.trim() || null,
        restartSteam,
      );
      if (removed) {
        toast.ok(`已从 Steam 首页移除「${game.title}」（游戏镜像文件保留完好）`);
      } else {
        toast.info(`未在 Steam 快捷方式中找到「${game.title}」`);
      }
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`移除 Steam 入口失败：${String(e)}`);
    } finally {
      busyGameShortcutPath = null;
    }
  }

  async function handleConfirmDeleteGame(game: PspGameEntry) {
    if (busyDeletePath !== null) return;
    busyDeletePath = game.path;
    try {
      const res = await deletePspGameFile(
        game.path,
        true,
        selectedAccountId.trim() || null,
        restartSteam,
      );
      pendingDeletePath = null;
      if (migratingPromptPath === game.path) {
        migratingPromptPath = null;
      }

      if (res.shortcut_cleanup_warning && res.orphaned_shortcut_appid !== null) {
        orphanedShortcutAlert = {
          appid: res.orphaned_shortcut_appid,
          warning: res.shortcut_cleanup_warning,
          gameTitle: game.title,
        };
        toast.warn(res.shortcut_cleanup_warning);
      } else {
        if (orphanedShortcutAlert?.appid === game.steam_shortcut_appid) {
          orphanedShortcutAlert = null;
        }
        toast.ok(res.message);
      }

      await refreshHub(false);
      if (res.shortcut_removed) {
        onHubChanged?.();
      }
    } catch (e) {
      toast.error(`移入回收站失败：${String(e)}`);
    } finally {
      busyDeletePath = null;
    }
  }

  async function handleRetryOrphanedCleanup() {
    if (!orphanedShortcutAlert || busyRetryCleanup) return;
    const alert = orphanedShortcutAlert;
    busyRetryCleanup = true;
    try {
      const removed = await removePspSteamShortcut(
        alert.appid,
        selectedAccountId.trim() || null,
        true,
      );
      orphanedShortcutAlert = null;
      if (removed) {
        toast.ok(`已重新清理「${alert.gameTitle}」残留的 Steam 快捷方式`);
      } else {
        toast.info(`未再检测到 AppID ${alert.appid} 快捷方式，已清除提醒`);
      }
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`重新清理 Steam 快捷方式失败：${String(e)}`);
    } finally {
      busyRetryCleanup = false;
    }
  }

  async function handleSelectActiveRomLibrary(lib: PspRomLibraryDir) {
    if (!lib.mounted || lib.is_active_import || busySetActiveLibPath !== null) return;
    busySetActiveLibPath = lib.path;
    try {
      const updated = await setPspActiveRomDir(lib.path);
      if (lanDrop?.running) {
        toast.ok(
          `导入目标已切换至「${updated.label}」（若需扫码直传写入新目录，请重新开启直传）`,
        );
      } else {
        toast.ok(`已将导入与局域网直传目标切换至「${updated.label}」`);
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换默认导入目录失败：${String(e)}`);
    } finally {
      busySetActiveLibPath = null;
    }
  }

  async function handleAddCustomRomDir() {
    if (busyAddCustomDir) return;
    busyAddCustomDir = true;
    try {
      const picked = await pickPspRomDir();
      if (!picked) return;
      await addPspCustomRomDir(picked);
      toast.ok(`已添加自定义游戏目录：${picked}`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`添加自定义游戏目录失败：${String(e)}`);
    } finally {
      busyAddCustomDir = false;
    }
  }

  async function handleRemoveCustomRomDir(e: MouseEvent, lib: PspRomLibraryDir) {
    e.stopPropagation();
    if (busyRemoveCustomDirPath !== null) return;
    busyRemoveCustomDirPath = lib.path;
    try {
      await removePspCustomRomDir(lib.path);
      toast.info(`已取消关联自定义目录「${lib.label}」（磁盘文件已保留）`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`移除自定义目录失败：${String(e)}`);
    } finally {
      busyRemoveCustomDirPath = null;
    }
  }

  async function handleMigrateGame(game: PspGameEntry, targetLib: PspRomLibraryDir) {
    if (busyMigratePath !== null) return;
    busyMigratePath = game.path;
    busyMigrateTargetDir = targetLib.path;
    try {
      const res = await migratePspGameToLibrary(
        game.path,
        targetLib.path,
        selectedAccountId.trim() || null,
        restartSteam,
      );
      migratingPromptPath = null;
      toast.ok(res.message);
      if (res.shortcut_warning) {
        toast.warn(res.shortcut_warning);
      }
      await refreshHub(false);
      if (res.steam_shortcut_updated) {
        onHubChanged?.();
      }
    } catch (e) {
      toast.error(`迁移「${game.title}」失败：${String(e)}`);
    } finally {
      busyMigratePath = null;
      busyMigrateTargetDir = null;
    }
  }

  async function handleBackupSaves(scope: string, targetDir: string | null, key: string) {
    if (busyBackupKey !== null) return;
    busyBackupKey = key;
    try {
      const res = await backupPspSaves(scope, targetDir);
      toast.ok(res.message);
      savesExpanded = true;
      activeSaveTab = "backups";
      await refreshSaves(false);
    } catch (e) {
      toast.error(`备份 PSP 存档失败：${String(e)}`);
    } finally {
      busyBackupKey = null;
    }
  }

  async function handlePickBackupZipForRestore() {
    if (busyPickRestore || busyRestorePath !== null) return;
    busyPickRestore = true;
    try {
      const picked = await pickPspBackupZip();
      if (!picked) return;
      const fileName = picked.split("/").pop() || picked;
      pendingRestorePath = null;
      pendingExternalRestore = { path: picked, name: fileName };
      savesExpanded = true;
    } catch (e) {
      toast.error(`选择备份 ZIP 失败：${String(e)}`);
    } finally {
      busyPickRestore = false;
    }
  }

  async function handleConfirmRestoreBackup(backupPath: string) {
    if (busyRestorePath !== null) return;
    busyRestorePath = backupPath;
    try {
      const res = await restorePspSavesBackup(backupPath, true);
      pendingRestorePath = null;
      pendingExternalRestore = null;
      toast.ok(res.message);
      await refreshSaves(false);
    } catch (e) {
      toast.error(`恢复存档备份失败：${String(e)}`);
    } finally {
      busyRestorePath = null;
    }
  }

  async function handleConfirmDeleteSavestate(statePath: string) {
    if (busyDeleteStatePath !== null) return;
    busyDeleteStatePath = statePath;
    try {
      const msg = await deletePspSavestate(statePath);
      pendingDeleteStatePath = null;
      toast.ok(msg);
      await refreshSaves(false);
    } catch (e) {
      toast.error(`移入回收站失败：${String(e)}`);
    } finally {
      busyDeleteStatePath = null;
    }
  }

  async function handleStartLanDrop(preferredIp?: string | null) {
    if (busyLanDrop) return;
    busyLanDrop = true;
    try {
      const targetDir = activeRomLibrary?.path ?? hub?.active_roms_dir ?? null;
      const snap = await startPspLanDrop(preferredIp ?? null, targetDir);
      if (destroyed) return;
      lanDrop = snap;
      lastObservedUploads = snap.uploaded_count;
      if (snap.running) {
        ensureLanDropPoller();
        toast.ok("局域网扫码直传已开启，请用手机或电脑扫码上传自备镜像");
      }
    } catch (e) {
      toast.error(`开启扫码直传失败：${String(e)}`);
    } finally {
      busyLanDrop = false;
    }
  }

  async function handleSwitchLanDropIp(ip: string) {
    if (busySwitchIp !== null) return;
    busySwitchIp = ip;
    try {
      const snap = await switchPspLanDropIp(ip);
      if (destroyed) return;
      lanDrop = snap;
      toast.info(`已切换局域网网卡地址至 ${ip}`);
    } catch (e) {
      toast.error(`切换网卡地址失败：${String(e)}`);
    } finally {
      busySwitchIp = null;
    }
  }

  async function handleStopLanDrop() {
    if (busyLanDrop) return;
    busyLanDrop = true;
    try {
      stopLanDropPoller();
      const snap = await stopPspLanDrop();
      if (destroyed) return;
      lanDrop = snap;
      toast.info("已停止局域网扫码直传服务，端口已关闭");
    } catch (e) {
      toast.error(`停止直传服务失败：${String(e)}`);
    } finally {
      busyLanDrop = false;
    }
  }

  async function openLanDropFromSetup() {
    activeStage = "runtime";
    await tick();
    if (!lanDrop?.running) {
      await handleStartLanDrop();
      await tick();
    }
    lanDropCardEl?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }
</script>

<!-- Reusable Multi-Library / MicroSD Storage Bar (used in Stage ① and Stage ③) -->
{#snippet romLibraryBar()}
  <div class="rounded-xl border border-border bg-panel-alt/50 p-3 space-y-2.5 min-w-0">
    <div class="flex flex-wrap items-center justify-between gap-2 min-w-0">
      <div class="flex flex-wrap items-center gap-2 min-w-0">
        <span class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink shrink-0">
          <HardDrive class="h-3.5 w-3.5 text-accent shrink-0" />
          <span>游戏存储库（点击切换导入与直传目标）</span>
        </span>
        <span
          class="inline-flex items-center gap-1 rounded-full border border-emerald-500/25 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-medium text-ok"
        >
          <ShieldCheck class="h-3 w-3 shrink-0" />
          <span>存档始终留在内置 SSD，拔插 TF 卡不丢进度</span>
        </span>
      </div>

      <button
        type="button"
        onclick={handleAddCustomRomDir}
        disabled={busyAddCustomDir}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer shrink-0 disabled:opacity-50"
      >
        <Plus class="h-3.5 w-3.5 text-accent" />
        <span>{busyAddCustomDir ? "选择中…" : "添加自定义目录"}</span>
      </button>
    </div>

    {#if romLibraries.length > 0}
      <div
        class="grid grid-cols-1 gap-2 min-w-0 {romLibraries.length <= 2
          ? 'sm:grid-cols-2'
          : 'sm:grid-cols-2 lg:grid-cols-3'}"
      >
        {#each romLibraries as lib (lib.id)}
          {@const badge = storageKindBadge(lib.kind)}
          <div
            class="rounded-xl border p-2.5 transition-all min-w-0 flex items-start justify-between gap-2 {lib.is_active_import
              ? 'border-accent/60 bg-accent-soft/50 shadow-sm'
              : lib.mounted
                ? 'border-border bg-panel hover:border-border-strong'
                : 'border-border/60 bg-panel/45 opacity-60'}"
          >
            <button
              type="button"
              onclick={() => handleSelectActiveRomLibrary(lib)}
              disabled={!lib.mounted || lib.is_active_import || busySetActiveLibPath !== null}
              class="text-left flex-1 min-w-0 space-y-1 cursor-pointer disabled:cursor-default"
              title={lib.path}
            >
              <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                <span class="text-xs font-semibold text-ink truncate">{lib.label}</span>
                <span
                  class="rounded border px-1.5 py-0.2 text-[9px] font-medium shrink-0 {badge.cls}"
                >
                  {badge.text}
                </span>
                {#if lib.is_active_import}
                  <span
                    class="inline-flex items-center gap-0.5 rounded bg-accent text-accent-ink px-1.5 py-0.2 text-[9px] font-semibold shrink-0"
                  >
                    <Check class="h-2.5 w-2.5" />
                    <span>当前目标</span>
                  </span>
                {:else if !lib.mounted}
                  <span
                    class="rounded border border-amber-500/30 bg-amber-500/12 px-1.5 py-0.2 text-[9px] font-medium text-warn shrink-0"
                  >
                    未挂载
                  </span>
                {/if}
              </div>

              <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] font-mono text-ink-muted tabular-nums">
                <span>
                  {busySetActiveLibPath === lib.path
                    ? "正在切换…"
                    : lib.mounted
                      ? `余 ${formatBytes(lib.free_bytes)}`
                      : "未插入"}
                </span>
                <span class="text-ink-subtle">·</span>
                <span>{lib.game_count} 款游戏</span>
              </div>

              <p class="font-mono text-[10px] text-ink-subtle truncate" title={lib.path}>
                {lib.path}
              </p>
            </button>

            {#if lib.kind === "custom"}
              <button
                type="button"
                onclick={(e) => handleRemoveCustomRomDir(e, lib)}
                disabled={busyRemoveCustomDirPath !== null}
                title="取消关联此自定义目录（不会删除磁盘上的游戏文件）"
                aria-label={`移除自定义目录 ${lib.label}`}
                class="rounded-md p-1 text-ink-subtle hover:text-danger hover:bg-rose-500/10 transition-colors cursor-pointer shrink-0 disabled:opacity-50"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {:else}
      <p class="text-[11px] text-ink-subtle">正在扫描内置 SSD 与 MicroSD 存储库…</p>
    {/if}
  </div>
{/snippet}

<section class="ld-glass-card p-4 space-y-4 min-w-0">
  <!-- ==================== Header Bar ==================== -->
  <div class="flex flex-wrap items-start justify-between gap-3 min-w-0">
    <div class="min-w-0 space-y-2 flex-1">
      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          onclick={onBack}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer shrink-0"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          <span>返回经典模拟器</span>
        </button>
        {#if hub}
          <span
            class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[10px] font-medium {runtimeHealthMeta.badgeClass}"
          >
            <span>本体：{runtimeHealthMeta.label}</span>
          </span>
        {/if}
        {#if lanDrop?.running}
          <span
            class="inline-flex items-center gap-1.5 rounded-full bg-emerald-500/12 border border-emerald-500/30 px-2.5 py-0.5 text-[10px] font-medium text-ok"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-ok animate-pulse"></span>
            <span>局域网扫码直传运行中</span>
          </span>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-3 min-w-0">
        <div
          class="h-12 w-22 sm:h-13 sm:w-24 rounded-xl overflow-hidden border border-border bg-black/35 shrink-0 shadow-sm"
        >
          <img
            src={coverUrl}
            alt="PlayStation Portable PPSSPP 硬件封面"
            class="h-full w-full object-cover object-center"
          />
        </div>
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-base font-semibold text-ink tracking-tight">
              PlayStation Portable · PPSSPP
            </h2>
            <span
              class="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 border border-emerald-500/30 px-2 py-0.5 text-[10px] font-medium text-ok"
            >
              <span class="h-1.5 w-1.5 rounded-full bg-ok"></span>
              <span>零 BIOS · 原生 Linux · 1×–4× 渲染</span>
            </span>
          </div>
          <p class="text-[11px] text-ink-muted mt-0.5">
            按「前提体检 → 3 步上手 → 运行、直传、多盘游戏库与存档备份」清晰分区，支持 TF 卡扩展与扫码传镜像
          </p>
        </div>
      </div>
    </div>

    <div class="flex items-center gap-2 shrink-0">
      <button
        type="button"
        onclick={() => handleRefreshAll(true)}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新状态</span>
      </button>
    </div>
  </div>

  <!-- ==================== Runtime Health Repair Banner (Fix P2-4 & P2-5) ==================== -->
  {#if hub && (runtimeHealth === "missing_exec_perm" || runtimeHealth === "missing_wrapper")}
    <div
      class="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5"
    >
      <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
        <Wrench class="h-4 w-4 text-warn shrink-0 mt-0.5" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-ink">
            {runtimeHealth === "missing_exec_perm"
              ? "检测到 PPSSPP 本体缺少可执行权限"
              : "检测到 PPSSPP 启动封装脚本 (launch-ppsspp.sh) 缺失"}
          </p>
          <p class="text-[11px] text-ink-muted">
            {hub.runtime_health_detail ||
              "点击右侧即可一键无损修复执行权限并重建启动脚本，您的游戏镜像与存档不受任何影响。"}
          </p>
        </div>
      </div>
      <button
        type="button"
        onclick={handleRepairRuntimePermissions}
        disabled={busyRepairRuntime}
        class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        <Wrench class="h-3.5 w-3.5" />
        <span>{busyRepairRuntime ? "修复中…" : "一键修复权限/脚本"}</span>
      </button>
    </div>
  {:else if hub && runtimeHealth === "corrupted"}
    <div
      class="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5"
    >
      <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
        <AlertTriangle class="h-4 w-4 text-danger shrink-0 mt-0.5" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-danger">检测到 PPSSPP 开源本体损坏或不完整</p>
          <p class="text-[11px] text-ink-muted">
            {hub.runtime_health_detail ||
              "AppImage 文件体积或 ELF64 文件头异常，请重新下载安装 PPSSPP（您的存档与游戏库完全独立，不会丢失）。"}
          </p>
        </div>
      </div>
      <button
        type="button"
        onclick={handleReinstallCorrupted}
        disabled={busyInstall}
        class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1.5 px-3 py-1.5 text-[11px] font-semibold cursor-pointer transition-colors disabled:opacity-50 shrink-0"
      >
        <Download class="h-3.5 w-3.5" />
        <span>{busyInstall ? "正在重新安装…" : "重新下载安装"}</span>
      </button>
    </div>
  {/if}

  <!-- Optional Stale Proton Alert -->
  {#if hub?.console_shortcut?.has_stale_proton_mapping}
    <div
      class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2"
    >
      <div class="flex items-center gap-2 text-xs text-ink min-w-0">
        <AlertTriangle class="h-4 w-4 text-warn shrink-0" />
        <span>
          检测到 Steam 快捷方式残留了 Proton 兼容层绑定（PPSSPP 为原生 Linux，无需 Proton）。
        </span>
      </div>
      <button
        type="button"
        onclick={handleSyncConsoleShortcut}
        disabled={busySyncConsole}
        class="ld-btn-pri rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        {busySyncConsole ? "修复中…" : "一键清除残留 Proton"}
      </button>
    </div>
  {/if}

  <!-- Calm External PPSSPP Shortcut Transparency Notice (Fix P1-2) -->
  {#if externalShortcuts.length > 0}
    <div
      class="rounded-xl border border-border-strong/70 bg-panel-alt/65 px-3.5 py-2.5 space-y-2 min-w-0"
    >
      <div class="flex items-start gap-2 text-[11px] text-ink-muted min-w-0">
        <Info class="h-3.5 w-3.5 text-accent shrink-0 mt-0.5" />
        <p class="leading-relaxed">
          检测到 Steam 中已有 {externalShortcuts.length} 个非 LinDeck 创建的 PPSSPP 快捷方式。LinDeck 尊重您的现有配置，<strong class="text-ink">绝不会自动覆盖</strong>；仅在您主动点击「接管为 LinDeck 入口」时才会统一接管维护。
        </p>
      </div>
      <div class="space-y-1.5">
        {#each externalShortcuts as ext (ext.appid_u32)}
          <div
            class="rounded-lg border border-border bg-panel px-2.5 py-1.5 flex flex-wrap items-center justify-between gap-2 min-w-0"
          >
            <div class="min-w-0 flex-1 space-y-0.5">
              <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                <span class="text-xs font-medium text-ink truncate">{ext.app_name}</span>
                <span class="font-mono text-[10px] text-ink-subtle shrink-0">
                  AppID {ext.appid_u32}
                </span>
                {#if ext.has_stale_proton_mapping}
                  <span
                    class="rounded border border-amber-500/30 bg-amber-500/12 px-1.5 py-0.2 text-[9px] font-medium text-warn shrink-0"
                  >
                    含 Proton 绑定
                  </span>
                {/if}
              </div>
              <p class="font-mono text-[10px] text-ink-subtle truncate" title={ext.exe_path}>
                {ext.exe_path}
              </p>
            </div>
            <button
              type="button"
              onclick={() => handleAdoptExternalShortcut(ext.appid_u32)}
              disabled={!runtimeHealthy || busyAdoptAppId !== null}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer shrink-0 disabled:opacity-50"
            >
              <Gamepad2 class="h-3 w-3 text-accent" />
              <span>
                {busyAdoptAppId === ext.appid_u32 ? "接管中…" : "接管为 LinDeck 入口"}
              </span>
            </button>
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if hub && hub.warnings.length > 0}
    <div class="rounded-xl border border-amber-500/30 bg-amber-500/8 px-3.5 py-2.5 space-y-1">
      {#each hub.warnings as warn, idx (`warn-${idx}`)}
        <div class="flex items-start gap-2 text-[11px] text-ink-muted">
          <AlertTriangle class="h-3.5 w-3.5 text-warn shrink-0 mt-0.5" />
          <span>{warn}</span>
        </div>
      {/each}
    </div>
  {/if}

  <!-- ==================== 3-Stage Stepper Navigation Bar ==================== -->
  <div
    class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 pt-0.5"
    role="tablist"
    aria-label="PSP 模拟器三阶段操作切换"
  >
    <!-- Stage 1 Tab -->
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
              : prereqReady
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-panel border border-border text-ink-muted'}"
          >
            1
          </span>
          <span class="text-xs font-semibold text-ink truncate">前提与就绪体检</span>
        </div>
        <span
          class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {prereqReady
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
        >
          {prereqReady ? "环境就绪" : "装前体检"}
        </span>
      </div>
      <p class="text-[11px] text-ink-muted mt-1 truncate">
        多盘存储库 · 本体健康与预设 · 游戏模式入口
      </p>
    </button>

    <!-- Stage 2 Tab -->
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
              : pspReadyToPlay
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-panel border border-border text-ink-muted'}"
          >
            2
          </span>
          <span class="text-xs font-semibold text-ink truncate">标准 3 步零踩坑上手</span>
        </div>
        <span
          class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {pspReadyToPlay
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : 'bg-accent-soft border-accent/25 text-accent'}"
        >
          {pspReadyToPlay ? "已完成部署" : "标准 3 步"}
        </span>
      </div>
      <p class="text-[11px] text-ink-muted mt-1 truncate">
        国内镜像装本体 → 写黄金预设 → 放游戏入 Steam
      </p>
    </button>

    <!-- Stage 3 Tab -->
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
              : games.length > 0
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-panel border border-border text-ink-muted'}"
          >
            3
          </span>
          <span class="text-xs font-semibold text-ink truncate">运行、直传与游戏库</span>
        </div>
        <span
          class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {lanDrop?.running
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : games.length > 0
              ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
              : 'bg-panel-alt border-border text-ink-muted'}"
        >
          {lanDrop?.running ? "直传运行中" : `${games.length} 款游戏`}
        </span>
      </div>
      <p class="text-[11px] text-ink-muted mt-1 truncate">
        1×–4× 速切 · 扫码直传 · TF 卡迁移 · 存档备份
      </p>
    </button>
  </div>

  <!-- ========================================================================
       STAGE ①: 前提与就绪体检
       ======================================================================== -->
  {#if activeStage === "prereq"}
    <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3.5 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <ClipboardCheck class="h-4 w-4 text-accent shrink-0" />
          <h3 class="text-sm font-semibold text-ink">阶段一 · 前提与就绪体检</h3>
        </div>
        <span class="text-[11px] text-ink-subtle">
          PSP 模拟免 BIOS、零 Proton，支持内置 SSD 与 MicroSD (TF 卡) 多库管理
        </span>
      </div>

      <!-- Compact 3-Tile Bento Row -->
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-3 min-w-0">
        <!-- Tile 1: Active Storage Directory & Free Space -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-2.5 min-w-0">
          <div class="space-y-2 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <HardDrive class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>当前导入目标与空间</span>
              </div>
              {#if activeRomLibrary}
                <span
                  class="rounded-md px-1.5 py-0.5 text-[10px] font-medium border shrink-0 {activeRomLibrary.free_bytes >= 2_000_000_000
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                >
                  余 {formatBytes(activeRomLibrary.free_bytes)}
                </span>
              {:else if hub}
                <span
                  class="rounded-md px-1.5 py-0.5 text-[10px] font-medium border shrink-0 {hub.free_bytes >= 2_000_000_000
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                >
                  余 {formatBytes(hub.free_bytes)}
                </span>
              {/if}
            </div>
            <p
              class="font-mono text-[11px] text-ink-muted truncate"
              title={activeRomLibrary?.path ?? hub?.active_roms_dir ?? "~/Games/PSP/roms/"}
            >
              {activeRomLibrary?.label ? `${activeRomLibrary.label} · ` : ""}{activeRomLibrary?.path ?? hub?.active_roms_dir ?? "~/Games/PSP/roms/"}
            </p>
            {#if (activeRomLibrary?.total_bytes ?? hub?.total_bytes ?? 0) > 0}
              <p class="text-[10px] text-ink-subtle font-mono tabular-nums">
                所在分区总容量 {formatBytes(activeRomLibrary?.total_bytes ?? hub?.total_bytes ?? 0)} · 已挂载 {mountedLibraries.length} 个存储库
              </p>
            {:else}
              <p class="text-[10px] text-ink-subtle">正在扫描存储目录剩余空间…</p>
            {/if}
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onclick={() => handleOpenFolder("active_roms")}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>打开当前目录</span>
            </button>
          </div>
        </div>

        <!-- Tile 2: Emulator Health & Golden Preset Status -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-2.5 min-w-0">
          <div class="space-y-2 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <Cpu class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>模拟器与预设状态</span>
              </div>
              <span
                class="rounded-md px-1.5 py-0.5 text-[10px] font-medium border shrink-0 {runtimeHealthMeta.badgeClass}"
              >
                {runtimeHealthMeta.label}
              </span>
            </div>

            <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
              <span class="inline-flex items-center gap-1 font-medium {runtimeHealthMeta.textClass}">
                {#if runtimeHealthy}
                  <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
                  <span>PPSSPP {hub?.runtime_version ?? "已就绪"}</span>
                {:else}
                  <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
                  <span>PPSSPP · {runtimeHealthMeta.label}</span>
                {/if}
              </span>
              {#if hub?.runtime_source && runtimeHealthy}
                <span class="text-[10px] text-ink-subtle">· {hub.runtime_source}</span>
              {/if}
            </div>

            <div class="flex flex-wrap items-center gap-1">
              {#if hub?.preset.golden_preset_applied}
                <span class="rounded border border-emerald-500/25 bg-emerald-500/10 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                  {backendShortLabel} {currentScale}×
                </span>
                <span class="rounded border border-border bg-panel px-1.5 py-0.5 text-[10px] text-ink-muted">
                  {hub.preset.language === "zh_CN" ? "简体中文" : hub.preset.language || "中文"}
                </span>
                {#if hub.preset.gamepad_l1_r1_fixed}
                  <span class="rounded border border-border bg-panel px-1.5 py-0.5 text-[10px] text-ink-muted">
                    L1/R1 已修
                  </span>
                {/if}
                {#if hub.preset.pause_hotkey_configured}
                  <span class="rounded border border-border bg-panel px-1.5 py-0.5 text-[10px] text-ink-muted">
                    L2 / L3+R3 暂停
                  </span>
                {/if}
              {:else}
                <span class="text-[11px] text-ink-subtle">
                  待写入 Steam Deck 黄金预设（中文化 + L1/R1 手柄修复）
                </span>
              {/if}
            </div>
          </div>
        </div>

        <!-- Tile 3: Game Library & Gaming Mode Entry -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-2.5 min-w-0">
          <div class="space-y-2 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <Gamepad2 class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>游戏库与游戏模式入口</span>
              </div>
              <span
                class="rounded-md px-1.5 py-0.5 text-[10px] font-medium border {hub?.console_shortcut
                  ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                  : 'bg-panel border-border text-ink-muted'}"
              >
                {hub?.console_shortcut ? "已入 Steam" : "待加入 Steam"}
              </span>
            </div>

            <p class="text-[11px] text-ink-muted">
              共识别 <strong class="text-ink font-mono">{games.length}</strong> 款 PSP 游戏镜像
              {#if hub?.console_shortcut}
                · 掌机入口 <span class="font-mono text-[10px] text-ink-subtle">AppID {hub.console_shortcut.appid_u32}</span>
              {/if}
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            {#if hub?.console_shortcut}
              <button
                type="button"
                onclick={() => (activeStage = "runtime")}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                <Play class="h-3 w-3" />
                <span>前往运行与游戏库</span>
              </button>
            {:else}
              <button
                type="button"
                onclick={() => (activeStage = "setup")}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                <span>前往第 3 步加入 Steam</span>
              </button>
            {/if}
          </div>
        </div>
      </div>

      <!-- Multi-Library / MicroSD Storage Bar in Stage ① -->
      {@render romLibraryBar()}

      <!-- Portable Storage Safety Callout -->
      <div
        class="rounded-xl border border-emerald-500/25 bg-emerald-500/8 p-3 flex flex-wrap items-start justify-between gap-2.5"
      >
        <div class="flex items-start gap-2.5 min-w-0 flex-1">
          <ShieldCheck class="h-4 w-4 text-ok shrink-0 mt-0.5" />
          <div class="min-w-0 space-y-0.5">
            <p class="text-xs font-semibold text-ink">
              独立便携存储结构：升级模拟器绝不丢存档、拔插 TF 卡不丢进度
            </p>
            <p class="text-[11px] text-ink-muted leading-relaxed">
              所有游戏存档（<code class="font-mono text-ink">SAVEDATA</code>）、即时存档与配置统一保存在内置 SSD 的
              <code class="font-mono text-ink">~/Games/PSP/memstick/</code>，大型游戏镜像可按需存放或无损迁移至 MicroSD 卡。
            </p>
          </div>
        </div>
        <button
          type="button"
          onclick={() => handleOpenFolder("root")}
          disabled={busyOpenFolder !== null}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer shrink-0 disabled:opacity-50"
        >
          <FolderOpen class="h-3.5 w-3.5 text-accent" />
          <span>打开 PSP 总目录</span>
        </button>
      </div>

      <!-- Stage 1 Footer CTA -->
      <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
        <span class="text-[11px] text-ink-muted">
          {#if pspReadyToPlay}
            PPSSPP 与 Steam Deck 黄金预设已全部就绪，可直接进入运行、多盘游戏库与存档备份。
          {:else}
            接下来按「安装本体 → 写入预设 → 放游戏入 Steam」3 步即可完成全部部署。
          {/if}
        </span>
        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            onclick={() => (activeStage = "setup")}
            class="{pspReadyToPlay ? 'ld-btn-ghost' : 'ld-btn-pri'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          >
            <span>下一步：进入「② 3 步上手」</span>
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
          {#if runtimeHealthy}
            <button
              type="button"
              onclick={() => (activeStage = "runtime")}
              class="{pspReadyToPlay ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
            >
              <span>直接进入「③ 运行与游戏库」</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>
      </div>
    </div>

  <!-- ========================================================================
       STAGE ②: 标准 3 步零踩坑上手
       ======================================================================== -->
  {:else if activeStage === "setup"}
    <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3.5 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <ListOrdered class="h-4 w-4 text-accent shrink-0" />
          <h3 class="text-sm font-semibold text-ink">阶段二 · 标准 3 步零踩坑上手</h3>
          {#if pspReadyToPlay}
            <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] font-medium text-ok">
              已完成部署
            </span>
          {/if}
        </div>
        <span class="text-[11px] text-ink-subtle">按 1 → 2 → 3 顺序操作，3 分钟即可在掌机大屏开玩</span>
      </div>

      <div class="grid grid-cols-1 xl:grid-cols-2 gap-3 min-w-0">
        <!-- STEP 1: 1-Click Install PPSSPP -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                  1
                </span>
                <h4 class="text-xs font-semibold text-ink truncate">
                  一键安装 PPSSPP 开源本体（国内镜像）
                </h4>
              </div>
              <span class="text-[10px] font-medium shrink-0 {runtimeHealthMeta.textClass}">
                {runtimeHealthy ? `已装 ${hub?.runtime_version ?? "就绪"}` : runtimeHealthMeta.label}
              </span>
            </div>

            <p class="text-[11px] text-ink-muted leading-relaxed">
              优先从 LinDeck GitCode 国内镜像高速拉取官方开源 Linux AppImage（自动校验 SHA-256 与 ELF64 文件头，自动禁用后台更新弹窗并绑定独立存储目录）。
            </p>

            {#if installProgress && (busyInstall || installProgress.stage === "done" || installProgress.stage === "error")}
              <div class="rounded-lg border border-border bg-panel p-2.5 space-y-1.5 text-[11px]">
                <div class="flex items-start justify-between gap-2 min-w-0">
                  <span
                    class="font-medium {installProgress.stage === 'error'
                      ? 'text-danger break-words leading-relaxed'
                      : installProgress.stage === 'done'
                        ? 'text-ok truncate'
                        : 'text-ink truncate'}"
                  >
                    {installProgress.message}
                  </span>
                  <span class="font-mono text-[10px] text-ink-muted shrink-0 tabular-nums">
                    {#if installProgress.total_parts > 1 && installProgress.stage === "downloading"}
                      分片 {installProgress.current_part}/{installProgress.total_parts} ·
                    {/if}
                    {installProgress.percent.toFixed(0)}%
                  </span>
                </div>
                {#if busyInstall || installProgress.stage === "done"}
                  <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                    <div
                      class="h-full rounded-full transition-all duration-300 {installProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
                      style={`width: ${Math.max(4, Math.min(100, installProgress.percent))}%`}
                    ></div>
                  </div>
                  {#if installProgress.total_bytes > 0}
                    <div class="flex items-center justify-between text-[10px] font-mono text-ink-subtle tabular-nums">
                      <span>{installProgress.source_label || "国内镜像"}</span>
                      <span>
                        {formatBytes(installProgress.downloaded_bytes)} / {formatBytes(installProgress.total_bytes)}
                      </span>
                    </div>
                  {/if}
                {/if}
              </div>
            {/if}
          </div>

          <div class="flex flex-wrap items-center gap-2">
            {#if runtimeHealth === "missing_exec_perm" || runtimeHealth === "missing_wrapper"}
              <button
                type="button"
                onclick={handleRepairRuntimePermissions}
                disabled={busyRepairRuntime}
                class="ld-btn-pri flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
              >
                <Wrench class="h-3.5 w-3.5" />
                <span>{busyRepairRuntime ? "修复中…" : "一键修复权限/脚本"}</span>
              </button>
            {/if}
            <button
              type="button"
              onclick={handleInstallRuntime}
              disabled={busyInstall}
              class="{runtimeHealthy || runtimeHealth === 'missing_exec_perm' || runtimeHealth === 'missing_wrapper'
                ? 'ld-btn-ghost'
                : 'ld-btn-pri'} flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
            >
              <Download class="h-3.5 w-3.5 {busyInstall ? 'animate-bounce' : ''}" />
              <span>
                {busyInstall
                  ? "正在从国内镜像安装 PPSSPP…"
                  : runtimeHealthy
                    ? `重新安装 / 升级 PPSSPP（当前 ${hub?.runtime_version ?? "已装"}）`
                    : runtimeHealth === "corrupted"
                      ? "重新下载安装 PPSSPP"
                      : "一键安装 PPSSPP 开源本体（约 58 MB）"}
              </span>
            </button>
          </div>
        </div>

        <!-- STEP 2: Apply Steam Deck Golden Preset (with 1× / 2× / 3× / 4×) -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                  2
                </span>
                <h4 class="text-xs font-semibold text-ink truncate">
                  一键写入 Steam Deck 黄金预设
                </h4>
              </div>
              <span
                class="text-[10px] font-medium shrink-0 {hub?.preset.golden_preset_applied
                  ? 'text-ok'
                  : 'text-accent'}"
              >
                {hub?.preset.golden_preset_applied ? "已生效" : "推荐必点"}
              </span>
            </div>

            <p class="text-[11px] text-ink-muted leading-relaxed">
              自动配置 <code class="font-mono text-ink">zh_CN</code> 简体中文、修复 Deck L1/R1 与
              <code class="font-mono text-ink">L2 / L3+R3</code> 暂停菜单，并保持缓冲渲染开启以正确显示《寂静岭：起源》手电筒光影。
            </p>

            <!-- Preset Controls -->
            <div class="space-y-2 pt-0.5">
              <!-- Resolution Selector (1× / 2× / 3× / 4× in clean 2×2 grid) -->
              <div class="space-y-1">
                <span class="text-[10px] font-medium text-ink-subtle">内部分辨率缩放</span>
                <div class="grid grid-cols-2 gap-1.5">
                  {#each [
                    { val: 1 as const, label: "1× 原生省电", sub: "480×272" },
                    { val: 2 as const, label: "2× 均衡续航", sub: "960×544" },
                    { val: 3 as const, label: "3× 掌机推荐", sub: "1440×816" },
                    { val: 4 as const, label: "4× 超清画质", sub: "1920×1088" },
                  ] as opt (opt.val)}
                    <button
                      type="button"
                      onclick={() => (draftResolution = opt.val)}
                      class="rounded-lg border px-2.5 py-1.5 text-left transition-colors cursor-pointer flex items-center justify-between gap-1.5 min-w-0 {draftResolution === opt.val
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      <span class="text-[11px] font-medium truncate">{opt.label}</span>
                      <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                        {opt.sub}
                      </span>
                    </button>
                  {/each}
                </div>
              </div>

              <!-- Backend + Confirm Button Row -->
              <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <div class="space-y-1">
                  <span class="text-[10px] font-medium text-ink-subtle">图形后端</span>
                  <div class="grid grid-cols-2 gap-1">
                    <button
                      type="button"
                      onclick={() => (draftBackend = "vulkan")}
                      class="rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors {draftBackend === 'vulkan'
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      Vulkan 推荐
                    </button>
                    <button
                      type="button"
                      onclick={() => (draftBackend = "opengl")}
                      class="rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors {draftBackend === 'opengl'
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      OpenGL 备用
                    </button>
                  </div>
                </div>

                <div class="space-y-1">
                  <span class="text-[10px] font-medium text-ink-subtle">PSP 确认键习惯</span>
                  <div class="grid grid-cols-2 gap-1">
                    <button
                      type="button"
                      onclick={() => (draftConfirmCross = true)}
                      class="rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors {draftConfirmCross
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      A 键确认 (X)
                    </button>
                    <button
                      type="button"
                      onclick={() => (draftConfirmCross = false)}
                      class="rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors {!draftConfirmCross
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      B 键确认 (O)
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </div>

          <button
            type="button"
            onclick={handleApplyGoldenPreset}
            disabled={busyPreset}
            class="{hub?.preset.golden_preset_applied ? 'ld-btn-ghost' : 'ld-btn-pri'} w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
          >
            <SlidersHorizontal class="h-3.5 w-3.5" />
            <span>
              {busyPreset
                ? "正在写入黄金预设…"
                : hub?.preset.golden_preset_applied
                  ? "按以上选项重新写入黄金预设"
                  : "一键写入 Steam Deck 黄金预设"}
            </span>
          </button>
        </div>

        <!-- STEP 3: Add User's Own Games & Register in Steam Gaming Mode -->
        <div class="ld-sub-tile p-3.5 xl:col-span-2 space-y-3 min-w-0">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                3
              </span>
              <h4 class="text-xs font-semibold text-ink">
                放入自备游戏镜像 &amp; 加入 Steam 游戏模式
              </h4>
            </div>
            <span class="text-[10px] text-ink-subtle">
              支持 .iso / .cso / .chd / .pbp 以及 .zip / .7z / .rar 自动解压
            </span>
          </div>

          <div class="grid grid-cols-1 lg:grid-cols-2 gap-3 min-w-0">
            <!-- Left: 3 Effortless Ways to Import Games -->
            <div class="rounded-xl border border-border bg-panel p-3 space-y-2.5 min-w-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="text-xs font-semibold text-ink">方式一：放入您的自备游戏镜像</span>
                <span class="font-mono text-[10px] text-ink-subtle">
                  目标：{activeRomLibrary?.label ?? "内置 SSD"} · 共 {games.length} 款
                </span>
              </div>
              <p class="text-[11px] text-ink-muted leading-snug">
                可直接选本机下载好的压缩包，或用手机连同一 Wi-Fi 扫码直传，LinDeck 会自动安全解压提取镜像到当前选中的存储库。
              </p>
              <div class="flex flex-wrap items-center gap-2 pt-0.5">
                <button
                  type="button"
                  onclick={handlePickAndImportGames}
                  disabled={busyImport}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <FolderPlus class="h-3.5 w-3.5" />
                  <span>{busyImport ? "正在导入并解压…" : "选择本地文件/压缩包"}</span>
                </button>
                <button
                  type="button"
                  onclick={openLanDropFromSetup}
                  disabled={busyLanDrop}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <QrCode class="h-3.5 w-3.5 text-accent" />
                  <span>开启局域网扫码直传</span>
                </button>
                <button
                  type="button"
                  onclick={() => handleOpenFolder("active_roms")}
                  disabled={busyOpenFolder !== null}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <FolderOpen class="h-3.5 w-3.5 text-accent" />
                  <span>打开当前目录</span>
                </button>
              </div>
            </div>

            <!-- Right: Register Console Shortcut in Steam Gaming Mode -->
            <div class="rounded-xl border border-border bg-panel p-3 flex flex-col justify-between gap-2.5 min-w-0">
              <div class="space-y-2">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs font-semibold text-ink">方式二：加入 Steam 游戏模式（掌机大屏）</span>
                  {#if hub?.console_shortcut}
                    <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                      已接入
                    </span>
                  {/if}
                </div>
                <p class="text-[11px] text-ink-muted leading-snug">
                  写入「PPSSPP · PSP 掌机模式」原生 Linux 快捷方式，切回游戏模式即可全程用手柄选游戏、存档、调画质。
                </p>
                <label class="inline-flex items-center gap-2 text-[11px] text-ink-muted cursor-pointer">
                  <input
                    type="checkbox"
                    bind:checked={restartSteam}
                    class="accent-accent rounded"
                  />
                  <span>写入后自动重启 Steam 立即生效</span>
                </label>
              </div>

              <button
                type="button"
                onclick={handleSyncConsoleShortcut}
                disabled={busySyncConsole || !runtimeHealthy}
                class="{hub?.console_shortcut ? 'ld-btn-ghost' : 'ld-btn-pri'} w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Gamepad2 class="h-3.5 w-3.5" />
                <span>
                  {busySyncConsole
                    ? "正在写入 Steam 快捷方式…"
                    : hub?.console_shortcut
                      ? "刷新 Steam 游戏模式入口（原生 Linux）"
                      : "加入 Steam 游戏模式（掌机大屏）"}
                </span>
              </button>
            </div>
          </div>

          <!-- Calm Compliance Notice -->
          <div class="flex items-start gap-2 rounded-lg bg-panel/70 border border-border/80 px-3 py-2 text-[11px] text-ink-subtle">
            <Info class="h-3.5 w-3.5 shrink-0 mt-0.5 text-ink-muted" />
            <span>
              说明：PPSSPP 为官方开源模拟器（GPLv2+），LinDeck 仅提供本地环境部署与管理工具，不提供任何游戏 ROM 下载源；请使用您个人合法备份的自备游戏镜像。
            </span>
          </div>
        </div>
      </div>

      <!-- Stage 2 Footer Navigation -->
      <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
        <button
          type="button"
          onclick={() => (activeStage = "prereq")}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          <span>返回「① 前提体检」</span>
        </button>
        <button
          type="button"
          onclick={() => (activeStage = "runtime")}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          <span>进入「③ 运行、直传与游戏库」</span>
          <ArrowRight class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

  <!-- ========================================================================
       STAGE ③: 运行管理、多盘游戏库、局域网扫码直传与存档备份
       ======================================================================== -->
  {:else}
    <div class="space-y-3.5 min-w-0">
      <!-- If PPSSPP not installed yet, show clean guidance banner -->
      {#if hub && runtimeHealth === "not_installed"}
        <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3.5 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <Info class="h-4 w-4 text-warn shrink-0 mt-0.5" />
            <div class="space-y-0.5 min-w-0">
              <p class="text-xs font-semibold text-ink">尚未安装 PPSSPP 模拟器本体</p>
              <p class="text-[11px] text-ink-muted">
                您可以先用下方扫码直传把游戏镜像传进 Deck 或 TF 卡，再前往「② 标准 3 步上手」一键装好 PPSSPP 并写入黄金预设。
              </p>
            </div>
          </div>
          <button
            type="button"
            onclick={() => (activeStage = "setup")}
            class="ld-btn-pri shrink-0 inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          >
            <span>前往「② 3 步上手」</span>
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
        </div>
      {/if}

      <!-- Quick Action Bar + Instant 1x/2x/3x/4x Resolution Switcher (Fix P1-3) -->
      <div class="rounded-xl border border-border bg-panel-alt/55 p-3.5 flex flex-wrap items-center justify-between gap-3 min-w-0">
        <div class="flex flex-wrap items-center gap-2 min-w-0">
          <button
            type="button"
            onclick={() => handleLaunchDesktop(null)}
            disabled={!runtimeHealthy || busyLaunchDesktop !== null}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Play class="h-3.5 w-3.5" />
            <span>
              {busyLaunchDesktop === "__console__" ? "启动中…" : "桌面立即启动 PPSSPP"}
            </span>
          </button>

          {#if hub?.console_shortcut}
            <button
              type="button"
              onclick={handleLaunchConsoleViaSteam}
              disabled={busyLaunchSteam || !runtimeHealthy}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Gamepad2 class="h-3.5 w-3.5 text-accent" />
              <span>{busyLaunchSteam ? "拉起中…" : "Steam 掌机启动"}</span>
            </button>
          {/if}

          <button
            type="button"
            onclick={() => handleOpenFolder("saves")}
            disabled={busyOpenFolder !== null}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
          >
            <Save class="h-3.5 w-3.5 text-accent" />
            <span>存档目录</span>
          </button>

          <button
            type="button"
            onclick={() => handleOpenFolder("states")}
            disabled={busyOpenFolder !== null}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
          >
            <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
            <span>即时存档</span>
          </button>
        </div>

        <!-- Instant 1× / 2× / 3× / 4× Resolution Switcher (ONLY edits internal resolution) -->
        <div
          class="flex items-center gap-2 shrink-0"
          title="仅切换内部分辨率，不覆盖语言、垂直同步、跳帧或手柄按键设置"
        >
          <span class="text-[11px] text-ink-subtle">渲染清晰度</span>
          <div class="ld-seg inline-flex items-center gap-0.5" role="group" aria-label="快捷切换渲染清晰度">
            {#each [
              { scale: 1 as const, text: "1×" },
              { scale: 2 as const, text: "2×" },
              { scale: 3 as const, text: "3×" },
              { scale: 4 as const, text: "4×" },
            ] as pill (pill.scale)}
              <button
                type="button"
                onclick={() => handleQuickSwitchScale(pill.scale)}
                disabled={busyQuickScale !== null}
                title={`${resolutionLabel(pill.scale)} · 仅修改内部分辨率，不覆盖语言、垂直同步、跳帧或手柄设置`}
                class="rounded-lg px-2.5 py-1 text-xs font-semibold font-mono cursor-pointer transition-colors disabled:opacity-50 {currentScale === pill.scale
                  ? 'ld-seg-active text-accent'
                  : 'text-ink-muted hover:text-ink'}"
              >
                {busyQuickScale === pill.scale ? "…" : pill.text}
              </button>
            {/each}
          </div>
        </div>
      </div>

      <!-- Multi-Library / MicroSD Storage Bar in Stage ③ (OLED #3) -->
      {@render romLibraryBar()}

      <!-- Pure-LAN Phone/PC QR Drop Card (OFF by default) -->
      <div
        bind:this={lanDropCardEl}
        class="rounded-xl border p-4 space-y-3 min-w-0 transition-colors {lanDrop?.running
          ? 'border-emerald-500/35 bg-emerald-500/[0.04]'
          : 'border-border bg-panel-alt/45'}"
      >
        <div class="flex flex-wrap items-center justify-between gap-2.5">
          <div class="flex items-center gap-2 min-w-0">
            <span
              class="inline-flex h-8 w-8 items-center justify-center rounded-xl shrink-0 border {lanDrop?.running
                ? 'bg-emerald-500/15 border-emerald-500/30 text-ok'
                : 'bg-accent-soft border-accent/25 text-accent'}"
            >
              <Smartphone class="h-4 w-4" />
            </span>
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <h3 class="text-xs sm:text-sm font-semibold text-ink">
                  局域网扫码直传（手机 / 电脑 → Steam Deck）
                </h3>
                <span
                  class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10px] font-medium {lanDrop?.running
                    ? 'bg-emerald-500/12 border-emerald-500/30 text-ok'
                    : 'bg-panel border-border text-ink-muted'}"
                >
                  <span
                    class="h-1.5 w-1.5 rounded-full {lanDrop?.running ? 'bg-ok animate-pulse' : 'bg-ink-subtle'}"
                  ></span>
                  <span>{lanDrop?.running ? "直传服务运行中 · 仅限局域网" : "默认关闭 · 按需开启"}</span>
                </span>
              </div>
              {#if !lanDrop?.running}
                <p class="text-[11px] text-ink-muted mt-0.5">
                  手机或电脑连同一 Wi-Fi，扫码即可传 <code class="font-mono text-ink">.iso/.cso/.chd</code> 或 <code class="font-mono text-ink">.zip/.7z/.rar</code> 自动解压到
                  <strong class="text-ink">{activeRomLibrary?.label ?? "内置 SSD"}</strong>。
                </p>
              {/if}
            </div>
          </div>

          <div class="shrink-0">
            {#if lanDrop?.running}
              <button
                type="button"
                onclick={handleStopLanDrop}
                disabled={busyLanDrop}
                class="rounded-xl border border-rose-500/40 bg-rose-500/12 hover:bg-rose-500/20 text-danger inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors disabled:opacity-50"
              >
                <CircleStop class="h-3.5 w-3.5" />
                <span>{busyLanDrop ? "正在停止…" : "停止直传服务"}</span>
              </button>
            {:else}
              <button
                type="button"
                onclick={() => handleStartLanDrop()}
                disabled={busyLanDrop}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <QrCode class="h-3.5 w-3.5" />
                <span>{busyLanDrop ? "正在启动…" : "开启扫码直传"}</span>
              </button>
            {/if}
          </div>
        </div>

        {#if lanDrop?.running}
          <div class="flex flex-col md:flex-row gap-4 items-start pt-1 min-w-0">
            <!-- Crisp High-Contrast Inline SVG QR Code (Pure Vector Path) -->
            <div class="shrink-0 space-y-1.5">
              <div
                class="h-44 w-44 rounded-xl bg-white p-2 border border-border shadow-sm flex items-center justify-center"
              >
                {#if lanDrop.qr_size > 0 && lanDrop.qr_svg_path}
                  <svg
                    viewBox={`0 0 ${lanDrop.qr_size} ${lanDrop.qr_size}`}
                    class="h-full w-full block"
                    shape-rendering="crispEdges"
                    role="img"
                    aria-label="PSP 局域网扫码直传二维码"
                  >
                    <rect width={lanDrop.qr_size} height={lanDrop.qr_size} fill="#ffffff" />
                    <path d={lanDrop.qr_svg_path} fill="#111318" />
                  </svg>
                {:else}
                  <span class="text-[11px] text-neutral-500">正在生成二维码…</span>
                {/if}
              </div>
              <p class="text-[10px] text-center text-ink-subtle">手机相机或浏览器扫码</p>
            </div>

            <!-- Right Column: URL, NIC Selector, Live Transfer & Uploads -->
            <div class="flex-1 min-w-0 w-full space-y-2.5">
              <!-- Copyable URL Row -->
              {#if lanDrop.url}
                <div class="rounded-xl border border-border bg-panel p-2.5 space-y-1.5 min-w-0">
                  <div class="flex items-center justify-between gap-2">
                    <span class="text-[10px] font-medium text-ink-subtle inline-flex items-center gap-1">
                      <Wifi class="h-3 w-3 text-ok" />
                      <span>电脑也可直接在浏览器打开以下局域网地址（带一次性安全口令）</span>
                    </span>
                    <button
                      type="button"
                      onclick={() => lanDrop?.url && copyText("lan-drop-url", lanDrop.url, "直传网址")}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer shrink-0"
                    >
                      {#if copiedKey === "lan-drop-url"}
                        <Check class="h-3 w-3 text-ok" />
                        <span class="text-ok">已复制</span>
                      {:else}
                        <Copy class="h-3 w-3" />
                        <span>复制链接</span>
                      {/if}
                    </button>
                  </div>
                  <p class="font-mono text-[11px] text-ink break-all select-all">
                    {lanDrop.url}
                  </p>
                </div>
              {/if}

              <!-- Multi-NIC / IP Selector Chips (only when >1 LAN IP) -->
              {#if lanDrop.available_ips.length > 1}
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-[10px] text-ink-subtle shrink-0">切换网卡：</span>
                  {#each lanDrop.available_ips as cand (cand.ip)}
                    <button
                      type="button"
                      onclick={() => handleSwitchLanDropIp(cand.ip)}
                      disabled={busySwitchIp !== null}
                      class="rounded-lg border px-2 py-1 text-[10px] font-mono cursor-pointer transition-colors disabled:opacity-50 {lanDrop.selected_ip === cand.ip
                        ? 'border-accent bg-accent-soft text-ink font-semibold'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      {cand.label || `${cand.iface} · ${cand.ip}`}
                    </button>
                  {/each}
                </div>
              {/if}

              <!-- Live Incoming Transfer Progress Bar -->
              {#if lanDrop.active_transfer}
                <div class="rounded-xl border border-accent/35 bg-accent-soft/40 p-2.5 space-y-1.5">
                  <div class="flex items-center justify-between gap-2 text-[11px] min-w-0">
                    <span class="inline-flex items-center gap-1.5 font-medium text-ink truncate">
                      <Upload class="h-3.5 w-3.5 text-accent animate-pulse shrink-0" />
                      <span class="truncate">正在接收：{lanDrop.active_transfer.file_name}</span>
                    </span>
                    <span class="font-mono text-[10px] text-accent font-semibold shrink-0 tabular-nums">
                      {formatBytes(lanDrop.active_transfer.speed_bps)}/s · {activeTransferPct.toFixed(0)}%
                    </span>
                  </div>
                  <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                    <div
                      class="h-full rounded-full bg-accent transition-all duration-200"
                      style={`width: ${Math.max(3, activeTransferPct)}%`}
                    ></div>
                  </div>
                  <div class="flex items-center justify-between text-[10px] font-mono text-ink-muted tabular-nums">
                    <span>
                      {formatBytes(lanDrop.active_transfer.received_bytes)} / {formatBytes(lanDrop.active_transfer.total_bytes)}
                    </span>
                    <span>流式写入中 · 零内存堆积</span>
                  </div>
                </div>
              {/if}

              <!-- Uploaded Counter & Target Dir -->
              <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] text-ink-muted min-w-0">
                <span class="truncate" title={lanDrop.target_dir}>
                  本次已接收 <strong class="font-mono text-ink">{lanDrop.uploaded_count}</strong> 个文件 · 存入
                  <code class="font-mono text-[10px] text-ink">{lanDrop.target_dir}</code>
                </span>
                <span class="text-[10px] text-ink-subtle shrink-0">关闭窗口或停止后自动释放端口</span>
              </div>

              {#if lanDrop.recent_uploads.length > 0}
                <div class="space-y-1">
                  {#each lanDrop.recent_uploads.slice(0, 4) as item (`${item.completed_at}-${item.file_name}`)}
                    <div
                      class="rounded-lg border border-border bg-panel px-2.5 py-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px] min-w-0"
                    >
                      <div class="flex items-center gap-1.5 min-w-0 truncate">
                        <CheckCircle2 class="h-3.5 w-3.5 text-ok shrink-0" />
                        <span class="font-mono text-ink truncate" title={item.file_name}>
                          {item.file_name}
                        </span>
                        {#if item.extracted}
                          <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.2 text-[9px] font-medium text-ok shrink-0">
                            已自动解压
                          </span>
                        {/if}
                      </div>
                      <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                        {formatBytes(item.size_bytes)}
                      </span>
                    </div>
                  {/each}
                </div>
              {/if}

              {#if lanDrop.last_error}
                <div class="rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-danger">
                  {lanDrop.last_error}
                </div>
              {/if}
            </div>
          </div>
        {/if}
      </div>

      <!-- Detected PSP Game Library -->
      <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <Disc3 class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">已识别的 PSP 游戏库</h3>
            <span class="rounded-full bg-panel border border-border px-2 py-0.5 font-mono text-[10px] text-ink-muted tabular-nums">
              {games.length} 款
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-1.5 shrink-0">
            <button
              type="button"
              onclick={handlePickAndImportGames}
              disabled={busyImport}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderPlus class="h-3.5 w-3.5 text-accent" />
              <span>{busyImport ? "导入中…" : "导入本地镜像/压缩包"}</span>
            </button>
            <button
              type="button"
              onclick={() => handleOpenFolder("active_roms")}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
              <span>打开当前目录</span>
            </button>
          </div>
        </div>

        <!-- Orphaned Shortcut Cleanup Retry Banner (Fix P2-8) -->
        {#if orphanedShortcutAlert}
          <div
            class="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2.5 min-w-0"
          >
            <div class="flex items-start gap-2 text-[11px] text-ink min-w-0 flex-1">
              <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              <div class="min-w-0 space-y-0.5">
                <p class="font-semibold text-ink">
                  「{orphanedShortcutAlert.gameTitle}」镜像已移入回收站，但 Steam 快捷方式清理未完成
                </p>
                <p class="text-ink-muted break-words">
                  {orphanedShortcutAlert.warning}
                  <span class="font-mono text-[10px] text-ink-subtle ml-1">
                    (AppID {orphanedShortcutAlert.appid})
                  </span>
                </p>
              </div>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onclick={handleRetryOrphanedCleanup}
                disabled={busyRetryCleanup}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <RotateCcw class="h-3 w-3" />
                <span>{busyRetryCleanup ? "清理中…" : "重新清理 Steam 快捷方式"}</span>
              </button>
              <button
                type="button"
                onclick={() => (orphanedShortcutAlert = null)}
                disabled={busyRetryCleanup}
                class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer disabled:opacity-50"
              >
                忽略
              </button>
            </div>
          </div>
        {/if}

        {#if games.length === 0}
          <div class="rounded-xl border border-dashed border-border bg-panel/50 p-6 text-center space-y-2.5">
            <p class="text-xs font-medium text-ink">当前已挂载的存储库中还没有检测到 PSP 游戏镜像</p>
            <p class="text-[11px] text-ink-muted max-w-md mx-auto leading-relaxed">
              点击上方「开启扫码直传」从手机/电脑直接传自备镜像，或点击「导入本地镜像/压缩包」导入
              <code class="font-mono text-ink">.iso / .cso / .chd / .pbp / .zip / .7z / .rar</code>。
            </p>
            <div class="flex flex-wrap items-center justify-center gap-2 pt-1">
              <button
                type="button"
                onclick={handlePickAndImportGames}
                disabled={busyImport}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <FolderPlus class="h-3.5 w-3.5" />
                <span>选择本地文件</span>
              </button>
              {#if !lanDrop?.running}
                <button
                  type="button"
                  onclick={() => handleStartLanDrop()}
                  disabled={busyLanDrop}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <QrCode class="h-3.5 w-3.5 text-accent" />
                  <span>开启扫码直传</span>
                </button>
              {/if}
            </div>
          </div>
        {:else}
          <div class="space-y-2 min-w-0">
            {#each games as game (game.path)}
              {@const libBadge = storageKindBadge(game.library_kind)}
              {@const migrateTargets = otherMountedLibrariesFor(game)}
              <div class="ld-sub-tile px-3.5 py-2.5 min-w-0">
                <div class="flex flex-wrap items-center justify-between gap-3 min-w-0">
                  <!-- Game Metadata -->
                  <div class="flex items-center gap-3 min-w-0 flex-1">
                    <span
                      class="inline-flex h-9 w-9 items-center justify-center rounded-xl bg-panel border border-border text-accent shrink-0"
                    >
                      <Disc3 class="h-4 w-4" />
                    </span>
                    <div class="min-w-0 space-y-0.5 flex-1">
                      <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                        <span class="text-xs sm:text-[13px] font-semibold text-ink truncate" title={game.title}>
                          {game.title}
                        </span>
                        {#if game.disc_id}
                          <span
                            class="rounded border border-border bg-panel px-1.5 py-0.2 font-mono text-[10px] text-ink-muted shrink-0"
                          >
                            {game.disc_id}
                          </span>
                        {/if}
                        <span
                          class="rounded border px-1.5 py-0.2 font-mono text-[10px] font-medium shrink-0 {formatBadgeClass(game.format)}"
                        >
                          {game.format.toUpperCase()}
                        </span>
                        <span
                          class="rounded border px-1.5 py-0.2 text-[10px] font-medium shrink-0 {libBadge.cls}"
                          title={game.library_label || game.path}
                        >
                          {libBadge.text}
                        </span>
                        <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                          {formatBytes(game.size_bytes)}
                        </span>
                        {#if game.steam_shortcut_appid !== null}
                          <span
                            class="inline-flex items-center gap-1 rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.2 text-[10px] font-medium text-ok shrink-0"
                          >
                            <Check class="h-2.5 w-2.5" />
                            <span>已在 Steam 首页</span>
                          </span>
                        {/if}
                      </div>
                      <p class="font-mono text-[10px] text-ink-subtle truncate" title={game.path}>
                        {game.file_name}
                        {#if game.library_label}
                          <span class="ml-1.5 text-ink-subtle/80">· {game.library_label}</span>
                        {/if}
                      </p>
                    </div>
                  </div>

                  <!-- Per-Game Actions -->
                  <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                    <button
                      type="button"
                      onclick={() => handleLaunchDesktop(game.path)}
                      disabled={!runtimeHealthy || busyLaunchDesktop !== null}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Play class="h-3 w-3" />
                      <span>{busyLaunchDesktop === game.path ? "启动中…" : "桌面试玩"}</span>
                    </button>

                    {#if game.steam_shortcut_appid === null}
                      <button
                        type="button"
                        onclick={() => handleAddGameShortcut(game)}
                        disabled={!runtimeHealthy || busyGameShortcutPath !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                      >
                        <Gamepad2 class="h-3 w-3 text-accent" />
                        <span>
                          {busyGameShortcutPath === game.path ? "写入中…" : "加入 Steam 首页"}
                        </span>
                      </button>
                    {:else}
                      <button
                        type="button"
                        onclick={() => handleRemoveGameShortcut(game)}
                        disabled={busyGameShortcutPath !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium text-ink-muted cursor-pointer disabled:opacity-50"
                      >
                        <span>
                          {busyGameShortcutPath === game.path ? "移除中…" : "移除 Steam 入口"}
                        </span>
                      </button>
                    {/if}

                    <!-- Inline Disk Migration Toggle (shown when >=2 mounted libraries) -->
                    {#if mountedLibraries.length >= 2 && migrateTargets.length > 0}
                      <button
                        type="button"
                        onclick={() => {
                          pendingDeletePath = null;
                          migratingPromptPath =
                            migratingPromptPath === game.path ? null : game.path;
                        }}
                        disabled={busyMigratePath !== null || busyDeletePath !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50 {migratingPromptPath === game.path
                          ? 'border-accent/60 text-accent'
                          : 'text-ink-muted hover:text-ink'}"
                        title="将该镜像无损迁移到内置盘、TF 卡或自定义目录（Steam 快捷方式将自动更新）"
                      >
                        <ArrowLeftRight class="h-3 w-3" />
                        <span>{busyMigratePath === game.path ? "迁移中…" : "迁移磁盘"}</span>
                      </button>
                    {/if}

                    <!-- Inline 2-Click Trash Confirmation -->
                    {#if pendingDeletePath === game.path}
                      <button
                        type="button"
                        onclick={() => handleConfirmDeleteGame(game)}
                        disabled={busyDeletePath !== null}
                        class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-[11px] font-semibold cursor-pointer disabled:opacity-50"
                      >
                        <Trash2 class="h-3 w-3" />
                        <span>{busyDeletePath === game.path ? "移除中…" : "确认移入回收站"}</span>
                      </button>
                      <button
                        type="button"
                        onclick={() => (pendingDeletePath = null)}
                        disabled={busyDeletePath !== null}
                        class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] font-medium text-ink-muted cursor-pointer disabled:opacity-50"
                      >
                        取消
                      </button>
                    {:else}
                      <button
                        type="button"
                        onclick={() => {
                          migratingPromptPath = null;
                          pendingDeletePath = game.path;
                        }}
                        disabled={busyDeletePath !== null || busyMigratePath !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                        title="安全移入系统回收站，可随时恢复"
                      >
                        <Trash2 class="h-3 w-3" />
                        <span>移入回收站</span>
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- Inline Migration Target Selector Bar -->
                {#if migratingPromptPath === game.path && migrateTargets.length > 0}
                  <div
                    class="mt-2.5 pt-2.5 border-t border-border/70 flex flex-wrap items-center justify-between gap-2 min-w-0"
                  >
                    <span class="text-[11px] text-ink-muted">
                      选择迁移目标（自动保留内置 SSD 存档{game.steam_shortcut_appid !== null ? "并更新 Steam 快捷方式" : ""}）：
                    </span>
                    <div class="flex flex-wrap items-center gap-1.5">
                      {#each migrateTargets as targetLib (targetLib.id)}
                        <button
                          type="button"
                          onclick={() => handleMigrateGame(game, targetLib)}
                          disabled={busyMigratePath !== null}
                          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                        >
                          <ArrowLeftRight class="h-3 w-3" />
                          <span>
                            {busyMigratePath === game.path && busyMigrateTargetDir === targetLib.path
                              ? `正在迁移至 ${targetLib.label}…`
                              : `迁移到 ${targetLib.label}（余 ${formatBytes(targetLib.free_bytes)}）`}
                          </span>
                        </button>
                      {/each}
                      <button
                        type="button"
                        onclick={() => (migratingPromptPath = null)}
                        disabled={busyMigratePath !== null}
                        class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer disabled:opacity-50"
                      >
                        取消
                      </button>
                    </div>
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <!-- ==================== Dedicated Saves & Savestates Backup/Restore Panel (OLED #1) ==================== -->
      <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3 min-w-0">
        <!-- Header & Summary Strip -->
        <div class="flex flex-wrap items-center justify-between gap-2.5 min-w-0">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Archive class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">存档与即时存档备份</h3>
            {#if savesOverview}
              <span class="rounded-full border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink-muted tabular-nums">
                SAVEDATA {savesOverview.saves.length} 槽位 · {formatBytes(savesOverview.savedata_bytes)}
              </span>
              <span class="rounded-full border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink-muted tabular-nums">
                .ppst {savesOverview.savestates.length} 个 · {formatBytes(savesOverview.states_bytes)}
              </span>
            {:else if loadingSaves}
              <span class="text-[10px] text-ink-subtle">正在扫描存档…</span>
            {/if}
          </div>

          <div class="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onclick={() => handleOpenFolder("backups")}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
              <span>备份目录</span>
            </button>
            <button
              type="button"
              onclick={() => (savesExpanded = !savesExpanded)}
              aria-expanded={savesExpanded}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer"
            >
              {#if savesExpanded}
                <ChevronUp class="h-3.5 w-3.5" />
                <span>收起</span>
              {:else}
                <ChevronDown class="h-3.5 w-3.5" />
                <span>展开明细</span>
              {/if}
            </button>
          </div>
        </div>

        <!-- Quick Backup / Export / Restore Action Row -->
        <div class="flex flex-wrap items-center justify-between gap-2 min-w-0">
          <div class="flex flex-wrap items-center gap-1.5 min-w-0">
            <button
              type="button"
              onclick={() => handleBackupSaves("all", null, "all")}
              disabled={busyBackupKey !== null}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <Archive class="h-3.5 w-3.5" />
              <span>{busyBackupKey === "all" ? "正在打包全部存档…" : "一键备份全部存档"}</span>
            </button>

            {#if mountedMicroSd}
              <button
                type="button"
                onclick={() =>
                  mountedMicroSd &&
                  handleBackupSaves("all", deriveMicroSdBackupDir(mountedMicroSd), "all:microsd")}
                disabled={busyBackupKey !== null}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                title={`备份到 ${deriveMicroSdBackupDir(mountedMicroSd)}`}
              >
                <HardDrive class="h-3.5 w-3.5 text-accent" />
                <span>
                  {busyBackupKey === "all:microsd" ? "正在导出到 TF 卡…" : "导出备份到 TF 卡"}
                </span>
              </button>
            {/if}

            <button
              type="button"
              onclick={handlePickBackupZipForRestore}
              disabled={busyPickRestore || busyRestorePath !== null}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <ArchiveRestore class="h-3.5 w-3.5 text-accent" />
              <span>{busyPickRestore ? "选择中…" : "选择 ZIP 恢复存档"}</span>
            </button>
          </div>

          <span class="text-[10px] text-ink-muted">
            恢复前自动创建安全快照，误操作可随时回退
          </span>
        </div>

        <!-- Inline 2-Click Confirmation for External Picked ZIP Restore -->
        {#if pendingExternalRestore}
          <div
            class="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2.5 min-w-0"
          >
            <div class="flex items-start gap-2 text-[11px] text-ink min-w-0 flex-1">
              <ArchiveRestore class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              <div class="min-w-0 space-y-0.5">
                <p class="font-semibold text-ink truncate" title={pendingExternalRestore.path}>
                  确认恢复外部存档包：{pendingExternalRestore.name}
                </p>
                <p class="text-ink-muted">
                  恢复操作会覆盖对应槽位；LinDeck 将在覆盖前自动生成一份当前存档的安全快照备份。
                </p>
              </div>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onclick={() =>
                  pendingExternalRestore &&
                  handleConfirmRestoreBackup(pendingExternalRestore.path)}
                disabled={busyRestorePath !== null}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <RotateCcw class="h-3 w-3" />
                <span>{busyRestorePath ? "正在恢复…" : "确认恢复存档"}</span>
              </button>
              <button
                type="button"
                onclick={() => (pendingExternalRestore = null)}
                disabled={busyRestorePath !== null}
                class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer disabled:opacity-50"
              >
                取消
              </button>
            </div>
          </div>
        {/if}

        <!-- Collapsible Tabbed Detail Lists -->
        {#if savesExpanded}
          <div class="space-y-2.5 pt-1 min-w-0">
            <!-- Sub-Tabs -->
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="ld-seg inline-flex items-center gap-0.5" role="tablist" aria-label="PSP 存档与备份分类">
                {#each [
                  {
                    id: "saves" as const,
                    label: `游戏存档 (${savesOverview?.saves.length ?? 0})`,
                  },
                  {
                    id: "states" as const,
                    label: `即时存档 (${savesOverview?.savestates.length ?? 0})`,
                  },
                  {
                    id: "backups" as const,
                    label: `历史备份 (${savesOverview?.backups.length ?? 0})`,
                  },
                ] as tab (tab.id)}
                  <button
                    type="button"
                    role="tab"
                    aria-selected={activeSaveTab === tab.id}
                    onclick={() => (activeSaveTab = tab.id)}
                    class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors {activeSaveTab === tab.id
                      ? 'ld-seg-active text-ink font-semibold'
                      : 'text-ink-muted hover:text-ink'}"
                  >
                    {tab.label}
                  </button>
                {/each}
              </div>

              <button
                type="button"
                onclick={() => refreshSaves(true)}
                disabled={loadingSaves}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium text-ink-muted cursor-pointer disabled:opacity-50"
              >
                <RefreshCw class="h-3 w-3 {loadingSaves ? 'animate-spin' : ''}" />
                <span>刷新存档</span>
              </button>
            </div>

            <!-- Tab 1: SAVEDATA Slots -->
            {#if activeSaveTab === "saves"}
              {#if !savesOverview || savesOverview.saves.length === 0}
                <div class="rounded-lg border border-dashed border-border bg-panel/45 px-4 py-5 text-center text-[11px] text-ink-muted">
                  暂无游戏存档（在 PSP 游戏内保存进度后，存档槽位会自动出现在此列表）。
                </div>
              {:else}
                <div class="space-y-1.5 min-w-0">
                  {#each savesOverview.saves as slot (slot.path)}
                    {@const slotKey = `slot:${slot.dir_name}`}
                    <div
                      class="ld-sub-tile px-3 py-2 flex flex-wrap items-center justify-between gap-2.5 min-w-0"
                    >
                      <div class="min-w-0 flex-1 space-y-0.5">
                        <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                          <span class="text-xs font-semibold text-ink truncate" title={slot.title}>
                            {slot.title || slot.dir_name}
                          </span>
                          {#if slot.disc_id}
                            <span class="rounded border border-border bg-panel px-1.5 py-0.2 font-mono text-[10px] text-ink-muted shrink-0">
                              {slot.disc_id}
                            </span>
                          {/if}
                          <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                            {formatBytes(slot.size_bytes)} · {slot.file_count} 文件
                          </span>
                        </div>
                        <p class="text-[10px] text-ink-subtle truncate" title={slot.path}>
                          {#if slot.subtitle}
                            <span>{slot.subtitle}</span>
                            <span class="mx-1">·</span>
                          {/if}
                          <span class="font-mono">{slot.dir_name}</span>
                          <span class="mx-1">·</span>
                          <span class="font-mono tabular-nums">{formatTimeShort(slot.modified_at)}</span>
                        </p>
                      </div>

                      <button
                        type="button"
                        onclick={() => handleBackupSaves(slotKey, null, slotKey)}
                        disabled={busyBackupKey !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer shrink-0 disabled:opacity-50"
                      >
                        <Archive class="h-3 w-3 text-accent" />
                        <span>{busyBackupKey === slotKey ? "备份中…" : "单游戏备份"}</span>
                      </button>
                    </div>
                  {/each}
                </div>
              {/if}

            <!-- Tab 2: PPSSPP_STATE .ppst Savestates -->
            {:else if activeSaveTab === "states"}
              {#if !savesOverview || savesOverview.savestates.length === 0}
                <div class="rounded-lg border border-dashed border-border bg-panel/45 px-4 py-5 text-center text-[11px] text-ink-muted">
                  暂无即时存档（游戏中按 L2 或 L3+R3 呼出 PPSSPP 菜单即可随时保存即时存档）。
                </div>
              {:else}
                <div class="space-y-1.5 min-w-0">
                  {#each savesOverview.savestates as st (st.path)}
                    <div
                      class="ld-sub-tile px-3 py-2 flex flex-wrap items-center justify-between gap-2.5 min-w-0"
                    >
                      <div class="min-w-0 flex-1 space-y-0.5">
                        <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                          <span class="font-mono text-xs font-medium text-ink truncate" title={st.file_name}>
                            {st.file_name}
                          </span>
                          {#if st.disc_id}
                            <span class="rounded border border-border bg-panel px-1.5 py-0.2 font-mono text-[10px] text-ink-muted shrink-0">
                              {st.disc_id}
                            </span>
                          {/if}
                          {#if st.slot !== null}
                            <span class="rounded border border-accent/30 bg-accent-soft px-1.5 py-0.2 font-mono text-[10px] font-medium text-accent shrink-0">
                              槽位 #{st.slot}
                            </span>
                          {/if}
                          <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                            {formatBytes(st.size_bytes)}
                          </span>
                        </div>
                        <p class="font-mono text-[10px] text-ink-subtle tabular-nums">
                          更新于 {formatTimeShort(st.modified_at)}
                        </p>
                      </div>

                      <!-- Inline 2-Click Delete Confirmation -->
                      <div class="flex items-center gap-1.5 shrink-0">
                        {#if pendingDeleteStatePath === st.path}
                          <button
                            type="button"
                            onclick={() => handleConfirmDeleteSavestate(st.path)}
                            disabled={busyDeleteStatePath !== null}
                            class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-[11px] font-semibold cursor-pointer disabled:opacity-50"
                          >
                            <Trash2 class="h-3 w-3" />
                            <span>{busyDeleteStatePath === st.path ? "移除中…" : "确认移入回收站"}</span>
                          </button>
                          <button
                            type="button"
                            onclick={() => (pendingDeleteStatePath = null)}
                            disabled={busyDeleteStatePath !== null}
                            class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer disabled:opacity-50"
                          >
                            取消
                          </button>
                        {:else}
                          <button
                            type="button"
                            onclick={() => (pendingDeleteStatePath = st.path)}
                            disabled={busyDeleteStatePath !== null}
                            class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                          >
                            <Trash2 class="h-3 w-3" />
                            <span>移入回收站</span>
                          </button>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}

            <!-- Tab 3: Recent ZIP Backups -->
            {:else}
              {#if !savesOverview || savesOverview.backups.length === 0}
                <div class="rounded-lg border border-dashed border-border bg-panel/45 px-4 py-5 text-center text-[11px] text-ink-muted">
                  暂无历史备份，点击上方「一键备份全部存档」即可立即打包归档。
                </div>
              {:else}
                <div class="space-y-1.5 min-w-0">
                  {#each savesOverview.backups as b (b.path)}
                    <div
                      class="ld-sub-tile px-3 py-2 flex flex-wrap items-center justify-between gap-2.5 min-w-0"
                    >
                      <div class="min-w-0 flex-1 space-y-0.5">
                        <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                          <span class="font-mono text-xs font-medium text-ink truncate" title={b.path}>
                            {b.file_name}
                          </span>
                          <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-[10px] text-ink-muted shrink-0">
                            {b.location_label}
                          </span>
                          <span class="rounded border border-emerald-500/25 bg-emerald-500/10 px-1.5 py-0.2 text-[10px] font-medium text-ok shrink-0">
                            {backupScopeLabel(b.scope)}
                          </span>
                          <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                            {formatBytes(b.size_bytes)}
                          </span>
                        </div>
                        <p class="font-mono text-[10px] text-ink-subtle tabular-nums">
                          创建于 {formatTimeShort(b.created_at)}
                        </p>
                      </div>

                      <!-- Inline 2-Click Restore Confirmation -->
                      <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                        {#if pendingRestorePath === b.path}
                          <span class="text-[10px] text-warn">恢复前将自动创建安全快照</span>
                          <button
                            type="button"
                            onclick={() => handleConfirmRestoreBackup(b.path)}
                            disabled={busyRestorePath !== null}
                            class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                          >
                            <RotateCcw class="h-3 w-3" />
                            <span>{busyRestorePath === b.path ? "恢复中…" : "确认恢复"}</span>
                          </button>
                          <button
                            type="button"
                            onclick={() => (pendingRestorePath = null)}
                            disabled={busyRestorePath !== null}
                            class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer disabled:opacity-50"
                          >
                            取消
                          </button>
                        {:else}
                          <button
                            type="button"
                            onclick={() => {
                              pendingExternalRestore = null;
                              pendingRestorePath = b.path;
                            }}
                            disabled={busyRestorePath !== null}
                            class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                          >
                            <ArchiveRestore class="h-3 w-3 text-accent" />
                            <span>恢复此备份</span>
                          </button>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
            {/if}
          </div>
        {/if}
      </div>

      <!-- Stage 3 Footer Quick Switch -->
      <div class="flex flex-wrap items-center justify-between gap-2 pt-1 text-[11px] text-ink-subtle">
        <span>提示：游戏中按 L2 或 L3+R3 可随时呼出 PPSSPP 中文菜单（即时存档 / 切分辨率 / 退出）。</span>
        <button
          type="button"
          onclick={() => (activeStage = "setup")}
          class="text-accent hover:underline cursor-pointer shrink-0"
        >
          修改黄金预设或重装本体 →
        </button>
      </div>
    </div>
  {/if}
</section>
