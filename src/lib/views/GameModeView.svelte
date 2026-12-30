<script lang="ts">
  import { onMount } from "svelte";
  import MakoPanel from "../components/MakoPanel.svelte";
  import { mako } from "../mako.svelte";
  import { portal } from "../portal";
  import {
    AlertTriangle,
    Archive,
    ArrowUpCircle,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    Copy,
    Download,
    Flame,
    FolderUp,
    Gamepad2,
    Globe,
    KeyRound,
    Languages,
    Layers,
    LifeBuoy,
    Package,
    Play,
    Plug,
    RefreshCw,
    RotateCcw,
    Search,
    Shield,
    ShieldAlert,
    ShieldCheck,
    Sparkles,
    Square,
    Store,
    Trash2,
    Wifi,
    Wrench,
    X,
    XCircle,
    Zap,
  } from "lucide-svelte";
  import { formatBytes, formatTimeShort } from "../format";
  import {
    backupDeckySettings,
    batchUpdateInstalledPlugins,
    deckyInstallWarning,
    deckySupportsModules,
    deployLsfgVkV2,
    diagnoseDeckyRecovery,
    diagnoseSteamLogin,
    fetchPluginCatalog,
    inspectDeckyDiagnostics,
    inspectDeckyEnvironment,
    installCatalogPlugin,
    installLocalPluginZip,
    installOrSwitchDeckyLoader,
    localizeInstalledPlugins,
    optimizeWifiForSteam,
    repairDeckyServiceAndCef,
    repairSteamLoginCache,
    restoreInstalledPluginI18n,
    setDeckyIsolated,
    setDeckyPasswordlessMode,
    setDeckySafeMode,
    setDeckyServiceState,
    toggleCefDebugging,
    toggleDeckyPlugin,
    uninstallDeckyPlugin,
    type CatalogPluginItem,
    type DeckyDiagnostics,
    type DeckyEnvironmentStatus,
    type DeckyRecoveryReport,
    type DeckyServiceAction,
    type InstalledDeckyPlugin,
    type PluginCatalogReport,
    type SteamLoginDiagnostics,
    type WifiOptimizeMode,
  } from "../gamemode_api";
  import { toast } from "../toast.svelte";

  type GameModeSubTab = "store" | "installed" | "graphics" | "recovery_fix";
  type StoreCategoryFilter = "all" | "gameplay" | "appearance" | "performance" | "utility";
  type StoreSortMode = "recommended" | "downloads";
  type InstalledFilter = "all" | "enabled" | "disabled";
  type RepairChannel = "local" | "stable" | "prerelease";
  type RecoveryPlan =
    | { kind: "loader"; channel: RepairChannel; version: string }
    | { kind: "isolation"; isolate: boolean; expected: string[] }
    | { kind: "safe_mode"; enable: boolean };

  let subTab = $state<GameModeSubTab>("store");

  // Core loaded state
  let catalog = $state<PluginCatalogReport | null>(null);
  let deckyEnv = $state<DeckyEnvironmentStatus | null>(null);
  let recoveryReport = $state<DeckyRecoveryReport | null>(null);
  let deckyLogs = $state<DeckyDiagnostics | null>(null);
  let logsError = $state("");
  let onlineVersions = $state<{ stable: string | null; prerelease: string | null } | null>(null);
  let recoveryPlan = $state<RecoveryPlan | null>(null);
  let diagnostics = $state<SteamLoginDiagnostics | null>(null);

  // Loading flags
  let loadingCatalog = $state(true);
  let loadingDecky = $state(true);
  let loadingRecovery = $state(false);
  let recoveryRequest = 0;
  let recoveryFeedback = $state<{ ok: boolean; message: string; backup: string | null } | null>(null);
  let loadingDiag = $state(false);
  let diagLoadedOnce = $state(false);

  // Store filters & preferences
  let storeCategory = $state<StoreCategoryFilter>("all");
  let storeSort = $state<StoreSortMode>("recommended");
  let storeSearch = $state("");
  let directOnly = $state(false);
  let autoLocalizeOnInstall = $state(true);
  let installedFilter = $state<InstalledFilter>("all");

  // Login stuck 3-step guide collapsible state
  let showStuckGuide = $state(false);

  // Busy states
  let installingPluginId = $state<string | null>(null);
  let busyBatchUpdate = $state(false);
  let busyBatchI18n = $state(false);
  let busyI18nPluginDir = $state<string | null>(null);
  let busyRecoveryAction = $state<
    "repair_cef" | "loader_stable" | "loader_prerelease" | "safe_mode" | "isolation" | null
  >(null);
  let deployingLsfg = $state(false);
  let busyWifiMode = $state<WifiOptimizeMode | null>(null);
  let busyCacheRepair = $state(false);
  let busyDeckyAction = $state<DeckyServiceAction | null>(null);
  let busyCef = $state(false);
  let busyPasswordless = $state(false);
  let busyBackup = $state(false);
  let togglingPluginDir = $state<string | null>(null);

  // Copy feedback
  let copiedKey = $state<string | null>(null);

  // Local .zip import modal
  let showZipModal = $state(false);
  let localZipPath = $state("");
  let importingZip = $state(false);

  // Uninstall confirmation modal
  let uninstallTarget = $state<InstalledDeckyPlugin | null>(null);
  let uninstallRemoveSettings = $state(false);
  let uninstalling = $state(false);

  const iconActionLabel: Record<DeckyRecoveryReport["icon_action"], string> = {
    blocked: "重新检查路径",
    ports: "重新检测端口",
    stable: "安装 Decky 正式版",
    repair: "离线修复小插头",
    cef: "恢复 Steam 注入开关",
    safe_mode: "进入安全模式排查",
    restore: "恢复此前启用的插件",
    verify: "复检小插头",
  };
  let deckyBusy = $derived(Boolean(
    busyRecoveryAction || busyDeckyAction || busyCef || busyBatchUpdate || busyBackup ||
    installingPluginId || togglingPluginDir || uninstalling || importingZip || busyBatchI18n || busyI18nPluginDir
  ));
  let repairBlocked = $derived(recoveryReport?.icon_action === "blocked" || recoveryReport?.icon_action === "ports");
  let requiresModules = $derived(Boolean(deckyLogs?.module_ui));
  let currentLoader = $derived(recoveryReport?.installed_loader_version);
  let needsStable = $derived(requiresModules && !deckySupportsModules(currentLoader));
  let mirrorVersions = $derived(onlineVersions ?? {
    stable: catalog?.decky_loader?.stable?.version ?? null,
    prerelease: catalog?.decky_loader?.prerelease?.version ?? null,
  });
  let stableWarning = $derived(deckyInstallWarning("stable", mirrorVersions.stable, currentLoader, requiresModules));
  let prereleaseWarning = $derived(deckyInstallWarning("prerelease", mirrorVersions.prerelease, currentLoader, requiresModules));
  let failingPlugins = $derived(deckyLogs?.failing_plugins ?? []);
  let isolatedPlugins = $derived(deckyLogs?.isolated_plugins ?? []);
  let mainRepair = $derived<DeckyRecoveryReport["icon_action"] | undefined>(
    needsStable && !repairBlocked ? "stable" : recoveryReport?.icon_action,
  );
  let canIsolate = $derived(Boolean(
    recoveryReport?.loader_binary_valid && !recoveryReport.safe_mode_active &&
    !repairBlocked && !needsStable && failingPlugins.length && !isolatedPlugins.length
  ));

  const STORE_CATEGORIES: { id: StoreCategoryFilter; label: string }[] = [
    { id: "all", label: "全部" },
    { id: "gameplay", label: "玩法与补帧" },
    { id: "appearance", label: "美化与音乐" },
    { id: "performance", label: "性能与存储" },
    { id: "utility", label: "传文件与实用" },
  ];

  function categoryLabel(cat: string): string {
    switch (cat) {
      case "gameplay":
        return "玩法与补帧";
      case "appearance":
        return "美化与音乐";
      case "performance":
        return "性能与存储";
      case "utility":
        return "传文件与实用";
      default:
        return cat;
    }
  }

  function normalizeNetworkTier(tier: string | null | undefined): "direct" | "partial" | "overseas" {
    if (tier === "partial") return "partial";
    if (tier === "overseas") return "overseas";
    return "direct";
  }

  function networkTierMeta(tier: string | null | undefined): {
    label: string;
    pillClass: string;
    dotClass: string;
    defaultNote: string;
  } {
    const normalized = normalizeNetworkTier(tier);
    if (normalized === "partial") {
      return {
        label: "安装直连 · 商店需外网",
        pillClass: "bg-amber-500/12 border-amber-500/30 text-warn",
        dotClass: "bg-warn",
        defaultNote: "插件安装包可国内直连安装；本地功能离线可用，在线浏览商店素材需外网",
      };
    }
    if (normalized === "overseas") {
      return {
        label: "安装直连 · 运行需外网",
        pillClass: "bg-rose-500/12 border-rose-500/30 text-danger",
        dotClass: "bg-danger",
        defaultNote: "插件安装包可国内直连安装；运行时需请求海外接口，直连 Wi-Fi 可能超时",
      };
    }
    return {
      label: "离线/直连可用",
      pillClass: "bg-emerald-500/12 border-emerald-500/30 text-ok",
      dotClass: "bg-ok",
      defaultNote: "安装包与运行均支持国内 Wi-Fi 直连或离线使用",
    };
  }

  function catalogI18nBadge(plugin: CatalogPluginItem): {
    label: string;
    toneClass: string;
    title: string;
  } | null {
    const st = (plugin.i18n_status ?? "").toLowerCase();
    if (st === "native_zh") {
      return {
        label: "原生中文",
        toneClass: "bg-emerald-500/12 border-emerald-500/30 text-ok",
        title: "插件自带官方简体中文界面",
      };
    }
    if (st === "steam_tokens") {
      return {
        label: "跟随 Steam 中文",
        toneClass: "bg-emerald-500/12 border-emerald-500/30 text-ok",
        title: "插件复用 Steam 客户端语言包，中文系统自动显示中文",
      };
    }
    if (
      st === "patch_available" ||
      st === "lindeck_patched" ||
      (plugin.i18n_entry_count ?? 0) > 0
    ) {
      const countNote =
        (plugin.i18n_entry_count ?? 0) > 0
          ? `内置 ${plugin.i18n_entry_count} 条简体中文词条，安装时可自动汉化并随时还原英文`
          : "支持 LinDeck 安全词典一键汉化，随时无损还原英文";
      return {
        label: "支持一键汉化",
        toneClass: "ld-badge-teal",
        title: countNote,
      };
    }
    return null;
  }

  function formatDownloads(count: number | null | undefined): string {
    if (!count || count <= 0) return "";
    if (count >= 10_000) {
      return `${(count / 10_000).toFixed(1).replace(/\.0$/, "")}万下载`;
    }
    return `${count.toLocaleString("zh-CN")}下载`;
  }

  function formatVer(ver: string | null | undefined): string {
    const trimmed = ver?.trim() ?? "";
    if (!trimmed) return "";
    return trimmed.startsWith("v") || trimmed.startsWith("V") ? trimmed : `v${trimmed}`;
  }

  function culpritSourceLabel(src: string): string {
    switch (src) {
      case "webhelper":
        return "Steam 界面渲染日志";
      case "journalctl":
        return "Decky 系统日志";
      case "plugin_log":
        return "插件运行日志";
      case "loader_disabled":
        return "Decky 停用记录";
      default:
        return src;
    }
  }

  function recoveryStatusMeta(status: string): {
    label: string;
    pillClass: string;
    dotClass: string;
  } {
    switch (status) {
      case "healthy":
        return {
          label: "运行健康",
          pillClass: "bg-emerald-500/12 border-emerald-500/30 text-ok",
          dotClass: "bg-ok",
        };
      case "degraded":
        return {
          label: "发现可优化项",
          pillClass: "bg-amber-500/12 border-amber-500/35 text-warn",
          dotClass: "bg-warn",
        };
      case "broken":
        return {
          label: "需要修复",
          pillClass: "bg-red-500/12 border-red-500/35 text-danger",
          dotClass: "bg-danger",
        };
      default:
        return {
          label: "未安装 Decky",
          pillClass: "bg-panel-alt border-border text-ink-muted",
          dotClass: "bg-ink-subtle",
        };
    }
  }

  async function refreshDeckyEnv(silent = false) {
    loadingDecky = true;
    try {
      deckyEnv = await inspectDeckyEnvironment();
    } catch (e) {
      if (!silent) toast.error(`检测 Decky 环境失败：${String(e)}`);
    } finally {
      loadingDecky = false;
    }
  }

  async function refreshCatalog(showSuccessToast = false) {
    loadingCatalog = true;
    try {
      catalog = await fetchPluginCatalog();
      if (showSuccessToast) onlineVersions = null;
      if (showSuccessToast) {
        toast.ok(`插件商店已刷新（${catalog.selected_label} · 共 ${catalog.plugins.length} 款插件）`);
      }
    } catch (e) {
      toast.error(`加载插件商店失败：${String(e)}`);
    } finally {
      loadingCatalog = false;
    }
  }

  async function runRecoveryDiagnostics(showSuccessToast = false, localOnly = true) {
    const request = ++recoveryRequest;
    loadingRecovery = true;
    recoveryPlan = null;
    try {
      const [report, logs] = await Promise.all([
        diagnoseDeckyRecovery(localOnly),
        inspectDeckyDiagnostics().catch((e) => String(e)),
      ]);
      if (request !== recoveryRequest) return;
      recoveryReport = report;
      deckyLogs = typeof logs === "string" ? null : logs;
      logsError = typeof logs === "string" ? logs : "";
      if (!localOnly) {
        onlineVersions = {
          stable: report.mirrored_stable_version,
          prerelease: report.mirrored_prerelease_version,
        };
      }
      if (showSuccessToast) {
        toast.info(deckyLogs
          ? "已更新 Decky 服务、界面与插件诊断，请在游戏模式中确认小插头。"
          : "已更新服务检查，未能读取 Decky 界面日志。");
      }
    } catch (e) {
      if (request !== recoveryRequest) return;
      recoveryReport = null;
      deckyLogs = null;
      logsError = String(e);
      toast.error(`执行 Decky 更新恢复体检失败：${String(e)}`);
    } finally {
      if (request === recoveryRequest) loadingRecovery = false;
    }
  }

  async function runDiagnostics(showSuccessToast = false) {
    loadingDiag = true;
    try {
      diagnostics = await diagnoseSteamLogin();
      diagLoadedOnce = true;
      if (showSuccessToast) {
        const issues = diagnostics.checks.filter((c) => c.status !== "ok").length;
        if (issues === 0) {
          toast.ok("6 项卡登录体检全部正常");
        } else {
          toast.info(`已完成 6 项卡登录体检：发现 ${issues} 项可优化项`);
        }
      }
    } catch (e) {
      toast.error(`执行卡登录体检失败：${String(e)}`);
    } finally {
      loadingDiag = false;
    }
  }

  onMount(() => {
    refreshDeckyEnv(true);
    refreshCatalog(false);
    runRecoveryDiagnostics(false);
    runDiagnostics(false);
  });

  let recoveryBusy = $derived(deckyBusy || !!mako.busy);
  $effect(() => {
    mako.pauseUpdates = !!(deckyBusy || deployingLsfg || busyPasswordless || recoveryPlan || uninstallTarget || showZipModal);
    return () => { mako.pauseUpdates = false; };
  });

  let lastRevision = mako.revision;
  $effect(() => {
    if (mako.revision !== lastRevision) {
      lastRevision = mako.revision;
      void refreshDeckyEnv(true);
    }
  });

  function switchSubTab(next: GameModeSubTab) {
    recoveryPlan = null;
    subTab = next;
    if (next === "recovery_fix") {
      if (!busyRecoveryAction) runRecoveryDiagnostics(false);
      if (!diagLoadedOnce && !loadingDiag) runDiagnostics(false);
    }
  }

  function jumpToStoreCategory(cat: StoreCategoryFilter) {
    storeCategory = cat;
    storeSearch = "";
    subTab = "store";
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    if (recoveryPlan) {
      recoveryPlan = null;
    } else if (showZipModal && !importingZip) {
      showZipModal = false;
    } else if (uninstallTarget && !uninstalling) {
      uninstallTarget = null;
    }
  }

  async function handleDeployLsfgVkV2() {
    if (deployingLsfg || mako.busy) return;
    deployingLsfg = true;
    try {
      const res = await deployLsfgVkV2();
      toast.ok(res.message || "已成功部署 lsfg-vk v2.0 底层并写入 conf.toml");
      await refreshDeckyEnv(true);
    } catch (e) {
      toast.error(`部署 lsfg-vk v2.0 底层失败：${String(e)}`);
    } finally {
      deployingLsfg = false;
    }
  }

  async function copyCommandSnippet(key: string, value: string, label: string) {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(value);
      } else {
        const el = document.createElement("textarea");
        el.value = value;
        el.style.position = "fixed";
        el.style.opacity = "0";
        document.body.appendChild(el);
        try {
          el.select();
          if (!document.execCommand("copy")) throw new Error("复制失败");
        } finally {
          el.remove();
        }
      }
      copiedKey = key;
      toast.ok(value.startsWith("https://") ? `已复制${label}` : `已复制${label}：${value}`);
      setTimeout(() => {
        if (copiedKey === key) copiedKey = null;
      }, 2200);
    } catch {
      toast.warn(`剪贴板写入受限，请手动复制：${value}`);
    }
  }

  function resolveDownloadForPlugin(plugin: CatalogPluginItem): {
    source: string;
    url: string;
  } | null {
    const preferred = catalog?.selected_source;
    if (preferred === "gitcode" && plugin.download_url_gitcode) {
      return { source: "gitcode", url: plugin.download_url_gitcode };
    }
    if (preferred === "github" && plugin.download_url_github) {
      return { source: "github", url: plugin.download_url_github };
    }
    if (plugin.download_url_gitcode) {
      return { source: "gitcode", url: plugin.download_url_gitcode };
    }
    if (plugin.download_url_github) {
      return { source: "github", url: plugin.download_url_github };
    }
    return null;
  }

  async function handleInstallCatalogPlugin(plugin: CatalogPluginItem) {
    if (installingPluginId || busyBatchUpdate || mako.busy) return;
    const dl = resolveDownloadForPlugin(plugin);
    if (!dl || !plugin.sha256) {
      toast.warn("该插件尚未同步到远程镜像源，可使用右上角「导入本地 .zip」离线安装");
      return;
    }
    installingPluginId = plugin.id;
    try {
      const res = await installCatalogPlugin({
        pluginId: plugin.id,
        source: dl.source,
        downloadUrl: dl.url,
        expectedSha256: plugin.sha256,
        autoLocalize: autoLocalizeOnInstall,
      });
      toast.ok(
        res.message ||
          `已安装 ${res.plugin_name}${formatVer(res.version) ? ` ${formatVer(res.version)}` : ""}${res.localized ? `（已汉化 ${res.i18n_entries ?? 0} 处）` : ""}${res.restarted_decky ? "，已自动重启 Decky Loader" : ""}`,
      );
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false), runRecoveryDiagnostics(false)]);
    } catch (e) {
      toast.error(`安装 ${plugin.zh_name} 失败：${String(e)}`);
    } finally {
      installingPluginId = null;
    }
  }

  async function handleBatchUpdateAll() {
    if (busyBatchUpdate || Boolean(installingPluginId) || mako.busy) return;
    const ids = updatablePlugins.map((p) => p.id);
    if (ids.length === 0) {
      toast.info("当前已装插件均为最新版本");
      return;
    }
    busyBatchUpdate = true;
    try {
      const res = await batchUpdateInstalledPlugins(ids, autoLocalizeOnInstall);
      if (res.failed_count > 0) {
        toast.warn(res.message || `已更新 ${res.updated_count} 款，失败 ${res.failed_count} 款`);
      } else {
        toast.ok(
          res.message ||
            `已一键更新 ${res.updated_count} 款插件${res.localized_count > 0 ? `（含自动汉化 ${res.localized_count} 款）` : ""}`,
        );
      }
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false), runRecoveryDiagnostics(false)]);
    } catch (e) {
      toast.error(`批量更新插件失败：${String(e)}`);
    } finally {
      busyBatchUpdate = false;
    }
  }

  async function handleBatchLocalizeAll() {
    if (busyBatchI18n || Boolean(busyI18nPluginDir)) return;
    const dirs = localizablePlugins.map((p) => p.dir_name);
    if (dirs.length === 0) {
      toast.info("所有可汉化的英文插件均已处理完成");
      return;
    }
    busyBatchI18n = true;
    try {
      const res = await localizeInstalledPlugins(dirs);
      if (res.failed_count > 0) {
        toast.warn(res.message || `已汉化 ${res.patched_count} 款，失败 ${res.failed_count} 款`);
      } else {
        toast.ok(res.message || `已一键汉化 ${res.patched_count} 款插件并刷新 Decky`);
      }
      await refreshDeckyEnv(true);
    } catch (e) {
      toast.error(`批量汉化插件失败：${String(e)}`);
    } finally {
      busyBatchI18n = false;
    }
  }

  async function handleLocalizeSinglePlugin(plugin: InstalledDeckyPlugin) {
    if (busyBatchI18n || Boolean(busyI18nPluginDir)) return;
    busyI18nPluginDir = plugin.dir_name;
    try {
      const res = await localizeInstalledPlugins([plugin.dir_name]);
      const outcome = res.items[0];
      if (outcome?.status === "error") {
        toast.error(`汉化「${plugin.name}」失败：${outcome.message}`);
      } else {
        toast.ok(outcome?.message || res.message || `已成功汉化「${plugin.name}」`);
      }
      await refreshDeckyEnv(true);
    } catch (e) {
      toast.error(`汉化「${plugin.name}」失败：${String(e)}`);
    } finally {
      busyI18nPluginDir = null;
    }
  }

  async function handleRestorePluginI18n(plugin: InstalledDeckyPlugin) {
    if (busyBatchI18n || Boolean(busyI18nPluginDir)) return;
    busyI18nPluginDir = plugin.dir_name;
    try {
      const res = await restoreInstalledPluginI18n(plugin.dir_name);
      toast.ok(res.message || `已无损还原「${plugin.name}」英文原版`);
      await refreshDeckyEnv(true);
    } catch (e) {
      toast.error(`还原「${plugin.name}」英文原版失败：${String(e)}`);
    } finally {
      busyI18nPluginDir = null;
    }
  }

  async function handleRestoreIcon() {
    if (recoveryBusy || loadingRecovery || !recoveryReport) return;
    switch (mainRepair) {
      case "blocked":
      case "ports":
      case "verify":
        return runRecoveryDiagnostics(true);
      case "cef":
        return setCefMarker(true);
      case "safe_mode":
      case "restore":
        return planSafeMode();
      case "repair":
        return planLoaderRepair("local");
      case "stable":
        return planLoaderRepair("stable");
    }
  }

  function planLoaderRepair(channel: RepairChannel) {
    if (recoveryBusy || loadingRecovery || !recoveryReport || repairBlocked) return;
    if (channel === "local" && (!recoveryReport.loader_binary_valid || needsStable)) return;
    if ((channel === "stable" && stableWarning) || (channel === "prerelease" && prereleaseWarning)) return;
    const version = channel === "local" ? currentLoader : mirrorVersions[channel];
    recoveryPlan = { kind: "loader", channel, version: version ?? "" };
  }

  function planSafeMode() {
    if (recoveryBusy || loadingRecovery || !recoveryReport || isolatedPlugins.length) return;
    recoveryPlan = { kind: "safe_mode", enable: !recoveryReport.safe_mode_active };
  }

  function planIsolation(isolate: boolean) {
    if (recoveryBusy || loadingRecovery || !deckyLogs || (isolate && !canIsolate)) return;
    const expected = isolate ? failingPlugins : isolatedPlugins;
    if (expected.length) recoveryPlan = { kind: "isolation", isolate, expected: [...expected] };
  }

  async function confirmRecovery() {
    const plan = recoveryPlan;
    if (!plan || recoveryBusy || loadingRecovery || !recoveryReport) return;
    recoveryPlan = null;
    if (plan.kind === "isolation") return changeIsolation(plan.isolate, plan.expected);
    if (plan.kind === "safe_mode") return handleToggleSafeMode(plan.enable);
    const { channel, version } = plan;
    if (repairBlocked || (channel === "local" ? needsStable : mirrorVersions[channel] !== version)) {
      toast.warn("本机或镜像状态已变化，请重新检查。");
      return;
    }
    busyRecoveryAction = channel === "local" ? "repair_cef" : channel === "stable" ? "loader_stable" : "loader_prerelease";
    recoveryFeedback = null;
    try {
      const res = channel === "local" ? await repairDeckyServiceAndCef() : await installOrSwitchDeckyLoader(channel, version);
      recoveryFeedback = { ok: res.ok, message: res.message, backup: res.backup_path };
      if (res.ok) toast.ok("Decky 后台复检通过，请在游戏模式按「…」确认小插头");
      else toast.error("Decky 复检未完全通过，请查看修复结果");
    } catch (e) {
      recoveryFeedback = { ok: false, message: String(e), backup: null };
      toast.error("Decky 修复未完成，请查看修复结果");
    } finally {
      await Promise.all([refreshDeckyEnv(true), runRecoveryDiagnostics(false)]);
      void runDiagnostics(false);
      busyRecoveryAction = null;
    }
  }

  async function handleToggleSafeMode(enable: boolean) {
    if (recoveryBusy || isolatedPlugins.length || enable === recoveryReport?.safe_mode_active) return;
    recoveryFeedback = null;
    busyRecoveryAction = "safe_mode";
    try {
      const res = await setDeckySafeMode(enable, null);
      toast.ok(res.message);
      await Promise.all([refreshDeckyEnv(true), runRecoveryDiagnostics(false)]);
    } catch (e) {
      toast.error(`${enable ? "进入安全模式" : "退出安全模式"}失败：${String(e)}`);
    } finally {
      busyRecoveryAction = null;
    }
  }

  async function changeIsolation(isolate: boolean, expected: string[]) {
    if (recoveryBusy || !expected.length || (isolate && !canIsolate)) return;
    busyRecoveryAction = "isolation";
    recoveryFeedback = null;
    try {
      const result = await setDeckyIsolated(isolate, expected);
      deckyLogs = result;
      const ok = isolate
        ? expected.every((name) => result.isolated_plugins.includes(name))
        : result.isolated_plugins.length === 0;
      recoveryFeedback = {
        ok,
        message: result.note || (ok
          ? `已${isolate ? "临时停用" : "还原"} ${expected.length} 个插件。请在游戏模式中确认菜单。`
          : "插件状态未完全更新，请复检。"),
        backup: result.backup,
      };
    } catch (e) {
      recoveryFeedback = { ok: false, message: String(e), backup: null };
      toast.error("插件状态调整未完成，请查看复检结果。");
    } finally {
      await Promise.all([refreshDeckyEnv(true), runRecoveryDiagnostics(false)]);
      busyRecoveryAction = null;
    }
  }

  async function handleImportLocalZip() {
    const trimmed = localZipPath.trim();
    if (!trimmed) {
      toast.warn("请先填写或粘贴本地 .zip 插件压缩包路径");
      return;
    }
    importingZip = true;
    try {
      const res = await installLocalPluginZip({
        zipPath: trimmed,
        autoLocalize: autoLocalizeOnInstall,
      });
      toast.ok(
        res.message ||
          `已成功导入 ${res.plugin_name}${res.restarted_decky ? "，已自动重启 Decky Loader" : ""}`,
      );
      showZipModal = false;
      localZipPath = "";
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false)]);
    } catch (e) {
      toast.error(`导入本地 .zip 失败：${String(e)}`);
    } finally {
      importingZip = false;
    }
  }

  async function handleOptimizeWifi(mode: WifiOptimizeMode) {
    const connName = diagnostics?.active_wifi_name;
    if (!connName) {
      toast.warn("未检测到活跃 Wi-Fi 连接，当前可能为有线网络或未联网");
      return;
    }
    busyWifiMode = mode;
    try {
      const res = await optimizeWifiForSteam({ connectionName: connName, mode });
      toast.ok(res.message);
      await runDiagnostics(false);
    } catch (e) {
      toast.error(`修改 Wi-Fi 参数失败：${String(e)}`);
    } finally {
      busyWifiMode = null;
    }
  }

  async function handleRepairSteamCache() {
    if (busyCacheRepair) return;
    busyCacheRepair = true;
    try {
      const res = await repairSteamLoginCache();
      const freedText = res.freed_bytes > 0 ? `（释放 ${formatBytes(res.freed_bytes)}）` : "";
      toast.ok(`${res.message}${freedText}`);
      await runDiagnostics(false);
    } catch (e) {
      toast.error(`清理 Steam 登录缓存失败：${String(e)}`);
    } finally {
      busyCacheRepair = false;
    }
  }

  async function handleDeckyService(action: DeckyServiceAction) {
    if (busyDeckyAction) return;
    busyDeckyAction = action;
    try {
      const res = await setDeckyServiceState({ action });
      toast.ok(res.message);
      await Promise.all([refreshDeckyEnv(true), runRecoveryDiagnostics(false), runDiagnostics(false)]);
    } catch (e) {
      toast.error(`切换 Decky 服务失败：${String(e)}`);
    } finally {
      busyDeckyAction = null;
    }
  }

  async function setCefMarker(next: boolean) {
    if (recoveryBusy) return;
    busyCef = true;
    recoveryFeedback = null;
    try {
      const enabled = await toggleCefDebugging({ enable: next });
      await Promise.all([refreshDeckyEnv(true), runRecoveryDiagnostics(false)]);
      if (enabled !== next || recoveryReport?.cef_enabled !== next) {
        throw new Error("复检未能确认 CEF 标记状态，请检查 Steam 安装目录权限。");
      }
      const message = enabled
        ? "已恢复 CEF 注入开关，请完全重启 Steam，回到游戏模式按「…」确认小插头。"
        : "已关闭 Steam CEF 远程调试，重启 Steam 后生效。";
      recoveryFeedback = { ok: true, message, backup: null };
      toast.ok(message);
      if (diagLoadedOnce) void runDiagnostics(false);
    } catch (e) {
      recoveryFeedback = { ok: false, message: String(e), backup: null };
      toast.error(`切换 CEF 调试开关失败：${String(e)}`);
    } finally {
      busyCef = false;
    }
  }

  async function handleSetPasswordlessMode(enable: boolean) {
    if (busyPasswordless) return;
    busyPasswordless = true;
    try {
      const res = await setDeckyPasswordlessMode({ enable });
      if (deckyEnv) {
        deckyEnv = { ...deckyEnv, passwordless: res.status };
      }
      toast.ok(res.message);
      await refreshDeckyEnv(true);
    } catch (e) {
      toast.error(`${enable ? "开启" : "关闭"}插件免密管理失败：${String(e)}`);
    } finally {
      busyPasswordless = false;
    }
  }

  async function handleBackupSettings() {
    if (busyBackup) return;
    busyBackup = true;
    try {
      const res = await backupDeckySettings();
      toast.ok(
        `已备份 ${res.plugin_count} 个插件配置至 ${res.filename}（${formatBytes(res.size_bytes)}）`,
      );
    } catch (e) {
      toast.error(`备份 Decky 配置失败：${String(e)}`);
    } finally {
      busyBackup = false;
    }
  }

  async function handleTogglePlugin(plugin: InstalledDeckyPlugin) {
    if (togglingPluginDir || mako.busy) return;
    togglingPluginDir = plugin.dir_name;
    const nextEnable = !plugin.enabled;
    try {
      const updated = await toggleDeckyPlugin({
        dirName: plugin.dir_name,
        enable: nextEnable,
      });
      toast.ok(
        updated.enabled
          ? `已启用插件「${updated.name}」，已刷新 Decky Loader`
          : `已无损停用插件「${updated.name}」（配置已完整保留）`,
      );
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false), runRecoveryDiagnostics(false)]);
    } catch (e) {
      toast.error(`切换插件状态失败：${String(e)}`);
    } finally {
      togglingPluginDir = null;
    }
  }

  function openUninstallModal(plugin: InstalledDeckyPlugin) {
    uninstallTarget = plugin;
    uninstallRemoveSettings = false;
  }

  async function confirmUninstallPlugin() {
    if (!uninstallTarget || uninstalling || mako.busy) return;
    const target = uninstallTarget;
    uninstalling = true;
    try {
      await uninstallDeckyPlugin({
        dirName: target.dir_name,
        removeSettings: uninstallRemoveSettings,
      });
      toast.ok(
        uninstallRemoveSettings
          ? `已卸载「${target.name}」并同步清除其配置目录`
          : `已卸载「${target.name}」（保留原配置，重装可自动恢复）`,
      );
      uninstallTarget = null;
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false), runRecoveryDiagnostics(false)]);
    } catch (e) {
      toast.error(`卸载「${target.name}」失败：${String(e)}`);
    } finally {
      uninstalling = false;
    }
  }

  // ==================== Derived Computed Values ====================

  let directPluginCount = $derived.by(() => {
    return (catalog?.plugins ?? []).filter(
      (p) => normalizeNetworkTier(p.cn_network_tier) === "direct",
    ).length;
  });

  let updatablePlugins = $derived.by(() => {
    return (catalog?.plugins ?? []).filter((p) => p.installed && p.update_available);
  });

  let catalogUpdateByDir = $derived.by(() => {
    const map = new Map<string, CatalogPluginItem>();
    for (const p of catalog?.plugins ?? []) {
      if (p.update_available) {
        map.set(p.plugin_dir.toLowerCase(), p);
        map.set(p.name.toLowerCase(), p);
      }
    }
    return map;
  });

  let graphicsSearch = $derived(/mako|补帧|插帧|帧生成|小黄鸭|lsfg|画质/i.test(storeSearch.trim()));

  let filteredStorePlugins = $derived.by(() => {
    const list = catalog?.plugins ?? [];
    const q = storeSearch.trim().toLowerCase();
    const matched = list.filter((p) => {
      if (directOnly && normalizeNetworkTier(p.cn_network_tier) !== "direct") return false;
      if (storeCategory !== "all" && p.category !== storeCategory) return false;
      if (!q) return true;
      const aliasHit = (p.aliases ?? []).some((a) => a.toLowerCase().includes(q));
      return (
        p.zh_name.toLowerCase().includes(q) ||
        p.name.toLowerCase().includes(q) ||
        p.summary.toLowerCase().includes(q) ||
        p.author.toLowerCase().includes(q) ||
        (p.cn_network_note ?? "").toLowerCase().includes(q) ||
        aliasHit
      );
    });
    if (storeSort === "downloads") {
      return [...matched].sort((a, b) => (b.downloads ?? 0) - (a.downloads ?? 0));
    }
    return matched;
  });

  let categoryCounts = $derived.by(() => {
    const counts: Record<StoreCategoryFilter, number> = {
      all: 0,
      gameplay: 0,
      appearance: 0,
      performance: 0,
      utility: 0,
    };
    for (const p of catalog?.plugins ?? []) {
      if (directOnly && normalizeNetworkTier(p.cn_network_tier) !== "direct") continue;
      counts.all += 1;
      if (p.category === "gameplay") counts.gameplay += 1;
      else if (p.category === "appearance") counts.appearance += 1;
      else if (p.category === "performance") counts.performance += 1;
      else if (p.category === "utility") counts.utility += 1;
    }
    return counts;
  });

  let recoveryIssueCount = $derived.by(() => {
    if (!recoveryReport) return 0;
    return recoveryReport.checks.filter((c) => c.status !== "ok").length;
  });

  let diagIssueCount = $derived.by(() => {
    if (!diagnostics) return 0;
    return diagnostics.checks.filter((c) => c.status !== "ok").length;
  });

  let combinedRescueIssueCount = $derived(recoveryIssueCount + diagIssueCount);

  let totalSteamCacheBytes = $derived.by(() => {
    if (!diagnostics) return 0;
    return (
      diagnostics.htmlcache_bytes +
      diagnostics.httpcache_bytes +
      diagnostics.package_tmp_bytes
    );
  });

  let endpointComparison = $derived.by(() => {
    const eps = diagnostics?.endpoints ?? [];
    const maxLatency = Math.max(
      200,
      ...eps.map((e) => (e.ok ? e.latency_ms : 200)),
    );
    const v4 = eps.find((e) => e.id === "steam_api_v4");
    const def = eps.find((e) => e.id === "steam_api_default");
    const ipv6DragDetected = Boolean(
      v4?.ok && def && (!def.ok || (def.latency_ms >= 600 && def.latency_ms > v4.latency_ms * 2.5)),
    );
    return { eps, maxLatency, ipv6DragDetected };
  });

  let installedPlugins = $derived(deckyEnv?.installed_plugins ?? []);
  let enabledPluginCount = $derived(installedPlugins.filter((p) => p.enabled).length);
  let disabledPluginCount = $derived(installedPlugins.filter((p) => !p.enabled).length);

  let localizablePlugins = $derived.by(() => {
    return installedPlugins.filter(
      (p) =>
        p.i18n_can_apply ||
        p.i18n_needs_repatch ||
        p.i18n_status === "patch_available" ||
        p.i18n_status === "pack_upgradable" ||
        p.i18n_status === "needs_repatch",
    );
  });

  let hasUpgradableI18n = $derived(
    localizablePlugins.some(
      (p) => p.i18n_status === "pack_upgradable" || p.i18n_status === "needs_repatch" || p.i18n_needs_repatch,
    ),
  );

  let filteredInstalledPlugins = $derived.by(() => {
    if (installedFilter === "enabled") return installedPlugins.filter((p) => p.enabled);
    if (installedFilter === "disabled") return installedPlugins.filter((p) => !p.enabled);
    return installedPlugins;
  });

  let lsfgCatalogItem = $derived(
    catalog?.plugins.find((p) => p.id === "decky-lsfg-vk") ?? null,
  );

  let lsfgStep4Ready = $derived(
    Boolean(
      deckyEnv?.framegen.lsfg_vk_layer_found &&
        deckyEnv?.framegen.lsfg_vk_config_found &&
        (deckyEnv?.framegen.legacy_v1_leftovers?.length ?? 0) === 0,
    ),
  );

  function latencyToneClass(ok: boolean, ms: number): string {
    if (!ok) return "text-danger";
    if (ms >= 800) return "text-danger";
    if (ms >= 260) return "text-warn";
    return "text-ok";
  }

  function latencyBarColor(ok: boolean, ms: number): string {
    if (!ok || ms >= 800) return "var(--status-danger)";
    if (ms >= 260) return "var(--status-warn)";
    return "var(--status-ok)";
  }

  function checkBorderClass(status: string): string {
    if (status === "error") return "border-red-500/35";
    if (status === "warn") return "border-amber-500/35";
    return "border-emerald-500/25";
  }

  function checkBadgeLabel(status: string): string {
    if (status === "error") return "异常";
    if (status === "warn") return "建议优化";
    return "正常";
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4 min-w-0">
  <!-- Header and section navigation -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0 flex flex-wrap items-center gap-2.5">
      <h1 class="ld-page-title">游戏模式与插件</h1>
      {#if deckyEnv}
        <span
          class="ld-pill border {deckyEnv.service_active
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : 'bg-amber-500/12 border-amber-500/25 text-warn'}"
        >
          <span
            class="h-1.5 w-1.5 rounded-full {deckyEnv.service_active ? 'bg-ok' : 'bg-warn'}"
          ></span>
          {deckyEnv.decky_installed
            ? deckyEnv.service_active
              ? "Decky 运行中"
              : "Decky 已暂停"
            : "未检测到 Decky"}
        </span>
      {/if}
      {#if recoveryReport?.safe_mode_active}
        <span class="ld-pill bg-amber-500/15 border border-amber-500/35 text-warn">
          <Shield class="h-3.5 w-3.5 shrink-0" />
          安全模式 ({recoveryReport.safe_mode_saved_count})
        </span>
      {/if}
      {#if subTab !== "recovery_fix"}
        <button
          type="button"
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-accent cursor-pointer"
          onclick={() => switchSubTab("recovery_fix")}
          title="SteamOS 或 Steam 更新后，游戏模式里没有插件入口时使用"
        >
          <Plug class="h-3.5 w-3.5" />
          找回小插头
        </button>
      {/if}
    </div>

    <div class="ld-seg inline-flex flex-wrap items-center gap-1 max-w-full" role="tablist" aria-label="游戏模式功能切换">
      <button
        type="button"
        role="tab"
        aria-selected={subTab === "store"}
        onclick={() => switchSubTab("store")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'store'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Store class="h-3.5 w-3.5 {subTab === 'store' ? 'text-accent' : ''}" />
        <span>热门插件商店</span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={subTab === "installed"}
        onclick={() => switchSubTab("installed")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'installed'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Layers class="h-3.5 w-3.5 {subTab === 'installed' ? 'text-accent' : ''}" />
        <span>已装管理与汉化</span>
        <span class="rounded-full bg-panel-alt px-1.5 py-0.2 font-mono text-xs text-ink-muted tabular-nums">
          {installedPlugins.length}
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={subTab === "graphics"}
        onclick={() => switchSubTab("graphics")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'graphics'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Gamepad2 class="h-3.5 w-3.5 {subTab === 'graphics' ? 'text-accent' : ''}" />
        <span>游戏性能与画质</span>
        {#if mako.status?.update}
          <span class="rounded bg-accent-soft px-1.5 text-accent">有更新</span>
        {/if}
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={subTab === "recovery_fix"}
        onclick={() => switchSubTab("recovery_fix")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'recovery_fix'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Wrench class="h-3.5 w-3.5 {subTab === 'recovery_fix' ? 'text-accent' : ''}" />
        <span>更新恢复与登录急救</span>
        {#if combinedRescueIssueCount > 0}
          <span class="rounded-full bg-amber-500/20 px-1.5 py-0.2 font-mono text-xs font-semibold text-warn tabular-nums">
            {combinedRescueIssueCount}
          </span>
        {/if}
      </button>
    </div>
  </div>

  {#if mako.busy && mako.busy !== "inspect" && subTab !== "graphics"}
    <p role="status" class="flex items-center gap-2 px-1 text-xs text-accent">
      <RefreshCw class="h-3.5 w-3.5 animate-spin" />
      正在处理 MAKO，完成后可操作其他插件。
      <button type="button" class="cursor-pointer underline" onclick={() => switchSubTab("graphics")}>查看进度</button>
    </p>
  {/if}

  <!-- ==================== SUB-TAB 1: 热门插件商店 ==================== -->
  {#if subTab === "store"}
    <div class="space-y-4 min-w-0">
      <!-- Unified Compact Control Strip (replaces separate status bar + loud green banner) -->
      <section class="ld-glass-card px-4 py-3 flex flex-wrap items-center justify-between gap-2.5">
        <div class="flex flex-wrap items-center gap-2.5 text-xs min-w-0">
          {#if catalog}
            <span class="inline-flex items-center gap-1.5 font-medium text-ok">
              <ShieldCheck class="h-4 w-4 shrink-0" />
              <span>国内镜像直连 · {catalog.selected_label}</span>
              <span class="font-mono text-ink-muted tabular-nums">
                {catalog.selected_source === "gitcode"
                  ? `${catalog.gitcode_latency_ms}ms`
                  : catalog.selected_source === "github"
                    ? `${catalog.github_latency_ms}ms`
                    : ""}
              </span>
            </span>
            {#if catalog.i18n_packs?.pack_count}
              <span class="text-border hidden sm:inline">|</span>
              <span class="inline-flex items-center gap-1 text-accent font-medium">
                <Languages class="h-3.5 w-3.5 shrink-0" />
                <span>内置 {catalog.i18n_packs.pack_count} 款汉化包</span>
              </span>
            {/if}
          {:else}
            <span class="text-xs text-ink-muted">正在双源测速拉取全量插件目录...</span>
          {/if}
        </div>

        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <!-- Auto-localize toggle (Default ON) -->
          <div
            class="ld-sub-tile px-2.5 py-1 flex items-center gap-2"
            title="安装英文插件时自动匹配 LinDeck 内置词典完成无损简体中文汉化，随时可在已装管理页一键还原英文"
          >
            <Languages class="h-3.5 w-3.5 text-accent shrink-0" />
            <span class="text-xs font-medium text-ink">安装英文插件时自动汉化</span>
            <button
              type="button"
              role="switch"
              aria-checked={autoLocalizeOnInstall}
              aria-label="安装英文插件时自动汉化"
              onclick={() => (autoLocalizeOnInstall = !autoLocalizeOnInstall)}
              class="ld-switch relative inline-flex h-4.5 w-8 shrink-0 items-center rounded-full p-0.5 cursor-pointer"
            >
              <span
                class="inline-block h-3.5 w-3.5 rounded-full bg-white shadow transition-transform duration-150 {autoLocalizeOnInstall
                  ? 'translate-x-3.5'
                  : 'translate-x-0'}"
              ></span>
            </button>
          </div>

          {#if updatablePlugins.length > 0}
            <button
              type="button"
              disabled={busyBatchUpdate || Boolean(installingPluginId)}
              onclick={handleBatchUpdateAll}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
            >
              <ArrowUpCircle class="h-3.5 w-3.5 {busyBatchUpdate ? 'animate-spin' : ''}" />
              {busyBatchUpdate ? "全量更新中..." : `一键全量更新 (${updatablePlugins.length})`}
            </button>
          {/if}

          {#if deckyEnv?.passwordless.enabled && !deckyEnv.passwordless.needs_refresh}
            <button
              type="button"
              onclick={() => switchSubTab("installed")}
              title={deckyEnv.passwordless.summary}
              class="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/12 px-2.5 py-1.5 text-xs font-medium text-ok hover:bg-emerald-500/18 transition-colors cursor-pointer"
            >
              <ShieldCheck class="h-3.5 w-3.5 shrink-0" />
              免密已开启
            </button>
          {:else if deckyEnv?.passwordless.needs_refresh}
            <button
              type="button"
              disabled={busyPasswordless}
              onclick={() => handleSetPasswordlessMode(true)}
              title={deckyEnv.passwordless.summary}
              class="inline-flex items-center gap-1.5 rounded-xl border border-amber-500/35 bg-amber-500/12 px-2.5 py-1.5 text-xs font-medium text-warn hover:bg-amber-500/20 transition-colors cursor-pointer disabled:opacity-55"
            >
              {#if busyPasswordless}
                <RefreshCw class="h-3.5 w-3.5 animate-spin shrink-0" />
                刷新中...
              {:else}
                <KeyRound class="h-3.5 w-3.5 shrink-0" />
                刷新免密授权
              {/if}
            </button>
          {:else}
            <button
              type="button"
              disabled={busyPasswordless}
              onclick={() => handleSetPasswordlessMode(true)}
              title="只需输最后 1 次密码，开启后安装/卸载/启停/汉化插件与重启 Decky 全程免输密码"
              class="inline-flex items-center gap-1.5 rounded-xl border border-accent/35 bg-accent-soft px-2.5 py-1.5 text-xs font-medium text-accent hover:brightness-110 transition-all cursor-pointer disabled:opacity-55"
            >
              {#if busyPasswordless}
                <RefreshCw class="h-3.5 w-3.5 animate-spin shrink-0" />
                正在授权...
              {:else}
                <KeyRound class="h-3.5 w-3.5 shrink-0" />
                开启免密安装
              {/if}
            </button>
          {/if}

          <button
            type="button"
            onclick={() => (showZipModal = true)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer"
          >
            <FolderUp class="h-3.5 w-3.5 text-accent" />
            导入本地 .zip
          </button>
          <button
            type="button"
            disabled={loadingCatalog}
            onclick={() => refreshCatalog(true)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
          >
            <RefreshCw class="h-3.5 w-3.5 {loadingCatalog ? 'animate-spin' : ''}" />
            刷新商店
          </button>
        </div>
      </section>

      {#if catalog?.notice}
        <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2 text-xs text-warn flex items-start gap-2">
          <AlertTriangle class="h-4 w-4 mt-0.5 shrink-0" />
          <span>{catalog.notice}</span>
        </div>
      {/if}

      <!-- Compact 2-Row Filter, Sort & Full-Width Search Bar (Reclaims ~50px, zero clipped placeholder!) -->
      <div class="space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="ld-seg flex flex-wrap items-center gap-1">
            {#each STORE_CATEGORIES as cat}
              <button
                type="button"
                onclick={() => (storeCategory = cat.id)}
                class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer {storeCategory === cat.id
                  ? 'ld-seg-active text-ink'
                  : 'text-ink-muted hover:text-ink'}"
              >
                <span>{cat.label}</span>
                <span class="font-mono text-xs opacity-75 tabular-nums">
                  {categoryCounts[cat.id]}
                </span>
              </button>
            {/each}
          </div>

          <span class="text-xs text-ink-muted font-mono tabular-nums shrink-0">
            共 {filteredStorePlugins.length} / {catalog?.plugins.length ?? 0} 款
          </span>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2.5">
          <div class="flex flex-wrap items-center gap-2 shrink-0">
            <!-- Sort Pill Switcher -->
            <div class="ld-seg inline-flex items-center gap-1" role="group" aria-label="插件排序方式">
              <button
                type="button"
                onclick={() => (storeSort = "recommended")}
                class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer {storeSort === 'recommended'
                  ? 'ld-seg-active text-ink'
                  : 'text-ink-muted hover:text-ink'}"
              >
                <Sparkles class="h-3.5 w-3.5 {storeSort === 'recommended' ? 'text-accent' : ''}" />
                推荐排序
              </button>
              <button
                type="button"
                onclick={() => (storeSort = "downloads")}
                class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer {storeSort === 'downloads'
                  ? 'ld-seg-active text-ink'
                  : 'text-ink-muted hover:text-ink'}"
              >
                <Flame class="h-3.5 w-3.5 {storeSort === 'downloads' ? 'text-warn' : ''}" />
                热门下载
              </button>
            </div>

            <!-- Direct/Offline-only toggle -->
            <button
              type="button"
              aria-pressed={directOnly}
              onclick={() => (directOnly = !directOnly)}
              title="仅显示运行时完全离线或国内直连可用的开源插件"
              class="inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {directOnly
                ? 'bg-emerald-500/15 border-emerald-500/40 text-ok shadow-xs'
                : 'border-border bg-panel-alt text-ink-muted hover:text-ink hover:border-border-strong'}"
            >
              <span
                class="h-2 w-2 rounded-full shrink-0 {directOnly ? 'bg-ok' : 'bg-emerald-500/75'}"
              ></span>
              <span>仅看离线/直连</span>
              <span class="font-mono text-xs opacity-80 tabular-nums">{directPluginCount}</span>
            </button>
          </div>

          <!-- Spacious Search Input Integrated on Same Row -->
          <div class="relative flex-1 min-w-[240px] max-w-md">
            <Search class="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
            <input
              type="text"
              bind:value={storeSearch}
              placeholder="搜索插件名或外号（MAKO、小黄鸭、WiFi）…"
              aria-label="搜索插件"
              class="w-full rounded-xl border border-border bg-panel-alt pl-9 pr-8 py-1.5 text-xs text-ink outline-none focus:border-accent"
            />
            {#if storeSearch}
              <button
                type="button"
                aria-label="清除搜索"
                onclick={() => (storeSearch = "")}
                class="absolute right-2.5 top-1/2 -translate-y-1/2 text-ink-subtle hover:text-ink cursor-pointer"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            {/if}
          </div>
        </div>
      </div>

      {#if graphicsSearch}
        <button type="button" class="ld-glass-card flex w-full flex-wrap items-center justify-between gap-2 p-3 text-xs cursor-pointer"
          onclick={() => switchSubTab("graphics")}>
          <span class="inline-flex items-center gap-2 text-ink"><Gamepad2 class="h-4 w-4 text-accent" />MAKO 与小黄鸭补帧助手</span>
          <span class="text-accent">前往游戏性能与画质 →</span>
        </button>
      {/if}

      <!-- Plugin Cards Grid -->
      {#if loadingCatalog && !catalog}
        <div class="ld-glass-card p-10 text-center text-xs text-ink-muted">
          正在从 GitCode / GitHub 双源拉取精选 Decky 插件目录...
        </div>
      {:else if filteredStorePlugins.length === 0 && !graphicsSearch}
        <div class="ld-glass-card p-10 text-center space-y-2">
          <div class="text-xs text-ink-muted">
            {storeSearch.trim()
              ? `没有找到匹配「${storeSearch.trim()}」的插件`
              : "当前筛选条件下暂无插件"}
          </div>
          <div class="text-xs text-ink-subtle">
            可尝试关闭「仅看离线/直连可用」或切换分类；未收录的社区插件可通过右上角「导入本地 .zip」安全安装
          </div>
        </div>
      {:else}
        <div class="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
          {#each filteredStorePlugins as plugin (plugin.id)}
            {@const isInstalling = installingPluginId === plugin.id}
            {@const netMeta = networkTierMeta(plugin.cn_network_tier)}
            {@const i18nBadge = catalogI18nBadge(plugin)}
            {@const downloadsLabel = formatDownloads(plugin.downloads)}
            <article
              class="ld-glass-card p-5 flex flex-col justify-between gap-3.5 min-w-0 {plugin.is_first_party ? 'border-accent/40' : ''}"
            >
              <div class="space-y-2.5 min-w-0">
                <!-- Clean Title + Optional Official Tag -->
                <div class="min-w-0">
                  <div class="flex items-center justify-between gap-2 min-w-0">
                    <h3 class="text-base font-bold text-ink truncate" title={plugin.zh_name}>
                      {plugin.zh_name}
                    </h3>
                    {#if plugin.is_first_party}
                      <span class="ld-badge-official inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-semibold shrink-0">
                        <Sparkles class="h-3 w-3 shrink-0" />
                        官方自研
                      </span>
                    {:else}
                      <span class="font-mono text-xs text-ink-subtle shrink-0 truncate max-w-[96px]" title={plugin.license}>
                        {plugin.license}
                      </span>
                    {/if}
                  </div>
                  <!-- Unified Clean Dot-Separated Metadata Line (Replaces 4 Noisy Pills) -->
                  <div class="mt-1 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-ink-muted font-mono">
                    <span class="truncate max-w-[160px]">{plugin.name}</span>
                    {#if formatVer(plugin.version)}
                      <span class="text-ink-subtle">·</span>
                      <span>{formatVer(plugin.version)}</span>
                    {/if}
                    {#if downloadsLabel}
                      <span class="text-ink-subtle">·</span>
                      <span class="tabular-nums">{downloadsLabel}</span>
                    {/if}
                    {#if plugin.size_bytes > 0}
                      <span class="text-ink-subtle">·</span>
                      <span class="tabular-nums">{formatBytes(plugin.size_bytes)}</span>
                    {/if}
                  </div>
                </div>

                <!-- High-Contrast Readable Summary -->
                <p class="text-sm text-ink-body leading-relaxed line-clamp-2">
                  {plugin.summary}
                </p>

                <!-- Disciplined Status Indicators (Max 2-3 clean pills) -->
                <div class="flex flex-wrap items-center gap-1.5 pt-0.5">
                  <span
                    class="inline-flex items-center gap-1.5 rounded-md border px-2 py-0.5 text-xs font-medium {netMeta.pillClass}"
                    title={plugin.cn_network_note || netMeta.defaultNote}
                  >
                    <span class="h-1.5 w-1.5 rounded-full shrink-0 {netMeta.dotClass}"></span>
                    {netMeta.label}
                  </span>
                  {#if i18nBadge}
                    <span
                      class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-xs font-medium {i18nBadge.toneClass}"
                      title={i18nBadge.title}
                    >
                      {i18nBadge.label}
                    </span>
                  {/if}
                  {#if plugin.requires_root}
                    <span
                      class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/30 px-2 py-0.5 text-xs font-medium text-warn"
                      title="该插件在 Decky manifest 中声明了 root 权限标识"
                    >
                      <ShieldAlert class="h-3 w-3 shrink-0" />
                      需 root
                    </span>
                  {/if}
                </div>
              </div>

              <!-- Footer Status & Action -->
              <div class="pt-2.5 border-t border-border flex items-center justify-between gap-2">
                <div class="min-w-0 text-xs truncate">
                  {#if plugin.update_available}
                    <span class="text-accent font-medium">
                      {#if formatVer(plugin.installed_version) && formatVer(plugin.version)}
                        已装 {formatVer(plugin.installed_version)} → {formatVer(plugin.version)}
                      {:else}
                        有新版本可更新
                      {/if}
                    </span>
                  {:else if plugin.installed}
                    {@const installedVer = formatVer(plugin.installed_version ?? plugin.version)}
                    <span class="inline-flex items-center gap-1 text-ok font-medium">
                      <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
                      已安装{installedVer ? ` ${installedVer}` : ""}
                    </span>
                  {:else}
                    <span class="text-ink-subtle truncate">作者：{plugin.author}</span>
                  {/if}
                </div>

                <div class="shrink-0">
                  {#if plugin.update_available}
                    <button
                      type="button"
                      disabled={Boolean(installingPluginId) || busyBatchUpdate}
                      onclick={() => handleInstallCatalogPlugin(plugin)}
                      class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
                    >
                      {#if isInstalling}
                        <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                        更新中...
                      {:else}
                        <Download class="h-3.5 w-3.5" />
                        一键更新
                      {/if}
                    </button>
                  {:else if plugin.installed}
                    <button
                      type="button"
                      onclick={() => switchSubTab("installed")}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium text-ink-muted hover:text-ink cursor-pointer"
                    >
                      前往管理
                    </button>
                  {:else}
                    <button
                      type="button"
                      disabled={Boolean(installingPluginId) || busyBatchUpdate}
                      onclick={() => handleInstallCatalogPlugin(plugin)}
                      class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
                    >
                      {#if isInstalling}
                        <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                        安装中...
                      {:else}
                        <Download class="h-3.5 w-3.5" />
                        一键安装
                      {/if}
                    </button>
                  {/if}
                </div>
              </div>
            </article>
          {/each}
        </div>
      {/if}
    </div>

  <!-- 已装管理与汉化 -->
  {:else if subTab === "installed"}
    <div class="space-y-4 min-w-0">
      <!-- Decky Loader Control Strip -->
      <section class="ld-glass-card p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-2.5 min-w-0">
            <span
              class="h-9 w-9 rounded-xl flex items-center justify-center shrink-0 {deckyEnv?.service_active
                ? 'bg-emerald-500/15 text-ok'
                : 'bg-amber-500/15 text-warn'}"
            >
              <Plug class="h-4 w-4" />
            </span>
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-sm font-semibold text-ink">Decky Loader 控制条</h2>
                <span
                  class="rounded-md px-2 py-0.5 text-xs font-medium border {deckyEnv?.service_active
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/25 text-warn'}"
                >
                  {deckyEnv?.decky_installed
                    ? deckyEnv.service_active
                      ? "plugin_loader.service 运行中"
                      : "plugin_loader.service 已停止"
                    : "未检测到 Decky 安装"}
                </span>
                {#if deckyEnv?.port_8080_conflict}
                  <span class="rounded-md bg-red-500/12 border border-red-500/30 px-2 py-0.5 text-xs font-medium text-danger">
                    8080 端口冲突：{deckyEnv.port_8080_conflict}
                  </span>
                {/if}
              </div>
              <div class="font-mono text-xs text-ink-subtle truncate mt-0.5">
                {deckyEnv?.homebrew_dir ?? "~/homebrew"} · {deckyEnv?.loader_binary_path ?? "PluginLoader 未找到"}
              </div>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2.5 shrink-0">
            <!-- CEF Debugging Toggle -->
            <div class="ld-sub-tile px-3 py-1.5 flex items-center gap-2.5">
              <span class="text-xs font-medium text-ink">CEF 调试</span>
              <button
                type="button"
                role="switch"
                aria-checked={Boolean(deckyEnv?.cef_enabled)}
                aria-label="切换 Steam CEF 远程调试"
                disabled={recoveryBusy || !deckyEnv}
                onclick={() => setCefMarker(!deckyEnv?.cef_enabled)}
                class="ld-switch relative inline-flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 cursor-pointer disabled:opacity-50"
              >
                <span
                  class="inline-block h-4 w-4 rounded-full bg-white shadow transition-transform duration-150 {deckyEnv?.cef_enabled
                    ? 'translate-x-4'
                    : 'translate-x-0'}"
                ></span>
              </button>
            </div>

            <button
              type="button"
              disabled={Boolean(busyDeckyAction)}
              onclick={() => handleDeckyService("restart")}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
            >
              <RefreshCw class="h-3.5 w-3.5 {busyDeckyAction === 'restart' ? 'animate-spin' : ''}" />
              重启 Decky
            </button>

            <button
              type="button"
              disabled={busyBackup}
              onclick={handleBackupSettings}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
            >
              <Archive class="h-3.5 w-3.5" />
              {busyBackup ? "正在备份..." : "备份配置 (.zip)"}
            </button>
          </div>
        </div>

        <!-- Passwordless Plugin Management (Polkit Least-Privilege Allowlist) -->
        <div class="ld-sub-tile px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <span
              class="h-8 w-8 rounded-lg flex items-center justify-center shrink-0 mt-0.5 {deckyEnv?.passwordless.enabled
                ? 'bg-emerald-500/15 text-ok'
                : deckyEnv?.passwordless.needs_refresh
                  ? 'bg-amber-500/15 text-warn'
                  : 'bg-accent-soft text-accent'}"
            >
              {#if deckyEnv?.passwordless.enabled}
                <ShieldCheck class="h-4 w-4" />
              {:else}
                <KeyRound class="h-4 w-4" />
              {/if}
            </span>
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <span class="text-xs font-semibold text-ink">插件免密管理</span>
                {#if deckyEnv?.passwordless.enabled && !deckyEnv.passwordless.needs_refresh}
                  <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-xs font-medium text-ok">
                    已开启 · 免输密码
                  </span>
                  {#if deckyEnv.passwordless.steamos_persist}
                    <span class="rounded-md bg-panel border border-border px-1.5 py-0.5 text-xs text-ink-muted">
                      SteamOS 更新自动保留
                    </span>
                  {/if}
                {:else if deckyEnv?.passwordless.needs_refresh}
                  <span class="rounded-md bg-amber-500/12 border border-amber-500/30 px-1.5 py-0.5 text-xs font-medium text-warn">
                    需刷新授权
                  </span>
                {:else}
                  <span class="rounded-md bg-panel border border-border px-1.5 py-0.5 text-xs text-ink-muted">
                    未开启 · 每次输密码
                  </span>
                {/if}
              </div>
              <p class="text-sm text-ink-muted leading-relaxed mt-0.5">
                {deckyEnv?.passwordless.summary ??
                  "开启后仅需输最后 1 次密码，写入 root 只读受限脚本与 Polkit 白名单，此后装卸/启停/汉化插件与重启 Decky 均不再弹窗。"}
              </p>
              {#if deckyEnv?.passwordless.enabled}
                <div class="font-mono text-xs text-ink-subtle mt-0.5 break-all">
                  {deckyEnv.passwordless.helper_path} · {deckyEnv.passwordless.rule_path}
                </div>
              {/if}
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2 shrink-0">
            {#if deckyEnv?.passwordless.enabled && !deckyEnv.passwordless.needs_refresh}
              <button
                type="button"
                disabled={busyPasswordless}
                onclick={() => handleSetPasswordlessMode(false)}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-55"
              >
                {#if busyPasswordless}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  关闭中...
                {:else}
                  <XCircle class="h-3.5 w-3.5" />
                  关闭免密
                {/if}
              </button>
            {:else if deckyEnv?.passwordless.needs_refresh}
              <button
                type="button"
                disabled={busyPasswordless}
                onclick={() => handleSetPasswordlessMode(true)}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if busyPasswordless}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  刷新中...
                {:else}
                  <KeyRound class="h-3.5 w-3.5" />
                  刷新免密授权
                {/if}
              </button>
              <button
                type="button"
                disabled={busyPasswordless}
                onclick={() => handleSetPasswordlessMode(false)}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-55"
              >
                关闭清理
              </button>
            {:else}
              <button
                type="button"
                disabled={busyPasswordless}
                onclick={() => handleSetPasswordlessMode(true)}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if busyPasswordless}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  正在授权...
                {:else}
                  <KeyRound class="h-3.5 w-3.5" />
                  开启免密（仅输 1 次密码）
                {/if}
              </button>
            {/if}
          </div>
        </div>

        <!-- Gentle Password Reminder if user_password_set === false -->
        {#if deckyEnv?.user_password_set === false}
          <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3.5 py-2.5 text-xs text-warn flex items-start gap-2">
            <KeyRound class="h-4 w-4 mt-0.5 shrink-0" />
            <div>
              <span class="font-semibold">尚未设置系统密码：</span>
              安装插件或重启 Decky 需要桌面模式弹窗授权，请先在终端运行 <code class="font-mono font-semibold text-ink px-1 rounded bg-panel-alt">passwd</code> 设置密码后再操作。
            </div>
          </div>
        {/if}
      </section>

      <!-- Installed & Disabled Plugins + Batch i18n / Update Management -->
      <section class="ld-glass-card overflow-hidden">
        <div class="px-4 py-3 border-b border-border flex flex-wrap items-center justify-between gap-2.5">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Package class="h-4 w-4 text-accent shrink-0" />
            <h2 class="text-sm font-semibold text-ink">已安装插件与一键汉化</h2>
            <span class="font-mono text-xs text-ink-subtle tabular-nums">
              已启用 {enabledPluginCount} · 已停用 {disabledPluginCount}
            </span>
          </div>

          <!-- Header Batch Action Bar -->
          <div class="flex flex-wrap items-center gap-2">
            {#if localizablePlugins.length > 0}
              <button
                type="button"
                disabled={busyBatchI18n || Boolean(busyI18nPluginDir)}
                onclick={handleBatchLocalizeAll}
                class="ld-btn-teal inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if busyBatchI18n}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  批量汉化中...
                {:else}
                  <Languages class="h-3.5 w-3.5" />
                  {hasUpgradableI18n ? "一键汉化 / 升级词典" : "一键汉化全部英文插件"} ({localizablePlugins.length})
                {/if}
              </button>
            {/if}

            {#if updatablePlugins.length > 0}
              <button
                type="button"
                disabled={busyBatchUpdate || Boolean(installingPluginId)}
                onclick={handleBatchUpdateAll}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <ArrowUpCircle class="h-3.5 w-3.5 {busyBatchUpdate ? 'animate-spin' : ''}" />
                {busyBatchUpdate ? "批量更新中..." : `一键全量更新 (${updatablePlugins.length})`}
              </button>
            {/if}

            <div class="ld-seg inline-flex items-center gap-1">
              {#each [
                { id: "all", label: "全部" },
                { id: "enabled", label: "已启用" },
                { id: "disabled", label: "已停用" },
              ] as opt}
                <button
                  type="button"
                  onclick={() => (installedFilter = opt.id as InstalledFilter)}
                  class="rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer {installedFilter === opt.id
                    ? 'ld-seg-active text-ink'
                    : 'text-ink-muted hover:text-ink'}"
                >
                  {opt.label}
                </button>
              {/each}
            </div>

            <button
              type="button"
              onclick={() => (showZipModal = true)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer"
            >
              <FolderUp class="h-3.5 w-3.5 text-accent" />
              导入 .zip
            </button>
          </div>
        </div>

        {#if loadingDecky && !deckyEnv}
          <div class="p-8 text-center text-xs text-ink-muted">正在扫描 ~/homebrew/plugins 目录...</div>
        {:else if filteredInstalledPlugins.length === 0}
          <div class="p-8 text-center space-y-2">
            <div class="text-xs text-ink-muted">当前筛选下没有 Decky 插件</div>
            <button
              type="button"
              onclick={() => switchSubTab("store")}
              class="ld-btn-ghost rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
            >
              前往热门插件商店挑选
            </button>
          </div>
        {:else}
          <div class="divide-y divide-border">
            {#each filteredInstalledPlugins as plugin, idx (`${plugin.dir_name}:${plugin.enabled ? 1 : 0}:${idx}`)}
              {@const busyToggle = togglingPluginDir === plugin.dir_name}
              {@const busyI18n = busyI18nPluginDir === plugin.dir_name || busyBatchI18n}
              {@const i18nSt = plugin.i18n_status ?? "english_only"}
              {@const pendingUpdate =
                catalogUpdateByDir.get(plugin.dir_name.toLowerCase()) ??
                catalogUpdateByDir.get(plugin.name.toLowerCase()) ??
                null}
              <div class="px-4 py-3 flex flex-wrap items-center justify-between gap-3 hover:bg-panel-alt/40 transition-colors">
                <div class="min-w-0 flex-1 space-y-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-xs font-semibold text-ink">{plugin.name}</span>
                    {#if formatVer(plugin.version)}
                      <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-xs text-ink-muted">
                        {formatVer(plugin.version)}
                      </span>
                    {/if}
                    {#if pendingUpdate}
                      <span class="rounded-md bg-accent-soft border border-accent/25 px-1.5 py-0.5 font-mono text-xs font-medium text-accent">
                        可升 {formatVer(pendingUpdate.version)}
                      </span>
                    {/if}
                    <span
                      class="rounded-md px-1.5 py-0.5 text-xs font-medium {plugin.enabled
                        ? 'bg-emerald-500/12 text-ok'
                        : 'bg-panel-alt text-ink-subtle'}"
                    >
                      {plugin.enabled ? "已启用" : "已停用（保留配置）"}
                    </span>

                    <!-- Per-plugin i18n status badge -->
                    {#if i18nSt === "native_zh"}
                      <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-xs font-medium text-ok">
                        原生中文
                      </span>
                    {:else if i18nSt === "steam_tokens"}
                      <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-xs font-medium text-ok">
                        跟随 Steam 中文
                      </span>
                    {:else if i18nSt === "lindeck_patched"}
                      <span class="ld-badge-teal rounded-md border px-1.5 py-0.5 text-xs font-medium">
                        已汉化 ({plugin.i18n_patched_entries ?? 0}条)
                      </span>
                    {:else if i18nSt === "pack_upgradable"}
                      <span class="rounded-md bg-accent-soft border border-accent/30 px-1.5 py-0.5 text-xs font-medium text-accent">
                        {plugin.i18n_label || "词典可升级"}
                      </span>
                    {:else if i18nSt === "needs_repatch" || plugin.i18n_needs_repatch}
                      <span class="rounded-md bg-amber-500/14 border border-amber-500/35 px-1.5 py-0.5 text-xs font-medium text-warn">
                        插件已更新
                      </span>
                    {:else if i18nSt === "patch_available" || plugin.i18n_can_apply}
                      <span class="rounded-md bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-xs font-medium text-accent">
                        可一键汉化
                      </span>
                    {/if}

                    {#if plugin.requires_root}
                      <span class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/30 px-1.5 py-0.5 text-xs font-medium text-warn">
                        <ShieldAlert class="h-3 w-3 shrink-0" />
                        root
                      </span>
                    {/if}
                  </div>

                  {#if plugin.description}
                    <div class="text-xs text-ink-muted line-clamp-1">{plugin.description}</div>
                  {/if}

                  <div class="flex flex-wrap items-center gap-x-3 gap-y-0.5 font-mono text-xs text-ink-subtle tabular-nums">
                    <span>目录：{plugin.dir_name}</span>
                    <span>作者：{plugin.author || "未知"}</span>
                    <span>体积：{formatBytes(plugin.size_bytes)}</span>
                    <span>配置：{formatBytes(plugin.settings_bytes)}</span>
                  </div>
                </div>

                <!-- Right Controls: 1-Click i18n + Lossless Toggle + Uninstall -->
                <div class="flex flex-wrap items-center gap-2 shrink-0">
                  {#if i18nSt === "needs_repatch" || plugin.i18n_needs_repatch}
                    <button
                      type="button"
                      disabled={busyI18n}
                      onclick={() => handleLocalizeSinglePlugin(plugin)}
                      class="inline-flex items-center gap-1 rounded-lg border border-amber-500/35 bg-amber-500/12 px-2.5 py-1 text-xs font-medium text-warn hover:bg-amber-500/20 cursor-pointer disabled:opacity-50"
                    >
                      {#if busyI18nPluginDir === plugin.dir_name}
                        <RefreshCw class="h-3 w-3 animate-spin" />
                      {:else}
                        <Languages class="h-3 w-3" />
                      {/if}
                      重新汉化
                    </button>
                    {#if plugin.i18n_can_restore}
                      <button
                        type="button"
                        disabled={busyI18n}
                        onclick={() => handleRestorePluginI18n(plugin)}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-ink-muted hover:text-ink cursor-pointer disabled:opacity-50"
                      >
                        <RotateCcw class="h-3 w-3" />
                        还原英文
                      </button>
                    {/if}
                  {:else if i18nSt === "pack_upgradable"}
                    <button
                      type="button"
                      disabled={busyI18n}
                      onclick={() => handleLocalizeSinglePlugin(plugin)}
                      class="ld-btn-teal inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      {#if busyI18nPluginDir === plugin.dir_name}
                        <RefreshCw class="h-3 w-3 animate-spin" />
                      {:else}
                        <Languages class="h-3 w-3" />
                      {/if}
                      升级汉化
                    </button>
                    {#if plugin.i18n_can_restore}
                      <button
                        type="button"
                        disabled={busyI18n}
                        onclick={() => handleRestorePluginI18n(plugin)}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-ink-muted hover:text-ink cursor-pointer disabled:opacity-50"
                      >
                        <RotateCcw class="h-3 w-3" />
                        还原英文
                      </button>
                    {/if}
                  {:else if i18nSt === "lindeck_patched" && plugin.i18n_can_restore}
                    <button
                      type="button"
                      disabled={busyI18n}
                      onclick={() => handleRestorePluginI18n(plugin)}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-ink-muted hover:text-ink cursor-pointer disabled:opacity-50"
                    >
                      {#if busyI18nPluginDir === plugin.dir_name}
                        <RefreshCw class="h-3 w-3 animate-spin" />
                      {:else}
                        <RotateCcw class="h-3 w-3" />
                      {/if}
                      还原英文
                    </button>
                  {:else if i18nSt === "patch_available" || plugin.i18n_can_apply}
                    <button
                      type="button"
                      disabled={busyI18n}
                      onclick={() => handleLocalizeSinglePlugin(plugin)}
                      class="ld-btn-teal inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50"
                    >
                      {#if busyI18nPluginDir === plugin.dir_name}
                        <RefreshCw class="h-3 w-3 animate-spin" />
                      {:else}
                        <Languages class="h-3 w-3" />
                      {/if}
                      一键汉化
                    </button>
                  {/if}

                  {#if /^(mako|decky lsfg-vk)$/i.test(plugin.dir_name) || plugin.name === "MAKO - Frame Generation"}
                    <button type="button" class="ld-btn-ghost rounded-lg px-2.5 py-1.5 text-xs text-accent cursor-pointer"
                      onclick={() => switchSubTab("graphics")}>游戏性能与画质</button>
                  {/if}

                  <div class="flex items-center gap-2 pl-1">
                    <span class="text-xs text-ink-muted">
                      {busyToggle ? "切换中..." : plugin.enabled ? "启用" : "停用"}
                    </span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={plugin.enabled}
                      aria-label="无损启用或停用插件 {plugin.name}"
                      disabled={Boolean(togglingPluginDir || mako.busy)}
                      onclick={() => handleTogglePlugin(plugin)}
                      class="ld-switch relative inline-flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 cursor-pointer disabled:opacity-50"
                    >
                      <span
                        class="inline-block h-4 w-4 rounded-full bg-white shadow transition-transform duration-150 {plugin.enabled
                          ? 'translate-x-4'
                          : 'translate-x-0'}"
                      ></span>
                    </button>
                  </div>

                  <button
                    type="button"
                    disabled={!!mako.busy}
                    aria-label="卸载插件 {plugin.name}"
                    onclick={() => openUninstallModal(plugin)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-danger hover:border-danger/45 cursor-pointer"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                    卸载
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </section>

    </div>

  {:else if subTab === "graphics"}
    <div class="space-y-4 min-w-0">
      <div class="flex items-start gap-2 px-1 text-xs leading-relaxed text-ink-muted">
        <AlertTriangle class="h-4 w-4 shrink-0 text-warn" />
        <span>同一款游戏只开一种补帧。切换工具前，先关闭原来的补帧和启动项，再重启游戏。</span>
      </div>
      <MakoPanel
        ready={!!deckyEnv?.decky_installed && !!deckyEnv?.service_active}
        checking={loadingDecky}
        safe={!!recoveryReport?.safe_mode_active}
        otherBusy={deckyBusy || deployingLsfg || busyPasswordless}
        recover={() => switchSubTab("recovery_fix")}
        installed={() => switchSubTab("installed")}
        copy={copyCommandSnippet}
      />

      <!-- Dedicated 小黄鸭补帧助手 (LSFG-VK v2.0) Card -->
      <section class="ld-glass-card p-4 space-y-3.5 min-w-0">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <span class="h-9 w-9 rounded-xl bg-amber-500/15 text-warn flex items-center justify-center shrink-0">
              <Gamepad2 class="h-5 w-5" />
            </span>
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-sm font-semibold text-ink">
                  小黄鸭补帧助手 (LSFG-VK v2.0)
                </h2>
                <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 text-xs font-medium text-ink-muted">
                  仅用本机正版
                </span>
                {#if deckyEnv?.framegen.decky_lsfg_vk_installed}
                  <span class="inline-flex items-center gap-1 rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.5 text-xs font-medium text-ok">
                    <CheckCircle2 class="h-3 w-3 shrink-0" />
                    面板已装{formatVer(deckyEnv.framegen.decky_lsfg_vk_version) ? ` ${formatVer(deckyEnv.framegen.decky_lsfg_vk_version)}` : ""}
                  </span>
                {:else}
                  <span class="rounded-md bg-amber-500/12 border border-amber-500/30 px-2 py-0.5 text-xs font-medium text-warn">
                    面板未安装
                  </span>
                {/if}
              </div>
              <p class="mt-1 text-xs text-ink-muted leading-relaxed">
                {deckyEnv?.framegen.summary ??
                  "正在检测 Steam 正版 Lossless Scaling (993090)、lsfg-vk 测试分支与 v2.0 底层状态..."}
              </p>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2 shrink-0">
            {#if !deckyEnv?.framegen.decky_lsfg_vk_installed}
              <button
                type="button"
                disabled={Boolean(installingPluginId || mako.busy)}
                onclick={() =>
                  lsfgCatalogItem
                    ? handleInstallCatalogPlugin(lsfgCatalogItem)
                    : jumpToStoreCategory("gameplay")}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if installingPluginId === "decky-lsfg-vk"}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  安装面板中...
                {:else}
                  <Download class="h-3.5 w-3.5 text-accent" />
                  安装小黄鸭面板
                {/if}
              </button>
            {:else if lsfgCatalogItem?.update_available}
              <button
                type="button"
                disabled={Boolean(installingPluginId || mako.busy)}
                onclick={() => lsfgCatalogItem && handleInstallCatalogPlugin(lsfgCatalogItem)}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-accent cursor-pointer disabled:opacity-55"
              >
                <Download class="h-3.5 w-3.5" />
                更新面板至 {formatVer(lsfgCatalogItem.version)}
              </button>
            {/if}

            <button
              type="button"
              disabled={deployingLsfg || !!mako.busy || !deckyEnv?.framegen.decky_lsfg_vk_installed}
              onclick={handleDeployLsfgVkV2}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-55"
            >
              {#if deployingLsfg}
                <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                正在离线部署 v2.0...
              {:else}
                <Sparkles class="h-3.5 w-3.5" />
                一键部署 / 修复 v2.0 底层
              {/if}
            </button>
          </div>
        </div>

        <!-- 4-Step Live Checklist Pills -->
        <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
          <!-- Step 1: Steam Lossless Scaling (993090) -->
          <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-panel font-mono text-xs font-bold text-ink-muted shrink-0">
                  1
                </span>
                <span class="text-xs font-semibold text-ink truncate">
                  Steam 正版 Lossless Scaling (993090)
                </span>
              </div>
              <span
                class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-semibold shrink-0 {deckyEnv?.framegen.lossless_scaling_installed
                  ? 'bg-emerald-500/12 text-ok'
                  : 'bg-amber-500/12 text-warn'}"
              >
                {#if deckyEnv?.framegen.lossless_scaling_installed}
                  <CheckCircle2 class="h-3 w-3" />
                  已安装
                {:else}
                  <AlertTriangle class="h-3 w-3" />
                  未安装
                {/if}
              </span>
            </div>
            <div class="text-xs text-ink-muted leading-snug break-all">
              {#if deckyEnv?.framegen.lossless_scaling_path}
                <code class="font-mono text-xs text-ink-subtle">
                  {deckyEnv.framegen.lossless_scaling_path}
                </code>
              {:else}
                请在 Steam 商店购买并安装正版 Lossless Scaling（AppID 993090）后点击刷新。
              {/if}
            </div>
          </div>

          <!-- Step 2: lsfg-vk Beta Branch -->
          <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-panel font-mono text-xs font-bold text-ink-muted shrink-0">
                  2
                </span>
                <span class="text-xs font-semibold text-ink truncate">
                  切换至 <code class="font-mono text-accent">lsfg-vk</code> 测试分支
                </span>
              </div>
              <span
                class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-semibold shrink-0 {deckyEnv?.framegen.lossless_beta_ready
                  ? 'bg-emerald-500/12 text-ok'
                  : 'bg-amber-500/12 text-warn'}"
              >
                {#if deckyEnv?.framegen.lossless_beta_ready}
                  <CheckCircle2 class="h-3 w-3" />
                  已切换 ({deckyEnv.framegen.lossless_beta_key || "lsfg-vk"})
                {:else}
                  <AlertTriangle class="h-3 w-3" />
                  待切换
                {/if}
              </span>
            </div>
            <div class="text-xs text-ink-muted leading-snug">
              {#if deckyEnv?.framegen.lossless_beta_ready}
                已从 <code class="font-mono text-ink">appmanifest_993090.acf</code> 确认当前处于 <code class="font-mono text-ok">lsfg-vk</code> 分支。
              {:else}
                指引：<strong class="text-ink">Steam 库右键 Lossless Scaling → 属性 → 测试版 → lsfg-vk</strong>
              {/if}
            </div>
          </div>

          <!-- Step 3: lsfg-vk.dll Core File -->
          <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-panel font-mono text-xs font-bold text-ink-muted shrink-0">
                  3
                </span>
                <span class="text-xs font-semibold text-ink truncate">
                  找到本机 <code class="font-mono text-accent">lsfg-vk.dll</code> 核心文件
                </span>
              </div>
              <span
                class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-semibold shrink-0 {deckyEnv?.framegen.lsfg_vk_dll_found
                  ? 'bg-emerald-500/12 text-ok'
                  : 'bg-amber-500/12 text-warn'}"
              >
                {#if deckyEnv?.framegen.lsfg_vk_dll_found}
                  <CheckCircle2 class="h-3 w-3" />
                  已找到正版
                {:else}
                  <AlertTriangle class="h-3 w-3" />
                  未找到
                {/if}
              </span>
            </div>
            <div class="text-xs text-ink-muted leading-snug">
              {#if deckyEnv?.framegen.lsfg_vk_dll_found}
                仅读取本机正版核心文件（绝不附带或分发任何盗版文件），部署时将自动写入配置。
              {:else if deckyEnv?.framegen.lossless_dll_found}
                仅检测到稳定版 <code class="font-mono text-ink">Lossless.dll</code>；按步骤 2 切至 <code class="font-mono text-accent">lsfg-vk</code> 测试分支后即可获得 v2.0 所需 <code class="font-mono text-ink">lsfg-vk.dll</code>（绝不附带盗版）。
              {:else}
                仅自动检测本机 Steam 正版文件，绝不附带盗版 DLL。
              {/if}
            </div>
          </div>

          <!-- Step 4: lsfg-vk v2.0 Layer & Legacy v1 Cleanup -->
          <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-panel font-mono text-xs font-bold text-ink-muted shrink-0">
                  4
                </span>
                <span class="text-xs font-semibold text-ink truncate">
                  <code class="font-mono text-accent">lsfg-vk</code> v2.0 底层已部署
                </span>
              </div>
              <span
                class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-xs font-semibold shrink-0 {lsfgStep4Ready
                  ? 'bg-emerald-500/12 text-ok'
                  : 'bg-amber-500/12 text-warn'}"
              >
                {#if lsfgStep4Ready}
                  <CheckCircle2 class="h-3 w-3" />
                  v2.0 已就绪
                {:else if (deckyEnv?.framegen.legacy_v1_leftovers?.length ?? 0) > 0}
                  <AlertTriangle class="h-3 w-3" />
                  发现 {deckyEnv?.framegen.legacy_v1_leftovers.length} 项 v1 残留
                {:else}
                  <AlertTriangle class="h-3 w-3" />
                  待部署
                {/if}
              </span>
            </div>
            <div class="text-xs text-ink-muted leading-snug break-words">
              {#if (deckyEnv?.framegen.legacy_v1_leftovers?.length ?? 0) > 0}
                检测到旧版 v1 残留（<code class="font-mono text-xs text-warn break-all">{deckyEnv?.framegen.legacy_v1_leftovers.join(", ")}</code>）；点击右上角「一键部署 / 修复 v2.0 底层」将自动清理并零密码离线解压内置 <code class="font-mono">lsfg-vk-2.0.0.tar.xz</code> 写入 <code class="font-mono">conf.toml</code>。
              {:else if lsfgStep4Ready}
                Vulkan 隐式层与 <code class="font-mono text-ink">~/.config/lsfg-vk/conf.toml</code> 均已就绪，无旧版 v1 残留。
              {:else if deckyEnv?.framegen.bundled_lsfg_tar_found}
                已检测到插件内置 <code class="font-mono text-ink">lsfg-vk-2.0.0.tar.xz</code>，点击「一键部署 / 修复 v2.0 底层」即可零密码离线完成解压与 <code class="font-mono">conf.toml</code> 写入。
              {:else}
                请先安装「小黄鸭补帧面板 (Decky LSFG-VK)」，再一键零密码离线部署内置的 <code class="font-mono">lsfg-vk-2.0.0.tar.xz</code>。
              {/if}
            </div>
          </div>
        </div>

        <!-- Clean v2.0 Game Mode Usage Note -->
        <div class="rounded-xl border border-accent/25 bg-accent-soft/45 px-3.5 py-2.5 flex items-start gap-2 text-xs text-ink">
          <Sparkles class="h-4 w-4 text-accent mt-0.5 shrink-0" />
          <p class="leading-relaxed">
            <strong class="font-semibold">v2.0 免启动项畅玩：</strong>
            部署完成后，在游戏模式按右侧 <code class="font-mono font-semibold text-accent px-1 rounded bg-panel">...</code> 快捷面板即可直接为每款游戏一键开关 2X/3X 补帧，无需再像旧版一样手动复制粘贴 <code class="font-mono text-ink-muted line-through">~/lsfg %command%</code>！
          </p>
        </div>
      </section>
    </div>

  <!-- 更新恢复与登录急救 -->
  {:else}
    <div class="space-y-5 min-w-0">
      <!-- TOP CARD: SteamOS / Steam 更新后 Decky 一键体检与恢复 -->
      <section class="ld-glass-card p-4 space-y-4 min-w-0">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <span class="h-9 w-9 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
              <ShieldCheck class="h-5 w-5" />
            </span>
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-sm font-semibold text-ink">
                  找回小插头 · Steam 更新后的 Decky 检查
                </h2>
                {#if recoveryReport}
                  {@const statusMeta = recoveryStatusMeta(needsStable || deckyLogs?.webpack_failure
                    ? "broken"
                    : failingPlugins.length && recoveryReport.overall_status === "healthy"
                      ? "degraded"
                      : recoveryReport.overall_status)}
                  <span
                    class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-xs font-semibold {statusMeta.pillClass}"
                  >
                    <span class="h-1.5 w-1.5 rounded-full {statusMeta.dotClass}"></span>
                    {statusMeta.label}
                  </span>
                  <span class="font-mono text-xs text-ink-subtle tabular-nums">
                    {formatTimeShort(recoveryReport.checked_at)}
                  </span>
                {/if}
              </div>
              <p class="text-xs text-ink-muted mt-1 leading-relaxed">
                {loadingRecovery
                  ? "正在检查服务、Steam 界面与最近启动日志…"
                  : needsStable
                    ? "先更新 Decky Loader，再确认小插头和插件。无需反复重装原神跑图助手等插件。"
                    : recoveryReport?.headline ?? "未完成本地检查，请重试。"}
              </p>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2 shrink-0">
            {#if (recoveryReport?.outdated_plugins_count ?? 0) > 0}
              <button
                type="button"
                disabled={recoveryBusy || loadingRecovery || needsStable || isolatedPlugins.length > 0}
                onclick={handleBatchUpdateAll}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-accent cursor-pointer disabled:opacity-55"
              >
                <ArrowUpCircle class="h-3.5 w-3.5 {busyBatchUpdate ? 'animate-spin' : ''}" />
                一键更新 {recoveryReport?.outdated_plugins_count} 款插件
              </button>
            {/if}
            <button
              type="button"
              disabled={loadingRecovery || recoveryBusy}
              onclick={() => runRecoveryDiagnostics(true, false)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
            >
              <RefreshCw class="h-3.5 w-3.5 {loadingRecovery ? 'animate-spin' : ''}" />
              {loadingRecovery ? "正在检测…" : "联网体检与检查更新"}
            </button>
          </div>
        </div>

        <section class="rounded-xl border border-accent/30 bg-accent-soft/45 p-3.5 space-y-2.5" aria-label="修复游戏模式小插头">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="flex-1 min-w-[230px] space-y-1">
              <h3 class="flex items-center gap-1.5 flex-wrap text-sm font-semibold text-ink">
                <Plug class="h-4 w-4 text-accent shrink-0" />
                Decky {formatVer(currentLoader) || "版本未记录"}
                {#if deckyLogs?.module_ui}
                  <span class="ld-pill border border-accent/35 bg-accent-soft text-accent">Steam 新模块界面</span>
                {/if}
                {#if deckyLogs?.webpack_failure}
                  <span class="ld-pill border border-warn/40 bg-warn/10 text-warn">Webpack push 异常</span>
                {:else if deckyLogs?.menu_ready}
                  <span class="ld-pill border border-ok/35 bg-ok/10 text-ok">日志显示菜单已注册</span>
                {/if}
              </h3>
              {#if requiresModules}
                <p class="text-xs leading-relaxed {needsStable ? 'text-warn font-semibold' : 'text-ink-body'}">
                  Steam 新模块界面需要 Decky 4.0.0 正式版或更高版本。
                  {#if needsStable && currentLoader}本机 {formatVer(currentLoader)} 不符合要求。{/if}
                </p>
              {/if}
              {#if deckyLogs?.note}
                <p class="text-xs text-ink-body leading-relaxed break-words">{deckyLogs.note}</p>
              {:else if logsError}
                <p class="text-xs text-warn break-words">未能完成界面诊断。{logsError}</p>
              {/if}
              {#if recoveryReport && (repairBlocked || (!needsStable && mainRepair !== "verify" && !(mainRepair === "safe_mode" && canIsolate)))}
                <p class="text-xs leading-relaxed text-ink-body">{recoveryReport.icon_hint}</p>
              {/if}
              {#if recoveryReport}
                <p class="text-xs leading-relaxed text-ink-muted">
                  本机找到 {recoveryReport.retained_plugin_count} 款插件 ·
                  {recoveryReport.settings_present ? "配置目录仍在" : "未找到配置目录"} ·
                  后台端口 {recoveryReport.backend_listening === null ? "未知" : recoveryReport.backend_listening ? "已监听" : "未监听"}
                </p>
              {/if}
            </div>
            <div class="flex items-center gap-2 flex-wrap">
              <button
                type="button"
                onclick={() => runRecoveryDiagnostics(true)}
                disabled={loadingRecovery || recoveryBusy}
                class="ld-btn-ghost rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-55"
              >本地复检</button>
              {#if mainRepair && mainRepair !== "verify" && !repairBlocked && !(mainRepair === "safe_mode" && (canIsolate || isolatedPlugins.length))}
                <button
                  type="button"
                  onclick={handleRestoreIcon}
                  disabled={loadingRecovery || recoveryBusy || (mainRepair === "stable" && Boolean(stableWarning))}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-55"
                >
                  {#if busyRecoveryAction || busyCef}
                    <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                    正在处理并复检…
                  {:else}
                    <Wrench class="h-3.5 w-3.5" />
                    {iconActionLabel[mainRepair]}{mainRepair === "stable" && !stableWarning ? ` ${formatVer(mirrorVersions.stable)}` : ""}
                  {/if}
                </button>
              {/if}
            </div>
          </div>
          {#if stableWarning && (mainRepair === "stable" || requiresModules)}
            <p class="text-xs leading-relaxed text-warn">
              {loadingCatalog && !onlineVersions ? "正在核对正式版镜像…" : stableWarning}
            </p>
          {/if}
          <p class="text-xs leading-relaxed text-ink-muted">
            服务和日志只能用于排查。请回到游戏模式按「…」，确认右侧是否出现小插头。
          </p>
          {#if recoveryFeedback}
            <div
              role="status"
              class="border-t border-border pt-2 text-xs leading-relaxed break-words space-y-1 {recoveryFeedback.ok ? 'text-ok' : 'text-warn'}"
            >
              <p>{recoveryFeedback.message}</p>
              {#if recoveryFeedback.backup}
                <p class="text-ink-muted break-all select-text">
                  配置备份 <code>{recoveryFeedback.backup}</code>
                </p>
              {/if}
            </div>
          {/if}
        </section>

        {#if deckyLogs && (failingPlugins.length || isolatedPlugins.length)}
          <section class="ld-sub-tile p-3.5 space-y-3 text-xs leading-relaxed" aria-label="排查 Decky 插件加载异常">
            {#if isolatedPlugins.length}
              <div class="flex flex-wrap items-center gap-3">
                <div class="flex-1 min-w-[230px] space-y-1">
                  <h3 class="font-semibold text-ink flex items-center gap-1.5">
                    <Shield class="h-4 w-4 text-accent" />本次临时停用的插件
                  </h3>
                  <p class="font-medium text-ink-body break-words">{isolatedPlugins.join("、")}</p>
                  <p class="text-ink-muted">还原只会撤销本次停用，保留原有停用项。若插件仍不兼容，问题可能复现。</p>
                </div>
                <button
                  type="button"
                  disabled={loadingRecovery || recoveryBusy || repairBlocked}
                  onclick={() => planIsolation(false)}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 cursor-pointer disabled:opacity-55"
                >
                  <RotateCcw class="h-3.5 w-3.5" />还原并重启 Decky
                </button>
              </div>
              {#if deckyLogs.backup && deckyLogs.backup !== recoveryFeedback?.backup}
                <p class="text-ink-muted break-all select-text">配置备份 <code>{deckyLogs.backup}</code></p>
              {/if}
            {/if}
            {#if failingPlugins.length}
              <div class="flex flex-wrap items-center gap-3">
                <div class="flex-1 min-w-[230px] space-y-1">
                  <h3 class="font-semibold text-ink flex items-center gap-1.5">
                    <ShieldAlert class="h-4 w-4 text-warn" />最近启动时加载失败或反复报错
                  </h3>
                  <p class="font-medium text-warn break-words">{failingPlugins.join("、")}</p>
                  <p class="text-ink-muted">
                    {#if needsStable}
                      先安装兼容的正式版，返回游戏模式后再复检。
                    {:else if isolatedPlugins.length || recoveryReport?.safe_mode_active}
                      当前已有停用记录，请先确认游戏模式是否恢复。
                    {:else if !canIsolate}
                      请先按上方提示修复 Decky，再复检。
                    {:else}
                      先备份 loader.json，仅临时停用上列插件。保留插件与配置，可在此还原。
                    {/if}
                  </p>
                </div>
                {#if canIsolate}
                  <button
                    type="button"
                    disabled={loadingRecovery || recoveryBusy}
                    onclick={() => planIsolation(true)}
                    class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-2 font-semibold cursor-pointer disabled:opacity-55"
                  >
                    临时停用并重启 Decky
                  </button>
                {/if}
              </div>
            {/if}
          </section>
        {/if}

        <!-- Compact Core Telemetry Bar -->
        {#if recoveryReport}
          <div class="grid grid-cols-2 lg:grid-cols-4 gap-2 text-xs">
            <div class="ld-sub-tile px-3 py-2 min-w-0">
              <div class="text-xs text-ink-subtle">plugin_loader.service</div>
              <div class="mt-0.5 font-semibold truncate {recoveryReport.unit_active ? 'text-ok' : 'text-danger'}">
                {recoveryReport.unit_active
                  ? recoveryReport.unit_enabled ? "运行中 · 已自启" : "运行中 · 未自启"
                  : recoveryReport.unit_exists
                    ? "已停止 / 未启动"
                    : "服务文件缺失"}
              </div>
            </div>

            <div class="ld-sub-tile px-3 py-2 min-w-0">
              <div class="text-xs text-ink-subtle">.cef-enable-remote-debugging</div>
              <div class="mt-0.5 font-semibold truncate {recoveryReport.cef_enabled ? 'text-ok' : 'text-danger'}">
                {recoveryReport.cef_enabled ? "已开启（重启 Steam 生效）" : "未开启（需重建）"}
              </div>
            </div>

            <div class="ld-sub-tile px-3 py-2 min-w-0">
              <div class="text-xs text-ink-subtle">Decky 正式版镜像</div>
              <div class="mt-0.5 font-mono text-xs font-semibold break-words {stableWarning ? 'text-warn' : 'text-ink'}">
                {formatVer(mirrorVersions.stable) || "未获取版本"}
              </div>
            </div>

            <div class="ld-sub-tile px-3 py-2 min-w-0">
              <div class="text-xs text-ink-subtle">防丢失规则 · 安全模式</div>
              <div class="mt-0.5 font-medium truncate">
                <span class="{recoveryReport.atomic_keep_exists ? 'text-ok' : 'text-warn'}">
                  {recoveryReport.atomic_keep_exists ? "更新保留已护航" : "未配更新保留"}
                </span>
                <span class="text-ink-subtle"> · </span>
                <span class="{recoveryReport.safe_mode_active ? 'text-warn font-semibold' : 'text-ink-muted'}">
                  {recoveryReport.safe_mode_active
                    ? `安全模式 (${recoveryReport.safe_mode_saved_count})`
                    : "常规运行"}
                </span>
              </div>
            </div>
          </div>
        {/if}

        <!-- Historical warnings and disabled entries never authorize targeted changes. -->
        {#if recoveryReport && recoveryReport.culprit_plugins.length > 0}
          <details class="ld-sub-tile p-3 space-y-2.5">
            <summary class="text-xs font-medium text-ink-muted cursor-pointer">
              历史日志与停用记录（{recoveryReport.culprit_plugins.length} 项，仅供参考）
            </summary>

            <div class="space-y-1.5">
              {#each recoveryReport.culprit_plugins as culprit (culprit.dir_name)}
                <div class="ld-sub-tile px-3 py-2 space-y-1">
                  <div class="flex flex-wrap items-center gap-2 text-xs">
                    <span class="font-semibold text-ink">{culprit.name}</span>
                    <span class="rounded bg-amber-500/15 px-1.5 py-0.5 text-xs font-medium text-warn">
                      {culpritSourceLabel(culprit.source)}
                    </span>
                    <span class="text-xs text-ink-muted">{culprit.reason}</span>
                  </div>
                  {#if culprit.sample_line}
                    <div class="font-mono text-xs text-ink-subtle truncate" title={culprit.sample_line}>
                      {culprit.sample_line}
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          </details>
        {/if}

        <!-- Safe Mode Active Banner -->
        {#if recoveryReport?.safe_mode_active}
          <div class="rounded-xl border border-accent/35 bg-accent-soft/55 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
            <div class="flex items-center gap-2 text-xs text-ink min-w-0">
              <Shield class="h-4 w-4 text-accent shrink-0" />
              <span>
                <strong>安全模式运行中：</strong>已暂存 {recoveryReport.safe_mode_saved_count} 款原启用插件的快照清单，验证游戏模式恢复正常后可随时一键还原。
              </span>
            </div>
            <button
              type="button"
              disabled={recoveryBusy || loadingRecovery || isolatedPlugins.length > 0}
              onclick={planSafeMode}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-55 shrink-0"
            >
              <RotateCcw class="h-3.5 w-3.5 {busyRecoveryAction === 'safe_mode' ? 'animate-spin' : ''}" />
              恢复安全模式前插件
            </button>
          </div>
        {/if}

        <!-- 4 Clear One-Click Recovery Action Buttons -->
        <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
          <!-- Action 1 -->
          <button
            type="button"
            disabled={recoveryBusy || loadingRecovery || !recoveryReport?.loader_binary_valid || repairBlocked || needsStable}
            onclick={() => planLoaderRepair("local")}
            class="ld-sub-tile p-3 text-left flex items-start justify-between gap-3 hover:border-accent/45 transition-colors cursor-pointer disabled:opacity-55"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                {#if busyRecoveryAction === "repair_cef"}
                  <RefreshCw class="h-3.5 w-3.5 text-accent animate-spin shrink-0" />
                {:else}
                  <Zap class="h-3.5 w-3.5 text-ok shrink-0" />
                {/if}
                <span>离线修复服务与 CEF</span>
              </div>
              <p class="text-sm text-ink-muted leading-snug">
                {needsStable ? "本机主程序与新界面不匹配，请先安装正式版。" : "复用本机主程序，重建服务、CEF 开关与 SteamOS 更新保留规则。"}
              </p>
            </div>
            <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-xs font-medium text-ok shrink-0">
              免下载
            </span>
          </button>

          <!-- Action 2 -->
          <button
            type="button"
            disabled={recoveryBusy || loadingRecovery || !recoveryReport || repairBlocked || Boolean(stableWarning)}
            onclick={() => planLoaderRepair("stable")}
            class="ld-sub-tile p-3 text-left flex items-start justify-between gap-3 border-accent/30 hover:border-accent/60 transition-colors cursor-pointer disabled:opacity-55"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                {#if busyRecoveryAction === "loader_stable"}
                  <RefreshCw class="h-3.5 w-3.5 text-accent animate-spin shrink-0" />
                {:else}
                  <Download class="h-3.5 w-3.5 text-accent shrink-0" />
                {/if}
                <span>安装 Decky 正式版 {formatVer(mirrorVersions.stable)}</span>
              </div>
              <p class="text-sm text-ink-muted leading-snug">
                {stableWarning || "使用镜像安装包，校验 ELF64 和 SHA-256。保留插件与配置，需管理员授权。"}
              </p>
            </div>
            <span class="rounded-md bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-xs font-semibold text-accent shrink-0">
              {stableWarning ? "暂不可用" : "正式版"}
            </span>
          </button>

          <!-- Action 3 -->
          <button
            type="button"
            disabled={recoveryBusy || loadingRecovery || !recoveryReport || repairBlocked || Boolean(prereleaseWarning)}
            onclick={() => planLoaderRepair("prerelease")}
            class="ld-sub-tile p-3 text-left flex items-start justify-between gap-3 hover:border-amber-500/45 transition-colors cursor-pointer disabled:opacity-55"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                {#if busyRecoveryAction === "loader_prerelease"}
                  <RefreshCw class="h-3.5 w-3.5 text-warn animate-spin shrink-0" />
                {:else}
                  <Sparkles class="h-3.5 w-3.5 text-warn shrink-0" />
                {/if}
                <span>切换 Decky 抢先测试版 {formatVer(mirrorVersions.prerelease)}</span>
              </div>
              <p class="text-sm text-ink-muted leading-snug">
                {prereleaseWarning || "仅在需要测试未正式发布的修复时使用，可能影响插件兼容性。"}
              </p>
            </div>
            <span class="rounded-md bg-amber-500/12 border border-amber-500/30 px-1.5 py-0.5 text-xs font-medium text-warn shrink-0">
              {prereleaseWarning ? "暂不可用" : "测试版"}
            </span>
          </button>

          <!-- Action 4 -->
          <button
            type="button"
            disabled={recoveryBusy || loadingRecovery || !recoveryReport || isolatedPlugins.length > 0}
            onclick={planSafeMode}
            class="ld-sub-tile p-3 text-left flex items-start justify-between gap-3 hover:border-border-strong transition-colors cursor-pointer disabled:opacity-55"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                {#if busyRecoveryAction === "safe_mode"}
                  <RefreshCw class="h-3.5 w-3.5 text-accent animate-spin shrink-0" />
                {:else if recoveryReport?.safe_mode_active}
                  <RotateCcw class="h-3.5 w-3.5 text-ok shrink-0" />
                {:else}
                  <Shield class="h-3.5 w-3.5 text-ink-muted shrink-0" />
                {/if}
                <span>
                  {recoveryReport?.safe_mode_active
                    ? "恢复安全模式前插件"
                    : "安全模式（停用全部插件）"}
                </span>
              </div>
              <p class="text-sm text-ink-muted leading-snug">
                {isolatedPlugins.length > 0
                  ? "已有单独停用的插件，请先在上方还原。"
                  : recoveryReport?.safe_mode_active
                  ? `精确还原进入安全模式前已启用的 ${recoveryReport.safe_mode_saved_count} 款插件并重启 Decky`
                  : "仍然反复崩溃时，可暂时停用所有已启用插件并保留配置。"}
              </p>
            </div>
            <span
              class="rounded-md border px-1.5 py-0.5 text-xs font-medium shrink-0 {recoveryReport?.safe_mode_active
                ? 'bg-emerald-500/12 border-emerald-500/30 text-ok'
                : 'bg-panel border-border text-ink-muted'}"
            >
              {recoveryReport?.safe_mode_active ? "一键还原" : "无损隔离"}
            </span>
          </button>
        </div>

        <!-- Live 7-Point Decky Health Grid -->
        {#if loadingRecovery && !recoveryReport}
          <div class="ld-sub-tile p-6 text-center text-xs text-ink-muted">
            正在汇总 Decky 7 项更新恢复体检结果...
          </div>
        {:else if recoveryReport}
          <div class="space-y-2">
            <div class="flex items-center justify-between gap-2">
              <h3 class="text-xs font-semibold text-ink">Decky 7 项更新恢复体检明细</h3>
              <span class="text-xs text-ink-subtle">
                {recoveryIssueCount === 0
                  ? "7 / 7 项全部健康"
                  : `${recoveryReport.checks.length - recoveryIssueCount} 项正常 · ${recoveryIssueCount} 项待处理`}
              </span>
            </div>

            <div class="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-2.5">
              {#each recoveryReport.checks as check, idx (check.id)}
                <div
                  class="ld-sub-tile p-3 space-y-1.5 min-w-0 {checkBorderClass(check.status)} {idx === recoveryReport.checks.length - 1 && recoveryReport.checks.length === 7 ? 'md:col-span-2 xl:col-span-3' : ''}"
                >
                  <div class="flex items-start justify-between gap-2">
                    <div class="flex items-center gap-1.5 min-w-0">
                      {#if check.status === "ok"}
                        <CheckCircle2 class="h-3.5 w-3.5 text-ok shrink-0" />
                      {:else if check.status === "warn"}
                        <AlertTriangle class="h-3.5 w-3.5 text-warn shrink-0" />
                      {:else}
                        <XCircle class="h-3.5 w-3.5 text-danger shrink-0" />
                      {/if}
                      <span class="text-xs font-semibold text-ink truncate">{check.title}</span>
                    </div>
                    <span
                      class="rounded-md px-1.5 py-0.5 text-xs font-medium shrink-0 {check.status === 'ok'
                        ? 'bg-emerald-500/12 text-ok'
                        : check.status === 'warn'
                          ? 'bg-amber-500/12 text-warn'
                          : 'bg-red-500/12 text-danger'}"
                    >
                      {checkBadgeLabel(check.status)}
                    </span>
                  </div>
                  <div class="text-xs font-medium text-ink leading-snug">{check.summary}</div>
                  <p class="text-sm text-ink-muted leading-relaxed">{check.detail}</p>
                </div>
              {/each}
            </div>
          </div>
        {/if}
      </section>

      <!-- BOTTOM SECTION: 国内直连 Wi-Fi 卡登录转圈急救 (Intact!) -->
      <div class="space-y-3.5 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2 px-0.5">
          <div class="flex items-center gap-2">
            <Wifi class="h-4 w-4 text-accent shrink-0" />
            <h2 class="text-sm font-semibold text-ink">国内直连 Wi-Fi 卡登录转圈急救</h2>
            {#if diagnostics}
              <span
                class="rounded-md px-2 py-0.5 text-xs font-medium border {diagIssueCount === 0
                  ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                  : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
              >
                {diagIssueCount === 0 ? "6 / 6 项正常" : `${diagIssueCount} 项可优化`}
              </span>
            {/if}
          </div>
          <span class="text-xs text-ink-subtle">解决国内家庭宽带直连 Steam 长时间转圈或黑屏登录</span>
        </div>

        <!-- 4 One-Click Lossless Repair Action Cards -->
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <!-- Action 1: Direct Wi-Fi Optimization -->
          <section class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-1.5 min-w-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="h-7 w-7 rounded-lg bg-accent-soft text-accent flex items-center justify-center shrink-0">
                    <Wifi class="h-4 w-4" />
                  </span>
                  <h3 class="text-sm font-semibold text-ink truncate">1. 直连 Wi-Fi 专项优化</h3>
                </div>
                {#if diagnostics?.active_wifi_name}
                  <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted truncate max-w-[180px]">
                    {diagnostics.active_wifi_name} · IPv6:{diagnostics.wifi_ipv6_method || "auto"}
                  </span>
                {/if}
              </div>
              <p class="text-xs text-ink-muted leading-relaxed">
                一键关闭当前 Wi-Fi 的 IPv6 并切换国内干净 DNS（<code class="font-mono text-ink">223.5.5.5 / 119.29.29.29</code>），解决国内宽带直连 Steam 长时间转圈卡登录。
              </p>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                disabled={Boolean(busyWifiMode) || !diagnostics?.active_wifi_name}
                onclick={() => handleOptimizeWifi("cn_ipv4_clean")}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if busyWifiMode === "cn_ipv4_clean"}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  正在优化 Wi-Fi...
                {:else}
                  <Zap class="h-3.5 w-3.5" />
                  一键关闭 IPv6 并设国内 DNS
                {/if}
              </button>
              <button
                type="button"
                disabled={Boolean(busyWifiMode) || !diagnostics?.active_wifi_name}
                onclick={() => handleOptimizeWifi("restore_auto")}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if busyWifiMode === "restore_auto"}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  恢复中...
                {:else}
                  <RotateCcw class="h-3.5 w-3.5" />
                  恢复自动
                {/if}
              </button>
            </div>
          </section>

          <!-- Action 2: Steam Login & Update Cache Repair -->
          <section class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-1.5 min-w-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="h-7 w-7 rounded-lg bg-emerald-500/15 text-ok flex items-center justify-center shrink-0">
                    <ShieldCheck class="h-4 w-4" />
                  </span>
                  <h3 class="text-sm font-semibold text-ink truncate">2. 清理 Steam 登录与更新缓存</h3>
                </div>
                <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.5 text-xs font-semibold text-ok shrink-0">
                  绝不动游戏与存档
                </span>
              </div>
              <p class="text-xs text-ink-muted leading-relaxed">
                先安全关闭 Steam 进程，仅清空 <code class="font-mono">htmlcache</code> / <code class="font-mono">httpcache</code> / <code class="font-mono">package/tmp</code> 三个缓存目录，当前共 <strong class="font-mono text-ink">{formatBytes(totalSteamCacheBytes)}</strong>。
              </p>
            </div>

            <div class="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                disabled={busyCacheRepair}
                onclick={handleRepairSteamCache}
                class="{totalSteamCacheBytes > 0 ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                {#if busyCacheRepair}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  正在安全清理...
                {:else}
                  <Sparkles class="h-3.5 w-3.5" />
                  一键清理登录缓存
                {/if}
              </button>

              {#if diagnostics}
                <span class="font-mono text-xs text-ink-subtle tabular-nums">
                  html {formatBytes(diagnostics.htmlcache_bytes)} · http {formatBytes(diagnostics.httpcache_bytes)} · tmp {formatBytes(diagnostics.package_tmp_bytes)}
                </span>
              {/if}
            </div>
          </section>

          <!-- Action 3: Temporary Pause / Restart Decky -->
          <section class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-1.5 min-w-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="h-7 w-7 rounded-lg bg-amber-500/15 text-warn flex items-center justify-center shrink-0">
                    <Plug class="h-4 w-4" />
                  </span>
                  <h3 class="text-sm font-semibold text-ink truncate">3. 临时暂停 / 重启 Decky 服务</h3>
                </div>
                <span
                  class="rounded-md px-2 py-0.5 text-xs font-medium border {diagnostics?.decky_service_active
                    ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                    : 'bg-amber-500/12 border-amber-500/25 text-warn'}"
                >
                  {diagnostics?.decky_service_active ? "Decky 运行中" : "Decky 已暂停"}
                </span>
              </div>
              <p class="text-xs text-ink-muted leading-relaxed">
                SteamOS 更新后若由 Decky CEF 注入引发游戏模式转圈卡死，可先一键暂停 <code class="font-mono">plugin_loader.service</code> 排除故障，随时无损恢复。
              </p>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              {#if diagnostics?.decky_service_active}
                <button
                  type="button"
                  disabled={Boolean(busyDeckyAction)}
                  onclick={() => handleDeckyService("stop")}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
                >
                  {#if busyDeckyAction === "stop"}
                    <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                    暂停中...
                  {:else}
                    <Square class="h-3.5 w-3.5 text-warn" />
                    临时暂停 Decky
                  {/if}
                </button>
              {:else}
                <button
                  type="button"
                  disabled={Boolean(busyDeckyAction)}
                  onclick={() => handleDeckyService("start")}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
                >
                  {#if busyDeckyAction === "start"}
                    <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                    启动中...
                  {:else}
                    <Play class="h-3.5 w-3.5" />
                    恢复启动 Decky
                  {/if}
                </button>
              {/if}

              <button
                type="button"
                disabled={Boolean(busyDeckyAction)}
                onclick={() => handleDeckyService("restart")}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <RefreshCw class="h-3.5 w-3.5 {busyDeckyAction === 'restart' ? 'animate-spin' : ''}" />
                重启 Decky 服务
              </button>
            </div>
          </section>

          <!-- Action 4: Re-run 6-Point Diagnostics -->
          <section class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
            <div class="space-y-1.5 min-w-0">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="h-7 w-7 rounded-lg bg-accent-soft text-accent flex items-center justify-center shrink-0">
                    <RefreshCw class="h-4 w-4 {loadingDiag ? 'animate-spin' : ''}" />
                  </span>
                  <h3 class="text-sm font-semibold text-ink truncate">4. 卡登录 6 项深度体检</h3>
                </div>
                {#if diagnostics}
                  <span class="font-mono text-xs text-ink-subtle tabular-nums">
                    {formatTimeShort(diagnostics.checked_at)}
                  </span>
                {/if}
              </div>
              <p class="text-xs text-ink-muted leading-relaxed">
                {#if diagnostics && diagnostics.recommended_actions.length > 0}
                  推荐首步：{diagnostics.recommended_actions[0]}
                {:else if diagnostics}
                  当前 6 项体检全部通过，直连网络、缓存与 Decky 端口状态均健康。
                {:else}
                  同时检测 Wi-Fi IPv6、DNS 残留、Steam 节点对比、登录缓存、8080 端口与系统时钟。
                {/if}
              </p>
            </div>

            <div class="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                disabled={loadingDiag}
                onclick={() => runDiagnostics(true)}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-55"
              >
                <RefreshCw class="h-3.5 w-3.5 {loadingDiag ? 'animate-spin' : ''}" />
                {loadingDiag ? "正在实测体检..." : "重新体检（6 项）"}
              </button>

              {#if diagnostics}
                <span
                  class="text-xs font-medium {diagIssueCount === 0 ? 'text-ok' : 'text-warn'}"
                >
                  {diagIssueCount === 0
                    ? "6 / 6 项全部正常"
                    : `${diagnostics.checks.length - diagIssueCount} 项正常 · ${diagIssueCount} 项待优化`}
                </span>
              {/if}
            </div>
          </section>
        </div>

        <!-- Collapsible 3-Step Stuck-in-Steam-Spinner Escape Guide -->
        <section class="ld-glass-card overflow-hidden border-accent/25">
          <button
            type="button"
            aria-expanded={showStuckGuide}
            onclick={() => (showStuckGuide = !showStuckGuide)}
            class="w-full px-4 py-3 flex items-center justify-between gap-3 text-left hover:bg-panel-alt/40 transition-colors cursor-pointer"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <span class="h-7 w-7 rounded-lg bg-accent-soft text-accent flex items-center justify-center shrink-0">
                <LifeBuoy class="h-4 w-4" />
              </span>
              <div class="min-w-0">
                <div class="text-xs font-semibold text-ink">
                  已经卡在 Steam 转圈界面进不了桌面？3 步脱困指南
                </div>
                <div class="text-xs text-ink-muted truncate mt-0.5">
                  {showStuckGuide
                    ? "点击收起脱困指南"
                    : "断网跳离线模式 · 外接键盘硬切桌面 · 提前开 SSH 留隔空逃生通道"}
                </div>
              </div>
            </div>

            <span class="inline-flex items-center gap-1 rounded-lg bg-panel-alt border border-border px-2.5 py-1 text-xs font-medium text-ink-muted shrink-0">
              {showStuckGuide ? "收起" : "展开指南"}
              {#if showStuckGuide}
                <ChevronUp class="h-3.5 w-3.5" />
              {:else}
                <ChevronDown class="h-3.5 w-3.5" />
              {/if}
            </span>
          </button>

          {#if showStuckGuide}
            <div class="px-4 pb-4 pt-1 border-t border-border/70 space-y-2.5">
              <div class="grid grid-cols-1 md:grid-cols-3 gap-2.5 pt-2">
                <div class="ld-sub-tile p-3 space-y-1.5">
                  <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                    <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-accent-soft font-mono text-xs font-bold text-accent shrink-0">
                      1
                    </span>
                    <span>断网跳离线模式</span>
                  </div>
                  <p class="text-sm text-ink-muted leading-relaxed">
                    断开路由器 Wi-Fi 或关闭手机热点等待 <strong class="text-ink">15–30 秒</strong>，Steam 会自动弹出「离线进入」→ 进入游戏模式主界面后再按电源菜单切换至桌面。
                  </p>
                </div>

                <div class="ld-sub-tile p-3 space-y-1.5">
                  <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                    <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-accent-soft font-mono text-xs font-bold text-accent shrink-0">
                      2
                    </span>
                    <span>外接键盘硬切桌面</span>
                  </div>
                  <p class="text-sm text-ink-muted leading-relaxed">
                    外接 USB/蓝牙键盘按 <code class="font-mono text-ink px-1 rounded bg-panel">Ctrl + Alt + F3</code> 进入终端，用账号 <code class="font-mono text-ink">deck</code> 登录后执行 <code class="font-mono text-accent">steamos-session-select plasma</code>。
                  </p>
                </div>

                <div class="ld-sub-tile p-3 space-y-1.5">
                  <div class="flex items-center gap-1.5 text-xs font-semibold text-ink">
                    <span class="inline-flex h-5 w-5 items-center justify-center rounded-md bg-emerald-500/15 font-mono text-xs font-bold text-ok shrink-0">
                      3
                    </span>
                    <span>留隔空逃生通道</span>
                  </div>
                  <p class="text-sm text-ink-muted leading-relaxed">
                    现在就去「系统总览」开启 <strong class="text-ink">SSH 服务</strong>，以后卡死时电脑 <code class="font-mono text-ink">ssh</code> 连掌机跑一行 <code class="font-mono text-accent">steamos-session-select plasma</code> 即可隔空拉回桌面。
                  </p>
                </div>
              </div>

              <div class="ld-sub-tile px-3 py-2 flex flex-wrap items-center justify-between gap-2">
                <div class="text-xs text-ink-muted min-w-0">
                  桌面切换急救命令：<code class="font-mono text-accent font-semibold">steamos-session-select plasma</code>
                </div>
                <button
                  type="button"
                  onclick={() =>
                    copyCommandSnippet(
                      "plasma_rescue",
                      "steamos-session-select plasma",
                      "桌面急救命令",
                    )}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium shrink-0 cursor-pointer"
                >
                  {#if copiedKey === "plasma_rescue"}
                    <Check class="h-3.5 w-3.5 text-ok" />
                    <span class="text-ok">已复制</span>
                  {:else}
                    <Copy class="h-3.5 w-3.5" />
                    <span>复制命令</span>
                  {/if}
                </button>
              </div>
            </div>
          {/if}
        </section>

        <!-- Steam Endpoint Connectivity Comparison Strip -->
        <section class="ld-glass-card p-4 space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <Globe class="h-4 w-4 text-accent shrink-0" />
              <h3 class="text-sm font-semibold text-ink">Steam 节点连通性实测（IPv4 vs 默认网络栈）</h3>
            </div>

            {#if endpointComparison.ipv6DragDetected}
              <span class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/30 px-2.5 py-0.5 text-xs font-medium text-warn">
                <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
                默认栈显著慢于 IPv4，建议关闭 Wi-Fi IPv6
              </span>
            {:else if diagnostics}
              <span class="inline-flex items-center gap-1 rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2.5 py-0.5 text-xs font-medium text-ok">
                <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
                IPv4 与默认网络栈响应均衡
              </span>
            {/if}
          </div>

          {#if loadingDiag && !diagnostics}
            <div class="py-4 text-center text-xs text-ink-muted">正在直连实测 Steam API 与更新节点...</div>
          {:else if endpointComparison.eps.length > 0}
            <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
              {#each endpointComparison.eps as ep (ep.id)}
                {@const barPct = ep.ok ? Math.min(100, Math.max(8, (ep.latency_ms / endpointComparison.maxLatency) * 100)) : 100}
                <div class="ld-sub-tile p-3 space-y-2 min-w-0">
                  <div class="flex items-start justify-between gap-2 min-w-0">
                    <div class="min-w-0">
                      <div class="text-xs font-semibold text-ink truncate">{ep.label}</div>
                      <div class="font-mono text-xs text-ink-subtle truncate">{ep.host}</div>
                    </div>
                    <span class="font-mono text-sm font-bold tabular-nums shrink-0 {latencyToneClass(ep.ok, ep.latency_ms)}">
                      {ep.ok ? `${ep.latency_ms} ms` : "超时"}
                    </span>
                  </div>

                  <div class="h-1.5 w-full rounded-full overflow-hidden" style="background: var(--bg-track);">
                    <div
                      class="h-full rounded-full transition-all duration-300"
                      style="width: {barPct}%; background: {latencyBarColor(ep.ok, ep.latency_ms)};"
                    ></div>
                  </div>

                  <div class="flex items-center justify-between gap-2 text-xs">
                    <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-ink-muted truncate">
                      {ep.ip_version}
                    </span>
                    <span class="truncate {ep.ok ? 'text-ok' : 'text-danger'}">
                      {ep.ok ? "连通正常" : ep.error || "连接失败"}
                    </span>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </section>

        <!-- 6-Card Diagnostic Grid -->
        <section class="space-y-2.5">
          <div class="flex items-center justify-between gap-2">
            <h3 class="text-sm font-semibold text-ink">6 项卡登录根因体检明细</h3>
            <span class="text-xs text-ink-subtle">绿=正常 · 橙=建议优化 · 红=异常阻断</span>
          </div>

          {#if loadingDiag && !diagnostics}
            <div class="ld-glass-card p-8 text-center text-xs text-ink-muted">正在汇总 6 项系统诊断结果...</div>
          {:else if diagnostics}
            <div class="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
              {#each diagnostics.checks as check (check.id)}
                <div class="ld-glass-card p-3.5 space-y-2 min-w-0 {checkBorderClass(check.status)}">
                  <div class="flex items-start justify-between gap-2">
                    <div class="flex items-center gap-2 min-w-0">
                      {#if check.status === "ok"}
                        <CheckCircle2 class="h-4 w-4 text-ok shrink-0" />
                      {:else if check.status === "warn"}
                        <AlertTriangle class="h-4 w-4 text-warn shrink-0" />
                      {:else}
                        <XCircle class="h-4 w-4 text-danger shrink-0" />
                      {/if}
                      <h4 class="text-xs font-semibold text-ink truncate">{check.title}</h4>
                    </div>

                    <span
                      class="rounded-md px-1.5 py-0.5 text-xs font-medium shrink-0 {check.status === 'ok'
                        ? 'bg-emerald-500/12 text-ok'
                        : check.status === 'warn'
                          ? 'bg-amber-500/12 text-warn'
                          : 'bg-red-500/12 text-danger'}"
                    >
                      {checkBadgeLabel(check.status)}
                    </span>
                  </div>

                  <div class="text-xs font-medium text-ink leading-snug">{check.summary}</div>
                  <p class="text-sm text-ink-muted leading-relaxed">{check.detail}</p>
                </div>
              {/each}
            </div>
          {/if}
        </section>
      </div>
    </div>
  {/if}
</div>

{#if recoveryPlan}
  {@const plan = recoveryPlan}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="确认 Decky 恢复操作"
  >
    <button
      type="button"
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
      aria-label="取消恢复操作"
      onclick={() => (recoveryPlan = null)}
    ></button>
    <div class="ld-glass-card relative z-10 w-full max-w-lg p-5 space-y-3 text-sm leading-relaxed">
      <h3 class="flex items-center gap-2 font-semibold text-ink">
        <Plug class="h-4 w-4 text-accent" />
        {#if plan.kind === "loader"}
          {plan.channel === "local" ? "离线修复 Decky 服务" : plan.channel === "stable" ? "安装 Decky 正式版" : "切换 Decky 抢先测试版"}
          {formatVer(plan.version)}
        {:else if plan.kind === "isolation"}
          {plan.isolate ? "仅临时停用以下插件" : "还原本次临时停用的插件"}
        {:else}
          {plan.enable ? "进入安全模式" : "退出安全模式"}
        {/if}
      </h3>
      {#if plan.kind === "loader"}
        <p class="text-ink-body">
          {plan.channel === "local"
            ? "保留本机主程序，重建服务和 CEF 标记。"
            : `当前版本为 ${formatVer(currentLoader) || "未知"}。将从镜像下载并校验 ${formatVer(plan.version)}，替换主程序并重建服务。`}
          会先备份已有配置，保留已装插件。
        </p>
      {:else if plan.kind === "isolation"}
        <p class="rounded-lg border border-border bg-panel-alt p-3 text-ink font-medium max-h-36 overflow-y-auto break-words">
          {plan.expected.join("、")}
        </p>
        <p class="text-ink-body">
          {plan.isolate
            ? "将备份 loader.json 并更新停用名单，保留插件文件和配置。可通过「找回小插头」还原。"
            : "仅撤销 LinDeck 本次添加的停用项。若插件尚未修复，小插头可能再次消失。"}
        </p>
      {:else}
        <p class="text-ink-body">
          {plan.enable
            ? "记录当前启用名单并暂时停用全部插件。退出安全模式时可按原名单恢复。"
            : `恢复安全模式前启用的 ${recoveryReport?.safe_mode_saved_count ?? 0} 个插件。`}
        </p>
      {/if}
      <p class="text-xs text-warn">将重启 Decky，其他插件会短暂中断，可能需要管理员授权。Steam 不会自动重启。</p>
      <div class="flex flex-wrap justify-end gap-2 pt-1">
        <button type="button" class="ld-btn-ghost rounded-xl px-3.5 py-2 cursor-pointer" onclick={() => (recoveryPlan = null)}>取消</button>
        <button
          type="button"
          disabled={recoveryBusy || loadingRecovery}
          class="ld-btn-pri rounded-xl px-3.5 py-2 font-semibold cursor-pointer disabled:opacity-55"
          onclick={confirmRecovery}
        >
          确认并重启 Decky
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- ==================== Local .zip Import Modal ==================== -->
{#if showZipModal}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="导入本地 Decky 插件 (.zip)"
  >
    <button
      type="button"
      aria-label="关闭导入弹窗"
      disabled={importingZip}
      onclick={() => (showZipModal = false)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-lg p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0">
          <div class="rounded-xl p-2 bg-accent-soft text-accent shrink-0">
            <FolderUp class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <h3 class="text-sm font-semibold text-ink">导入本地 Decky 插件 (.zip)</h3>
            <p class="mt-1 text-xs text-ink-muted leading-relaxed">
              可导入本地插件包。安装 MAKO 请优先使用「游戏性能与画质」，同时部署配套渲染器。导入前会自动在用户态完成 Zip-Slip 路径防逃逸审查与 <code class="font-mono">plugin.json</code> 校验。
            </p>
          </div>
        </div>
        <button
          type="button"
          disabled={importingZip}
          onclick={() => (showZipModal = false)}
          aria-label="关闭"
          class="rounded-lg p-1 text-ink-subtle hover:bg-panel-alt hover:text-ink cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="space-y-2.5">
        <label for="local-zip-path" class="block text-xs font-medium text-ink">
          本地插件 .zip 文件路径
        </label>
        <input
          id="local-zip-path"
          type="text"
          bind:value={localZipPath}
          placeholder="例如：~/Downloads/SimpleDeckyTDP.zip"
          class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
        />

        <div class="flex flex-wrap items-center gap-1.5 pt-0.5">
          <span class="text-xs text-ink-subtle">快捷示例：</span>
          {#each [
            "~/Downloads/SimpleDeckyTDP.zip",
            "~/Downloads/CommunityPlugin.zip",
          ] as sample}
            <button
              type="button"
              onclick={() => (localZipPath = sample)}
              class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted hover:text-ink hover:border-border-strong cursor-pointer"
            >
              {sample}
            </button>
          {/each}
        </div>

        <label class="ld-sub-tile p-2.5 flex items-center justify-between gap-2 cursor-pointer">
          <div class="min-w-0">
            <div class="text-xs font-medium text-ink">安装英文插件时自动汉化</div>
            <div class="text-xs text-ink-muted">若命中 LinDeck 内置词典，在部署前自动应用无损中文补丁</div>
          </div>
          <input
            type="checkbox"
            bind:checked={autoLocalizeOnInstall}
            class="rounded border-border accent-[var(--accent-main)]"
          />
        </label>
      </div>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          disabled={importingZip}
          onclick={() => (showZipModal = false)}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
        >
          取消
        </button>
        <button
          type="button"
          disabled={importingZip || !!mako.busy || !localZipPath.trim()}
          onclick={handleImportLocalZip}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-50"
        >
          {#if importingZip}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />
            正在校验并导入...
          {:else}
            <Download class="h-3.5 w-3.5" />
            校验并安装
          {/if}
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- ==================== Uninstall Confirmation Modal ==================== -->
{#if uninstallTarget}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="确认卸载插件"
  >
    <button
      type="button"
      aria-label="关闭卸载弹窗"
      disabled={uninstalling}
      onclick={() => (uninstallTarget = null)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-md p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0">
          <div class="rounded-xl p-2 bg-red-500/15 text-danger shrink-0">
            <Trash2 class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <h3 class="text-sm font-semibold text-ink">
              卸载插件「{uninstallTarget.name}」
            </h3>
            <p class="mt-1 text-xs text-ink-muted leading-relaxed">
              将移除 <code class="font-mono text-ink">{uninstallTarget.dir_name}</code>（{formatBytes(uninstallTarget.size_bytes)}）并自动重启 Decky Loader 使改动立即生效。
              {#if uninstallTarget.dir_name.toLowerCase() === "mako" || uninstallTarget.name === "MAKO - Frame Generation"}
                <span class="block text-warn">这里只移除面板。若要一并卸载渲染器，请先关闭各游戏的 MAKO 启动项，再到「游戏性能与画质」卸载。</span>
              {/if}
            </p>
          </div>
        </div>
        <button
          type="button"
          disabled={uninstalling}
          onclick={() => (uninstallTarget = null)}
          aria-label="关闭"
          class="rounded-lg p-1 text-ink-subtle hover:bg-panel-alt hover:text-ink cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <label class="ld-sub-tile p-3 flex items-start gap-2.5 cursor-pointer">
        <input
          type="checkbox"
          bind:checked={uninstallRemoveSettings}
          class="mt-0.5 rounded border-border accent-[var(--accent-main)]"
        />
        <div class="min-w-0">
          <div class="text-xs font-medium text-ink">
            同时删除插件配置目录（{formatBytes(uninstallTarget.settings_bytes)}）
          </div>
          <div class="text-xs text-ink-muted mt-0.5">
            默认不勾选，将保留 <code class="font-mono">~/homebrew/settings/{uninstallTarget.dir_name}</code> 以便日后重装自动恢复。
          </div>
        </div>
      </label>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          disabled={uninstalling}
          onclick={() => (uninstallTarget = null)}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
        >
          取消
        </button>
        <button
          type="button"
          disabled={uninstalling}
          onclick={confirmUninstallPlugin}
          class="rounded-xl bg-danger px-4 py-1.5 text-xs font-semibold text-white shadow hover:brightness-110 cursor-pointer disabled:opacity-50"
        >
          {uninstalling ? "正在卸载..." : "确认卸载"}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .ld-badge-teal {
    background-color: rgba(13, 148, 136, 0.12);
    border-color: rgba(13, 148, 136, 0.30);
    color: #0f766e;
  }

  :global(:root[data-theme="dark"]) .ld-badge-teal {
    background-color: rgba(45, 212, 191, 0.13);
    border-color: rgba(45, 212, 191, 0.32);
    color: #2dd4bf;
  }

  .ld-btn-teal {
    background-color: rgba(13, 148, 136, 0.12);
    border: 1px solid rgba(13, 148, 136, 0.34);
    color: #0f766e;
    transition: background-color 140ms ease, border-color 140ms ease;
  }

  .ld-btn-teal:hover:not(:disabled) {
    background-color: rgba(13, 148, 136, 0.20);
  }

  :global(:root[data-theme="dark"]) .ld-btn-teal {
    background-color: rgba(45, 212, 191, 0.14);
    border: 1px solid rgba(45, 212, 191, 0.36);
    color: #2dd4bf;
  }

  :global(:root[data-theme="dark"]) .ld-btn-teal:hover:not(:disabled) {
    background-color: rgba(45, 212, 191, 0.22);
  }

  .ld-badge-official {
    background-color: rgba(79, 70, 229, 0.12);
    border: 1px solid rgba(79, 70, 229, 0.30);
    color: #4338ca;
  }

  :global(:root[data-theme="dark"]) .ld-badge-official {
    background-color: rgba(129, 140, 248, 0.18);
    border: 1px solid rgba(129, 140, 248, 0.38);
    color: #a5b4fc;
  }
</style>
