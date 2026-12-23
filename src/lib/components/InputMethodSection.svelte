<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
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
    Globe,
    Info,
    Keyboard,
    Languages,
    Power,
    QrCode,
    RefreshCw,
    RotateCcw,
    Save,
    Send,
    Settings2,
    ShieldCheck,
    Smartphone,
    Sparkles,
    Stethoscope,
    Trash2,
    Wifi,
    Wrench,
    X,
  } from "lucide-svelte";
  import { formatTimeShort } from "../format";
  import {
    applyImeConfig,
    clearRemoteInputHistory,
    configureChromiumWaylandIme,
    configureSteamKeyboard,
    deployRimeSchema,
    getImeTaskProgress,
    getRemoteInputStatus,
    inspectImeHub,
    inspectSteamKeyboard,
    manageCorekeyboard,
    openFcitx5Configtool,
    readDeckClipboard,
    restartImeDaemon,
    startImeSetup,
    startRemoteInputServer,
    stopRemoteInputServer,
    uninstallOrRestoreIme,
    writeDeckClipboard,
    type ImeHubOverview,
    type ImeTaskProgress,
    type ImeUserConfig,
    type RemoteInputStatus,
    type SteamKeyboardAction,
    type SteamKeyboardReport,
  } from "../ime_api";
  import { portal } from "../portal";
  import { toast } from "../toast.svelte";
  import TouchKeyboard from "./TouchKeyboard.svelte";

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
  let busyClearHistory = $state<boolean>(false);
  let remotePollTimer: ReturnType<typeof setInterval> | null = null;
  let phoneTestInput = $state<string>("");
  let clipboardDraft = $state<string>("");
  let readingClipboard = $state<boolean>(false);
  let writingClipboard = $state<boolean>(false);

  // One-click Fcitx5 + rime-ice installer state
  let setupEngine = $state<"rime_ice" | "pinyin" | "both">("rime_ice");
  let setupWithCoreKeyboard = $state<boolean>(false);
  let showInstallerPanel = $state<boolean>(false);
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
    chromium_wayland_ime_flags: false,
  });
  let busyApply = $state<boolean>(false);
  let busyRestart = $state<boolean>(false);
  let busyDeployRime = $state<boolean>(false);
  let busyChromiumFlags = $state<boolean>(false);
  let busyConfigTool = $state<boolean>(false);
  let busyCoreKeyboard = $state<boolean>(false);

  // Live IME composition test area state (Tab 2)
  let testInputText = $state<string>("");
  let imeComposing = $state<boolean>(false);
  let imeComposingText = $state<string>("");
  let imeCommitCount = $state<number>(0);

  let imeSubTab = $state<"touch" | "phone" | "fcitx5" | "gamemode">("touch");

  // Collapsible panels & Restore modal
  let showAppGuide = $state<boolean>(false);
  let showDiagnostics = $state<boolean>(false);
  let showRestoreModal = $state<boolean>(false);
  let restoreRemoveFlatpak = $state<boolean>(false);
  let restoreRemoveRimeData = $state<boolean>(false);
  let busyRestore = $state<boolean>(false);

  // Both tabs share one manual Steam keyboard check, independent of the desktop IME status.
  let tabs: HTMLDivElement;
  let keyboardReport = $state<SteamKeyboardReport | null>(null);
  let keyboardBusy = $state<"check" | SteamKeyboardAction | null>(null);
  let keyboardConfirm = $state<SteamKeyboardAction | null>(null);
  let keyboardNotice = $state("");
  let keyboardError = $state("");
  let keyboardBlocked = $derived(Boolean(
    keyboardBusy || busySetupStart || taskProgress?.active || busyApply || busyRestart ||
    busyDeployRime || busyRestore || busyConfigTool || busyChromiumFlags
  ));
  let daemonAction = $derived(hub?.is_wayland && hub.kwin_wayland_ime_configured ? "重载" : "重启");
  const keyboardLabels: Record<SteamKeyboardReport["state"], string> = {
    ready: "系统拼音已注册",
    conflict: "IBus 接口冲突",
    relogin: "需重新进入桌面",
    inactive: "系统 IBus 未运行",
    stale: "IBus 连接记录已失效",
    missing: "缺少系统组件",
    unknown: "无法确认",
    unsupported: "当前环境不支持",
  };
  const keyboardActions = {
    isolate: {
      title: "分开使用 Fcitx5 和 IBus",
      confirm: "确认分开使用",
      detail: "仅停用 Fcitx5 的 IBus 兼容接口，保留桌面 Rime 和 KWin 设置。依赖此接口的其他应用可能受影响。重新进入桌面后生效，可在这里还原。",
    },
    start: {
      title: "本次启动系统 IBus",
      confirm: "确认启动",
      detail: "仅为当前用户会话启动系统 ibus-daemon，不接管 XIM，也不改自启动设置。启动后将自动复检。",
    },
    repair_stale: {
      title: "修复 IBus 连接",
      confirm: "确认备份并修复",
      detail: "将当前桌面的失效记录移至 ~/.local/state/lindeck/ibus-recovery，再启动用户 IBus 服务并复检拼音。保留 Rime 和 KWin 设置。失败时尝试放回原记录，不覆盖新文件。",
    },
    restore: {
      title: "还原兼容接口",
      confirm: "确认还原",
      detail: "恢复调整前的 Fcitx5 IBus 兼容设置，需重新登录桌面。Steam + X 中文键盘可能再次提示加入预览通道。",
    },
  } satisfies Record<SteamKeyboardAction, { title: string; confirm: string; detail: string }>;

  function resetKeyboardCheck() {
    keyboardReport = null;
    keyboardConfirm = null;
    keyboardNotice = "";
    keyboardError = "";
  }

  async function checkSteamKeyboard() {
    if (keyboardBlocked) return;
    resetKeyboardCheck();
    keyboardBusy = "check";
    try {
      keyboardReport = await inspectSteamKeyboard();
    } catch (e) {
      keyboardError = `无法检查 Steam 软键盘。\n${String(e)}`;
    } finally {
      keyboardBusy = null;
    }
  }

  async function confirmSteamKeyboardAction() {
    const action = keyboardConfirm;
    if (!action || keyboardBlocked || !keyboardReport) return;
    if (action === "restore" ? !keyboardReport.can_restore : keyboardReport.action !== action) return;
    keyboardBusy = action;
    resetKeyboardCheck();
    try {
      const res = await configureSteamKeyboard(action);
      const message = [res.message, res.detail].filter(Boolean).join(" ");
      if (!res.ok) {
        keyboardError = message || "操作未完成，请重新检查。";
        return;
      }
      keyboardNotice = message;
      if (action === "start" || action === "repair_stale") {
        keyboardBusy = "check";
        keyboardReport = await inspectSteamKeyboard();
      } else {
        keyboardNotice += " 请先保存工作，切到游戏模式再返回桌面，然后在这里重新检查。";
      }
    } catch (e) {
      keyboardError = `${keyboardNotice ? "自动复检失败" : "操作未完成"}，请重新检查。\n${String(e)}`;
    } finally {
      keyboardBusy = null;
    }
  }

  async function showPhoneClipboard() {
    keyboardConfirm = null;
    imeSubTab = "phone";
    await tick();
    tabs?.scrollIntoView({ block: "start" });
  }

  let isFcitx5Installed = $derived(
    Boolean(hub?.fcitx5_flatpak_installed || hub?.fcitx5_native_installed),
  );
  let remote = $derived<RemoteInputStatus | null>(hub?.remote ?? null);

  let hasUnsavedConfig = $derived.by<boolean>(() => {
    if (!hub) return false;
    const c = hub.config;
    return (
      draftConfig.engine !== c.engine ||
      draftConfig.shift_toggle_mode !== c.shift_toggle_mode ||
      draftConfig.candidate_page_size !== c.candidate_page_size ||
      draftConfig.traditional_chinese !== c.traditional_chinese ||
      draftConfig.enable_cloud_pinyin !== c.enable_cloud_pinyin ||
      draftConfig.vertical_candidates !== c.vertical_candidates ||
      draftConfig.font_size !== c.font_size ||
      draftConfig.auto_paste_terminal_mode !== c.auto_paste_terminal_mode ||
      draftConfig.chromium_wayland_ime_flags !== c.chromium_wayland_ime_flags
    );
  });

  let diagWarnCount = $derived(
    (hub?.diagnostics ?? []).filter((d) => d.severity === "warn").length,
  );

  let envStartupReady = $derived.by<boolean>(() => {
    if (!hub) return false;
    if (hub.is_wayland) {
      return (
        hub.env_hook_configured &&
        hub.kwin_wayland_ime_configured &&
        !hub.wayland_autostart_conflict
      );
    }
    return hub.env_hook_configured && hub.autostart_configured;
  });

  function formatClockShort(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return formatTimeShort(iso);
    return d.toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hour12: false,
    });
  }

  function reconcileSelectedIp(status: RemoteInputStatus) {
    const ips = status.available_ips ?? [];
    if (ips.length === 0) {
      selectedLanIp = "";
      return;
    }
    if (status.selected_ip && ips.some((c) => c.ip === status.selected_ip)) {
      selectedLanIp = status.selected_ip;
      return;
    }
    if (!selectedLanIp || !ips.some((c) => c.ip === selectedLanIp)) {
      selectedLanIp = ips[0].ip;
    }
  }

  function syncDraftFromHub(ov: ImeHubOverview, forceConfig = false) {
    if (forceConfig || !hasUnsavedConfig) {
      draftConfig = { ...ov.config };
    }
    reconcileSelectedIp(ov.remote);
    if (ov.task && (ov.task.active || ov.task.message || ov.task.error)) {
      taskProgress = ov.task;
    }
    if (!ov.fcitx5_flatpak_installed && !ov.fcitx5_native_installed) {
      showInstallerPanel = true;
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
            showInstallerPanel = false;
          }
          await refreshHub(false, true);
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
        reconcileSelectedIp(status);
        if (!status.running) {
          stopRemotePoller();
        }
      } catch {
        // ignore transient poll error
      }
    }, 1500);
  }

  async function refreshHub(showToast = false, forceConfig = false) {
    loading = true;
    try {
      const ov = await inspectImeHub();
      if (destroyed) return;
      const firstLoad = hub === null;
      hub = ov;
      syncDraftFromHub(ov, firstLoad || forceConfig);
      if (ov.task.active) {
        showInstallerPanel = true;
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
    void refreshHub(false, true);
  });

  onDestroy(() => {
    destroyed = true;
    stopTaskPoller();
    stopRemotePoller();
  });

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") keyboardConfirm = null;
    if (e.key === "Escape" && showRestoreModal && !busyRestore) {
      showRestoreModal = false;
    }
  }

  // ==================== Remote Phone QR Keyboard Handlers ====================

  async function handleStartRemote(rotateNotice = false) {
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
      reconcileSelectedIp(status);
      startRemotePoller();
      toast.ok(
        rotateNotice
          ? "已更换新配对令牌与二维码，请重新扫码连接"
          : "手机扫码远程键盘已开启：用微信或系统相机扫码即可中文/语音直输",
      );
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
      reconcileSelectedIp(status);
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
      await handleStartRemote(false);
    }
  }

  async function handleToggleTerminalDefault(checked: boolean) {
    draftConfig.auto_paste_terminal_mode = checked;
    if (remote?.running) {
      await handleStartRemote(false);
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

  async function handleClearRemoteHistory() {
    if (busyClearHistory) return;
    busyClearHistory = true;
    try {
      const status = await clearRemoteInputHistory();
      if (hub) {
        hub = { ...hub, remote: status };
      }
      toast.info("已清空远程输入回执记录");
    } catch (e) {
      toast.error(`清空回执失败：${String(e)}`);
    } finally {
      busyClearHistory = false;
    }
  }

  async function handleReadDeckClipboard() {
    if (readingClipboard) return;
    readingClipboard = true;
    try {
      const text = await readDeckClipboard();
      clipboardDraft = text;
      toast.info(text ? "已拉取当前 Steam Deck 剪贴板" : "当前 Steam Deck 剪贴板为空");
    } catch (e) {
      toast.error(`读取剪贴板失败：${String(e)}`);
    } finally {
      readingClipboard = false;
    }
  }

  async function handleWriteDeckClipboard() {
    if (writingClipboard) return;
    if (!clipboardDraft) {
      toast.warn("请先输入要写入 Steam Deck 剪贴板的文字");
      return;
    }
    writingClipboard = true;
    try {
      const backend = await writeDeckClipboard(clipboardDraft);
      toast.ok(`已写入 Steam Deck 剪贴板（${backend}），手机端可直接拉取`);
    } catch (e) {
      toast.error(`写入剪贴板失败：${String(e)}`);
    } finally {
      writingClipboard = false;
    }
  }

  // ==================== Fcitx5 + rime-ice Handlers ====================

  async function handleStartSetup() {
    if (keyboardBlocked) return;
    resetKeyboardCheck();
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
    if (keyboardBlocked) return;
    resetKeyboardCheck();
    busyApply = true;
    try {
      const res = await applyImeConfig(draftConfig);
      toast.ok(res.detail ? `${res.message}（${res.detail}）` : res.message);
      await refreshHub(false, true);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`保存输入法配置失败：${String(e)}`);
    } finally {
      busyApply = false;
    }
  }

  async function handleRestartDaemon() {
    if (keyboardBlocked) return;
    resetKeyboardCheck();
    busyRestart = true;
    try {
      const res = await restartImeDaemon();
      if (res.ok) toast.ok(res.message);
      else toast.warn(res.message);
      await refreshHub(false, false);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`${daemonAction} Fcitx5 失败：${String(e)}`);
    } finally {
      busyRestart = false;
    }
  }

  async function handleDeployRime() {
    if (busyDeployRime) return;
    busyDeployRime = true;
    try {
      const res = await deployRimeSchema();
      toast.ok(res.message);
      await refreshHub(false, false);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`部署 Rime 词库失败：${String(e)}`);
    } finally {
      busyDeployRime = false;
    }
  }

  async function handleToggleChromiumFlags(enable: boolean) {
    if (busyChromiumFlags) return;
    busyChromiumFlags = true;
    try {
      const res = await configureChromiumWaylandIme(enable);
      toast.ok(res.detail ? `${res.message}：${res.detail}` : res.message);
      await refreshHub(false, true);
    } catch (e) {
      toast.error(`配置浏览器 Wayland 输入法失败：${String(e)}`);
    } finally {
      busyChromiumFlags = false;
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

  async function handleCoreKeyboard(action: "install" | "launch" | "uninstall") {
    if (busyCoreKeyboard) return;
    busyCoreKeyboard = true;
    try {
      const res = await manageCorekeyboard(action);
      toast.ok(res.message);
      if (action === "install" || action === "uninstall") {
        await refreshHub(false, false);
      }
    } catch (e) {
      const label = action === "install" ? "安装" : action === "uninstall" ? "卸载" : "唤起";
      toast.error(`${label} CoreKeyboard 失败：${String(e)}`);
    } finally {
      busyCoreKeyboard = false;
    }
  }

  async function handleConfirmRestore() {
    if (keyboardBlocked) return;
    resetKeyboardCheck();
    busyRestore = true;
    try {
      const res = await uninstallOrRestoreIme(restoreRemoveFlatpak, restoreRemoveRimeData);
      toast.ok(res.message);
      showRestoreModal = false;
      await refreshHub(false, true);
      onStatusUpdated?.();
    } catch (e) {
      toast.error(`还原失败：${String(e)}`);
    } finally {
      busyRestore = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#snippet steamKeyboardHelp()}
  <section aria-label="Steam + X 中文键盘排障" class="rounded-xl border border-accent/35 bg-accent-soft/45 px-3.5 py-3 space-y-2.5 text-xs">
    <div class="flex flex-wrap items-center gap-3">
      <div class="flex-1 min-w-[230px] space-y-1">
        <h3 class="flex flex-wrap items-center gap-1.5 font-semibold text-ink">
          <Keyboard class="h-4 w-4 text-accent shrink-0" />
          Steam + X 中文键盘提示「加入预览通道」？
        </h3>
        <p class="text-ink-body leading-relaxed">
          通常是 Steam 找不到系统 IBus 拼音。桌面 Rime 可单独运行，先保留稳定版并检查。
        </p>
      </div>
      <button
        type="button"
        onclick={checkSteamKeyboard}
        disabled={keyboardBlocked}
        class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-2 font-semibold cursor-pointer disabled:opacity-55"
      >
        {#if keyboardBusy}
          <RefreshCw class="h-3.5 w-3.5 animate-spin" />
          {keyboardBusy === "check" ? "检查中…" : keyboardBusy === "repair_stale" ? "正在修复并复检…" : "处理中…"}
        {:else}
          <Stethoscope class="h-3.5 w-3.5" />
          {keyboardReport || keyboardNotice || keyboardError ? "重新检查" : "检查 Steam 软键盘"}
        {/if}
      </button>
    </div>

    <div aria-live="polite" class="space-y-2 empty:hidden">
      {#if keyboardNotice}
        <p class="leading-relaxed text-ink-body break-words">{keyboardNotice}</p>
      {/if}
      {#if keyboardError}
        <p class="leading-relaxed text-danger whitespace-pre-line break-words">{keyboardError}</p>
      {/if}
      {#if keyboardReport}
        {@const report = keyboardReport}
        <div class="border-t border-border/70 pt-2 space-y-1.5">
          <p class="leading-relaxed text-ink-body break-words">
            <strong class="mr-1.5 {report.state === 'ready' ? 'text-ok' : 'text-warn'}">{keyboardLabels[report.state]}</strong>
            {report.message}
          </p>
          {#if report.state !== "unsupported"}
            <div class="flex flex-wrap gap-x-4 gap-y-1 text-ink-muted">
              <span>系统 IBus · {report.ibus_present ? "已安装" : "未检测到"}</span>
              <span>pinyin · {report.pinyin_registered ? "已注册" : report.pinyin_installed ? "已安装，未确认注册" : "未检测到"}</span>
              <span>Fcitx5 兼容接口 · {report.fcitx_owns_ibus ? "正占用 IBus" : report.ibus_frontend === null ? "状态未知" : report.ibus_frontend ? "已启用" : "已停用"}</span>
            </div>
          {/if}
          {#if report.state === "ready"}
            <p class="text-ink-body leading-relaxed">
              点入文本框，按 Steam + X，点地球仪选「简体中文」并试打 nihao。若仍报错，请保存工作并重启 Steam 后再试。
            </p>
          {/if}
        </div>
      {/if}
    </div>

    {#if keyboardReport && !keyboardBusy}
      {@const action = keyboardReport.action}
      {#if keyboardConfirm}
        {@const info = keyboardActions[keyboardConfirm]}
        <div class="rounded-lg border border-warn/40 bg-warn/10 px-3 py-2.5 space-y-2">
          <p class="text-ink leading-relaxed">{info.detail}</p>
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={confirmSteamKeyboardAction}
              disabled={keyboardBlocked}
              class="ld-btn-pri rounded-lg px-3 py-2 font-semibold cursor-pointer disabled:opacity-55"
            >{info.confirm}</button>
            <button type="button" onclick={() => (keyboardConfirm = null)} class="ld-btn-ghost rounded-lg px-3 py-2 cursor-pointer">
              取消
            </button>
          </div>
        </div>
      {:else if action !== "none" || keyboardReport.can_restore}
        <div class="flex items-center gap-2 flex-wrap">
          {#if action !== "none"}
            <button
              type="button"
              onclick={() => (keyboardConfirm = action)}
              disabled={keyboardBlocked}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-2 font-semibold cursor-pointer disabled:opacity-55"
            >
              <Wrench class="h-3.5 w-3.5" />
              {keyboardActions[action].title}
            </button>
          {/if}
          {#if keyboardReport.can_restore}
            <button
              type="button"
              onclick={() => (keyboardConfirm = "restore")}
              disabled={keyboardBlocked}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-3 py-2 cursor-pointer disabled:opacity-55"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              {keyboardActions.restore.title}
            </button>
          {/if}
        </div>
      {/if}
    {/if}
    {#if keyboardReport || keyboardNotice || keyboardError}
      <div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-ink-muted">
        <span>临时输入可用地球仪切到英语，或用手机发送中文后粘贴。</span>
        <button type="button" onclick={showPhoneClipboard} class="inline-flex items-center gap-1 text-accent font-medium cursor-pointer hover:underline">
          <Smartphone class="h-3.5 w-3.5" />
          打开手机剪贴板
          <ArrowRight class="h-3.5 w-3.5" />
        </button>
      </div>
    {/if}
  </section>
{/snippet}

<div class="space-y-4 min-w-0">
  <!-- Focused Sub-Tab & Telemetry Strip -->
  <div bind:this={tabs} class="ld-glass-card px-4 py-3 flex flex-wrap items-center justify-between gap-3">
    <div class="ld-seg inline-flex flex-wrap items-center gap-1" role="tablist" aria-label="输入助手功能切换">
      <button
        type="button"
        role="tab"
        aria-selected={imeSubTab === "touch"}
        onclick={() => { keyboardConfirm = null; imeSubTab = "touch"; }}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition-colors {imeSubTab === 'touch'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Keyboard class="h-3.5 w-3.5 {imeSubTab === 'touch' ? 'text-accent' : ''}" />
        <span>掌机触屏键盘</span>
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={imeSubTab === "phone"}
        onclick={showPhoneClipboard}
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
        onclick={() => { keyboardConfirm = null; imeSubTab = "fcitx5"; }}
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
        onclick={() => { keyboardConfirm = null; imeSubTab = "gamemode"; }}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition-colors {imeSubTab === 'gamemode'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Gamepad2 class="h-3.5 w-3.5 {imeSubTab === 'gamemode' ? 'text-accent' : ''}" />
        <span>软键盘与游戏模式</span>
      </button>
    </div>

    <div class="flex flex-wrap items-center gap-2 shrink-0">
      {#if hub}
        <span class="text-xs font-mono text-ink-muted hidden xl:inline">
          {hub.is_wayland ? "Wayland" : hub.session_type.toUpperCase()} · 桌面 Fcitx5 {hub.fcitx5_state_label}
        </span>
      {/if}
      <button
        type="button"
        onclick={() => refreshHub(true, false)}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新状态</span>
      </button>
    </div>
  </div>

  {#if imeSubTab === "touch"}
    <TouchKeyboard />
  {:else if loading && !hub}
    <div class="ld-glass-card p-6 text-sm text-ink-muted flex items-center gap-2.5">
      <RefreshCw class="h-4 w-4 animate-spin text-accent" />
      <span>正在探测输入法、剪贴板与局域网打字通道…</span>
    </div>
  {:else if hub}
    <!-- ==================== Tab 1: Phone QR Remote Chinese Keyboard ==================== -->
    {#if imeSubTab === "phone"}
      <section class="ld-glass-card overflow-hidden min-w-0">
        <div class="px-5 py-4 border-b border-border/80 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3.5 min-w-0 flex-1">
            <div class="rounded-xl p-2.5 bg-accent-soft text-accent shrink-0">
              <Smartphone class="h-5 w-5" />
            </div>
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="ld-section-title">手机扫码远程中文键盘 & 双向剪贴板</h2>
                <span class="ld-pill border border-ok/35 bg-ok/12 text-ok">
                  掌机免外设首选
                </span>
              </div>
              <p class="text-sm text-ink-muted mt-0.5 leading-relaxed">
                在同一可信局域网内开启扫码打字，用手机发送中文或语音听写结果。若无法自动上屏，请在目标输入框中粘贴。
              </p>
            </div>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            {#if remote?.running}
              <button
                type="button"
                onclick={() => handleStartRemote(true)}
                disabled={busyRemote}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
                title="作废当前二维码并生成全新 256 位令牌"
              >
                <RefreshCw class="h-3.5 w-3.5" />
                <span>更换令牌</span>
              </button>
              <button
                type="button"
                onclick={handleStopRemote}
                disabled={busyRemote}
                class="inline-flex items-center gap-1.5 rounded-xl border border-danger/35 bg-danger/10 px-4 py-2 text-sm font-semibold text-danger hover:bg-danger/18 transition-colors cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                <Power class="h-4 w-4" />
                <span>{busyRemote ? "关闭中…" : "停止服务"}</span>
              </button>
            {:else}
              <button
                type="button"
                onclick={() => handleStartRemote(false)}
                disabled={busyRemote}
                class="ld-btn-pri inline-flex items-center gap-2 rounded-xl px-4 py-2.5 text-sm font-semibold cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                <QrCode class="h-4 w-4" />
                <span>{busyRemote ? "启动中…" : "开启手机扫码打字"}</span>
              </button>
            {/if}
          </div>
        </div>

        <div class="p-5 grid grid-cols-1 lg:grid-cols-[264px_1fr] gap-5 items-start">
          <!-- Left QR Code Display -->
          <div class="ld-sub-tile p-4 flex flex-col items-center justify-center gap-3">
            {#if remote?.running && remote.qr_svg_path && remote.qr_size > 0}
              <div class="rounded-xl bg-white p-2.5 shadow-sm">
                <svg
                  viewBox={`0 0 ${remote.qr_size} ${remote.qr_size}`}
                  shape-rendering="crispEdges"
                  class="h-48 w-48 block"
                  role="img"
                  aria-label="手机扫码打开远程中文键盘二维码"
                >
                  <rect width={remote.qr_size} height={remote.qr_size} fill="#ffffff" />
                  <path d={remote.qr_svg_path} fill="#0f172a" />
                </svg>
              </div>
              <div class="text-center space-y-1.5 w-full">
                <div class="text-xs font-semibold text-ok flex items-center justify-center gap-1.5 whitespace-nowrap">
                  <Wifi class="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {remote.last_client_seen_at
                      ? `手机已连接 · ${formatClockShort(remote.last_client_seen_at)}`
                      : "等待手机扫码连接"}
                  </span>
                </div>
                {#if remote.url}
                  <div class="flex items-center gap-1 justify-center">
                    <code class="text-xs text-ink-muted truncate max-w-[180px]" title={remote.url}>
                      {remote.url}
                    </code>
                    <button
                      type="button"
                      onclick={handleCopyRemoteUrl}
                      class="rounded-md border border-accent/35 bg-accent-soft p-1 text-accent hover:brightness-105 cursor-pointer"
                      title="复制局域网网址"
                    >
                      <Copy class="h-3.5 w-3.5" />
                    </button>
                  </div>
                {/if}
                <p class="text-xs text-ink-subtle leading-snug">
                  仅限同一局域网访问 · 扫码后地址栏自动隐藏令牌
                </p>
              </div>
            {:else}
              <div class="h-48 w-48 rounded-xl border border-dashed border-border-strong flex flex-col items-center justify-center gap-2.5 text-center px-4 text-ink-muted">
                <QrCode class="h-10 w-10 opacity-50" />
                <span class="text-xs leading-relaxed">
                  默认关闭，零端口占用<br />点右上角按钮立即生成
                </span>
              </div>
              <div class="text-xs text-ink-subtle text-center leading-snug">
                剪贴板：{hub.clipboard_backend}
              </div>
            {/if}
          </div>

          <!-- Right Controls, Network Selector, Live Test & Bidirectional Clipboard -->
          <div class="space-y-3.5 min-w-0">
            <!-- LAN IP Selector, Terminal Default & Capability Badges -->
            <div class="flex flex-wrap items-center gap-2.5 text-xs">
              {#if (remote?.available_ips.length ?? 0) > 0}
                <label class="inline-flex items-center gap-2 text-ink-muted">
                  <span class="shrink-0">局域网网卡</span>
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
                  未检测到局域网 IPv4（已自动过滤 TUN/Tailscale/Docker 虚拟网卡）
                </span>
              {/if}

              <span
                class="ld-pill border {hub.key_injection_available
                  ? 'border-ok/35 bg-ok/12 text-ok'
                  : 'border-warn/35 bg-warn/12 text-warn'}"
              >
                {hub.key_injection_available
                  ? `直输：${hub.key_injection_backend}`
                  : hub.key_injection_backend}
              </span>
            </div>

            <!-- Terminal Paste Default + Instant Phone Typing Test Box -->
            <div class="ld-sub-tile p-3.5 space-y-2.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="text-xs font-semibold text-ink">
                  现场接收测试框（扫码后点此光标，用手机发字或按快捷键测试）
                </span>
                <label class="inline-flex items-center gap-1.5 text-xs text-ink-muted cursor-pointer">
                  <input
                    type="checkbox"
                    checked={draftConfig.auto_paste_terminal_mode}
                    onchange={(e) =>
                      handleToggleTerminalDefault((e.currentTarget as HTMLInputElement).checked)}
                    class="accent-accent"
                  />
                  <span>手机端默认 Konsole 终端模式 (^⇧C/^⇧V)</span>
                </label>
              </div>
              <div class="flex items-center gap-2">
                <input
                  type="text"
                  bind:value={phoneTestInput}
                  placeholder="点这里放光标，手机点「发送并上屏」立即验证效果…"
                  class="flex-1 min-w-0 rounded-xl border border-border bg-panel px-3 py-2 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                />
                {#if phoneTestInput}
                  <button
                    type="button"
                    onclick={() => (phoneTestInput = "")}
                    class="ld-btn-ghost rounded-xl px-3 py-2 text-xs cursor-pointer shrink-0"
                  >
                    清空
                  </button>
                {/if}
              </div>
            </div>

            <!-- Bidirectional Clipboard & Recent Activity -->
            <div class="ld-sub-tile p-3.5 space-y-2.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="text-xs font-semibold text-ink flex items-center gap-1.5">
                  <Clipboard class="h-4 w-4 text-accent" />
                  <span>双向剪贴板 & 实时回执（已收 {remote?.sent_count ?? 0} 条 · 仅存内存）</span>
                </span>
                <div class="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    onclick={handleReadDeckClipboard}
                    disabled={readingClipboard}
                    class="ld-btn-ghost rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                  >
                    {readingClipboard ? "读取中…" : "拉取 Deck 剪贴板"}
                  </button>
                  <button
                    type="button"
                    onclick={handleWriteDeckClipboard}
                    disabled={writingClipboard || !clipboardDraft}
                    class="inline-flex items-center gap-1 rounded-lg border border-accent/35 bg-accent-soft px-2.5 py-1 text-xs font-medium text-accent hover:brightness-105 cursor-pointer disabled:opacity-45"
                  >
                    <Send class="h-3 w-3" />
                    <span>{writingClipboard ? "写入中…" : "推给手机拉取"}</span>
                  </button>
                  {#if (remote?.recent_items.length ?? 0) > 0}
                    <button
                      type="button"
                      onclick={handleClearRemoteHistory}
                      disabled={busyClearHistory}
                      class="ld-btn-ghost rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      清空回执
                    </button>
                  {/if}
                </div>
              </div>

              <textarea
                rows="2"
                bind:value={clipboardDraft}
                placeholder="点「拉取 Deck 剪贴板」查看，或在此输入文字点「推给手机拉取」同步给手机端…"
                class="w-full rounded-lg border border-border bg-panel px-3 py-2 font-mono text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent resize-none"
              ></textarea>

              {#if (remote?.recent_items.length ?? 0) > 0}
                <div class="space-y-1 max-h-24 overflow-auto pt-1 border-t border-border/60">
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
                <p class="text-xs text-ink-subtle">
                  手机发送的文字、常用命令片段或快捷键回执会显示在这里，关闭服务后自动清空。
                </p>
              {/if}
            </div>
          </div>
        </div>
      </section>
    {/if}

    <!-- ==================== Tab 2: Desktop Mode Fcitx5 + rime-ice ==================== -->
    {#if imeSubTab === "fcitx5"}
      <section class="ld-glass-card overflow-hidden min-w-0">
        <div class="px-5 py-3.5 border-b border-border/80 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3 min-w-0 flex-1">
            <div class="rounded-xl p-2 bg-ok/15 text-ok shrink-0">
              <Languages class="h-5 w-5" />
            </div>
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="ld-section-title">桌面输入法（Fcitx5 + 雾凇拼音）</h2>
                <span class="ld-pill border border-accent/35 bg-accent-soft text-accent">
                  Flatpak 沙盒 · 更新不丢失
                </span>
              </div>
              <p class="text-xs text-ink-muted mt-0.5 leading-relaxed">
                免密码部署开源雾凇拼音词库，原生适配 SteamOS Plasma 6 Wayland / X11、左 Shift 秒切中英与 7 寸掌机大字候选栏。
              </p>
            </div>
          </div>

          {#if isFcitx5Installed}
            <div class="flex flex-wrap items-center gap-1.5 shrink-0">
              <button
                type="button"
                onclick={handleRestartDaemon}
                disabled={keyboardBlocked}
                title={daemonAction === "重载" ? "保留 KWin 的输入法连接并重载配置。更改 IBus 兼容接口后仍需重新登录桌面。" : "重启桌面 Fcitx5"}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                <RefreshCw class="h-3.5 w-3.5 {busyRestart ? 'animate-spin' : ''}" />
                <span>{busyRestart ? `${daemonAction}中…` : daemonAction}</span>
              </button>
              {#if hub.rime_ice_installed || hub.fcitx5_rime_addon_installed}
                <button
                  type="button"
                  onclick={handleDeployRime}
                  disabled={busyDeployRime || Boolean(keyboardBusy)}
                  class="inline-flex items-center gap-1 rounded-xl border border-accent/35 bg-accent-soft px-2.5 py-1.5 text-xs font-medium text-accent hover:brightness-105 cursor-pointer disabled:opacity-50 whitespace-nowrap"
                  title="触发 Fcitx5 Controller1.SetConfig (addon/rime/deploy) 立即重新编译雾凇拼音词库与左 Shift 设置"
                >
                  <Sparkles class="h-3.5 w-3.5" />
                  <span>{busyDeployRime ? "部署中…" : "部署词库"}</span>
                </button>
              {/if}
              <button
                type="button"
                onclick={handleOpenConfigTool}
                disabled={busyConfigTool || Boolean(keyboardBusy)}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                <Settings2 class="h-3.5 w-3.5" />
                <span>高级设置</span>
              </button>
              <button
                type="button"
                onclick={() => (showRestoreModal = true)}
                disabled={keyboardBlocked}
                class="inline-flex items-center gap-1 rounded-xl border border-danger/35 bg-danger/10 px-2.5 py-1.5 text-xs font-semibold text-danger hover:bg-danger/18 transition-colors cursor-pointer whitespace-nowrap"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                <span>还原/卸载</span>
              </button>
            </div>
          {/if}
        </div>

        <div class="p-4 space-y-3.5">
          <!-- Critical Actionable Callouts (Wayland Conflict / Uncompiled Rime / Relogin) -->
          {#if hub.wayland_autostart_conflict}
            <div class="ld-callout ld-callout-warn flex flex-wrap items-center justify-between gap-2.5 text-xs">
              <div class="flex items-start gap-2 min-w-0 flex-1 text-ink">
                <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
                <span>
                  <b>检测到 Wayland 双重启动冲突：</b>当前同时启用了 KWin 虚拟键盘与 autostart，可能导致原生 Wayland 窗口无法打中文。
                </span>
              </div>
              <button
                type="button"
                onclick={handleApplyConfig}
                disabled={keyboardBlocked}
                class="ld-btn-pri rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer shrink-0"
              >
                一键自动修复
              </button>
            </div>
          {/if}

          {#if hub.rime_ice_installed && !hub.rime_ice_deployed}
            <div class="ld-callout ld-callout-info flex flex-wrap items-center justify-between gap-2.5 text-xs">
              <div class="flex items-start gap-2 min-w-0 flex-1 text-ink">
                <Sparkles class="h-4 w-4 text-accent shrink-0 mt-0.5" />
                <span>
                  <b>雾凇拼音待首次编译：</b>词库文件已就绪，点击右侧触发 Fcitx5 <code class="font-mono">addon/rime/deploy</code> 编译缓存后候选词与左 Shift 即刻生效。
                </span>
              </div>
              <button
                type="button"
                onclick={handleDeployRime}
                disabled={busyDeployRime || Boolean(keyboardBusy)}
                class="ld-btn-pri rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer shrink-0"
              >
                {busyDeployRime ? "编译中…" : "立即部署词库"}
              </button>
            </div>
          {/if}

          {#if hub.needs_relogin_hint}
            <div class="ld-callout ld-callout-warn flex items-start gap-2.5 text-xs text-ink">
              <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              <div>
                <b>首次配置提示：</b>环境变量已同步至 <code class="font-mono">plasma-workspace/env</code> 与 <code class="font-mono">environment.d</code>。请<b>切回游戏模式再切回桌面模式</b>（或重启一次）让所有桌面应用与 Flatpak 全面加载。
              </div>
            </div>
          {/if}

          <!-- Live Background Setup Progress -->
          {#if taskProgress && (taskProgress.active || taskProgress.error)}
            <div
              class="rounded-xl border p-3.5 space-y-2 {taskProgress.error
                ? 'border-danger/35 bg-danger/10'
                : 'border-accent/35 bg-accent-soft/45'}"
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

          <!-- 4-Pill Status Row -->
          <div class="grid grid-cols-2 lg:grid-cols-4 gap-2.5 text-xs">
            <div class="ld-sub-tile p-2.5">
              <div class="text-ink-subtle">Fcitx5 主框架</div>
              <div class="mt-0.5 font-semibold truncate {isFcitx5Installed ? 'text-ok' : 'text-warn'}">
                {hub.fcitx5_flatpak_installed
                  ? `Flatpak (${hub.fcitx5_flatpak_scope ?? "system"})`
                  : hub.fcitx5_native_installed
                    ? "宿主机原生已装"
                    : "未安装"}
              </div>
            </div>
            <div class="ld-sub-tile p-2.5">
              <div class="text-ink-subtle">中文词库引擎</div>
              <div
                class="mt-0.5 font-semibold truncate {hub.rime_ice_installed
                  ? hub.rime_ice_deployed
                    ? 'text-ok'
                    : 'text-warn'
                  : hub.fcitx5_chinese_addons_installed
                    ? 'text-ok'
                    : 'text-ink-muted'}"
              >
                {hub.rime_ice_installed
                  ? `雾凇拼音 (${hub.rime_ice_deployed ? hub.rime_ice_version ?? "已编译" : "待部署"})`
                  : hub.fcitx5_chinese_addons_installed
                    ? "Fcitx5 中文拼音"
                    : "待部署"}
              </div>
            </div>
            <div class="ld-sub-tile p-2.5">
              <div class="text-ink-subtle">{hub.is_wayland ? "KWin Wayland & 环境" : "X11 环境 & 自启动"}</div>
              <div
                class="mt-0.5 font-semibold truncate {envStartupReady
                  ? 'text-ok'
                  : hub.wayland_autostart_conflict
                    ? 'text-warn'
                    : 'text-ink-muted'}"
              >
                {#if hub.wayland_autostart_conflict}
                  双重启动冲突（待修复）
                {:else if envStartupReady}
                  {hub.is_wayland ? "KWin 接管 + env" : "X11 + 开机自启"}
                {:else}
                  未配置
                {/if}
              </div>
            </div>
            <div class="ld-sub-tile p-2.5">
              <div class="text-ink-subtle">桌面 Fcitx5 状态</div>
              <div class="mt-0.5 font-semibold truncate {hub.fcitx5_running ? 'text-ok' : 'text-ink-muted'}">
                {hub.fcitx5_state_label}
              </div>
            </div>
          </div>

          <!-- Installer Panel: expanded when not installed; collapsed to a compact bar once installed so tuning + live typing test sit above the fold on 1280x800 -->
          {#if isFcitx5Installed && !showInstallerPanel && !taskProgress?.active}
            <div class="ld-sub-tile px-3.5 py-2 flex flex-wrap items-center justify-between gap-2 text-xs">
              <span class="text-ink-muted inline-flex items-center gap-1.5">
                <Sparkles class="h-3.5 w-3.5 text-accent shrink-0" />
                <span>桌面 Fcitx5 已安装，可在此更新词库或补装拼音引擎。</span>
              </span>
              <button
                type="button"
                onclick={() => (showInstallerPanel = true)}
                class="inline-flex items-center gap-1 rounded-lg border border-accent/35 bg-accent-soft px-2.5 py-1 text-xs font-medium text-accent hover:brightness-105 cursor-pointer shrink-0"
              >
                <Download class="h-3.5 w-3.5" />
                <span>更新词库 / 补装引擎</span>
              </button>
            </div>
          {:else}
            <div class="ld-sub-tile p-3.5 space-y-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="text-xs font-semibold text-ink flex items-center gap-1.5">
                  <Sparkles class="h-3.5 w-3.5 text-accent" />
                  <span>{isFcitx5Installed ? "更新雾凇词库 / 补装引擎" : "一键免密码部署中文输入法"}</span>
                </div>
                <div class="flex items-center gap-2">
                  <span class="text-xs text-ink-subtle">开源 GPL-3.0 · GitCode 国内加速优先</span>
                  {#if isFcitx5Installed}
                    <button
                      type="button"
                      onclick={() => (showInstallerPanel = false)}
                      class="ld-btn-ghost rounded-lg px-2 py-0.5 text-xs cursor-pointer"
                    >
                      收起
                    </button>
                  {/if}
                </div>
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
                    <span class="rounded bg-ok/15 px-1.5 py-0.5 text-xs font-medium text-ok">推荐</span>
                  </div>
                  <p class="text-xs text-ink-muted mt-1 leading-snug">
                    现代超大中文词库、中英混输、左 Shift 秒切，手感接近搜狗/微信输入法。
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

              <div class="flex flex-wrap items-center justify-between gap-3 pt-0.5">
                <label class="inline-flex items-center gap-2 text-xs text-ink-muted cursor-pointer">
                  <input
                    type="checkbox"
                    bind:checked={setupWithCoreKeyboard}
                    class="rounded border-border accent-accent"
                  />
                  <span>顺带安装 <b class="text-ink">CoreKeyboard</b> 桌面悬浮软键盘（掌机触屏备用）</span>
                </label>

                <button
                  type="button"
                  onclick={handleStartSetup}
                  disabled={keyboardBlocked}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-55 shrink-0"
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
          {/if}

          {@render steamKeyboardHelp()}

          <!-- Desktop IME settings and typing test -->
          <div class="ld-sub-tile p-3.5 space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <span class="ld-card-title">桌面输入偏好与实时打字测试</span>
                {#if hasUnsavedConfig}
                  <span class="ld-pill border border-warn/40 bg-warn/12 text-warn">
                    有未保存修改
                  </span>
                {/if}
              </div>
              <button
                type="button"
                onclick={handleApplyConfig}
                disabled={keyboardBlocked}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-55 shrink-0"
              >
                <Save class="h-3.5 w-3.5" />
                <span>{busyApply ? "应用中…" : "保存并热生效"}</span>
              </button>
            </div>

            <!-- 2-col grid prevents select truncation across Standard / Comfort / Large scales at 1280x800 -->
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
              <label class="space-y-1">
                <span class="text-xs text-ink-muted block">首选中文引擎</span>
                <select
                  bind:value={draftConfig.engine}
                  class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  <option value="rime_ice">雾凇拼音 (Rime · 推荐大词库)</option>
                  <option value="pinyin">Fcitx5 中文拼音 (ChineseAddons)</option>
                </select>
              </label>

              <label class="space-y-1">
                <span class="text-xs text-ink-muted block">左 Shift 切中英文（已规避 Konsole 快捷键冲突）</span>
                <select
                  bind:value={draftConfig.shift_toggle_mode}
                  class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  <option value="commit_code">秒切中英 · 上屏已敲字母（推荐）</option>
                  <option value="commit_text">秒切中英 · 上屏候选汉字</option>
                  <option value="disabled">关闭左 Shift，仅用 Ctrl+Space</option>
                </select>
              </label>

              <label class="space-y-1">
                <span class="text-xs text-ink-muted block">每页候选词数量</span>
                <select
                  bind:value={draftConfig.candidate_page_size}
                  class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  <option value={5}>5 个（7 寸屏大字防误触）</option>
                  <option value={7}>7 个（Steam Deck 均衡推荐）</option>
                  <option value={9}>9 个（外接键盘高效选词）</option>
                </select>
              </label>

              <label class="space-y-1">
                <span class="text-xs text-ink-muted block">候选框字号（7 寸 1280×800 适配）</span>
                <select
                  bind:value={draftConfig.font_size}
                  class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  <option value={12}>12 pt（紧凑）</option>
                  <option value={13}>13 pt（Steam Deck 默认推荐）</option>
                  <option value={15}>15 pt（舒适大字）</option>
                  <option value={17}>17 pt（掌机超大号易读）</option>
                </select>
              </label>
            </div>

            <div class="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-ink-muted">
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
            </div>

            <!-- Built-in Live Typing Test Area with Real-Time IME Composition Telemetry -->
            <div class="pt-2.5 border-t border-border/60 space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
                <span class="font-medium text-ink">
                  桌面输入测试（用实体键盘输入 <code class="font-mono text-accent">nihao</code>，观察候选词）
                </span>
                <span
                  class="ld-pill border {imeComposing
                    ? 'border-accent/40 bg-accent-soft text-accent'
                    : imeCommitCount > 0
                      ? 'border-ok/35 bg-ok/12 text-ok'
                      : 'border-border bg-panel text-ink-subtle'}"
                >
                  {#if imeComposing}
                    正在合成中文：{imeComposingText || "…"}
                  {:else if imeCommitCount > 0}
                    已通过输入法上屏 {imeCommitCount} 次
                  {:else}
                    等待输入法测试
                  {/if}
                </span>
              </div>
              <div class="flex items-center gap-2">
                <input
                  type="text"
                  bind:value={testInputText}
                  oncompositionstart={() => {
                    imeComposing = true;
                    imeComposingText = "";
                  }}
                  oncompositionupdate={(e) => {
                    imeComposingText = e.data || "";
                  }}
                  oncompositionend={(event) => {
                    imeComposing = false;
                    imeComposingText = "";
                    if (event.data) imeCommitCount += 1;
                  }}
                  placeholder="用 Ctrl+Space 切换桌面输入法，再试打拼音 nihao…"
                  class="flex-1 min-w-0 rounded-xl border border-border bg-panel px-3 py-2 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                />
                {#if testInputText}
                  <button
                    type="button"
                    onclick={() => {
                      testInputText = "";
                      imeCommitCount = 0;
                    }}
                    class="ld-btn-ghost rounded-xl px-3 py-2 text-xs cursor-pointer shrink-0"
                  >
                    清空
                  </button>
                {/if}
              </div>
            </div>
          </div>

          <!-- Chromium / Electron / Flatpak App Compatibility Helper & Per-App Guide -->
          <div class="ld-sub-tile p-3.5 space-y-2.5">
            <div class="flex flex-wrap items-center justify-between gap-2.5">
              <div class="min-w-0 flex-1">
                <div class="text-xs font-semibold text-ink flex flex-wrap items-center gap-2">
                  <Globe class="h-3.5 w-3.5 text-accent shrink-0" />
                  <span>浏览器 / Electron 应用 Wayland 输入法一键适配</span>
                  {#if hub.chromium_wayland_ime_configured}
                    <span class="ld-pill border border-ok/35 bg-ok/12 text-ok">
                      已启用（{hub.chromium_wayland_ime_targets.length} 项）
                    </span>
                  {/if}
                </div>
                <p class="text-xs text-ink-muted mt-0.5 leading-relaxed">
                  向用户目录写入可逆标记块 <code class="font-mono text-ink">--enable-wayland-ime --wayland-text-input-version=3</code>，解决 Chrome / Edge / VS Code / Discord 在 Wayland 下无法打中文，还原时自动清理。
                </p>
              </div>
              <div class="flex items-center gap-1.5 shrink-0">
                {#if hub.chromium_wayland_ime_configured}
                  <button
                    type="button"
                    onclick={() => handleToggleChromiumFlags(false)}
                    disabled={busyChromiumFlags}
                    class="inline-flex items-center gap-1 rounded-xl border border-danger/35 bg-danger/10 px-3 py-1.5 text-xs font-medium text-danger hover:bg-danger/18 cursor-pointer disabled:opacity-50 whitespace-nowrap"
                  >
                    <span>{busyChromiumFlags ? "处理中…" : "移除适配参数"}</span>
                  </button>
                {:else}
                  <button
                    type="button"
                    onclick={() => handleToggleChromiumFlags(true)}
                    disabled={busyChromiumFlags}
                    class="inline-flex items-center gap-1 rounded-xl border border-accent/35 bg-accent-soft px-3 py-1.5 text-xs font-semibold text-accent hover:brightness-105 cursor-pointer disabled:opacity-50 whitespace-nowrap"
                  >
                    <Wrench class="h-3.5 w-3.5" />
                    <span>{busyChromiumFlags ? "写入中…" : "一键适配浏览器"}</span>
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => (showAppGuide = !showAppGuide)}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer whitespace-nowrap"
                >
                  <span>分应用排障</span>
                  {#if showAppGuide}
                    <ChevronUp class="h-3.5 w-3.5" />
                  {:else}
                    <ChevronDown class="h-3.5 w-3.5" />
                  {/if}
                </button>
              </div>
            </div>

            {#if showAppGuide}
              <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5 pt-2 border-t border-border/60 text-xs">
                <div class="rounded-lg border border-border/75 bg-panel p-2.5 space-y-1">
                  <div class="font-semibold text-ink">Chrome / Edge / VS Code / Electron</div>
                  <p class="text-ink-muted leading-relaxed">
                    点击上方「一键适配浏览器」并完全重启浏览器即可；如用 Flatpak 浏览器，已自动识别 <code class="font-mono">~/.var/app/</code> 下的配置文件。
                  </p>
                </div>
                <div class="rounded-lg border border-border/75 bg-panel p-2.5 space-y-1">
                  <div class="font-semibold text-ink">Konsole / Dolphin / Firefox（原生 Wayland）</div>
                  <p class="text-ink-muted leading-relaxed">
                    依赖 KWin 虚拟键盘接管，切勿额外手动创建 Fcitx5 自启动；若切换后仍无反应，请切回游戏模式再切回桌面一次。
                  </p>
                </div>
                <div class="rounded-lg border border-border/75 bg-panel p-2.5 space-y-1">
                  <div class="font-semibold text-ink">Steam 桌面客户端 / Proton / XWayland</div>
                  <p class="text-ink-muted leading-relaxed">
                    外接键盘请先检查桌面 Fcitx5 和 <code class="font-mono">XMODIFIERS=@im=fcitx</code>。Steam + X 中文软键盘请用上方的「检查 Steam 软键盘」，重新部署 Rime 词库无法补齐系统 IBus 拼音。
                  </p>
                </div>
                <div class="rounded-lg border border-border/75 bg-panel p-2.5 space-y-1">
                  <div class="font-semibold text-ink">候选词仍为旧版 / 繁体异常</div>
                  <p class="text-ink-muted leading-relaxed">
                    修改雾凇拼音设置后需编译缓存，点击顶部「部署词库」调用 Fcitx5 <code class="font-mono">addon/rime/deploy</code> 即可立即刷新。
                  </p>
                </div>
              </div>
            {/if}
          </div>
        </div>
      </section>
    {/if}

    <!-- ==================== Tab 3: CoreKeyboard & Gaming Mode Keyboard Linkage ==================== -->
    {#if imeSubTab === "gamemode"}
      <section class="ld-glass-card p-5 space-y-4 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3 min-w-0 flex-1">
            <div class="rounded-xl p-2.5 bg-accent-soft text-accent shrink-0">
              <Gamepad2 class="h-5 w-5" />
            </div>
            <div class="min-w-0">
              <h2 class="ld-section-title">触屏软键盘 & 游戏模式键盘联动</h2>
              <p class="text-xs text-ink-muted mt-0.5 leading-relaxed">
                可单独检查 Steam + X 中文键盘、管理桌面触屏键盘，或查看游戏模式外接键盘工具。
              </p>
            </div>
          </div>

          {#if onNavigateGameMode}
            <button
              type="button"
              onclick={() => onNavigateGameMode?.()}
              class="inline-flex items-center gap-1.5 rounded-xl border border-accent/35 bg-accent-soft px-3.5 py-2 text-xs font-semibold text-accent hover:brightness-105 cursor-pointer shrink-0 whitespace-nowrap"
            >
              <span>
                {hub.better_keyboard_installed ? "管理 Better Keyboard" : "去商店装 Better Keyboard"}
              </span>
              <ArrowRight class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>

        {@render steamKeyboardHelp()}

        <!-- Live Interactive Cards: CoreKeyboard & Decky Better Keyboard -->
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3.5">
          <div class="ld-sub-tile p-4 flex flex-col justify-between gap-3">
            <div class="space-y-1.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="ld-card-title flex items-center gap-2">
                  <Keyboard class="h-4 w-4 text-accent shrink-0" />
                  <span>CoreKeyboard 桌面悬浮软键盘</span>
                </div>
                <span
                  class="ld-pill border {hub.corekeyboard_installed
                    ? 'border-ok/35 bg-ok/12 text-ok'
                    : 'border-border bg-panel text-ink-muted'}"
                >
                  {hub.corekeyboard_installed ? "已安装 (Flatpak)" : "未安装"}
                </span>
              </div>
              <p class="text-xs text-ink-body leading-relaxed">
                桌面模式下 Steam + X 弹不出来、手边又没带手机时，可一键唤出独立的开源浮动触屏键盘（免密码 Flatpak 安装）。
              </p>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              {#if hub.corekeyboard_installed}
                <button
                  type="button"
                  onclick={() => handleCoreKeyboard("launch")}
                  disabled={busyCoreKeyboard}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-55"
                >
                  <Keyboard class="h-3.5 w-3.5" />
                  <span>{busyCoreKeyboard ? "唤起中…" : "立即唤起软键盘"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => handleCoreKeyboard("uninstall")}
                  disabled={busyCoreKeyboard}
                  class="inline-flex items-center gap-1 rounded-xl border border-danger/35 bg-danger/10 px-3 py-1.5 text-xs font-medium text-danger hover:bg-danger/18 cursor-pointer disabled:opacity-55"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                  <span>卸载</span>
                </button>
              {:else}
                <button
                  type="button"
                  onclick={() => handleCoreKeyboard("install")}
                  disabled={busyCoreKeyboard}
                  class="inline-flex items-center gap-1.5 rounded-xl border border-accent/35 bg-accent-soft px-3.5 py-1.5 text-xs font-semibold text-accent hover:brightness-105 cursor-pointer disabled:opacity-55"
                >
                  <Download class="h-3.5 w-3.5" />
                  <span>{busyCoreKeyboard ? "安装中…" : "一键安装 CoreKeyboard"}</span>
                </button>
              {/if}
            </div>
          </div>

          <div class="ld-sub-tile p-4 flex flex-col justify-between gap-3">
            <div class="space-y-1.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="ld-card-title flex items-center gap-2">
                  <Sparkles class="h-4 w-4 text-ok shrink-0" />
                  <span>Better Keyboard（游戏模式 Decky 插件）</span>
                </div>
                <span
                  class="ld-pill border {hub.better_keyboard_installed
                    ? 'border-ok/35 bg-ok/12 text-ok'
                    : hub.decky_installed
                      ? 'border-accent/35 bg-accent-soft text-accent'
                      : 'border-border bg-panel text-ink-muted'}"
                >
                  {hub.better_keyboard_installed
                    ? "已安装"
                    : hub.decky_installed
                      ? "Decky 已就绪 · 可一键装"
                      : "需先安装 Decky Loader"}
                </span>
              </div>
              <p class="text-xs text-ink-body leading-relaxed">
                用于增强游戏模式下的蓝牙或 USB 键盘操作。若 Steam + X 中文键盘提示加入预览通道，请先检查系统 IBus 拼音。
              </p>
            </div>

            {#if onNavigateGameMode}
              <div>
                <button
                  type="button"
                  onclick={() => onNavigateGameMode?.()}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
                >
                  <span>打开游戏模式插件商店</span>
                  <ArrowRight class="h-3.5 w-3.5" />
                </button>
              </div>
            {/if}
          </div>
        </div>

        <!-- 3 Uniform Gaming Mode Ergonomic Tips -->
        <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
          <div class="ld-sub-tile p-4 space-y-1.5">
            <div class="ld-card-title">1. 防遮挡：Menu (☰) 秒挪键盘</div>
            <p class="text-xs text-ink-body leading-relaxed">
              游戏模式按 <code class="font-mono text-ink">Steam + X</code> 呼出软键盘挡住输入框时，按右上角 <b>Menu (☰) 键</b>即可瞬间将键盘移到屏幕顶部或底部。
            </p>
          </div>
          <div class="ld-sub-tile p-4 space-y-1.5">
            <div class="ld-card-title">2. 切换中英文布局</div>
            <p class="text-xs text-ink-body leading-relaxed">
              在游戏模式的 <b>设置 → 键盘</b> 中启用「英语」和「简体中文」，打开软键盘后点地球仪选择所需布局。
            </p>
          </div>
          <div class="ld-sub-tile p-4 space-y-1.5">
            <div class="ld-card-title">3. 触控板双指高效输入</div>
            <p class="text-xs text-ink-body leading-relaxed">
              游戏模式软键盘支持<b>左/右触控板分区指哪打哪</b>，按 <code class="font-mono text-ink">L2 / R2</code> 确认敲击、按 <code class="font-mono text-ink">Y</code> 键空格、<code class="font-mono text-ink">X</code> 键退格。
            </p>
          </div>
        </div>
      </section>
    {/if}

    <!-- ==================== Collapsible Health Diagnostics ==================== -->
    <section class="ld-glass-card overflow-hidden min-w-0">
      <button
        type="button"
        onclick={() => (showDiagnostics = !showDiagnostics)}
        class="w-full px-4 py-3 flex items-center justify-between gap-2 text-left cursor-pointer hover:bg-panel-alt/40 transition-colors"
      >
        <span class="inline-flex flex-wrap items-center gap-2 text-xs font-semibold text-ink">
          <Stethoscope class="h-4 w-4 text-accent" />
          <span>桌面输入法与手机通道诊断（{hub.diagnostics.length} 项）</span>
          {#if diagWarnCount > 0}
            <span class="ld-pill border border-warn/40 bg-warn/12 text-warn">
              {diagWarnCount} 项待关注
            </span>
          {:else}
            <span class="ld-pill border border-ok/35 bg-ok/12 text-ok">
              未发现警告
            </span>
          {/if}
        </span>
        {#if showDiagnostics}
          <ChevronUp class="h-4 w-4 text-ink-muted shrink-0" />
        {:else}
          <ChevronDown class="h-4 w-4 text-ink-muted shrink-0" />
        {/if}
      </button>

      {#if showDiagnostics}
        <div class="px-4 pb-4 space-y-2 border-t border-border/60 pt-3">
          {#each hub.diagnostics as item}
            <div class="ld-sub-tile px-3 py-2 flex items-start gap-2.5 text-xs">
              {#if item.severity === "ok"}
                <CheckCircle2 class="h-4 w-4 text-ok shrink-0 mt-0.5" />
              {:else if item.severity === "warn"}
                <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
              {:else}
                <Info class="h-4 w-4 text-accent shrink-0 mt-0.5" />
              {/if}
              <div class="min-w-0">
                <div class="font-semibold text-ink">{item.title}</div>
                <p class="text-ink-muted mt-0.5 leading-snug">{item.detail}</p>
              </div>
            </div>
          {/each}
          <div class="text-xs text-ink-subtle flex items-center gap-1.5 pt-1">
            <ShieldCheck class="h-3.5 w-3.5 text-ok shrink-0" />
            <span>所有配置仅原子写入用户目录（~/.config 与 ~/.var/app/org.fcitx.Fcitx5），零系统只读分区修改，随时可一键无痕还原。</span>
          </div>
        </div>
      {/if}
    </section>
  {/if}
</div>

<!-- Restore / Uninstall Confirmation Modal (teleported to body via use:portal so backdrop-filter never clips it!) -->
{#if showRestoreModal}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="还原或卸载桌面中文输入法"
  >
    <button
      type="button"
      aria-label="关闭确认弹窗"
      onclick={() => !busyRestore && (showRestoreModal = false)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-md max-h-[88vh] overflow-y-auto p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-2.5 min-w-0">
          <div class="rounded-xl p-2 bg-danger/15 text-danger shrink-0">
            <Trash2 class="h-4 w-4" />
          </div>
          <div class="min-w-0">
            <h3 class="ld-card-title">还原 / 卸载桌面输入法</h3>
            <p class="text-xs text-ink-muted mt-1 leading-relaxed">
              默认仅清理 LinDeck 写入的 <code class="font-mono text-ink">lindeck-fcitx5.sh</code>、<code class="font-mono text-ink">90-lindeck-fcitx5.conf</code>、KWin Wayland 钩子、受管自启项与浏览器 IME 标记块（保留你自定义的配置）。
            </p>
          </div>
        </div>
        <button
          type="button"
          aria-label="关闭弹窗"
          onclick={() => !busyRestore && (showRestoreModal = false)}
          class="ld-btn-ghost rounded-lg p-1 cursor-pointer shrink-0"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="ld-sub-tile p-3 space-y-2.5 text-xs text-ink-body">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={restoreRemoveFlatpak} class="accent-danger" />
          <span>同时卸载 Flatpak 版 <code class="font-mono text-ink">org.fcitx.Fcitx5</code> 及插件（user/system 双作用域清理）</span>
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
          disabled={busyRestore}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          取消
        </button>
        <button
          type="button"
          onclick={handleConfirmRestore}
          disabled={busyRestore}
          class="rounded-xl bg-danger px-4 py-1.5 text-xs font-semibold text-white hover:opacity-90 cursor-pointer disabled:opacity-55"
        >
          {busyRestore ? "正在还原…" : "确认还原"}
        </button>
      </div>
    </div>
  </div>
{/if}
