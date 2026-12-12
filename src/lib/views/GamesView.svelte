<script lang="ts">
  import { onMount } from "svelte";
  import {
    Check,
    Download,
    FolderOpen,
    Layers,
    Monitor,
    Play,
    Plus,
    RefreshCw,
    Rocket,
    ShieldCheck,
    Sparkles,
    Stethoscope,
    Wrench,
    X,
  } from "lucide-svelte";
  import GenshinSection from "../components/GenshinSection.svelte";
  import {
    applyGameDisplayFix,
    createGameDesktopShortcut,
    diagnoseGenshinCrashLogs,
    inspectGameHub,
    installCommunityProtonRuntime,
    launchGameSmartProton,
    launchManagedGame,
    pickGameExePath,
    registerNonSteamGame,
    repairManagedGameShortcut,
    retargetNonSteamShortcut,
    updateGameProtonTool,
    type DetectedGameBinary,
    type GameCrashDiagnosis,
    type GameHubOverview,
    type GameRecipe,
    type ManagedGameShortcut,
    type SmartProtonLaunchResult,
  } from "../games_api";
  import { portal } from "../portal";
  import { toast } from "../toast.svelte";

  type GameHubSectionId = "genshin" | "shortcuts" | "generic";

  // ==================== Core State ====================

  let activeSection = $state<GameHubSectionId>("genshin");
  let overview = $state<GameHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let selectedAccountId = $state<string>("");

  // Generic Windows Game importer state
  let customAppName = $state<string>("");
  let customExePath = $state<string>("");
  let customProtonTool = $state<string>("proton_experimental");
  let customExtraLaunch = $state<string>("");
  let customMountSd = $state<boolean>(false);
  let customRestartSteam = $state<boolean>(true);
  let customCreateDesktop = $state<boolean>(false);
  let initializedCustomDefaults = $state<boolean>(false);
  let busyRegisterCustom = $state<boolean>(false);

  // Per-shortcut actions in "已托管游戏" section
  let shortcutProtonDrafts = $state<Record<number, string>>({});
  let busyLaunchAppId = $state<number | null>(null);
  let busySmartLaunchAppId = $state<number | null>(null);
  let busyRepairAppId = $state<number | null>(null);
  let busyDesktopAppId = $state<number | null>(null);
  let busyProtonAppId = $state<number | null>(null);
  let busyDisplayFixAppId = $state<number | null>(null);
  let busyQuickSwitchAppId = $state<number | null>(null);
  let busyDiagnosingCrashAppId = $state<number | null>(null);
  let busyInstallingDwProton = $state<boolean>(false);
  let busyPickingExe = $state<boolean>(false);
  let crashDiagnosisReport = $state<GameCrashDiagnosis | null>(null);
  let showCrashExcerpt = $state<boolean>(false);
  let shortcutLaunchReport = $state<SmartProtonLaunchResult | null>(null);

  // Shared Retarget Modal (portaled to document.body)
  let retargetModalTarget = $state<ManagedGameShortcut | null>(null);
  let retargetExePath = $state<string>("");
  let retargetNewName = $state<string>("");
  let retargetRestartSteam = $state<boolean>(true);
  let busyRetarget = $state<boolean>(false);

  // ==================== Derived Data ====================

  let roadmapRecipes = $derived<GameRecipe[]>(
    (overview?.recipes ?? []).filter((r) => r.roadmap_only),
  );

  let detectedInstallations = $derived<DetectedGameBinary[]>(
    overview?.detected_installations ?? [],
  );

  // ==================== Lifecycle & Shared Helpers ====================

  async function refreshHub(showToast = false) {
    loading = true;
    try {
      const data = await inspectGameHub();
      overview = data;

      if (!selectedAccountId && data.active_account_id) {
        selectedAccountId = data.active_account_id;
      }

      if (!initializedCustomDefaults) {
        customMountSd = data.has_removable_storage;
        initializedCustomDefaults = true;
      }

      if (data.recommended_proton_tool) {
        const customInstalled = data.proton_tools.some(
          (t) => t.tool_id === customProtonTool && t.installed,
        );
        if (!customInstalled) {
          customProtonTool = data.recommended_proton_tool;
        }
      }

      const drafts: Record<number, string> = {};
      for (const sc of data.managed_shortcuts) {
        drafts[sc.appid_u32] = sc.proton_tool ?? data.recommended_proton_tool;
      }
      shortcutProtonDrafts = drafts;

      if (showToast) {
        toast.ok(
          `游戏专区环境已刷新（${data.proton_tools.filter((p) => p.installed).length} 个已装兼容层 · ${data.managed_shortcuts.length} 个非 Steam 快捷方式）`,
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

  function openRetargetModal(sc: ManagedGameShortcut, prefillPath?: string) {
    retargetModalTarget = sc;
    retargetNewName = sc.app_name;
    retargetExePath = prefillPath ?? detectedInstallations[0]?.path ?? sc.exe_path;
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

  async function handlePickExe(target: "custom" | "retarget") {
    if (busyPickingExe) return;
    busyPickingExe = true;
    try {
      const picked = await pickGameExePath(target === "custom");
      if (!picked) return;
      if (target === "custom") {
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

  async function handleSmartProtonLaunch(sc: ManagedGameShortcut) {
    if (busySmartLaunchAppId !== null) return;
    busySmartLaunchAppId = sc.appid_u32;
    try {
      const res = await launchGameSmartProton({
        appidU32: sc.appid_u32,
        preferredProton: shortcutProtonDrafts[sc.appid_u32] || sc.proton_tool || null,
        accountId: selectedAccountId || null,
        autoFallback: true,
      });
      shortcutLaunchReport = res;
      if (res.launched) {
        toast.ok(res.message);
      } else {
        toast.warn(res.diagnosis_summary || res.message);
      }
      await refreshHub(false);
    } catch (e) {
      toast.error(`智能启动「${sc.app_name}」失败：${String(e)}`);
    } finally {
      busySmartLaunchAppId = null;
    }
  }

  async function handleRepairShortcut(sc: ManagedGameShortcut, resetPrefix = false) {
    if (busyRepairAppId !== null) return;
    busyRepairAppId = sc.appid_u32;
    try {
      const res = await repairManagedGameShortcut({
        appidU32: sc.appid_u32,
        preferredProton: shortcutProtonDrafts[sc.appid_u32] || overview?.recommended_proton_tool || null,
        resetPrefix,
        accountId: selectedAccountId || null,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`自动修复失败：${String(e)}`);
    } finally {
      busyRepairAppId = null;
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
    const nextTool = shortcutProtonDrafts[sc.appid_u32];
    if (!nextTool) return;
    busyProtonAppId = sc.appid_u32;
    try {
      const res = await updateGameProtonTool({
        appidU32: sc.appid_u32,
        protonToolName: nextTool,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换 Proton 兼容层失败：${String(e)}`);
    } finally {
      busyProtonAppId = null;
    }
  }

  async function handleInstantSwitchTarget(sc: ManagedGameShortcut, targetExePath: string, label: string) {
    if (busyQuickSwitchAppId !== null) return;
    busyQuickSwitchAppId = sc.appid_u32;
    try {
      const res = await retargetNonSteamShortcut({
        appidU32: sc.appid_u32,
        newExePath: targetExePath,
        newName: sc.app_name,
        accountId: selectedAccountId || null,
        restartSteam: true,
      });
      toast.ok(`已一键切换为「${label}」：${res.message}`);
      await refreshHub(false);
    } catch (e) {
      toast.error(`切换目标失败：${String(e)}`);
    } finally {
      busyQuickSwitchAppId = null;
    }
  }

  async function handleApplyDisplayFix(
    sc: ManagedGameShortcut,
    disableWineDecor: boolean,
    unityBorderless: boolean | null,
  ) {
    if (busyDisplayFixAppId !== null) return;
    busyDisplayFixAppId = sc.appid_u32;
    try {
      const res = await applyGameDisplayFix({
        appidU32: sc.appid_u32,
        disableWineWindowDecorations: disableWineDecor,
        enableUnityBorderless1280x800: unityBorderless,
        accountId: selectedAccountId || null,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`应用显示修复失败：${String(e)}`);
    } finally {
      busyDisplayFixAppId = null;
    }
  }

  async function handleDiagnoseCrashLogs(sc: ManagedGameShortcut) {
    if (busyDiagnosingCrashAppId !== null) return;
    busyDiagnosingCrashAppId = sc.appid_u32;
    showCrashExcerpt = false;
    try {
      const report = await diagnoseGenshinCrashLogs(sc.appid_u32);
      crashDiagnosisReport = report;
      if (report.recommend_install_dwproton) {
        toast.warn(report.summary);
      } else if (report.found_logs) {
        toast.info(report.summary);
      } else {
        toast.info("当前前缀尚未发现崩溃日志");
      }
    } catch (e) {
      toast.error(`读取崩溃日志失败：${String(e)}`);
    } finally {
      busyDiagnosingCrashAppId = null;
    }
  }

  async function handleInstallDwProtonFromDiag(appid: number | null) {
    if (busyInstallingDwProton) return;
    busyInstallingDwProton = true;
    try {
      const res = await installCommunityProtonRuntime({
        runtimeId: "dwproton",
        bindAppidU32: appid,
        restartSteam: true,
      });
      toast.ok(res.message);
      await refreshHub(false);
    } catch (e) {
      toast.error(`安装 DW-Proton 失败：${String(e)}`);
    } finally {
      busyInstallingDwProton = false;
    }
  }

  function findDetectedGameExe(kind: "game_exe" | "launcher"): DetectedGameBinary | null {
    return detectedInstallations.find((b) => b.kind === kind) ?? null;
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
        SteamOS 分游戏模块化兼容专区 · 一键部署、大版本原前缀无损更新与非 Steam 快捷方式管理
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

  <!-- ==================== Modular Game Hub Section Switcher ==================== -->
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div
      class="ld-seg inline-flex flex-wrap items-center gap-1"
      role="tablist"
      aria-label="游戏专区子板块切换"
    >
      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "genshin"}
        onclick={() => (activeSection = "genshin")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'genshin'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Sparkles class="h-3.5 w-3.5 {activeSection === 'genshin' ? 'text-accent' : ''}" />
        <span>原神</span>
        <span class="rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.2 text-[9px] font-medium text-ok">
          已通关
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "shortcuts"}
        onclick={() => (activeSection = "shortcuts")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'shortcuts'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Layers class="h-3.5 w-3.5 {activeSection === 'shortcuts' ? 'text-accent' : ''}" />
        <span>已托管游戏</span>
        <span class="rounded-full bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-[10px] text-ink-muted tabular-nums">
          {overview?.managed_shortcuts.length ?? 0}
        </span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={activeSection === "generic"}
        onclick={() => (activeSection = "generic")}
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors {activeSection === 'generic'
          ? 'ld-seg-active text-ink'
          : 'text-ink-muted hover:text-ink'}"
      >
        <Plus class="h-3.5 w-3.5 {activeSection === 'generic' ? 'text-accent' : ''}" />
        <span>通用导入与扩展榜</span>
      </button>
    </div>

    <span class="text-[11px] text-ink-subtle hidden md:inline">
      模块化分区架构 · 后续新游戏配方将独立挂载至顶栏
    </span>
  </div>

  <!-- ==================== Active Section Content ==================== -->
  {#if activeSection === "genshin"}
    <GenshinSection
      {overview}
      {selectedAccountId}
      {refreshHub}
      {openRetargetModal}
      onOpenShortcutsTab={() => (activeSection = "shortcuts")}
    />
  {:else if activeSection === "shortcuts"}
    <!-- ==================== Section 2: Managed Non-Steam Shortcuts ==================== -->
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
                        安装器阶段 · 装完请切换目标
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
                    {#if sc.needs_dwproton_for_cn_genshin}
                      <span class="rounded bg-amber-500/15 border border-amber-500/35 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                        建议绑定 DW-Proton 防 1 分钟闪退
                      </span>
                    {/if}
                    {#if sc.wine_borderless_applied}
                      <span class="rounded bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] text-ok">
                        启动器无边框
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
                  {#if sc.needs_auto_repair && !sc.is_cloud_shortcut}
                    <button
                      type="button"
                      onclick={() => handleRepairShortcut(sc, false)}
                      disabled={busyRepairAppId === sc.appid_u32}
                      class="rounded-lg border border-rose-500/40 bg-rose-500/15 hover:bg-rose-500/25 text-danger inline-flex items-center gap-1 px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Wrench class="h-3 w-3" />
                      <span>{busyRepairAppId === sc.appid_u32 ? "修复中…" : "一键修复"}</span>
                    </button>
                  {/if}

                  {#if !sc.is_cloud_shortcut}
                    <button
                      type="button"
                      onclick={() => handleSmartProtonLaunch(sc)}
                      disabled={busySmartLaunchAppId === sc.appid_u32}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Rocket class="h-3 w-3" />
                      <span>{busySmartLaunchAppId === sc.appid_u32 ? "匹配启动中…" : "智能启动"}</span>
                    </button>
                  {/if}

                  <button
                    type="button"
                    onclick={() => handleLaunchGame(sc)}
                    disabled={busyLaunchAppId === sc.appid_u32}
                    class="{sc.is_cloud_shortcut ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Play class="h-3 w-3" />
                    <span>{busyLaunchAppId === sc.appid_u32 ? "启动中…" : "Steam 启动"}</span>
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

              {#if sc.launch_issues.length > 0 && !sc.is_cloud_shortcut}
                <div class="rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[10px] text-warn space-y-0.5">
                  {#each sc.launch_issues as iss}
                    <div>• {iss}</div>
                  {/each}
                </div>
              {/if}

              {#if !sc.is_cloud_shortcut}
                {@const detectedGameExe = sc.recipe_id === "genshin-impact" ? findDetectedGameExe("game_exe") : null}
                {@const detectedLauncherExe = sc.recipe_id === "genshin-impact" ? findDetectedGameExe("launcher") : null}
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

                <div class="flex flex-wrap items-center gap-1.5 border-t border-border/60 pt-2">
                  {#if detectedGameExe && sc.exe_path.toLowerCase() !== detectedGameExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() => handleInstantSwitchTarget(sc, detectedGameExe.path, "游戏本体直启")}
                      disabled={busyQuickSwitchAppId === sc.appid_u32}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium text-accent cursor-pointer disabled:opacity-50"
                    >
                      <Play class="h-3 w-3" />
                      <span>{busyQuickSwitchAppId === sc.appid_u32 ? "切换中…" : "一键切回本体直启 (YuanShen.exe)"}</span>
                    </button>
                  {/if}
                  {#if detectedLauncherExe && sc.exe_path.toLowerCase() !== detectedLauncherExe.path.toLowerCase()}
                    <button
                      type="button"
                      onclick={() => handleInstantSwitchTarget(sc, detectedLauncherExe.path, "官方启动器")}
                      disabled={busyQuickSwitchAppId === sc.appid_u32}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                    >
                      <Download class="h-3 w-3" />
                      <span>{busyQuickSwitchAppId === sc.appid_u32 ? "切换中…" : "切回米哈游启动器更新 (launcher.exe)"}</span>
                    </button>
                  {/if}
                  <button
                    type="button"
                    onclick={() => handleApplyDisplayFix(sc, true, null)}
                    disabled={busyDisplayFixAppId === sc.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    {#if sc.wine_borderless_applied}
                      <Check class="h-3 w-3 text-ok" />
                    {:else}
                      <Monitor class="h-3 w-3 text-accent" />
                    {/if}
                    <span>{sc.wine_borderless_applied ? "已修启动器顶部裁切" : "修复启动器裁切 (无边框)"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() => handleApplyDisplayFix(sc, false, !sc.has_borderless_window_args)}
                    disabled={busyDisplayFixAppId === sc.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <span>{sc.has_borderless_window_args ? "取消 1280×800 桌面无边框" : "桌面键盘 1280×800 无边框"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() => handleDiagnoseCrashLogs(sc)}
                    disabled={busyDiagnosingCrashAppId === sc.appid_u32}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <Stethoscope class="h-3 w-3 text-accent" />
                    <span>{busyDiagnosingCrashAppId === sc.appid_u32 ? "分析中…" : "诊断闪退日志"}</span>
                  </button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {:else}
        <div class="rounded-xl border border-dashed border-border p-4 text-center text-xs text-ink-subtle">
          当前 Steam 账号暂无已托管的非 Steam 游戏快捷方式，可在「原神」板块或「通用导入与扩展榜」中一键添加。
        </div>
      {/if}

      {#if shortcutLaunchReport}
        <div class="rounded-xl border border-border bg-panel-alt p-3 space-y-1.5 text-[11px]">
          <div class="flex items-center justify-between gap-2">
            <span class="font-semibold {shortcutLaunchReport.launched ? 'text-ok' : 'text-danger'}">
              {shortcutLaunchReport.message}
            </span>
            <button
              type="button"
              onclick={() => (shortcutLaunchReport = null)}
              class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer"
              aria-label="关闭启动反馈"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
          <p class="text-ink-muted">{shortcutLaunchReport.diagnosis_summary}</p>
        </div>
      {/if}

      {#if crashDiagnosisReport}
        <div
          class="rounded-xl border p-3.5 space-y-2 {crashDiagnosisReport.recommend_install_dwproton
            ? 'border-amber-500/40 bg-amber-500/10'
            : 'border-border bg-panel-alt'}"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="space-y-1 min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <Stethoscope class="h-3.5 w-3.5 text-accent shrink-0" />
                <span class="text-xs font-semibold text-ink">游戏崩溃日志自动诊断结果</span>
                <span class="rounded bg-panel border border-border px-1.5 py-0.5 font-mono text-[10px] text-ink-muted">
                  {crashDiagnosisReport.detected_issue_code}
                </span>
              </div>
              <p class="text-[11px] font-medium text-ink leading-relaxed">{crashDiagnosisReport.summary}</p>
              <p class="text-[11px] text-ink-muted leading-relaxed">{crashDiagnosisReport.recommendation}</p>
            </div>
            <button
              type="button"
              onclick={() => (crashDiagnosisReport = null)}
              class="ld-btn-ghost h-6 w-6 rounded-md flex items-center justify-center cursor-pointer shrink-0"
              aria-label="关闭崩溃诊断面板"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            {#if crashDiagnosisReport.recommend_install_dwproton && !overview?.has_dwproton_installed}
              <button
                type="button"
                onclick={() => handleInstallDwProtonFromDiag(crashDiagnosisReport?.appid_u32 ?? null)}
                disabled={busyInstallingDwProton}
                class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <Download class="h-3.5 w-3.5" />
                <span>{busyInstallingDwProton ? "安装中…" : "一键国内直连安装并绑定 DW-Proton"}</span>
              </button>
            {/if}
            {#if crashDiagnosisReport.excerpt}
              <button
                type="button"
                onclick={() => (showCrashExcerpt = !showCrashExcerpt)}
                class="ld-btn-ghost rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                {showCrashExcerpt ? "收起原始崩溃栈" : "查看原始崩溃栈"}
              </button>
            {/if}
          </div>

          {#if showCrashExcerpt && crashDiagnosisReport.excerpt}
            <pre class="max-h-44 overflow-auto rounded-lg border border-border bg-black/45 p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{crashDiagnosisReport.excerpt}</pre>
          {/if}
        </div>
      {/if}
    </section>
  {:else}
    <!-- ==================== Section 3: Generic Windows Importer + Honest Expandable Roadmap ==================== -->
    <section class="ld-glass-card p-4 space-y-3 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <span class="inline-flex h-7 w-7 items-center justify-center rounded-lg bg-panel-alt border border-border text-accent shrink-0">
            <Plus class="h-4 w-4" />
          </span>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-sm font-semibold text-ink">通用 Windows 游戏 / 启动器导入</h2>
              <span class="rounded-md bg-panel-alt border border-border px-1.5 py-0.5 text-[10px] text-ink-muted">
                支持任意正版 .exe · 自动防死挂载 · Steam Input 手柄
              </span>
            </div>
            <p class="text-[11px] text-ink-muted">
              一键将任意 Windows 安装包或单机/启动器 .exe（如 Epic、GOG、战网、官方《云·原神》PC 端等）注册至 Steam 并绑定 Proton
            </p>
          </div>
        </div>
      </div>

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
            placeholder="留空则按本机是否插 TF 卡自动处理挂载"
            class="w-full rounded-lg border border-border bg-panel-alt px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
          />
        </label>

        <div class="md:col-span-2 flex flex-wrap items-center justify-between gap-3 pt-1">
          <div class="flex flex-wrap items-center gap-4 text-[11px] text-ink-muted">
            <label class="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                bind:checked={customMountSd}
                disabled={!overview?.has_removable_storage}
                class="accent-accent rounded disabled:opacity-45"
              />
              <span>
                挂载 TF 卡权限
                {#if overview && !overview.has_removable_storage}
                  <span class="text-ok">（未插卡已关闭）</span>
                {/if}
              </span>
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
    </section>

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
              <span>待挂载独立板块</span>
            </div>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>

<!-- ==================== Shared Retarget Shortcut Modal (Portaled to document.body) ==================== -->
{#if retargetModalTarget}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="切换非 Steam 游戏启动目标"
  >
    <button
      type="button"
      aria-label="关闭切换目标弹窗"
      onclick={() => !busyRetarget && (retargetModalTarget = null)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>
    <div class="ld-popover relative z-10 w-full max-w-lg p-5 space-y-4">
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

      {#if detectedInstallations.length > 0}
        <div class="space-y-1.5">
          <span class="text-[11px] text-ink-subtle">快速选择已扫描到的可执行文件：</span>
          <div class="space-y-1 max-h-36 overflow-y-auto">
            {#each detectedInstallations as bin}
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
              placeholder="/home/deck/Games/GenshinImpact/launcher.exe"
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
          onclick={() => !busyRetarget && (retargetModalTarget = null)}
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
