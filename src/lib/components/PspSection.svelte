<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import {
    AlertTriangle,
    ArrowLeft,
    ArrowRight,
    Check,
    CheckCircle2,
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
    QrCode,
    RefreshCw,
    Save,
    ShieldCheck,
    SlidersHorizontal,
    Smartphone,
    Trash2,
    Upload,
    Wifi,
  } from "lucide-svelte";
  import pspCover from "../../assets/games/psp-cover.svg";
  import {
    applyPspGoldenPreset,
    deletePspGameFile,
    getEmulatorInstallProgress,
    getPspLanDropStatus,
    importPspGameFiles,
    inspectPspHub,
    installPspRuntime,
    launchPspDesktop,
    openPspFolder,
    pickPspGameFiles,
    removePspSteamShortcut,
    startPspLanDrop,
    stopPspLanDrop,
    switchPspLanDropIp,
    syncPspSteamShortcut,
    type EmulatorInstallProgress,
    type LanDropStatus,
    type PspFolderKind,
    type PspGameEntry,
    type PspHubOverview,
  } from "../emulators_api";
  import { formatBytes } from "../format";
  import { launchManagedGame } from "../games_api";
  import { toast } from "../toast.svelte";

  type PspStageId = "prereq" | "setup" | "runtime";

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

  // Step 2 Preset Draft Controls
  let draftResolution = $state<1 | 2 | 4>(4);
  let draftBackend = $state<"vulkan" | "opengl">("vulkan");
  let draftConfirmCross = $state<boolean>(true);

  // Step 3 Steam Sync Option
  let restartSteam = $state<boolean>(true);

  // Runtime Install Progress
  let busyInstall = $state<boolean>(false);
  let installProgress = $state<EmulatorInstallProgress | null>(null);
  let installPollTimer: ReturnType<typeof setInterval> | null = null;
  let installRunToken = 0;

  // Pure-LAN QR Drop State (OFF by default)
  let lanDrop = $state<LanDropStatus | null>(null);
  let busyLanDrop = $state<boolean>(false);
  let busySwitchIp = $state<string | null>(null);
  let lanDropPollTimer: ReturnType<typeof setInterval> | null = null;
  let lanDropPollInFlight = false;
  let lastObservedUploads = 0;
  let lanDropCardEl = $state<HTMLElement | null>(null);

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

  let isBackendOpenGl = $derived<boolean>(
    (hub?.preset.graphics_backend ?? "").toUpperCase().includes("OPENGL"),
  );

  let backendShortLabel = $derived<string>(isBackendOpenGl ? "OpenGL" : "Vulkan");

  let currentScale = $derived<number>(hub?.preset.internal_resolution || draftResolution || 4);

  let prereqReady = $derived<boolean>(
    Boolean(hub?.runtime_installed && hub?.preset.golden_preset_applied),
  );

  let pspReadyToPlay = $derived<boolean>(
    Boolean(
      hub?.runtime_installed &&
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
        if (res === 1 || res === 2 || res === 4) {
          draftResolution = res;
        }
        draftBackend = data.preset.graphics_backend.toUpperCase().includes("OPENGL")
          ? "opengl"
          : "vulkan";
        presetDraftInitialized = true;
      }

      if (!stageInitialized) {
        const ready = Boolean(
          data.runtime_installed &&
            data.preset.golden_preset_applied &&
            data.console_shortcut &&
            !data.console_shortcut.has_stale_proton_mapping,
        );
        activeStage = ready ? "runtime" : "prereq";
        stageInitialized = true;
      }

      if (showToast) {
        toast.ok(
          `PSP 模拟器状态已刷新（${data.runtime_installed ? `PPSSPP ${data.runtime_version ?? "已装"}` : "未安装"} · ${data.games.length} 款游戏）`,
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
    void syncLanDropInitialState();
  });

  $effect(() => {
    const accountArg = selectedAccountId.trim() || null;
    if (hubLoadedOnce && accountArg !== lastLoadedAccountId) {
      untrack(() => {
        void refreshHub(false);
      });
    }
  });

  // ==================== Helpers & Actions ====================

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

  function resolutionLabel(scale: number): string {
    if (scale <= 1) return "1× 原生 (272p)";
    if (scale === 2) return "2× 均衡 (544p)";
    return "4× 超清 (1088p)";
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

    installPollTimer = setInterval(async () => {
      if (destroyed || token !== installRunToken || !busyInstall) return;
      try {
        const snap = await getEmulatorInstallProgress();
        if (destroyed || token !== installRunToken || !busyInstall) return;
        if (snap.active || snap.stage !== "idle") {
          installProgress = snap;
        }
      } catch {
        // Ignore transient poll errors
      }
    }, 500);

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

  async function handleQuickSwitchScale(scale: 1 | 2 | 4) {
    if (busyQuickScale !== null || busyPreset) return;
    busyQuickScale = scale;
    try {
      const res = await applyPspGoldenPreset({
        internal_resolution: scale,
        graphics_backend: isBackendOpenGl ? "opengl" : "vulkan",
        apply_controls: false,
      });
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
      const res = await importPspGameFiles(picked);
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
      toast.ok(res.message);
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

  async function handleStartLanDrop(preferredIp?: string | null) {
    if (busyLanDrop) return;
    busyLanDrop = true;
    try {
      const snap = await startPspLanDrop(preferredIp ?? null);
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
              <span>零 BIOS · 原生 Linux · 4× 超清</span>
            </span>
          </div>
          <p class="text-[11px] text-ink-muted mt-0.5">
            按「前提体检 → 3 步上手 → 运行、直传与游戏库」清晰分区，支持手机局域网免线传镜像与自动解压
          </p>
        </div>
      </div>
    </div>

    <div class="flex items-center gap-2 shrink-0">
      <button
        type="button"
        onclick={() => refreshHub(true)}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新状态</span>
      </button>
    </div>
  </div>

  <!-- Optional Warnings / Stale Proton Alert -->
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
        存储目录与空间 · 本体与黄金预设 · 游戏模式入口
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
        一键试玩与画质速切 · 局域网扫码直传 · PSP 游戏库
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
          PSP 模拟免 BIOS、零 Proton，只需几百 MB 即可畅玩经典掌机大作
        </span>
      </div>

      <!-- Compact 3-Tile Bento Row -->
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-3 min-w-0">
        <!-- Tile 1: Storage Directory & Free Space -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-2.5 min-w-0">
          <div class="space-y-2 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <HardDrive class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>存储目录与可用空间</span>
              </div>
              {#if hub}
                <span
                  class="rounded-md px-1.5 py-0.5 text-[10px] font-medium border {hub.free_bytes >= 2_000_000_000
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                >
                  余 {formatBytes(hub.free_bytes)}
                </span>
              {/if}
            </div>
            <p
              class="font-mono text-[11px] text-ink-muted truncate"
              title={hub?.roms_dir ?? "~/Games/PSP/roms/"}
            >
              ~/Games/PSP/roms/
            </p>
            {#if hub && hub.total_bytes > 0}
              <p class="text-[10px] text-ink-subtle font-mono tabular-nums">
                所在分区总容量 {formatBytes(hub.total_bytes)} · 单款 PSP 游戏约 0.5–1.5 GB
              </p>
            {:else}
              <p class="text-[10px] text-ink-subtle">正在扫描存储目录剩余空间…</p>
            {/if}
          </div>

          <div class="flex items-center gap-1.5">
            <button
              type="button"
              onclick={() => handleOpenFolder("roms")}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>打开目录</span>
            </button>
          </div>
        </div>

        <!-- Tile 2: Emulator & Golden Preset Status -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-2.5 min-w-0">
          <div class="space-y-2 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <Cpu class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>模拟器与预设状态</span>
              </div>
              <span
                class="rounded-md px-1.5 py-0.5 text-[10px] font-medium border bg-emerald-500/12 border-emerald-500/25 text-ok shrink-0"
              >
                免 BIOS
              </span>
            </div>

            <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
              <span
                class="inline-flex items-center gap-1 font-medium {hub?.runtime_installed
                  ? 'text-ok'
                  : 'text-warn'}"
              >
                {#if hub?.runtime_installed}
                  <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
                  <span>PPSSPP {hub.runtime_version ?? "已安装"}</span>
                {:else}
                  <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
                  <span>PPSSPP 未安装</span>
                {/if}
              </span>
              {#if hub?.runtime_source}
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
              已识别 <strong class="text-ink font-mono">{games.length}</strong> 款 PSP 游戏镜像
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

      <!-- Portable Storage Safety Callout -->
      <div
        class="rounded-xl border border-emerald-500/25 bg-emerald-500/8 p-3 flex flex-wrap items-start justify-between gap-2.5"
      >
        <div class="flex items-start gap-2.5 min-w-0 flex-1">
          <ShieldCheck class="h-4 w-4 text-ok shrink-0 mt-0.5" />
          <div class="min-w-0 space-y-0.5">
            <p class="text-xs font-semibold text-ink">
              独立便携存储结构：升级模拟器绝不丢存档、不改 Steam 手柄配置
            </p>
            <p class="text-[11px] text-ink-muted leading-relaxed">
              所有游戏镜像、存档（<code class="font-mono text-ink">SAVEDATA</code>）与即时存档统一存放在
              <code class="font-mono text-ink">~/Games/PSP/</code>，与 PPSSPP 程序完全分离，随时可直接打包备份。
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
            PPSSPP 与 Steam Deck 黄金预设已全部就绪，可直接进入运行与游戏库。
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
          {#if hub?.runtime_installed}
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
              <span
                class="text-[10px] font-medium shrink-0 {hub?.runtime_installed
                  ? 'text-ok'
                  : 'text-warn'}"
              >
                {hub?.runtime_installed ? `已装 ${hub.runtime_version ?? ""}` : "必装"}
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

          <button
            type="button"
            onclick={handleInstallRuntime}
            disabled={busyInstall}
            class="{hub?.runtime_installed ? 'ld-btn-ghost' : 'ld-btn-pri'} w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
          >
            <Download class="h-3.5 w-3.5 {busyInstall ? 'animate-bounce' : ''}" />
            <span>
              {busyInstall
                ? "正在从国内镜像安装 PPSSPP…"
                : hub?.runtime_installed
                  ? `重新安装 / 升级 PPSSPP（当前 ${hub.runtime_version ?? "已装"}）`
                  : "一键安装 PPSSPP 开源本体（约 58 MB）"}
            </span>
          </button>
        </div>

        <!-- STEP 2: Apply Steam Deck Golden Preset -->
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
              <!-- Resolution Selector -->
              <div class="space-y-1">
                <span class="text-[10px] font-medium text-ink-subtle">内部分辨率缩放</span>
                <div class="grid grid-cols-3 gap-1.5">
                  {#each [
                    { val: 1 as const, label: "1× 原生省电" },
                    { val: 2 as const, label: "2× 均衡" },
                    { val: 4 as const, label: "4× 超清推荐" },
                  ] as opt (opt.val)}
                    <button
                      type="button"
                      onclick={() => (draftResolution = opt.val)}
                      class="rounded-lg border px-2 py-1.5 text-[11px] font-medium transition-colors cursor-pointer {draftResolution === opt.val
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                    >
                      {opt.label}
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
              <div class="flex items-center justify-between gap-2">
                <span class="text-xs font-semibold text-ink">方式一：放入您的自备游戏镜像</span>
                <span class="font-mono text-[10px] text-ink-subtle">当前 {games.length} 款</span>
              </div>
              <p class="text-[11px] text-ink-muted leading-snug">
                可直接选本机下载好的压缩包，或用手机连同一 Wi-Fi 扫码直传，LinDeck 会自动安全解压提取镜像。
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
                  onclick={() => handleOpenFolder("roms")}
                  disabled={busyOpenFolder !== null}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <FolderOpen class="h-3.5 w-3.5 text-accent" />
                  <span>打开游戏目录</span>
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
                disabled={busySyncConsole || !hub?.runtime_installed}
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
       STAGE ③: 运行管理、局域网扫码直传与游戏库
       ======================================================================== -->
  {:else}
    <div class="space-y-3.5 min-w-0">
      <!-- If PPSSPP not installed yet, show clean guidance banner -->
      {#if hub && !hub.runtime_installed}
        <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3.5 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <Info class="h-4 w-4 text-warn shrink-0 mt-0.5" />
            <div class="space-y-0.5 min-w-0">
              <p class="text-xs font-semibold text-ink">尚未安装 PPSSPP 模拟器本体</p>
              <p class="text-[11px] text-ink-muted">
                您可以先用下方扫码直传把游戏镜像传进 Deck，再前往「② 标准 3 步上手」一键装好 PPSSPP 并写入黄金预设。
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

      <!-- Quick Action Bar + Instant 1x/2x/4x Switcher -->
      <div class="rounded-xl border border-border bg-panel-alt/55 p-3.5 flex flex-wrap items-center justify-between gap-3 min-w-0">
        <div class="flex flex-wrap items-center gap-2 min-w-0">
          <button
            type="button"
            onclick={() => handleLaunchDesktop(null)}
            disabled={!hub?.runtime_installed || busyLaunchDesktop !== null}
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
              disabled={busyLaunchSteam}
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
            <span>打开存档目录 (SAVEDATA)</span>
          </button>

          <button
            type="button"
            onclick={() => handleOpenFolder("states")}
            disabled={busyOpenFolder !== null}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
          >
            <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
            <span>打开即时存档</span>
          </button>
        </div>

        <!-- Instant 1x / 2x / 4x Quality Pills -->
        <div class="flex items-center gap-2 shrink-0">
          <span class="text-[11px] text-ink-subtle">渲染清晰度</span>
          <div class="ld-seg inline-flex items-center gap-0.5" role="group" aria-label="快捷切换渲染清晰度">
            {#each [
              { scale: 1 as const, text: "1×" },
              { scale: 2 as const, text: "2×" },
              { scale: 4 as const, text: "4×" },
            ] as pill (pill.scale)}
              <button
                type="button"
                onclick={() => handleQuickSwitchScale(pill.scale)}
                disabled={busyQuickScale !== null}
                title={resolutionLabel(pill.scale)}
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
                  手机或电脑连同一个 Wi-Fi，扫码即可把 <code class="font-mono text-ink">.iso/.cso/.chd</code> 或 <code class="font-mono text-ink">.zip/.7z/.rar</code> 直接传进 Deck 并自动解压，免 U 盘免配对。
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

              <!-- Uploaded Counter & Recent Uploads -->
              <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] text-ink-muted">
                <span>
                  本次已接收 <strong class="font-mono text-ink">{lanDrop.uploaded_count}</strong> 个文件 · 自动存入
                  <code class="font-mono text-[10px] text-ink">~/Games/PSP/roms/</code>
                </span>
                <span class="text-[10px] text-ink-subtle">关闭窗口或点停止按钮后自动释放端口</span>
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
              onclick={() => handleOpenFolder("roms")}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
              <span>打开 roms 目录</span>
            </button>
          </div>
        </div>

        {#if games.length === 0}
          <div class="rounded-xl border border-dashed border-border bg-panel/50 p-6 text-center space-y-2.5">
            <p class="text-xs font-medium text-ink">~/Games/PSP/roms/ 中还没有检测到游戏镜像</p>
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
              <div
                class="ld-sub-tile px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3 min-w-0"
              >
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
                    </p>
                  </div>
                </div>

                <!-- Per-Game Actions -->
                <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onclick={() => handleLaunchDesktop(game.path)}
                    disabled={!hub?.runtime_installed || busyLaunchDesktop !== null}
                    class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Play class="h-3 w-3" />
                    <span>{busyLaunchDesktop === game.path ? "启动中…" : "桌面试玩"}</span>
                  </button>

                  {#if game.steam_shortcut_appid === null}
                    <button
                      type="button"
                      onclick={() => handleAddGameShortcut(game)}
                      disabled={!hub?.runtime_installed || busyGameShortcutPath !== null}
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
                      onclick={() => (pendingDeletePath = game.path)}
                      disabled={busyDeletePath !== null}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                      title="安全移入系统回收站，可随时恢复"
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
