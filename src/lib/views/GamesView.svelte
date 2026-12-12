<script lang="ts">
  import { onMount } from "svelte";
  import {
    AlertTriangle,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    Cloud,
    Copy,
    Cpu,
    Download,
    ExternalLink,
    FolderOpen,
    Gamepad2,
    Globe,
    HardDrive,
    Info,
    Layers,
    Monitor,
    Play,
    Plus,
    RefreshCw,
    Rocket,
    ShieldAlert,
    ShieldCheck,
    Sparkles,
    Wrench,
    X,
  } from "lucide-svelte";
  import { formatBytes } from "../format";
  import {
    createGameDesktopShortcut,
    downloadGameOfficialInstaller,
    getGameInstallerDownloadProgress,
    inspectGameHub,
    launchManagedGame,
    openGameOfficialUrl,
    pickGameExePath,
    registerCloudWebShortcut,
    registerNonSteamGame,
    retargetNonSteamShortcut,
    updateGameProtonTool,
    type DetectedGameBinary,
    type GameEdition,
    type GameHubOverview,
    type GameInstallerDownloadProgress,
    type GameRecipe,
    type ManagedGameShortcut,
  } from "../games_api";
  import { toast } from "../toast.svelte";

  // ==================== Core State ====================

  let overview = $state<GameHubOverview | null>(null);
  let loading = $state(true);

  // Selected Steam account & edition tab for featured Genshin hero
  let selectedAccountId = $state<string>("");
  let activeEditionId = $state<string>("cn-official");

  // Genshin wizard state
  let selectedProtonTool = $state<string>("proton_experimental");
  let genshinExePath = $state<string>("");
  let genshinAppName = $state<string>("原神 (国服官服)");
  let genshinMountSd = $state<boolean>(true);
  let genshinRestartSteam = $state<boolean>(true);
  let genshinCreateDesktop = $state<boolean>(true);
  let busyRegisterGenshin = $state<boolean>(false);

  // Cloud Genshin state
  let cloudDisplayName = $state<string>("云·原神 (官方云游戏)");
  let cloudRestartSteam = $state<boolean>(true);
  let cloudCreateDesktop = $state<boolean>(true);
  let busyCloudRegister = $state<boolean>(false);

  // Generic Windows Game importer state (collapsible card)
  let showGenericImporter = $state<boolean>(false);
  let customAppName = $state<string>("");
  let customExePath = $state<string>("");
  let customProtonTool = $state<string>("proton_experimental");
  let customExtraLaunch = $state<string>("");
  let customMountSd = $state<boolean>(true);
  let customRestartSteam = $state<boolean>(true);
  let customCreateDesktop = $state<boolean>(false);
  let busyRegisterCustom = $state<boolean>(false);

  // Per-shortcut inline Proton selection & busy states
  let shortcutProtonDrafts = $state<Record<number, string>>({});
  let busyLaunchAppId = $state<number | null>(null);
  let busyDesktopAppId = $state<number | null>(null);
  let busyProtonAppId = $state<number | null>(null);
  let busyOpeningUrl = $state<boolean>(false);
  let busyDownloadingInstaller = $state<boolean>(false);
  let downloadProgress = $state<GameInstallerDownloadProgress | null>(null);
  let busyPickingExe = $state<boolean>(false);

  // Retarget Modal state
  let retargetModalTarget = $state<ManagedGameShortcut | null>(null);
  let retargetExePath = $state<string>("");
  let retargetNewName = $state<string>("");
  let retargetRestartSteam = $state<boolean>(true);
  let busyRetarget = $state<boolean>(false);

  // Copy feedback
  let copiedKey = $state<string | null>(null);

  // ==================== Derived Data ====================

  let genshinRecipe = $derived<GameRecipe | null>(
    overview?.recipes.find((r) => r.id === "genshin-impact") ?? null,
  );

  let activeEdition = $derived<GameEdition | null>(
    genshinRecipe?.editions.find((e) => e.id === activeEditionId) ??
      genshinRecipe?.editions[0] ??
      null,
  );

  let roadmapRecipes = $derived<GameRecipe[]>(
    (overview?.recipes ?? []).filter((r) => r.roadmap_only),
  );

  let genshinShortcuts = $derived<ManagedGameShortcut[]>(
    (overview?.managed_shortcuts ?? []).filter((s) => s.recipe_id === "genshin-impact"),
  );

  let primaryGenshinShortcut = $derived<ManagedGameShortcut | null>(
    genshinShortcuts.find((s) => s.edition_id === activeEditionId) ??
      genshinShortcuts.find((s) => !s.is_cloud_shortcut) ??
      genshinShortcuts[0] ??
      null,
  );

  let installedCloudBrowser = $derived(
    (overview?.cloud_browsers ?? []).find((b) => b.installed) ?? null,
  );

  let recommendedWinePath = $derived(
    overview?.recommended_install_volume ?? "Z:\\home\\deck\\Games\\GenshinImpact",
  );

  let filteredInstallers = $derived.by(() => {
    const all = overview?.detected_installers ?? [];
    if (activeEditionId === "global") {
      const exact = all.filter((i) => i.edition_hint === "global");
      return exact.length > 0 ? exact : all;
    }
    return all;
  });

  let filteredInstallations = $derived.by(() => {
    const all = overview?.detected_installations ?? [];
    if (activeEditionId === "global") {
      const exact = all.filter(
        (i) => i.edition_hint === "global" || i.file_name.toLowerCase() === "launcher.exe",
      );
      return exact.length > 0 ? exact : all;
    }
    return all;
  });

  // ==================== Lifecycle & Helpers ====================

  async function refreshHub(showToast = false) {
    loading = true;
    try {
      const data = await inspectGameHub();
      overview = data;

      if (!selectedAccountId && data.active_account_id) {
        selectedAccountId = data.active_account_id;
      }

      if (data.recommended_proton_tool) {
        const currentValid = data.proton_tools.some((t) => t.tool_id === selectedProtonTool);
        if (!currentValid) {
          selectedProtonTool = data.recommended_proton_tool;
        }
        const customValid = data.proton_tools.some((t) => t.tool_id === customProtonTool);
        if (!customValid) {
          customProtonTool = data.recommended_proton_tool;
        }
      }

      if (!genshinExePath && data.detected_installers.length > 0) {
        genshinExePath = data.detected_installers[0].path;
      } else if (!genshinExePath && data.detected_installations.length > 0) {
        genshinExePath = data.detected_installations[0].path;
      }

      const drafts: Record<number, string> = {};
      for (const sc of data.managed_shortcuts) {
        drafts[sc.appid_u32] = sc.proton_tool ?? data.recommended_proton_tool;
      }
      shortcutProtonDrafts = drafts;

      if (showToast) {
        toast.ok(
          `游戏专区环境已刷新（${data.proton_tools.filter((p) => p.installed).length} 个已装 Proton · ${data.managed_shortcuts.length} 个非 Steam 快捷方式）`,
        );
      }
    } catch (e) {
      toast.error(`扫描游戏专区环境失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    refreshHub(false);
  });

  function switchEdition(editionId: string) {
    activeEditionId = editionId;
    const ed = genshinRecipe?.editions.find((e) => e.id === editionId);
    if (ed && ed.supports_proton_install) {
      genshinAppName = ed.recommended_shortcut_name;
    }
  }

  async function copyText(key: string, text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      copiedKey = key;
      toast.ok(`已复制${label}：${text}`);
      setTimeout(() => {
        if (copiedKey === key) copiedKey = null;
      }, 1800);
    } catch {
      toast.warn("无法访问系统剪贴板，请手动选中复制");
    }
  }

  function pickDetectedBinaryForGenshin(bin: DetectedGameBinary) {
    genshinExePath = bin.path;
    if (!genshinAppName.trim() || genshinAppName.startsWith("原神") || genshinAppName.startsWith("Genshin")) {
      genshinAppName =
        activeEditionId === "global"
          ? "Genshin Impact (国际服)"
          : bin.recommended_shortcut_name || "原神 (国服官服)";
    }
    toast.info(`已选中：${bin.file_name}`);
  }

  async function handleOpenOfficialUrl(recipeId: string, editionId: string) {
    if (busyOpeningUrl) return;
    busyOpeningUrl = true;
    try {
      const res = await openGameOfficialUrl({ recipeId, editionId });
      toast.ok(res.message);
    } catch (e) {
      toast.error(String(e));
    } finally {
      busyOpeningUrl = false;
    }
  }

  async function handleDownloadOfficialInstaller(recipeId: string, editionId: string) {
    if (busyDownloadingInstaller) return;
    busyDownloadingInstaller = true;
    downloadProgress = {
      active: true,
      recipe_id: recipeId,
      edition_id: editionId,
      file_name: "",
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 0,
      speed_bps: 0,
      stage: "resolving",
      message: "正在直连官方接口解析最新版安装包…",
      error: null,
    };

    const timer = setInterval(async () => {
      try {
        const snap = await getGameInstallerDownloadProgress();
        if (snap.active || snap.stage === "downloading" || snap.stage === "verifying") {
          downloadProgress = snap;
        }
      } catch {
        // Ignore transient poll errors
      }
    }, 400);

    try {
      const res = await downloadGameOfficialInstaller({ recipeId, editionId });
      downloadProgress = {
        active: false,
        recipe_id: recipeId,
        edition_id: editionId,
        file_name: res.file_name,
        downloaded_bytes: res.size_bytes,
        total_bytes: res.size_bytes,
        percent: 100,
        speed_bps: 0,
        stage: "done",
        message: res.message,
        error: null,
      };
      genshinExePath = res.file_path;
      const ed = genshinRecipe?.editions.find((e) => e.id === editionId);
      if (ed && ed.supports_proton_install) {
        genshinAppName = ed.recommended_shortcut_name;
      }
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      downloadProgress = {
        active: false,
        recipe_id: recipeId,
        edition_id: editionId,
        file_name: downloadProgress?.file_name ?? "",
        downloaded_bytes: downloadProgress?.downloaded_bytes ?? 0,
        total_bytes: downloadProgress?.total_bytes ?? 0,
        percent: downloadProgress?.percent ?? 0,
        speed_bps: 0,
        stage: "error",
        message: String(e),
        error: String(e),
      };
      toast.error(`官方启动器下载失败：${String(e)}`);
    } finally {
      clearInterval(timer);
      busyDownloadingInstaller = false;
    }
  }

  async function handlePickExe(target: "genshin" | "custom" | "retarget") {
    if (busyPickingExe) return;
    busyPickingExe = true;
    try {
      const picked = await pickGameExePath(target !== "retarget");
      if (!picked) return;
      if (target === "genshin") {
        genshinExePath = picked;
      } else if (target === "custom") {
        customExePath = picked;
      } else {
        retargetExePath = picked;
      }
      toast.info(`已选择：${picked.split("/").pop() ?? picked}`);
    } catch (e) {
      toast.error(`打开文件选择器失败：${String(e)}`);
    } finally {
      busyPickingExe = false;
    }
  }

  async function handleRegisterGenshin() {
    if (busyRegisterGenshin) return;
    const exe = genshinExePath.trim();
    const name = genshinAppName.trim();
    if (!exe) {
      toast.warn("请先点击上方扫描到的安装包，或手动输入 .exe 完整路径");
      return;
    }
    if (!name) {
      toast.warn("请输入 Steam 快捷方式显示名称");
      return;
    }
    busyRegisterGenshin = true;
    try {
      const res = await registerNonSteamGame({
        exe_path: exe,
        app_name: name,
        proton_tool: selectedProtonTool,
        account_id: selectedAccountId || null,
        recipe_id: "genshin-impact",
        edition_id: activeEditionId,
        enable_microsd_mount: genshinMountSd,
        extra_launch_options: null,
        create_desktop_shortcut: genshinCreateDesktop,
        restart_steam: genshinRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`接入 Steam 失败：${String(e)}`);
    } finally {
      busyRegisterGenshin = false;
    }
  }

  async function handleRegisterCloudGenshin() {
    if (busyCloudRegister) return;
    busyCloudRegister = true;
    try {
      const res = await registerCloudWebShortcut({
        recipeId: "genshin-impact",
        displayName: cloudDisplayName.trim() || "云·原神 (官方云游戏)",
        accountId: selectedAccountId || null,
        restartSteam: cloudRestartSteam,
        createDesktopShortcut: cloudCreateDesktop,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`注册《云·原神》快捷方式失败：${String(e)}`);
    } finally {
      busyCloudRegister = false;
    }
  }

  async function handleRegisterCustomGame() {
    if (busyRegisterCustom) return;
    const name = customAppName.trim();
    const exe = customExePath.trim();
    if (!name || !exe) {
      toast.warn("请填写游戏名称与 Windows .exe 文件路径");
      return;
    }
    busyRegisterCustom = true;
    try {
      const res = await registerNonSteamGame({
        exe_path: exe,
        app_name: name,
        proton_tool: customProtonTool,
        account_id: selectedAccountId || null,
        recipe_id: "custom-windows-game",
        edition_id: "generic-exe",
        enable_microsd_mount: customMountSd,
        extra_launch_options: customExtraLaunch.trim() || null,
        create_desktop_shortcut: customCreateDesktop,
        restart_steam: customRestartSteam,
      });
      toast.ok(res.message);
      customAppName = "";
      customExePath = "";
      customExtraLaunch = "";
      await refreshHub(false);
    } catch (e) {
      toast.error(`注册非 Steam 游戏失败：${String(e)}`);
    } finally {
      busyRegisterCustom = false;
    }
  }

  async function handleLaunchGame(sc: ManagedGameShortcut) {
    if (busyLaunchAppId !== null) return;
    busyLaunchAppId = sc.appid_u32;
    try {
      const res = await launchManagedGame(sc.appid_u32);
      toast.ok(res.message);
    } catch (e) {
      toast.error(`启动「${sc.app_name}」失败：${String(e)}`);
    } finally {
      busyLaunchAppId = null;
    }
  }

  async function handleCreateDesktopIcon(sc: ManagedGameShortcut) {
    if (busyDesktopAppId !== null) return;
    busyDesktopAppId = sc.appid_u32;
    try {
      const res = await createGameDesktopShortcut({
        appidU32: sc.appid_u32,
        displayName: sc.app_name,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`生成桌面快捷方式失败：${String(e)}`);
    } finally {
      busyDesktopAppId = null;
    }
  }

  async function handleSwitchProton(sc: ManagedGameShortcut) {
    if (busyProtonAppId !== null) return;
    const nextTool = shortcutProtonDrafts[sc.appid_u32] || selectedProtonTool;
    if (!nextTool) return;
    busyProtonAppId = sc.appid_u32;
    try {
      const res = await updateGameProtonTool({
        appidU32: sc.appid_u32,
        protonToolName: nextTool,
        restartSteam: genshinRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换 Proton 兼容层失败：${String(e)}`);
    } finally {
      busyProtonAppId = null;
    }
  }

  function openRetargetModal(sc: ManagedGameShortcut, prefillPath?: string) {
    retargetModalTarget = sc;
    retargetNewName = sc.app_name;
    retargetExePath =
      prefillPath ??
      filteredInstallations[0]?.path ??
      sc.exe_path;
    retargetRestartSteam = true;
  }

  async function confirmRetarget() {
    if (!retargetModalTarget || busyRetarget) return;
    const targetPath = retargetExePath.trim();
    if (!targetPath) {
      toast.warn("请输入目标 .exe 文件路径");
      return;
    }
    busyRetarget = true;
    try {
      const res = await retargetNonSteamShortcut({
        appidU32: retargetModalTarget.appid_u32,
        newExePath: targetPath,
        newName: retargetNewName.trim() || null,
        accountId: selectedAccountId || null,
        restartSteam: retargetRestartSteam,
      });
      toast.ok(res.message);
      retargetModalTarget = null;
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换启动目标失败：${String(e)}`);
    } finally {
      busyRetarget = false;
    }
  }

  async function handleQuickRetargetGenshin(bin: DetectedGameBinary) {
    const sc = primaryGenshinShortcut;
    if (!sc) {
      pickDetectedBinaryForGenshin(bin);
      toast.info(`已填入 ${bin.file_name}，点击步骤 2 按钮即可直接接入 Steam`);
      return;
    }
    openRetargetModal(sc, bin.path);
  }

  function compatBadgeMeta(tier: string): { pillClass: string; dotClass: string } {
    switch (tier) {
      case "stock_proton_playable":
      case "native_steam_available":
        return {
          pillClass: "bg-emerald-500/12 border-emerald-500/30 text-ok",
          dotClass: "bg-ok",
        };
      case "cloud_web_alternative":
        return {
          pillClass: "bg-accent-soft border-accent/30 text-accent",
          dotClass: "bg-accent",
        };
      case "anti_cheat_blocked_on_stock_proton":
        return {
          pillClass: "bg-rose-500/12 border-rose-500/30 text-danger",
          dotClass: "bg-danger",
        };
      default:
        return {
          pillClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          dotClass: "bg-warn",
        };
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && retargetModalTarget && !busyRetarget) {
      retargetModalTarget = null;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4 min-w-0">
  <!-- ==================== Top Header ==================== -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0">
      <div class="flex flex-wrap items-center gap-2">
        <h1 class="text-lg font-semibold tracking-tight text-ink">游戏专区</h1>
        <span
          class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium border bg-emerald-500/12 border-emerald-500/25 text-ok"
        >
          <ShieldCheck class="h-3 w-3" />
          <span>严格官方原版 · 零破解</span>
        </span>
        {#if overview}
          <span
            class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium border {overview.steam_running
              ? 'bg-accent-soft border-accent/25 text-accent'
              : 'bg-panel-alt border-border text-ink-muted'}"
          >
            <span
              class="h-1.5 w-1.5 rounded-full {overview.steam_running ? 'bg-accent' : 'bg-ink-subtle'}"
            ></span>
            {overview.steam_running ? "Steam 运行中" : "Steam 未运行"}
          </span>
        {/if}
      </div>
      <p class="text-xs text-ink-muted mt-0.5">
        SteamOS 原生 Proton 非 Steam 游戏一键接入与手柄映射引导 · 精选《原神》国服官服专区
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-2 shrink-0">
      {#if overview && overview.accounts.length > 0}
        <label class="inline-flex items-center gap-1.5 text-xs text-ink-muted">
          <span class="hidden sm:inline">Steam 账号</span>
          <select
            bind:value={selectedAccountId}
            aria-label="选择 Steam 账号"
            class="rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
          >
            {#each overview.accounts as acc}
              <option value={acc.account_id}>
                {acc.persona_name} ({acc.account_id}){acc.most_recent ? " · 最近登录" : ""}
              </option>
            {/each}
          </select>
        </label>
      {/if}

      <button
        type="button"
        onclick={() => refreshHub(true)}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新扫描</span>
      </button>
    </div>
  </div>

  <!-- ==================== Featured Hero: 《原神》专页（国服官服首选） ==================== -->
  <section class="ld-glass-card p-4 space-y-4 min-w-0">
    <!-- Hero Title + Edition Switcher -->
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 space-y-1">
        <div class="flex flex-wrap items-center gap-2">
          <span
            class="inline-flex h-8 w-8 items-center justify-center rounded-xl bg-accent-soft text-accent border border-accent/25 shrink-0"
          >
            <Sparkles class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-base font-semibold text-ink tracking-tight">《原神》Steam Deck 专属引导</h2>
              <span
                class="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 border border-emerald-500/30 px-2 py-0.5 text-[10px] font-medium text-ok"
              >
                <span class="h-1.5 w-1.5 rounded-full bg-ok"></span>
                <span>国服官服首选 · 原生 Proton 可玩</span>
              </span>
            </div>
            <p class="text-[11px] text-ink-muted">
              官方米哈游启动器 (HoYoPlay) + 原生 Proton / GE-Proton + Steam Input 手柄自动启用
            </p>
          </div>
        </div>
      </div>

      <!-- 4-Edition Segmented Switcher -->
      {#if genshinRecipe}
        <div
          class="ld-seg inline-flex flex-wrap items-center gap-1 shrink-0"
          role="tablist"
          aria-label="原神服务器与游玩方式切换"
        >
          {#each genshinRecipe.editions as ed}
            <button
              type="button"
              role="tab"
              aria-selected={activeEditionId === ed.id}
              onclick={() => switchEdition(ed.id)}
              class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeEditionId === ed.id
                ? 'ld-seg-active text-ink'
                : 'text-ink-muted hover:text-ink'}"
            >
              {#if ed.id === "cn-official"}
                <Rocket class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-accent' : ''}" />
              {:else if ed.id === "cn-cloud"}
                <Cloud class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-accent' : ''}" />
              {:else if ed.id === "global"}
                <Globe class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-accent' : ''}" />
              {:else}
                <AlertTriangle class="h-3.5 w-3.5 {activeEditionId === ed.id ? 'text-warn' : ''}" />
              {/if}
              <span>{ed.id === "cn-official" ? "国服官服" : ed.id === "cn-cloud" ? "《云·原神》" : ed.id === "global" ? "国际服" : "B 服说明"}</span>
              {#if ed.recommended}
                <span class="rounded bg-accent-soft px-1 py-0.2 text-[9px] font-semibold text-accent">推荐</span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <!-- Live Status Strip: Disk Check / Proton Selector / Shortcut Status -->
    <div class="grid grid-cols-1 lg:grid-cols-3 gap-3 min-w-0">
      <!-- Tile 1: Disk Space Health Check (140 GB Threshold) -->
      <div class="ld-sub-tile p-3 space-y-2 min-w-0">
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-1.5 text-xs font-medium text-ink">
            <HardDrive class="h-3.5 w-3.5 text-accent shrink-0" />
            <span>磁盘空间体检（需 ≥ 140 GB）</span>
          </div>
          {#if overview}
            <span
              class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border {overview.any_volume_meets_genshin_req
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
            >
              {overview.any_volume_meets_genshin_req ? "空间充足" : "建议云·原神"}
            </span>
          {/if}
        </div>

        {#if overview && overview.storage_volumes.length > 0}
          <div class="space-y-1.5">
            {#each overview.storage_volumes.slice(0, 3) as vol}
              <div class="flex items-center justify-between gap-2 text-[11px] min-w-0">
                <div class="flex items-center gap-1.5 min-w-0 truncate">
                  <span class="font-mono font-semibold text-ink shrink-0">{vol.letter}</span>
                  <span class="text-ink-muted truncate" title={vol.label}>{vol.label}</span>
                </div>
                <div class="flex items-center gap-1.5 shrink-0 font-mono tabular-nums">
                  <span class={vol.meets_genshin_req ? "text-ok font-medium" : "text-warn font-medium"}>
                    余 {formatBytes(vol.available_bytes)}
                  </span>
                  {#if vol.meets_genshin_req}
                    <CheckCircle2 class="h-3 w-3 text-ok" />
                  {:else}
                    <AlertTriangle class="h-3 w-3 text-warn" />
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        {:else}
          <p class="text-[11px] text-ink-subtle">正在检测内置 SSD 与 microSD 卡剩余空间…</p>
        {/if}
      </div>

      <!-- Tile 2: Proton / GE-Proton Selector -->
      <div class="ld-sub-tile p-3 space-y-2 min-w-0">
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-1.5 text-xs font-medium text-ink">
            <Cpu class="h-3.5 w-3.5 text-accent shrink-0" />
            <span>默认 Proton / GE-Proton</span>
          </div>
          <span class="text-[10px] text-ink-subtle">
            已装 {(overview?.proton_tools ?? []).filter((t) => t.installed).length} 个
          </span>
        </div>

        <select
          bind:value={selectedProtonTool}
          aria-label="选择默认 Proton 兼容层"
          class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
        >
          {#each overview?.proton_tools ?? [] as tool}
            <option value={tool.tool_id}>
              {tool.display_name}{tool.recommended ? "（推荐）" : ""}{tool.installed ? "" : " [未缓存]"}
            </option>
          {/each}
        </select>

        <p class="text-[10px] text-ink-subtle leading-snug">
          推荐回退顺位：Experimental → Proton 10 → Proton 11 → Proton 9 → GE-Proton
        </p>
      </div>

      <!-- Tile 3: Live Bound Shortcut Status & Quick Launch -->
      <div class="ld-sub-tile p-3 space-y-2 min-w-0">
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-1.5 text-xs font-medium text-ink">
            <Gamepad2 class="h-3.5 w-3.5 text-accent shrink-0" />
            <span>Steam 快捷方式状态</span>
          </div>
          {#if primaryGenshinShortcut}
            <span
              class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium border {primaryGenshinShortcut.is_installer_target
                ? 'bg-amber-500/12 border-amber-500/30 text-warn'
                : 'bg-emerald-500/12 border-emerald-500/25 text-ok'}"
            >
              {primaryGenshinShortcut.is_installer_target ? "安装器阶段" : "已就绪"}
            </span>
          {:else}
            <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted">
              尚未绑定
            </span>
          {/if}
        </div>

        {#if primaryGenshinShortcut}
          <p class="text-[11px] font-mono text-ink-muted truncate" title={primaryGenshinShortcut.exe_path}>
            {primaryGenshinShortcut.app_name} · {primaryGenshinShortcut.proton_tool ?? "原生 Linux"}
          </p>
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onclick={() => primaryGenshinShortcut && handleLaunchGame(primaryGenshinShortcut)}
              disabled={busyLaunchAppId === primaryGenshinShortcut.appid_u32}
              class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <Play class="h-3 w-3" />
              <span>直接启动《原神》</span>
            </button>
            <button
              type="button"
              onclick={() => primaryGenshinShortcut && handleCreateDesktopIcon(primaryGenshinShortcut)}
              disabled={busyDesktopAppId === primaryGenshinShortcut.appid_u32}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <Monitor class="h-3 w-3" />
              <span>{primaryGenshinShortcut.desktop_shortcut_exists ? "刷新桌面图标" : "生成桌面图标"}</span>
            </button>
          </div>
        {:else}
          <p class="text-[11px] text-ink-muted leading-snug">
            按下方 3 步完成一次接入后，即可在此或桌面一键启动并自动启用手柄。
          </p>
        {/if}
      </div>
    </div>

    <!-- ==================== Active Edition Content ==================== -->
    {#if activeEdition && activeEdition.supports_proton_install}
      <!-- Edition Summary & Network Badge -->
      <div class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs">
        <div class="min-w-0 flex-1">
          <span class="font-medium text-ink">{activeEdition.label}：</span>
          <span class="text-ink-muted">{activeEdition.summary}</span>
        </div>
        <span class="rounded-md bg-accent-soft px-2 py-0.5 text-[10px] font-medium text-accent shrink-0">
          {activeEdition.network_note}
        </span>
      </div>

      <!-- CRITICAL compatdata Deletion Trap Red/Amber Guard Banner -->
      <div class="rounded-xl border border-rose-500/35 bg-rose-500/10 p-3 flex flex-wrap items-start justify-between gap-3">
        <div class="flex items-start gap-2.5 min-w-0 flex-1">
          <ShieldAlert class="h-4 w-4 text-danger shrink-0 mt-0.5" />
          <div class="min-w-0 space-y-1">
            <p class="text-xs font-semibold text-danger">
              防丢 120 GB 必读：请务必把游戏本体装在外置路径，千万不要装在默认 C 盘！
            </p>
            <p class="text-[11px] text-ink-muted leading-relaxed">
              Proton 默认 <code class="font-mono text-ink">C:\Program Files</code> 位于 Steam
              <code class="font-mono text-ink">compatdata/&lt;AppID&gt;</code> 内，一旦删除 Steam 快捷方式会连同 120 GB 游戏文件一并清空！
              请在米哈游启动器内点击「更改路径」，选择外置路径：
              <code class="font-mono font-semibold text-ink break-all">{recommendedWinePath}</code>
            </p>
          </div>
        </div>
        <div class="flex flex-wrap items-center gap-1.5 shrink-0">
          {#each overview?.storage_volumes.slice(0, 2) ?? [] as vol}
            <button
              type="button"
              onclick={() =>
                copyText(
                  `wine-${vol.letter}`,
                  vol.recommended_wine_install_path,
                  `${vol.letter} 推荐安装路径`,
                )}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              title={vol.recommended_wine_install_path}
            >
              {#if copiedKey === `wine-${vol.letter}`}
                <Check class="h-3 w-3 text-ok" />
              {:else}
                <Copy class="h-3 w-3" />
              {/if}
              <span>复制 {vol.is_removable ? "TF 卡" : "SSD"} 路径</span>
            </button>
          {/each}
        </div>
      </div>

      <!-- 3-Step Foolproof Guided Cards -->
      <div class="grid grid-cols-1 xl:grid-cols-3 gap-3 min-w-0">
        <!-- STEP 1 -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                  1
                </span>
                <h3 class="text-xs font-semibold text-ink truncate">下载官方米哈游启动器</h3>
              </div>
              <span class="text-[10px] text-ink-subtle shrink-0">官方原版</span>
            </div>

            <p class="text-[11px] text-ink-muted leading-relaxed">
              <strong>无需安装浏览器！</strong>点击下方按钮直接由 LinDeck 从米哈游官方 CDN 下载最新 PC
              启动器（<code class="font-mono text-ink">.exe</code>，支持断点续传）到
              <code class="font-mono text-ink">~/Downloads</code>，下完自动填入步骤 2。
            </p>

            <button
              type="button"
              onclick={() =>
                activeEdition && handleDownloadOfficialInstaller("genshin-impact", activeEdition.id)}
              disabled={busyDownloadingInstaller}
              class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-60"
            >
              <Download class="h-3.5 w-3.5 {busyDownloadingInstaller ? 'animate-bounce' : ''}" />
              <span>
                {busyDownloadingInstaller
                  ? "正在直连官方 CDN 下载…"
                  : activeEdition.id === "global"
                    ? "一键直接下载官方 HoYoPlay（免浏览器 · 约 220 MB）"
                    : "一键直接下载官方米哈游启动器（免浏览器 · 约 225 MB）"}
              </span>
            </button>

            {#if downloadProgress && (busyDownloadingInstaller || downloadProgress.stage === "done" || downloadProgress.stage === "error")}
              <div class="rounded-lg border border-border bg-panel-alt p-2.5 space-y-1.5 text-[11px]">
                <div class="flex items-center justify-between gap-2 min-w-0">
                  <span class="font-medium truncate {downloadProgress.stage === 'error' ? 'text-danger' : downloadProgress.stage === 'done' ? 'text-ok' : 'text-ink'}">
                    {downloadProgress.stage === "resolving"
                      ? "正在解析官方直链…"
                      : downloadProgress.stage === "verifying"
                        ? "校验 PE 文件头…"
                        : downloadProgress.stage === "done"
                          ? `下载就绪 · ${downloadProgress.file_name}`
                          : downloadProgress.stage === "error"
                            ? "下载中断（再次点击可续传）"
                            : downloadProgress.file_name || "正在下载官方安装器…"}
                  </span>
                  {#if downloadProgress.total_bytes > 0}
                    <span class="font-mono text-[10px] text-ink-muted shrink-0 tabular-nums">
                      {downloadProgress.percent.toFixed(0)}%
                    </span>
                  {/if}
                </div>
                {#if busyDownloadingInstaller || downloadProgress.stage === "done"}
                  <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
                    <div
                      class="h-full rounded-full transition-all duration-300 {downloadProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
                      style="width: {Math.max(4, Math.min(100, downloadProgress.percent))}%"
                    ></div>
                  </div>
                  <div class="flex items-center justify-between text-[10px] font-mono text-ink-subtle tabular-nums">
                    <span>
                      {formatBytes(downloadProgress.downloaded_bytes)}{downloadProgress.total_bytes > 0
                        ? ` / ${formatBytes(downloadProgress.total_bytes)}`
                        : ""}
                    </span>
                    {#if downloadProgress.speed_bps > 0 && busyDownloadingInstaller}
                      <span>{formatBytes(downloadProgress.speed_bps)}/s</span>
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}

            <div class="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onclick={() => activeEdition && handleOpenOfficialUrl("genshin-impact", activeEdition.id)}
                disabled={busyOpeningUrl}
                class="ld-btn-ghost flex-1 inline-flex items-center justify-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <ExternalLink class="h-3 w-3 text-accent" />
                <span>浏览器打开官网</span>
              </button>
              <button
                type="button"
                onclick={() =>
                  activeEdition &&
                  copyText("official-url", activeEdition.official_url, "官网链接")}
                class="ld-btn-ghost inline-flex items-center justify-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer"
              >
                {#if copiedKey === "official-url"}
                  <Check class="h-3 w-3 text-ok" />
                {:else}
                  <Copy class="h-3 w-3" />
                {/if}
                <span>复制网址</span>
              </button>
            </div>

            <!-- Auto-scanned installers in ~/Downloads -->
            <div class="space-y-1.5 pt-1">
              <div class="flex items-center justify-between text-[11px]">
                <span class="text-ink-subtle">已扫描 ~/Downloads 安装包</span>
                <span class="font-mono text-[10px] text-ink-muted">{filteredInstallers.length} 个</span>
              </div>

              {#if filteredInstallers.length > 0}
                <div class="space-y-1">
                  {#each filteredInstallers as inst}
                    <button
                      type="button"
                      onclick={() => pickDetectedBinaryForGenshin(inst)}
                      class="w-full text-left rounded-lg border px-2.5 py-1.5 text-[11px] transition-colors cursor-pointer {genshinExePath === inst.path
                        ? 'border-accent bg-accent-soft text-ink'
                        : 'border-border bg-panel-alt text-ink-muted hover:border-border-strong hover:text-ink'}"
                    >
                      <div class="flex items-center justify-between gap-2 min-w-0">
                        <span class="font-mono font-medium truncate" title={inst.path}>{inst.file_name}</span>
                        <span class="text-[10px] text-ink-subtle shrink-0">{formatBytes(inst.size_bytes)}</span>
                      </div>
                    </button>
                  {/each}
                </div>
              {:else}
                <p class="rounded-lg border border-dashed border-border px-2.5 py-2 text-[11px] text-ink-subtle">
                  暂未在下载目录检测到安装包，下载完成后点击右上角「刷新扫描」或直接填入路径。
                </p>
              {/if}
            </div>
          </div>
        </div>

        <!-- STEP 2 -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                  2
                </span>
                <h3 class="text-xs font-semibold text-ink truncate">一键接入 Steam + 绑定 Proton</h3>
              </div>
              <span class="text-[10px] text-ok shrink-0">自动备份 VDF</span>
            </div>

            <div class="space-y-2">
              <label class="block space-y-1">
                <span class="text-[11px] text-ink-muted">安装包或启动器 .exe 路径</span>
                <div class="flex items-center gap-1.5">
                  <input
                    type="text"
                    bind:value={genshinExePath}
                    placeholder="/home/deck/Downloads/yuanshen_setup_20261027.exe"
                    class="flex-1 min-w-0 rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                  />
                  <button
                    type="button"
                    onclick={() => handlePickExe("genshin")}
                    disabled={busyPickingExe}
                    class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    title="打开系统文件选择器挑选 .exe"
                  >
                    <FolderOpen class="h-3.5 w-3.5 text-accent" />
                    <span>浏览</span>
                  </button>
                </div>
              </label>

              <label class="block space-y-1">
                <span class="text-[11px] text-ink-muted">Steam 库显示名称</span>
                <input
                  type="text"
                  bind:value={genshinAppName}
                  placeholder="原神 (国服官服)"
                  class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
                />
              </label>

              <div class="space-y-1.5 pt-0.5 text-[11px] text-ink-muted">
                <label class="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" bind:checked={genshinMountSd} class="accent-accent rounded" />
                  <span>挂载 TF 卡权限 (<code class="font-mono text-[10px]">STEAM_COMPAT_MOUNTS=/run/media/</code>)</span>
                </label>
                <label class="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" bind:checked={genshinRestartSteam} class="accent-accent rounded" />
                  <span>自动安全重启 Steam（防止运行中覆盖配置）</span>
                </label>
                <label class="flex items-center gap-2 cursor-pointer">
                  <input type="checkbox" bind:checked={genshinCreateDesktop} class="accent-accent rounded" />
                  <span>同步生成桌面图标（支持桌面直接开玩+手柄）</span>
                </label>
              </div>
            </div>
          </div>

          <button
            type="button"
            onclick={handleRegisterGenshin}
            disabled={busyRegisterGenshin}
            class="ld-btn-pri w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Download class="h-3.5 w-3.5" />
            <span>{busyRegisterGenshin ? "正在写入并绑定 Proton…" : "一键写入 Steam 并绑定 Proton"}</span>
          </button>
        </div>

        <!-- STEP 3 -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class="inline-flex h-5 w-5 items-center justify-center rounded-full bg-accent text-accent-ink text-[11px] font-bold shrink-0">
                  3
                </span>
                <h3 class="text-xs font-semibold text-ink truncate">装完切目标 & 直接开玩</h3>
              </div>
              <span class="text-[10px] text-ink-subtle shrink-0">保留原前缀</span>
            </div>

            <p class="text-[11px] text-ink-muted leading-relaxed">
              运行一次安装包把启动器装到外置目录后，点下方识别出的
              <code class="font-mono text-ink">launcher.exe</code> 或
              <code class="font-mono text-ink">YuanShen.exe</code> 无损切换目标，之后即可直接启动！
            </p>

            <!-- Auto-scanned installed binaries -->
            <div class="space-y-1.5">
              <div class="flex items-center justify-between text-[11px]">
                <span class="text-ink-subtle">已扫描到的已安装程序</span>
                <span class="font-mono text-[10px] text-ink-muted">{filteredInstallations.length} 个</span>
              </div>

              {#if filteredInstallations.length > 0}
                <div class="space-y-1.5">
                  {#each filteredInstallations.slice(0, 3) as bin}
                    <div class="rounded-lg border border-border bg-panel-alt p-2 space-y-1 min-w-0">
                      <div class="flex items-center justify-between gap-2 min-w-0">
                        <span class="text-[11px] font-medium text-ink truncate">{bin.label}</span>
                        <button
                          type="button"
                          onclick={() => handleQuickRetargetGenshin(bin)}
                          class="ld-btn-ghost shrink-0 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer text-accent"
                        >
                          {primaryGenshinShortcut ? "切换至此目标" : "填入步骤 2"}
                        </button>
                      </div>
                      <p class="font-mono text-[10px] text-ink-subtle truncate" title={bin.path}>
                        {bin.path}
                      </p>
                      {#if bin.inside_compatdata}
                        <p class="text-[10px] text-warn flex items-center gap-1">
                          <AlertTriangle class="h-3 w-3 shrink-0" />
                          <span>位于 compatdata 内，切勿删除对应 Steam 快捷方式！</span>
                        </p>
                      {/if}
                    </div>
                  {/each}
                </div>
              {:else}
                <p class="rounded-lg border border-dashed border-border px-2.5 py-2 text-[11px] text-ink-subtle">
                  尚未在 <code class="font-mono">~/Games</code> 或 TF 卡扫描到已安装的
                  <code class="font-mono">launcher.exe</code> / <code class="font-mono">YuanShen.exe</code>。
                </p>
              {/if}
            </div>
          </div>

          {#if primaryGenshinShortcut}
            <div class="space-y-2">
              {#if primaryGenshinShortcut.is_installer_target}
                <div class="rounded-lg border border-amber-500/35 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-warn leading-snug">
                  当前绑定的是安装器：请点下方按钮先运行安装（安装路径选外置目录），装完后点「刷新扫描」再切换目标到 <code class="font-mono">launcher.exe</code>。
                </div>
              {/if}
              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && handleLaunchGame(primaryGenshinShortcut)}
                  disabled={busyLaunchAppId === primaryGenshinShortcut.appid_u32}
                  class="ld-btn-pri flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Play class="h-3.5 w-3.5" />
                  <span>{primaryGenshinShortcut.is_installer_target ? "启动官方安装器" : "直接启动《原神》"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => primaryGenshinShortcut && openRetargetModal(primaryGenshinShortcut)}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-2 text-xs font-medium cursor-pointer"
                >
                  <Wrench class="h-3.5 w-3.5" />
                  <span>改目标</span>
                </button>
              </div>
            </div>
          {:else}
            <div class="rounded-lg bg-panel-alt border border-border px-2.5 py-1.5 text-[11px] text-ink-subtle text-center">
              完成步骤 2 后即可在此一键直接启动
            </div>
          {/if}
        </div>
      </div>

      <!-- Controller / Gamepad Guide + First-Boot Shader Checklist (2-column) -->
      <div class="grid grid-cols-1 lg:grid-cols-2 gap-3 min-w-0">
        <!-- Gamepad Mapping Card -->
        <div class="ld-sub-tile p-3.5 space-y-2 min-w-0">
          <div class="flex items-center gap-2 text-xs font-semibold text-ink">
            <Gamepad2 class="h-4 w-4 text-accent shrink-0" />
            <span>Steam Deck 手柄映射与快捷键操作指南</span>
          </div>
          <ul class="space-y-1.5 text-[11px] text-ink-muted leading-relaxed">
            {#each genshinRecipe?.gamepad_checklist ?? [] as tip, idx}
              <li class="flex items-start gap-2">
                <span class="inline-flex h-4 w-4 items-center justify-center rounded-full bg-accent-soft text-accent font-mono text-[10px] font-semibold shrink-0 mt-0.5">
                  {idx + 1}
                </span>
                <span>{tip}</span>
              </li>
            {/each}
          </ul>
        </div>

        <!-- First-Boot & Patch Regression Checklist -->
        <div class="ld-sub-tile p-3.5 space-y-2 min-w-0">
          <div class="flex items-center gap-2 text-xs font-semibold text-ink">
            <Info class="h-4 w-4 text-warn shrink-0" />
            <span>首次启动着色器编译与版本更新排障</span>
          </div>
          <ul class="space-y-1.5 text-[11px] text-ink-muted leading-relaxed">
            {#each genshinRecipe?.first_boot_checklist ?? [] as tip}
              <li class="flex items-start gap-2">
                <span class="h-1.5 w-1.5 rounded-full bg-warn shrink-0 mt-1.5"></span>
                <span>{tip}</span>
              </li>
            {/each}
          </ul>
        </div>
      </div>
    {:else if activeEdition && activeEdition.supports_cloud_shortcut}
      <!-- ==================== 《云·原神》 Zero-Storage Official Cloud Panel ==================== -->
      <div class="grid grid-cols-1 lg:grid-cols-12 gap-3 min-w-0">
        <div class="lg:col-span-7 ld-sub-tile p-4 space-y-3 min-w-0">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <Cloud class="h-4 w-4 text-accent shrink-0" />
              <h3 class="text-sm font-semibold text-ink">《云·原神》官方云游戏（免 120 GB 存储）</h3>
            </div>
            <span class="rounded-md bg-accent-soft border border-accent/25 px-2 py-0.5 text-[10px] font-medium text-accent">
              官服米哈游通行证
            </span>
          </div>

          <p class="text-xs text-ink-muted leading-relaxed">{activeEdition.summary}</p>

          <!-- Detected Flatpak Browsers -->
          <div class="flex flex-wrap items-center gap-1.5">
            {#each overview?.cloud_browsers ?? [] as browser}
              <span
                class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[10px] font-medium {browser.installed
                  ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                  : 'bg-panel-alt border-border text-ink-subtle'}"
              >
                <span class="h-1.5 w-1.5 rounded-full {browser.installed ? 'bg-ok' : 'bg-ink-subtle'}"></span>
                <span>{browser.display_name}</span>
              </span>
            {/each}
          </div>

          <div class="space-y-2 pt-1">
            <label class="block space-y-1">
              <span class="text-[11px] text-ink-muted">Steam 快捷方式名称</span>
              <input
                type="text"
                bind:value={cloudDisplayName}
                class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
              />
            </label>
            <div class="flex flex-wrap items-center gap-4 text-[11px] text-ink-muted">
              <label class="flex items-center gap-1.5 cursor-pointer">
                <input type="checkbox" bind:checked={cloudRestartSteam} class="accent-accent rounded" />
                <span>自动重启 Steam 生效</span>
              </label>
              <label class="flex items-center gap-1.5 cursor-pointer">
                <input type="checkbox" bind:checked={cloudCreateDesktop} class="accent-accent rounded" />
                <span>同步创建桌面图标</span>
              </label>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2 pt-1">
            <button
              type="button"
              onclick={handleRegisterCloudGenshin}
              disabled={busyCloudRegister}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Cloud class="h-3.5 w-3.5" />
              <span>
                {busyCloudRegister
                  ? "正在注册云游戏快捷方式…"
                  : installedCloudBrowser
                    ? `一键加入 Steam（使用 ${installedCloudBrowser.display_name}）`
                    : "在默认浏览器打开《云·原神》"}
              </span>
            </button>
            <button
              type="button"
              onclick={() => handleOpenOfficialUrl("genshin-impact", "cn-cloud")}
              disabled={busyOpeningUrl}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer"
            >
              <ExternalLink class="h-3.5 w-3.5" />
              <span>直接打开 ys.mihoyo.com/cloud/</span>
            </button>
          </div>
        </div>

        <div class="lg:col-span-5 ld-sub-tile p-4 space-y-2.5 min-w-0">
          <div class="flex items-center gap-2 text-xs font-semibold text-ink">
            <Info class="h-4 w-4 text-accent shrink-0" />
            <span>官方时长规则与 Steam Deck 手柄建议</span>
          </div>
          <ul class="space-y-2 text-[11px] text-ink-muted leading-relaxed">
            {#each activeEdition.caveats as tip}
              <li class="flex items-start gap-2">
                <span class="h-1.5 w-1.5 rounded-full bg-accent shrink-0 mt-1.5"></span>
                <span>{tip}</span>
              </li>
            {/each}
          </ul>
        </div>
      </div>
    {:else if activeEdition}
      <!-- ==================== Honest Bilibili Server Advisory ==================== -->
      <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-4 space-y-3">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0 flex-1">
            <AlertTriangle class="h-5 w-5 text-warn shrink-0 mt-0.5" />
            <div class="space-y-1.5 min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <h3 class="text-sm font-semibold text-ink">{activeEdition.label} — 原生 Proton 兼容限制说明</h3>
                <span class="rounded-md bg-amber-500/20 px-2 py-0.5 text-[10px] font-medium text-warn">
                  如实告知 · 不推荐原生 Proton
                </span>
              </div>
              <p class="text-xs text-ink-muted leading-relaxed">{activeEdition.summary}</p>
            </div>
          </div>
          <button
            type="button"
            onclick={() => handleOpenOfficialUrl("genshin-impact", "cn-bilibili")}
            disabled={busyOpeningUrl}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer shrink-0"
          >
            <ExternalLink class="h-3.5 w-3.5" />
            <span>B 站官方详情页</span>
          </button>
        </div>

        <ul class="space-y-1.5 text-[11px] text-ink-muted pl-7">
          {#each activeEdition.caveats as c}
            <li class="list-disc">{c}</li>
          {/each}
        </ul>
      </div>
    {/if}
  </section>

  <!-- ==================== Managed Non-Steam Shortcuts ==================== -->
  <section class="ld-glass-card p-4 space-y-3 min-w-0">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <Layers class="h-4 w-4 text-accent" />
        <h2 class="text-sm font-semibold text-ink">已托管 Steam 非 Steam 快捷方式</h2>
        <span class="rounded-full bg-panel-alt border border-border px-2 py-0.5 font-mono text-[10px] text-ink-muted tabular-nums">
          {overview?.managed_shortcuts.length ?? 0}
        </span>
      </div>
      <span class="text-[11px] text-ink-subtle">
        每次修改 shortcuts.vdf / config.vdf 均自动留存 .lindeck.bak 备份并采用原子写入
      </span>
    </div>

    {#if overview && overview.managed_shortcuts.length > 0}
      <div class="space-y-2.5">
        {#each overview.managed_shortcuts as sc (sc.appid_u32)}
          <div class="ld-sub-tile p-3 flex flex-col gap-2.5 min-w-0">
            <div class="flex flex-wrap items-start justify-between gap-3">
              <div class="min-w-0 flex-1 space-y-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-xs font-semibold text-ink">{sc.app_name}</span>
                  {#if sc.recipe_id === "genshin-impact"}
                    <span class="rounded bg-accent-soft px-1.5 py-0.5 text-[10px] font-medium text-accent">
                      {sc.is_cloud_shortcut ? "云·原神" : sc.edition_id === "global" ? "原神 · 国际服" : "原神 · 国服官服"}
                    </span>
                  {/if}
                  {#if sc.is_installer_target}
                    <span class="rounded bg-amber-500/15 border border-amber-500/30 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                      安装器阶段 · 装完请点「切换目标」
                    </span>
                  {/if}
                  {#if sc.has_microsd_mount}
                    <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] text-ok">
                      TF 卡已挂载
                    </span>
                  {/if}
                  {#if !sc.allow_desktop_config}
                    <span class="rounded bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted">
                      手柄优先
                    </span>
                  {/if}
                  <span class="font-mono text-[10px] text-ink-subtle">AppID {sc.appid_u32}</span>
                </div>
                <p class="font-mono text-[11px] text-ink-muted truncate" title={sc.exe_path}>
                  {sc.exe_path}
                </p>
              </div>

              <!-- Action Buttons -->
              <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onclick={() => handleLaunchGame(sc)}
                  disabled={busyLaunchAppId === sc.appid_u32}
                  class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Play class="h-3 w-3" />
                  <span>{busyLaunchAppId === sc.appid_u32 ? "启动中…" : "直接启动"}</span>
                </button>

                <button
                  type="button"
                  onclick={() => handleCreateDesktopIcon(sc)}
                  disabled={busyDesktopAppId === sc.appid_u32}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Monitor class="h-3 w-3" />
                  <span>{sc.desktop_shortcut_exists ? "刷新桌面图标" : "桌面图标"}</span>
                </button>

                {#if !sc.is_cloud_shortcut}
                  <button
                    type="button"
                    onclick={() => openRetargetModal(sc)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                  >
                    <Wrench class="h-3 w-3" />
                    <span>切换目标 EXE</span>
                  </button>
                {/if}
              </div>
            </div>

            <!-- Inline 1-Click Proton Switcher for Windows/Proton shortcuts -->
            {#if !sc.is_cloud_shortcut}
              <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-2">
                <div class="flex flex-wrap items-center gap-2 min-w-0">
                  <span class="text-[11px] text-ink-subtle shrink-0">兼容层 Proton：</span>
                  <select
                    bind:value={shortcutProtonDrafts[sc.appid_u32]}
                    aria-label={`为 ${sc.app_name} 选择 Proton 版本`}
                    class="rounded-lg border border-border bg-panel-alt px-2 py-1 text-[11px] text-ink focus:outline-none focus:border-accent"
                  >
                    {#each overview.proton_tools as tool}
                      <option value={tool.tool_id}>{tool.display_name}</option>
                    {/each}
                  </select>
                  <button
                    type="button"
                    onclick={() => handleSwitchProton(sc)}
                    disabled={busyProtonAppId === sc.appid_u32 ||
                      shortcutProtonDrafts[sc.appid_u32] === sc.proton_tool}
                    class="ld-btn-ghost rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-45"
                  >
                    {busyProtonAppId === sc.appid_u32 ? "应用中…" : "应用 Proton"}
                  </button>
                </div>

                {#if sc.launch_options}
                  <span class="font-mono text-[10px] text-ink-subtle truncate max-w-full sm:max-w-[340px]" title={sc.launch_options}>
                    启动项：{sc.launch_options}
                  </span>
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {:else}
      <div class="rounded-xl border border-dashed border-border p-4 text-center text-xs text-ink-subtle">
        当前 Steam 账号暂无已托管的非 Steam 游戏快捷方式，可在上方《原神》引导或下方「通用 Windows 游戏导入」中一键添加。
      </div>
    {/if}
  </section>

  <!-- ==================== Generic Windows Game / Launcher Importer (Collapsible) ==================== -->
  <section class="ld-glass-card p-4 space-y-3 min-w-0">
    <button
      type="button"
      onclick={() => (showGenericImporter = !showGenericImporter)}
      class="w-full flex flex-wrap items-center justify-between gap-2 text-left cursor-pointer"
      aria-expanded={showGenericImporter}
    >
      <div class="flex items-center gap-2 min-w-0">
        <span class="inline-flex h-7 w-7 items-center justify-center rounded-lg bg-panel-alt border border-border text-accent shrink-0">
          <Plus class="h-4 w-4" />
        </span>
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-sm font-semibold text-ink">通用 Windows 游戏 / 启动器导入</h2>
            <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted">
              支持任意正版 .exe · 自动挂载 TF 卡 · Steam Input 手柄
            </span>
          </div>
          <p class="text-[11px] text-ink-muted">
            一键将任意 Windows 安装包或单机/启动器 .exe（如 Epic、GOG、战网、官方《云·原神》PC 端等）注册至 Steam 并绑定 Proton
          </p>
        </div>
      </div>

      <span class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs text-ink-muted shrink-0">
        <span>{showGenericImporter ? "收起表单" : "展开导入"}</span>
        {#if showGenericImporter}
          <ChevronUp class="h-3.5 w-3.5" />
        {:else}
          <ChevronDown class="h-3.5 w-3.5" />
        {/if}
      </span>
    </button>

    {#if showGenericImporter}
      <div class="border-t border-border pt-3 grid grid-cols-1 md:grid-cols-2 gap-3 min-w-0">
        <label class="space-y-1 min-w-0">
          <span class="text-[11px] text-ink-muted">游戏 / 启动器名称</span>
          <input
            type="text"
            bind:value={customAppName}
            placeholder="例如：官方云·原神客户端 / GOG Galaxy / 单机游戏名"
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
          />
        </label>

        <label class="space-y-1 min-w-0">
          <span class="text-[11px] text-ink-muted">Windows .exe 绝对路径（支持 ~ 缩写）</span>
          <div class="flex items-center gap-1.5">
            <input
              type="text"
              bind:value={customExePath}
              placeholder="/home/deck/Downloads/GameSetup.exe"
              class="flex-1 min-w-0 rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
            />
            <button
              type="button"
              onclick={() => handlePickExe("custom")}
              disabled={busyPickingExe}
              class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>浏览</span>
            </button>
          </div>
        </label>

        <label class="space-y-1 min-w-0">
          <span class="text-[11px] text-ink-muted">绑定 Proton 兼容层</span>
          <select
            bind:value={customProtonTool}
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
          >
            {#each overview?.proton_tools ?? [] as tool}
              <option value={tool.tool_id}>{tool.display_name}</option>
            {/each}
          </select>
        </label>

        <label class="space-y-1 min-w-0">
          <span class="text-[11px] text-ink-muted">附加启动选项（可选，例如 MANGOHUD=1 %command%）</span>
          <input
            type="text"
            bind:value={customExtraLaunch}
            placeholder="留空则默认自动启用 TF 卡挂载"
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
          />
        </label>

        <div class="md:col-span-2 flex flex-wrap items-center justify-between gap-3 pt-1">
          <div class="flex flex-wrap items-center gap-4 text-[11px] text-ink-muted">
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={customMountSd} class="accent-accent rounded" />
              <span>挂载 TF 卡 (/run/media/)</span>
            </label>
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={customRestartSteam} class="accent-accent rounded" />
              <span>自动安全重启 Steam</span>
            </label>
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" bind:checked={customCreateDesktop} class="accent-accent rounded" />
              <span>同时生成桌面图标</span>
            </label>
          </div>

          <button
            type="button"
            onclick={handleRegisterCustomGame}
            disabled={busyRegisterCustom}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <FolderOpen class="h-3.5 w-3.5" />
            <span>{busyRegisterCustom ? "正在写入 Steam…" : "一键注册到 Steam"}</span>
          </button>
        </div>
      </div>
    {/if}
  </section>

  <!-- ==================== Honest Expandable Future Roadmap Matrix ==================== -->
  <section class="ld-glass-card p-4 space-y-3 min-w-0">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <Sparkles class="h-4 w-4 text-accent" />
        <h2 class="text-sm font-semibold text-ink">后续可扩展游戏兼容榜（原生 Proton 诚实实测）</h2>
      </div>
      <span class="text-[11px] text-ink-subtle">只读预览 · 不误导、不提供反作弊绕过</span>
    </div>

    <div class="grid grid-cols-1 md:grid-cols-3 gap-3 min-w-0">
      {#each roadmapRecipes as item (item.id)}
        {@const badge = compatBadgeMeta(item.compat_tier)}
        <div class="ld-sub-tile p-3.5 space-y-2 flex flex-col justify-between min-w-0">
          <div class="space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-1.5">
              <h3 class="text-xs font-semibold text-ink">{item.name}</h3>
              <span
                class="inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] font-medium {badge.pillClass}"
              >
                <span class="h-1.5 w-1.5 rounded-full {badge.dotClass}"></span>
                <span>{item.compat_label}</span>
              </span>
            </div>
            <p class="text-[11px] text-ink-subtle">{item.subtitle}</p>
            {#each item.caveats as note}
              <p class="text-[11px] text-ink-muted leading-relaxed">{note}</p>
            {/each}
          </div>

          <div class="flex items-center justify-between pt-1 border-t border-border text-[10px] text-ink-subtle">
            <span>参考空间：约 {item.disk_required_gb} GB</span>
            <span>目录驱动可扩展</span>
          </div>
        </div>
      {/each}
    </div>
  </section>
</div>

<!-- ==================== Retarget Shortcut Modal ==================== -->
{#if retargetModalTarget}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 backdrop-blur-sm p-4"
    role="dialog"
    aria-modal="true"
    aria-label="切换非 Steam 游戏启动目标"
  >
    <div class="ld-popover w-full max-w-lg p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="space-y-0.5 min-w-0">
          <h3 class="text-sm font-semibold text-ink">
            切换「{retargetModalTarget.app_name}」启动目标
          </h3>
          <p class="text-[11px] text-ink-muted">
            将保留原 AppID <code class="font-mono text-ink">{retargetModalTarget.appid_u32}</code> 与现有
            Proton 前缀（<code class="font-mono">compatdata</code>），不会重新下载或丢失数据。
          </p>
        </div>
        <button
          type="button"
          onclick={() => !busyRetarget && (retargetModalTarget = null)}
          aria-label="关闭弹窗"
          class="rounded-lg p-1 text-ink-muted hover:text-ink hover:bg-panel-alt cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      {#if filteredInstallations.length > 0}
        <div class="space-y-1.5">
          <span class="text-[11px] text-ink-subtle">快速选择已扫描到的可执行文件：</span>
          <div class="space-y-1 max-h-36 overflow-y-auto">
            {#each filteredInstallations as bin}
              <button
                type="button"
                onclick={() => (retargetExePath = bin.path)}
                class="w-full text-left rounded-lg border px-2.5 py-1.5 text-[11px] cursor-pointer transition-colors {retargetExePath === bin.path
                  ? 'border-accent bg-accent-soft text-ink'
                  : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
              >
                <div class="font-medium truncate">{bin.label}</div>
                <div class="font-mono text-[10px] text-ink-subtle truncate">{bin.path}</div>
              </button>
            {/each}
          </div>
        </div>
      {/if}

      <div class="space-y-2.5">
        <label class="block space-y-1">
          <span class="text-[11px] text-ink-muted">新的目标 .exe 路径</span>
          <div class="flex items-center gap-1.5">
            <input
              type="text"
              bind:value={retargetExePath}
              placeholder="/run/media/mmcblk0p1/Games/GenshinImpact/launcher.exe"
              class="flex-1 min-w-0 rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-[11px] text-ink focus:outline-none focus:border-accent"
            />
            <button
              type="button"
              onclick={() => handlePickExe("retarget")}
              disabled={busyPickingExe}
              class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>浏览</span>
            </button>
          </div>
        </label>

        <label class="block space-y-1">
          <span class="text-[11px] text-ink-muted">显示名称（可选修改）</span>
          <input
            type="text"
            bind:value={retargetNewName}
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
          />
        </label>

        <label class="flex items-center gap-2 text-[11px] text-ink-muted cursor-pointer">
          <input type="checkbox" bind:checked={retargetRestartSteam} class="accent-accent rounded" />
          <span>自动安全重启 Steam 立即生效</span>
        </label>
      </div>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={() => (retargetModalTarget = null)}
          disabled={busyRetarget}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          onclick={confirmRetarget}
          disabled={busyRetarget}
          class="ld-btn-pri rounded-xl px-4 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          {busyRetarget ? "正在切换目标…" : "确认切换目标"}
        </button>
      </div>
    </div>
  </div>
{/if}
