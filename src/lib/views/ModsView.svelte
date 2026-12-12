<script lang="ts">
  import { onMount } from "svelte";
  import { portal } from "../portal";
  import {
    AlertTriangle,
    Archive,
    ArrowDown,
    ArrowUp,
    BookOpen,
    Check,
    CheckCircle2,
    Copy,
    Download,
    ExternalLink,
    FileCode,
    Folder,
    FolderOpen,
    Gamepad2,
    HardDrive,
    Info,
    Layers,
    Package,
    PackageCheck,
    RefreshCw,
    Search,
    ShieldAlert,
    ShieldCheck,
    Sparkles,
    Trash2,
    Upload,
    Wrench,
    X,
  } from "lucide-svelte";
  import { revealInFileManager } from "../api";
  import { formatBytes, formatTimeShort } from "../format";
  import {
    getLegitimateModSources,
    inspectModSource,
    installModFromSource,
    openModExternalUrl,
    pickModSourcePath,
    scanDownloadModCandidates,
    scanModdableGames,
    setModEnabled,
    setModPriority,
    uninstallMod,
    type DownloadModCandidate,
    type LegitimateModSourcesReport,
    type ModdableGameView,
    type ModItemView,
    type ModManagerOverview,
    type ModSourceInspection,
  } from "../mods_api";
  import { toast } from "../toast.svelte";

  interface Props {
    onNavigateGameMode?: () => void;
  }

  let { onNavigateGameMode }: Props = $props();

  type ModsSubTab = "games" | "import" | "sources";

  let subTab = $state<ModsSubTab>("games");

  // Overview & Games State
  let overview = $state<ModManagerOverview | null>(null);
  let loadingOverview = $state(true);
  let selectedAppid = $state<string | null>(null);
  let gameSearch = $state("");
  let onlyModdedGames = $state(false);

  // Per-mod mutation busy state
  let busyModId = $state<string | null>(null);
  let copiedKey = $state<string | null>(null);
  let showLaunchGuide = $state(false);

  // Uninstall modal
  let uninstallTarget = $state<{ appid: string; gameName: string; mod: ModItemView } | null>(null);
  let uninstalling = $state(false);

  // Import & Auto-Detect State
  let downloads = $state<DownloadModCandidate[]>([]);
  let loadingDownloads = $state(false);
  let downloadsLoadedOnce = $state(false);
  let sourcePathInput = $state("");
  let inspecting = $state(false);
  let inspection = $state<ModSourceInspection | null>(null);

  // Editable install form state (populated from inspection or manual override)
  let installAppid = $state("");
  let installModName = $state("");
  let installModType = $state("generic");
  let installTargetRoot = $state("");
  let installTargetRelDir = $state("");
  let installStripPrefix = $state<string | null>(null);
  let installEnableNow = $state(true);
  let installNotes = $state("");
  let installing = $state(false);

  // Legitimate Sources Guide State
  let sourcesReport = $state<LegitimateModSourcesReport | null>(null);
  let loadingSources = $state(false);
  let sourcesLoadedOnce = $state(false);

  // Derived collections
  let games = $derived(overview?.games ?? []);

  let filteredGames = $derived.by(() => {
    const q = gameSearch.trim().toLowerCase();
    return games.filter((g) => {
      if (onlyModdedGames && g.total_mods === 0) return false;
      if (!q) return true;
      return (
        g.name.toLowerCase().includes(q) ||
        (g.cn_name?.toLowerCase().includes(q) ?? false) ||
        g.appid.includes(q) ||
        g.engine_label.toLowerCase().includes(q)
      );
    });
  });

  let selectedGame = $derived.by<ModdableGameView | null>(() => {
    if (games.length === 0) return null;
    if (selectedAppid) {
      const hit = games.find((g) => g.appid === selectedAppid);
      if (hit) return hit;
    }
    return filteredGames[0] ?? games[0] ?? null;
  });

  let selectedInstallGame = $derived.by<ModdableGameView | null>(() => {
    if (!installAppid) return null;
    return games.find((g) => g.appid === installAppid) ?? null;
  });

  let selectedCandidate = $derived.by(() => {
    if (!inspection || !installAppid) return null;
    return inspection.candidates.find((c) => c.appid === installAppid) ?? null;
  });

  let installPreviewFullPath = $derived.by(() => {
    const root = installTargetRoot.trim().replace(/[\\/]+$/, "");
    const rel = installTargetRelDir.trim().replace(/^\/+|\/+$/g, "");
    if (!root) return "";
    return rel ? `${root}/${rel}` : root;
  });

  function gameDisplayName(g: { name: string; cn_name: string | null }): string {
    return g.cn_name?.trim() || g.name;
  }

  function confidenceBadgeMeta(confidence: string): { label: string; cls: string } {
    if (confidence === "high") {
      return {
        label: "高置信度自动匹配",
        cls: "bg-emerald-500/12 border-emerald-500/30 text-ok",
      };
    }
    if (confidence === "medium") {
      return {
        label: "疑似匹配 · 请核对",
        cls: "bg-amber-500/12 border-amber-500/30 text-warn",
      };
    }
    return {
      label: "需手动选择游戏/目录",
      cls: "bg-panel-alt border-border-strong text-ink-muted",
    };
  }

  function deployMethodLabel(method: string): string {
    if (method === "hardlink") return "硬链接 (0 额外空间)";
    if (method === "copy") return "安全复制";
    return "仅暂存";
  }

  function modTypeLabel(mt: string): string {
    switch (mt) {
      case "ue_pak":
        return "UE Pak";
      case "ue4ss":
        return "UE4SS";
      case "cyberpunk_root":
      case "cyberpunk_archive":
        return "2077 模组";
      case "re_natives":
        return "RE Natives";
      case "reframework":
        return "REFramework";
      case "mhw_nativepc":
        return "MHW nativePC";
      case "stardew_smapi":
        return "SMAPI";
      case "bg3_pak":
        return "BG3 LSPK";
      case "unity_bepinex":
        return "BepInEx";
      case "balatro_lovely":
      case "balatro_smods":
        return "Balatro";
      case "bethesda_data":
        return "Bethesda Data";
      case "elden_ring_me2":
        return "ModEngine2";
      default:
        return "通用模组";
    }
  }

  async function refreshOverview(showToast = false) {
    loadingOverview = true;
    try {
      const data = await scanModdableGames();
      overview = data;
      if (!selectedAppid && data.games.length > 0) {
        selectedAppid = data.games[0].appid;
      } else if (selectedAppid && !data.games.some((g) => g.appid === selectedAppid)) {
        selectedAppid = data.games[0]?.appid ?? null;
      }
      if (showToast) {
        toast.ok(`已扫描 ${data.total_games} 款游戏（${data.enabled_mods}/${data.total_mods} 个模组已启用）`);
      }
    } catch (e) {
      toast.error(`扫描 Steam 游戏与模组失败：${String(e)}`);
    } finally {
      loadingOverview = false;
    }
  }

  async function refreshDownloads(showToast = false) {
    loadingDownloads = true;
    try {
      downloads = await scanDownloadModCandidates();
      downloadsLoadedOnce = true;
      if (showToast) {
        toast.ok(`在 ~/Downloads 发现 ${downloads.length} 个可导入模组候选项`);
      }
    } catch (e) {
      toast.error(`扫描下载目录失败：${String(e)}`);
    } finally {
      loadingDownloads = false;
    }
  }

  async function refreshSources() {
    loadingSources = true;
    try {
      sourcesReport = await getLegitimateModSources();
      sourcesLoadedOnce = true;
    } catch (e) {
      toast.error(`加载正版模组指南失败：${String(e)}`);
    } finally {
      loadingSources = false;
    }
  }

  onMount(() => {
    refreshOverview(false);
    refreshDownloads(false);
  });

  function switchSubTab(next: ModsSubTab) {
    subTab = next;
    if (next === "import" && !downloadsLoadedOnce && !loadingDownloads) {
      refreshDownloads(false);
    }
    if (next === "sources" && !sourcesLoadedOnce && !loadingSources) {
      refreshSources();
    }
  }

  function jumpToImportForGame(game: ModdableGameView) {
    installAppid = game.appid;
    installTargetRoot = game.install_path;
    installTargetRelDir = game.default_mod_rel_dir;
    switchSubTab("import");
  }

  async function copyText(key: string, value: string, label: string) {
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
      toast.ok(`已复制${label}`);
      setTimeout(() => {
        if (copiedKey === key) copiedKey = null;
      }, 2200);
    } catch {
      toast.warn(`剪贴板受限，请手动复制：${value}`);
    }
  }

  async function handleRevealFolder(path: string, label: string) {
    try {
      const msg = await revealInFileManager(path);
      toast.info(msg || `已打开${label}`);
    } catch (e) {
      toast.error(`打开${label}失败：${String(e)}`);
    }
  }

  async function handleOpenUrl(url: string, label: string) {
    try {
      const msg = await openModExternalUrl(url);
      toast.info(msg || `已打开 ${label}`);
    } catch (e) {
      toast.error(`无法打开 ${label}：${String(e)}`);
    }
  }

  async function handleToggleMod(game: ModdableGameView, mod: ModItemView) {
    if (busyModId || game.is_running) return;
    busyModId = mod.id;
    try {
      const res = await setModEnabled(game.appid, mod.id, !mod.enabled);
      toast.ok(res.message);
      await refreshOverview(false);
    } catch (e) {
      toast.error(`切换模组开关失败：${String(e)}`);
    } finally {
      busyModId = null;
    }
  }

  async function handleAdjustPriority(game: ModdableGameView, mod: ModItemView, delta: number) {
    if (busyModId || game.is_running) return;
    busyModId = mod.id;
    try {
      const res = await setModPriority(game.appid, mod.id, mod.priority + delta);
      toast.ok(res.message);
      await refreshOverview(false);
    } catch (e) {
      toast.error(`调整模组优先级失败：${String(e)}`);
    } finally {
      busyModId = null;
    }
  }

  async function confirmUninstall() {
    if (!uninstallTarget || uninstalling) return;
    uninstalling = true;
    try {
      const res = await uninstallMod(uninstallTarget.appid, uninstallTarget.mod.id);
      toast.ok(res.message);
      uninstallTarget = null;
      await refreshOverview(false);
    } catch (e) {
      toast.error(`卸载模组失败：${String(e)}`);
    } finally {
      uninstalling = false;
    }
  }

  async function handlePickSource(pickFolder: boolean) {
    try {
      const picked = await pickModSourcePath(pickFolder);
      if (picked) {
        sourcePathInput = picked;
        await runInspect(picked);
      }
    } catch (e) {
      toast.warn(`${String(e)}`);
    }
  }

  async function runInspect(pathOverride?: string) {
    const targetPath = (pathOverride ?? sourcePathInput).trim();
    if (!targetPath) {
      toast.warn("请先选择或输入模组压缩包 / 文件 / 文件夹路径");
      return;
    }
    sourcePathInput = targetPath;
    inspecting = true;
    try {
      const res = await inspectModSource(targetPath);
      inspection = res;
      installModName = res.suggested_mod_name;
      installModType = res.mod_type;
      installStripPrefix = res.strip_prefix;
      installNotes = "";
      installEnableNow = true;

      if (res.candidates.length > 0) {
        const top = res.candidates[0];
        installAppid = top.appid;
        installTargetRoot = top.target_root;
        installTargetRelDir = top.target_rel_dir;
      } else if (games.length > 0) {
        const fallback = games[0];
        installAppid = fallback.appid;
        installTargetRoot = fallback.install_path;
        installTargetRelDir = fallback.default_mod_rel_dir;
      }
    } catch (e) {
      toast.error(`自动识别失败：${String(e)}`);
    } finally {
      inspecting = false;
    }
  }

  function handleSelectInstallGame(nextAppid: string) {
    installAppid = nextAppid;
    const cand = inspection?.candidates.find((c) => c.appid === nextAppid);
    if (cand) {
      installTargetRoot = cand.target_root;
      installTargetRelDir = cand.target_rel_dir;
      installModType = cand.mod_type;
      return;
    }
    const g = games.find((x) => x.appid === nextAppid);
    if (g) {
      installTargetRoot = g.install_path;
      installTargetRelDir = g.default_mod_rel_dir;
    }
  }

  function applyTargetPreset(preset: "default" | "game_root" | "ue_mods" | "proton_c") {
    const g = selectedInstallGame;
    if (!g) return;
    if (preset === "game_root") {
      installTargetRoot = g.install_path;
      installTargetRelDir = "";
    } else if (preset === "ue_mods") {
      installTargetRoot = g.install_path;
      installTargetRelDir = g.ue_subdir ? `${g.ue_subdir}/Content/Paks/~mods` : "Content/Paks/~mods";
    } else if (preset === "proton_c" && g.proton_drive_c) {
      installTargetRoot = g.proton_drive_c;
      installTargetRelDir = g.default_mod_rel_dir.startsWith("users/")
        ? g.default_mod_rel_dir
        : "users/steamuser/AppData/Local";
    } else {
      installTargetRoot = g.install_path;
      installTargetRelDir = g.default_mod_rel_dir;
    }
  }

  async function handleConfirmInstall() {
    if (!inspection || installing) return;
    if (!installAppid || !installTargetRoot.trim()) {
      toast.warn("请先选择目标 Steam 游戏与有效的部署目录");
      return;
    }
    installing = true;
    try {
      const res = await installModFromSource({
        source_path: inspection.source_path,
        appid: installAppid,
        mod_name: installModName.trim() || inspection.suggested_mod_name,
        mod_type: installModType || inspection.mod_type,
        target_root: installTargetRoot.trim(),
        target_rel_dir: installTargetRelDir.trim(),
        strip_prefix: installStripPrefix,
        dll_overrides: inspection.detected_dll_overrides,
        enable_after_install: installEnableNow,
        notes: installNotes.trim(),
      });
      if (res.staged_only_game_running) {
        toast.warn(res.message);
      } else {
        toast.ok(res.message);
      }
      selectedAppid = res.appid;
      inspection = null;
      sourcePathInput = "";
      await refreshOverview(false);
      subTab = "games";
    } catch (e) {
      toast.error(`安装模组失败：${String(e)}`);
    } finally {
      installing = false;
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && uninstallTarget && !uninstalling) {
      uninstallTarget = null;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4 min-w-0">
  <!-- Header & 3-Tab Switcher -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0">
      <div class="flex flex-wrap items-center gap-2">
        <h1 class="text-lg font-semibold tracking-tight text-ink">模组管理</h1>
        {#if overview}
          <span class="inline-flex items-center gap-1 rounded-md bg-accent-soft border border-accent/25 px-2 py-0.5 font-mono text-[10px] font-medium text-accent tabular-nums">
            已识别 {overview.total_games} 款游戏
          </span>
          <span class="inline-flex items-center gap-1 rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.5 font-mono text-[10px] font-medium text-ok tabular-nums">
            {overview.enabled_mods} / {overview.total_mods} 启用
          </span>
        {/if}
      </div>
      <p class="text-xs text-ink-muted mt-0.5">
        傻瓜式自动识别压缩包与游戏引擎、硬链接零额外空间部署、原版无损备份，与游戏模式「LinDeck 助手」实时互通
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-2 shrink-0">
      <button
        type="button"
        disabled={loadingOverview}
        onclick={() => refreshOverview(true)}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RefreshCw class="h-3.5 w-3.5 {loadingOverview ? 'animate-spin' : ''}" />
        <span>刷新</span>
      </button>

      <div class="ld-seg inline-flex flex-wrap items-center gap-1" role="tablist" aria-label="模组管理功能切换">
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "games"}
          onclick={() => switchSubTab("games")}
          class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'games'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <PackageCheck class="h-3.5 w-3.5 {subTab === 'games' ? 'text-accent' : ''}" />
          <span>我的游戏模组</span>
          {#if overview}
            <span class="rounded-full bg-panel-alt px-1.5 font-mono text-[10px] text-ink-muted tabular-nums">
              {overview.total_mods}
            </span>
          {/if}
        </button>

        <button
          type="button"
          role="tab"
          aria-selected={subTab === "import"}
          onclick={() => switchSubTab("import")}
          class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'import'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <Upload class="h-3.5 w-3.5 {subTab === 'import' ? 'text-accent' : ''}" />
          <span>导入与自动识别</span>
          {#if downloads.length > 0}
            <span class="rounded-full bg-accent-soft px-1.5 font-mono text-[10px] font-semibold text-accent tabular-nums">
              {downloads.length}
            </span>
          {/if}
        </button>

        <button
          type="button"
          role="tab"
          aria-selected={subTab === "sources"}
          onclick={() => switchSubTab("sources")}
          class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {subTab === 'sources'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <BookOpen class="h-3.5 w-3.5 {subTab === 'sources' ? 'text-accent' : ''}" />
          <span>去哪找模组</span>
        </button>
      </div>
    </div>
  </div>

  <!-- LinDeck Companion Game Mode Bridge Banner -->
  <section class="ld-glass-card px-4 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
    <div class="flex items-center gap-2.5 min-w-0">
      <div class="rounded-xl p-2 bg-accent-soft text-accent shrink-0">
        <Gamepad2 class="h-4 w-4" />
      </div>
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-xs font-semibold text-ink">游戏模式快捷开关联动 · LinDeck 助手</span>
          {#if overview?.decky_companion_installed}
            <span class="inline-flex items-center gap-1 rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.2 text-[10px] font-medium text-ok">
              <CheckCircle2 class="h-3 w-3" />
              已安装 Decky 伴侣插件
            </span>
          {:else}
            <span class="inline-flex items-center gap-1 rounded-md bg-amber-500/12 border border-amber-500/25 px-2 py-0.2 text-[10px] font-medium text-warn">
              可一键安装至游戏模式
            </span>
          {/if}
        </div>
        <p class="text-[11px] text-ink-muted truncate">
          桌面端用 LinDeck 一键识别导入，切回游戏模式按 <code class="font-mono text-ink">...</code> 打开「LinDeck 助手 → 模组开关」即可毫秒级启停模组（共享注册表与安全锁）。
        </p>
      </div>
    </div>

    {#if onNavigateGameMode}
      <button
        type="button"
        onclick={onNavigateGameMode}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer shrink-0"
      >
        <Sparkles class="h-3.5 w-3.5 text-accent" />
        <span>前往插件商店</span>
      </button>
    {:else}
      <span class="text-[11px] text-ink-subtle shrink-0">
        在左侧「游戏模式与插件」安装 LinDeck 助手
      </span>
    {/if}
  </section>

  <!-- ==================== SUB-TAB 1: 我的游戏模组 ==================== -->
  {#if subTab === "games"}
    <div class="grid grid-cols-1 lg:grid-cols-12 gap-4 min-w-0 items-start">
      <!-- Left: Installed Steam Games List -->
      <section class="ld-glass-card p-3.5 space-y-3 lg:col-span-5 min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative flex-1 min-w-[150px]">
            <Search class="h-3.5 w-3.5 text-ink-subtle absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              bind:value={gameSearch}
              placeholder="搜索已装游戏、中文名或 AppID..."
              class="w-full rounded-xl bg-panel-alt border border-border pl-8 pr-3 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
            />
          </div>
          <button
            type="button"
            onclick={() => (onlyModdedGames = !onlyModdedGames)}
            class="rounded-xl px-2.5 py-1.5 text-[11px] font-medium border cursor-pointer shrink-0 transition-colors {onlyModdedGames
              ? 'bg-accent-soft border-accent/40 text-accent'
              : 'bg-panel-alt border-border text-ink-muted hover:text-ink'}"
          >
            仅看有模组
          </button>
        </div>

        {#if loadingOverview && games.length === 0}
          <div class="ld-sub-tile p-6 text-center text-xs text-ink-muted">
            正在扫描内置 SSD 与 microSD 卡的 Steam 游戏库...
          </div>
        {:else if filteredGames.length === 0}
          <div class="ld-sub-tile p-6 text-center space-y-2">
            <p class="text-xs font-medium text-ink">未找到匹配的 Steam 游戏</p>
            <p class="text-[11px] text-ink-muted">
              {onlyModdedGames ? "当前筛选下暂无已装模组的游戏，可取消「仅看有模组」或先导入模组。" : "请确认 Steam 游戏已安装或外置 microSD 卡已挂载。"}
            </p>
          </div>
        {:else}
          <div class="space-y-2 max-h-[540px] overflow-y-auto pr-0.5">
            {#each filteredGames as game, idx (`${game.appid}:${idx}`)}
              {@const isSelected = selectedGame?.appid === game.appid}
              <button
                type="button"
                onclick={() => {
                  selectedAppid = game.appid;
                  showLaunchGuide = false;
                }}
                class="w-full text-left rounded-xl p-3 border transition-all cursor-pointer min-w-0 {isSelected
                  ? 'bg-accent-soft/70 border-accent/50 shadow-sm'
                  : 'ld-sub-tile hover:border-border-strong'}"
              >
                <div class="flex items-start justify-between gap-2 min-w-0">
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5 min-w-0">
                      <span class="text-xs font-semibold text-ink truncate">
                        {gameDisplayName(game)}
                      </span>
                      {#if game.is_running}
                        <span class="rounded bg-amber-500/18 border border-amber-500/35 px-1.5 py-0.2 text-[10px] font-medium text-warn shrink-0">
                          运行中
                        </span>
                      {/if}
                    </div>
                    {#if game.cn_name}
                      <p class="text-[11px] text-ink-subtle truncate">{game.name}</p>
                    {/if}
                  </div>

                  <span
                    class="rounded-lg px-2 py-0.5 font-mono text-[10px] font-semibold tabular-nums shrink-0 border {game.enabled_mods > 0
                      ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                      : 'bg-panel-alt border-border text-ink-muted'}"
                  >
                    {game.enabled_mods}/{game.total_mods} 模组
                  </span>
                </div>

                <div class="mt-2 flex flex-wrap items-center gap-1.5 text-[10px]">
                  <span
                    class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 border {game.sd_card_unmounted
                      ? 'bg-rose-500/12 border-rose-500/30 text-danger'
                      : game.is_removable_lib
                        ? 'bg-sky-500/10 border-sky-500/25 text-accent'
                        : 'bg-panel-alt border-border text-ink-muted'}"
                  >
                    <HardDrive class="h-2.5 w-2.5" />
                    {game.sd_card_unmounted ? "SD 卡未插入" : game.is_removable_lib ? "microSD 卡" : "内置 SSD"}
                  </span>

                  <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-ink-muted">
                    {game.engine_label}
                  </span>

                  {#if game.recommended_launch_options.required}
                    <span
                      class="rounded-md px-1.5 py-0.5 border font-medium {game.recommended_launch_options.is_configured_in_steam
                        ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                        : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
                    >
                      {game.recommended_launch_options.is_configured_in_steam ? "启动项就绪 ✓" : "需加启动项"}
                    </span>
                  {/if}

                  {#if game.conflict_count > 0}
                    <span class="rounded-md bg-amber-500/12 border border-amber-500/30 px-1.5 py-0.5 text-warn font-medium">
                      {game.conflict_count} 处冲突
                    </span>
                  {/if}
                </div>
              </button>
            {/each}
          </div>
        {/if}
      </section>

      <!-- Right: Selected Game Details & Mod Controls -->
      <section class="lg:col-span-7 space-y-3.5 min-w-0">
        {#if !selectedGame}
          <div class="ld-glass-card p-8 text-center space-y-2">
            <Package class="h-8 w-8 text-ink-subtle mx-auto" />
            <p class="text-sm font-medium text-ink">请先在左侧选择一款已安装的 Steam 游戏</p>
            <p class="text-xs text-ink-muted">也可直接切换至「导入与自动识别」导入下载好的模组压缩包</p>
          </div>
        {:else}
          {@const activeGame = selectedGame}
          <!-- Game Header Card -->
          <div class="ld-glass-card p-4 space-y-3 min-w-0">
            <div class="flex flex-wrap items-start justify-between gap-3">
              <div class="min-w-0">
                <div class="flex flex-wrap items-center gap-2">
                  <h2 class="text-base font-semibold text-ink truncate">
                    {gameDisplayName(activeGame)}
                  </h2>
                  <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-[10px] text-ink-muted">
                    AppID {activeGame.appid}
                  </span>
                  <span class="rounded-md bg-accent-soft border border-accent/25 px-2 py-0.5 text-[10px] font-medium text-accent">
                    {activeGame.engine_label}
                  </span>
                </div>
                <p class="text-[11px] text-ink-subtle font-mono mt-1 break-all">
                  {activeGame.default_mod_full_dir || activeGame.install_path}
                </p>
              </div>

              <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onclick={() => handleRevealFolder(activeGame.install_path, "游戏根目录")}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                >
                  <FolderOpen class="h-3.5 w-3.5" />
                  <span>游戏目录</span>
                </button>
                <button
                  type="button"
                  onclick={() =>
                    handleRevealFolder(
                      activeGame.default_mod_full_dir || activeGame.install_path,
                      "Mod 目录",
                    )}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                >
                  <Folder class="h-3.5 w-3.5" />
                  <span>Mod 目录</span>
                </button>
                {#if activeGame.workshop_supported && activeGame.workshop_url}
                  {@const workshopUrl = activeGame.workshop_url}
                  <button
                    type="button"
                    onclick={() =>
                      handleOpenUrl(workshopUrl, `${gameDisplayName(activeGame)} 创意工坊`)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                  >
                    <ExternalLink class="h-3.5 w-3.5 text-accent" />
                    <span>创意工坊</span>
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => jumpToImportForGame(activeGame)}
                  class="ld-btn-pri inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-[11px] font-semibold cursor-pointer"
                >
                  <Upload class="h-3.5 w-3.5" />
                  <span>导入模组</span>
                </button>
              </div>
            </div>

            <!-- Running-game lock warning -->
            {#if activeGame.is_running}
              <div class="rounded-xl bg-amber-500/12 border border-amber-500/35 px-3 py-2 flex items-start gap-2 text-xs text-warn">
                <AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
                <span>检测到该游戏正在运行中：为防止游戏崩溃或损坏文件，已暂时锁定模组开关、排序与卸载操作，请先退出游戏。</span>
              </div>
            {/if}

            <!-- Missing Proton prefix notice -->
            {#if activeGame.missing_proton_prefix}
              <div class="rounded-xl bg-amber-500/10 border border-amber-500/30 px-3 py-2 flex items-start gap-2 text-[11px] text-warn">
                <Info class="h-4 w-4 shrink-0 mt-0.5" />
                <span>尚未检测到该游戏的 Proton 兼容目录（drive_c），请先通过 Steam 启动一次游戏后再导入 AppData 类模组。</span>
              </div>
            {/if}

            <!-- WINEDLLOVERRIDES Launch Option Helper -->
            {#if activeGame.recommended_launch_options.required}
              {@const rec = activeGame.recommended_launch_options}
              <div
                class="ld-sub-tile p-3 space-y-2 border {rec.is_configured_in_steam
                  ? 'border-emerald-500/30'
                  : 'border-amber-500/35'}"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex items-center gap-1.5 text-xs font-semibold {rec.is_configured_in_steam ? 'text-ok' : 'text-warn'}">
                    {#if rec.is_configured_in_steam}
                      <CheckCircle2 class="h-4 w-4 shrink-0" />
                      <span>Steam 启动选项已就绪（Proton 升级不丢失）</span>
                    {:else}
                      <Wrench class="h-4 w-4 shrink-0" />
                      <span>需添加 Steam 启动选项以加载钩子 DLL / 参数</span>
                    {/if}
                  </div>

                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      onclick={() => (showLaunchGuide = !showLaunchGuide)}
                      class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] cursor-pointer"
                    >
                      {showLaunchGuide ? "收起步骤" : "3 步教程"}
                    </button>
                    <button
                      type="button"
                      onclick={() =>
                        copyText(`launch-${activeGame.appid}`, rec.recommended_string, "Steam 启动选项")}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-semibold cursor-pointer"
                    >
                      {#if copiedKey === `launch-${activeGame.appid}`}
                        <Check class="h-3 w-3" />
                        <span>已复制</span>
                      {:else}
                        <Copy class="h-3 w-3" />
                        <span>一键复制启动项</span>
                      {/if}
                    </button>
                  </div>
                </div>

                <div class="rounded-lg bg-panel px-2.5 py-1.5 border border-border font-mono text-[11px] text-ink select-all break-all">
                  {rec.recommended_string}
                </div>

                {#if !rec.is_configured_in_steam && rec.missing_items.length > 0}
                  <div class="flex flex-wrap items-center gap-1.5 text-[10px] text-ink-muted">
                    <span>Steam 当前未检测到：</span>
                    {#each rec.missing_items as miss}
                      <span class="rounded bg-amber-500/15 px-1.5 py-0.2 font-mono text-warn">
                        {miss}
                      </span>
                    {/each}
                  </div>
                {/if}

                {#if showLaunchGuide && rec.guide_steps.length > 0}
                  <ol class="list-decimal list-inside space-y-1 text-[11px] text-ink-muted pt-1 border-t border-border">
                    {#each rec.guide_steps as step}
                      <li>{step}</li>
                    {/each}
                  </ol>
                {/if}
              </div>
            {/if}
          </div>

          <!-- Managed Mods List for Selected Game -->
          <div class="ld-glass-card p-4 space-y-3 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <Layers class="h-4 w-4 text-accent" />
                <h3 class="text-xs font-semibold text-ink">
                  已安装模组 ({activeGame.enabled_mods} / {activeGame.total_mods} 已启用)
                </h3>
              </div>
              <span class="text-[11px] text-ink-subtle">
                优先级数值越高，文件冲突时越优先覆盖（支持无损还原原版）
              </span>
            </div>

            {#if activeGame.mods.length === 0}
              <div class="ld-sub-tile p-7 text-center space-y-2.5">
                <Archive class="h-7 w-7 text-ink-subtle mx-auto" />
                <p class="text-xs font-medium text-ink">该游戏尚未通过 LinDeck 安装模组</p>
                <p class="text-[11px] text-ink-muted">
                  从 Nexus / Thunderstore / 社区下载 .zip / .7z / .rar / .pak 后，即可自动识别并安全部署。
                </p>
                <div class="pt-1">
                  <button
                    type="button"
                    onclick={() => jumpToImportForGame(activeGame)}
                    class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold cursor-pointer"
                  >
                    <Upload class="h-3.5 w-3.5" />
                    <span>去导入第一个模组</span>
                  </button>
                </div>
              </div>
            {:else}
              <div class="space-y-2.5">
                {#each activeGame.mods as mod (mod.id)}
                  {@const isBusy = busyModId === mod.id}
                  <div
                    class="ld-sub-tile p-3 space-y-2 border transition-colors {mod.enabled
                      ? 'border-border-strong'
                      : 'border-border opacity-85'}"
                  >
                    <div class="flex flex-wrap items-start justify-between gap-2.5">
                      <div class="min-w-0 flex-1 space-y-1">
                        <div class="flex flex-wrap items-center gap-1.5">
                          <span class="text-xs font-semibold text-ink break-words">
                            {mod.name}
                          </span>
                          <span class="rounded bg-panel border border-border px-1.5 py-0.2 text-[10px] text-ink-muted">
                            {modTypeLabel(mod.mod_type)}
                          </span>
                          <span class="rounded bg-panel border border-border px-1.5 py-0.2 font-mono text-[10px] text-ink-subtle">
                            优先级 {mod.priority}
                          </span>
                          {#each mod.dll_overrides as dll}
                            <span class="rounded bg-accent-soft border border-accent/25 px-1.5 py-0.2 font-mono text-[10px] text-accent">
                              {dll}.dll
                            </span>
                          {/each}
                        </div>

                        <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-ink-muted">
                          <span>{mod.file_count} 个文件 · {formatBytes(mod.total_bytes)}</span>
                          <span>{deployMethodLabel(mod.deploy_method)}</span>
                          <span class="truncate max-w-[260px]" title={mod.source_archive}>
                            来源：{mod.source_archive}
                          </span>
                        </div>

                        {#if mod.notes}
                          <p class="text-[11px] text-ink-subtle leading-snug">{mod.notes}</p>
                        {/if}

                        {#if mod.conflict_file_count > 0}
                          <div class="inline-flex flex-wrap items-center gap-1 rounded-lg bg-amber-500/12 border border-amber-500/30 px-2 py-0.5 text-[10px] text-warn">
                            <AlertTriangle class="h-3 w-3 shrink-0" />
                            <span>
                              与 {mod.conflicting_mod_names.join("、")} 存在 {mod.conflict_file_count} 个同名文件冲突（可调优先级决定胜出方）
                            </span>
                          </div>
                        {/if}
                      </div>

                      <!-- Controls: Priority Up/Down, Uninstall, Toggle Switch -->
                      <div class="flex items-center gap-1.5 shrink-0">
                        <button
                          type="button"
                          title="提高优先级 (+10)"
                          aria-label="提高优先级"
                          disabled={isBusy || activeGame.is_running}
                          onclick={() => handleAdjustPriority(activeGame, mod, 10)}
                          class="ld-btn-ghost rounded-lg p-1.5 cursor-pointer disabled:opacity-40"
                        >
                          <ArrowUp class="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          title="降低优先级 (-10)"
                          aria-label="降低优先级"
                          disabled={isBusy || activeGame.is_running}
                          onclick={() => handleAdjustPriority(activeGame, mod, -10)}
                          class="ld-btn-ghost rounded-lg p-1.5 cursor-pointer disabled:opacity-40"
                        >
                          <ArrowDown class="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          title="卸载此模组并还原原版备份"
                          aria-label="卸载模组"
                          disabled={isBusy || activeGame.is_running}
                          onclick={() =>
                            (uninstallTarget = {
                              appid: activeGame.appid,
                              gameName: gameDisplayName(activeGame),
                              mod,
                            })}
                          class="ld-btn-ghost rounded-lg p-1.5 text-ink-muted hover:text-danger cursor-pointer disabled:opacity-40"
                        >
                          <Trash2 class="h-3.5 w-3.5" />
                        </button>

                        <button
                          type="button"
                          role="switch"
                          aria-checked={mod.enabled}
                          aria-label={mod.enabled ? `停用 ${mod.name}` : `启用 ${mod.name}`}
                          disabled={isBusy || activeGame.is_running}
                          onclick={() => handleToggleMod(activeGame, mod)}
                          class="ld-switch relative inline-flex h-5 w-9 items-center rounded-full p-0.5 cursor-pointer disabled:opacity-45 ml-1"
                        >
                          <span
                            class="inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {mod.enabled
                              ? 'translate-x-4'
                              : 'translate-x-0'}"
                          ></span>
                        </button>
                      </div>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      </section>
    </div>

  <!-- ==================== SUB-TAB 2: 导入与自动识别 ==================== -->
  {:else if subTab === "import"}
    <div class="space-y-4 min-w-0">
      <!-- Source Picker Bar -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 class="text-xs font-semibold text-ink">选择本地模组压缩包、单文件或已解压文件夹</h2>
            <p class="text-[11px] text-ink-muted">
              支持 .zip / .7z / .rar / .tar.gz / 散装 .pak / .dll / .archive / .esp 及文件夹，自动剥离套娃目录与 __MACOSX 垃圾
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-1.5 shrink-0">
            <button
              type="button"
              onclick={() => handlePickSource(false)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
            >
              <Archive class="h-3.5 w-3.5 text-accent" />
              <span>选择压缩包/文件</span>
            </button>
            <button
              type="button"
              onclick={() => handlePickSource(true)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>选择文件夹</span>
            </button>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <input
            type="text"
            bind:value={sourcePathInput}
            onkeydown={(e) => {
              if (e.key === "Enter") runInspect();
            }}
            placeholder="粘贴路径（例如 /home/deck/Downloads/Wukong_Mod.zip）或直接点击下方下载目录候选..."
            class="flex-1 min-w-[220px] rounded-xl bg-panel-alt border border-border px-3 py-2 font-mono text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
          />
          <button
            type="button"
            disabled={inspecting}
            onclick={() => runInspect()}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-55 shrink-0"
          >
            <Sparkles class="h-3.5 w-3.5" />
            <span>{inspecting ? "正在分析特征..." : "自动识别"}</span>
          </button>
        </div>
      </section>

      <div class="grid grid-cols-1 lg:grid-cols-12 gap-4 min-w-0 items-start">
        <!-- Left: ~/Downloads Candidate Scanner -->
        <section class="ld-glass-card p-4 space-y-3 lg:col-span-5 min-w-0">
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 min-w-0">
              <Download class="h-4 w-4 text-accent shrink-0" />
              <h3 class="text-xs font-semibold text-ink truncate">扫描下载目录 (~/Downloads)</h3>
            </div>
            <button
              type="button"
              disabled={loadingDownloads}
              onclick={() => refreshDownloads(true)}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] cursor-pointer disabled:opacity-50 shrink-0"
            >
              <RefreshCw class="h-3 w-3 {loadingDownloads ? 'animate-spin' : ''}" />
              <span>重新扫描</span>
            </button>
          </div>

          {#if loadingDownloads && downloads.length === 0}
            <div class="ld-sub-tile p-5 text-center text-xs text-ink-muted">
              正在扫描 ~/Downloads 中的压缩包与模组文件...
            </div>
          {:else if downloads.length === 0}
            <div class="ld-sub-tile p-5 text-center space-y-1.5">
              <p class="text-xs font-medium text-ink">下载目录暂未发现模组包</p>
              <p class="text-[11px] text-ink-muted">
                从浏览器下载 .zip / .7z / .rar / .pak 到 ~/Downloads 后点击「重新扫描」即可一键识别。
              </p>
            </div>
          {:else}
            <div class="space-y-2 max-h-[520px] overflow-y-auto pr-0.5">
              {#each downloads as cand (cand.path)}
                {@const isCurrent = inspection?.source_path === cand.path}
                <button
                  type="button"
                  disabled={inspecting}
                  onclick={() => runInspect(cand.path)}
                  class="w-full text-left rounded-xl p-3 border transition-all cursor-pointer disabled:opacity-60 min-w-0 {isCurrent
                    ? 'bg-accent-soft/70 border-accent/50'
                    : 'ld-sub-tile hover:border-border-strong'}"
                >
                  <div class="flex items-start justify-between gap-2 min-w-0">
                    <span class="text-xs font-medium text-ink break-all leading-snug">
                      {cand.name}
                    </span>
                    <span class="rounded bg-panel border border-border px-1.5 py-0.2 font-mono text-[10px] text-ink-muted shrink-0">
                      {cand.is_dir ? "文件夹" : formatBytes(cand.size_bytes)}
                    </span>
                  </div>
                  <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-[10px]">
                    <span class="rounded bg-panel-alt border border-border px-1.5 py-0.2 text-ink-muted">
                      {cand.quick_hint}
                    </span>
                    {#if cand.guessed_game_hint}
                      <span class="rounded bg-accent-soft border border-accent/25 px-1.5 py-0.2 font-medium text-accent">
                        疑似：{cand.guessed_game_hint}
                      </span>
                    {/if}
                    {#if cand.modified_at}
                      <span class="text-ink-subtle ml-auto font-mono">
                        {formatTimeShort(cand.modified_at)}
                      </span>
                    {/if}
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </section>

        <!-- Right: Inspection Result & Safe One-Click Install -->
        <section class="ld-glass-card p-4 space-y-3.5 lg:col-span-7 min-w-0">
          {#if !inspection}
            <div class="ld-sub-tile p-8 text-center space-y-3">
              <Sparkles class="h-8 w-8 text-accent mx-auto" />
              <div class="space-y-1">
                <p class="text-sm font-semibold text-ink">三步傻瓜式安全安装</p>
                <p class="text-xs text-ink-muted max-w-md mx-auto">
                  点击左侧下载目录里的任意模组包，或使用上方按钮选择本地压缩包/文件夹。LinDeck 会只读探测文件头魔数（LSPK / TES4 / SMAPI / UE Pak）并匹配你已安装的 Steam 游戏。
                </p>
              </div>
              <div class="grid grid-cols-1 sm:grid-cols-3 gap-2 text-left pt-2">
                <div class="rounded-xl bg-panel border border-border p-2.5 text-[11px]">
                  <p class="font-semibold text-ink">1. 自动去套娃</p>
                  <p class="text-ink-muted mt-0.5">剥离外层无用目录与 __MACOSX，杜绝 ~mods/~mods</p>
                </div>
                <div class="rounded-xl bg-panel border border-border p-2.5 text-[11px]">
                  <p class="font-semibold text-ink">2. 自动备份原版</p>
                  <p class="text-ink-muted mt-0.5">覆盖前自动保留原版文件，关闭或卸载一键还原</p>
                </div>
                <div class="rounded-xl bg-panel border border-border p-2.5 text-[11px]">
                  <p class="font-semibold text-ink">3. 零空间硬链接</p>
                  <p class="text-ink-muted mt-0.5">同盘硬链接秒切，完美兼容 SSD 与 microSD 卡</p>
                </div>
              </div>
            </div>
          {:else}
            {@const topConf = confidenceBadgeMeta(selectedCandidate?.confidence ?? "manual")}
            <!-- Inspection Header -->
            <div class="flex flex-wrap items-start justify-between gap-2 pb-2.5 border-b border-border">
              <div class="min-w-0">
                <div class="flex flex-wrap items-center gap-2">
                  <h3 class="text-sm font-semibold text-ink break-all">
                    {inspection.source_name}
                  </h3>
                  <span class="rounded-md border px-2 py-0.5 text-[10px] font-semibold {topConf.cls}">
                    {topConf.label}
                  </span>
                </div>
                <div class="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-ink-muted">
                  <span>{inspection.file_count} 个文件 · {formatBytes(inspection.total_bytes)}</span>
                  <span>识别类型：{modTypeLabel(inspection.mod_type)}</span>
                  {#if inspection.strip_prefix}
                    <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.2 font-mono text-[10px] text-ok">
                      已自动剥离包装层：{inspection.strip_prefix}/
                    </span>
                  {/if}
                </div>
              </div>

              <button
                type="button"
                onclick={() => (inspection = null)}
                aria-label="关闭识别面板"
                class="rounded-lg p-1 text-ink-subtle hover:bg-panel-alt hover:text-ink cursor-pointer shrink-0"
              >
                <X class="h-4 w-4" />
              </button>
            </div>

            <!-- Safety & Compatibility Warnings -->
            {#if inspection.warnings.length > 0}
              <div class="space-y-2">
                {#each inspection.warnings as warn}
                  <div
                    class="rounded-xl px-3 py-2 border flex items-start gap-2 text-[11px] {warn.level === 'danger'
                      ? 'bg-rose-500/12 border-rose-500/35 text-danger'
                      : warn.level === 'warn'
                        ? 'bg-amber-500/12 border-amber-500/35 text-warn'
                        : 'bg-accent-soft/60 border-accent/30 text-ink'}"
                  >
                    {#if warn.level === "danger"}
                      <ShieldAlert class="h-4 w-4 shrink-0 mt-0.5" />
                    {:else if warn.level === "warn"}
                      <AlertTriangle class="h-4 w-4 shrink-0 mt-0.5" />
                    {:else}
                      <Info class="h-4 w-4 shrink-0 mt-0.5 text-accent" />
                    {/if}
                    <div class="min-w-0">
                      <p class="font-semibold">{warn.title}</p>
                      <p class="opacity-90 mt-0.5 leading-snug break-words">{warn.detail}</p>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}

            <!-- Match Reason -->
            {#if selectedCandidate?.match_reason}
              <div class="ld-sub-tile px-3 py-2 text-[11px] text-ink-muted flex items-center gap-2">
                <CheckCircle2 class="h-3.5 w-3.5 text-ok shrink-0" />
                <span>{selectedCandidate.match_reason}</span>
              </div>
            {/if}

            <!-- Editable Target & Mod Metadata Form -->
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div class="space-y-1 min-w-0">
                <label for="mod-target-game" class="text-[11px] font-medium text-ink-muted">
                  目标已装 Steam 游戏（支持手动改选）
                </label>
                <select
                  id="mod-target-game"
                  value={installAppid}
                  onchange={(e) => handleSelectInstallGame((e.currentTarget as HTMLSelectElement).value)}
                  class="w-full rounded-xl bg-panel-alt border border-border px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  {#each inspection.candidates as c, idx (`${c.appid}:${idx}`)}
                    <option value={c.appid}>
                      {gameDisplayName({ name: c.game_name, cn_name: c.cn_name })} ({c.score >= 85 ? "推荐" : c.score >= 55 ? "候选" : "手动"} · AppID {c.appid})
                    </option>
                  {/each}
                  {#each games.filter((g) => !inspection?.candidates.some((c) => c.appid === g.appid)) as g, idx (`${g.appid}:${idx}`)}
                    <option value={g.appid}>
                      {gameDisplayName(g)} (手动 · AppID {g.appid})
                    </option>
                  {/each}
                </select>
              </div>

              <div class="space-y-1 min-w-0">
                <label for="mod-display-name" class="text-[11px] font-medium text-ink-muted">
                  模组显示名称
                </label>
                <input
                  id="mod-display-name"
                  type="text"
                  bind:value={installModName}
                  class="w-full rounded-xl bg-panel-alt border border-border px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                />
              </div>

              <div class="space-y-1 sm:col-span-2 min-w-0">
                <div class="flex flex-wrap items-center justify-between gap-1.5">
                  <label for="mod-target-rel" class="text-[11px] font-medium text-ink-muted">
                    相对部署子目录（留空则部署到目标根目录）
                  </label>
                  {#if selectedInstallGame}
                    <div class="flex flex-wrap items-center gap-1">
                      <button
                        type="button"
                        onclick={() => applyTargetPreset("default")}
                        class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted hover:text-ink cursor-pointer"
                      >
                        默认目录
                      </button>
                      <button
                        type="button"
                        onclick={() => applyTargetPreset("game_root")}
                        class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted hover:text-ink cursor-pointer"
                      >
                        游戏根目录
                      </button>
                      {#if selectedInstallGame.engine === "unreal"}
                        <button
                          type="button"
                          onclick={() => applyTargetPreset("ue_mods")}
                          class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted hover:text-ink cursor-pointer"
                        >
                          UE ~mods
                        </button>
                      {/if}
                      {#if selectedInstallGame.proton_drive_c}
                        <button
                          type="button"
                          onclick={() => applyTargetPreset("proton_c")}
                          class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted hover:text-ink cursor-pointer"
                        >
                          Proton drive_c
                        </button>
                      {/if}
                    </div>
                  {/if}
                </div>
                <input
                  id="mod-target-rel"
                  type="text"
                  bind:value={installTargetRelDir}
                  placeholder="例如 b1/Content/Paks/~mods 或留空"
                  class="w-full rounded-xl bg-panel-alt border border-border px-2.5 py-1.5 font-mono text-xs text-ink focus:outline-none focus:border-accent"
                />
                {#if installPreviewFullPath}
                  <p class="text-[10px] font-mono text-ink-subtle break-all">
                    最终部署位置：{installPreviewFullPath}
                  </p>
                {/if}
              </div>
            </div>

            <!-- File Tree Preview -->
            <div class="space-y-1.5">
              <div class="flex items-center justify-between text-[11px]">
                <span class="font-medium text-ink-muted inline-flex items-center gap-1">
                  <FileCode class="h-3.5 w-3.5" />
                  文件预览（已清洗规范化，共 {inspection.file_count} 个文件）
                </span>
                {#if inspection.detected_dll_overrides.length > 0}
                  <span class="font-mono text-[10px] text-accent">
                    检测到 Hook DLL：{inspection.detected_dll_overrides.map((d) => `${d}.dll`).join(", ")}
                  </span>
                {/if}
              </div>
              <div class="ld-sub-tile p-2.5 max-h-36 overflow-y-auto font-mono text-[11px] text-ink-muted space-y-0.5">
                {#each inspection.preview_files as f}
                  <div class="truncate" title={f}>• {f}</div>
                {/each}
                {#if inspection.file_count > inspection.preview_files.length}
                  <div class="text-ink-subtle pt-1">
                    ... 其余 {inspection.file_count - inspection.preview_files.length} 个文件将在安装时一并安全校验并暂存
                  </div>
                {/if}
              </div>
            </div>

            <!-- Install Footer -->
            <div class="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-border">
              <label class="inline-flex items-center gap-2 text-xs text-ink cursor-pointer select-none">
                <input
                  type="checkbox"
                  bind:checked={installEnableNow}
                  class="rounded border-border accent-accent"
                />
                <span>安装后立即启用（硬链接部署并自动备份原版）</span>
              </label>

              <button
                type="button"
                disabled={installing || !installAppid}
                onclick={handleConfirmInstall}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold cursor-pointer disabled:opacity-55"
              >
                <ShieldCheck class="h-4 w-4" />
                <span>
                  {installing
                    ? "正在安全暂存与部署..."
                    : installEnableNow
                      ? "安全安装并启用"
                      : "安全暂存（暂不启用）"}
                </span>
              </button>
            </div>
          {/if}
        </section>
      </div>
    </div>

  <!-- ==================== SUB-TAB 3: 去哪找模组（正版指南） ==================== -->
  {:else}
    <div class="space-y-4 min-w-0">
      <!-- Steam Workshop Quick Jump for User's Installed Games -->
      {#if sourcesReport && sourcesReport.workshop_games.length > 0}
        <section class="ld-glass-card p-4 space-y-2.5">
          <div class="flex items-center gap-2">
            <Sparkles class="h-4 w-4 text-accent" />
            <h2 class="text-xs font-semibold text-ink">
              已检测到你的 Steam 库中有 {sourcesReport.workshop_games.length} 款游戏原生支持创意工坊（最省心）
            </h2>
          </div>
          <div class="flex flex-wrap gap-2">
            {#each sourcesReport.workshop_games as wg, idx (`${wg.appid}:${idx}`)}
              <button
                type="button"
                onclick={() =>
                  handleOpenUrl(wg.workshop_url, `${gameDisplayName({ name: wg.game_name, cn_name: wg.cn_name })} 创意工坊`)}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
              >
                <ExternalLink class="h-3.5 w-3.5 text-accent" />
                <span>{gameDisplayName({ name: wg.game_name, cn_name: wg.cn_name })}</span>
                <span class="font-mono text-[10px] text-ink-subtle">创意工坊</span>
              </button>
            {/each}
          </div>
        </section>
      {/if}

      <!-- Anti-Malware & Safety Rules Card -->
      <section class="ld-glass-card p-4 space-y-2 border border-amber-500/30">
        <div class="flex items-center gap-2 text-xs font-semibold text-warn">
          <ShieldAlert class="h-4 w-4 shrink-0" />
          <span>防踩坑与防木马安全守则（新手必看）</span>
        </div>
        <ul class="grid grid-cols-1 md:grid-cols-2 gap-2 text-[11px] text-ink-muted">
          {#each sourcesReport?.safety_rules ?? [] as rule}
            <li class="ld-sub-tile px-3 py-2 leading-relaxed">{rule}</li>
          {/each}
        </ul>
      </section>

      <!-- Curated Legitimate Mod Sources Grid -->
      {#if loadingSources && !sourcesReport}
        <div class="ld-glass-card p-6 text-center text-xs text-ink-muted">
          正在加载正版模组获取指南...
        </div>
      {:else if sourcesReport}
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3.5 min-w-0">
          {#each sourcesReport.sources as src (src.id)}
            <article class="ld-glass-card p-4 flex flex-col justify-between gap-3 min-w-0">
              <div class="space-y-2 min-w-0">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <h3 class="text-sm font-semibold text-ink">{src.name}</h3>
                  <span
                    class="rounded-md px-2 py-0.5 text-[10px] font-semibold border shrink-0 {src.category === 'official'
                      ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                      : src.category === 'advanced'
                        ? 'bg-amber-500/12 border-amber-500/25 text-warn'
                        : 'bg-accent-soft border-accent/25 text-accent'}"
                  >
                    {src.badge}
                  </span>
                </div>
                <p class="text-xs text-ink-muted leading-relaxed">{src.summary}</p>
                <div class="ld-sub-tile p-2.5 space-y-1 text-[11px]">
                  <p class="text-ink"><span class="text-ink-subtle">适用游戏：</span>{src.best_for}</p>
                  <p class="text-ink-muted"><span class="text-ink-subtle">实用贴士：</span>{src.tips}</p>
                </div>
              </div>

              <div class="flex items-center justify-between gap-2 pt-1">
                <span class="font-mono text-[10px] text-ink-subtle truncate">{src.url}</span>
                <button
                  type="button"
                  onclick={() => handleOpenUrl(src.url, src.name)}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer shrink-0"
                >
                  <ExternalLink class="h-3.5 w-3.5 text-accent" />
                  <span>打开站点</span>
                </button>
              </div>
            </article>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<!-- Uninstall Confirmation Liquid Glass Modal -->
{#if uninstallTarget}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="确认卸载模组"
  >
    <button
      type="button"
      aria-label="关闭卸载确认弹窗"
      onclick={() => {
        if (!uninstalling) uninstallTarget = null;
      }}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-md p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-2.5 min-w-0">
          <div class="rounded-xl p-2 bg-rose-500/15 text-danger shrink-0">
            <Trash2 class="h-4 w-4" />
          </div>
          <div class="min-w-0">
            <h3 class="text-sm font-semibold text-ink">确认彻底卸载模组？</h3>
            <p class="text-xs text-ink-muted mt-0.5 break-words">
              {uninstallTarget.gameName} · {uninstallTarget.mod.name}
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

      <div class="ld-sub-tile p-3 text-xs text-ink-muted leading-relaxed space-y-1">
        <p>• 将移除该模组已部署的所有文件，并<strong class="text-ink">自动无损还原</strong>其覆盖过的原版游戏文件。</p>
        <p>• 同时删除隔离暂存区文件（释放约 {formatBytes(uninstallTarget.mod.total_bytes)}）。</p>
      </div>

      <div class="flex items-center justify-end gap-2">
        <button
          type="button"
          disabled={uninstalling}
          onclick={() => (uninstallTarget = null)}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          disabled={uninstalling}
          onclick={confirmUninstall}
          class="inline-flex items-center gap-1.5 rounded-xl bg-danger px-4 py-1.5 text-xs font-semibold text-white cursor-pointer hover:brightness-110 disabled:opacity-55"
        >
          <Trash2 class="h-3.5 w-3.5" />
          <span>{uninstalling ? "正在卸载还原..." : "确认卸载并还原"}</span>
        </button>
      </div>
    </div>
  </div>
{/if}
