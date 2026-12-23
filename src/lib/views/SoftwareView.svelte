<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    AlertTriangle,
    AppWindow,
    ArrowLeft,
    ArrowRight,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    Copy,
    Cpu,
    Download,
    ExternalLink,
    FileCode2,
    FolderOpen,
    Globe,
    HardDrive,
    Info,
    Keyboard,
    Languages,
    Monitor,
    Play,
    RefreshCw,
    RotateCcw,
    Save,
    Search,
    ShieldAlert,
    ShieldCheck,
    SlidersHorizontal,
    Sparkles,
    Stethoscope,
    Trash2,
    Wrench,
    X,
  } from "lucide-svelte";
  import bilibiliCard from "../../assets/software/bilibili-card.svg";
  import BilibiliDisplay from "../components/BilibiliDisplay.svelte";
  import InputMethodSection from "../components/InputMethodSection.svelte";
  import { formatBytes, formatTimeShort } from "../format";
  import {
    applySoftwareCjkFonts,
    backupSoftwarePrefix,
    checkSoftwareUpdate,
    clearSoftwareCache,
    compareClientVersions,
    downloadSoftwareInstaller,
    getSoftwareDownloadProgress,
    inspectSoftwareHub,
    launchSoftwareInstaller,
    launchSoftwareWebapp,
    launchSoftwareWebappDiagnostics,
    launchSoftwareWindows,
    openSoftwareFolder,
    pickSoftwareExePath,
    removeSoftwareShortcut,
    rescanSoftwareWindowsExe,
    resetSoftwareWindowsPrefix,
    syncSoftwareShortcut,
    uninstallSoftwareMode,
    updateSoftwareProfile,
    type ProtonToolOption,
    type RenderMode,
    type SoftwareActionResult,
    type SoftwareAppOverview,
    type SoftwareBrowserOption,
    type SoftwareCacheTarget,
    type SoftwareDownloadProgress,
    type SoftwareFolderKind,
    type SoftwareHubOverview,
    type SoftwareMode,
    type SoftwareProfileUpdateReq,
  } from "../software_api";
  import { toast } from "../toast.svelte";

  type SoftwareSectionTab = "apps" | "ime";
  type DetailTabId = "windows" | "webapp" | "storage";
  type DangerActionId = "reset_prefix" | "uninstall_windows" | "uninstall_webapp";

  let {
    onNavigateGameMode,
  }: {
    onNavigateGameMode?: () => void;
  } = $props();

  let activeSection = $state<SoftwareSectionTab>("apps");
  let showRoadmap = $state<boolean>(false);

  interface RenderModeOption {
    id: RenderMode;
    title: string;
    badge: string;
    desc: string;
  }

  const RENDER_MODE_OPTIONS: RenderModeOption[] = [
    {
      id: "auto",
      title: "自动模式 (默认)",
      badge: "推荐优先",
      desc: "保留完整硬件渲染与默认视频管线，日常观影与弹幕流畅度最佳。",
    },
    {
      id: "disable_video_decode",
      title: "视频兼容 (关硬解)",
      badge: "排查花屏",
      desc: "关闭 Chromium 硬件视频解码，排查绿屏、黑画有声或播放卡死。",
    },
    {
      id: "disable_gpu",
      title: "图形兼容 (关 GPU)",
      badge: "排查黑屏",
      desc: "关闭 GPU 合成加速，排查客户端白屏、黑屏或窗口闪烁异常。",
    },
    {
      id: "wine_d3d",
      title: "WineD3D (OpenGL)",
      badge: "渲染兜底",
      desc: "切换 WineD3D OpenGL 图形后端，DXVK 渲染异常时作为稳定兜底。",
    },
  ];

  // ==================== Core State ====================

  let hub = $state<SoftwareHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let selectedAppId = $state<string | null>(null);
  let detailTab = $state<DetailTabId>("windows");

  let hubReqSeq = 0;
  let destroyed = false;

  // Download progress polling (500ms interval, cleaned up in finally & onDestroy)
  let busyDownload = $state<boolean>(false);
  let downloadProgress = $state<SoftwareDownloadProgress | null>(null);
  let downloadPollTimer: ReturnType<typeof setInterval> | null = null;
  let downloadPollInFlight = false;
  let downloadRunToken = 0;

  // Granular busy flags
  let busyProfileKey = $state<string | null>(null);
  let busyCjkFonts = $state<boolean>(false);
  let busyLaunchInstaller = $state<boolean>(false);
  let checkingUpdate = $state(false);
  let latestVersion = $state<string | null>(null);
  let updateError = $state<string | null>(null);
  let upgradePending = $state(false);
  let busyRescan = $state<boolean>(false);
  let busyPickExe = $state<boolean>(false);
  let busyLaunchWindows = $state<boolean>(false);
  let busyLaunchWebapp = $state<boolean>(false);
  let busyLaunchDiag = $state<boolean>(false);
  let busyShortcutKey = $state<string | null>(null);
  let busyCacheTarget = $state<SoftwareCacheTarget | null>(null);
  let busyBackup = $state<boolean>(false);
  let busyDangerAction = $state<DangerActionId | null>(null);
  let busyOpenFolder = $state<SoftwareFolderKind | null>(null);

  // Fallback alert when Windows client launch fails or suggests WebApp fallback
  let windowsLaunchAlert = $state<{
    appId: string;
    message: string;
    commandSummary?: string;
    suggestWebapp: boolean;
  } | null>(null);

  // Collapsible advanced troubleshooting drawer & inline 2-step confirmation
  let showAdvancedTroubleshoot = $state<boolean>(false);
  let pendingDangerAction = $state<DangerActionId | null>(null);
  let pendingWebappDir = $state<string | null>(null);

  // Copy helper timer (cleaned up in onDestroy)
  let copiedKey = $state<string | null>(null);
  let copiedResetTimer: ReturnType<typeof setTimeout> | null = null;

  // ==================== Derived Data ====================

  let primaryApp = $derived<SoftwareAppOverview | null>(
    hub?.apps.find((a) => !a.roadmap_only) ?? null,
  );

  let selectedApp = $derived<SoftwareAppOverview | null>(
    selectedAppId ? (hub?.apps.find((a) => a.id === selectedAppId) ?? null) : null,
  );

  let roadmapApps = $derived<SoftwareAppOverview[]>(
    (hub?.apps ?? []).filter((a) => a.roadmap_only),
  );

  let installedProtons = $derived<ProtonToolOption[]>(
    (hub?.proton_tools ?? []).filter((t) => t.installed),
  );

  let installedBrowsers = $derived<SoftwareBrowserOption[]>(
    (hub?.browsers ?? []).filter((b) => b.installed),
  );

  let telemetryBrowserLabel = $derived.by<string>(() => {
    const selectedLabel = primaryApp?.webapp.selected_browser_label;
    if (selectedLabel) return selectedLabel;
    if (primaryApp?.profile.preferred_browser_id) return "指定浏览器不可用";
    const preferred =
      installedBrowsers.find((b) => b.recommended) ?? installedBrowsers[0] ?? null;
    return preferred ? preferred.label : "未检测到浏览器";
  });

  let selectedAppWindowsTotalBytes = $derived.by<number>(() => {
    const st = selectedApp?.storage;
    if (!st) return 0;
    return (
      st.installer_cache_bytes +
      st.windows_prefix_bytes +
      st.windows_logs_bytes +
      st.windows_backups_bytes
    );
  });

  let selectedAppWebappTotalBytes = $derived.by<number>(() => {
    const st = selectedApp?.storage;
    if (!st) return 0;
    return st.webapp_profile_bytes;
  });

  let selectedAppProtonId = $derived<string>(
    selectedApp?.profile.proton_tool_id ?? "",
  );

  // ==================== Timers & Lifecycle ====================

  function stopDownloadPoller() {
    if (downloadPollTimer) {
      clearInterval(downloadPollTimer);
      downloadPollTimer = null;
    }
    downloadPollInFlight = false;
  }

  onDestroy(() => {
    destroyed = true;
    downloadRunToken += 1;
    stopDownloadPoller();
    if (copiedResetTimer) {
      clearTimeout(copiedResetTimer);
      copiedResetTimer = null;
    }
  });

  async function refreshHub(showToast = false) {
    const seq = ++hubReqSeq;
    loading = true;
    try {
      const data = await inspectSoftwareHub();
      if (destroyed || seq !== hubReqSeq) return false;
      hub = data;
      const client = data.apps.find((app) => !app.roadmap_only)?.windows;
      if (!client?.installed) {
        latestVersion = updateError = null;
        upgradePending = false;
      } else if ((compareClientVersions(client.installed_version, latestVersion) ?? -1) >= 0) {
        upgradePending = false;
        updateError = null;
      }
      if (showToast) {
        const protonCount = data.proton_tools.filter((p) => p.installed).length;
        const browserCount = data.browsers.filter((b) => b.installed).length;
        toast.ok(
          `软件专区环境已刷新（${protonCount} 个 Proton · ${browserCount} 个可用浏览器）`,
        );
      }
      return true;
    } catch (e) {
      if (destroyed || seq !== hubReqSeq) return false;
      toast.error(`探测软件专区环境失败：${String(e)}`);
      return false;
    } finally {
      if (!destroyed && seq === hubReqSeq) {
        loading = false;
      }
    }
  }

  onMount(() => {
    void refreshHub(false);
    void resumeDownloadMonitor();
  });

  // ==================== Helpers ====================

  function openAppDetail(appId: string, tab: DetailTabId) {
    selectedAppId = appId;
    detailTab = tab;
    pendingDangerAction = null;
  }

  function backToOverview() {
    selectedAppId = null;
    pendingDangerAction = null;
  }

  function shortRuntimeTag(runtimeName: string | null): string {
    if (!runtimeName) return "自动匹配运行时";
    const lower = runtimeName.toLowerCase();
    if (lower.includes("sniper")) return "Sniper";
    if (lower.includes("soldier")) return "Soldier";
    if (lower.includes("slr4") || lower.includes("4.0")) return "SLR4";
    return runtimeName;
  }

  function candidateSourceLabel(source: string): string {
    switch (source) {
      case "registry_uninstall":
      case "registry_system":
      case "registry_user":
        return "注册表卸载项";
      case "shortcut_lnk":
        return "快捷方式解析";
      case "standard_dir":
        return "标准安装目录";
      case "saved_profile":
      case "manual":
        return "已绑定主程序";
      default:
        return source || "扫描发现";
    }
  }

  function extractActionMessage(res: SoftwareActionResult | string): string {
    if (typeof res === "string") return res;
    return res.message || "操作已完成";
  }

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

  // ==================== Profile & Actions ====================

  async function patchProfile(
    appId: string,
    patch: Omit<SoftwareProfileUpdateReq, "app_id">,
    key: string,
    successMsg?: string,
  ) {
    if (busyProfileKey !== null) return;
    busyProfileKey = key;
    try {
      await updateSoftwareProfile({ app_id: appId, ...patch });
      await refreshHub(false);
      if (successMsg) {
        toast.ok(successMsg);
      }
    } catch (e) {
      toast.error(String(e));
      await refreshHub(false);
    } finally {
      if (!destroyed) {
        busyProfileKey = null;
      }
    }
  }

  // A download belongs to the backend and may outlive this view.
  async function resumeDownloadMonitor() {
    const token = downloadRunToken;
    try {
      const snap = await getSoftwareDownloadProgress();
      if (destroyed || token !== downloadRunToken || !snap.active) return;
      busyDownload = true;
      downloadProgress = snap;
      startDownloadPoller(token, true);
    } catch {
      // Startup inspection can still populate the rest of the page.
    }
  }

  function startDownloadPoller(token: number, resumed: boolean) {
    downloadPollTimer = setInterval(async () => {
      if (destroyed || token !== downloadRunToken || !busyDownload || downloadPollInFlight) {
        return;
      }
      downloadPollInFlight = true;
      try {
        const snap = await getSoftwareDownloadProgress();
        if (destroyed || token !== downloadRunToken || !busyDownload) return;
        if (snap.active || resumed) downloadProgress = snap;
        if (resumed && !snap.active) {
          stopDownloadPoller();
          busyDownload = false;
          await refreshHub(false);
        }
      } catch {
        // Ignore transient polling errors
      } finally {
        if (token === downloadRunToken) downloadPollInFlight = false;
      }
    }, 500);
  }

  async function handleCheckUpdate(app: SoftwareAppOverview) {
    if (checkingUpdate || busyDownload || busyLaunchInstaller || destroyed) return;
    checkingUpdate = true;
    latestVersion = updateError = null;
    try {
      const [latest, refreshed] = await Promise.all([checkSoftwareUpdate(app.id), refreshHub()]);
      if (!refreshed) {
        if (!destroyed) updateError = "未能确认本机客户端版本，请重新检查更新";
        return;
      }
      if (!destroyed && primaryApp?.id === app.id && primaryApp.windows.installed) {
        latestVersion = latest;
      }
    } catch (e) {
      if (!destroyed) updateError = e instanceof Error ? e.message : String(e);
    } finally {
      checkingUpdate = false;
    }
  }

  async function handleDownloadInstaller(
    app: SoftwareAppOverview,
    forceRedownload = false,
    updateTarget: string | null = null,
  ) {
    if (busyDownload || busyLaunchInstaller || checkingUpdate || destroyed) return;
    if (updateTarget) {
      updateError = null;
      upgradePending = false;
    }
    stopDownloadPoller();
    const token = ++downloadRunToken;
    busyDownload = true;
    downloadProgress = {
      active: true,
      app_id: app.id,
      stage: "checking_version",
      version: updateTarget,
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 4,
      message: "正在向 api.bilibili.com 查询官方最新安装包版本…",
    };

    startDownloadPoller(token, false);

    try {
      const res = await downloadSoftwareInstaller(app.id, forceRedownload, updateTarget);
      if (destroyed || token !== downloadRunToken) return;
      downloadProgress = {
        active: false,
        app_id: res.app_id,
        stage: "done",
        version: res.version,
        downloaded_bytes: res.size_bytes,
        total_bytes: res.size_bytes,
        percent: 100,
        message: res.message,
      };
      if (updateTarget) {
        if (res.version !== updateTarget) throw new Error("安装包版本已变化，请重新检查更新");
      } else {
        toast.ok(res.message);
        await refreshHub(false);
      }
    } catch (e) {
      if (destroyed || token !== downloadRunToken) return;
      downloadProgress = {
        active: false,
        app_id: app.id,
        stage: "error",
        version: downloadProgress?.version ?? null,
        downloaded_bytes: downloadProgress?.downloaded_bytes ?? 0,
        total_bytes: downloadProgress?.total_bytes ?? 0,
        percent: downloadProgress?.percent ?? 0,
        message: String(e),
      };
      if (updateTarget) updateError = e instanceof Error ? e.message : String(e);
      toast.error(`下载官方安装包失败：${String(e)}`);
      await refreshHub(false);
      return;
    } finally {
      if (token === downloadRunToken) {
        stopDownloadPoller();
        if (!destroyed) {
          busyDownload = false;
        }
      }
    }
    // Never auto-launch from a resumed download or after leaving the software view.
    if (updateTarget && !destroyed && token === downloadRunToken) {
      await handleLaunchInstaller(app, updateTarget);
    }
  }

  async function handleApplyCjkFonts(app: SoftwareAppOverview) {
    if (busyCjkFonts) return;
    busyCjkFonts = true;
    try {
      const res = await applySoftwareCjkFonts(app.id);
      toast.ok(extractActionMessage(res));
      await refreshHub(false);
    } catch (e) {
      toast.error(`配置中文字体失败：${String(e)}`);
    } finally {
      busyCjkFonts = false;
    }
  }

  async function handleLaunchInstaller(app: SoftwareAppOverview, updateTarget: string | null = null) {
    if (busyLaunchInstaller || busyDownload) return;
    if (busyLaunchWindows) {
      if (updateTarget) updateError = "客户端正在启动，请先退出客户端再升级。";
      return;
    }
    busyLaunchInstaller = true;
    windowsLaunchAlert = null;
    try {
      const res = await launchSoftwareInstaller(app.id, updateTarget);
      if (destroyed) return;
      upgradePending = Boolean(updateTarget);
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      const message = `启动官方安装器失败：${String(e)}`;
      if (updateTarget) updateError = message;
      else windowsLaunchAlert = { appId: app.id, message, suggestWebapp: true };
      toast.error(message);
      await refreshHub(false);
    } finally {
      busyLaunchInstaller = false;
    }
  }

  async function handleRescanExe(app: SoftwareAppOverview) {
    if (busyRescan) return;
    busyRescan = true;
    try {
      const res = await rescanSoftwareWindowsExe(app.id);
      const wasUpgrading = upgradePending;
      if (!(await refreshHub(false))) return;
      if (wasUpgrading) {
        upgradePending = false;
        const local = primaryApp?.windows.installed_version ?? null;
        if ((compareClientVersions(local, latestVersion) ?? -1) >= 0) {
          toast.ok(`已检测到哔哩哔哩 ${local}`);
        } else {
          toast.warn("尚未检测到目标版本，请确认升级向导已完成后重试");
        }
      } else if (Array.isArray(res)) {
        if (res.length > 0) {
          toast.ok(`扫描完成：发现 ${res.length} 个候选主程序`);
        } else {
          toast.warn("暂未在容器内扫描到主程序 .exe，请确认安装完成后重试或手动选择");
        }
      } else {
        toast.ok("已重新扫描容器主程序");
      }
    } catch (e) {
      toast.error(`扫描主程序失败：${String(e)}`);
    } finally {
      busyRescan = false;
    }
  }

  async function handlePickExe(app: SoftwareAppOverview) {
    if (busyPickExe) return;
    busyPickExe = true;
    try {
      const picked = await pickSoftwareExePath(app.id);
      if (!picked) return;
      toast.ok(`已手动绑定主程序：${picked.split("/").pop() ?? picked}`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`手动选择 .exe 失败：${String(e)}`);
    } finally {
      busyPickExe = false;
    }
  }

  async function handleLaunchWindows(app: SoftwareAppOverview, diagnosticNoSandbox = false) {
    if (busyLaunchWindows || busyLaunchInstaller) return;
    busyLaunchWindows = true;
    windowsLaunchAlert = null;
    try {
      const res = await launchSoftwareWindows(app.id, diagnosticNoSandbox);
      if (res.fallback_suggested) {
        windowsLaunchAlert = {
          appId: app.id,
          message: res.message,
          commandSummary: res.command_summary,
          suggestWebapp: true,
        };
        toast.warn(res.message);
      } else {
        toast.ok(res.message);
      }
      await refreshHub(false);
    } catch (e) {
      const msg = String(e);
      windowsLaunchAlert = {
        appId: app.id,
        message: `启动 Windows 官方客户端失败：${msg}`,
        suggestWebapp: true,
      };
      toast.error(`启动客户端失败：${msg}`);
      await refreshHub(false);
    } finally {
      busyLaunchWindows = false;
    }
  }

  async function handleLaunchWebapp(app: SoftwareAppOverview) {
    if (busyLaunchWebapp) return;
    busyLaunchWebapp = true;
    try {
      const res = await launchSoftwareWebapp(app.id);
      windowsLaunchAlert = null;
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`启动网页独立窗口失败：${String(e)}`);
    } finally {
      busyLaunchWebapp = false;
    }
  }

  function launchDefault(app: SoftwareAppOverview) {
    if (app.profile.default_mode === "webapp") {
      if (!app.webapp.available) return openAppDetail(app.id, "webapp");
      return handleLaunchWebapp(app);
    }
    if (!app.windows.installed) return openAppDetail(app.id, "windows");
    return handleLaunchWindows(app);
  }

  async function handleLaunchDiagnostics(app: SoftwareAppOverview) {
    if (busyLaunchDiag) return;
    busyLaunchDiag = true;
    try {
      const res = await launchSoftwareWebappDiagnostics(app.id);
      toast.info(res.message);
    } catch (e) {
      toast.error(`打开解码诊断页失败：${String(e)}`);
    } finally {
      busyLaunchDiag = false;
    }
  }

  async function handleSyncShortcut(
    app: SoftwareAppOverview,
    mode: SoftwareMode,
    createDesktop = true,
  ) {
    if (busyShortcutKey !== null) return;
    busyShortcutKey = `${mode}:sync`;
    try {
      const info = await syncSoftwareShortcut(app.id, mode, createDesktop);
      const modeLabel = mode === "windows" ? "Windows 官方客户端" : "网页独立窗口";
      toast.ok(
        info.desktop_exists
          ? `已创建 / 更新「${app.name}（${modeLabel}）」桌面图标与应用菜单入口`
          : `已更新「${app.name}（${modeLabel}）」应用菜单入口`,
      );
      await refreshHub(false);
    } catch (e) {
      toast.error(`同步快捷方式失败：${String(e)}`);
    } finally {
      busyShortcutKey = null;
    }
  }

  async function handleRemoveShortcut(app: SoftwareAppOverview, mode: SoftwareMode) {
    if (busyShortcutKey !== null) return;
    busyShortcutKey = `${mode}:remove`;
    try {
      const res = await removeSoftwareShortcut(app.id, mode);
      toast.info(extractActionMessage(res));
      await refreshHub(false);
    } catch (e) {
      toast.error(`移除快捷方式失败：${String(e)}`);
    } finally {
      busyShortcutKey = null;
    }
  }

  async function handleClearCache(app: SoftwareAppOverview, target: SoftwareCacheTarget) {
    if (busyCacheTarget !== null) return;
    busyCacheTarget = target;
    try {
      const res = await clearSoftwareCache(
        app.id, target, target === "webapp" ? app.webapp.profile_dir : undefined,
      );
      if (target === "installer") downloadProgress = null;
      const freedNote = res.freed_bytes > 0 ? `（释放 ${formatBytes(res.freed_bytes)}）` : "";
      toast.ok(`${res.message}${freedNote}`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`清理缓存失败：${String(e)}`);
    } finally {
      busyCacheTarget = null;
    }
  }

  async function handleBackupPrefix(app: SoftwareAppOverview) {
    if (busyBackup) return;
    busyBackup = true;
    try {
      const res = await backupSoftwarePrefix(app.id);
      toast.ok(extractActionMessage(res));
      await refreshHub(false);
    } catch (e) {
      toast.error(`备份容器注册表失败：${String(e)}`);
    } finally {
      busyBackup = false;
    }
  }

  async function handleConfirmDangerAction(app: SoftwareAppOverview, action: DangerActionId) {
    if (busyDangerAction !== null) return;
    busyDangerAction = action;
    try {
      let res: SoftwareActionResult;
      if (action === "reset_prefix") {
        res = await resetSoftwareWindowsPrefix(app.id, true);
      } else if (action === "uninstall_windows") {
        res = await uninstallSoftwareMode(app.id, "windows", true);
        downloadProgress = null;
        windowsLaunchAlert = null;
      } else {
        if (!pendingWebappDir || pendingWebappDir !== app.webapp.profile_dir) {
          pendingDangerAction = null;
          throw new Error("浏览器配置目录已变化，请重新确认");
        }
        res = await uninstallSoftwareMode(app.id, "webapp", true, pendingWebappDir);
      }
      pendingDangerAction = null;
      const freedNote = res.freed_bytes > 0 ? `（释放 ${formatBytes(res.freed_bytes)}）` : "";
      toast.ok(`${res.message}${freedNote}`);
      await refreshHub(false);
    } catch (e) {
      pendingDangerAction = null;
      toast.error(`执行维护操作失败：${String(e)}`);
      await refreshHub(false);
    } finally {
      busyDangerAction = null;
    }
  }

  async function handleOpenFolder(app: SoftwareAppOverview, kind: SoftwareFolderKind) {
    if (busyOpenFolder !== null) return;
    busyOpenFolder = kind;
    try {
      const msg = await openSoftwareFolder(app.id, kind);
      toast.info(msg);
    } catch (e) {
      toast.error(`打开目录失败：${String(e)}`);
    } finally {
      busyOpenFolder = null;
    }
  }
</script>

{#snippet clientUpdate(app: SoftwareAppOverview)}
  {#if app.windows.installed}
    {@const current = app.windows.installed_version}
    {@const order = compareClientVersions(current, latestVersion)}
    {@const canUpgrade = order !== null && order < 0 && !updateError}
    {@const busy = checkingUpdate || busyDownload || busyLaunchInstaller || busyLaunchWindows || busyRescan || busyDangerAction !== null}
    <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border/70 pt-2.5">
      <div class="min-w-0 space-y-1 text-xs text-ink-muted" aria-live="polite">
        <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span>当前版本 <strong class="text-ink tabular-nums">{current ?? "未识别"}</strong></span>
          {#if latestVersion}
            <span>官方版本 <strong class="text-ink tabular-nums">{latestVersion}</strong></span>
          {/if}
          {#if busyDownload}
            <span class="text-accent">正在准备安装包 {downloadProgress?.percent.toFixed(0) ?? 0}%</span>
          {:else if busyLaunchInstaller}
            <span class="text-accent">正在启动官方向导…</span>
          {:else if upgradePending}
            <span class="text-accent">请在原目录完成升级，然后重新检测版本。</span>
          {:else if canUpgrade}
            <span class="text-accent font-medium">有新版本</span>
          {:else if order === 0}
            <span class="text-ok">已是最新版本</span>
          {:else if order !== null && order > 0}
            <span class="text-ok">当前版本高于官网版本</span>
          {/if}
        </div>
        {#if updateError}
          <p class="text-warn break-words">{updateError}</p>
        {:else if !current}
          <p>请在「设置与排障」重新扫描主程序，或下载官方安装包手动安装。</p>
        {:else if canUpgrade && !busy && !upgradePending}
          <p>{app.windows.running_now
            ? "请先退出客户端和安装程序，然后重新检查更新。"
            : "将校验官方安装包，在原 Proton 容器中启动升级向导。请选择原安装目录。"}</p>
        {/if}
      </div>
      <div class="flex flex-wrap items-center gap-2">
        {#if upgradePending}
          <button type="button" disabled={busy} onclick={() => handleRescanExe(app)}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50">
            <Search class="h-3.5 w-3.5" />
            {busyRescan ? "检测中…" : "重新检测版本"}
          </button>
        {:else}
          <button type="button" disabled={busy} onclick={() => handleCheckUpdate(app)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50">
            <RefreshCw class="h-3.5 w-3.5 text-accent {checkingUpdate ? 'animate-spin' : ''}" />
            {checkingUpdate ? "检查中…" : "检查更新"}
          </button>
          {#if canUpgrade && latestVersion}
            <button type="button" disabled={busy || app.windows.running_now}
              onclick={() => handleDownloadInstaller(app, false, latestVersion)}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-50">
              <Download class="h-3.5 w-3.5" />
              升级至 {latestVersion}
            </button>
          {/if}
        {/if}
      </div>
    </div>
  {/if}
{/snippet}

<div class="space-y-4 min-w-0">
  {#if selectedApp === null}
    <!-- ======================================================================
         OVERVIEW MODE: Software Hub (`软件专区`)
         ====================================================================== -->
    <div class="flex flex-wrap items-center justify-between gap-3 min-w-0">
      <div class="min-w-0">
        <h1 class="ld-page-title">软件专区</h1>
        <p class="ld-page-desc">
          管理桌面软件、掌机触屏键盘、中文输入法和手机扫码打字
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2 shrink-0">
        <div
          class="ld-seg inline-flex items-center gap-0.5"
          role="tablist"
          aria-label="软件专区子板块切换"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeSection === "apps"}
            onclick={() => (activeSection = "apps")}
            class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'apps'
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            <AppWindow class="h-3.5 w-3.5" />
            <span>桌面软件</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeSection === "ime"}
            onclick={() => (activeSection = "ime")}
            class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'ime'
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            <Keyboard class="h-3.5 w-3.5" />
            <span>输入法与键盘</span>
          </button>
        </div>

        {#if activeSection === "apps"}
          <button
            type="button"
            onclick={() => refreshHub(true)}
            disabled={loading}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 shrink-0"
          >
            <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
            <span>刷新探测</span>
          </button>
        {/if}
      </div>
    </div>

    {#if activeSection === "ime"}
      <InputMethodSection
        {onNavigateGameMode}
        onStatusUpdated={() => void refreshHub(false)}
      />
    {:else}
    <!-- Compact Single-Row Environment Telemetry Strip -->
    {#if hub}
      <div class="ld-sub-tile px-4 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs min-w-0">
        <div class="flex flex-wrap items-center gap-x-3 gap-y-1 min-w-0">
          <span class="inline-flex items-center gap-1.5 whitespace-nowrap">
            <Cpu class="h-3.5 w-3.5 {installedProtons.length > 0 ? 'text-ok' : 'text-warn'}" />
            <span class="text-ink-muted">Proton：</span>
            <span class="font-semibold font-mono tabular-nums {installedProtons.length > 0 ? 'text-ink' : 'text-warn'}">
              {installedProtons.length} 个
            </span>
          </span>

          <span class="text-border hidden sm:inline">·</span>

          <span class="inline-flex items-center gap-1.5 min-w-0">
            <Globe class="h-3.5 w-3.5 {installedBrowsers.length > 0 ? 'text-accent' : 'text-warn'} shrink-0" />
            <span class="text-ink-muted shrink-0">浏览器：</span>
            <span class="font-medium text-ink truncate max-w-[190px]" title={telemetryBrowserLabel}>
              {telemetryBrowserLabel}
            </span>
          </span>

          <span class="text-border hidden sm:inline">·</span>

          <span class="inline-flex items-center gap-1.5 whitespace-nowrap">
            <Languages class="h-3.5 w-3.5 {hub.diagnostics.cjk_sans_font ? 'text-ok' : 'text-warn'}" />
            <span class="text-ink-muted">字体：</span>
            <span class="font-medium {hub.diagnostics.cjk_sans_font ? 'text-ok' : 'text-warn'}">
              {hub.diagnostics.cjk_sans_font ? "就绪" : "待检"}
            </span>
          </span>

          <span class="text-border hidden sm:inline">·</span>

          <button
            type="button"
            onclick={() => (activeSection = "ime")}
            class="inline-flex items-center gap-1.5 rounded-md px-1.5 py-0.5 -my-0.5 hover:bg-accent-soft transition-colors cursor-pointer whitespace-nowrap"
            title="点击前往输入法与远程键盘管理"
          >
            <span
              class="h-1.5 w-1.5 rounded-full {hub.diagnostics.fcitx5_running ? 'bg-ok' : 'bg-ink-subtle'}"
            ></span>
            <span class="text-ink-muted">Fcitx5：</span>
            <span class="font-medium {hub.diagnostics.fcitx5_running ? 'text-ok' : 'text-accent'}">
              {hub.diagnostics.fcitx5_running ? "运行中" : "去配置"}
            </span>
          </button>
        </div>

        <span class="inline-flex items-center gap-1.5 text-ink-muted shrink-0 whitespace-nowrap">
          <HardDrive class="h-3.5 w-3.5 text-accent" />
          <span>可用</span>
          <span class="font-mono font-semibold text-ink tabular-nums">
            {formatBytes(hub.free_bytes)}
          </span>
        </span>
      </div>
    {:else if loading}
      <div class="ld-glass-card px-4 py-3 text-xs text-ink-muted flex items-center gap-2">
        <RefreshCw class="h-3.5 w-3.5 animate-spin text-accent" />
        <span>正在探测 Proton 兼容层、浏览器与宿主机中文环境…</span>
      </div>
    {:else}
      <div class="ld-glass-card px-4 py-3 flex flex-wrap items-center justify-between gap-2 text-xs text-ink-muted">
        <span class="inline-flex items-center gap-2">
          <AlertTriangle class="h-4 w-4 text-warn shrink-0" />
          <span>暂时未能读取软件专区状态，请重试环境探测。</span>
        </span>
        <button
          type="button"
          onclick={() => refreshHub(true)}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-medium cursor-pointer"
        >
          <RefreshCw class="h-3.5 w-3.5" />
          <span>重新探测</span>
        </button>
      </div>
    {/if}

    <!-- Primary Hero Dual-Mode Card: Bilibili -->
    {#if primaryApp}
      {@const app = primaryApp}
      <section class="ld-glass-card overflow-hidden min-w-0">
        <!-- Hero Header: Left 16:9 Architectural Illustration + Right Summary & Default Mode Switcher -->
        <div class="grid grid-cols-1 lg:grid-cols-[340px_1fr] border-b border-border min-w-0">
          <div class="relative aspect-[16/9] lg:aspect-auto lg:min-h-[196px] w-full overflow-hidden bg-[#141518] shrink-0">
            <img
              src={bilibiliCard}
              alt="哔哩哔哩双模式托管视觉图"
              class="h-full w-full object-cover object-center"
            />
            <div class="pointer-events-none absolute inset-0 bg-gradient-to-b from-black/50 via-transparent to-black/25"></div>
            <div class="absolute top-2.5 left-3 right-3 flex items-center justify-between gap-2">
              <span
                class="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-black/65 backdrop-blur-md px-2.5 py-0.5 text-xs font-medium text-white"
              >
                <span class="h-1.5 w-1.5 rounded-full bg-emerald-400"></span>
                <span>官方客户端 · 双轨隔离</span>
              </span>
              {#if app.profile.playback_verified}
                <span
                  class="inline-flex items-center gap-1 rounded-full border border-emerald-400/35 bg-emerald-500/20 backdrop-blur-md px-2 py-0.5 text-xs font-medium text-emerald-200"
                >
                  <CheckCircle2 class="h-3 w-3" />
                  <span>播放已验证</span>
                </span>
              {/if}
            </div>
          </div>

          <div class="p-5 flex flex-col justify-between gap-4 min-w-0">
            <div class="space-y-2 min-w-0">
              <div class="flex items-start justify-between gap-3">
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-baseline gap-2">
                    <h2 class="text-lg font-bold tracking-tight text-ink">
                      {app.name}
                    </h2>
                    <span class="font-mono text-xs text-ink-muted">{app.english_name}</span>
                    <span class="text-xs text-ink-subtle">· {app.category} · 官方直连双模式</span>
                  </div>
                  <p class="text-sm text-ink-body mt-1.5 leading-relaxed">
                    {app.summary}
                  </p>
                </div>

                <button
                  type="button"
                  onclick={() => openAppDetail(app.id, app.profile.default_mode === "webapp" ? "webapp" : "windows")}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-medium text-accent cursor-pointer shrink-0"
                >
                  <span>进入控制台</span>
                  <ArrowRight class="h-3.5 w-3.5" />
                </button>
              </div>
            </div>

            <!-- Default Launch Mode Quick Pill Switcher (Single Primary CTA in Hero, Clean Secondary Rows Below) -->
            <div class="flex flex-wrap items-center justify-between gap-3 pt-3 border-t border-border/75">
              <div class="flex flex-wrap items-center gap-2 min-w-0">
                <span class="text-xs font-medium text-ink-muted shrink-0">默认启动</span>
                <div
                  class="ld-seg inline-flex items-center gap-0.5"
                  role="group"
                  aria-label="切换哔哩哔哩默认启动方式"
                >
                  <button
                    type="button"
                    disabled={busyProfileKey !== null}
                    onclick={() =>
                      patchProfile(
                        app.id,
                        { default_mode: "windows" },
                        "default_mode",
                        "已将「Windows 端」设为默认优先启动方式",
                      )}
                    class="rounded-lg px-3 py-1 text-xs font-medium cursor-pointer transition-colors disabled:opacity-60 {app.profile.default_mode === 'windows'
                      ? 'ld-seg-active text-ink'
                      : 'text-ink-muted hover:text-ink'}"
                  >
                    Windows 端
                  </button>
                  <button
                    type="button"
                    disabled={busyProfileKey !== null}
                    onclick={() =>
                      patchProfile(
                        app.id,
                        { default_mode: "webapp" },
                        "default_mode",
                        "已将「网页独立窗口」设为默认优先启动方式",
                      )}
                    class="rounded-lg px-3 py-1 text-xs font-medium cursor-pointer transition-colors disabled:opacity-60 {app.profile.default_mode === 'webapp'
                      ? 'ld-seg-active text-ink'
                      : 'text-ink-muted hover:text-ink'}"
                  >
                    网页独立窗口
                  </button>
                </div>
                {#if app.profile.last_launch_at}
                  <span class="text-xs font-mono text-ink-subtle tabular-nums hidden xl:inline">
                    上次启动 {formatTimeShort(app.profile.last_launch_at)}
                  </span>
                {/if}
              </div>

              <button
                type="button"
                onclick={() => launchDefault(app)}
                disabled={busyLaunchWindows || busyLaunchInstaller || busyLaunchWebapp || busyProfileKey !== null}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 shrink-0"
              >
                <Play class="h-3.5 w-3.5" />
                {app.profile.default_mode === "webapp"
                  ? (app.webapp.available ? "启动哔哩哔哩（网页端）" : "设置浏览器")
                  : (app.windows.installed ? "启动哔哩哔哩（Windows 端）" : "安装 Windows 端")}
              </button>
            </div>
          </div>
        </div>

        <!-- Two-Row Dual-Mode Action Rows -->
        <div class="p-4 space-y-3 min-w-0">
          <!-- Row 1: Windows Official Client -->
          <div class="ld-sub-tile p-4 space-y-2.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-3 min-w-0">
              <div class="flex items-start gap-3 min-w-0 flex-1">
                <span
                  class="inline-flex h-9 w-9 items-center justify-center rounded-xl border border-accent/25 bg-accent-soft text-accent shrink-0 mt-0.5"
                >
                  <Monitor class="h-4 w-4" />
                </span>
                <div class="min-w-0 space-y-1 flex-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <h3 class="text-sm font-semibold text-ink">
                      Windows 官方客户端
                    </h3>
                    <span
                      class="ld-pill border {app.windows.installed
                        ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                        : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                    >
                      {app.windows.installed ? "已安装" : "待安装"}
                    </span>
                    {#if app.profile.default_mode === "windows"}
                      <span class="text-xs font-medium text-accent">· 默认</span>
                    {/if}
                  </div>
                  <p class="text-xs text-ink-muted leading-relaxed font-mono">
                    {[
                      app.windows.selected_proton_name,
                      app.windows.matched_runtime_name ? shortRuntimeTag(app.windows.matched_runtime_name) : null,
                      app.windows.fonts_configured ? "中文字体已配" : null,
                    ]
                      .filter(Boolean)
                      .join(" · ") || "Proton 独立容器 · 本地缓存"}
                  </p>
                </div>
              </div>

              <div class="flex flex-wrap items-center gap-2 shrink-0">
                {#if app.windows.installed}
                  <button
                    type="button"
                    onclick={() => handleLaunchWindows(app)}
                    disabled={busyLaunchWindows || busyLaunchInstaller || busyProfileKey !== null}
                    class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
                  >
                    <Play class="h-3.5 w-3.5 text-accent" />
                    <span>{busyLaunchWindows ? "启动中…" : "直接启动"}</span>
                  </button>
                {:else}
                  <button
                    type="button"
                    onclick={() => openAppDetail(app.id, "windows")}
                    class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold cursor-pointer"
                  >
                    <Download class="h-3.5 w-3.5" />
                    <span>安装向导</span>
                  </button>
                {/if}

                <button
                  type="button"
                  onclick={() => openAppDetail(app.id, "windows")}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
                >
                  <Wrench class="h-3.5 w-3.5 text-accent" />
                  <span>设置与排障</span>
                </button>

                <button
                  type="button"
                  onclick={() => handleSyncShortcut(app, "windows", true)}
                  disabled={!app.windows.installed || busyShortcutKey !== null}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  {#if app.windows.shortcut.desktop_exists}
                    <Check class="h-3.5 w-3.5 text-ok" />
                    <span>已建桌面图标</span>
                  {:else}
                    <AppWindow class="h-3.5 w-3.5 text-ink-muted" />
                    <span>{busyShortcutKey === "windows:sync" ? "生成中…" : "桌面图标"}</span>
                  {/if}
                </button>
              </div>
            </div>

            {@render clientUpdate(app)}

            <!-- Inline Launch Fallback Alert -> One-Click WebApp Open -->
            {#if windowsLaunchAlert && windowsLaunchAlert.appId === app.id}
              <div
                class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2.5"
              >
                <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
                  <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
                  <div class="min-w-0 space-y-0.5">
                    <p class="font-medium break-words">{windowsLaunchAlert.message}</p>
                    <p class="text-xs text-ink-muted">
                      {app.webapp.available ? "可以先用网页独立窗口观看视频。" : "请在控制台检查运行环境和浏览器设置。"}
                    </p>
                  </div>
                </div>
                <div class="flex items-center gap-1.5 shrink-0">
                  {#if windowsLaunchAlert.suggestWebapp && app.webapp.available}
                    <button
                      type="button"
                      onclick={() => handleLaunchWebapp(app)}
                      disabled={busyLaunchWebapp}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-60"
                    >
                      <Globe class="h-3 w-3" />
                      <span>改用网页独立窗口打开</span>
                    </button>
                  {/if}
                  <button
                    type="button"
                    onclick={() => (windowsLaunchAlert = null)}
                    aria-label="关闭提示"
                    class="ld-btn-ghost rounded-lg p-1 text-ink-muted hover:text-ink cursor-pointer"
                  >
                    <X class="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            {/if}
          </div>

          <!-- Row 2: Native Linux WebApp Independent Window -->
          <div class="ld-sub-tile p-4 flex flex-wrap items-center justify-between gap-3 min-w-0">
            <div class="flex items-start gap-3 min-w-[260px] flex-1">
              <span
                class="inline-flex h-9 w-9 items-center justify-center rounded-xl border border-emerald-500/25 bg-emerald-500/12 text-ok shrink-0 mt-0.5"
              >
                <Globe class="h-4 w-4" />
              </span>
              <div class="min-w-0 space-y-1 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <h3 class="text-sm font-semibold text-ink">
                    网页独立窗口
                  </h3>
                  <span
                    class="ld-pill border {app.webapp.available
                      ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                      : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                  >
                    {app.webapp.available ? "即开即用" : "浏览器不可用"}
                  </span>
                  {#if app.profile.default_mode === "webapp"}
                    <span class="text-xs font-medium text-accent">· 默认</span>
                  {/if}
                </div>
                <p class="text-xs text-ink-muted leading-relaxed">
                  {app.webapp.selected_browser_label ?? "Microsoft Edge"} · 原生硬件加速 · 独立登录态
                </p>
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-2 shrink-0">
              <button
                type="button"
                onclick={() => handleLaunchWebapp(app)}
                disabled={!app.webapp.available || busyLaunchWebapp}
                class="{app.profile.default_mode === 'webapp' ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                <Play class="h-3.5 w-3.5 {app.profile.default_mode === 'webapp' ? '' : 'text-ok'}" />
                <span>{busyLaunchWebapp ? "启动中…" : "启动窗口"}</span>
              </button>

              <button
                type="button"
                onclick={() => handleSyncShortcut(app, "webapp", true)}
                disabled={!app.webapp.available || busyShortcutKey !== null}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                {#if app.webapp.shortcut.desktop_exists}
                  <Check class="h-3.5 w-3.5 text-ok" />
                  <span>已建图标</span>
                {:else}
                  <AppWindow class="h-3.5 w-3.5 text-ink-muted" />
                  <span>{busyShortcutKey === "webapp:sync" ? "创建中…" : "桌面图标"}</span>
                {/if}
              </button>

              <button
                type="button"
                onclick={() => handleLaunchDiagnostics(app)}
                disabled={!app.webapp.available || busyLaunchDiag}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
              >
                <Stethoscope class="h-3.5 w-3.5 text-accent" />
                <span>解码诊断</span>
              </button>

              <button
                type="button"
                onclick={() => openAppDetail(app.id, "webapp")}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer whitespace-nowrap"
              >
                <SlidersHorizontal class="h-3.5 w-3.5 text-ink-muted" />
                <span>设置</span>
              </button>
            </div>
          </div>
        </div>
      </section>
    {/if}

    <!-- Future Ecosystem Roadmap (Collapsible so active software owns the 1280x800 viewport!) -->
    {#if roadmapApps.length > 0}
      <div class="ld-glass-card overflow-hidden min-w-0">
        <button
          type="button"
          onclick={() => (showRoadmap = !showRoadmap)}
          class="w-full px-5 py-3.5 flex items-center justify-between gap-3 text-left cursor-pointer hover:bg-panel-alt/50 transition-colors"
        >
          <div class="flex items-center gap-2.5 min-w-0">
            <Sparkles class="h-4 w-4 text-accent shrink-0" />
            <span class="text-sm font-semibold text-ink">后续生态规划（{roadmapApps.length} 款）</span>
            <span class="text-xs text-ink-muted truncate hidden sm:inline">
              {roadmapApps.map((r) => r.name).join(" · ")}
            </span>
          </div>
          <span class="text-xs font-medium text-accent shrink-0">
            {showRoadmap ? "收起 ▲" : "展开查看 ▼"}
          </span>
        </button>

        {#if showRoadmap}
          <div class="border-t border-border p-4 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3.5 min-w-0">
            {#each roadmapApps as item (item.id)}
              <div class="ld-sub-tile p-4 flex flex-col justify-between gap-3 min-w-0">
                <div class="space-y-1.5 min-w-0">
                  <div class="flex items-center justify-between gap-2">
                    <h3 class="text-sm font-semibold text-ink truncate">{item.name}</h3>
                    <span class="rounded-md bg-panel-alt px-2 py-0.5 text-xs text-ink-muted shrink-0">
                      {item.category}
                    </span>
                  </div>
                  <p class="text-xs text-ink-body leading-relaxed">
                    {item.summary}
                  </p>
                </div>
                <div class="pt-2 border-t border-border/75 text-xs text-ink-subtle truncate">
                  {item.planned_modes.join(" · ")}
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
    {/if}
  {:else}
    <!-- ======================================================================
         DETAIL WORKSPACE: Selected Software (`哔哩哔哩 Bilibili`)
         ====================================================================== -->
    {@const app = selectedApp}
    <section class="ld-glass-card p-4 space-y-4 min-w-0">
      <!-- Breadcrumb + Header Bar -->
      <div class="flex flex-wrap items-start justify-between gap-3 min-w-0">
        <div class="min-w-0 space-y-2.5 flex-1">
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={backToOverview}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer shrink-0"
            >
              <ArrowLeft class="h-3.5 w-3.5" />
              <span>返回软件专区</span>
            </button>
            <span class="text-xs text-ink-subtle">/</span>
            <span class="text-xs font-medium text-ink truncate">
              {app.name} ({app.english_name})
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-3 min-w-0">
            <div class="h-12 w-22 rounded-xl overflow-hidden border border-border bg-[#141518] shrink-0 shadow-sm">
              <img
                src={bilibiliCard}
                alt={`${app.name} 缩略图`}
                class="h-full w-full object-cover object-center"
              />
            </div>
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-base font-semibold tracking-tight text-ink">
                  {app.name} · 双模式控制中心
                </h2>
                <span class="rounded-full border border-emerald-500/25 bg-emerald-500/12 px-2 py-0.5 text-xs font-medium text-ok">
                  官方直连 · 双模式隔离
                </span>
                {#if app.profile.playback_verified}
                  <span class="rounded-full border border-accent/30 bg-accent-soft px-2 py-0.5 text-xs font-medium text-accent">
                    播放已验证
                  </span>
                {/if}
              </div>
              <p class="text-sm leading-relaxed text-ink-muted">
                Windows 客户端独立 Proton 容器与原生 Linux 网页独立窗口完全分离，按需使用、互不影响。
              </p>
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <div
            class="ld-seg inline-flex items-center gap-0.5"
            role="group"
            aria-label="详情页默认启动模式选择"
          >
            <button
              type="button"
              disabled={busyProfileKey !== null}
              onclick={() =>
                patchProfile(
                  app.id,
                  { default_mode: "windows" },
                  "detail_default_mode",
                  "默认启动方式已切换为 Windows 官方客户端",
                )}
              class="rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer transition-colors disabled:opacity-60 {app.profile.default_mode === 'windows'
                ? 'ld-seg-active text-ink'
                : 'text-ink-muted hover:text-ink'}"
            >
              Windows 优先
            </button>
            <button
              type="button"
              disabled={busyProfileKey !== null}
              onclick={() =>
                patchProfile(
                  app.id,
                  { default_mode: "webapp" },
                  "detail_default_mode",
                  "默认启动方式已切换为网页独立窗口",
                )}
              class="rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer transition-colors disabled:opacity-60 {app.profile.default_mode === 'webapp'
                ? 'ld-seg-active text-ink'
                : 'text-ink-muted hover:text-ink'}"
            >
              独立窗口优先
            </button>
          </div>

          <button
            type="button"
            onclick={() => refreshHub(true)}
            disabled={loading}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
            <span>刷新探测</span>
          </button>
        </div>
      </div>

      <!-- Optional App Warnings -->
      {#if app.warnings.length > 0}
        <div class="rounded-xl border border-amber-500/30 bg-amber-500/8 px-3.5 py-2.5 space-y-1">
          {#each app.warnings as warn, idx (`app-warn-${idx}`)}
            <div class="flex items-start gap-2 text-xs text-ink-muted">
              <AlertTriangle class="h-3.5 w-3.5 text-warn shrink-0 mt-0.5" />
              <span>{warn}</span>
            </div>
          {/each}
        </div>
      {/if}

      <!-- 3 Clean Detail Workspace Tabs -->
      <div
        class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 pt-0.5"
        role="tablist"
        aria-label="哔哩哔哩双模式功能标签页"
      >
        <button
          type="button"
          role="tab"
          aria-selected={detailTab === "windows"}
          onclick={() => {
            detailTab = "windows";
            pendingDangerAction = null;
          }}
          class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {detailTab === 'windows'
            ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
            : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <Monitor class="h-4 w-4 {detailTab === 'windows' ? 'text-accent' : 'text-ink-muted'} shrink-0" />
              <span class="text-xs font-semibold text-ink truncate">Windows 官方客户端</span>
            </div>
            <span
              class="rounded-md border px-1.5 py-0.5 text-xs font-medium shrink-0 {app.windows.installed
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
            >
              {app.windows.installed ? "已安装" : "待安装"}
            </span>
          </div>
          <p class="text-sm leading-relaxed text-ink-muted mt-1 truncate">
            {app.windows.running_now ? "上次探测到该容器有进程运行" : "窗口与缩放 · 版本更新 · 渲染排障"}
          </p>
        </button>

        <button
          type="button"
          role="tab"
          aria-selected={detailTab === "webapp"}
          onclick={() => {
            detailTab = "webapp";
            pendingDangerAction = null;
          }}
          class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {detailTab === 'webapp'
            ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
            : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <Globe class="h-4 w-4 {detailTab === 'webapp' ? 'text-accent' : 'text-ink-muted'} shrink-0" />
              <span class="text-xs font-semibold text-ink truncate">网页独立窗口</span>
            </div>
            <span
              class="rounded-md border px-1.5 py-0.5 text-xs font-medium shrink-0 {app.webapp.available
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
            >
              {app.webapp.available ? "即开即用" : "浏览器不可用"}
            </span>
          </div>
          <p class="text-sm leading-relaxed text-ink-muted mt-1 truncate">
            {app.webapp.running_now ? "上次探测到网页独立窗口的相关进程" : "首选浏览器 · 独立隔离配置 · 解码诊断"}
          </p>
        </button>

        <button
          type="button"
          role="tab"
          aria-selected={detailTab === "storage"}
          onclick={() => {
            detailTab = "storage";
            pendingDangerAction = null;
          }}
          class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {detailTab === 'storage'
            ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
            : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <HardDrive class="h-4 w-4 {detailTab === 'storage' ? 'text-accent' : 'text-ink-muted'} shrink-0" />
              <span class="text-xs font-semibold text-ink truncate">存储、备份与环境体检</span>
            </div>
            <span class="rounded-md border border-border bg-panel px-1.5 py-0.5 font-mono text-xs text-ink-muted shrink-0 tabular-nums">
              {formatBytes(selectedAppWindowsTotalBytes + selectedAppWebappTotalBytes)}
            </span>
          </div>
          <p class="text-sm leading-relaxed text-ink-muted mt-1 truncate">
            双模式独立体积 · 中文环境诊断 · 安全清理与卸载
          </p>
        </button>
      </div>

      <!-- ====================================================================
           TAB 1: Windows 官方客户端
           ==================================================================== -->
      {#if detailTab === "windows"}
        <div class="space-y-3.5 min-w-0">
          {#if app.windows.installed}
            <BilibiliDisplay
              settings={app.profile.windows_display}
              running={app.windows.running_now}
              disabled={busyProfileKey !== null || busyLaunchInstaller || busyLaunchWindows ||
                busyDownload || busyRescan || busyDangerAction !== null || busyShortcutKey !== null}
              onChange={(windows_display) => patchProfile(
                app.id,
                { windows_display },
                "windows_display",
                "显示设置已保存，下次启动哔哩哔哩时生效",
              )}
            />
          {/if}

          <!-- Step 1: Official Direct Download -->
          <div class="ld-sub-tile p-4 space-y-3 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-xs font-bold shrink-0">
                  1
                </span>
                <h3 class="text-xs sm:text-sm font-semibold text-ink">
                  官方直链下载（api.bilibili.com 查版 · dl.hdslb.com 下载）
                </h3>
              </div>
              <span
                class="rounded-md border px-2 py-0.5 text-xs font-medium shrink-0 {app.windows.installer_downloaded
                  ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                  : 'bg-panel border-border text-ink-muted'}"
              >
                {app.windows.installer_downloaded
                  ? `已缓存 ${app.windows.installer_version ?? "官方安装器"}`
                  : "未下载安装包"}
              </span>
            </div>

            {@render clientUpdate(app)}

            <p class="text-sm text-ink-muted leading-relaxed">
              从哔哩哔哩官方 CDN 下载，检查安装包格式并记录 SHA-256。复用和启动前会对照这份本地记录检查文件是否发生变化。
            </p>

            {#if app.windows.installer_downloaded}
              <div class="rounded-xl border border-border bg-panel p-3 space-y-1.5 text-xs min-w-0">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="font-semibold text-ink">
                      缓存安装包版本：{app.windows.installer_version ?? "未知"}
                    </span>
                    <span class="font-mono text-xs text-ink-muted tabular-nums">
                      体积：{formatBytes(app.windows.installer_size_bytes)}
                    </span>
                  </div>
                  {#if app.windows.installer_sha256}
                    <button
                      type="button"
                      onclick={() =>
                        app.windows.installer_sha256 &&
                        copyText("bili-sha256", app.windows.installer_sha256, "SHA-256 摘要")}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-medium cursor-pointer shrink-0"
                    >
                      {#if copiedKey === "bili-sha256"}
                        <Check class="h-3 w-3 text-ok" />
                        <span class="text-ok">已复制 SHA-256</span>
                      {:else}
                        <Copy class="h-3 w-3" />
                        <span>复制 SHA-256</span>
                      {/if}
                    </button>
                  {/if}
                </div>
                {#if app.windows.installer_sha256}
                  <p class="font-mono text-xs text-ink-subtle break-all">
                    SHA-256：{app.windows.installer_sha256}
                  </p>
                {/if}
                <p class="font-mono text-xs text-ink-subtle truncate" title={app.windows.installer_path}>
                  文件：{app.windows.installer_path}
                </p>
              </div>
            {/if}

            {#if downloadProgress?.app_id === app.id && (busyDownload || downloadProgress.stage === "done" || downloadProgress.stage === "error")}
              <div class="rounded-xl border border-border bg-panel p-3 space-y-1.5 text-xs min-w-0">
                <div class="flex items-start justify-between gap-2 min-w-0">
                  <span
                    class="font-medium {downloadProgress.stage === 'error'
                      ? 'text-danger break-words'
                      : downloadProgress.stage === 'done'
                        ? 'text-ok truncate'
                        : 'text-ink truncate'}"
                  >
                    {downloadProgress.message}
                  </span>
                  <span class="font-mono text-xs text-ink-muted shrink-0 tabular-nums">
                    {downloadProgress.percent.toFixed(0)}%
                  </span>
                </div>
                {#if busyDownload || downloadProgress.stage === "done"}
                  <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                    <div
                      class="h-full rounded-full transition-all duration-300 {downloadProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
                      style={`width: ${Math.max(4, Math.min(100, downloadProgress.percent))}%`}
                    ></div>
                  </div>
                  {#if downloadProgress.total_bytes > 0}
                    <div class="flex items-center justify-between text-xs font-mono text-ink-subtle tabular-nums">
                      <span>{downloadProgress.version ? `版本 ${downloadProgress.version}` : "官方 CDN 直连"}</span>
                      <span>
                        {formatBytes(downloadProgress.downloaded_bytes)} / {formatBytes(downloadProgress.total_bytes)}
                      </span>
                    </div>
                  {/if}
                {/if}
              </div>
            {/if}

            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onclick={() => handleDownloadInstaller(app, false)}
                disabled={busyDownload || busyLaunchInstaller || checkingUpdate}
                class="{app.windows.installer_downloaded ? 'ld-btn-ghost' : 'ld-btn-pri'} inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
              >
                <Download class="h-3.5 w-3.5 {busyDownload ? 'animate-bounce' : ''}" />
                <span>
                  {busyDownload
                    ? "正在下载官方安装器…"
                    : app.windows.installer_downloaded
                      ? "下载或校验官方安装包"
                      : "下载哔哩哔哩官方安装包"}
                </span>
              </button>

              {#if app.windows.installer_downloaded}
                <button
                  type="button"
                  onclick={() => handleDownloadInstaller(app, true)}
                  disabled={busyDownload || busyLaunchInstaller || checkingUpdate}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw class="h-3.5 w-3.5 text-accent" />
                  <span>强制重新下载</span>
                </button>
              {/if}

              <button
                type="button"
                onclick={() => handleOpenFolder(app, "downloads")}
                disabled={busyOpenFolder !== null}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
                <span>打开下载目录</span>
              </button>
            </div>
          </div>

          <!-- Step 2: Proton Compatibility Layer & CJK Fonts -->
          <div class="ld-sub-tile p-4 space-y-3 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-xs font-bold shrink-0">
                  2
                </span>
                <h3 class="text-xs sm:text-sm font-semibold text-ink">
                  Proton 兼容层与中文字体配置
                </h3>
              </div>
              <span
                class="rounded-md border px-2 py-0.5 text-xs font-medium shrink-0 {app.windows.fonts_configured
                  ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                  : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
              >
                {app.windows.fonts_configured ? "中文字体已配置" : "待配置中文字体"}
              </span>
            </div>

            <div class="grid grid-cols-1 lg:grid-cols-2 gap-3 min-w-0">
              <!-- Proton Selector + Auto-Matched Runtime -->
              <div class="rounded-xl border border-border bg-panel p-3 space-y-2.5 min-w-0">
                <label class="block space-y-1.5">
                  <span class="text-xs font-medium text-ink">选择已安装的 Proton 兼容层</span>
                  <select
                    value={selectedAppProtonId}
                    disabled={busyProfileKey !== null || installedProtons.length === 0}
                    onchange={(e) => {
                      const nextId = e.currentTarget.value;
                      patchProfile(
                        app.id,
                        { proton_tool_id: nextId },
                        "proton_tool_id",
                        nextId ? `已切换 Proton 兼容层为 ${nextId}` : "已恢复自动选择 Proton",
                      );
                    }}
                    class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                  >
                    {#if selectedAppProtonId && !installedProtons.some((t) => t.tool_id === selectedAppProtonId)}
                      <option value={selectedAppProtonId}>
                        {selectedAppProtonId}（已固定但未安装）
                      </option>
                    {/if}
                    {#if installedProtons.length === 0}
                      <option value="">未检测到已安装的 Proton</option>
                    {:else}
                      <option value="">自动选择（{app.windows.selected_proton_name && !selectedAppProtonId ? app.windows.selected_proton_name : "优先匹配运行时"}）</option>
                      {#each installedProtons as tool (tool.tool_id)}
                        <option value={tool.tool_id}>
                          {tool.display_name}{tool.recommended ? "（推荐）" : ""}
                        </option>
                      {/each}
                    {/if}
                  </select>
                </label>

                <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/80 bg-panel-alt/70 px-2.5 py-2 text-xs">
                  <div class="flex items-center gap-1.5 min-w-0">
                    <Cpu class="h-3.5 w-3.5 text-accent shrink-0" />
                    <span class="text-ink-muted shrink-0">自动匹配运行时：</span>
                    <span class="font-mono text-ink truncate">
                      {app.windows.matched_runtime_name ?? "未识别运行时"}
                    </span>
                  </div>
                  <span
                    class="rounded px-1.5 py-0.2 text-xs font-medium shrink-0 {app.windows.matched_runtime_installed
                      ? 'bg-emerald-500/12 text-ok'
                      : 'bg-amber-500/12 text-warn'}"
                  >
                    {app.windows.matched_runtime_installed ? "已就绪" : app.windows.matched_runtime_name ? "待 Steam 补齐" : "未确认"}
                  </span>
                </div>

                <div class="flex items-start gap-1.5 text-xs text-ink-subtle leading-relaxed">
                  <Info class="h-3.5 w-3.5 text-accent shrink-0 mt-0.5" />
                  <span>
                    提示：跨大版本切换 Proton（如 Proton 9.0 ↔ 10.0）前，建议先在「存储、备份与环境体检」中备份容器注册表，避免容器初始化兼容性变化。
                  </span>
                </div>
              </div>

              <!-- Noto CJK Font Mapping -->
              <div class="rounded-xl border border-border bg-panel p-3 flex flex-col justify-between gap-2.5 min-w-0">
                <div class="space-y-1.5 min-w-0">
                  <div class="flex items-center justify-between gap-2">
                    <span class="text-xs font-semibold text-ink inline-flex items-center gap-1.5">
                      <Languages class="h-3.5 w-3.5 text-accent" />
                      <span>容器中文字体映射</span>
                    </span>
                    <span class="text-xs {app.windows.fonts_configured ? 'text-ok' : 'text-warn'} font-medium">
                      {app.windows.fonts_configured ? "已配置" : "建议修复"}
                    </span>
                  </div>
                  <p class="text-sm text-ink-muted leading-relaxed">
                    优先使用 Noto CJK，也可使用系统中支持简体中文的其他字体。请先完全退出客户端和安装器，再修复字体映射。
                  </p>
                  {#if hub?.diagnostics.cjk_sans_font}
                    <p class="text-xs font-mono text-ink-subtle truncate">
                      宿主机检测：{hub.diagnostics.cjk_sans_font}
                      {#if hub.diagnostics.cjk_serif_font}
                        · {hub.diagnostics.cjk_serif_font}
                      {/if}
                    </p>
                  {/if}
                </div>

                <button
                  type="button"
                  onclick={() => handleApplyCjkFonts(app)}
                  disabled={busyCjkFonts || busyLaunchInstaller}
                  class="{app.windows.fonts_configured ? 'ld-btn-ghost' : 'ld-btn-pri'} w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
                >
                  <Languages class="h-3.5 w-3.5" />
                  <span>
                    {busyCjkFonts
                      ? "正在映射中文字体…"
                      : app.windows.fonts_configured
                        ? "重新修复中文字体"
                        : "一键修复中文字体"}
                  </span>
                </button>
              </div>
            </div>
          </div>

          <!-- Step 3: Interactive Installation & Main Executable Binding -->
          <div class="ld-sub-tile p-4 space-y-3 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-xs font-bold shrink-0">
                  3
                </span>
                <h3 class="text-xs sm:text-sm font-semibold text-ink">
                  交互安装与主程序定位
                </h3>
              </div>
              <span
                class="rounded-md border px-2 py-0.5 text-xs font-medium shrink-0 {app.windows.installed && app.windows.exe_path
                  ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                  : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
              >
                {app.windows.installed && app.windows.exe_path ? "已绑定主程序" : "待安装或扫描"}
              </span>
            </div>

            <p class="text-sm text-ink-muted leading-relaxed">
              {app.windows.installed
                ? "如需手动安装，请先退出客户端，并在向导中选择原安装目录。完成后重新扫描主程序。"
                : "请在独立 Proton 容器中完成官方安装向导，使用默认路径即可。安装完成后重新扫描主程序。"}
            </p>

            {#if app.windows.exe_path}
              <div class="rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3 py-2 space-y-0.5 min-w-0">
                <div class="flex items-center gap-1.5 text-xs font-medium text-ok">
                  <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
                  <span>当前已绑定主程序</span>
                </div>
                <p class="font-mono text-xs text-ink break-all">
                  {app.windows.exe_path}
                </p>
              </div>
            {/if}

            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onclick={() => handleLaunchInstaller(app)}
                disabled={!app.windows.installer_downloaded || busyLaunchInstaller || busyLaunchWindows || busyDownload || (compareClientVersions(app.windows.installed_version, app.windows.installer_version) ?? 0) > 0}
                class="{!app.windows.installed && app.windows.installer_downloaded ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Play class="h-3.5 w-3.5" />
                <span>{busyLaunchInstaller ? "正在拉起安装器…"
                  : (compareClientVersions(app.windows.installed_version, app.windows.installer_version) ?? 0) > 0
                    ? "缓存版本过旧，请重新下载" : "启动官方安装器"}</span>
              </button>

              <button
                type="button"
                onclick={() => handleRescanExe(app)}
                disabled={busyRescan}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Search class="h-3.5 w-3.5 text-accent" />
                <span>{busyRescan ? "扫描中…" : "重新自动扫描 Bilibili.exe"}</span>
              </button>

              <button
                type="button"
                onclick={() => handlePickExe(app)}
                disabled={busyPickExe}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <FolderOpen class="h-3.5 w-3.5 text-ink-muted" />
                <span>{busyPickExe ? "等待选择…" : "手动选择 .exe"}</span>
              </button>
            </div>

            <!-- Multiple / Detected Candidate List -->
            {#if app.windows.candidates.length > 0}
              <div class="space-y-1.5 pt-1 min-w-0">
                <div class="flex items-center justify-between text-xs text-ink-subtle">
                  <span>扫描到的候选主程序（{app.windows.candidates.length} 个）</span>
                  {#if app.windows.candidates.length > 1}
                    <span>可一键切换绑定目标</span>
                  {/if}
                </div>
                <div class="space-y-1.5">
                  {#each app.windows.candidates as cand (cand.path)}
                    {@const isBound = app.windows.exe_path === cand.path}
                    <div
                      class="rounded-xl border px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-xs min-w-0 {isBound
                        ? 'border-accent/45 bg-accent-soft/35'
                        : 'border-border bg-panel'}"
                    >
                      <div class="min-w-0 flex-1 space-y-0.5">
                        <div class="flex flex-wrap items-center gap-1.5">
                          <span class="font-semibold text-ink">{cand.file_name}</span>
                          <span class="rounded border border-border bg-panel-alt px-1.5 py-0.2 text-xs text-ink-muted">
                            {candidateSourceLabel(cand.source)}
                          </span>
                          {#if cand.size_bytes > 0}
                            <span class="font-mono text-xs text-ink-subtle tabular-nums">
                              {formatBytes(cand.size_bytes)}
                            </span>
                          {/if}
                        </div>
                        <p class="font-mono text-xs text-ink-subtle truncate" title={cand.path}>
                          {cand.path}
                        </p>
                      </div>

                      {#if isBound}
                        <span class="inline-flex items-center gap-1 rounded-lg border border-emerald-500/25 bg-emerald-500/12 px-2 py-0.5 text-xs font-medium text-ok shrink-0">
                          <Check class="h-3 w-3" />
                          <span>当前绑定</span>
                        </span>
                      {:else}
                        <button
                          type="button"
                          disabled={busyProfileKey !== null}
                          onclick={() =>
                            patchProfile(
                              app.id,
                              { detected_exe_path: cand.path },
                              `bind:${cand.path}`,
                              `已绑定主程序：${cand.file_name}`,
                            )}
                          class="ld-btn-ghost rounded-lg px-2.5 py-1 text-xs font-medium text-accent cursor-pointer shrink-0 disabled:opacity-50"
                        >
                          一键绑定
                        </button>
                      {/if}
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
          </div>

          <!-- Step 4: 4-Tier Render Mode Cards + Launch / Verified Toggle + Collapsible Troubleshooting -->
          <div class="ld-sub-tile p-4 space-y-4 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-xs font-bold shrink-0">
                  4
                </span>
                <h3 class="text-xs sm:text-sm font-semibold text-ink">
                  4 档渲染兼容模式与启动控制
                </h3>
              </div>
              <span class="text-xs text-ink-subtle">
                遇到黑屏、绿屏或花屏时按左到右依次切换排查
              </span>
            </div>

            <!-- 4-Tier Render Mode Cards -->
            <div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-2.5 min-w-0">
              {#each RENDER_MODE_OPTIONS as opt (opt.id)}
                {@const active = app.profile.render_mode === opt.id}
                <button
                  type="button"
                  disabled={busyProfileKey !== null}
                  onclick={() =>
                    patchProfile(
                      app.id,
                      { render_mode: opt.id },
                      `render:${opt.id}`,
                      `已将渲染模式切换为「${opt.title}」`,
                    )}
                  class="text-left rounded-xl border p-3 flex flex-col justify-between gap-2 transition-all cursor-pointer disabled:opacity-60 min-w-0 {active
                    ? 'border-accent bg-accent-soft/50 shadow-sm'
                    : 'border-border bg-panel hover:border-border-strong'}"
                >
                  <div class="space-y-1.5 min-w-0">
                    <div class="flex items-center justify-between gap-1.5">
                      <span class="text-xs font-semibold text-ink truncate">{opt.title}</span>
                      {#if active}
                        <CheckCircle2 class="h-3.5 w-3.5 text-accent shrink-0" />
                      {/if}
                    </div>
                    <p class="text-sm text-ink-muted leading-relaxed">
                      {opt.desc}
                    </p>
                  </div>
                  <div class="pt-1">
                    <span
                      class="inline-flex items-center rounded-md border px-1.5 py-0.2 text-xs font-medium {active
                        ? 'border-accent/35 bg-accent/15 text-accent'
                        : 'border-border bg-panel-alt text-ink-subtle'}"
                    >
                      {opt.badge}
                    </span>
                  </div>
                </button>
              {/each}
            </div>

            <!-- Primary Run, Shortcut & Playback Verified Row -->
            <div class="rounded-xl border border-border bg-panel p-3 flex flex-wrap items-center justify-between gap-3 min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onclick={() => handleLaunchWindows(app)}
                  disabled={!app.windows.installed || busyLaunchWindows || busyLaunchInstaller || busyProfileKey !== null}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Play class="h-3.5 w-3.5" />
                  <span>{busyLaunchWindows ? "启动中…" : "启动客户端"}</span>
                </button>

                <button
                  type="button"
                  onclick={() => handleSyncShortcut(app, "windows", true)}
                  disabled={!app.windows.installed || busyShortcutKey !== null}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <AppWindow class="h-3.5 w-3.5 text-accent" />
                  <span>
                    {busyShortcutKey === "windows:sync"
                      ? "同步中…"
                      : app.windows.shortcut.desktop_exists
                        ? "更新桌面与应用图标"
                        : "创建或更新桌面图标"}
                  </span>
                </button>

                {#if app.windows.shortcut.desktop_exists || app.windows.shortcut.menu_exists}
                  <button
                    type="button"
                    onclick={() => handleRemoveShortcut(app, "windows")}
                    disabled={busyShortcutKey !== null}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                  >
                    <span>移除图标</span>
                  </button>
                {/if}
              </div>

              <!-- Playback Verified Switch -->
              <div class="flex items-center gap-2.5 shrink-0">
                <span class="text-xs font-medium text-ink-muted">标记播放已验证</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={app.profile.playback_verified}
                  aria-label="标记视频播放已验证"
                  disabled={busyProfileKey !== null}
                  onclick={() =>
                    patchProfile(
                      app.id,
                      { playback_verified: !app.profile.playback_verified },
                      "playback_verified",
                      !app.profile.playback_verified
                        ? "已标记：Windows 客户端播放验证通过"
                        : "已取消播放验证标记",
                    )}
                  class="ld-switch relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full p-0.5 disabled:opacity-60"
                >
                  <span
                    class="pointer-events-none inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {app.profile.playback_verified
                      ? 'translate-x-4'
                      : 'translate-x-0'}"
                  ></span>
                </button>
              </div>
            </div>

            <!-- Fallback Banner inside Detail Tab if Windows launch failed -->
            {#if windowsLaunchAlert && windowsLaunchAlert.appId === app.id}
              <div
                class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5"
              >
                <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
                  <AlertTriangle class="h-4 w-4 text-warn shrink-0 mt-0.5" />
                  <span class="break-words">{windowsLaunchAlert.message}</span>
                </div>
                {#if windowsLaunchAlert.suggestWebapp && app.webapp.available}
                  <button
                    type="button"
                    onclick={() => handleLaunchWebapp(app)}
                    disabled={busyLaunchWebapp}
                    class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer shrink-0 disabled:opacity-60"
                  >
                    <Globe class="h-3 w-3" />
                    <span>改用网页独立窗口打开</span>
                  </button>
                {/if}
              </div>
            {/if}

            <!-- Collapsible Advanced Troubleshooting Drawer -->
            <div class="rounded-xl border border-border bg-panel/70 overflow-hidden">
              <button
                type="button"
                onclick={() => (showAdvancedTroubleshoot = !showAdvancedTroubleshoot)}
                class="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-left hover:bg-panel-alt/60 transition-colors cursor-pointer"
              >
                <div class="flex items-center gap-2 min-w-0">
                  <Wrench class="h-3.5 w-3.5 text-accent shrink-0" />
                  <span class="text-xs font-semibold text-ink">高级排障选项</span>
                  <span class="text-xs text-ink-subtle truncate">
                    Fcitx5 XIM · PROTON_LOG 诊断日志 · Chromium GPU / Sandbox 参数
                  </span>
                </div>
                {#if showAdvancedTroubleshoot}
                  <ChevronUp class="h-4 w-4 text-ink-muted shrink-0" />
                {:else}
                  <ChevronDown class="h-4 w-4 text-ink-muted shrink-0" />
                {/if}
              </button>

              {#if showAdvancedTroubleshoot}
                <div class="p-3.5 pt-2 border-t border-border space-y-2.5 min-w-0">
                  <!-- Option 1: Fcitx5 XIM -->
                  <div class="rounded-xl border border-border bg-panel p-3 flex flex-wrap items-center justify-between gap-3">
                    <div class="min-w-0 flex-1 space-y-0.5">
                      <div class="text-xs font-medium text-ink">Fcitx5 中文输入法 XIM 桥接</div>
                      <p class="text-sm leading-relaxed text-ink-muted">
                        向 Windows 容器注入 <code class="font-mono text-ink">XMODIFIERS=@im=fcitx</code> 与 UTF-8 中文环境，改善搜索与发弹幕中文输入。
                      </p>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={app.profile.enable_fcitx_xim}
                      aria-label="切换 Fcitx5 中文输入法 XIM"
                      disabled={busyProfileKey !== null}
                      onclick={() =>
                        patchProfile(
                          app.id,
                          { enable_fcitx_xim: !app.profile.enable_fcitx_xim },
                          "enable_fcitx_xim",
                          !app.profile.enable_fcitx_xim ? "已开启 Fcitx5 XIM 桥接" : "已关闭 Fcitx5 XIM 桥接",
                        )}
                      class="ld-switch relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full p-0.5 disabled:opacity-60"
                    >
                      <span
                        class="pointer-events-none inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {app.profile.enable_fcitx_xim
                          ? 'translate-x-4'
                          : 'translate-x-0'}"
                      ></span>
                    </button>
                  </div>

                  <!-- Option 2: PROTON_LOG=1 + Open Logs Directory -->
                  <div class="rounded-xl border border-border bg-panel p-3 flex flex-wrap items-center justify-between gap-3">
                    <div class="min-w-0 flex-1 space-y-0.5">
                      <div class="flex flex-wrap items-center gap-2">
                        <span class="text-xs font-medium text-ink">PROTON_LOG=1 诊断日志</span>
                        {#if app.windows.latest_log_path}
                          <span class="font-mono text-xs text-ink-subtle truncate max-w-[260px]" title={app.windows.latest_log_path}>
                            最新：{app.windows.latest_log_path.split("/").pop()}
                          </span>
                        {/if}
                      </div>
                      <p class="text-sm leading-relaxed text-ink-muted">
                        排障时开启以输出 Proton 运行日志；日常建议关闭，避免日志持续占用磁盘空间。
                      </p>
                    </div>
                    <div class="flex items-center gap-2 shrink-0">
                      <button
                        type="button"
                        onclick={() => handleOpenFolder(app, "logs")}
                        disabled={busyOpenFolder !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                      >
                        <FolderOpen class="h-3.5 w-3.5 text-accent" />
                        <span>打开日志目录</span>
                      </button>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={app.profile.enable_proton_log}
                        aria-label="切换 PROTON_LOG 诊断日志"
                        disabled={busyProfileKey !== null}
                        onclick={() =>
                          patchProfile(
                            app.id,
                            { enable_proton_log: !app.profile.enable_proton_log },
                            "enable_proton_log",
                            !app.profile.enable_proton_log
                              ? "已开启 PROTON_LOG=1 诊断日志"
                              : "已关闭 PROTON_LOG=1 诊断日志",
                          )}
                        class="ld-switch relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full p-0.5 disabled:opacity-60"
                      >
                        <span
                          class="pointer-events-none inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {app.profile.enable_proton_log
                            ? 'translate-x-4'
                            : 'translate-x-0'}"
                        ></span>
                      </button>
                    </div>
                  </div>

                  <!-- Option 3: --in-process-gpu -->
                  <div class="rounded-xl border border-border bg-panel p-3 flex flex-wrap items-center justify-between gap-3">
                    <div class="min-w-0 flex-1 space-y-0.5">
                      <div class="flex items-center gap-1.5">
                        <span class="text-xs font-medium text-ink font-mono">--in-process-gpu</span>
                        <span class="rounded border border-border bg-panel-alt px-1.5 py-0.2 text-xs text-ink-subtle">
                          实验项
                        </span>
                      </div>
                      <p class="text-sm leading-relaxed text-ink-muted">
                        将 Chromium GPU 线程合并至主进程，少数 Proton 版本下可改善 GPU 子进程崩溃。
                      </p>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={app.profile.enable_in_process_gpu}
                      aria-label="切换 in-process-gpu 实验参数"
                      disabled={busyProfileKey !== null}
                      onclick={() =>
                        patchProfile(
                          app.id,
                          { enable_in_process_gpu: !app.profile.enable_in_process_gpu },
                          "enable_in_process_gpu",
                          !app.profile.enable_in_process_gpu
                            ? "已开启 --in-process-gpu 实验项"
                            : "已关闭 --in-process-gpu 实验项",
                        )}
                      class="ld-switch relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full p-0.5 disabled:opacity-60"
                    >
                      <span
                        class="pointer-events-none inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {app.profile.enable_in_process_gpu
                          ? 'translate-x-4'
                          : 'translate-x-0'}"
                      ></span>
                    </button>
                  </div>

                  <div class="rounded-xl border border-amber-500/25 bg-amber-500/[0.04] p-3 flex flex-wrap items-center justify-between gap-3">
                    <div class="min-w-0 flex-1 space-y-1">
                      <span class="inline-flex items-center gap-1 text-xs font-medium text-danger">
                        <ShieldAlert class="h-3.5 w-3.5" />
                        仅本次关闭沙盒（--no-sandbox）
                      </span>
                      <p class="text-sm leading-relaxed text-ink-muted">
                        仅用于排查沙盒报错。请先退出客户端，测试时勿登录或打开外部链接，结束后完全退出。此参数不会写入设置和快捷方式。
                      </p>
                    </div>
                    <button
                      type="button"
                      disabled={!app.windows.installed || busyLaunchWindows || busyLaunchInstaller || busyProfileKey !== null}
                      onclick={() => handleLaunchWindows(app, true)}
                      class="ld-btn-ghost rounded-lg px-2.5 py-1.5 text-xs font-medium text-danger cursor-pointer disabled:opacity-50"
                    >
                      {busyLaunchWindows ? "启动中…" : "关闭沙盒并启动一次"}
                    </button>
                  </div>
                </div>
              {/if}
            </div>
          </div>
        </div>

      <!-- ====================================================================
           TAB 2: 网页独立窗口
           ==================================================================== -->
      {:else if detailTab === "webapp"}
        <div class="space-y-3.5 min-w-0">
          <!-- Browser Selection Cards -->
          <div class="ld-sub-tile p-4 space-y-3 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <Globe class="h-4 w-4 text-accent shrink-0" />
                <h3 class="text-xs sm:text-sm font-semibold text-ink">首选浏览器选择</h3>
              </div>
              <span class="text-xs text-ink-subtle">
                优先推荐 Microsoft Edge (Flatpak)，同时兼容 Chrome / Chromium
              </span>
            </div>

            {#if hub && hub.browsers.length > 0}
              <div class="grid grid-cols-1 md:grid-cols-3 gap-2.5 min-w-0">
                {#each hub.browsers as browser (browser.id)}
                  {@const selected =
                    (app.webapp.selected_browser_id ?? app.profile.preferred_browser_id) ===
                    browser.id}
                  <button
                    type="button"
                    disabled={!browser.installed || busyProfileKey !== null}
                    onclick={() =>
                      patchProfile(
                        app.id,
                        { preferred_browser_id: browser.id },
                        `browser:${browser.id}`,
                        `已切换网页独立窗口浏览器为 ${browser.label}`,
                      )}
                    class="text-left rounded-xl border p-3 flex flex-col justify-between gap-2 transition-all min-w-0 {selected
                      ? 'border-accent bg-accent-soft/50 shadow-sm'
                      : browser.installed
                        ? 'border-border bg-panel hover:border-border-strong cursor-pointer'
                        : 'border-border/70 bg-panel/45 opacity-65 cursor-not-allowed'}"
                  >
                    <div class="space-y-1.5 min-w-0">
                      <div class="flex items-center justify-between gap-1.5">
                        <span class="text-xs font-semibold text-ink truncate">{browser.label}</span>
                        {#if selected}
                          <CheckCircle2 class="h-3.5 w-3.5 text-accent shrink-0" />
                        {/if}
                      </div>
                      <div class="flex flex-wrap items-center gap-1">
                        {#if browser.recommended}
                          <span class="rounded border border-emerald-500/25 bg-emerald-500/12 px-1.5 py-0.2 text-xs font-medium text-ok">
                            推荐首选
                          </span>
                        {/if}
                        <span
                          class="rounded border px-1.5 py-0.2 text-xs font-medium {browser.installed
                            ? 'border-border bg-panel-alt text-ink-muted'
                            : 'border-amber-500/25 bg-amber-500/10 text-warn'}"
                        >
                          {browser.installed ? "已安装" : "未安装"}
                        </span>
                        <span class="rounded border border-border bg-panel-alt px-1.5 py-0.2 font-mono text-xs text-ink-subtle">
                          {browser.kind}
                        </span>
                      </div>
                    </div>
                    <p class="font-mono text-xs text-ink-subtle truncate" title={browser.exec_hint}>
                      {browser.exec_hint}
                    </p>
                  </button>
                {/each}
              </div>
            {/if}
            {#if !app.webapp.available}
              <div class="rounded-xl border border-amber-500/30 bg-amber-500/8 p-3 text-xs text-warn">
                {#if app.profile.preferred_browser_id}
                  已选的浏览器不可用。请重新安装或选择其他浏览器，原有配置会保留。
                {:else}
                  尚未检测到 Edge、Chrome 或 Chromium。可在 Discover 中安装 Microsoft Edge Flatpak。
                {/if}
              </div>
            {/if}
          </div>

          <!-- One-Click Launch, Shortcut, Diagnostics & Experimental VA-API -->
          <div class="ld-sub-tile p-4 space-y-3.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="space-y-0.5">
                <h3 class="text-xs sm:text-sm font-semibold text-ink">
                  独立窗口启动与视频解码诊断
                </h3>
                <p class="text-sm leading-relaxed text-ink-muted">
                  原生 Linux 浏览器应用窗口模式运行（支持硬件加速，无 Proton 转换层开销）。
                </p>
              </div>
              <span class="font-mono text-xs text-ink-subtle">{app.webapp.target_url}</span>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onclick={() => handleLaunchWebapp(app)}
                disabled={!app.webapp.available || busyLaunchWebapp}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Play class="h-3.5 w-3.5" />
                <span>{busyLaunchWebapp ? "启动中…" : "立即启动独立窗口"}</span>
              </button>

              <button
                type="button"
                onclick={() => handleSyncShortcut(app, "webapp", true)}
                disabled={!app.webapp.available || busyShortcutKey !== null}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <AppWindow class="h-3.5 w-3.5 text-accent" />
                <span>
                  {busyShortcutKey === "webapp:sync"
                    ? "写入中…"
                    : app.webapp.shortcut.desktop_exists
                      ? "更新桌面与应用菜单快捷方式"
                      : "创建/更新桌面与应用菜单快捷方式"}
                </span>
              </button>

              {#if app.webapp.shortcut.desktop_exists || app.webapp.shortcut.menu_exists}
                <button
                  type="button"
                  onclick={() => handleRemoveShortcut(app, "webapp")}
                  disabled={busyShortcutKey !== null}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                >
                  <span>移除快捷方式</span>
                </button>
              {/if}

              <button
                type="button"
                onclick={() => handleLaunchDiagnostics(app)}
                disabled={!app.webapp.available || busyLaunchDiag}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Stethoscope class="h-3.5 w-3.5 text-accent" />
                <span>
                  打开解码诊断 ({app.webapp.diagnostics_url || "edge://media-internals"})
                </span>
                <ExternalLink class="h-3 w-3 text-ink-subtle" />
              </button>
            </div>

            <!-- Clear 1-line media-internals hint -->
            <div class="rounded-xl border border-border bg-panel px-3 py-2 flex items-start gap-2 text-xs text-ink-muted">
              <Info class="h-3.5 w-3.5 text-accent shrink-0 mt-0.5" />
              <span>
                解码核验方法：先在独立窗口播放任意视频，再点「打开解码诊断」，展开播放器条目查看
                <code class="font-mono text-ink">kVideoDecoderName</code> 即可确认硬件解码是否生效。
              </span>
            </div>

            <!-- Experimental VA-API Toggle (Default OFF) -->
            <div class="rounded-xl border border-border bg-panel p-3 flex flex-wrap items-center justify-between gap-3">
              <div class="min-w-0 flex-1 space-y-0.5">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-xs font-medium text-ink">实验性 VA-API 硬件解码兼容参数</span>
                  <span class="rounded border border-border bg-panel-alt px-1.5 py-0.2 text-xs text-ink-subtle">
                    默认关闭
                  </span>
                </div>
                <p class="text-sm leading-relaxed text-ink-muted">
                  仅当默认状态下经 <code class="font-mono text-ink">media-internals</code> 确认未走硬件解码时可尝试开启；不同浏览器版本行为可能变化，不保证所有编码规格均生效。
                </p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={app.profile.webapp_experimental_vaapi}
                aria-label="切换实验性 VA-API 硬件解码兼容参数"
                disabled={busyProfileKey !== null}
                onclick={() =>
                  patchProfile(
                    app.id,
                    { webapp_experimental_vaapi: !app.profile.webapp_experimental_vaapi },
                    "webapp_experimental_vaapi",
                    !app.profile.webapp_experimental_vaapi
                      ? "已开启实验性 VA-API 参数（下次启动独立窗口生效）"
                      : "已恢复浏览器默认解码参数",
                  )}
                class="ld-switch relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full p-0.5 disabled:opacity-60"
              >
                <span
                  class="pointer-events-none inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {app.profile.webapp_experimental_vaapi
                    ? 'translate-x-4'
                    : 'translate-x-0'}"
                ></span>
              </button>
            </div>
          </div>

          <!-- Profile Isolation Assurance Callout -->
          <div class="rounded-xl border border-emerald-500/25 bg-emerald-500/8 p-3.5 flex flex-wrap items-start justify-between gap-3">
            <div class="flex items-start gap-2.5 min-w-0 flex-1">
              <ShieldCheck class="h-4 w-4 text-ok shrink-0 mt-0.5" />
              <div class="min-w-0 space-y-1">
                <p class="text-xs font-semibold text-ink">
                  私有独立配置目录隔离 · 绝不干扰主浏览器登录与书签
                </p>
                <p class="text-sm text-ink-muted leading-relaxed">
                  哔哩哔哩网页独立窗口的所有登录态、弹幕偏好与缓存均保存在浏览器专属隔离目录中，与您日常使用的主浏览器完全分离，独立清理或移除也不会影响主浏览器数据。
                </p>
                {#if app.webapp.profile_dir}
                  <p class="font-mono text-xs text-ink-subtle break-all">
                    配置目录：{app.webapp.profile_dir}
                  </p>
                {/if}
              </div>
            </div>
            <button
              type="button"
              onclick={() => handleOpenFolder(app, "webapp")}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer shrink-0 disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>打开配置目录</span>
            </button>
          </div>
        </div>

      <!-- ====================================================================
           TAB 3: 存储、备份与环境体检
           ==================================================================== -->
      {:else}
        <div class="space-y-3.5 min-w-0">
          <!-- Dual-Mode Independent Storage Footprint Cards -->
          <div class="grid grid-cols-1 lg:grid-cols-2 gap-3 min-w-0">
            <!-- Windows Client Storage Breakdown -->
            <div class="ld-sub-tile p-4 flex flex-col justify-between gap-3 min-w-0">
              <div class="space-y-2.5 min-w-0">
                <div class="flex items-center justify-between gap-2">
                  <div class="flex items-center gap-2 min-w-0">
                    <Monitor class="h-4 w-4 text-accent shrink-0" />
                    <h3 class="text-xs sm:text-sm font-semibold text-ink truncate">
                      Windows 官方客户端占用
                    </h3>
                  </div>
                  <span class="font-mono text-xs font-semibold text-ink tabular-nums shrink-0">
                    {formatBytes(selectedAppWindowsTotalBytes)}
                  </span>
                </div>

                <div class="space-y-1.5 text-xs">
                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">官方安装包缓存</span>
                    <div class="flex items-center gap-2">
                      <span class="font-mono text-ink tabular-nums">
                        {formatBytes(app.storage.installer_cache_bytes)}
                      </span>
                      <button
                        type="button"
                        onclick={() => handleOpenFolder(app, "downloads")}
                        disabled={busyOpenFolder !== null}
                        title="打开安装包目录"
                        class="text-accent hover:underline text-xs cursor-pointer disabled:opacity-50"
                      >
                        打开
                      </button>
                    </div>
                  </div>

                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">独立 Proton 容器（Prefix）</span>
                    <div class="flex items-center gap-2">
                      <span class="font-mono text-ink tabular-nums">
                        {formatBytes(app.storage.windows_prefix_bytes)}
                      </span>
                      <button
                        type="button"
                        onclick={() => handleOpenFolder(app, "prefix")}
                        disabled={busyOpenFolder !== null}
                        title="打开容器目录"
                        class="text-accent hover:underline text-xs cursor-pointer disabled:opacity-50"
                      >
                        打开
                      </button>
                    </div>
                  </div>

                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">Proton 诊断日志</span>
                    <div class="flex items-center gap-2">
                      <span class="font-mono text-ink tabular-nums">
                        {formatBytes(app.storage.windows_logs_bytes)}
                      </span>
                      <button
                        type="button"
                        onclick={() => handleOpenFolder(app, "logs")}
                        disabled={busyOpenFolder !== null}
                        title="打开日志目录"
                        class="text-accent hover:underline text-xs cursor-pointer disabled:opacity-50"
                      >
                        打开
                      </button>
                    </div>
                  </div>

                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">注册表配置备份</span>
                    <div class="flex items-center gap-2">
                      <span class="font-mono text-ink tabular-nums">
                        {formatBytes(app.storage.windows_backups_bytes)}
                      </span>
                      <button
                        type="button"
                        onclick={() => handleOpenFolder(app, "backups")}
                        disabled={busyOpenFolder !== null}
                        title="打开备份目录"
                        class="text-accent hover:underline text-xs cursor-pointer disabled:opacity-50"
                      >
                        打开
                      </button>
                    </div>
                  </div>
                </div>
              </div>

              <div class="flex items-center justify-between pt-2 border-t border-border/75 text-xs text-ink-subtle">
                <span class="font-mono truncate" title={app.windows.prefix_dir}>
                  {app.windows.prefix_dir || "~/.local/share/lindeck/software/bilibili/prefix"}
                </span>
                <button
                  type="button"
                  onclick={() => handleOpenFolder(app, "root")}
                  disabled={busyOpenFolder !== null}
                  class="text-accent hover:underline shrink-0 ml-2 cursor-pointer disabled:opacity-50"
                >
                  打开总目录
                </button>
              </div>
            </div>

            <!-- WebApp Independent Window Storage Breakdown -->
            <div class="ld-sub-tile p-4 flex flex-col justify-between gap-3 min-w-0">
              <div class="space-y-2.5 min-w-0">
                <div class="flex items-center justify-between gap-2">
                  <div class="flex items-center gap-2 min-w-0">
                    <Globe class="h-4 w-4 text-ok shrink-0" />
                    <h3 class="text-xs sm:text-sm font-semibold text-ink truncate">
                      网页独立窗口占用
                    </h3>
                  </div>
                  <span class="font-mono text-xs font-semibold text-ink tabular-nums shrink-0">
                    {formatBytes(selectedAppWebappTotalBytes)}
                  </span>
                </div>

                <div class="space-y-1.5 text-xs">
                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">私有配置与登录态（不含缓存）</span>
                    <span class="font-mono text-ink tabular-nums">
                      {formatBytes(
                        Math.max(
                          0,
                          app.storage.webapp_profile_bytes - app.storage.webapp_cache_bytes,
                        ),
                      )}
                    </span>
                  </div>

                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">网页磁盘缓存（可安全清理）</span>
                    <span class="font-mono text-ink tabular-nums">
                      {formatBytes(app.storage.webapp_cache_bytes)}
                    </span>
                  </div>

                  <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-center justify-between gap-2">
                    <span class="text-ink-muted">所在磁盘可用空间</span>
                    <span class="font-mono text-ok font-medium tabular-nums">
                      {formatBytes(app.storage.free_bytes)} / {formatBytes(app.storage.total_bytes)}
                    </span>
                  </div>
                </div>
              </div>

              <div class="flex items-center justify-between pt-2 border-t border-border/75 text-xs text-ink-subtle">
                <span class="font-mono truncate" title={app.webapp.profile_dir}>
                  {app.webapp.profile_dir || "独立浏览器配置目录"}
                </span>
                <button
                  type="button"
                  onclick={() => handleOpenFolder(app, "webapp")}
                  disabled={busyOpenFolder !== null}
                  class="text-accent hover:underline shrink-0 ml-2 cursor-pointer disabled:opacity-50"
                >
                  打开目录
                </button>
              </div>
            </div>
          </div>

          <!-- Host Chinese Environment Diagnostics Strip -->
          {#if hub}
            {@const diag = hub.diagnostics}
            <div class="ld-sub-tile p-4 space-y-3 min-w-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <Stethoscope class="h-4 w-4 text-accent shrink-0" />
                  <h3 class="text-xs sm:text-sm font-semibold text-ink">宿主机中文与桌面环境体检</h3>
                </div>
                {#if diag.steamos_immutable}
                  <span class="rounded-md border border-emerald-500/25 bg-emerald-500/12 px-2 py-0.5 text-xs font-medium text-ok">
                    SteamOS 只读根分区未改动
                  </span>
                {/if}
              </div>

              <div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-2.5 min-w-0">
                <div class="rounded-xl border border-border bg-panel p-3 space-y-1 min-w-0">
                  <span class="text-xs text-ink-subtle">桌面会话协议</span>
                  <div class="text-xs font-semibold font-mono text-ink uppercase">
                    {diag.session_type || "UNKNOWN"}
                  </div>
                  <p class="text-xs text-ink-muted">KDE Plasma 桌面会话</p>
                </div>

                <div class="rounded-xl border border-border bg-panel p-3 space-y-1 min-w-0">
                  <span class="text-xs text-ink-subtle">Fcitx5 中文输入法</span>
                  <div class="text-xs font-semibold {diag.fcitx5_running ? 'text-ok' : 'text-warn'}">
                    {diag.fcitx5_running ? "运行中" : "未运行"}
                  </div>
                  <p class="text-xs text-ink-muted truncate" title={diag.fcitx5_status}>
                    {diag.fcitx5_status}
                  </p>
                </div>

                <div class="rounded-xl border border-border bg-panel p-3 space-y-1 min-w-0">
                  <span class="text-xs text-ink-subtle">UTF-8 语言环境</span>
                  <div class="text-xs font-semibold font-mono text-ink truncate">
                    {diag.effective_utf8_locale}
                  </div>
                  <p class="text-xs text-ink-muted truncate">
                    中文 Locale：{diag.available_zh_locale ?? "系统默认回退"}
                  </p>
                </div>

                <div class="rounded-xl border border-border bg-panel p-3 space-y-1 min-w-0">
                  <span class="text-xs text-ink-subtle">中文字体</span>
                  <div class="text-xs font-semibold truncate {diag.cjk_sans_font ? 'text-ok' : 'text-warn'}">
                    {diag.cjk_sans_font ?? "未检测到中文字体"}
                  </div>
                  <p class="text-xs text-ink-muted truncate">
                    已发现 {diag.cjk_font_files.length} 个字体文件
                  </p>
                </div>
              </div>

              {#if diag.notes.length > 0}
                <div class="space-y-1">
                  {#each diag.notes as note, idx (`diag-note-${idx}`)}
                    <div class="flex items-start gap-2 text-xs text-ink-muted">
                      <FileCode2 class="h-3.5 w-3.5 text-ink-subtle shrink-0 mt-0.5" />
                      <span>{note}</span>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}

          <!-- Safe Maintenance & Independent Uninstall Actions (Inline 2-Step Confirmation) -->
          <div class="ld-sub-tile p-4 space-y-4 min-w-0">
            <div class="space-y-2.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <h3 class="text-xs sm:text-sm font-semibold text-ink">日常安全维护（保留登录与已装软件）</h3>
                <span class="text-xs text-ink-subtle">双模式彼此隔离，维护互不影响</span>
              </div>

              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onclick={() => handleClearCache(app, "installer")}
                  disabled={busyDownload || busyLaunchInstaller || busyCacheTarget !== null || app.storage.installer_cache_bytes === 0}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Trash2 class="h-3.5 w-3.5 text-accent" />
                  <span>
                    {busyCacheTarget === "installer"
                      ? "正在清理安装包…"
                      : `清理安装包缓存 (${formatBytes(app.storage.installer_cache_bytes)})`}
                  </span>
                </button>

                <button
                  type="button"
                  onclick={() => handleClearCache(app, "webapp")}
                  disabled={busyCacheTarget !== null || busyProfileKey !== null || !app.webapp.profile_dir || app.storage.webapp_cache_bytes === 0}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Trash2 class="h-3.5 w-3.5 text-ok" />
                  <span>
                    {busyCacheTarget === "webapp"
                      ? "正在清理网页缓存…"
                      : `清理网页缓存（保留登录 · ${formatBytes(app.storage.webapp_cache_bytes)}）`}
                  </span>
                </button>

                <button
                  type="button"
                  onclick={() => handleBackupPrefix(app)}
                  disabled={busyBackup || !app.windows.prefix_initialized || busyLaunchInstaller}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Save class="h-3.5 w-3.5 text-accent" />
                  <span>{busyBackup ? "正在备份…" : "备份容器注册表"}</span>
                </button>
              </div>
            </div>

            <!-- Destructive / Independent Mode Reset & Uninstall (Inline 2-Step Confirmations) -->
            <div class="pt-3 border-t border-border/80 space-y-2.5 min-w-0">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                <ShieldAlert class="h-3.5 w-3.5 text-danger" />
                <span>容器重置与独立模式卸载（点击后需二次确认）</span>
              </div>

              <div class="space-y-2">
                <!-- Danger Row 1: Reset Windows Prefix -->
                <div class="rounded-xl border border-border bg-panel px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3">
                  <div class="min-w-0 flex-1 space-y-0.5">
                    <div class="text-xs font-medium text-ink">重置 Windows 容器</div>
                    <p class="text-sm leading-relaxed text-ink-muted">
                      移除当前 Proton 容器、Windows 启动脚本和快捷方式，需重新安装。保留安装包和网页独立窗口数据。
                    </p>
                  </div>
                  <div class="flex items-center gap-1.5 shrink-0">
                    {#if pendingDangerAction === "reset_prefix"}
                      <button
                        type="button"
                        onclick={() => handleConfirmDangerAction(app, "reset_prefix")}
                        disabled={busyDangerAction !== null}
                        class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-xs font-semibold cursor-pointer disabled:opacity-50"
                      >
                        <RotateCcw class="h-3 w-3" />
                        <span>{busyDangerAction === "reset_prefix" ? "重置中…" : "确认重置容器"}</span>
                      </button>
                      <button
                        type="button"
                        onclick={() => (pendingDangerAction = null)}
                        disabled={busyDangerAction !== null}
                        class="ld-btn-ghost rounded-lg px-2 py-1 text-xs font-medium text-ink-muted cursor-pointer disabled:opacity-50"
                      >
                        取消
                      </button>
                    {:else}
                      <button
                        type="button"
                        onclick={() => (pendingDangerAction = "reset_prefix")}
                        disabled={!app.windows.prefix_exists || busyDangerAction !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                      >
                        <RotateCcw class="h-3 w-3" />
                        <span>重置 Windows 容器</span>
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- Danger Row 2: Uninstall Windows Official Client -->
                <div class="rounded-xl border border-border bg-panel px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3">
                  <div class="min-w-0 flex-1 space-y-0.5">
                    <div class="text-xs font-medium text-ink">独立卸载 Windows 客户端</div>
                    <p class="text-sm leading-relaxed text-ink-muted">
                      移除 Windows 独立容器、安装包缓存、日志及 Windows 端桌面图标；<strong>网页独立窗口不受影响</strong>。
                    </p>
                  </div>
                  <div class="flex items-center gap-1.5 shrink-0">
                    {#if pendingDangerAction === "uninstall_windows"}
                      <button
                        type="button"
                        onclick={() => handleConfirmDangerAction(app, "uninstall_windows")}
                        disabled={busyDownload || busyLaunchInstaller || busyDangerAction !== null}
                        class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-xs font-semibold cursor-pointer disabled:opacity-50"
                      >
                        <Trash2 class="h-3 w-3" />
                        <span>{busyDangerAction === "uninstall_windows" ? "卸载中…" : "确认卸载 Windows 端"}</span>
                      </button>
                      <button
                        type="button"
                        onclick={() => (pendingDangerAction = null)}
                        disabled={busyDangerAction !== null}
                        class="ld-btn-ghost rounded-lg px-2 py-1 text-xs font-medium text-ink-muted cursor-pointer disabled:opacity-50"
                      >
                        取消
                      </button>
                    {:else}
                      <button
                        type="button"
                        onclick={() => (pendingDangerAction = "uninstall_windows")}
                        disabled={busyDownload || busyLaunchInstaller || busyDangerAction !== null || (!app.windows.prefix_exists && !app.storage.installer_cache_bytes && !app.storage.windows_logs_bytes && !app.windows.wrapper_exists && !app.windows.shortcut.menu_exists && !app.windows.shortcut.desktop_exists)}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                      >
                        <Trash2 class="h-3 w-3" />
                        <span>独立卸载 Windows 客户端</span>
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- Danger Row 3: Uninstall WebApp Independent Window -->
                <div class="rounded-xl border border-border bg-panel px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3">
                  <div class="min-w-0 flex-1 space-y-0.5">
                    <div class="text-xs font-medium text-ink">独立移除网页独立窗口</div>
                    <p class="text-sm leading-relaxed text-ink-muted">
                      删除下方目录中的登录信息、缓存及该应用的网页快捷方式。保留主浏览器数据和 Windows 客户端。
                    </p>
                    <p class="break-all text-xs font-mono text-ink-muted">
                      {app.webapp.profile_dir || "未找到网页独立窗口配置目录"}
                    </p>
                  </div>
                  <div class="flex items-center gap-1.5 shrink-0">
                    {#if pendingDangerAction === "uninstall_webapp" && pendingWebappDir === app.webapp.profile_dir}
                      <button
                        type="button"
                        onclick={() => handleConfirmDangerAction(app, "uninstall_webapp")}
                        disabled={busyDangerAction !== null}
                        class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-xs font-semibold cursor-pointer disabled:opacity-50"
                      >
                        <Trash2 class="h-3 w-3" />
                        <span>{busyDangerAction === "uninstall_webapp" ? "移除中…" : "确认移除网页独立窗口"}</span>
                      </button>
                      <button
                        type="button"
                        onclick={() => (pendingDangerAction = null)}
                        disabled={busyDangerAction !== null}
                        class="ld-btn-ghost rounded-lg px-2 py-1 text-xs font-medium text-ink-muted cursor-pointer disabled:opacity-50"
                      >
                        取消
                      </button>
                    {:else}
                      <button
                        type="button"
                        onclick={() => {
                          pendingWebappDir = app.webapp.profile_dir;
                          pendingDangerAction = "uninstall_webapp";
                        }}
                        disabled={!app.webapp.profile_dir || busyProfileKey !== null || (!app.webapp.profile_exists && !app.webapp.shortcut.desktop_exists && !app.webapp.shortcut.menu_exists) || busyDangerAction !== null}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-50"
                      >
                        <Trash2 class="h-3 w-3" />
                        <span>独立移除网页独立窗口</span>
                      </button>
                    {/if}
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      {/if}
    </section>
  {/if}
</div>
