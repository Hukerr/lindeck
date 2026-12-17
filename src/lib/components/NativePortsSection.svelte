<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    AlertTriangle,
    Archive,
    ArrowLeft,
    ArrowRight,
    Check,
    CheckCircle2,
    Cpu,
    Download,
    FileCheck2,
    FolderOpen,
    Gamepad2,
    HardDrive,
    Image,
    Play,
    RefreshCw,
    ShieldCheck,
    SlidersHorizontal,
    Sparkles,
    Trash2,
    Upload,
    Wrench,
    X,
  } from "lucide-svelte";
  import devilutionxCover from "../../assets/games/devilutionx-diablo-cover.svg";
  import sohOotCover from "../../assets/games/soh-oot-cover.svg";
  import { formatBytes, formatTimeShort } from "../format";
  import { launchManagedGame } from "../games_api";
  import {
    applyNativePortPreset,
    backupNativePortSaves,
    cancelNativePortInstall,
    getNativePortInstallProgress,
    importNativePortAssets,
    inspectNativePortsHub,
    launchNativePortDesktop,
    openNativePortFolder,
    pickNativePortAssetFiles,
    removeNativePortSteamShortcut,
    repairNativePortRuntime,
    startNativePortInstall,
    syncNativePortSteamShortcut,
    type NativePortId,
    type NativePortInstallProgress,
    type NativePortRomCheck,
    type NativePortStatus,
    type NativePortsHubOverview,
  } from "../native_ports_api";
  import { toast } from "../toast.svelte";

  interface Props {
    selectedAccountId?: string;
    initialPortId?: NativePortId | null;
    onSelectPort?: (portId: NativePortId | null) => void;
    onHubChanged?: () => void;
    onOpenShortcutsTab?: () => void;
  }

  let {
    selectedAccountId = "",
    initialPortId = null,
    onSelectPort,
    onHubChanged,
    onOpenShortcutsTab,
  }: Props = $props();

  const BTN_DANGER_SOFT =
    "inline-flex items-center justify-center gap-1.5 rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-danger hover:bg-rose-500/18 transition-colors cursor-pointer disabled:opacity-50";

  interface PortCardMeta {
    cover: string;
    badgeLabel: string;
    badgeDotClass: string;
    chips: string[];
    sizeHint: string;
    summary: string;
  }

  const PORT_META: Record<string, PortCardMeta> = {
    "soh-oot": {
      cover: sohOotCover,
      badgeLabel: "开源原生 Linux · 支持简中",
      badgeDotClass: "bg-emerald-400",
      chips: ["60/90 帧解锁", "16:10 宽屏", "自由右摇杆视角", "神游简中 + 高清字体"],
      sizeHint: "约 55 MB 外壳与中文包",
      summary:
        "旧版 N64 神作直接升级为原生 Linux 高帧宽屏版！自动拉取 Shipwright-CN 简体中文外壳与高清字体，导入你自己的原版 ROM 自动校验 SHA-1，比模拟器省电一半。",
    },
    "devilutionx-diablo": {
      cover: devilutionxCover,
      badgeLabel: "开源原生 Linux · 含免费试玩",
      badgeDotClass: "bg-amber-400",
      chips: ["原生手柄操控", "宽屏 + 简体中文", "支持地狱火 DLC", "暴雪免费试玩版"],
      sizeHint: "约 73 MB 外壳与中文字库",
      summary:
        "经典暗黑 1 彻底改造成现代掌机原生游戏：摇杆走位、手柄快捷键、自动补齐 fonts.mpq 中文字库；暂时没有完整版也可一键下载官方免费试玩版立刻上手！",
    },
  };

  const UPCOMING_NATIVE_PORTS = [
    {
      id: "sdlpal",
      title: "《仙剑奇侠传 98》 · SDLPal",
      tag: "国产经典 · 原生手柄",
      summary: "全开源 C/SDL2 原生引擎，导入原版数据即可在 Steam Deck 无乱码丝滑用手柄重温经典。",
    },
    {
      id: "openmw",
      title: "《上古卷轴 III：晨风》 · OpenMW",
      tag: "开放世界 · 原生 Linux",
      summary: "现代开源重制引擎天花板，自动识别已购 Steam 晨风素材并支持高清画面与 Mod。",
    },
    {
      id: "2s2h",
      title: "《姆吉拉的假面》 · 2 Ship 2 Harkinian",
      tag: "塞尔达续作 · 原生高帧",
      summary: "与《时之笛》同源的 HarbourMasters 原生引擎，延续 16:10 宽屏、高刷与现代视角体验。",
    },
  ];

  // ==================== Core State ====================

  let hub = $state<NativePortsHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let selectedPortId = $state<NativePortId | null>(null);
  let hubReqSeq = 0;
  let destroyed = false;

  // Install / Download Progress State
  let progress = $state<NativePortInstallProgress | null>(null);
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let pollInFlight = false;
  let busyStartInstall = $state<boolean>(false);
  let busyCancelInstall = $state<boolean>(false);

  // Per-port options
  let sohVariant = $state<"cn" | "upstream">("cn");
  let sohIncludeHdMods = $state<boolean>(true);
  let diabloIncludeFonts = $state<boolean>(true);
  let restartSteamOnSync = $state<boolean>(true);

  // Action busy flags
  let busyImport = $state<boolean>(false);
  let busyPreset = $state<boolean>(false);
  let busySyncSteam = $state<boolean>(false);
  let busyRemoveSteam = $state<boolean>(false);
  let confirmRemoveSteam = $state<boolean>(false);
  let busyLaunchDesktop = $state<boolean>(false);
  let busyLaunchSteam = $state<boolean>(false);
  let busyRepair = $state<boolean>(false);
  let busyBackup = $state<boolean>(false);
  let busyOpenFolder = $state<string | null>(null);
  let lastRomCheck = $state<NativePortRomCheck | null>(null);
  let lastRomError = $state<string | null>(null);

  // ==================== Derived ====================

  let selectedPort = $derived<NativePortStatus | null>(
    selectedPortId
      ? (hub?.ports.find((p) => p.port_id === selectedPortId) ?? null)
      : null,
  );

  let isInstallActive = $derived<boolean>(Boolean(progress?.active));
  const steamAccount = $derived(hub?.steam_accounts.find(
    (account) => account.account_id === hub?.active_account_id &&
      (selectedAccountId ? account.account_id === selectedAccountId : hub?.steam_accounts.length === 1),
  ));
  const steamActionsDisabled = $derived(loading || !steamAccount || busySyncSteam || busyRemoveSteam);

  let installedCount = $derived<number>(
    (hub?.ports ?? []).filter((p) => p.runtime_installed).length,
  );

  let readyCount = $derived<number>(
    (hub?.ports ?? []).filter((p) => p.ready_to_play).length,
  );

  // ==================== Lifecycle & Polling ====================

  async function refreshHub(showToast = false) {
    const seq = ++hubReqSeq;
    loading = true;
    try {
      const data = await inspectNativePortsHub(selectedAccountId || null);
      if (destroyed || seq !== hubReqSeq) return;
      if (hub?.active_account_id !== data.active_account_id) confirmRemoveSteam = false;
      hub = data;
      const soh = data.ports.find((p) => p.port_id === "soh-oot");
      if (soh?.runtime_installed && (soh.runtime_variant === "cn" || soh.runtime_variant === "upstream")) {
        sohVariant = soh.runtime_variant;
      }
      if (showToast) {
        toast.ok("经典原生移植状态已刷新");
      }
    } catch (e) {
      if (destroyed || seq !== hubReqSeq) return;
      toast.error(`刷新经典原生移植状态失败：${String(e)}`);
    } finally {
      if (!destroyed && seq === hubReqSeq) {
        loading = false;
      }
    }
  }

  function stopInstallPolling() {
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  function startInstallPolling() {
    stopInstallPolling();
    pollTimer = setInterval(async () => {
      if (destroyed || pollInFlight) return;
      pollInFlight = true;
      try {
        const snap = await getNativePortInstallProgress();
        if (destroyed) return;
        progress = snap;
        if (!snap.active) {
          stopInstallPolling();
          if (snap.stage === "done") {
            toast.ok(snap.message || "安装完成");
            await refreshHub(false);
            onHubChanged?.();
          } else if (snap.stage === "error") {
            toast.error(snap.error || snap.message || "安装失败");
          } else if (snap.stage === "cancelled") {
            toast.info("已取消下载任务");
          }
        }
      } catch {
        // Ignore transient poll error
      } finally {
        pollInFlight = false;
      }
    }, 350);
  }

  onMount(async () => {
    if (initialPortId) {
      selectedPortId = initialPortId;
    }
    try {
      const cur = await getNativePortInstallProgress();
      if (!destroyed && cur.active) {
        progress = cur;
        startInstallPolling();
      }
    } catch {
      // Ignore
    }
  });

  onDestroy(() => {
    destroyed = true;
    stopInstallPolling();
  });

  // Sync external initialPortId jumps (e.g. from Managed Shortcuts tab or re-clicking tab)
  $effect(() => {
    selectedPortId = initialPortId ?? null;
    confirmRemoveSteam = false;
  });

  $effect(() => {
    // Refresh on mount and whenever the parent switches Steam accounts.
    void selectedAccountId;
    confirmRemoveSteam = false;
    void refreshHub(false);
  });

  // ==================== Helpers ====================

  function statusPillMeta(port: NativePortStatus): { pillClass: string; footerOk: boolean } {
    switch (port.readiness_tier) {
      case "ready":
        return {
          pillClass: "bg-emerald-500/85 text-black border-emerald-300/60",
          footerOk: true,
        };
      case "demo_ready":
        return {
          pillClass: "bg-sky-500/85 text-white border-sky-300/50",
          footerOk: true,
        };
      case "needs_repair":
        return {
          pillClass: "bg-rose-500/85 text-white border-rose-300/60",
          footerOk: false,
        };
      case "needs_assets":
        return {
          pillClass: "bg-amber-500/85 text-black border-amber-300/60",
          footerOk: false,
        };
      default:
        return {
          pillClass: "bg-black/65 text-white/90 border-white/20",
          footerOk: false,
        };
    }
  }

  // ==================== Actions ====================

  async function handleStartInstall(opts: {
    portId: string;
    variant?: "cn" | "upstream";
    includeExtras: boolean;
    downloadDemo: boolean;
    extrasOnly: boolean;
  }) {
    if (busyStartInstall || isInstallActive || busyImport) return;
    busyStartInstall = true;
    try {
      const snap = await startNativePortInstall({
        port_id: opts.portId,
        variant: opts.variant ?? null,
        include_extras: opts.includeExtras,
        download_demo: opts.downloadDemo,
        extras_only: opts.extrasOnly,
      });
      progress = snap;
      if (snap.active) {
        toast.info("已开始通过国内镜像下载并校验...");
        startInstallPolling();
      } else if (snap.stage === "done") {
        toast.ok(snap.message || "已完成安装");
        await refreshHub(false);
        onHubChanged?.();
      }
    } catch (e) {
      toast.error(`启动安装失败：${String(e)}`);
    } finally {
      busyStartInstall = false;
    }
  }

  async function handleCancelInstall() {
    if (busyCancelInstall) return;
    busyCancelInstall = true;
    try {
      await cancelNativePortInstall();
      toast.info("正在取消下载...");
    } catch (e) {
      toast.error(`取消失败：${String(e)}`);
    } finally {
      busyCancelInstall = false;
    }
  }

  async function handlePickAndImport(port: NativePortStatus) {
    if (busyImport || isInstallActive || busyStartInstall) return;
    busyImport = true;
    lastRomCheck = null;
    lastRomError = null;
    try {
      const paths = await pickNativePortAssetFiles(port.port_id);
      if (!paths || paths.length === 0) return;
      const res = await importNativePortAssets(port.port_id, paths);
      if (res.rom_check) {
        lastRomCheck = res.rom_check;
      }
      toast.ok(res.message);
      if (res.skipped_files.length) toast.warn(`已跳过 ${res.skipped_files.join("、")}`);
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      const msg = String(e);
      lastRomError = msg;
      toast.error(`导入素材失败：${msg}`);
    } finally {
      busyImport = false;
    }
  }

  async function handleApplyPreset(port: NativePortStatus) {
    if (busyPreset) return;
    busyPreset = true;
    try {
      const res = await applyNativePortPreset(port.port_id);
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`写入掌机预设失败：${String(e)}`);
    } finally {
      busyPreset = false;
    }
  }

  async function handleSyncSteam(port: NativePortStatus) {
    if (steamActionsDisabled || !steamAccount) return;
    busySyncSteam = true;
    confirmRemoveSteam = false;
    try {
      const acc = steamAccount.account_id;
      const res = await syncNativePortSteamShortcut(port.port_id, acc, restartSteamOnSync);
      toast.ok(res.message);
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`写入 Steam 游戏模式失败：${String(e)}`);
    } finally {
      busySyncSteam = false;
    }
  }

  async function handleRemoveSteam(port: NativePortStatus) {
    if (steamActionsDisabled || !steamAccount || !confirmRemoveSteam) return;
    busyRemoveSteam = true;
    try {
      const acc = steamAccount.account_id;
      const res = await removeNativePortSteamShortcut(port.port_id, acc, restartSteamOnSync);
      toast.ok(res.message);
      confirmRemoveSteam = false;
      await refreshHub(false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`移除快捷方式失败：${String(e)}`);
    } finally {
      busyRemoveSteam = false;
    }
  }

  async function handleLaunchDesktop(port: NativePortStatus) {
    if (busyLaunchDesktop) return;
    busyLaunchDesktop = true;
    try {
      const res = await launchNativePortDesktop(port.port_id);
      toast.ok(res.message);
    } catch (e) {
      toast.error(`桌面启动失败：${String(e)}`);
    } finally {
      busyLaunchDesktop = false;
    }
  }

  async function handleLaunchViaSteam(port: NativePortStatus) {
    if (!port.steam_shortcut_appid || busyLaunchSteam || steamActionsDisabled) return;
    busyLaunchSteam = true;
    try {
      const res = await launchManagedGame(port.steam_shortcut_appid);
      toast.ok(res.message);
    } catch (e) {
      toast.error(`通过 Steam 启动失败：${String(e)}`);
    } finally {
      busyLaunchSteam = false;
    }
  }

  async function handleRepair(port: NativePortStatus) {
    if (busyRepair) return;
    busyRepair = true;
    try {
      const res = await repairNativePortRuntime(port.port_id);
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`修复外壳失败：${String(e)}`);
    } finally {
      busyRepair = false;
    }
  }

  async function handleBackupSaves(port: NativePortStatus) {
    if (busyBackup) return;
    busyBackup = true;
    try {
      const res = await backupNativePortSaves(port.port_id);
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`备份存档失败：${String(e)}`);
    } finally {
      busyBackup = false;
    }
  }

  async function handleOpenFolder(port: NativePortStatus, kind: string) {
    if (busyOpenFolder) return;
    busyOpenFolder = kind;
    try {
      const path = await openNativePortFolder(port.port_id, kind);
      toast.info(`已打开目录：${path}`);
    } catch (e) {
      toast.error(`打开目录失败：${String(e)}`);
    } finally {
      busyOpenFolder = null;
    }
  }
</script>

<div class="space-y-4 min-w-0">
  {#if selectedPort === null}
    <!-- ==================== Gallery View ==================== -->
    <div class="ld-sub-tile px-4 py-2.5 flex flex-wrap items-center justify-between gap-3 text-xs">
      <div class="flex flex-wrap items-center gap-x-4 gap-y-1 min-w-0">
        <span class="inline-flex items-center gap-1.5">
          <Cpu class="h-3.5 w-3.5 {installedCount > 0 ? 'text-ok' : 'text-accent'}" />
          <span class="text-ink-muted">已装开源外壳：</span>
          <span class="font-mono font-semibold text-ink tabular-nums">
            {installedCount} / {hub?.ports.length ?? 2}
          </span>
        </span>

        <span class="inline-flex items-center gap-1.5">
          <CheckCircle2 class="h-3.5 w-3.5 {readyCount > 0 ? 'text-ok' : 'text-ink-subtle'}" />
          <span class="text-ink-muted">可立即畅玩：</span>
          <span class="font-mono font-semibold {readyCount > 0 ? 'text-ok' : 'text-ink'} tabular-nums">
            {readyCount} 款
          </span>
        </span>

        <span class="inline-flex items-center gap-1.5 text-ink-muted">
          <ShieldCheck class="h-3.5 w-3.5 text-ok shrink-0" />
          <span>纯开源 Linux 外壳 · 零 Proton · 仅导入玩家自备素材</span>
        </span>
      </div>

      <div class="flex items-center gap-2 shrink-0">
        {#if hub && hub.free_bytes > 0}
          <span class="inline-flex items-center gap-1.5 text-ink-muted">
            <HardDrive class="h-3.5 w-3.5 text-accent" />
            <span class="font-mono font-medium text-ink tabular-nums">
              {formatBytes(hub.free_bytes)} 可用
            </span>
          </span>
        {/if}
        <button
          type="button"
          onclick={() => refreshHub(true)}
          disabled={loading}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
          <span>刷新</span>
        </button>
      </div>
    </div>

    <div class="space-y-2.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Sparkles class="h-4 w-4 text-accent" />
          <h2 class="text-sm font-semibold text-ink">经典原生 Linux 移植库</h2>
          <span class="text-xs text-ink-subtle">
            点卡片进入 3 步零踩坑向导：自动下外壳与中文包 → 校验导入素材 → 一键写封面入库游戏模式
          </span>
        </div>
      </div>

      <div class="grid grid-cols-1 md:grid-cols-2 gap-4 min-w-0">
        {#each hub?.ports ?? [] as port (port.port_id)}
          {@const meta = PORT_META[port.port_id]}
          {@const pill = statusPillMeta(port)}
          <button
            type="button"
            onclick={() => {
              const pid = port.port_id as NativePortId;
              selectedPortId = pid;
              onSelectPort?.(pid);
              lastRomCheck = null;
              lastRomError = null;
              confirmRemoveSteam = false;
            }}
            class="group text-left ld-glass-card overflow-hidden flex flex-col min-w-0 transition-all duration-200 hover:-translate-y-0.5 hover:border-accent/50 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent cursor-pointer"
          >
            <div class="relative aspect-[16/9] w-full overflow-hidden bg-black/50 shrink-0">
              {#if meta?.cover}
                <img
                  src={meta.cover}
                  alt={`${port.title} 原生 Linux 封面`}
                  class="h-full w-full object-cover object-center transition-transform duration-500 ease-out group-hover:scale-[1.03]"
                />
              {/if}
              <div
                class="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/88 via-black/25 to-black/20"
              ></div>

              <div class="absolute top-2.5 inset-x-2.5 flex flex-wrap items-center justify-between gap-1.5">
                <span
                  class="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-black/65 backdrop-blur-md px-2.5 py-0.5 text-xs font-medium text-white"
                >
                  <span class="h-1.5 w-1.5 rounded-full {meta?.badgeDotClass ?? 'bg-emerald-400'}"></span>
                  <span>{meta?.badgeLabel ?? "原生 Linux"}</span>
                </span>

                <span
                  class="inline-flex items-center rounded-full border backdrop-blur-md px-2.5 py-0.5 text-xs font-semibold {pill.pillClass}"
                >
                  {port.status_label}
                </span>
              </div>

              <div class="absolute bottom-2.5 inset-x-3 space-y-0.5">
                <h3 class="text-base sm:text-lg font-semibold tracking-tight text-white drop-shadow-sm">
                  {port.title}
                </h3>
                <p class="text-sm leading-relaxed text-white/80 truncate">{port.subtitle}</p>
              </div>
            </div>

            <div class="p-3.5 space-y-3 flex-1 flex flex-col justify-between min-w-0">
              <div class="space-y-2.5">
                <p class="text-sm text-ink-muted leading-relaxed">
                  {meta?.summary ?? port.subtitle}
                </p>
                <div class="flex flex-wrap items-center gap-1.5">
                  {#each meta?.chips ?? [] as chip}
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
                  <span class="font-mono text-xs text-ink-subtle shrink-0">
                    {port.runtime_version ? `已装 ${port.runtime_version}` : meta?.sizeHint ?? "原生包"}
                  </span>
                  <span class="text-border">·</span>
                  <span class="truncate {pill.footerOk ? 'text-ok font-medium' : 'text-ink-muted'}">
                    {port.steam_shortcut_present
                      ? "已写入游戏模式与封面"
                      : port.chinese_ready
                        ? "简体中文已就绪"
                        : "国内双源镜像加速"}
                  </span>
                </div>
                <span
                  class="inline-flex items-center gap-1 font-medium text-accent shrink-0 group-hover:translate-x-0.5 transition-transform"
                >
                  <span>进入部署</span>
                  <ArrowRight class="h-3.5 w-3.5" />
                </span>
              </div>
            </div>
          </button>
        {/each}
      </div>
    </div>

    <!-- Upcoming Native Ports Roadmap -->
    <div class="space-y-2.5 pt-1">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Gamepad2 class="h-4 w-4 text-accent" />
          <h2 class="text-sm font-semibold text-ink">更多原生重制规划（只读）</h2>
        </div>
        <span class="text-xs text-ink-subtle">复用同一套 ~/Games/NativePorts 便携目录、免 Proton 入库与离线封面体系</span>
      </div>

      <div class="grid grid-cols-1 md:grid-cols-3 gap-3 min-w-0">
        {#each UPCOMING_NATIVE_PORTS as item (item.id)}
          <div class="ld-glass-card p-3.5 flex flex-col justify-between gap-2.5 min-w-0 opacity-90">
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <span class="rounded-full border border-border bg-panel-alt px-2 py-0.5 text-xs font-medium text-ink-muted">
                  {item.tag}
                </span>
                <span class="text-xs text-ink-subtle">规划中</span>
              </div>
              <h3 class="text-sm font-semibold text-ink">{item.title}</h3>
              <p class="text-sm text-ink-muted leading-relaxed">{item.summary}</p>
            </div>
          </div>
        {/each}
      </div>
    </div>
  {:else}
    <!-- ==================== Detail View (3-Step Guided Console) ==================== -->
    {@const port = selectedPort}
    {@const meta = PORT_META[port.port_id]}
    {@const pill = statusPillMeta(port)}

    <!-- Breadcrumb Bar -->
    <div class="ld-glass-card px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2 min-w-0">
        <button
          type="button"
          onclick={() => {
            selectedPortId = null;
            onSelectPort?.(null);
            confirmRemoveSteam = false;
            refreshHub(false);
          }}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          <span>返回经典原生移植</span>
        </button>
        <span class="text-xs text-ink-subtle hidden sm:inline">/</span>
        <span class="text-xs font-semibold text-ink truncate">{port.title}</span>
        <span class="rounded-full border px-2 py-0.5 text-xs font-semibold {pill.pillClass}">
          {port.status_label}
        </span>
      </div>

      <div class="flex items-center gap-2 shrink-0">
        <button
          type="button"
          onclick={() => refreshHub(true)}
          disabled={loading}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
          <span>刷新</span>
        </button>
        {#if onOpenShortcutsTab}
          <button
            type="button"
            onclick={onOpenShortcutsTab}
            class="text-xs text-accent hover:underline cursor-pointer"
          >
            查看已托管快捷方式 →
          </button>
        {/if}
      </div>
    </div>

    <!-- Compact Hero Header Card -->
    <section class="ld-glass-card overflow-hidden">
      <div class="p-4 flex flex-col lg:flex-row lg:items-center justify-between gap-4">
        <div class="flex items-start gap-3.5 min-w-0 flex-1">
          {#if meta?.cover}
            <img
              src={meta.cover}
              alt={`${port.title} 封面`}
              class="h-20 w-36 rounded-xl object-cover border border-border shrink-0 hidden sm:block"
            />
          {/if}
          <div class="space-y-1.5 min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-base sm:text-lg font-semibold text-ink">{port.title}</h2>
              <span class="rounded-full bg-panel-alt border border-border px-2.5 py-0.5 text-xs font-medium text-ink-muted">
                {port.engine_name}
              </span>
              {#if port.chinese_ready}
                <span class="rounded-full bg-emerald-500/15 border border-emerald-500/35 px-2 py-0.5 text-xs font-medium text-ok">
                  简体中文已就绪
                </span>
              {/if}
            </div>
            <p class="text-sm text-ink-muted leading-relaxed">
              开源仓库：<code class="font-mono text-xs text-ink">{port.upstream_repo}</code>
              · 便携数据目录：<code class="font-mono text-xs text-ink">{port.data_dir}</code>
            </p>
            <div class="flex flex-wrap items-center gap-2 text-xs text-ink-subtle">
              <span>外壳状态：{port.runtime_installed ? `${port.runtime_version ?? "已就绪"} (${formatBytes(port.runtime_size_bytes)})` : "未安装"}</span>
              <span>·</span>
              <span>Steam 游戏模式：{port.steam_shortcut_present ? "已入库" : "未入库"}</span>
              {#if port.steam_artwork_synced}
                <span>·</span>
                <span class="text-ok font-medium">4 张高清封面已写入</span>
              {/if}
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 shrink-0">
          {#if port.ready_to_play}
            <button
              type="button"
              onclick={() => handleLaunchDesktop(port)}
              disabled={busyLaunchDesktop}
              class="ld-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              <Play class="h-3.5 w-3.5" />
              <span>{busyLaunchDesktop ? "启动中..." : "桌面立即试跑"}</span>
            </button>
          {/if}
          {#if port.steam_shortcut_present && port.steam_shortcut_appid}
            <button
              type="button"
              onclick={() => handleLaunchViaSteam(port)}
              disabled={busyLaunchSteam || steamActionsDisabled}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Gamepad2 class="h-3.5 w-3.5 text-accent" />
              <span>{busyLaunchSteam ? "唤起中..." : "经 Steam 启动"}</span>
            </button>
          {/if}
          <button
            type="button"
            onclick={() => handleOpenFolder(port, "data")}
            disabled={busyOpenFolder !== null}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            <span>打开素材目录</span>
          </button>
        </div>
      </div>

      <!-- Active Download Progress Banner -->
      {#if progress && (progress.active || progress.stage === "error") && progress.port_id === port.port_id}
        <div class="border-t border-border bg-panel-alt/70 px-4 py-3 space-y-2">
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
            <div class="flex items-center gap-2 min-w-0">
              {#if progress.active}
                <RefreshCw class="h-3.5 w-3.5 text-accent animate-spin shrink-0" />
              {:else}
                <AlertTriangle class="h-3.5 w-3.5 text-danger shrink-0" />
              {/if}
              <span class="font-medium text-ink truncate">{progress.message}</span>
              {#if progress.source_label}
                <span class="rounded bg-accent-soft px-1.5 py-0.5 text-xs text-accent shrink-0">
                  {progress.source_label}
                </span>
              {/if}
            </div>
            <div class="flex items-center gap-2 shrink-0">
              {#if progress.total_bytes > 0}
                <span class="font-mono text-xs text-ink-muted tabular-nums">
                  {formatBytes(progress.downloaded_bytes)} / {formatBytes(progress.total_bytes)} ({Math.round(progress.percent)}%)
                </span>
              {/if}
              {#if progress.active}
                <button
                  type="button"
                  onclick={handleCancelInstall}
                  disabled={busyCancelInstall}
                  class={BTN_DANGER_SOFT}
                >
                  <X class="h-3.5 w-3.5" />
                  <span>取消</span>
                </button>
              {/if}
            </div>
          </div>

          {#if progress.active}
            <div class="h-2 w-full rounded-full bg-panel overflow-hidden border border-border">
              <div
                class="h-full bg-accent transition-all duration-300"
                style="width: {Math.max(6, Math.min(100, progress.percent))}%"
              ></div>
            </div>
          {/if}
        </div>
      {/if}
    </section>

    <!-- ==================== Step 1: Install Open-Source Runtime & Chinese Pack ==================== -->
    <section class="ld-glass-card p-4 space-y-3.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2.5">
          <span
            class="h-6 w-6 rounded-full flex items-center justify-center text-xs font-bold {port.runtime_installed
              ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
              : 'bg-accent-soft text-accent border border-accent/35'}"
          >
            {port.runtime_installed ? "✓" : "1"}
          </span>
          <div>
            <h3 class="text-sm font-semibold text-ink">步骤 ① 安装开源 Linux 外壳与中文包</h3>
            <p class="text-xs text-ink-muted">
              优先走 GitCode 国内直连镜像，自动校验 SHA-256 与 ELF64 架构，并配置可执行权限与便携启动脚本。
            </p>
          </div>
        </div>

        {#if port.runtime_health === "missing_exec_perm" || port.runtime_health === "missing_wrapper"}
          <button
            type="button"
            onclick={() => handleRepair(port)}
            disabled={busyRepair}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-warn cursor-pointer"
          >
            <Wrench class="h-3.5 w-3.5" />
            <span>{busyRepair ? "修复中..." : "一键修复权限与脚本"}</span>
          </button>
        {/if}
      </div>

      {#if port.port_id === "soh-oot"}
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <button
            type="button"
            onclick={() => (sohVariant = "cn")}
            class="text-left ld-sub-tile p-3 space-y-1 cursor-pointer transition-colors {sohVariant === 'cn'
              ? 'border-accent bg-accent-soft/40'
              : 'hover:border-border-strong'}"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="text-sm font-semibold text-ink">简体中文分支（推荐）</span>
              <span class="rounded-full bg-emerald-500/15 border border-emerald-500/35 px-2 py-0.5 text-xs font-medium text-ok">
                Shipwright-CN
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">
              内置官方神游机简中文本、318 张中文 UI 贴图与思源黑体字库，推荐配合原版美版 NTSC-U ROM。
            </p>
          </button>

          <button
            type="button"
            onclick={() => (sohVariant = "upstream")}
            class="text-left ld-sub-tile p-3 space-y-1 cursor-pointer transition-colors {sohVariant === 'upstream'
              ? 'border-accent bg-accent-soft/40'
              : 'hover:border-border-strong'}"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="text-sm font-semibold text-ink">官方最新原版（英文）</span>
              <span class="rounded-full bg-panel border border-border px-2 py-0.5 text-xs font-medium text-ink-muted">
                HarbourMasters
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">
              紧跟官方最新特性与全部 19 个美/欧/日版 ROM，适合习惯原版英文界面的玩家。
            </p>
          </button>
        </div>

        {#if sohVariant === "cn"}
          <label class="inline-flex items-center gap-2 text-xs text-ink-body cursor-pointer select-none">
            <input
              type="checkbox"
              bind:checked={sohIncludeHdMods}
              class="h-4 w-4 rounded accent-[var(--accent)]"
            />
            <span>同时下载高清中文字体 & 中文菜单 Mod（约 23 MB，放入 mods/ 自动开启）</span>
          </label>
        {/if}

        <div class="flex flex-wrap items-center gap-2.5">
          <button
            type="button"
            onclick={() =>
              handleStartInstall({
                portId: port.port_id,
                variant: sohVariant,
                includeExtras: sohVariant === "cn" && sohIncludeHdMods,
                downloadDemo: false,
                extrasOnly: false,
              })}
            disabled={busyStartInstall || isInstallActive || busyImport}
            class="ld-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
          >
            <Download class="h-3.5 w-3.5" />
            <span>
              {port.runtime_installed
                ? `更新 / 切换为${sohVariant === "cn" ? "简体中文版" : "官方原版"}外壳`
                : `一键安装${sohVariant === "cn" ? "简体中文版" : "官方原版"}外壳`}
            </span>
          </button>

          {#if port.runtime_installed && sohVariant === "cn" && (!port.soh_hd_font_installed || !port.soh_hd_menu_installed)}
            <button
              type="button"
              onclick={() =>
                handleStartInstall({
                  portId: port.port_id,
                  variant: "cn",
                  includeExtras: true,
                  downloadDemo: false,
                  extrasOnly: true,
                })}
              disabled={busyStartInstall || isInstallActive || busyImport}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Sparkles class="h-3.5 w-3.5 text-accent" />
              <span>仅补装高清中文字体与菜单包</span>
            </button>
          {/if}
        </div>
      {:else}
        <label class="inline-flex items-center gap-2 text-xs text-ink-body cursor-pointer select-none">
          <input
            type="checkbox"
            bind:checked={diabloIncludeFonts}
            class="h-4 w-4 rounded accent-[var(--accent)]"
          />
          <span>同时下载官方中文字库 <code class="font-mono text-ink">fonts.mpq</code>（约 56 MB，启用简体中文必备）</span>
        </label>

        <div class="flex flex-wrap items-center gap-2.5">
          <button
            type="button"
            onclick={() =>
              handleStartInstall({
                portId: port.port_id,
                includeExtras: diabloIncludeFonts,
                downloadDemo: false,
                extrasOnly: false,
              })}
            disabled={busyStartInstall || isInstallActive || busyImport}
            class="ld-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
          >
            <Download class="h-3.5 w-3.5" />
            <span>
              {port.runtime_installed ? "重新安装 / 更新 DevilutionX 外壳" : "一键安装 DevilutionX 外壳与中文字库"}
            </span>
          </button>

          {#if port.runtime_installed && !port.diablo_fonts_ready}
            <button
              type="button"
              onclick={() =>
                handleStartInstall({
                  portId: port.port_id,
                  includeExtras: true,
                  downloadDemo: false,
                  extrasOnly: true,
                })}
              disabled={busyStartInstall || isInstallActive || busyImport}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Download class="h-3.5 w-3.5 text-accent" />
              <span>单独补齐中文字库 fonts.mpq</span>
            </button>
          {/if}
        </div>
      {/if}
    </section>

    <!-- ==================== Step 2: Import Legal Game Assets (or Free Demo) ==================== -->
    <section class="ld-glass-card p-4 space-y-3.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2.5">
          <span
            class="h-6 w-6 rounded-full flex items-center justify-center text-xs font-bold {port.ready_to_play
              ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
              : 'bg-accent-soft text-accent border border-accent/35'}"
          >
            {port.ready_to_play ? "✓" : "2"}
          </span>
          <div>
            <h3 class="text-sm font-semibold text-ink">
              {port.port_id === "soh-oot"
                ? "步骤 ② 导入你的原版《时之笛》ROM（自动 SHA-1 校验）"
                : "步骤 ② 导入你的《暗黑 1》MPQ 素材（或一键下载免费试玩版）"}
            </h3>
            <p class="text-xs text-ink-muted">
              {port.port_id === "soh-oot"
                ? "一次选择一个 .z64、.v64 或 .n64 文件。更换版本前请先移出旧 ROM。转换目录内的 ROM 时，原文件会保存在 backups 下。"
                : "选择 DIABDAT.MPQ，可同时导入地狱火资料片。遇到同名素材会停止导入。规范目录内文件名的大小写时，原文件会保存在 backups 下。"}
            </p>
          </div>
        </div>
      </div>

      <!-- Asset Checklist Grid -->
      <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
        {#each port.assets as item (item.id)}
          <div class="ld-sub-tile p-3 flex items-start justify-between gap-2.5 min-w-0">
            <div class="flex items-start gap-2.5 min-w-0">
              {#if item.present}
                <CheckCircle2 class="h-4 w-4 text-ok shrink-0 mt-0.5" />
              {:else if item.required}
                <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              {:else}
                <FileCheck2 class="h-4 w-4 text-ink-subtle shrink-0 mt-0.5" />
              {/if}
              <div class="min-w-0 space-y-0.5">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-xs font-semibold text-ink">{item.label}</span>
                  {#if item.required && !item.present}
                    <span class="rounded bg-amber-500/15 border border-amber-500/35 px-1.5 py-0.2 text-xs text-warn">
                      待导入
                    </span>
                  {/if}
                </div>
                <p class="text-xs text-ink-muted leading-relaxed">{item.detail}</p>
              </div>
            </div>
            {#if item.present && item.size_bytes > 0}
              <span class="font-mono text-xs text-ink-subtle shrink-0 tabular-nums">
                {formatBytes(item.size_bytes)}
              </span>
            {/if}
          </div>
        {/each}
      </div>

      {#if lastRomCheck}
        <div
          class="rounded-xl border px-3.5 py-2.5 text-xs flex flex-wrap items-center justify-between gap-2 {lastRomCheck.valid
            ? 'border-emerald-500/35 bg-emerald-500/10 text-ok'
            : 'border-rose-500/35 bg-rose-500/10 text-danger'}"
        >
          <span>{lastRomCheck.message}</span>
          <span class="font-mono text-xs opacity-85">
            SHA-1: {lastRomCheck.sha1.slice(0, 12)}… · {lastRomCheck.byte_order.toUpperCase()}
          </span>
        </div>
      {:else if lastRomError}
        <div class="rounded-xl border border-rose-500/35 bg-rose-500/10 px-3.5 py-2.5 text-xs text-danger">
          {lastRomError}
        </div>
      {/if}

      <div class="flex flex-wrap items-center gap-2.5">
        <button
          type="button"
          onclick={() => handlePickAndImport(port)}
          disabled={busyImport || isInstallActive || busyStartInstall}
          class="ld-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
        >
          <Upload class="h-3.5 w-3.5" />
          <span>
            {busyImport
              ? "校验并导入中..."
              : port.port_id === "soh-oot"
                ? "选择本地原版 ROM / O2R 文件导入"
                : "选择本地 DIABDAT.MPQ / 资料片文件导入"}
          </span>
        </button>

        {#if port.port_id === "devilutionx-diablo"}
          <button
            type="button"
            onclick={() =>
              handleStartInstall({
                portId: port.port_id,
                includeExtras: !port.diablo_fonts_ready,
                downloadDemo: true,
                extrasOnly: port.runtime_installed,
              })}
            disabled={busyStartInstall || isInstallActive || busyImport}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Sparkles class="h-3.5 w-3.5 text-accent" />
            <span>
              {port.diablo_demo_ready
                ? "重新下载官方免费试玩版 (spawn.mpq)"
                : "没有完整版？一键下载官方免费试玩版 (25 MB)"}
            </span>
          </button>
        {/if}

        <button
          type="button"
          onclick={() => handleOpenFolder(port, "data")}
          disabled={busyOpenFolder !== null}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          <FolderOpen class="h-3.5 w-3.5" />
          <span>手动拖入目录</span>
        </button>
      </div>

      {#if port.port_id === "soh-oot" && port.soh_rom_ready && !port.soh_o2r_ready}
        <div class="rounded-xl border border-accent/30 bg-accent-soft/40 px-3.5 py-2.5 text-xs text-ink-body">
          提示：你的原版 ROM 已校验通过并放入目录！请先点击上方<strong>「桌面立即试跑」</strong>一次，外壳会自动花几秒钟把 ROM 提取成
          <code class="font-mono text-ink">oot.o2r</code> 并打开游戏，之后就能在 Steam 游戏模式秒速直入。
        </div>
      {/if}
    </section>

    <!-- ==================== Step 3: Golden Preset, Steam Gaming Mode & Save Backups ==================== -->
    <section class="ld-glass-card p-4 space-y-3.5">
      <div class="flex items-center gap-2.5">
        <span
          class="h-6 w-6 rounded-full flex items-center justify-center text-xs font-bold {port.steam_shortcut_present
            ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
            : 'bg-accent-soft text-accent border border-accent/35'}"
        >
          {port.steam_shortcut_present ? "✓" : "3"}
        </span>
        <div>
          <h3 class="text-sm font-semibold text-ink">步骤 ③ 掌机黄金预设、Steam 游戏模式入库与存档备份</h3>
          <p class="text-xs text-ink-muted">
            一键配好 1280×800 全屏与中文，直接写入原生 Linux 快捷方式（自动剔除 Proton）并同步 4 张离线高清封面。
          </p>
        </div>
      </div>

      <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
        <!-- Preset Card -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3">
          <div class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5">
                <SlidersHorizontal class="h-4 w-4 text-accent" />
                <span class="text-sm font-semibold text-ink">Steam Deck 掌机黄金预设</span>
              </div>
              <span
                class="rounded-full px-2 py-0.5 text-xs font-medium {port.preset_applied
                  ? 'bg-emerald-500/15 text-ok border border-emerald-500/35'
                  : 'bg-panel text-ink-muted border border-border'}"
              >
                {port.preset_applied ? "已应用" : "待应用"}
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">
              {port.port_id === "soh-oot"
                ? "写入 shipofharkinian.json：简体中文（中文分支）、匹配屏幕高刷 (60/90Hz)、右摇杆自由视角、1280×800 全屏、手柄操作菜单与高清中文 Mod 开关。"
                : "写入 diablo.ini：简体中文 (Code=zh_CN)、全屏显示 (Fullscreen=1)、画质自适应缩放 (Upscale=1 / Fit to Screen=1)，完整保留你的其余自定义配置。"}
            </p>
          </div>

          <button
            type="button"
            onclick={() => handleApplyPreset(port)}
            disabled={busyPreset}
            class="ld-btn-ghost w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Check class="h-3.5 w-3.5 text-accent" />
            <span>{busyPreset ? "写入中..." : port.preset_applied ? "重新应用掌机黄金预设" : "一键应用掌机黄金预设"}</span>
          </button>
        </div>

        <!-- Steam Gaming Mode & Covers Card -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3">
          <div class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5">
                <Image class="h-4 w-4 text-accent" />
                <span class="text-sm font-semibold text-ink">Steam 游戏模式 + 离线高清封面</span>
              </div>
              <span
                class="rounded-full px-2 py-0.5 text-xs font-medium {port.steam_shortcut_present
                  ? 'bg-emerald-500/15 text-ok border border-emerald-500/35'
                  : 'bg-panel text-ink-muted border border-border'}"
              >
                {port.steam_shortcut_present ? "已入库" : "未入库"}
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">
              仅管理 LinDeck 创建的入口。写入前备份 shortcuts.vdf，保留自定义封面。
            </p>
            {#if steamAccount}
              <p class="text-xs text-ink-body break-all">目标账号　{steamAccount.persona_name}（{steamAccount.account_id}）</p>
            {:else if !loading}
              <p class="text-xs text-warn">未找到目标 Steam 账号，请刷新或重新选择账号。</p>
            {/if}
            <label class="inline-flex items-center gap-2 text-xs text-ink-body cursor-pointer select-none pt-0.5">
              <input
                type="checkbox"
                bind:checked={restartSteamOnSync}
                class="h-4 w-4 rounded accent-[var(--accent)]"
              />
              <span>写入后自动平滑重启 Steam 让游戏模式立刻生效</span>
            </label>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={() => handleSyncSteam(port)}
              disabled={steamActionsDisabled || !port.runtime_installed}
              class="ld-btn-primary flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
            >
              <Gamepad2 class="h-3.5 w-3.5" />
              <span>
                {busySyncSteam
                  ? "写入中..."
                  : port.steam_shortcut_present
                    ? "刷新快捷方式与封面"
                    : "一键入库 Steam 游戏模式"}
              </span>
            </button>

            {#if port.steam_shortcut_present}
              {#if confirmRemoveSteam}
                <button
                  type="button"
                  onclick={() => handleRemoveSteam(port)}
                  disabled={steamActionsDisabled}
                  class={BTN_DANGER_SOFT}
                >
                  <Trash2 class="h-3.5 w-3.5" />
                  <span>{busyRemoveSteam ? "移除中..." : "确认移除"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => (confirmRemoveSteam = false)}
                  class="ld-btn-ghost rounded-xl px-2.5 py-1.5 text-xs cursor-pointer"
                >
                  取消
                </button>
              {:else}
                <button
                  type="button"
                  onclick={() => (confirmRemoveSteam = true)}
                  disabled={steamActionsDisabled}
                  class={BTN_DANGER_SOFT}
                >
                  <Trash2 class="h-3.5 w-3.5" />
                  <span>移除入口</span>
                </button>
              {/if}
            {/if}
          </div>
        </div>
      </div>

      <!-- Saves Backup & Folder Bar -->
      <div class="ld-sub-tile px-3.5 py-3 flex flex-wrap items-center justify-between gap-3">
        <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
          <span class="inline-flex items-center gap-1.5 font-medium text-ink">
            <Archive class="h-4 w-4 text-accent" />
            <span>便携存档保护</span>
          </span>
          <span class="text-ink-muted">
            当前存档：<strong class="font-mono text-ink">{port.save_file_count}</strong> 个文件
          </span>
          <span class="text-ink-muted">
            已留存备份：<strong class="font-mono text-ink">{port.backup_count}</strong> 份
            {#if port.latest_backup_at}
              （最近：{formatTimeShort(port.latest_backup_at)}）
            {/if}
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            onclick={() => handleBackupSaves(port)}
            disabled={busyBackup || port.save_file_count === 0}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Archive class="h-3.5 w-3.5 text-accent" />
            <span>{busyBackup ? "打包中..." : "一键备份存档 (.zip)"}</span>
          </button>
          <button
            type="button"
            onclick={() => handleOpenFolder(port, "saves")}
            disabled={busyOpenFolder !== null}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs cursor-pointer"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            <span>存档目录</span>
          </button>
          <button
            type="button"
            onclick={() => handleOpenFolder(port, "backups")}
            disabled={busyOpenFolder !== null}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs cursor-pointer"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            <span>备份目录</span>
          </button>
        </div>
      </div>
    </section>
  {/if}
</div>
