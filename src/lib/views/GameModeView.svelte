<script lang="ts">
  import { onMount } from "svelte";
  import {
    AlertTriangle,
    Archive,
    Check,
    CheckCircle2,
    Copy,
    Download,
    FolderUp,
    Gamepad2,
    Globe,
    KeyRound,
    Layers,
    Package,
    Play,
    Plug,
    RefreshCw,
    RotateCcw,
    Search,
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
    diagnoseSteamLogin,
    fetchPluginCatalog,
    inspectDeckyEnvironment,
    installCatalogPlugin,
    installLocalPluginZip,
    optimizeWifiForSteam,
    repairSteamLoginCache,
    setDeckyServiceState,
    toggleCefDebugging,
    toggleDeckyPlugin,
    uninstallDeckyPlugin,
    type CatalogPluginItem,
    type DeckyEnvironmentStatus,
    type DeckyServiceAction,
    type InstalledDeckyPlugin,
    type PluginCatalogReport,
    type SteamLoginDiagnostics,
    type WifiOptimizeMode,
  } from "../gamemode_api";
  import { toast } from "../toast.svelte";

  type GameModeSubTab = "store" | "login_fix" | "installed";
  type StoreCategoryFilter = "all" | "framegen" | "appearance" | "performance" | "utility";
  type InstalledFilter = "all" | "enabled" | "disabled";

  let subTab = $state<GameModeSubTab>("store");

  // Core loaded state
  let catalog = $state<PluginCatalogReport | null>(null);
  let deckyEnv = $state<DeckyEnvironmentStatus | null>(null);
  let diagnostics = $state<SteamLoginDiagnostics | null>(null);

  // Loading flags
  let loadingCatalog = $state(true);
  let loadingDecky = $state(true);
  let loadingDiag = $state(false);
  let diagLoadedOnce = $state(false);

  // Store filters
  let storeCategory = $state<StoreCategoryFilter>("all");
  let storeSearch = $state("");
  let installedFilter = $state<InstalledFilter>("all");

  // Busy states
  let installingPluginId = $state<string | null>(null);
  let busyWifiMode = $state<WifiOptimizeMode | null>(null);
  let busyCacheRepair = $state(false);
  let busyDeckyAction = $state<DeckyServiceAction | null>(null);
  let busyCef = $state(false);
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

  const STORE_CATEGORIES: { id: StoreCategoryFilter; label: string }[] = [
    { id: "all", label: "全部" },
    { id: "framegen", label: "插帧与超分" },
    { id: "appearance", label: "美化与信息" },
    { id: "performance", label: "性能与存储" },
    { id: "utility", label: "实用工具" },
  ];

  function categoryLabel(cat: string): string {
    switch (cat) {
      case "framegen":
        return "插帧与超分";
      case "appearance":
        return "美化与信息";
      case "performance":
        return "性能与存储";
      case "utility":
        return "实用工具";
      default:
        return cat;
    }
  }

  function formatVer(ver: string | null | undefined): string {
    const trimmed = ver?.trim() ?? "";
    if (!trimmed) return "";
    return trimmed.startsWith("v") || trimmed.startsWith("V") ? trimmed : `v${trimmed}`;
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
      if (showSuccessToast) {
        toast.ok(`插件商店已刷新（${catalog.selected_label} · 共 ${catalog.plugins.length} 款精选插件）`);
      }
    } catch (e) {
      toast.error(`加载插件商店失败：${String(e)}`);
    } finally {
      loadingCatalog = false;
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
          toast.info(`已完成 6 项体检：发现 ${issues} 项可优化项`);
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
    runDiagnostics(false);
  });

  function switchSubTab(next: GameModeSubTab) {
    subTab = next;
    if (next === "login_fix" && !diagLoadedOnce && !loadingDiag) {
      runDiagnostics(false);
    }
  }

  function jumpToStoreCategory(cat: StoreCategoryFilter) {
    storeCategory = cat;
    storeSearch = "";
    subTab = "store";
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    if (showZipModal && !importingZip) {
      showZipModal = false;
    } else if (uninstallTarget && !uninstalling) {
      uninstallTarget = null;
    }
  }

  async function copyLaunchOption(key: string, value: string, label: string) {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(value);
      } else {
        const el = document.createElement("textarea");
        el.value = value;
        el.style.position = "fixed";
        el.style.opacity = "0";
        document.body.appendChild(el);
        el.select();
        document.execCommand("copy");
        document.body.removeChild(el);
      }
      copiedKey = key;
      toast.ok(`已复制 ${label} 启动项：${value}`);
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
    if (installingPluginId) return;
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
      });
      toast.ok(
        res.message ||
          `已安装 ${res.plugin_name}${formatVer(res.version) ? ` ${formatVer(res.version)}` : ""}${res.restarted_decky ? "，已自动重启 Decky Loader" : ""}`,
      );
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false)]);
    } catch (e) {
      toast.error(`安装 ${plugin.zh_name} 失败：${String(e)}`);
    } finally {
      installingPluginId = null;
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
      const res = await installLocalPluginZip({ zipPath: trimmed });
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
      await Promise.all([refreshDeckyEnv(true), runDiagnostics(false)]);
    } catch (e) {
      toast.error(`切换 Decky 服务失败：${String(e)}`);
    } finally {
      busyDeckyAction = null;
    }
  }

  async function handleToggleCef() {
    if (busyCef || !deckyEnv) return;
    busyCef = true;
    const next = !deckyEnv.cef_enabled;
    try {
      const enabled = await toggleCefDebugging({ enable: next });
      deckyEnv = { ...deckyEnv, cef_enabled: enabled };
      toast.ok(enabled ? "已开启 Steam CEF 远程调试（Decky 注入必需）" : "已关闭 Steam CEF 远程调试");
      if (diagLoadedOnce) {
        await runDiagnostics(false);
      }
    } catch (e) {
      toast.error(`切换 CEF 调试开关失败：${String(e)}`);
    } finally {
      busyCef = false;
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
    if (togglingPluginDir) return;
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
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false)]);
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
    if (!uninstallTarget || uninstalling) return;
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
      await Promise.all([refreshDeckyEnv(true), refreshCatalog(false)]);
    } catch (e) {
      toast.error(`卸载「${target.name}」失败：${String(e)}`);
    } finally {
      uninstalling = false;
    }
  }

  // ==================== Derived Computed Values ====================

  let filteredStorePlugins = $derived.by(() => {
    const list = catalog?.plugins ?? [];
    const q = storeSearch.trim().toLowerCase();
    return list.filter((p) => {
      if (storeCategory !== "all" && p.category !== storeCategory) return false;
      if (!q) return true;
      return (
        p.zh_name.toLowerCase().includes(q) ||
        p.name.toLowerCase().includes(q) ||
        p.summary.toLowerCase().includes(q) ||
        p.author.toLowerCase().includes(q)
      );
    });
  });

  let categoryCounts = $derived.by(() => {
    const counts: Record<StoreCategoryFilter, number> = {
      all: 0,
      framegen: 0,
      appearance: 0,
      performance: 0,
      utility: 0,
    };
    for (const p of catalog?.plugins ?? []) {
      counts.all += 1;
      if (p.category === "framegen") counts.framegen += 1;
      else if (p.category === "appearance") counts.appearance += 1;
      else if (p.category === "performance") counts.performance += 1;
      else if (p.category === "utility") counts.utility += 1;
    }
    return counts;
  });

  let diagIssueCount = $derived.by(() => {
    if (!diagnostics) return 0;
    return diagnostics.checks.filter((c) => c.status !== "ok").length;
  });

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

  let filteredInstalledPlugins = $derived.by(() => {
    if (installedFilter === "enabled") return installedPlugins.filter((p) => p.enabled);
    if (installedFilter === "disabled") return installedPlugins.filter((p) => !p.enabled);
    return installedPlugins;
  });

  let framegenCatalogItem = $derived(
    catalog?.plugins.find((p) => p.id === "decky-framegen") ?? null,
  );
  let lsfgCatalogItem = $derived(
    catalog?.plugins.find((p) => p.id === "decky-lsfg-vk") ?? null,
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
  <!-- Header & 3-Tab Switcher -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0">
      <div class="flex items-center gap-2">
        <h1 class="text-lg font-semibold tracking-tight text-ink">游戏模式与插件中心</h1>
        {#if deckyEnv}
          <span
            class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium border {deckyEnv.service_active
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
      </div>
      <p class="text-xs text-ink-muted mt-0.5">
        国内双源精选 Decky 开源插件、直连 Wi-Fi 卡登录无损急救、以及 OptiScaler / 小黄鸭插帧助手
      </p>
    </div>

    <!-- Crisp ld-seg 3-Tab Switcher -->
    <div class="ld-seg inline-flex flex-wrap items-center gap-1 shrink-0" role="tablist" aria-label="游戏模式功能切换">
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
        aria-selected={subTab === "login_fix"}
        onclick={() => switchSubTab("login_fix")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'login_fix'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Wrench class="h-3.5 w-3.5 {subTab === 'login_fix' ? 'text-accent' : ''}" />
        <span>卡登录急救</span>
        {#if diagIssueCount > 0}
          <span class="rounded-full bg-amber-500/20 px-1.5 py-0.2 font-mono text-[10px] font-semibold text-warn tabular-nums">
            {diagIssueCount}
          </span>
        {/if}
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
        <span>已装管理与插帧助手</span>
        <span class="rounded-full bg-panel-alt px-1.5 py-0.2 font-mono text-[10px] text-ink-muted tabular-nums">
          {installedPlugins.length}
        </span>
      </button>
    </div>
  </div>

  <!-- ==================== SUB-TAB 1: 热门插件商店 ==================== -->
  {#if subTab === "store"}
    <div class="space-y-3.5 min-w-0">
      <!-- Top Status Strip -->
      <section class="ld-glass-card px-4 py-3 flex flex-wrap items-center justify-between gap-2.5">
        <div class="flex flex-wrap items-center gap-2 text-xs min-w-0">
          <span
            class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] font-medium border {deckyEnv?.service_active
              ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
              : 'bg-amber-500/12 border-amber-500/25 text-warn'}"
          >
            <Plug class="h-3.5 w-3.5 shrink-0" />
            {deckyEnv?.decky_installed
              ? deckyEnv.service_active
                ? "Decky Loader · 已运行"
                : "Decky Loader · 未运行"
              : "Decky Loader · 未检测"}
          </span>

          {#if catalog}
            <span class="inline-flex items-center gap-1.5 rounded-lg bg-accent-soft border border-accent/25 px-2.5 py-1 font-mono text-[11px] font-medium text-accent">
              <Globe class="h-3.5 w-3.5 shrink-0" />
              {#if catalog.selected_source === "gitcode"}
                已择优：{catalog.selected_label} {catalog.gitcode_latency_ms} ms
              {:else if catalog.selected_source === "github"}
                已择优：{catalog.selected_label} {catalog.github_latency_ms} ms
              {:else}
                {catalog.selected_label}
              {/if}
            </span>

            <span class="text-[11px] font-mono text-ink-subtle hidden sm:inline">
              GitCode {catalog.gitcode_ok ? `${catalog.gitcode_latency_ms} ms` : "不可达"} · GitHub {catalog.github_ok ? `${catalog.github_latency_ms} ms` : "不可达"}
            </span>
          {:else}
            <span class="text-[11px] text-ink-muted">正在双源测速拉取精选插件目录...</span>
          {/if}
        </div>

        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            onclick={() => (showZipModal = true)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
          >
            <FolderUp class="h-3.5 w-3.5 text-accent" />
            导入本地 .zip
          </button>
          <button
            type="button"
            disabled={loadingCatalog}
            onclick={() => refreshCatalog(true)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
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

      <!-- Category Pills + Search Bar -->
      <div class="flex flex-wrap items-center justify-between gap-2.5">
        <div class="ld-seg flex flex-wrap items-center gap-1">
          {#each STORE_CATEGORIES as cat}
            <button
              type="button"
              onclick={() => (storeCategory = cat.id)}
              class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer {storeCategory === cat.id
                ? 'ld-seg-active text-ink'
                : 'text-ink-muted hover:text-ink'}"
            >
              <span>{cat.label}</span>
              <span class="font-mono text-[10px] opacity-70 tabular-nums">
                {categoryCounts[cat.id]}
              </span>
            </button>
          {/each}
        </div>

        <div class="relative w-full sm:w-60">
          <Search class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
          <input
            type="text"
            bind:value={storeSearch}
            placeholder="搜索插件名称或功能..."
            aria-label="搜索插件"
            class="w-full rounded-xl border border-border bg-panel-alt pl-8 pr-7 py-1.5 text-xs text-ink outline-none focus:border-accent"
          />
          {#if storeSearch}
            <button
              type="button"
              aria-label="清除搜索"
              onclick={() => (storeSearch = "")}
              class="absolute right-2 top-1/2 -translate-y-1/2 text-ink-subtle hover:text-ink cursor-pointer"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>
      </div>

      <!-- Plugin Cards Grid -->
      {#if loadingCatalog && !catalog}
        <div class="ld-glass-card p-10 text-center text-xs text-ink-muted">
          正在从 GitCode / GitHub 双源拉取精选 Decky 插件目录...
        </div>
      {:else if filteredStorePlugins.length === 0}
        <div class="ld-glass-card p-10 text-center space-y-2">
          <div class="text-xs text-ink-muted">没有找到匹配「{storeSearch}」的插件</div>
          <div class="text-[11px] text-ink-subtle">
            未收录在精选列表中的社区插件（如 SimpleDeckyTDP / MAKO）可直接通过右上角「导入本地 .zip」安全安装
          </div>
        </div>
      {:else}
        <div class="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3.5">
          {#each filteredStorePlugins as plugin (plugin.id)}
            {@const isInstalling = installingPluginId === plugin.id}
            <article class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
              <div class="space-y-2.5 min-w-0">
                <!-- Title & English Name -->
                <div class="flex items-start justify-between gap-2 min-w-0">
                  <div class="min-w-0 flex-1">
                    <h3 class="text-sm font-semibold text-ink truncate" title={plugin.zh_name}>
                      {plugin.zh_name}
                    </h3>
                    <div class="flex items-center gap-1.5 mt-0.5 min-w-0">
                      <span class="font-mono text-[11px] text-ink-subtle truncate">
                        {plugin.name}
                      </span>
                      {#if formatVer(plugin.version)}
                        <span class="text-ink-subtle">·</span>
                        <span class="font-mono text-[10px] text-ink-subtle shrink-0">
                          {formatVer(plugin.version)}
                        </span>
                      {/if}
                    </div>
                  </div>
                  <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted shrink-0">
                    {plugin.license}
                  </span>
                </div>

                <!-- Category + Root Badges -->
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="rounded-md bg-accent-soft px-2 py-0.5 text-[10px] font-medium text-accent">
                    {categoryLabel(plugin.category)}
                  </span>
                  {#if plugin.requires_root}
                    <span
                      class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/30 px-2 py-0.5 text-[10px] font-medium text-warn"
                      title="该插件在 Decky manifest 中声明了 root 权限标识"
                    >
                      <ShieldAlert class="h-3 w-3 shrink-0" />
                      需 root 权限
                    </span>
                  {/if}
                  {#if plugin.size_bytes > 0}
                    <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
                      {formatBytes(plugin.size_bytes)}
                    </span>
                  {/if}
                </div>

                <!-- Summary -->
                <p class="text-xs text-ink-muted leading-relaxed">
                  {plugin.summary}
                </p>
              </div>

              <!-- Footer Status & Action -->
              <div class="pt-2.5 border-t border-border flex items-center justify-between gap-2">
                <div class="min-w-0 text-[11px] truncate">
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
                      disabled={Boolean(installingPluginId)}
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
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-medium text-ink-muted hover:text-ink cursor-pointer"
                    >
                      前往管理
                    </button>
                  {:else}
                    <button
                      type="button"
                      disabled={Boolean(installingPluginId)}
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

  <!-- ==================== SUB-TAB 2: 卡登录急救 ==================== -->
  {:else if subTab === "login_fix"}
    <div class="space-y-4 min-w-0">
      <!-- Top 4 One-Click Lossless Repair Action Cards -->
      <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
        <!-- Action 1: Direct Wi-Fi Optimization -->
        <section class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-1.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="h-7 w-7 rounded-lg bg-accent-soft text-accent flex items-center justify-center shrink-0">
                  <Wifi class="h-4 w-4" />
                </span>
                <h2 class="text-sm font-semibold text-ink truncate">1. 直连 Wi-Fi 专项优化</h2>
              </div>
              {#if diagnostics?.active_wifi_name}
                <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-[10px] text-ink-muted truncate max-w-[180px]">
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
                <h2 class="text-sm font-semibold text-ink truncate">2. 清理 Steam 登录与更新缓存</h2>
              </div>
              <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.5 text-[10px] font-semibold text-ok shrink-0">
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
              <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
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
                <h2 class="text-sm font-semibold text-ink truncate">3. 临时暂停 / 重启 Decky 服务</h2>
              </div>
              <span
                class="rounded-md px-2 py-0.5 text-[10px] font-medium border {diagnostics?.decky_service_active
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
                <h2 class="text-sm font-semibold text-ink truncate">4. 卡登录 6 项深度体检</h2>
              </div>
              {#if diagnostics}
                <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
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
                class="text-[11px] font-medium {diagIssueCount === 0 ? 'text-ok' : 'text-warn'}"
              >
                {diagIssueCount === 0
                  ? "6 / 6 项全部正常"
                  : `${diagnostics.checks.length - diagIssueCount} 项正常 · ${diagIssueCount} 项待优化`}
              </span>
            {/if}
          </div>
        </section>
      </div>

      <!-- Steam Endpoint Connectivity Comparison Strip -->
      <section class="ld-glass-card p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <Globe class="h-4 w-4 text-accent shrink-0" />
            <h2 class="text-sm font-semibold text-ink">Steam 节点连通性实测（IPv4 vs 默认网络栈）</h2>
          </div>

          {#if endpointComparison.ipv6DragDetected}
            <span class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/30 px-2.5 py-0.5 text-[11px] font-medium text-warn">
              <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
              默认栈显著慢于 IPv4，建议关闭 Wi-Fi IPv6
            </span>
          {:else if diagnostics}
            <span class="inline-flex items-center gap-1 rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2.5 py-0.5 text-[11px] font-medium text-ok">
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
                    <div class="font-mono text-[10px] text-ink-subtle truncate">{ep.host}</div>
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

                <div class="flex items-center justify-between gap-2 text-[10px]">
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
          <h2 class="text-sm font-semibold text-ink">6 项卡登录根因体检明细</h2>
          <span class="text-[11px] text-ink-subtle">绿=正常 · 橙=建议优化 · 红=异常阻断</span>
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
                    <h3 class="text-xs font-semibold text-ink truncate">{check.title}</h3>
                  </div>

                  <span
                    class="rounded-md px-1.5 py-0.5 text-[10px] font-medium shrink-0 {check.status === 'ok'
                      ? 'bg-emerald-500/12 text-ok'
                      : check.status === 'warn'
                        ? 'bg-amber-500/12 text-warn'
                        : 'bg-red-500/12 text-danger'}"
                  >
                    {checkBadgeLabel(check.status)}
                  </span>
                </div>

                <div class="text-xs font-medium text-ink leading-snug">{check.summary}</div>
                <p class="text-[11px] text-ink-muted leading-relaxed">{check.detail}</p>
              </div>
            {/each}
          </div>
        {/if}
      </section>
    </div>

  <!-- ==================== SUB-TAB 3: 已装管理与插帧助手 ==================== -->
  {:else}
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
                  class="rounded-md px-2 py-0.5 text-[10px] font-medium border {deckyEnv?.service_active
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
                  <span class="rounded-md bg-red-500/12 border border-red-500/30 px-2 py-0.5 text-[10px] font-medium text-danger">
                    8080 端口冲突：{deckyEnv.port_8080_conflict}
                  </span>
                {/if}
              </div>
              <div class="font-mono text-[11px] text-ink-subtle truncate mt-0.5">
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
                disabled={busyCef || !deckyEnv}
                onclick={handleToggleCef}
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

      <!-- Two FrameGen Helper Bento Cards -->
      <div class="grid grid-cols-1 lg:grid-cols-2 gap-3.5">
        <!-- Route 1: OptiScaler / Decky-Framegen -->
        <section class="ld-glass-card p-4 flex flex-col justify-between gap-3.5 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="h-7 w-7 rounded-lg bg-accent-soft text-accent flex items-center justify-center shrink-0">
                  <Sparkles class="h-4 w-4" />
                </span>
                <div class="min-w-0">
                  <h3 class="text-sm font-semibold text-ink truncate">
                    路线 1：OptiScaler / Decky-Framegen
                  </h3>
                </div>
              </div>
              <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.5 text-[10px] font-semibold text-ok shrink-0">
                免购软件 · 开源免费
              </span>
            </div>

            <p class="text-xs text-ink-muted leading-relaxed">
              适合支持 DLSS 的 DX12 游戏，通过 OptiScaler 将游戏内 DLSS 选项直接转换为 <strong class="text-ink">FSR 3/4 与 XeSS 插帧及超分</strong>，无需额外购买付费软件。
            </p>

            <!-- Detection Status -->
            <div class="ld-sub-tile p-3 flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 text-xs">
                {#if deckyEnv?.framegen.decky_framegen_installed}
                  <CheckCircle2 class="h-4 w-4 text-ok shrink-0" />
                  <span class="font-medium text-ink">Decky-Framegen 已安装并启用</span>
                {:else}
                  <AlertTriangle class="h-4 w-4 text-warn shrink-0" />
                  <span class="font-medium text-ink">尚未安装 Decky-Framegen 插件</span>
                {/if}
              </div>

              {#if framegenCatalogItem?.update_available}
                <button
                  type="button"
                  disabled={Boolean(installingPluginId)}
                  onclick={() => framegenCatalogItem && handleInstallCatalogPlugin(framegenCatalogItem)}
                  class="ld-btn-pri rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-55"
                >
                  {formatVer(framegenCatalogItem.version)
                    ? `更新至 ${formatVer(framegenCatalogItem.version)}`
                    : "一键更新"}
                </button>
              {:else if !deckyEnv?.framegen.decky_framegen_installed}
                <button
                  type="button"
                  onclick={() => jumpToStoreCategory("framegen")}
                  class="ld-btn-pri rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
                >
                  去商店一键安装
                </button>
              {/if}
            </div>
          </div>

          <!-- Launch Option Copy Strip -->
          <div class="space-y-1.5">
            <div class="text-[11px] text-ink-muted">Steam 游戏属性 → 启动选项：</div>
            <div class="ld-sub-tile px-3 py-2 flex items-center justify-between gap-2 min-w-0">
              <code class="font-mono text-xs font-semibold text-accent truncate">
                {deckyEnv?.framegen.launch_option_framegen ?? "~/fgmod/fgmod %command%"}
              </code>
              <button
                type="button"
                onclick={() =>
                  copyLaunchOption(
                    "framegen",
                    deckyEnv?.framegen.launch_option_framegen ?? "~/fgmod/fgmod %command%",
                    "OptiScaler / Decky-Framegen",
                  )}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium shrink-0 cursor-pointer"
              >
                {#if copiedKey === "framegen"}
                  <Check class="h-3.5 w-3.5 text-ok" />
                  <span class="text-ok">已复制</span>
                {:else}
                  <Copy class="h-3.5 w-3.5" />
                  <span>复制启动项</span>
                {/if}
              </button>
            </div>
          </div>
        </section>

        <!-- Route 2: Lossless Scaling LSFG-VK -->
        <section class="ld-glass-card p-4 flex flex-col justify-between gap-3.5 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="h-7 w-7 rounded-lg bg-amber-500/15 text-warn flex items-center justify-center shrink-0">
                  <Gamepad2 class="h-4 w-4" />
                </span>
                <div class="min-w-0">
                  <h3 class="text-sm font-semibold text-ink truncate">
                    路线 2：小黄鸭 LSFG-VK (Lossless Scaling)
                  </h3>
                </div>
              </div>
              <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 text-[10px] font-medium text-ink-muted shrink-0">
                仅用本机正版
              </span>
            </div>

            <!-- 4-Item Detection Grid -->
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <div class="ld-sub-tile px-2.5 py-2 flex items-center justify-between gap-2 min-w-0">
                <span class="text-[11px] text-ink-muted truncate">正版 Steam (993090) & DLL</span>
                <span
                  class="text-[11px] font-semibold shrink-0 {deckyEnv?.framegen.lossless_scaling_installed && deckyEnv?.framegen.lossless_dll_found
                    ? 'text-ok'
                    : 'text-warn'}"
                >
                  {deckyEnv?.framegen.lossless_scaling_installed && deckyEnv?.framegen.lossless_dll_found
                    ? "已检测到"
                    : "未检测到"}
                </span>
              </div>

              <div class="ld-sub-tile px-2.5 py-2 flex items-center justify-between gap-2 min-w-0">
                <span class="text-[11px] text-ink-muted truncate">lsfg-vk Vulkan 隐式层</span>
                <span
                  class="text-[11px] font-semibold shrink-0 {deckyEnv?.framegen.lsfg_vk_layer_found
                    ? 'text-ok'
                    : 'text-warn'}"
                >
                  {deckyEnv?.framegen.lsfg_vk_layer_found ? "已就绪" : "未部署"}
                </span>
              </div>

              <div class="ld-sub-tile px-2.5 py-2 flex items-center justify-between gap-2 min-w-0">
                <span class="text-[11px] text-ink-muted truncate">配置 & ~/lsfg 启动包装</span>
                <span
                  class="text-[11px] font-semibold shrink-0 {deckyEnv?.framegen.lsfg_wrapper_found && deckyEnv?.framegen.lsfg_vk_config_found
                    ? 'text-ok'
                    : 'text-warn'}"
                >
                  {deckyEnv?.framegen.lsfg_wrapper_found && deckyEnv?.framegen.lsfg_vk_config_found
                    ? "已就绪"
                    : "待配置"}
                </span>
              </div>

              <div class="ld-sub-tile px-2.5 py-2 flex items-center justify-between gap-2 min-w-0">
                <span class="text-[11px] text-ink-muted truncate">decky-lsfg-vk 面板插件</span>
                {#if deckyEnv?.framegen.decky_lsfg_vk_installed}
                  <span class="text-[11px] font-semibold text-ok shrink-0">已安装</span>
                {:else}
                  <button
                    type="button"
                    onclick={() =>
                      lsfgCatalogItem
                        ? handleInstallCatalogPlugin(lsfgCatalogItem)
                        : jumpToStoreCategory("framegen")}
                    disabled={Boolean(installingPluginId)}
                    class="text-[11px] font-semibold text-accent hover:underline cursor-pointer shrink-0 disabled:opacity-50"
                  >
                    {installingPluginId === "decky-lsfg-vk" ? "安装中..." : "一键安装"}
                  </button>
                {/if}
              </div>
            </div>

            <p class="text-[11px] text-ink-subtle leading-snug">
              合规提示：仅自动检测本机 Steam 正版 Lossless Scaling (<code class="font-mono">AppID 993090</code>) 的 <code class="font-mono">Lossless.dll</code>，LinDeck 绝不附带或分发闭源盗版文件。
            </p>
          </div>

          <!-- Launch Option Copy Strip -->
          <div class="space-y-1.5">
            <div class="text-[11px] text-ink-muted">Steam 游戏属性 → 启动选项：</div>
            <div class="ld-sub-tile px-3 py-2 flex items-center justify-between gap-2 min-w-0">
              <code class="font-mono text-xs font-semibold text-accent truncate">
                {deckyEnv?.framegen.launch_option_lsfg ?? "~/lsfg %command%"}
              </code>
              <button
                type="button"
                onclick={() =>
                  copyLaunchOption(
                    "lsfg",
                    deckyEnv?.framegen.launch_option_lsfg ?? "~/lsfg %command%",
                    "小黄鸭 LSFG-VK",
                  )}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium shrink-0 cursor-pointer"
              >
                {#if copiedKey === "lsfg"}
                  <Check class="h-3.5 w-3.5 text-ok" />
                  <span class="text-ok">已复制</span>
                {:else}
                  <Copy class="h-3.5 w-3.5" />
                  <span>复制启动项</span>
                {/if}
              </button>
            </div>
          </div>
        </section>
      </div>

      <!-- Installed & Disabled Plugins Management List -->
      <section class="ld-glass-card overflow-hidden">
        <div class="px-4 py-3 border-b border-border flex flex-wrap items-center justify-between gap-2.5">
          <div class="flex items-center gap-2 min-w-0">
            <Package class="h-4 w-4 text-accent shrink-0" />
            <h2 class="text-sm font-semibold text-ink">已安装 / 已停用插件管理</h2>
            <span class="font-mono text-[11px] text-ink-subtle tabular-nums">
              已启用 {enabledPluginCount} · 已停用 {disabledPluginCount}
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <div class="ld-seg inline-flex items-center gap-1">
              {#each [
                { id: "all", label: "全部" },
                { id: "enabled", label: "已启用" },
                { id: "disabled", label: "已停用" },
              ] as opt}
                <button
                  type="button"
                  onclick={() => (installedFilter = opt.id as InstalledFilter)}
                  class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer {installedFilter === opt.id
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
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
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
            {#each filteredInstalledPlugins as plugin (plugin.dir_name)}
              {@const busyToggle = togglingPluginDir === plugin.dir_name}
              <div class="px-4 py-3 flex flex-wrap items-center justify-between gap-3 hover:bg-panel-alt/40 transition-colors">
                <div class="min-w-0 flex-1 space-y-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="text-xs font-semibold text-ink">{plugin.name}</span>
                    {#if formatVer(plugin.version)}
                      <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                        {formatVer(plugin.version)}
                      </span>
                    {/if}
                    <span
                      class="rounded-md px-1.5 py-0.5 text-[10px] font-medium {plugin.enabled
                        ? 'bg-emerald-500/12 text-ok'
                        : 'bg-panel-alt text-ink-subtle'}"
                    >
                      {plugin.enabled ? "已启用" : "已停用（保留配置）"}
                    </span>
                    {#if plugin.requires_root}
                      <span class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/30 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                        <ShieldAlert class="h-3 w-3 shrink-0" />
                        root
                      </span>
                    {/if}
                  </div>

                  {#if plugin.description}
                    <div class="text-[11px] text-ink-muted line-clamp-1">{plugin.description}</div>
                  {/if}

                  <div class="flex flex-wrap items-center gap-x-3 gap-y-0.5 font-mono text-[10px] text-ink-subtle tabular-nums">
                    <span>目录：{plugin.dir_name}</span>
                    <span>作者：{plugin.author || "未知"}</span>
                    <span>体积：{formatBytes(plugin.size_bytes)}</span>
                    <span>配置：{formatBytes(plugin.settings_bytes)}</span>
                  </div>
                </div>

                <!-- Right Controls: Lossless Toggle + Uninstall -->
                <div class="flex items-center gap-3 shrink-0">
                  <div class="flex items-center gap-2">
                    <span class="text-[11px] text-ink-muted">
                      {busyToggle ? "切换中..." : plugin.enabled ? "启用" : "停用"}
                    </span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={plugin.enabled}
                      aria-label="无损启用或停用插件 {plugin.name}"
                      disabled={Boolean(togglingPluginDir)}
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
                    aria-label="卸载插件 {plugin.name}"
                    onclick={() => openUninstallModal(plugin)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-danger hover:border-danger/45 cursor-pointer"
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
  {/if}
</div>

<!-- ==================== Local .zip Import Modal ==================== -->
{#if showZipModal}
  <div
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
              支持安装任何未在商店镜像的第三方开源插件（如 <strong class="text-ink">SimpleDeckyTDP</strong>、<strong class="text-ink">MAKO</strong> 等）。导入前会自动在用户态完成 Zip-Slip 路径防逃逸审查与 <code class="font-mono">plugin.json</code> 校验。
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

      <div class="space-y-2">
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
          <span class="text-[11px] text-ink-subtle">快捷示例：</span>
          {#each [
            "~/Downloads/SimpleDeckyTDP.zip",
            "~/Downloads/MAKO.zip",
          ] as sample}
            <button
              type="button"
              onclick={() => (localZipPath = sample)}
              class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-[10px] text-ink-muted hover:text-ink hover:border-border-strong cursor-pointer"
            >
              {sample}
            </button>
          {/each}
        </div>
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
          disabled={importingZip || !localZipPath.trim()}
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
          <div class="text-[11px] text-ink-muted mt-0.5">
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
