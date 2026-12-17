<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import EpicDeckBadge from "./EpicDeckBadge.svelte";
  import {
    AlertTriangle,
    AppWindow,
    CheckCircle2,
    ChevronLeft,
    ChevronRight,
    Cloud,
    Copy,
    Cpu,
    Download,
    ExternalLink,
    FolderOpen,
    Gamepad2,
    HardDrive,
    Image,
    KeyRound,
    LogIn,
    LogOut,
    PauseCircle,
    Play,
    Plus,
    RefreshCw,
    Search,
    ShieldCheck,
    Sparkles,
    Trash2,
    Wrench,
    X,
  } from "lucide-svelte";
  import {
    cancelEpicGameTask,
    cancelEpicRuntimeInstall,
    clearRecentEpicCovers,
    streamEpicCards,
    getEpicAutoLoginStatus,
    getEpicGameTaskProgress,
    getEpicRuntimeInstallProgress,
    importExistingEpicSession,
    inspectEpicGameSize,
    inspectEpicHub,
    launchEpicGameViaSteam,
    loginEpicWithCode,
    logoutEpicAccount,
    openEpicFolder,
    openEpicLoginInBrowser,
    openEpicLoginWindow,
    pickEpicInstallDir,
    refreshEpicLibrary,
    removeEpicGameFromSteam,
    repairEpicRuntime,
    startEpicGameInstall,
    startEpicGameMaintenance,
    startEpicRuntimeInstall,
    syncAllInstalledEpicToSteam,
    syncEpicGameSaves,
    syncEpicGameToSteam,
    uninstallEpicGame,
    updateEpicSettings,
    type EpicAutoLoginStatus,
    type EpicDeckRating,
    type EpicGameEntry,
    type EpicGameSizeInfo,
    type EpicGameTaskProgress,
    type EpicHubOverview,
    type EpicRuntimeInstallProgress,
  } from "../epic_api";
  import { formatBytes } from "../format";
  import { portal } from "../portal";
  import { toast } from "../toast.svelte";

  interface Props {
    selectedAccountId: string;
    initialOverview: EpicHubOverview | null;
    onInspected: (data: EpicHubOverview) => void;
    onMutated?: () => void;
  }

  let { selectedAccountId, initialOverview, onInspected, onMutated }: Props = $props();

  type FilterTab = "all" | "installed" | "in_steam" | "updates" | "not_installed";
  type SortMode = "installed_first" | "size_desc" | "title_asc";

  const PAGE_SIZE = 24;

  // Semantic danger/warn secondary button classes (avoid .ld-btn-ghost unlayered color override)
  const BTN_DANGER_SOFT =
    "border border-danger/35 bg-danger/10 text-danger hover:bg-danger/18 hover:border-danger/55 transition-colors";
  const BTN_WARN_SOFT =
    "border border-warn/35 bg-warn/10 text-warn hover:bg-warn/18 hover:border-warn/55 transition-colors";

  // ==================== Core State ====================

  // The tab counter already inspected the library. Paint it while rechecking local state.
  let overview = $state<EpicHubOverview | null>(untrack(() =>
    initialOverview && (!selectedAccountId || initialOverview.active_steam_account_id === selectedAccountId)
      ? { ...initialOverview } : null,
  ));
  let loading = $state<boolean>(true);
  let loadSeq = 0;

  // Runtime installation state
  let runtimeProgress = $state<EpicRuntimeInstallProgress | null>(null);
  let busyRuntime = $state<boolean>(false);
  let busyCancelRuntime = $state<boolean>(false);
  let runtimePollTimer: ReturnType<typeof setInterval> | null = null;

  // Authentication state
  let authCodeInput = $state<string>("");
  let busyLogin = $state<boolean>(false);
  let busyImportSession = $state<boolean>(false);
  let busyLogout = $state<boolean>(false);
  let busyRefreshLibrary = $state<boolean>(false);
  let autoLoginStatus = $state<EpicAutoLoginStatus | null>(null);
  let autoLoginPollTimer: ReturnType<typeof setInterval> | null = null;
  let showManualFallback = $state<boolean>(false);

  // Settings & Steam sync state
  let restartSteamOnSync = $state<boolean>(true);
  let busyBatchSync = $state<boolean>(false);
  let busySyncApp = $state<string | null>(null);
  let busyLaunchApp = $state<string | null>(null);
  let busySaveSyncApp = $state<string | null>(null);
  let busyRemoveSteamApp = $state<string | null>(null);
  let busyPickDir = $state<boolean>(false);
  let expandedMoreApp = $state<string | null>(null);
  let perGameProtonDrafts = $state<Record<string, string>>({});

  // Active download / maintenance task state
  let gameProgress = $state<EpicGameTaskProgress | null>(null);
  let showFinishedBanner = $state<boolean>(false);
  let busyCancelGame = $state<boolean>(false);
  let gamePollTimer: ReturnType<typeof setInterval> | null = null;

  // Library browsing, filtering & cover art cache
  let searchQuery = $state<string>("");
  let filterTab = $state<FilterTab>("all");
  let sortMode = $state<SortMode>("installed_first");
  let currentPage = $state<number>(1);
  const coverMap = new SvelteMap<string, string>();
  const deckMap = new SvelteMap<string, EpicDeckRating>();
  const pendingCovers = new SvelteSet<string>();
  let zhTitleMap = $state<Record<string, string>>({});
  const busyFetchCovers = $derived(pendingCovers.size > 0);
  let showEpicInfoTip = $state<boolean>(false);

  function shortStorageLabel(label: string): string {
    if (label.includes("内置 SSD")) return "内置 SSD";
    if (label.includes("microSD")) return "microSD 卡";
    return label.replace(/\s*\([^)]*\)/g, "").trim();
  }

  function shortProtonLabel(tool: string): string {
    if (tool === "proton_experimental") return "Proton Exp";
    if (tool.toLowerCase().includes("dwproton")) return "DW-Proton";
    return tool.replace(/^GE-Proton/, "GE ").replace(/^proton_/, "Proton ");
  }

  function resolveDisplayTitle(g: EpicGameEntry): string {
    return zhTitleMap[g.app_name] || g.zh_title || g.app_title;
  }

  function hasDistinctZhTitle(g: EpicGameEntry): boolean {
    const zh = zhTitleMap[g.app_name] || g.zh_title;
    return Boolean(zh && zh.trim() && zh.trim() !== g.app_title.trim());
  }

  function normalizeSearchText(raw: string): string {
    return raw.toLowerCase().replace(/[\s\-_:：'’".,!?()（）\[\]·/]+/g, "");
  }

  function isProtonInstalled(toolId: string | null | undefined): boolean {
    if (!toolId) return false;
    return installedProtonTools.some((p) => p.tool_id === toolId);
  }

  function preferredValidProtonForGame(g: EpicGameEntry): string {
    const draft = perGameProtonDrafts[g.app_name];
    if (draft && (installedProtonTools.length === 0 || isProtonInstalled(draft))) {
      return draft;
    }
    if (g.steam_proton_tool && isProtonInstalled(g.steam_proton_tool)) {
      return g.steam_proton_tool;
    }
    return (
      overview?.preferred_proton_tool ||
      overview?.recommended_proton_tool ||
      "proton_experimental"
    );
  }

  // Install modal state
  let installModalGame = $state<EpicGameEntry | null>(null);
  let installSizeInfo = $state<EpicGameSizeInfo | null>(null);
  let installSizeError = $state<string | null>(null);
  let loadingInstallSize = $state<boolean>(false);
  let installSizeReqSeq = 0;
  let installTargetDir = $state<string>("");
  let installWithDlcs = $state<boolean>(false);
  let installAutoAddSteam = $state<boolean>(true);
  let installProtonTool = $state<string>("proton_experimental");
  let installRestartSteam = $state<boolean>(true);
  let busyStartInstall = $state<boolean>(false);

  // Uninstall modal state
  let uninstallModalGame = $state<EpicGameEntry | null>(null);
  let uninstallRemoveSteam = $state<boolean>(true);
  let uninstallRestartSteam = $state<boolean>(true);
  let busyUninstall = $state<boolean>(false);

  // ==================== Derived Data ====================

  let installedProtonTools = $derived(
    (overview?.proton_tools ?? []).filter((p) => p.installed),
  );

  let updatableCount = $derived(
    (overview?.games ?? []).filter((g) => g.installed && g.update_available).length,
  );

  let notInstalledCount = $derived(
    (overview?.games ?? []).filter((g) => !g.installed).length,
  );

  let unsyncedInstalledCount = $derived(
    (overview?.games ?? []).filter((g) => g.installed && !g.in_steam).length,
  );

  let filteredGames = $derived.by(() => {
    const games = overview?.games ?? [];
    const q = searchQuery.trim().toLowerCase();
    const qNorm = normalizeSearchText(q);
    const list = games.filter((g) => {
      if (filterTab === "installed" && !g.installed) return false;
      if (filterTab === "in_steam" && !g.in_steam) return false;
      if (filterTab === "updates" && !(g.installed && g.update_available)) return false;
      if (filterTab === "not_installed" && g.installed) return false;
      if (!q) return true;
      const zh = resolveDisplayTitle(g).toLowerCase();
      const titleLower = g.app_title.toLowerCase();
      return (
        zh.includes(q) ||
        titleLower.includes(q) ||
        g.developer.toLowerCase().includes(q) ||
        g.app_name.toLowerCase().includes(q) ||
        (qNorm.length > 0 &&
          (normalizeSearchText(zh).includes(qNorm) ||
            normalizeSearchText(titleLower).includes(qNorm)))
      );
    });
    if (sortMode === "size_desc") {
      return [...list].sort((a, b) => {
        if (b.install_size_bytes !== a.install_size_bytes) {
          return b.install_size_bytes - a.install_size_bytes;
        }
        if (a.installed !== b.installed) return a.installed ? -1 : 1;
        return (a.zh_title || a.app_title)
          .toLowerCase()
          .localeCompare((b.zh_title || b.app_title).toLowerCase(), "zh-CN");
      });
    }
    if (sortMode === "title_asc") {
      return [...list].sort((a, b) =>
        (a.zh_title || a.app_title)
          .toLowerCase()
          .localeCompare((b.zh_title || b.app_title).toLowerCase(), "zh-CN"),
      );
    }
    return list;
  });

  let totalPages = $derived(Math.max(1, Math.ceil(filteredGames.length / PAGE_SIZE)));

  let pagedGames = $derived.by(() => {
    const safePage = Math.min(currentPage, totalPages);
    const start = (safePage - 1) * PAGE_SIZE;
    return filteredGames.slice(start, start + PAGE_SIZE);
  });

  // Reset page & collapse open management drawer when filter/search/sort changes
  $effect(() => {
    const _deps = [searchQuery, filterTab, sortMode];
    void _deps;
    currentPage = 1;
    expandedMoreApp = null;
  });

  $effect(() => {
    const _page = currentPage;
    void _page;
    expandedMoreApp = null;
  });

  // Re-inspect when Steam account changes in parent GamesView
  $effect(() => {
    const _acc = selectedAccountId;
    void _acc;
    refreshOverview(false);
  });

  // Keep sort order stable while translations stream in. React only to a
  // different page, account, or library snapshot.
  const cardPage = $derived(
    overview?.account.logged_in && overview.runtime_installed && pagedGames.length
      ? JSON.stringify([
          overview.account.account_id ?? overview.account.display_name,
          overview.library_cached_at,
          pagedGames.map((g) => g.app_name).sort(),
        ])
      : "",
  );
  let stopCards: (() => void) | undefined;
  let cardTimer: ReturnType<typeof setTimeout> | undefined;

  function loadCards(names: string[], force: boolean) {
    clearTimeout(cardTimer);
    stopCards?.();
    const visible = new Set(names);
    for (const app of coverMap.keys()) {
      if (!visible.has(app)) coverMap.delete(app);
    }
    pendingCovers.clear();
    for (const app of names) pendingCovers.add(app);
    stopCards = streamEpicCards(names, force, (event) => {
      const app = event.app_name;
      if (event.kind === "cover") {
        if (event.data_url) coverMap.set(app, event.data_url);
        pendingCovers.delete(app);
        if (force && !pendingCovers.size) {
          toast.info(`本页已有 ${coverMap.size}/${names.length} 张封面`);
        }
      } else if (event.kind === "title") {
        if (zhTitleMap[app] !== event.zh_title) zhTitleMap[app] = event.zh_title;
      } else {
        deckMap.set(app, event.rating);
      }
    }, () => {
      pendingCovers.clear();
      for (const app of names) {
        if (!deckMap.has(app)) {
          deckMap.set(app, { status: "unavailable", appid: null, name: null, checked_at: "" });
        }
      }
      if (force) toast.warn("暂时无法刷新游戏资料，已保留本地缓存");
    });
  }

  $effect(() => {
    if (!cardPage) return;
    const names = untrack(() => pagedGames.map((g) => g.app_name));
    // A burst of search keystrokes should not create a download batch per character.
    const delay = untrack(() => searchQuery.trim() ? 160 : 0);
    cardTimer = setTimeout(() => loadCards(names, false), delay);
    return () => {
      clearTimeout(cardTimer);
      stopCards?.();
      stopCards = undefined;
      pendingCovers.clear();
    };
  });

  function handleRetryVisibleCovers() {
    if (!busyFetchCovers) loadCards(pagedGames.map((g) => g.app_name), true);
  }

  // ==================== Lifecycle & Polling ====================

  async function refreshOverview(showToast = false) {
    const seq = ++loadSeq;
    loading = true;
    try {
      const data = await inspectEpicHub(selectedAccountId.trim() || null);
      if (seq !== loadSeq) return;
      overview = data;
      onInspected(data);

      // Sync per-game Proton drafts for installed games (replacing missing/uninstalled Proton with default)
      const installedIds = new Set(
        data.proton_tools.filter((p) => p.installed).map((p) => p.tool_id),
      );
      const fallbackProton =
        data.preferred_proton_tool || data.recommended_proton_tool || "proton_experimental";
      const nextDrafts: Record<string, string> = {};
      for (const g of data.games) {
        if (g.installed) {
          const cur = g.steam_proton_tool;
          nextDrafts[g.app_name] =
            cur && (installedIds.size === 0 || installedIds.has(cur)) ? cur : fallbackProton;
        }
      }
      perGameProtonDrafts = nextDrafts;

      if (showToast) {
        toast.ok(
          `Epic 板块状态已更新（库内 ${data.library_total_count} 款 · 已装 ${data.installed_count} 款 · 已入 Steam ${data.in_steam_count} 款）`,
        );
      }
    } catch (e) {
      if (seq !== loadSeq) return;
      toast.error(`读取 Epic 板块状态失败：${String(e)}`);
    } finally {
      if (seq === loadSeq) {
        loading = false;
      }
    }
  }

  function startRuntimePolling() {
    stopRuntimePolling();
    runtimePollTimer = setInterval(async () => {
      try {
        const p = await getEpicRuntimeInstallProgress();
        runtimeProgress = p;
        if (!p.active) {
          stopRuntimePolling();
          busyRuntime = false;
          if (p.stage === "done") {
            toast.ok(p.message || "开源 Epic 引擎 (Legendary) 安装完成");
            await refreshOverview(false);
          } else if (p.stage === "error" && p.error) {
            toast.error(`安装失败：${p.error}`);
          } else if (p.stage === "cancelled") {
            toast.info("已取消 Epic 引擎安装");
          }
        }
      } catch {
        stopRuntimePolling();
        busyRuntime = false;
      }
    }, 550);
  }

  function stopRuntimePolling() {
    if (runtimePollTimer) {
      clearInterval(runtimePollTimer);
      runtimePollTimer = null;
    }
  }

  function startGameTaskPolling() {
    stopGameTaskPolling();
    gamePollTimer = setInterval(async () => {
      try {
        const p = await getEpicGameTaskProgress();
        gameProgress = p;
        if (!p.active) {
          stopGameTaskPolling();
          showFinishedBanner = true;
          if (p.stage === "done") {
            toast.ok(p.message || `《${p.app_title}》任务完成`);
            await refreshOverview(false);
            onMutated?.();
          } else if (p.stage === "error" && p.error) {
            toast.error(p.error);
          } else if (p.stage === "cancelled") {
            toast.info(p.message || "已暂停任务，支持断点续传");
          }
        }
      } catch {
        stopGameTaskPolling();
      }
    }, 650);
  }

  function stopGameTaskPolling() {
    if (gamePollTimer) {
      clearInterval(gamePollTimer);
      gamePollTimer = null;
    }
  }

  function startAutoLoginPolling() {
    stopAutoLoginPolling();
    autoLoginPollTimer = setInterval(async () => {
      try {
        const st = await getEpicAutoLoginStatus();
        autoLoginStatus = st;
        if (st.stage === "success") {
          stopAutoLoginPolling();
          toast.ok(st.message || "Epic 账号自动登录成功！");
          await refreshOverview(false);
          onMutated?.();
        } else if (st.stage === "error") {
          stopAutoLoginPolling();
          toast.error(st.error || st.message || "自动登录失败");
        } else if (st.stage === "closed" || st.stage === "idle") {
          stopAutoLoginPolling();
        }
      } catch {
        stopAutoLoginPolling();
      }
    }, 550);
  }

  function stopAutoLoginPolling() {
    if (autoLoginPollTimer) {
      clearInterval(autoLoginPollTimer);
      autoLoginPollTimer = null;
    }
  }

  onMount(async () => {
    try {
      const [rp, gp, al] = await Promise.all([
        getEpicRuntimeInstallProgress(),
        getEpicGameTaskProgress(),
        getEpicAutoLoginStatus(),
      ]);
      if (rp.active) {
        runtimeProgress = rp;
        busyRuntime = true;
        startRuntimePolling();
      }
      if (gp.active) {
        gameProgress = gp;
        startGameTaskPolling();
      }
      if (al.stage === "waiting" || al.stage === "logging_in") {
        autoLoginStatus = al;
        startAutoLoginPolling();
      }
    } catch {
      // ignore initial progress probe failure
    }
  });

  onDestroy(() => {
    ++loadSeq;
    stopRuntimePolling();
    stopGameTaskPolling();
    stopAutoLoginPolling();
  });

  // ==================== Actions ====================

  async function handleInstallRuntime() {
    if (busyRuntime) return;
    busyRuntime = true;
    try {
      const res = await startEpicRuntimeInstall();
      toast.info(res.message);
      runtimeProgress = await getEpicRuntimeInstallProgress();
      if (runtimeProgress.active) {
        startRuntimePolling();
      } else {
        busyRuntime = false;
        await refreshOverview(false);
      }
    } catch (e) {
      busyRuntime = false;
      toast.error(`启动引擎安装失败：${String(e)}`);
    }
  }

  async function handleRepairRuntime() {
    if (busyRuntime) return;
    busyRuntime = true;
    try {
      const res = await repairEpicRuntime();
      toast.ok(res.message);
      await refreshOverview(false);
    } catch (e) {
      toast.error(`修复引擎失败：${String(e)}`);
    } finally {
      busyRuntime = false;
    }
  }

  async function handleCancelRuntimeInstall() {
    if (busyCancelRuntime) return;
    busyCancelRuntime = true;
    try {
      const res = await cancelEpicRuntimeInstall();
      toast.info(res.message || "已请求取消 Epic 引擎安装");
    } catch (e) {
      toast.error(`取消安装失败：${String(e)}`);
    } finally {
      busyCancelRuntime = false;
    }
  }

  async function handleCancelGameTask() {
    if (busyCancelGame) return;
    busyCancelGame = true;
    try {
      const res = await cancelEpicGameTask();
      toast.info(res.message || "已暂停当前任务，断点数据已保留");
    } catch (e) {
      toast.error(`暂停/取消任务失败：${String(e)}`);
    } finally {
      busyCancelGame = false;
    }
  }

  function handleRetryFailedTask() {
    if (!gameProgress || gameProgress.active) return;
    const target = (overview?.games ?? []).find((g) => g.app_name === gameProgress?.app_name);
    if (!target) {
      toast.warn("未在当前库中找到对应游戏，请先刷新游戏库");
      return;
    }
    if (gameProgress.operation === "update" || gameProgress.operation === "verify") {
      handleMaintenance(target, gameProgress.operation);
    } else {
      openInstallModal(target);
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    if (installModalGame && !busyStartInstall) {
      installModalGame = null;
    } else if (uninstallModalGame && !busyUninstall) {
      uninstallModalGame = null;
    }
  }

  async function handleOpenLoginWindow(forceLogout = false) {
    try {
      const res = await openEpicLoginWindow(forceLogout);
      toast.info(res.message);
      const st = await getEpicAutoLoginStatus();
      autoLoginStatus = st;
      if (st.stage === "waiting" || st.stage === "logging_in") {
        startAutoLoginPolling();
      } else if (st.stage === "success") {
        await refreshOverview(false);
        onMutated?.();
      }
    } catch (e) {
      toast.error(`打开内置登录窗口失败：${String(e)}`);
    }
  }

  async function handleOpenLoginBrowser() {
    try {
      const res = await openEpicLoginInBrowser();
      toast.ok(res.message);
    } catch (e) {
      toast.warn(String(e));
    }
  }

  async function handleCopyLoginUrl() {
    const url = overview?.epic_login_url;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      toast.ok("已复制 Epic 官方登录链接，可在任意浏览器或手机打开");
    } catch {
      toast.warn("复制失败，请手动选中复制");
    }
  }

  async function handleLoginWithCode() {
    if (busyLogin) return;
    if (!authCodeInput.trim()) {
      toast.warn("请先粘贴 Epic 登录页返回的 authorizationCode 或整段 JSON");
      return;
    }
    busyLogin = true;
    try {
      const res = await loginEpicWithCode(authCodeInput);
      authCodeInput = "";
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`登录失败：${String(e)}`);
    } finally {
      busyLogin = false;
    }
  }

  async function handleImportHeroicSession() {
    if (busyImportSession) return;
    busyImportSession = true;
    try {
      const res = await importExistingEpicSession();
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`复用已有会话失败：${String(e)}`);
    } finally {
      busyImportSession = false;
    }
  }

  async function handleLogout() {
    if (busyLogout) return;
    busyLogout = true;
    try {
      const res = await logoutEpicAccount();
      stopCards?.();
      clearRecentEpicCovers();
      coverMap.clear();
      deckMap.clear();
      zhTitleMap = {};
      autoLoginStatus = null;
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`退出账号失败：${String(e)}`);
    } finally {
      busyLogout = false;
    }
  }

  async function handleRefreshLibrary() {
    if (busyRefreshLibrary) return;
    busyRefreshLibrary = true;
    try {
      const res = await refreshEpicLibrary(selectedAccountId.trim() || null, true);
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`刷新游戏库失败：${String(e)}`);
    } finally {
      busyRefreshLibrary = false;
    }
  }

  async function handleSelectStorageDir(dir: string) {
    try {
      await updateEpicSettings({ install_base_dir: dir });
      toast.ok(`已将默认 Epic 游戏安装目录设为：${dir}`);
      await refreshOverview(false);
    } catch (e) {
      toast.error(`保存目录失败：${String(e)}`);
    }
  }

  async function handlePickCustomDir() {
    if (busyPickDir) return;
    busyPickDir = true;
    try {
      const picked = await pickEpicInstallDir(overview?.install_base_dir ?? null);
      if (picked) {
        await handleSelectStorageDir(picked);
      }
    } catch (e) {
      toast.error(`选择目录失败：${String(e)}`);
    } finally {
      busyPickDir = false;
    }
  }

  async function handleToggleAutoAddSteam(nextVal: boolean) {
    try {
      await updateEpicSettings({ auto_add_to_steam: nextVal });
      if (overview) overview.auto_add_to_steam = nextVal;
      toast.info(nextVal ? "已开启：下载完成后自动加入 Steam 游戏库" : "已关闭下载后自动加入 Steam");
    } catch (e) {
      toast.error(`保存设置失败：${String(e)}`);
    }
  }

  async function handleChangePreferredProton(toolId: string) {
    try {
      await updateEpicSettings({ preferred_proton_tool: toolId });
      if (overview) overview.preferred_proton_tool = toolId;
      toast.ok(`默认 Epic 游戏 Proton 已设为 ${toolId}`);
    } catch (e) {
      toast.error(`保存默认 Proton 失败：${String(e)}`);
    }
  }

  async function probeInstallSize(appName: string, targetDir: string, withDlcs: boolean) {
    const seq = ++installSizeReqSeq;
    loadingInstallSize = true;
    installSizeError = null;
    try {
      const info = await inspectEpicGameSize(appName, targetDir || null, withDlcs);
      if (seq !== installSizeReqSeq) return;
      installSizeInfo = info;
    } catch (e) {
      if (seq !== installSizeReqSeq) return;
      installSizeInfo = null;
      installSizeError = String(e);
    } finally {
      if (seq === installSizeReqSeq) {
        loadingInstallSize = false;
      }
    }
  }

  async function openInstallModal(game: EpicGameEntry) {
    installModalGame = game;
    installSizeInfo = null;
    installSizeError = null;
    installTargetDir = overview?.install_base_dir ?? "";
    installWithDlcs = false;
    installAutoAddSteam = overview?.auto_add_to_steam ?? true;
    installProtonTool =
      overview?.preferred_proton_tool || overview?.recommended_proton_tool || "proton_experimental";
    installRestartSteam = restartSteamOnSync;
    await probeInstallSize(game.app_name, installTargetDir, false);
  }

  async function handleConfirmStartInstall() {
    if (!installModalGame || busyStartInstall) return;
    busyStartInstall = true;
    const game = installModalGame;
    try {
      const res = await startEpicGameInstall({
        app_name: game.app_name,
        install_base_dir: installTargetDir.trim() || null,
        with_dlcs: installWithDlcs,
        auto_add_to_steam: installAutoAddSteam,
        steam_account_id: selectedAccountId.trim() || overview?.active_steam_account_id || null,
        proton_tool: installProtonTool || null,
        restart_steam_after_sync: installRestartSteam,
      });
      installModalGame = null;
      showFinishedBanner = false;
      toast.info(res.message);
      gameProgress = await getEpicGameTaskProgress();
      if (gameProgress.active) {
        startGameTaskPolling();
      } else {
        showFinishedBanner = true;
        await refreshOverview(false);
        onMutated?.();
      }
    } catch (e) {
      toast.error(`启动下载失败：${String(e)}`);
    } finally {
      busyStartInstall = false;
    }
  }

  async function handleMaintenance(game: EpicGameEntry, mode: "update" | "verify") {
    expandedMoreApp = null;
    try {
      const res = await startEpicGameMaintenance(game.app_name, mode);
      showFinishedBanner = false;
      toast.info(res.message);
      gameProgress = await getEpicGameTaskProgress();
      if (gameProgress.active) {
        startGameTaskPolling();
      } else {
        await refreshOverview(false);
      }
    } catch (e) {
      toast.error(`${mode === "update" ? "更新" : "校验"}失败：${String(e)}`);
    }
  }

  async function handleSyncToSteam(game: EpicGameEntry, overrideProton?: string) {
    if (busySyncApp) return;
    busySyncApp = game.app_name;
    expandedMoreApp = null;
    try {
      const chosenProton = overrideProton || preferredValidProtonForGame(game);
      const res = await syncEpicGameToSteam({
        app_name: game.app_name,
        account_id: selectedAccountId.trim() || overview?.active_steam_account_id || null,
        proton_tool: chosenProton,
        restart_steam: restartSteamOnSync,
        sync_artwork: true,
      });
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`添加到 Steam 失败：${String(e)}`);
    } finally {
      busySyncApp = null;
    }
  }

  async function handleBatchSyncAllToSteam() {
    if (busyBatchSync) return;
    busyBatchSync = true;
    try {
      const res = await syncAllInstalledEpicToSteam({
        accountId: selectedAccountId.trim() || overview?.active_steam_account_id || null,
        protonTool: overview?.preferred_proton_tool || overview?.recommended_proton_tool || null,
        restartSteam: restartSteamOnSync,
      });
      if (res.failed_games.length === 0) {
        toast.ok(res.message);
      } else {
        toast.warn(`${res.message}：${res.failed_games.join("；")}`);
      }
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`批量同步到 Steam 失败：${String(e)}`);
    } finally {
      busyBatchSync = false;
    }
  }

  async function handleRemoveFromSteam(game: EpicGameEntry) {
    if (busyRemoveSteamApp) return;
    busyRemoveSteamApp = game.app_name;
    expandedMoreApp = null;
    try {
      const res = await removeEpicGameFromSteam({
        appName: game.app_name,
        accountId: selectedAccountId.trim() || overview?.active_steam_account_id || null,
        restartSteam: restartSteamOnSync,
      });
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`移出 Steam 失败：${String(e)}`);
    } finally {
      busyRemoveSteamApp = null;
    }
  }

  async function handleLaunchViaSteam(game: EpicGameEntry) {
    if (busyLaunchApp) return;
    busyLaunchApp = game.app_name;
    try {
      const res = await launchEpicGameViaSteam(
        game.app_name,
        selectedAccountId.trim() || overview?.active_steam_account_id || null,
      );
      toast.ok(res.message);
    } catch (e) {
      toast.error(`启动失败：${String(e)}`);
    } finally {
      busyLaunchApp = null;
    }
  }

  async function handleSyncCloudSaves(game: EpicGameEntry) {
    if (busySaveSyncApp) return;
    busySaveSyncApp = game.app_name;
    expandedMoreApp = null;
    try {
      const res = await syncEpicGameSaves(
        game.app_name,
        selectedAccountId.trim() || overview?.active_steam_account_id || null,
      );
      toast.ok(res.message);
    } catch (e) {
      toast.error(`同步云存档失败：${String(e)}`);
    } finally {
      busySaveSyncApp = null;
    }
  }

  async function handleConfirmUninstall() {
    if (!uninstallModalGame || busyUninstall) return;
    busyUninstall = true;
    const game = uninstallModalGame;
    try {
      const res = await uninstallEpicGame({
        appName: game.app_name,
        removeSteamShortcut: uninstallRemoveSteam,
        accountId: selectedAccountId.trim() || overview?.active_steam_account_id || null,
        restartSteam: uninstallRestartSteam,
      });
      uninstallModalGame = null;
      toast.ok(res.message);
      await refreshOverview(false);
      onMutated?.();
    } catch (e) {
      toast.error(`卸载失败：${String(e)}`);
    } finally {
      busyUninstall = false;
    }
  }

  async function handleOpenFolder(target: "install_base" | "runtime" | "game", appName?: string) {
    expandedMoreApp = null;
    try {
      const res = await openEpicFolder(target, appName ?? null);
      toast.info(res.message);
    } catch (e) {
      toast.error(String(e));
    }
  }

  // Deterministic sleek fallback gradient per game title when cover art is still loading/absent
  function coverGradient(seed: string): string {
    let hash = 0;
    for (let i = 0; i < seed.length; i++) {
      hash = (hash * 31 + seed.charCodeAt(i)) >>> 0;
    }
    const palettes = [
      "linear-gradient(155deg, #1d3557 0%, #0f172a 55%, #1e293b 100%)",
      "linear-gradient(155deg, #3b1d5e 0%, #16132b 58%, #0f172a 100%)",
      "linear-gradient(155deg, #0f4c5c 0%, #102a43 58%, #0b132b 100%)",
      "linear-gradient(155deg, #4a1942 0%, #1f1633 58%, #111827 100%)",
      "linear-gradient(155deg, #1b4332 0%, #10241c 58%, #0f172a 100%)",
      "linear-gradient(155deg, #5c2b29 0%, #24161a 58%, #111827 100%)",
    ];
    return palettes[hash % palettes.length];
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4">
  <!-- ==================== 1. Sleek Compact Epic Header & Inline KPIs ==================== -->
  <div class="ld-glass-card px-4 py-3.5 flex flex-wrap items-center justify-between gap-3">
    <div class="flex items-center gap-3 min-w-0">
      <div
        class="h-10 w-10 rounded-xl bg-accent-soft border border-accent/25 flex items-center justify-center shrink-0 text-accent"
      >
        <Gamepad2 class="h-5 w-5" />
      </div>
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="ld-section-title">Epic Games 游戏库</h2>
          {#if overview?.account.logged_in}
            <span class="ld-pill bg-accent-soft border border-accent/25 text-accent">
              <CheckCircle2 class="h-3.5 w-3.5" />
              {overview.account.display_name}
            </span>
          {:else}
            <span class="ld-pill bg-panel-alt border border-border text-ink-muted">未登录</span>
          {/if}
          {#if overview?.runtime_health !== "ready"}
            <span class="ld-pill bg-amber-500/15 border border-amber-500/30 text-warn">
              {overview?.runtime_health === "not_installed" ? "引擎未安装" : "引擎待修复"}
            </span>
          {/if}
        </div>
        {#if overview?.account.logged_in}
          <div class="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-ink-muted tabular-nums">
            <span>共 <strong class="text-ink font-semibold">{overview.library_total_count}</strong> 款</span>
            <span>·</span>
            <span>已下载 <strong class="text-accent font-semibold">{overview.installed_count}</strong></span>
            <span>·</span>
            <span>已入 Steam <strong class="text-ok font-semibold">{overview.in_steam_count}</strong></span>
            <span class="hidden md:inline">·</span>
            <span class="hidden md:inline font-mono text-ink-subtle">Legendary {overview.runtime_version ?? ""}</span>
          </div>
        {:else}
          <p class="mt-0.5 text-xs text-ink-muted">
            开源 Legendary 引擎 · 登录后下载游戏并自动写入 Steam 快捷方式、中文译名与封面
          </p>
        {/if}
      </div>
    </div>

    <div class="flex flex-wrap items-center gap-2 shrink-0">
      {#if overview?.runtime_health === "missing_exec_perm" || overview?.runtime_health === "missing_wrapper"}
        <button
          type="button"
          disabled={busyRuntime}
          onclick={handleRepairRuntime}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60"
        >
          <Wrench class="h-3.5 w-3.5" />
          <span>一键修复引擎</span>
        </button>
      {/if}

      {#if overview?.runtime_installed && overview.account.logged_in}
        <button
          type="button"
          disabled={busyRefreshLibrary}
          onclick={handleRefreshLibrary}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
        >
          <RefreshCw class="h-3.5 w-3.5 {busyRefreshLibrary ? 'animate-spin' : ''}" />
          <span>{busyRefreshLibrary ? "刷新中…" : "刷新库"}</span>
        </button>

        {#if overview.installed_count > 0}
          <button
            type="button"
            disabled={busyBatchSync}
            onclick={handleBatchSyncAllToSteam}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60"
          >
            <Sparkles class="h-3.5 w-3.5" />
            <span>
              {busyBatchSync
                ? "同步中…"
                : unsyncedInstalledCount > 0
                  ? `一键入 Steam (${unsyncedInstalledCount})`
                  : "重同步 Steam"}
            </span>
          </button>
        {/if}

        <button
          type="button"
          disabled={busyLogout}
          onclick={handleLogout}
          title="退出当前 Epic 账号（保留已下载游戏）"
          class="{BTN_DANGER_SOFT} inline-flex items-center gap-1 rounded-xl px-2.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
        >
          <LogOut class="h-3.5 w-3.5" />
          <span>退出</span>
        </button>
      {/if}
    </div>
  </div>

  <!-- ==================== 2. Engine Setup Card (Not Installed or Corrupted) ==================== -->
  {#if overview && (!overview.runtime_installed || overview.runtime_health === "corrupted")}
    <div class="ld-glass-card p-5 space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-4">
        <div class="space-y-1.5 max-w-2xl">
          <div class="flex items-center gap-2">
            <ShieldCheck class="h-5 w-5 text-accent shrink-0" />
            <h3 class="text-sm font-bold text-ink">
              第一步：一键部署开源 Epic 核心引擎（Legendary）
            </h3>
          </div>
          <p class="text-xs text-ink-muted leading-relaxed">
            Legendary 是 Heroic Games Launcher 与 Junk-Store 共同采用的开源 GPL-3.0 Epic 命令行引擎。LinDeck 将自动从
            <strong class="text-ink">GitCode 国内镜像</strong>（GitHub 自动兜底）下载独立单文件 Linux x86_64 二进制，校验 ELF64 文件头与 SHA-256 后安装至用户目录，
            <strong class="text-ink">零 `/usr` 写入、免疫 SteamOS 系统更新</strong>。
          </p>
          {#if overview.runtime_health_detail}
            <div class="text-xs text-warn flex items-center gap-1.5">
              <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
              <span>{overview.runtime_health_detail}</span>
            </div>
          {/if}
        </div>

        <button
          type="button"
          disabled={busyRuntime}
          onclick={handleInstallRuntime}
          class="ld-btn-pri inline-flex items-center gap-2 rounded-xl px-4 py-2.5 text-xs font-semibold cursor-pointer disabled:opacity-60 shrink-0"
        >
          <Download class="h-4 w-4" />
          <span>{busyRuntime ? "正在下载部署…" : "一键安装开源 Epic 引擎"}</span>
        </button>
      </div>

      {#if runtimeProgress && (runtimeProgress.active || runtimeProgress.stage === "error")}
        <div class="ld-sub-tile p-3.5 space-y-2">
          <div class="flex items-center justify-between gap-2 text-xs">
            <span class="font-medium text-ink truncate">{runtimeProgress.message}</span>
            <div class="flex items-center gap-2 shrink-0">
              <span class="font-mono text-xs text-accent tabular-nums">
                {runtimeProgress.percent.toFixed(0)}%
              </span>
              {#if runtimeProgress.active}
                <button
                  type="button"
                  disabled={busyCancelRuntime}
                  onclick={handleCancelRuntimeInstall}
                  class="{BTN_DANGER_SOFT} rounded-lg px-2.5 py-0.5 text-xs font-medium cursor-pointer disabled:opacity-60"
                >
                  {busyCancelRuntime ? "取消中…" : "取消"}
                </button>
              {/if}
            </div>
          </div>
          <div class="h-2 w-full rounded-full bg-track overflow-hidden">
            <div
              class="h-full rounded-full transition-all duration-300 {runtimeProgress.stage === 'error'
                ? 'bg-danger'
                : 'bg-accent'}"
              style="width: {Math.max(3, Math.min(100, runtimeProgress.percent))}%"
            ></div>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <!-- ==================== 3. Epic Account Login Card (Runtime Ready, Not Logged In) ==================== -->
  {#if overview && overview.runtime_installed && overview.runtime_health !== "corrupted" && !overview.account.logged_in}
    <div class="ld-glass-card p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="space-y-1">
          <div class="flex items-center gap-2">
            <KeyRound class="h-4 w-4 text-accent" />
            <h3 class="text-sm font-bold text-ink">登录您的 Epic Games 账号</h3>
          </div>
          <p class="text-xs text-ink-muted leading-relaxed">
            登录后即可获取账号下的全部正版 Epic 游戏库，自由选择内置 SSD 或 microSD 卡下载，并一键添加到 Steam 游戏库（含竖版封面、英雄横幅与 Proton 配置）。
          </p>
        </div>
      </div>

      <!-- 1-click Heroic / existing Legendary session reuse banner -->
      {#if overview.account.has_heroic_importable_session}
        <div
          class="rounded-xl border border-ok/35 bg-ok/10 px-4 py-3 flex flex-wrap items-center justify-between gap-3"
        >
          <div class="flex items-center gap-2.5 min-w-0">
            <CheckCircle2 class="h-4 w-4 text-ok shrink-0" />
            <div class="min-w-0">
              <div class="text-xs font-semibold text-ink">
                检测到本机已有 {overview.account.heroic_session_source} 登录会话
              </div>
              <div class="text-xs text-ink-muted">
                无需再次打开网页输入密码，可一键复用已有登录状态并自动识别已安装游戏
              </div>
            </div>
          </div>
          <button
            type="button"
            disabled={busyImportSession}
            onclick={handleImportHeroicSession}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 shrink-0"
          >
            <LogIn class="h-3.5 w-3.5" />
            <span>{busyImportSession ? "复用中…" : "一键复用已有登录"}</span>
          </button>
        </div>
      {/if}

      <!-- Primary Zero-Copy-Paste Auto-Capture Login Card (Steam Deck Handheld Optimized) -->
      <div class="ld-sub-tile p-4 sm:p-5 space-y-3.5">
        <div class="space-y-2.5">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <Sparkles class="h-4 w-4 text-accent shrink-0" />
              <span class="text-sm font-bold text-ink">
                Steam Deck 一键自动登录（全程免复制粘贴）
              </span>
            </div>
            <p class="text-xs text-ink-muted leading-relaxed">
              点击下方「一键登录」将打开应用内 Epic 官方登录页，正常输入账号密码即可——
              <strong class="text-ink">登录成功瞬间自动捕获授权、关闭窗口并同步全部 Epic 游戏库</strong>，完全免去掌机框选与复制粘贴。
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-2.5 pt-0.5">
            <button
              type="button"
              disabled={autoLoginStatus?.stage === "logging_in"}
              onclick={() => handleOpenLoginWindow(false)}
              class="ld-btn-pri inline-flex items-center gap-2 rounded-xl px-4 py-2.5 text-xs font-semibold cursor-pointer disabled:opacity-60"
            >
              {#if autoLoginStatus?.stage === "logging_in"}
                <RefreshCw class="h-4 w-4 animate-spin" />
                <span>正在自动验证并拉取游戏库…</span>
              {:else}
                <AppWindow class="h-4 w-4" />
                <span>一键登录 Epic 账号</span>
              {/if}
            </button>
            <button
              type="button"
              disabled={autoLoginStatus?.stage === "logging_in"}
              onclick={() => handleOpenLoginWindow(true)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2.5 text-xs font-medium cursor-pointer disabled:opacity-60"
              title="若窗口记住了旧 Epic 账号，点此先退出再登录新账号"
            >
              <span>切换其他账号</span>
            </button>
            <span class="text-xs text-ink-subtle">
              掌机输入时可按 <code class="font-mono text-ink">Steam + X</code> 唤起虚拟键盘
            </span>
          </div>
        </div>

        <!-- Live Auto-Login Status Banner -->
        {#if autoLoginStatus && autoLoginStatus.stage !== "idle" && autoLoginStatus.stage !== "closed"}
          <div
            class="rounded-xl border px-3.5 py-2.5 flex items-start gap-2.5 text-xs {autoLoginStatus.stage ===
            'error'
              ? 'bg-danger/10 border-danger/35 text-danger'
              : autoLoginStatus.stage === 'success'
                ? 'bg-ok/10 border-ok/35 text-ok'
                : 'bg-accent-soft border-accent/35 text-ink'}"
          >
            {#if autoLoginStatus.stage === "waiting" || autoLoginStatus.stage === "logging_in"}
              <RefreshCw class="h-4 w-4 text-accent animate-spin shrink-0 mt-0.5" />
            {:else if autoLoginStatus.stage === "error"}
              <AlertTriangle class="h-4 w-4 text-danger shrink-0 mt-0.5" />
            {:else}
              <CheckCircle2 class="h-4 w-4 text-ok shrink-0 mt-0.5" />
            {/if}
            <div class="min-w-0 flex-1 leading-relaxed">
              <div class="font-medium">
                {autoLoginStatus.error || autoLoginStatus.message}
              </div>
              {#if autoLoginStatus.stage === "waiting"}
                <div class="text-xs text-ink-muted mt-0.5">
                  提示：Steam Deck 上点击输入框后可按 <code class="font-mono text-ink">Steam + X</code> 唤起虚拟键盘；登录成功后无需任何操作，等待 1~2 秒即自动完成。
                </div>
              {/if}
            </div>
          </div>
        {/if}

        <div class="flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-border/60">
          <span class="text-xs text-ink-subtle">
            凭证仅保存于本地 0600 私有目录，绝不上报云端或写入日志
          </span>
          <button
            type="button"
            onclick={() => (showManualFallback = !showManualFallback)}
            class="text-xs text-accent hover:underline cursor-pointer"
          >
            {showManualFallback ? "收起手动粘贴备用方式 ▲" : "备用方式：用系统浏览器 / 手机登录并手动粘贴授权码 ▼"}
          </button>
        </div>
      </div>

      <!-- Optional Collapsed Manual Fallback (for phone QR scan or external browser edge cases) -->
      {#if showManualFallback}
        <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <div class="ld-sub-tile p-4 space-y-3">
            <div class="text-xs font-semibold text-ink">
              备用第 1 步 · 手机扫码或外部浏览器打开登录页
            </div>
            <div class="flex items-start gap-3.5">
              {#if overview.epic_login_qr_svg_path && overview.epic_login_qr_size > 0}
                <div
                  class="w-28 h-28 rounded-xl bg-white p-1.5 border border-border shadow-sm shrink-0"
                  title="手机微信 / 浏览器扫码直达 Epic 官方登录页"
                >
                  <svg
                    viewBox={`0 0 ${overview.epic_login_qr_size} ${overview.epic_login_qr_size}`}
                    shape-rendering="crispEdges"
                    class="w-full h-full block"
                    role="img"
                    aria-label="Epic 官方登录二维码"
                  >
                    <rect
                      width={overview.epic_login_qr_size}
                      height={overview.epic_login_qr_size}
                      fill="#ffffff"
                    />
                    <path d={overview.epic_login_qr_svg_path} fill="#0f172a" />
                  </svg>
                </div>
              {/if}
              <div class="min-w-0 flex-1 space-y-2.5">
                <p class="text-xs text-ink-muted leading-relaxed">
                  若内置窗口遇到人机验证或第三方登录弹窗受限，直接用手机扫码登录（支持面容/密码管理器）或在系统浏览器打开；Epic 授权码单次有效，复制后请立即粘贴到右侧提交。
                </p>
                <div class="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onclick={handleOpenLoginBrowser}
                    class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
                  >
                    <ExternalLink class="h-3.5 w-3.5" />
                    <span>系统浏览器</span>
                  </button>
                  <button
                    type="button"
                    onclick={handleCopyLoginUrl}
                    class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
                  >
                    <Copy class="h-3.5 w-3.5" />
                    <span>复制链接</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div class="ld-sub-tile p-4 space-y-3 flex flex-col justify-between">
            <div class="space-y-2">
              <label for="epic-auth-code-input" class="block text-xs font-semibold text-ink">
                备用第 2 步 · 粘贴授权码或整段 JSON
              </label>
              <textarea
                id="epic-auth-code-input"
                bind:value={authCodeInput}
                rows="3"
                placeholder={'粘贴 {"authorizationCode":"..."} 整段 JSON 或纯 32 位授权码…'}
                class="w-full rounded-xl border border-border bg-panel px-3 py-2 font-mono text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent resize-none"
              ></textarea>
            </div>

            <div class="flex items-center justify-end pt-1">
              <button
                type="button"
                disabled={busyLogin || !authCodeInput.trim()}
                onclick={handleLoginWithCode}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
              >
                {#if busyLogin}
                  <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                  <span>验证并拉取游戏库…</span>
                {:else}
                  <LogIn class="h-3.5 w-3.5" />
                  <span>手动验证登录</span>
                {/if}
              </button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <!-- ==================== 4. Active Download / Update / Verify Progress Banner ==================== -->
  {#if gameProgress && (gameProgress.active || (showFinishedBanner && gameProgress.stage !== "idle"))}
    <div
      class="ld-glass-card p-4 space-y-2.5 border {gameProgress.stage === 'error'
        ? 'border-danger/40'
        : gameProgress.stage === 'done'
          ? 'border-ok/40'
          : 'border-accent/40'}"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          {#if gameProgress.active}
            <RefreshCw class="h-4 w-4 text-accent animate-spin shrink-0" />
          {:else if gameProgress.stage === "done"}
            <CheckCircle2 class="h-4 w-4 text-ok shrink-0" />
          {:else if gameProgress.stage === "error"}
            <AlertTriangle class="h-4 w-4 text-danger shrink-0" />
          {:else}
            <PauseCircle class="h-4 w-4 text-warn shrink-0" />
          {/if}
          <span class="text-xs font-semibold text-ink truncate">
            {gameProgress.message || `《${gameProgress.app_title}》`}
          </span>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <span class="font-mono text-xs font-bold text-accent tabular-nums">
            {gameProgress.percent.toFixed(1)}%
          </span>
          {#if gameProgress.active}
            <button
              type="button"
              disabled={busyCancelGame}
              onclick={handleCancelGameTask}
              class="{BTN_WARN_SOFT} inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-60"
            >
              <PauseCircle class="h-3.5 w-3.5" />
              <span>{busyCancelGame ? "暂停中…" : "暂停 / 取消"}</span>
            </button>
          {:else}
            {#if gameProgress.stage === "error"}
              <button
                type="button"
                onclick={handleRetryFailedTask}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-semibold cursor-pointer"
              >
                <RefreshCw class="h-3.5 w-3.5" />
                <span>重试</span>
              </button>
            {/if}
            <button
              type="button"
              onclick={() => (showFinishedBanner = false)}
              aria-label="关闭提示"
              class="rounded-lg p-1 text-ink-subtle hover:text-ink cursor-pointer"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>
      </div>

      <div class="h-2 w-full rounded-full bg-track overflow-hidden">
        <div
          class="h-full rounded-full transition-all duration-300 {gameProgress.stage === 'error'
            ? 'bg-danger'
            : gameProgress.stage === 'done'
              ? 'bg-ok'
              : 'bg-accent'}"
          style="width: {Math.max(2, Math.min(100, gameProgress.percent))}%"
        ></div>
      </div>

      {#if gameProgress.active}
        <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-ink-muted font-mono">
          {#if gameProgress.download_speed}
            <span>速度：{gameProgress.download_speed}</span>
          {/if}
          {#if gameProgress.downloaded_mib > 0}
            <span>已下载：{gameProgress.downloaded_mib.toFixed(1)} MiB</span>
          {/if}
          {#if gameProgress.written_mib > 0}
            <span>已写入：{gameProgress.written_mib.toFixed(1)} MiB</span>
          {/if}
          {#if gameProgress.total_items > 0}
            <span>分片：{gameProgress.current_item}/{gameProgress.total_items}</span>
          {/if}
          {#if gameProgress.eta}
            <span>预计剩余：{gameProgress.eta}</span>
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  <!-- ==================== 5. Unified Compact Config & Filter Bar (Games Above the Fold!) ==================== -->
  {#if overview && overview.runtime_installed && overview.account.logged_in}
    <div class="ld-glass-card px-4 py-3 space-y-2.5">
      <!-- Row A: Single-Line Storage Location + Proton + Auto-Add -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-1.5">
          <span class="inline-flex items-center gap-1 text-xs font-medium text-ink-muted">
            <HardDrive class="h-3.5 w-3.5 text-accent" />
            安装盘
          </span>
          {#each overview.storage_options as opt (opt.id)}
            <button
              type="button"
              onclick={() => handleSelectStorageDir(opt.install_base_dir)}
              title={opt.install_base_dir}
              class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-semibold border cursor-pointer transition-colors whitespace-nowrap {opt.active
                ? 'ld-btn-pri border-transparent'
                : 'bg-panel-alt border-border text-ink-muted hover:text-ink'}"
            >
              <span>{shortStorageLabel(opt.label)}</span>
              {#if opt.free_bytes > 0}
                <span class="font-mono text-xs {opt.active ? 'text-white/90' : 'opacity-80'}">
                  {formatBytes(opt.free_bytes)}
                </span>
              {/if}
            </button>
          {/each}
          <button
            type="button"
            disabled={busyPickDir}
            onclick={handlePickCustomDir}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs cursor-pointer whitespace-nowrap"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            <span>自定义</span>
          </button>
          <button
            type="button"
            onclick={() => handleOpenFolder("install_base")}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs cursor-pointer whitespace-nowrap"
            title={overview.install_base_dir}
          >
            <span>目录</span>
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-2.5 text-xs">
          <label class="inline-flex items-center gap-1.5 text-ink-muted">
            <Cpu class="h-3.5 w-3.5 text-accent" />
            <select
              value={overview.preferred_proton_tool}
              aria-label="默认 Proton 兼容层"
              onchange={(e) => handleChangePreferredProton(e.currentTarget.value)}
              class="rounded-lg border border-border bg-panel-alt px-2 py-1 text-xs text-ink focus:outline-none focus:border-accent"
            >
              {#if installedProtonTools.length === 0}
                <option value="proton_experimental">Proton Experimental</option>
              {:else}
                {#each installedProtonTools as p}
                  <option value={p.tool_id}>{p.display_name}</option>
                {/each}
              {/if}
            </select>
          </label>

          <label class="inline-flex items-center gap-1 text-ink-muted cursor-pointer whitespace-nowrap">
            <input
              type="checkbox"
              checked={overview.auto_add_to_steam}
              onchange={(e) => handleToggleAutoAddSteam(e.currentTarget.checked)}
              class="accent-accent rounded"
            />
            <span>自动入库</span>
          </label>

          <label class="inline-flex items-center gap-1 text-ink-muted cursor-pointer whitespace-nowrap">
            <input
              type="checkbox"
              bind:checked={restartSteamOnSync}
              class="accent-accent rounded"
            />
            <span>重启生效</span>
          </label>
        </div>
      </div>

      <!-- Row B: Single-Line Filter Tabs + Search + Cover Retry + Info -->
      <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
        <div class="ld-seg inline-flex items-center gap-0.5">
          <button
            type="button"
            onclick={() => (filterTab = "all")}
            class="rounded-lg px-2 py-1 text-xs font-medium cursor-pointer whitespace-nowrap {filterTab === 'all'
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            全部 {overview.library_total_count}
          </button>
          <button
            type="button"
            onclick={() => (filterTab = "installed")}
            class="rounded-lg px-2 py-1 text-xs font-medium cursor-pointer whitespace-nowrap {filterTab === 'installed'
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            已下 {overview.installed_count}
          </button>
          <button
            type="button"
            onclick={() => (filterTab = "in_steam")}
            class="rounded-lg px-2 py-1 text-xs font-medium cursor-pointer whitespace-nowrap {filterTab === 'in_steam'
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            在库 {overview.in_steam_count}
          </button>
          {#if updatableCount > 0}
            <button
              type="button"
              onclick={() => (filterTab = "updates")}
              class="rounded-lg px-2 py-1 text-xs font-medium cursor-pointer whitespace-nowrap {filterTab === 'updates'
                ? 'ld-seg-active text-warn'
                : 'text-warn hover:text-ink'}"
            >
              更新 {updatableCount}
            </button>
          {/if}
          <button
            type="button"
            onclick={() => (filterTab = "not_installed")}
            class="rounded-lg px-2 py-1 text-xs font-medium cursor-pointer whitespace-nowrap {filterTab === 'not_installed'
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            未装 {notInstalledCount}
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-1.5">
          <div class="relative">
            <Search
              class="h-3.5 w-3.5 text-ink-subtle absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
            />
            <input
              type="text"
              bind:value={searchQuery}
              placeholder="搜中文 / 英文名…"
              class="rounded-xl border border-border bg-panel-alt pl-8 pr-7 py-1 text-xs text-ink placeholder:text-ink-subtle w-40 sm:w-48 focus:outline-none focus:border-accent"
            />
            {#if searchQuery}
              <button
                type="button"
                onclick={() => (searchQuery = "")}
                aria-label="清空搜索"
                class="absolute right-1.5 top-1/2 -translate-y-1/2 rounded-md p-0.5 text-ink-subtle hover:text-ink cursor-pointer"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            {/if}
          </div>
          {#if searchQuery.trim()}
            <span class="font-mono text-xs text-ink-muted tabular-nums whitespace-nowrap">
              {filteredGames.length}/{overview.library_total_count}
            </span>
          {/if}
          <button
            type="button"
            onclick={handleRetryVisibleCovers}
            disabled={busyFetchCovers || pagedGames.length === 0}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-50 whitespace-nowrap"
            title="重新获取本页的封面、Steam Deck 兼容性和中文名"
          >
            <Image class="h-3.5 w-3.5 text-accent" />
            <span class="tabular-nums">{busyFetchCovers ? `封面 ${pagedGames.length - pendingCovers.size}/${pagedGames.length}` : "刷新资料"}</span>
          </button>
          <select
            bind:value={sortMode}
            aria-label="排序方式"
            class="rounded-xl border border-border bg-panel-alt px-2 py-1 text-xs text-ink focus:outline-none focus:border-accent"
          >
            <option value="installed_first">已安装优先</option>
            <option value="size_desc">体积从大到小</option>
            <option value="title_asc">名称 A→Z</option>
          </select>
          <button
            type="button"
            onclick={() => (showEpicInfoTip = !showEpicInfoTip)}
            class="ld-btn-ghost rounded-xl px-2.5 py-1 text-xs text-ink-muted hover:text-ink cursor-pointer whitespace-nowrap"
          >
            {showEpicInfoTip ? "收起" : "译名/时长"}
          </button>
        </div>
      </div>

      {#if showEpicInfoTip}
        <div class="ld-callout ld-callout-info text-xs text-ink-body space-y-1">
          <div>
            <strong class="text-ink">主流中文译名：</strong>优先匹配官方/社区通行译名，无可靠中文译名时保留英文原名，绝不机翻；同步至 Steam 后同样显示中文名与封面。
          </div>
          <div>
            <strong class="text-ink">游戏时长统计：</strong>Steam 原生不记录非 Steam 游戏时长，开源 Legendary 亦不上报 Epic 云端；如需在游戏模式统计 Epic 时长，请在「游戏模式与插件」安装开源插件 <strong class="text-ink">PlayTime</strong>。
          </div>
        </div>
      {/if}
    </div>

    <!-- Games Grid -->
    {#if filteredGames.length === 0}
      <div class="ld-glass-card p-8 text-center space-y-2.5">
        <Gamepad2 class="h-8 w-8 text-ink-subtle mx-auto" />
        <div class="text-sm font-semibold text-ink">
          {#if overview.library_total_count === 0}
            尚未拉取到 Epic 游戏库缓存
          {:else}
            当前筛选条件下暂无匹配游戏
          {/if}
        </div>
        <p class="text-xs text-ink-muted">
          {#if overview.library_total_count === 0}
            点击上方「刷新 Epic 游戏库」立即从您的 Epic 账号同步全部已购/喜加一游戏。
          {:else}
            尝试清空搜索词或切换回「全部」查看您的完整 Epic 游戏库。
          {/if}
        </p>
        {#if overview.library_total_count === 0}
          <button
            type="button"
            disabled={busyRefreshLibrary}
            onclick={handleRefreshLibrary}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer mt-1"
          >
            <RefreshCw class="h-3.5 w-3.5 {busyRefreshLibrary ? 'animate-spin' : ''}" />
            <span>立即拉取我的 Epic 游戏库</span>
          </button>
        {/if}
      </div>
    {:else}
      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5">
        {#each pagedGames as game, index (game.app_name)}
          {@const coverSrc = coverMap.get(game.app_name)}
          {@const isTaskTarget = gameProgress?.active && gameProgress.app_name === game.app_name}
          <div
            class="ld-glass-card overflow-hidden flex flex-col justify-between transition-all hover:border-border-strong {game.in_steam &&
            !game.steam_shortcut_healthy
              ? 'border-warn/45'
              : ''}"
          >
            <!-- Cover Art Header (cleanly framed for 3-col Steam Deck 1280x800 viewing) -->
            <div>
              <div
                class="relative h-48 w-full overflow-hidden flex items-end p-3"
                style="background: {coverGradient(game.app_title)};"
              >
                {#if coverSrc}
                  <img
                    src={coverSrc}
                    alt={resolveDisplayTitle(game)}
                    loading={index < 6 ? "eager" : "lazy"}
                    decoding="async"
                    class="absolute inset-0 h-full w-full object-cover"
                  />
                  <div
                    class="absolute inset-0 bg-gradient-to-t from-black/88 via-black/28 to-black/15"
                  ></div>
                {:else}
                  <div
                    class="absolute inset-0 flex items-center justify-center pb-8 select-none pointer-events-none {pendingCovers.has(game.app_name)
                      ? 'animate-pulse'
                      : ''}"
                  >
                    <div class="h-14 w-14 rounded-2xl bg-white/10 border border-white/15 flex items-center justify-center">
                      <Gamepad2 class="h-7 w-7 text-white/35" />
                    </div>
                  </div>
                  <div
                    class="absolute inset-0 bg-gradient-to-t from-black/84 via-black/22 to-black/15"
                  ></div>
                {/if}

                <!-- Top status badges -->
                <div class="absolute top-2.5 left-2.5 right-2.5 flex items-center justify-between gap-1.5">
                  {#if game.in_steam && !game.steam_shortcut_healthy}
                    <span
                      class="inline-flex items-center gap-1 rounded-full bg-amber-400/95 text-black px-2.5 py-0.5 text-xs font-bold shadow-sm whitespace-nowrap"
                    >
                      <AlertTriangle class="h-3 w-3 shrink-0" />
                      Steam 待修复
                    </span>
                  {:else if game.in_steam}
                    <span
                      class="inline-flex items-center gap-1 rounded-full bg-emerald-500/90 text-black px-2.5 py-0.5 text-xs font-bold shadow-sm whitespace-nowrap"
                    >
                      <CheckCircle2 class="h-3 w-3 shrink-0" />
                      已在 Steam 库
                    </span>
                  {:else if game.installed}
                    <span
                      class="inline-flex items-center gap-1 rounded-full bg-sky-500/90 text-white px-2.5 py-0.5 text-xs font-bold shadow-sm whitespace-nowrap"
                    >
                      <HardDrive class="h-3 w-3 shrink-0" />
                      已下载 · 待入库
                    </span>
                  {:else}
                    <span
                      class="inline-flex items-center gap-1 rounded-full bg-black/60 text-white/90 border border-white/15 px-2.5 py-0.5 text-xs font-medium backdrop-blur-sm whitespace-nowrap"
                    >
                      云端库中
                    </span>
                  {/if}

                  <div class="flex items-center gap-1 shrink-0">
                    {#if game.installed && game.update_available}
                      <span
                        class="rounded-full bg-amber-400/95 text-black px-2 py-0.5 text-xs font-bold whitespace-nowrap"
                      >
                        可更新
                      </span>
                    {/if}
                    {#if game.cloud_save_supported}
                      <span
                        title="支持 Epic 云存档"
                        class="h-6 w-6 rounded-full bg-black/60 border border-white/15 text-white/90 flex items-center justify-center backdrop-blur-sm"
                      >
                        <Cloud class="h-3.5 w-3.5" />
                      </span>
                    {/if}
                  </div>
                </div>

                <!-- Title & developer overlay -->
                <div class="relative z-10 min-w-0 w-full">
                  <h4
                    class="text-base font-bold text-white leading-snug line-clamp-2 drop-shadow-sm"
                    title={hasDistinctZhTitle(game) ? `${resolveDisplayTitle(game)} (${game.app_title})` : game.app_title}
                  >
                    {resolveDisplayTitle(game)}
                  </h4>
                  {#if hasDistinctZhTitle(game)}
                    <div class="text-xs text-white/85 truncate mt-0.5 font-medium">
                      {game.app_title}
                    </div>
                  {/if}
                  <div class="text-xs text-white/65 truncate mt-0.5">
                    {game.developer || game.app_name}
                  </div>
                </div>
              </div>

              <!-- Uniform Single-Line Metadata Strip (Aligns all card heights cleanly!) -->
              <div class="px-3.5 py-2.5 space-y-1.5">
                <EpicDeckBadge rating={deckMap.get(game.app_name)} />
                <div class="flex items-center gap-1.5 text-xs text-ink-muted truncate min-h-[1.25rem]">
                  {#if game.installed && game.install_size_bytes > 0}
                    <span class="font-mono font-medium text-ink shrink-0">
                      {formatBytes(game.install_size_bytes)}
                    </span>
                    <span class="text-ink-subtle shrink-0">·</span>
                  {/if}
                  {#if game.in_steam && game.steam_proton_tool}
                    <span class="font-mono text-accent shrink-0" title={game.steam_proton_tool}>
                      {shortProtonLabel(game.steam_proton_tool)}
                    </span>
                    <span class="text-ink-subtle shrink-0">·</span>
                  {/if}
                  {#if game.in_steam && game.steam_artwork_synced}
                    <span class="text-ok shrink-0">封面已同步</span>
                  {:else if game.in_steam}
                    <span class="text-warn shrink-0">封面待同步</span>
                  {:else if game.can_run_offline}
                    <span class="shrink-0">支持离线</span>
                  {:else}
                    <span class="text-ink-subtle shrink-0">云端正版可下载</span>
                  {/if}
                </div>

                {#if game.steam_issues.length > 0}
                  <div
                    class="rounded-lg bg-warn/10 border border-warn/30 px-2 py-1.5 text-xs text-warn leading-snug"
                  >
                    {game.steam_issues[0]}
                  </div>
                {/if}
              </div>
            </div>

            <!-- Action buttons footer -->
            <div class="px-3 pb-3 pt-1 space-y-1.5">
              {#if isTaskTarget}
                <div
                  class="rounded-xl bg-accent-soft border border-accent/30 px-3 py-2 text-center text-xs font-semibold text-accent"
                >
                  处理中 · {gameProgress?.percent.toFixed(1)}%
                </div>
              {:else if !game.installed}
                <button
                  type="button"
                  disabled={Boolean(gameProgress?.active)}
                  onclick={() => openInstallModal(game)}
                  class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
                >
                  <Download class="h-3.5 w-3.5" />
                  <span>下载并添加到 Steam</span>
                </button>
              {:else if !game.in_steam}
                <div class="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busySyncApp === game.app_name}
                    onclick={() => handleSyncToSteam(game)}
                    class="ld-btn-pri flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 whitespace-nowrap"
                  >
                    <Plus class="h-3.5 w-3.5 shrink-0" />
                    <span>{busySyncApp === game.app_name ? "写入中…" : "添加到 Steam"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() =>
                      (expandedMoreApp = expandedMoreApp === game.app_name ? null : game.app_name)}
                    class="ld-btn-ghost rounded-xl px-2.5 py-2 text-xs text-ink-muted cursor-pointer whitespace-nowrap"
                    title="更多管理操作"
                  >
                    更多
                  </button>
                </div>
              {:else if !game.steam_shortcut_healthy}
                <div class="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busySyncApp === game.app_name}
                    onclick={() => handleSyncToSteam(game)}
                    class="ld-btn-pri flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 whitespace-nowrap"
                  >
                    <Wrench class="h-3.5 w-3.5 shrink-0" />
                    <span>{busySyncApp === game.app_name ? "修复中…" : "一键修复 Steam"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() =>
                      (expandedMoreApp = expandedMoreApp === game.app_name ? null : game.app_name)}
                    class="ld-btn-ghost rounded-xl px-2.5 py-2 text-xs text-ink-muted cursor-pointer whitespace-nowrap"
                    title="切换 Proton、更新、封面、存档与卸载"
                  >
                    管理
                  </button>
                </div>
              {:else}
                <div class="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={busyLaunchApp === game.app_name}
                    onclick={() => handleLaunchViaSteam(game)}
                    class="ld-btn-pri flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 whitespace-nowrap"
                  >
                    <Play class="h-3.5 w-3.5 shrink-0" />
                    <span>{busyLaunchApp === game.app_name ? "启动中…" : "通过 Steam 启动"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() =>
                      (expandedMoreApp = expandedMoreApp === game.app_name ? null : game.app_name)}
                    class="ld-btn-ghost rounded-xl px-2.5 py-2 text-xs text-ink-muted cursor-pointer whitespace-nowrap"
                    title="切换 Proton、更新、封面、存档与卸载"
                  >
                    管理
                  </button>
                </div>
              {/if}

              <!-- Expandable per-game management drawer -->
              {#if expandedMoreApp === game.app_name && game.installed}
                <div class="ld-sub-tile p-2.5 space-y-2 text-xs">
                  <!-- Per-game Proton selector -->
                  <div class="space-y-1">
                    <div class="flex items-center justify-between gap-2 text-xs text-ink-muted">
                      <span class="inline-flex items-center gap-1 font-medium text-ink">
                        <Cpu class="h-3.5 w-3.5 text-accent" />
                        单游戏 Proton 兼容层
                      </span>
                    </div>
                    <div class="flex items-center gap-1.5">
                      <select
                        bind:value={perGameProtonDrafts[game.app_name]}
                        aria-label="此游戏的 Proton 兼容层"
                        class="flex-1 min-w-0 rounded-lg border border-border bg-panel px-2 py-1 text-xs text-ink focus:outline-none focus:border-accent"
                      >
                        {#if installedProtonTools.length === 0}
                          <option value="proton_experimental">Proton Experimental</option>
                        {:else}
                          {#each installedProtonTools as p}
                            <option value={p.tool_id}>{p.display_name}</option>
                          {/each}
                        {/if}
                      </select>
                      <button
                        type="button"
                        disabled={busySyncApp === game.app_name}
                        onclick={() =>
                          handleSyncToSteam(game, perGameProtonDrafts[game.app_name])}
                        class="ld-btn-pri rounded-lg px-2.5 py-1 text-xs font-semibold cursor-pointer disabled:opacity-60 whitespace-nowrap"
                      >
                        {busySyncApp === game.app_name ? "同步中…" : "应用并同步"}
                      </button>
                    </div>
                  </div>

                  <div class="grid grid-cols-2 gap-1.5 pt-1 border-t border-border/70">
                    {#if game.update_available}
                      <button
                        type="button"
                        disabled={Boolean(gameProgress?.active)}
                        onclick={() => handleMaintenance(game, "update")}
                        class="ld-btn-pri col-span-2 rounded-lg px-2 py-1.5 text-xs font-semibold cursor-pointer"
                      >
                        立即更新到最新版本
                      </button>
                    {/if}
                    <button
                      type="button"
                      disabled={Boolean(gameProgress?.active)}
                      onclick={() => handleMaintenance(game, "verify")}
                      class="ld-btn-ghost rounded-lg px-2 py-1.5 text-xs cursor-pointer"
                    >
                      校验修复文件
                    </button>
                    {#if game.cloud_save_supported}
                      <button
                        type="button"
                        disabled={busySaveSyncApp === game.app_name}
                        onclick={() => handleSyncCloudSaves(game)}
                        class="ld-btn-ghost rounded-lg px-2 py-1.5 text-xs cursor-pointer"
                      >
                        {busySaveSyncApp === game.app_name ? "同步存档…" : "同步云存档"}
                      </button>
                    {/if}
                    <button
                      type="button"
                      onclick={() => handleOpenFolder("game", game.app_name)}
                      class="ld-btn-ghost rounded-lg px-2 py-1.5 text-xs cursor-pointer"
                    >
                      打开安装目录
                    </button>
                    {#if game.in_steam}
                      <button
                        type="button"
                        disabled={busyRemoveSteamApp === game.app_name}
                        onclick={() => handleRemoveFromSteam(game)}
                        class="{BTN_WARN_SOFT} rounded-lg px-2 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
                      >
                        仅移出 Steam 库
                      </button>
                    {/if}
                    <button
                      type="button"
                      onclick={() => {
                        expandedMoreApp = null;
                        uninstallModalGame = game;
                        uninstallRemoveSteam = game.in_steam;
                        uninstallRestartSteam = restartSteamOnSync;
                      }}
                      class="{BTN_DANGER_SOFT} rounded-lg px-2 py-1.5 text-xs font-medium cursor-pointer"
                    >
                      卸载游戏
                    </button>
                  </div>
                </div>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <!-- Pagination -->
      {#if totalPages > 1}
        <div class="flex items-center justify-center gap-2 pt-1">
          <button
            type="button"
            disabled={currentPage <= 1}
            onclick={() => (currentPage = Math.max(1, currentPage - 1))}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs cursor-pointer disabled:opacity-40"
          >
            <ChevronLeft class="h-3.5 w-3.5" />
            <span>上一页</span>
          </button>
          <span class="font-mono text-xs text-ink-muted px-2">
            第 {currentPage} / {totalPages} 页（共 {filteredGames.length} 款）
          </span>
          <button
            type="button"
            disabled={currentPage >= totalPages}
            onclick={() => (currentPage = Math.min(totalPages, currentPage + 1))}
            class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs cursor-pointer disabled:opacity-40"
          >
            <span>下一页</span>
            <ChevronRight class="h-3.5 w-3.5" />
          </button>
        </div>
      {/if}
    {/if}
  {/if}

  <!-- ==================== 6. Gaming Mode Quick Guide Footer ==================== -->
  <div class="ld-glass-card px-4 py-3 flex flex-wrap items-center justify-between gap-2 text-xs text-ink-muted">
    <div class="flex flex-wrap items-center gap-2">
      <Sparkles class="h-3.5 w-3.5 text-accent shrink-0" />
      <span>
        <strong class="text-ink">游戏模式直启说明：</strong>
        游戏添加至 Steam 库后，切回 Steam <strong class="text-ink">游戏模式 → 库 → 非 Steam</strong> 即可看到带完整竖版封面的 Epic 游戏，直接按 A 游玩；启动时自动通过 Legendary 刷新登录凭据并由 Steam 原生 Proton 运行（断网自动切换离线模式）。
      </span>
    </div>
    {#if loading}
      <span class="font-mono text-xs text-ink-subtle shrink-0">刷新中…</span>
    {/if}
  </div>
</div>

<!-- ==================== Portaled Install Confirmation Modal ==================== -->
{#if installModalGame}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="下载并安装 Epic 游戏"
  >
    <button
      type="button"
      aria-label="关闭安装弹窗"
      onclick={() => {
        if (!busyStartInstall) installModalGame = null;
      }}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-lg max-h-[88vh] overflow-y-auto p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="min-w-0">
          <h3 class="text-sm font-bold text-ink">
            下载并安装《{resolveDisplayTitle(installModalGame)}》
          </h3>
          <p class="text-xs leading-relaxed text-ink-muted mt-0.5 truncate">
            {#if hasDistinctZhTitle(installModalGame)}
              <span>{installModalGame.app_title} · </span>
            {/if}
            <span class="font-mono">{installModalGame.developer || installModalGame.app_name}</span>
          </p>
        </div>
        <button
          type="button"
          disabled={busyStartInstall}
          onclick={() => (installModalGame = null)}
          aria-label="关闭"
          class="rounded-lg p-1 text-ink-subtle hover:text-ink cursor-pointer disabled:opacity-50"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Estimated size & free space check -->
      <div class="ld-sub-tile p-3 space-y-1.5 text-xs">
        {#if loadingInstallSize}
          <div class="flex items-center gap-2 text-ink-muted">
            <RefreshCw class="h-3.5 w-3.5 animate-spin text-accent" />
            <span>正在向 Epic 服务器查询下载体积与安装所需空间…</span>
          </div>
        {:else if installSizeInfo}
          <div class="grid grid-cols-3 gap-2 font-mono text-xs">
            <div>
              <div class="text-ink-subtle text-xs">下载体积</div>
              <div class="font-bold text-ink mt-0.5">
                {installSizeInfo.download_size_bytes > 0
                  ? formatBytes(installSizeInfo.download_size_bytes)
                  : "自动计算"}
              </div>
            </div>
            <div>
              <div class="text-ink-subtle text-xs">安装占用</div>
              <div class="font-bold text-ink mt-0.5">
                {installSizeInfo.install_size_bytes > 0
                  ? formatBytes(installSizeInfo.install_size_bytes)
                  : "自动计算"}
              </div>
            </div>
            <div>
              <div class="text-ink-subtle text-xs">目标盘剩余</div>
              <div
                class="font-bold mt-0.5 {installSizeInfo.space_sufficient
                  ? 'text-ok'
                  : 'text-danger'}"
              >
                {installSizeInfo.target_free_bytes > 0
                  ? formatBytes(installSizeInfo.target_free_bytes)
                  : "未知"}
              </div>
            </div>
          </div>
          {#if !installSizeInfo.space_sufficient}
            <div class="text-xs text-danger flex items-start gap-1.5 pt-1">
              <AlertTriangle class="h-3.5 w-3.5 shrink-0 mt-0.5" />
              <span>{installSizeInfo.message}</span>
            </div>
          {/if}
        {:else if installSizeError}
          <div class="text-xs text-warn flex items-start gap-1.5">
            <AlertTriangle class="h-3.5 w-3.5 shrink-0 mt-0.5" />
            <span>体积预检未成功（{installSizeError}）。请确认磁盘剩余空间充足后再开始下载。</span>
          </div>
        {:else}
          <div class="text-xs text-ink-muted">
            将使用 Legendary 分片断点续传下载；随时可暂停并保留进度。
          </div>
        {/if}
      </div>

      <!-- Target drive picker -->
      <div class="space-y-2">
        <div class="text-xs font-semibold text-ink">选择安装位置（SSD / microSD 卡）</div>
        <div class="flex flex-wrap gap-1.5">
          {#each overview?.storage_options ?? [] as opt (opt.id)}
            <button
              type="button"
              onclick={async () => {
                installTargetDir = opt.install_base_dir;
                if (installModalGame) {
                  await probeInstallSize(
                    installModalGame.app_name,
                    installTargetDir,
                    installWithDlcs,
                  );
                }
              }}
              class="rounded-lg px-2.5 py-1.5 text-xs font-medium border cursor-pointer {installTargetDir ===
              opt.install_base_dir
                ? 'bg-accent-soft border-accent/40 text-accent'
                : 'bg-panel-alt border-border text-ink-muted hover:text-ink'}"
            >
              {opt.label}
              {#if opt.free_bytes > 0}
                <span class="font-mono text-xs opacity-80"> · 余 {formatBytes(opt.free_bytes)}</span>
              {/if}
            </button>
          {/each}
        </div>
        <div class="font-mono text-xs text-ink-subtle truncate" title={installTargetDir}>
          安装路径：{installTargetDir}
        </div>
      </div>

      <!-- Steam & Proton options -->
      <div class="ld-sub-tile p-3 space-y-2.5 text-xs">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={installAutoAddSteam} class="accent-accent" />
          <span class="font-medium text-ink">下载完成后自动添加到 Steam 游戏库（含封面图与 Proton）</span>
        </label>

        {#if installAutoAddSteam}
          <div class="pl-5 space-y-2">
            <label class="flex items-center justify-between gap-2 text-xs text-ink-muted">
              <span>绑定 Proton 兼容层</span>
              <select
                bind:value={installProtonTool}
                class="rounded-lg border border-border bg-panel px-2 py-1 text-xs text-ink"
              >
                {#if installedProtonTools.length === 0}
                  <option value="proton_experimental">Proton Experimental</option>
                {:else}
                  {#each installedProtonTools as p}
                    <option value={p.tool_id}>{p.display_name}</option>
                  {/each}
                {/if}
              </select>
            </label>
            <label class="flex items-center gap-2 text-xs text-ink-muted cursor-pointer">
              <input type="checkbox" bind:checked={installRestartSteam} class="accent-accent" />
              <span>写入 Steam 后自动重启 Steam 使快捷方式立即生效</span>
            </label>
          </div>
        {/if}

        <label class="flex items-center gap-2 text-xs text-ink-muted cursor-pointer pt-1 border-t border-border">
          <input
            type="checkbox"
            bind:checked={installWithDlcs}
            onchange={() => {
              if (installModalGame) {
                probeInstallSize(installModalGame.app_name, installTargetDir, installWithDlcs);
              }
            }}
            class="accent-accent"
          />
          <span>同时下载已拥有的 DLC 扩展包（切换将自动重算体积）</span>
        </label>
      </div>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          disabled={busyStartInstall}
          onclick={() => (installModalGame = null)}
          class="ld-btn-ghost rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          取消
        </button>
        <button
          type="button"
          disabled={busyStartInstall ||
            loadingInstallSize ||
            Boolean(installSizeInfo && !installSizeInfo.space_sufficient)}
          onclick={handleConfirmStartInstall}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-50"
        >
          <Download class="h-3.5 w-3.5" />
          <span>
            {busyStartInstall
              ? "正在启动…"
              : installSizeInfo && !installSizeInfo.space_sufficient
                ? "空间不足 · 请换盘"
                : "开始下载安装"}
          </span>
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- ==================== Portaled Uninstall Confirmation Modal ==================== -->
{#if uninstallModalGame}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="卸载 Epic 游戏"
  >
    <button
      type="button"
      aria-label="关闭卸载弹窗"
      onclick={() => {
        if (!busyUninstall) uninstallModalGame = null;
      }}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-md max-h-[88vh] overflow-y-auto p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <Trash2 class="h-4 w-4 text-danger shrink-0" />
            <h3 class="text-sm font-bold text-ink truncate">
              卸载《{resolveDisplayTitle(uninstallModalGame)}》
            </h3>
          </div>
          {#if hasDistinctZhTitle(uninstallModalGame)}
            <p class="text-xs text-ink-muted mt-0.5 pl-6 truncate">
              {uninstallModalGame.app_title}
            </p>
          {/if}
        </div>
        <button
          type="button"
          disabled={busyUninstall}
          onclick={() => (uninstallModalGame = null)}
          aria-label="关闭"
          class="rounded-lg p-1 text-ink-subtle hover:text-ink cursor-pointer disabled:opacity-50"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <p class="text-xs text-ink-muted leading-relaxed">
        将删除本地游戏安装文件（约
        <span class="font-mono text-ink">
          {uninstallModalGame.install_size_bytes > 0
            ? formatBytes(uninstallModalGame.install_size_bytes)
            : "未知体积"}
        </span>
        ），不会影响您的 Epic 账号所有权，后续随时可重新下载。
      </p>

      {#if uninstallModalGame.in_steam}
        <div class="ld-sub-tile p-3 space-y-2 text-xs">
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={uninstallRemoveSteam} class="accent-accent" />
            <span class="text-ink">同时从 Steam 游戏库移除快捷方式与封面图</span>
          </label>
          {#if uninstallRemoveSteam}
            <label class="flex items-center gap-2 pl-5 text-xs text-ink-muted cursor-pointer">
              <input type="checkbox" bind:checked={uninstallRestartSteam} class="accent-accent" />
              <span>移除后重启 Steam 生效</span>
            </label>
          {/if}
        </div>
      {/if}

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={() => (uninstallModalGame = null)}
          class="ld-btn-ghost rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          disabled={busyUninstall}
          onclick={handleConfirmUninstall}
          class="rounded-xl bg-danger text-white px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60"
        >
          {busyUninstall ? "卸载中…" : "确认卸载"}
        </button>
      </div>
    </div>
  </div>
{/if}
