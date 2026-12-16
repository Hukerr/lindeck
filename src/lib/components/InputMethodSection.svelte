<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    AlertTriangle,
    ArrowRight,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    Clipboard,
    Copy,
    Download,
    Gamepad2,
    Info,
    Keyboard,
    Languages,
    Power,
    QrCode,
    RefreshCw,
    RotateCcw,
    Save,
    Settings2,
    ShieldCheck,
    Smartphone,
    Sparkles,
    Stethoscope,
    Trash2,
    Wifi,
    X,
  } from "lucide-svelte";
  import { formatTimeShort } from "../format";
  import {
    applyImeConfig,
    getImeTaskProgress,
    getRemoteInputStatus,
    inspectImeHub,
    manageCorekeyboard,
    openFcitx5Configtool,
    readDeckClipboard,
    restartImeDaemon,
    startImeSetup,
    startRemoteInputServer,
    stopRemoteInputServer,
    uninstallOrRestoreIme,
    type ImeHubOverview,
    type ImeTaskProgress,
    type ImeUserConfig,
    type RemoteInputStatus,
  } from "../ime_api";
  import { toast } from "../toast.svelte";

  let {
    onNavigateGameMode,
    onStatusUpdated,
  }: {
    onNavigateGameMode?: () => void;
    onStatusUpdated?: () => void;
  } = $props();

  let hub = $state<ImeHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let destroyed = false;

  // Phone QR Remote Keyboard state
  let selectedLanIp = $state<string>("");
  let busyRemote = $state<boolean>(false);
  let remotePollTimer: ReturnType<typeof setInterval> | null = null;
  let clipboardPreview = $state<string>("");
  let readingClipboard = $state<boolean>(false);

  // One-click Fcitx5 + rime-ice installer state
  let setupEngine = $state<"rime_ice" | "pinyin" | "both">("rime_ice");
  let setupWithCoreKeyboard = $state<boolean>(false);
  let busySetupStart = $state<boolean>(false);
  let taskProgress = $state<ImeTaskProgress | null>(null);
  let taskPollTimer: ReturnType<typeof setInterval> | null = null;

  // Live editable IME config
  let draftConfig = $state<ImeUserConfig>({
    engine: "rime_ice",
    shift_toggle_mode: "commit_code",
    candidate_page_size: 7,
    traditional_chinese: false,
    enable_cloud_pinyin: false,
    vertical_candidates: false,
    font_size: 13,
    auto_paste_terminal_mode: false,
  });
  let busyApply = $state<boolean>(false);
  let busyRestart = $state<boolean>(false);
  let busyConfigTool = $state<boolean>(false);
  let busyCoreKeyboard = $state<boolean>(false);
  let testInputText = $state<string>("");

  // Focused 3-tab view switcher so every IME workflow fits cleanly inside 1280x800 without wall-of-text scrolling
  let imeSubTab = $state<"phone" | "fcitx5" | "gamemode">("phone");

  // Diagnostics & Restore modal
  let showDiagnostics = $state<boolean>(false);
  let showRestoreModal = $state<boolean>(false);
  let restoreRemoveFlatpak = $state<boolean>(false);
  let restoreRemoveRimeData = $state<boolean>(false);
  let busyRestore = $state<boolean>(false);

  let isFcitx5Installed = $derived(
    Boolean(hub?.fcitx5_flatpak_installed || hub?.fcitx5_native_installed),
  );
  let remote = $derived<RemoteInputStatus | null>(hub?.remote ?? null);

  function syncDraftFromHub(ov: ImeHubOverview) {
    draftConfig = { ...ov.config };
    if (!selectedLanIp && ov.remote.available_ips.length > 0) {
      selectedLanIp = ov.remote.selected_ip || ov.remote.available_ips[0].ip;
    }
    if (ov.task && (ov.task.active || ov.task.message || ov.task.error)) {
      taskProgress = ov.task;
    }
  }

  function stopTaskPoller() {
    if (taskPollTimer) {
      clearInterval(taskPollTimer);
      taskPollTimer = null;
    }
  }

  function startTaskPoller() {
    stopTaskPoller();
    taskPollTimer = setInterval(async () => {
      if (destroyed) return;
      try {
        const prog = await getImeTaskProgress();
        if (destroyed) return;
        taskProgress = prog;
        if (!prog.active) {
          stopTaskPoller();
          if (prog.error) {
            toast.error(prog.message || prog.error);
          } else if (prog.completed && prog.message) {
            toast.ok(prog.message);
          }
          await refreshHub(false);
          onStatusUpdated?.();
        }
      } catch {
        // transient poll error
      }
    }, 500);
  }

  function stopRemotePoller() {
    if (remotePollTimer) {
      clearInterval(remotePollTimer);
      remotePollTimer = null;
    }
  }

  function startRemotePoller() {
    stopRemotePoller();
    remotePollTimer = setInterval(async () => {
      if (destroyed || !hub) return;
      try {
        const status = await getRemoteInputStatus();
        if (destroyed || !hub) return;
        hub = { ...hub, remote: status };
        if (!status.running) {
          stopRemotePoller();
        }
      } catch {
        // ignore
      }
    }, 1500);
  }

  async function refreshHub(showToast = false) {
    loading = true;
    try {
      const ov = await inspectImeHub();
      if (destroyed) return;
      hub = ov;
      syncDraftFromHub(ov);
      if (ov.task.active) {
        startTaskPoller();
      }
      if (ov.remote.running) {
        startRemotePoller();
      } else {
        stopRemotePoller();
      }
      if (showToast) {
        toast.info("已刷新输入法与远程键盘环境状态");
      }
    } catch (e) {
      if (!destroyed) {
        toast.error(`探测输入法环境失败：${String(e)}`);
      }
    } finally {
      if (!destroyed) loading = false;
    }
  }

  onMount(() => {
    void refreshHub(false);
  });

  onDestroy(() => {
    destroyed = true;
    stopTaskPoller();
    stopRemotePoller();
  });

  // ==================== Remote Phone QR Keyboard Handlers ====================

  async function handleStartRemote() {
    if (busyRemote) return;
    busyRemote = true;
    try {
      const status = await startRemoteInputServer(
        selectedLanIp || null,
        draftConfig.auto_paste_terminal_mode,
      );
      if (hub) {
        hub = { ...hub, remote: status };
      }
      if (status.selected_ip) {
        selectedLanIp = status.selected_ip;
      }
      startRemotePoller();
      toast.ok("手机扫码远程键盘已开启：用手机微信或相机扫码即可中文/语音直输");
    } catch (e) {
      toast.error(`开启扫码键盘失败：${String(e)}`);
    } finally {
      busyRemote = false;
    }
  }

  async function handleStopRemote() {
    if (busyRemote) return;
    busyRemote = true;
    try {
      const status = await stopRemoteInputServer();
      stopRemotePoller();
      if (hub) {
        hub = { ...hub, remote: status };
      }
      toast.info("已关闭手机扫码远程键盘服务");
    } catch (e) {
      toast.error(`关闭扫码键盘失败：${String(e)}`);
    } finally {
      busyRemote = false;
    }
  }

  async function handleSwitchLanIp(newIp: string) {
    selectedLanIp = newIp;
    if (remote?.running) {
      await handleStartRemote();
    }
  }

  async function handleCopyRemoteUrl() {
    const url = remote?.url;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      toast.ok("已复制局域网键盘网址");
    } catch {
      toast.info(`局域网地址：${url}`);
    }
  }

  async function handleReadDeckClipboard() {
    if (readingClipboard) return;
    readingClipboard = true;
    try {
      const text = await readDeckClipboard();
      clipboardPreview = text || "（当前 Steam Deck 剪贴板为空）";
      toast.info("已读取当前 Steam Deck 剪贴板");
    } catch (e) {
      toast.error(`读取剪贴板失败：${String(e)}`);
    } finally {
      readingClipboard = false;
    }
  }

  // ==================== Fcitx5 + rime-ice Handlers ====================

  async function handleStartSetup() {
    if (busySetupStart || taskProgress?.active) return;
    busySetupStart = true;
    try {
      const res = await startImeSetup({
        engine: setupEngine,
        shift_toggle_mode:
          draftConfig.shift_toggle_mode === "commit_text" ||
          draftConfig.shift_toggle_mode === "disabled"
            ? draftConfig.shift_toggle_mode
            : "commit_code",
        install_corekeyboard: setupWithCoreKeyboard,
      });
      toast.info(res.message);
      taskProgress = {
        active: true,
        task_id: res.detail ?? "",
        stage: "prepare",
        percent: 5,
        message: "正在初始化安装任务…",
        error: null,
        completed: false,
        updated_at: new Date().toISOString(),
      };
      startTaskPoller();
    } catch (e) {
      toast.error(`启动输入法安装失败：${String(e)}`);
    } finally {
      busySetupStart = false;
    }
  }

  async function handleApplyConfig() {
    if (busyApply) return;
    busyApply = true;
    try {
      const res = await applyImeConfig(draftConfig);
      toast.ok(res.detail ? `${res.message}（${res.detail}）` : res.message);
      await refreshHub(false);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`保存输入法配置失败：${String(e)}`);
    } finally {
      busyApply = false;
    }
  }

  async function handleRestartDaemon() {
    if (busyRestart) return;
    busyRestart = true;
    try {
      const res = await restartImeDaemon();
      toast.ok(res.message);
      await refreshHub(false);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`重启 Fcitx5 失败：${String(e)}`);
    } finally {
      busyRestart = false;
    }
  }

  async function handleOpenConfigTool() {
    if (busyConfigTool) return;
    busyConfigTool = true;
    try {
      const res = await openFcitx5Configtool();
      toast.info(res.message);
    } catch (e) {
      toast.error(`无法打开 Fcitx5 高级设置：${String(e)}`);
    } finally {
      busyConfigTool = false;
    }
  }

  async function handleCoreKeyboard(action: "install" | "launch") {
    if (busyCoreKeyboard) return;
    busyCoreKeyboard = true;
    try {
      const res = await manageCorekeyboard(action);
      toast.ok(res.message);
      if (action === "install") {
        await refreshHub(false);
      }
    } catch (e) {
      toast.error(`${action === "install" ? "安装" : "唤起"} CoreKeyboard 失败：${String(e)}`);
    } finally {
      busyCoreKeyboard = false;
    }
  }

  async function handleConfirmRestore() {
    if (busyRestore) return;
    busyRestore = true;
    try {
      const res = await uninstallOrRestoreIme(restoreRemoveFlatpak, restoreRemoveRimeData);
      toast.ok(res.message);
      showRestoreModal = false;
      await refreshHub(false);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`还原失败：${String(e)}`);
    } finally {
      busyRestore = false;
    }
  }
</script>

<div class="space-y-4 min-w-0">
  <!-- Clean Focused Sub-Tab & Status Strip -->
  <div class="ld-glass-card px-4 py-3 flex flex-wrap items-center justify-between gap-3">
    <div class="ld-seg inline-flex flex-wrap items-center gap-1" role="tablist" aria-label="输入助手功能切换">
      <button
        type="button"
        role="tab"
        aria-selected={imeSubTab === "phone"}
        onclick={() => (imeSubTab = "phone")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition-colors {imeSubTab === 'phone'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Smartphone class="h-3.5 w-3.5 {imeSubTab === 'phone' ? 'text-accent' : ''}" />
        <span>手机扫码打字</span>
        {#if remote?.running}
          <span class="h-2 w-2 rounded-full bg-ok"></span>
        {/if}
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={imeSubTab === "fcitx5"}
        onclick={() => (imeSubTab = "fcitx5")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition-colors {imeSubTab === 'fcitx5'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Languages class="h-3.5 w-3.5 {imeSubTab === 'fcitx5' ? 'text-ok' : ''}" />
        <span>桌面输入法 Fcitx5</span>
        {#if hub?.fcitx5_running}
          <span class="h-2 w-2 rounded-full bg-ok"></span>
        {/if}
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={imeSubTab === "gamemode"}
        onclick={() => (imeSubTab = "gamemode")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition-colors {imeSubTab === 'gamemode'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Gamepad2 class="h-3.5 w-3.5 {imeSubTab === 'gamemode' ? 'text-purple-400' : ''}" />
        <span>游戏模式键盘</span>
      </button>
    </div>

    <div class="flex flex-wrap items-center gap-2 shrink-0">
      {#if hub}
        <span class="text-xs font-mono text-ink-muted hidden sm:inline">
          {hub.is_wayland ? "Wayland" : hub.session_type.toUpperCase()} · Fcitx5 {hub.fcitx5_state_label}
        </span>
      {/if}
      <button
        type="button"
        onclick={() => refreshHub(true)}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新状态</span>
      </button>
    </div>
  </div>

  {#if loading && !hub}
    <div class="ld-glass-card p-6 text-sm text-ink-muted flex items-center gap-2.5">
      <RefreshCw class="h-4 w-4 animate-spin text-accent" />
      <span>正在探测输入法、剪贴板与局域网打字通道…</span>
    </div>
  {:else if hub}
    <!-- ==================== Tab 1: Phone QR Remote Chinese Keyboard ==================== -->
    {#if imeSubTab === "phone"}
    <section class="ld-glass-card overflow-hidden min-w-0">
      <div class="px-5 py-4 border-b border-border/80 flex items-center justify-between gap-4">
        <div class="flex items-center gap-3.5 min-w-0 flex-1">
          <div class="rounded-xl p-2.5 bg-accent-soft text-accent shrink-0">
            <Smartphone class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="ld-section-title">手机扫码远程中文键盘 & 双向剪贴板</h2>
              <span class="ld-pill border border-emerald-500/30 bg-emerald-500/12 text-ok">
                掌机免外设首选
              </span>
            </div>
            <p class="text-sm text-ink-muted mt-1 leading-relaxed">
              手机扫码即可直接用搜狗 / 讯飞 / 微信键盘或<strong class="text-ink">语音听写</strong>实时上屏，并支持双向剪贴板互传。
            </p>
          </div>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          {#if remote?.running}
            <button
              type="button"
              onclick={handleStopRemote}
              disabled={busyRemote}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-4 py-2.5 text-sm font-medium text-danger hover:bg-danger/10 cursor-pointer disabled:opacity-50 whitespace-nowrap"
            >
              <Power class="h-4 w-4" />
              <span>{busyRemote ? "关闭中…" : "停止服务"}</span>
            </button>
          {:else}
            <button
              type="button"
              onclick={handleStartRemote}
              disabled={busyRemote}
              class="ld-btn-pri inline-flex items-center gap-2 rounded-xl px-4 py-2.5 text-sm font-semibold cursor-pointer disabled:opacity-50 whitespace-nowrap"
            >
              <QrCode class="h-4 w-4" />
              <span>{busyRemote ? "启动中…" : "开启手机扫码打字"}</span>
            </button>
          {/if}
        </div>
      </div>

      <div class="p-5 grid grid-cols-1 lg:grid-cols-[260px_1fr] gap-5 items-start">
        <!-- Left QR Code Display -->
        <div class="ld-sub-tile p-4 flex flex-col items-center justify-center gap-3">
          {#if remote?.running && remote.qr_svg_path && remote.qr_size > 0}
            <div class="rounded-xl bg-white p-2.5 shadow-sm">
              <svg
                viewBox={`0 0 ${remote.qr_size} ${remote.qr_size}`}
                class="h-44 w-44 block"
                role="img"
                aria-label="手机扫码打开远程中文键盘二维码"
              >
                <rect width={remote.qr_size} height={remote.qr_size} fill="#ffffff" />
                <path d={remote.qr_svg_path} fill="#0f172a" />
              </svg>
            </div>
            <div class="text-center space-y-1.5 w-full">
              <div class="text-xs font-semibold text-ok flex items-center justify-center gap-1.5">
                <Wifi class="h-3.5 w-3.5" />
                <span>纯局域网直连 · 随时扫码</span>
              </div>
              {#if remote.url}
                <div class="flex items-center gap-1 justify-center">
                  <code class="text-xs text-ink-muted truncate max-w-[175px]" title={remote.url}>
                    {remote.url}
                  </code>
                  <button
                    type="button"
                    onclick={handleCopyRemoteUrl}
                    class="ld-btn-ghost rounded-md p-1 text-ink-muted hover:text-accent cursor-pointer"
                    title="复制网址"
                  >
                    <Copy class="h-3.5 w-3.5" />
                  </button>
                </div>
              {/if}
            </div>
          {:else}
            <div class="h-44 w-44 rounded-xl border border-dashed border-border-strong flex flex-col items-center justify-center gap-2.5 text-center px-4 text-ink-muted">
              <QrCode class="h-10 w-10 opacity-50" />
              <span class="text-xs leading-relaxed">
                默认关闭，零端口占用<br />点右上角按钮立即生成
              </span>
            </div>
            <div class="text-xs text-ink-subtle text-center leading-snug">
              {hub.clipboard_backend}
            </div>
          {/if}
        </div>

        <!-- Right Controls, Network Selector, Live Status & Clipboard Quick Tool -->
        <div class="space-y-4 min-w-0">
          <!-- LAN IP Selector & Capability Badges -->
          <div class="flex flex-wrap items-center gap-2.5 text-xs">
            {#if (remote?.available_ips.length ?? 0) > 0}
              <label class="inline-flex items-center gap-2 text-ink-muted">
                <span>局域网网卡</span>
                <select
                  value={selectedLanIp}
                  onchange={(e) => handleSwitchLanIp((e.currentTarget as HTMLSelectElement).value)}
                  class="rounded-xl border border-border bg-panel px-3 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  {#each remote?.available_ips ?? [] as cand}
                    <option value={cand.ip}>{cand.label}</option>
                  {/each}
                </select>
              </label>
            {:else}
              <span class="text-warn inline-flex items-center gap-1.5 font-medium">
                <AlertTriangle class="h-4 w-4" />
                未检测到局域网 IPv4，请先连接 Wi-Fi
              </span>
            {/if}

            <span
              class="ld-pill border {hub.key_injection_available
                ? 'border-emerald-500/30 bg-emerald-500/12 text-ok'
                : 'border-amber-500/30 bg-amber-500/12 text-warn'}"
            >
              {hub.key_injection_available
                ? `自动上屏：${hub.key_injection_backend}`
                : `剪贴板直传：${hub.key_injection_backend}`}
            </span>
          </div>

          <!-- 3 Crisp Scannable Capabilities -->
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div class="ld-sub-tile p-3.5 space-y-1">
              <div class="text-sm font-semibold text-ink">1. 语音与手机打字</div>
              <p class="text-xs text-ink-muted leading-relaxed">
                用手机搜狗 / 讯飞语音直接打字，点发送瞬间填入 Deck 输入框。
              </p>
            </div>
            <div class="ld-sub-tile p-3.5 space-y-1">
              <div class="text-sm font-semibold text-ink">2. 手机遥控快捷键</div>
              <p class="text-xs text-ink-muted leading-relaxed">
                内置回车、退格、方向键、Ctrl+C/V 与 Konsole 终端粘贴模式。
              </p>
            </div>
            <div class="ld-sub-tile p-3.5 space-y-1">
              <div class="text-sm font-semibold text-ink">3. 双向剪贴板互传</div>
              <p class="text-xs text-ink-muted leading-relaxed">
                手机一键「拉取 Deck 剪贴板」，立刻把 Deck 上的文字拷回手机。
              </p>
            </div>
          </div>

          <!-- Recent Received Activity & Clipboard Peek -->
          <div class="ld-sub-tile p-4 space-y-2.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-sm font-semibold text-ink flex items-center gap-2">
                <Clipboard class="h-4 w-4 text-accent" />
                <span>
                  实时回执（已接收 {remote?.sent_count ?? 0} 条 · 仅存内存）
                </span>
              </span>
              <button
                type="button"
                onclick={handleReadDeckClipboard}
                disabled={readingClipboard}
                class="ld-btn-ghost rounded-xl px-3 py-1.5 text-xs font-medium text-ink-muted hover:text-ink cursor-pointer"
              >
                {readingClipboard ? "读取中…" : "查看 Deck 剪贴板"}
              </button>
            </div>

            {#if clipboardPreview}
              <div class="rounded-lg border border-border bg-panel px-3 py-2 font-mono text-xs text-ink break-all max-h-24 overflow-auto">
                {clipboardPreview}
              </div>
            {/if}

            {#if (remote?.recent_items.length ?? 0) > 0}
              <div class="space-y-1.5 max-h-28 overflow-auto">
                {#each (remote?.recent_items ?? []).slice(0, 5) as item}
                  <div class="flex items-center justify-between gap-2 text-xs text-ink-muted">
                    <span class="truncate text-ink">{item.preview}</span>
                    <span class="shrink-0 font-mono text-xs text-ink-subtle">
                      {item.injected ? "已上屏" : "剪贴板"} · {formatTimeShort(item.received_at)}
                    </span>
                  </div>
                {/each}
              </div>
            {:else}
              <p class="text-xs text-ink-muted">
                手机扫码发送的文本或快捷键会在这里显示简短回执，关闭服务后自动清空。
              </p>
            {/if}
          </div>
        </div>
      </div>
    </section>
    {/if}

    <!-- ==================== Tab 2: Desktop Mode Fcitx5 + rime-ice Replacement ==================== -->
    {#if imeSubTab === "fcitx5"}
    <section class="ld-glass-card overflow-hidden min-w-0">
      <div class="px-4 py-3.5 border-b border-border/80 flex flex-wrap items-center justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0">
          <div class="rounded-xl p-2.5 bg-emerald-500/15 text-ok shrink-0">
            <Languages class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-sm sm:text-base font-semibold text-ink">
                桌面模式中文输入法替代（Fcitx5 + 雾凇拼音）
              </h2>
              <span class="rounded-md border border-accent/30 bg-accent-soft px-2 py-0.5 text-xs font-medium text-accent">
                Flatpak 沙盒 · SteamOS 更新不丢失
              </span>
            </div>
            <p class="text-sm text-ink-muted mt-0.5 leading-relaxed">
              一键替换系统默认输入法，内置<b class="text-ink">左 Shift 秒切中英文</b>、现代开源雾凇拼音大词库（GitCode 国内加速直连），自动适配 SteamOS X11 与 Plasma 6 Wayland 环境变量及开机自启。
            </p>
          </div>
        </div>

        {#if isFcitx5Installed}
          <div class="flex flex-wrap items-center gap-1.5 shrink-0">
            <button
              type="button"
              onclick={handleRestartDaemon}
              disabled={busyRestart}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <RefreshCw class="h-3.5 w-3.5 {busyRestart ? 'animate-spin' : ''}" />
              <span>重启输入法</span>
            </button>
            <button
              type="button"
              onclick={handleOpenConfigTool}
              disabled={busyConfigTool}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Settings2 class="h-3.5 w-3.5" />
              <span>高级配置</span>
            </button>
            <button
              type="button"
              onclick={() => (showRestoreModal = true)}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium text-danger hover:bg-danger/10 cursor-pointer"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              <span>还原/卸载</span>
            </button>
          </div>
        {/if}
      </div>

      <div class="p-4 space-y-4">
        <!-- Relogin Hint Banner -->
        {#if hub.needs_relogin_hint}
          <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3.5 py-2.5 flex items-start gap-2.5 text-xs text-warn">
            <AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
            <div class="leading-relaxed">
              <b>首次配置提示：</b>Plasma 输入法环境变量已写入 <code class="font-mono text-xs">~/.config/plasma-workspace/env/lindeck-fcitx5.sh</code>。为让浏览器、Steam 与所有桌面窗口全面接管 Fcitx5，请<b>切回游戏模式再切回桌面模式</b>（或重启一次）。
            </div>
          </div>
        {/if}

        <!-- Live Background Setup Progress -->
        {#if taskProgress && (taskProgress.active || taskProgress.error)}
          <div
            class="rounded-xl border p-3.5 space-y-2 {taskProgress.error
              ? 'border-danger/35 bg-danger/10'
              : 'border-accent/35 bg-accent-soft/40'}"
          >
            <div class="flex items-center justify-between gap-2 text-xs">
              <span class="font-medium {taskProgress.error ? 'text-danger' : 'text-ink'}">
                {taskProgress.message}
              </span>
              {#if taskProgress.active}
                <span class="font-mono text-xs text-accent tabular-nums">
                  {Math.round(taskProgress.percent)}%
                </span>
              {/if}
            </div>
            {#if taskProgress.active}
              <div class="h-1.5 w-full rounded-full bg-panel-alt overflow-hidden">
                <div
                  class="h-full rounded-full bg-accent transition-all duration-300"
                  style={`width: ${Math.max(5, Math.min(100, taskProgress.percent))}%`}
                ></div>
              </div>
            {/if}
          </div>
        {/if}

        <!-- Status Pill Row -->
        <div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
          <div class="rounded-xl border border-border/80 bg-panel-alt/50 p-2.5">
            <div class="text-ink-subtle">Fcitx5 主框架</div>
            <div class="mt-0.5 font-semibold {isFcitx5Installed ? 'text-ok' : 'text-warn'}">
              {hub.fcitx5_flatpak_installed
                ? `已安装 (Flatpak · ${hub.fcitx5_flatpak_scope ?? "system"})`
                : hub.fcitx5_native_installed
                  ? "宿主机原生已装"
                  : "未安装"}
            </div>
          </div>
          <div class="rounded-xl border border-border/80 bg-panel-alt/50 p-2.5">
            <div class="text-ink-subtle">中文词库引擎</div>
            <div class="mt-0.5 font-semibold {hub.rime_ice_installed || hub.fcitx5_chinese_addons_installed ? 'text-ok' : 'text-ink-muted'}">
              {hub.rime_ice_installed
                ? `雾凇拼音 (${hub.rime_ice_version ?? "就绪"})`
                : hub.fcitx5_chinese_addons_installed
                  ? "Fcitx5 中文拼音"
                  : "待部署"}
            </div>
          </div>
          <div class="rounded-xl border border-border/80 bg-panel-alt/50 p-2.5">
            <div class="text-ink-subtle">环境变量 & 自启动</div>
            <div class="mt-0.5 font-semibold {hub.env_hook_configured && hub.autostart_configured ? 'text-ok' : 'text-ink-muted'}">
              {hub.env_hook_configured && hub.autostart_configured
                ? `已就绪 (${hub.env_hook_mode.toUpperCase()})`
                : "未配置"}
            </div>
          </div>
          <div class="rounded-xl border border-border/80 bg-panel-alt/50 p-2.5">
            <div class="text-ink-subtle">后台守护状态</div>
            <div class="mt-0.5 font-semibold {hub.fcitx5_running ? 'text-ok' : 'text-ink-muted'}">
              {hub.fcitx5_state_label}
            </div>
          </div>
        </div>

        <!-- One-Click Install / Repair Card -->
        <div class="rounded-xl border border-border/85 bg-panel-alt/45 p-3.5 space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="text-xs font-semibold text-ink flex items-center gap-1.5">
              <Sparkles class="h-3.5 w-3.5 text-accent" />
              <span>{isFcitx5Installed ? "补装 / 更新词库与引擎" : "一键免密码部署中文输入法"}</span>
            </div>
            <span class="text-xs text-ink-subtle">
              开源 GPL-3.0 协议 · 雾凇拼音国内直连镜像优先
            </span>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
            <button
              type="button"
              onclick={() => (setupEngine = "rime_ice")}
              class="rounded-xl border p-2.5 text-left transition-colors cursor-pointer {setupEngine === 'rime_ice'
                ? 'border-accent bg-accent-soft/50'
                : 'border-border bg-panel/60 hover:border-border-strong'}"
            >
              <div class="flex items-center justify-between gap-1">
                <span class="text-xs font-semibold text-ink">雾凇拼音 (Rime)</span>
                <span class="rounded bg-emerald-500/15 px-1.5 py-0.5 text-xs font-medium text-ok">推荐</span>
              </div>
              <p class="text-xs text-ink-muted mt-1 leading-snug">
                现代超大中文词库、智能中英混输、左 Shift 秒切，手感最接近搜狗/微信输入法。
              </p>
            </button>

            <button
              type="button"
              onclick={() => (setupEngine = "pinyin")}
              class="rounded-xl border p-2.5 text-left transition-colors cursor-pointer {setupEngine === 'pinyin'
                ? 'border-accent bg-accent-soft/50'
                : 'border-border bg-panel/60 hover:border-border-strong'}"
            >
              <div class="text-xs font-semibold text-ink">Fcitx5 中文拼音</div>
              <p class="text-xs text-ink-muted mt-1 leading-snug">
                轻量开箱即用（ChineseAddons），支持全拼/双拼/可选云拼音，体积最小。
              </p>
            </button>

            <button
              type="button"
              onclick={() => (setupEngine = "both")}
              class="rounded-xl border p-2.5 text-left transition-colors cursor-pointer {setupEngine === 'both'
                ? 'border-accent bg-accent-soft/50'
                : 'border-border bg-panel/60 hover:border-border-strong'}"
            >
              <div class="text-xs font-semibold text-ink">双引擎全装</div>
              <p class="text-xs text-ink-muted mt-1 leading-snug">
                同时安装雾凇拼音与 Fcitx5 拼音，下方随时一键切换对比手感。
              </p>
            </button>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
            <label class="inline-flex items-center gap-2 text-xs text-ink-muted cursor-pointer">
              <input
                type="checkbox"
                bind:checked={setupWithCoreKeyboard}
                class="rounded border-border accent-accent"
              />
              <span>顺带安装 <b>CoreKeyboard</b> 桌面悬浮软键盘（没带手机时的掌机触屏备用）</span>
            </label>

            <button
              type="button"
              onclick={handleStartSetup}
              disabled={busySetupStart || Boolean(taskProgress?.active)}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium cursor-pointer disabled:opacity-55 shrink-0"
            >
              <Download class="h-3.5 w-3.5" />
              <span>
                {taskProgress?.active
                  ? "正在部署中…"
                  : isFcitx5Installed
                    ? "重新部署 / 补齐组件"
                    : "一键安装并自动配置"}
              </span>
            </button>
          </div>
        </div>

        <!-- Golden Tuning Controls (Instant Hot-Reload) -->
        <div class="rounded-xl border border-border/80 bg-panel-alt/35 p-3.5 space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="text-xs font-semibold text-ink">中英文切换与手感偏好（保存即热生效）</div>
            <button
              type="button"
              onclick={handleApplyConfig}
              disabled={busyApply}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
            >
              <Save class="h-3.5 w-3.5" />
              <span>{busyApply ? "应用中…" : "保存并热生效"}</span>
            </button>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 text-xs">
            <label class="space-y-1">
              <span class="text-xs text-ink-muted block">首选中文引擎</span>
              <select
                bind:value={draftConfig.engine}
                class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
              >
                <option value="rime_ice">雾凇拼音 (Rime)</option>
                <option value="pinyin">Fcitx5 中文拼音</option>
              </select>
            </label>

            <label class="space-y-1">
              <span class="text-xs text-ink-muted block">左 Shift 切中英文</span>
              <select
                bind:value={draftConfig.shift_toggle_mode}
                class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
              >
                <option value="commit_code">秒切 · 上屏字母（推荐）</option>
                <option value="commit_text">秒切 · 上屏汉字</option>
                <option value="disabled">仅 Ctrl+Space 切换</option>
              </select>
            </label>

            <label class="space-y-1">
              <span class="text-xs text-ink-muted block">每页候选词数量</span>
              <select
                bind:value={draftConfig.candidate_page_size}
                class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
              >
                <option value={5}>5 个（大字防误触）</option>
                <option value={7}>7 个（推荐均衡）</option>
                <option value={9}>9 个（高效选词）</option>
              </select>
            </label>

            <label class="space-y-1">
              <span class="text-xs text-ink-muted block">候选框字号（掌机适配）</span>
              <select
                bind:value={draftConfig.font_size}
                class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
              >
                <option value={12}>12 pt（紧凑）</option>
                <option value={13}>13 pt（Steam Deck 推荐）</option>
                <option value={15}>15 pt（大号易读）</option>
                <option value={17}>17 pt（超大号）</option>
              </select>
            </label>
          </div>

          <div class="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-ink-muted pt-1">
            <label class="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={draftConfig.traditional_chinese} class="accent-accent" />
              <span>繁体中文输出</span>
            </label>
            <label class="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={draftConfig.vertical_candidates} class="accent-accent" />
              <span>竖排候选栏</span>
            </label>
            <label class="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={draftConfig.enable_cloud_pinyin} class="accent-accent" />
              <span>Fcitx5 拼音启用云候选</span>
            </label>
            <label class="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={draftConfig.auto_paste_terminal_mode} class="accent-accent" />
              <span>手机扫码默认终端粘贴 (Ctrl+Shift+V)</span>
            </label>
          </div>

          <!-- Instant Live Test Input -->
          <div class="pt-2 border-t border-border/60 flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
            <input
              type="text"
              bind:value={testInputText}
              placeholder={'现场测试输入框：按 Ctrl+Space 唤醒中文，单按左 Shift 秒切中英，或直接用手机扫码往这里发字…'}
              class="flex-1 rounded-xl border border-border bg-panel px-3 py-2 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
            />
            {#if testInputText}
              <button
                type="button"
                onclick={() => (testInputText = "")}
                class="ld-btn-ghost rounded-xl px-3 py-2 text-xs text-ink-muted cursor-pointer shrink-0"
              >
                清空测试
              </button>
            {/if}
          </div>
        </div>

        <!-- CoreKeyboard Floating Desktop Touch Keyboard Bar -->
        <div class="rounded-xl border border-border/80 bg-panel-alt/40 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
          <div class="min-w-0">
            <div class="text-xs font-medium text-ink flex items-center gap-1.5">
              <Keyboard class="h-3.5 w-3.5 text-accent" />
              <span>桌面模式触屏备用软键盘：CoreKeyboard (Flatpak)</span>
              {#if hub.corekeyboard_installed}
                <span class="rounded bg-emerald-500/15 px-1.5 py-0.5 text-xs text-ok">已安装</span>
              {/if}
            </div>
            <p class="text-sm leading-relaxed text-ink-muted mt-0.5">
              当桌面模式下 Steam + X 弹不出来、手边又没带手机时，可一键唤出独立的开源浮动触摸键盘。
            </p>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            {#if hub.corekeyboard_installed}
              <button
                type="button"
                onclick={() => handleCoreKeyboard("launch")}
                disabled={busyCoreKeyboard}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <Keyboard class="h-3.5 w-3.5" />
                <span>{busyCoreKeyboard ? "唤起中…" : "立即唤起软键盘"}</span>
              </button>
            {:else}
              <button
                type="button"
                onclick={() => handleCoreKeyboard("install")}
                disabled={busyCoreKeyboard}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-accent cursor-pointer disabled:opacity-55"
              >
                <Download class="h-3.5 w-3.5" />
                <span>{busyCoreKeyboard ? "安装中…" : "一键安装 CoreKeyboard"}</span>
              </button>
            {/if}
          </div>
        </div>
      </div>
    </section>
    {/if}

    <!-- ==================== Tab 3: Gaming Mode Steam + X Optimization & Better Keyboard ==================== -->
    {#if imeSubTab === "gamemode"}
    <section class="ld-glass-card p-5 space-y-4 min-w-0">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0">
          <div class="rounded-xl p-2.5 bg-purple-500/15 text-purple-400 shrink-0">
            <Gamepad2 class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-sm font-semibold text-ink">
                游戏模式虚拟键盘优化 & Better Keyboard 插件联动
              </h2>
              {#if hub.better_keyboard_installed}
                <span class="rounded-md border border-emerald-500/30 bg-emerald-500/12 px-2 py-0.5 text-xs font-medium text-ok">
                  Better Keyboard 已安装
                </span>
              {:else}
                <span class="rounded-md border border-border bg-panel-alt px-2 py-0.5 text-xs text-ink-muted">
                  Decky 商店可一键装
                </span>
              {/if}
            </div>
            <p class="text-sm text-ink-muted mt-0.5 leading-relaxed">
              说明：游戏模式（Gamescope）的 <code class="font-mono">Steam + X</code> 软键盘是 Valve 闭源内置组件，第三方无法直接删除替换。但配合以下实操设置与开源插件，可以大幅改善中英文切换、遮挡与选词体验：
            </p>
          </div>
        </div>

        {#if onNavigateGameMode}
          <button
            type="button"
            onclick={() => onNavigateGameMode?.()}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-accent cursor-pointer shrink-0"
          >
            <span>
              {hub.better_keyboard_installed ? "在游戏模式插件中管理" : "去商店一键装 Better Keyboard"}
            </span>
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
        {/if}
      </div>

      <div class="grid grid-cols-1 md:grid-cols-3 gap-2.5 text-xs">
        <div class="rounded-xl border border-border/80 bg-panel-alt/45 p-3 space-y-1">
          <div class="font-semibold text-ink">防遮挡神器：Menu (☰) 键秒挪键盘</div>
          <p class="text-ink-muted leading-relaxed">
            游戏模式按 <code class="font-mono text-ink">Steam + X</code> 呼出软键盘挡住输入框时，直接按右上角 <b>Menu (☰) 键</b>即可瞬间将键盘切换到屏幕顶部或底部。
          </p>
        </div>
        <div class="rounded-xl border border-border/80 bg-panel-alt/45 p-3 space-y-1">
          <div class="font-semibold text-ink">一键切中英：只保留 2 种键盘布局</div>
          <p class="text-ink-muted leading-relaxed">
            打开游戏模式 <b>设置 → 键盘 → 当前键盘</b>，只勾选「英语」与「简体中文」两项，之后点左下角地球仪（或快捷切换键）只需按一下就能在中英文之间来回切换，不再乱跳。
          </p>
        </div>
        <div class="rounded-xl border border-border/80 bg-panel-alt/45 p-3.5 space-y-1.5">
          <div class="text-sm font-semibold text-ink">Better Keyboard（外接键盘必备）</div>
          <p class="text-xs text-ink-body leading-relaxed">
            已内置于 LinDeck 插件商店：接蓝牙/USB 键盘在游戏模式打中文时，支持<b>左 Shift 秒切中英</b>、数字键直接选词、紧凑模式隐藏大键盘，不再挡画面。
          </p>
        </div>
      </div>
    </section>
    {/if}

    <!-- ==================== Card 4: Collapsible Diagnostics ==================== -->
    <section class="ld-glass-card overflow-hidden min-w-0">
      <button
        type="button"
        onclick={() => (showDiagnostics = !showDiagnostics)}
        class="w-full px-4 py-3 flex items-center justify-between gap-2 text-left cursor-pointer hover:bg-panel-alt/40 transition-colors"
      >
        <span class="inline-flex items-center gap-2 text-xs font-semibold text-ink">
          <Stethoscope class="h-4 w-4 text-accent" />
          <span>输入法环境健康诊断清单（{hub.diagnostics.length} 项）</span>
        </span>
        {#if showDiagnostics}
          <ChevronUp class="h-4 w-4 text-ink-muted" />
        {:else}
          <ChevronDown class="h-4 w-4 text-ink-muted" />
        {/if}
      </button>

      {#if showDiagnostics}
        <div class="px-4 pb-4 space-y-2 border-t border-border/60 pt-3">
          {#each hub.diagnostics as item}
            <div class="rounded-xl border border-border/75 bg-panel-alt/40 px-3 py-2 flex items-start gap-2.5 text-xs">
              {#if item.severity === "ok"}
                <CheckCircle2 class="h-4 w-4 text-ok shrink-0 mt-0.5" />
              {:else if item.severity === "warn"}
                <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              {:else}
                <Info class="h-4 w-4 text-accent shrink-0 mt-0.5" />
              {/if}
              <div class="min-w-0">
                <div class="font-medium text-ink">{item.title}</div>
                <p class="text-ink-muted mt-0.5 leading-snug">{item.detail}</p>
              </div>
            </div>
          {/each}
          <div class="text-xs text-ink-subtle flex items-center gap-1.5 pt-1">
            <ShieldCheck class="h-3.5 w-3.5 text-ok shrink-0" />
            <span>所有配置文件均原子写入用户目录（~/.config 与 ~/.var/app/org.fcitx.Fcitx5），零系统只读分区修改，随时可一键还原。</span>
          </div>
        </div>
      {/if}
    </section>
  {/if}
</div>

<!-- Restore / Uninstall Confirmation Modal -->
{#if showRestoreModal}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="还原或卸载桌面中文输入法"
  >
    <button
      type="button"
      aria-label="关闭确认弹窗"
      onclick={() => (showRestoreModal = false)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-md p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-2.5">
          <div class="rounded-xl p-2 bg-danger/15 text-danger shrink-0">
            <Trash2 class="h-4 w-4" />
          </div>
          <div>
            <h3 class="text-sm font-semibold text-ink">还原 / 卸载桌面输入法</h3>
            <p class="text-sm text-ink-muted mt-0.5 leading-relaxed">
              默认仅移除 LinDeck 写入的环境变量脚本、自启动项与 Wayland KWin 钩子，立即恢复系统原始行为。
            </p>
          </div>
        </div>
        <button
          type="button"
          onclick={() => (showRestoreModal = false)}
          class="ld-btn-ghost rounded-lg p-1 text-ink-muted cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="space-y-2 text-xs text-ink-muted">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={restoreRemoveFlatpak} class="accent-danger" />
          <span>同时卸载 Flatpak 版 <code class="font-mono text-ink">org.fcitx.Fcitx5</code> 及插件</span>
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={restoreRemoveRimeData} class="accent-danger" />
          <span>同时删除已下载的雾凇拼音词库目录</span>
        </label>
      </div>

      <div class="flex items-center justify-end gap-2 pt-2 border-t border-border/70">
        <button
          type="button"
          onclick={() => (showRestoreModal = false)}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          onclick={handleConfirmRestore}
          disabled={busyRestore}
          class="rounded-xl bg-danger px-4 py-1.5 text-xs font-medium text-white hover:opacity-90 cursor-pointer disabled:opacity-55"
        >
          {busyRestore ? "正在还原…" : "确认还原"}
        </button>
      </div>
    </div>
  </div>
{/if}
