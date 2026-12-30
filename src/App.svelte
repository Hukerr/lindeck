<script lang="ts">
  import { onMount } from "svelte";
  import {
    AppWindow,
    ArrowUpCircle,
    Download,
    FileClock,
    FileText,
    FolderOpen,
    Gamepad2,
    Globe,
    HardDrive,
    LayoutDashboard,
    MonitorPlay,
    Moon,
    Puzzle,
    RefreshCw,
    Settings,
    Sparkles,
    Sun,
    Type,
    X,
  } from "lucide-svelte";
  import {
    applyUpdate,
    checkForUpdates,
    getBootstrap,
    isTauriRuntime,
    saveSettings,
    skipUpdateVersion,
    snoozeUpdate,
  } from "./lib/api";
  import ReleaseNotesView from "./lib/components/ReleaseNotesView.svelte";
  import { themeStore, type ReadingScale } from "./lib/theme.svelte";
  import { toast } from "./lib/toast.svelte";
  import { startMakoUpdates } from "./lib/mako.svelte";
  import type {
    AppSettings,
    EnvironmentInfo,
    NavTab,
    UpdateCheckReport,
  } from "./lib/types";
  import AuditView from "./lib/views/AuditView.svelte";
  import FilesView from "./lib/views/FilesView.svelte";
  import GameModeView from "./lib/views/GameModeView.svelte";
  import GamesView from "./lib/views/GamesView.svelte";
  import ModsView from "./lib/views/ModsView.svelte";
  import NetworkView from "./lib/views/NetworkView.svelte";
  import OverviewView from "./lib/views/OverviewView.svelte";
  import SettingsView from "./lib/views/SettingsView.svelte";
  import SoftwareView from "./lib/views/SoftwareView.svelte";
  import StorageView from "./lib/views/StorageView.svelte";
  import StreamingView from "./lib/views/StreamingView.svelte";

  let activeTab = $state<NavTab>("overview");
  let mainScrollEl = $state<HTMLElement | null>(null);
  let appVersion = $state("0.9.36");

  $effect(() => {
    // Always reset main viewport scroll to top when switching top-level tabs
    activeTab;
    mainScrollEl?.scrollTo({ top: 0, behavior: "instant" });
  });
  let trayAvailable = $state(false);
  let previewMode = $state(!isTauriRuntime());

  // Dual-source low-disruption updater state
  let updateReport = $state<UpdateCheckReport | null>(null);
  let checkingUpdate = $state(false);
  let applyingUpdate = $state(false);
  let bannerDismissed = $state(false);
  let showReleaseNotesModal = $state(false);

  let env = $state<EnvironmentInfo>({
    os_name: "SteamOS",
    os_version: "",
    is_steamos: false,
    kernel_version: "",
    arch: "x86_64",
    session_mode: "desktop",
    desktop_env: "KDE Plasma",
    is_wayland: false,
    is_appimage: false,
    data_dir: "",
    home_dir: "",
    platform: "linux",
  });

  let settings = $state<AppSettings>({
    theme: "dark",
    dark_tint: "dusk",
    minimize_to_tray_on_close: true,
    overview_refresh_ms: 2000,
    preferred_speedtest_node: "cloudflare",
    ping_target: "1.1.1.1",
    update_source_pref: "auto",
    gitcode_repo: "alltogether/lindeck",
    gitcode_token: "",
  });

  const NAV_GROUPS: {
    group: string;
    items: { id: NavTab; label: string }[];
  }[] = [
    {
      group: "系统与设备",
      items: [
        { id: "overview", label: "系统总览" },
        { id: "files", label: "文件管理" },
        { id: "storage", label: "存储与 Steam" },
        { id: "network", label: "网络与诊断" },
      ],
    },
    {
      group: "游戏与生态",
      items: [
        { id: "games", label: "游戏专区" },
        { id: "gamemode", label: "游戏模式与插件" },
        { id: "streaming", label: "串流中心" },
        { id: "software", label: "软件专区" },
        { id: "mods", label: "模组管理" },
      ],
    },
    {
      group: "维护与设置",
      items: [
        { id: "audit", label: "操作审计" },
        { id: "settings", label: "偏好设置" },
      ],
    },
  ];

  function scaleLabel(scale: ReadingScale): string {
    if (scale === "standard") return "标准";
    if (scale === "large") return "超大";
    return "舒适";
  }

  function handleCycleScale() {
    const next = themeStore.cycleScale();
    const label =
      next === "standard"
        ? "标准清晰（外接大屏推荐）"
        : next === "large"
          ? "超大护眼（掌机远距阅读）"
          : "掌机舒适大字（默认推荐）";
    toast.info(`已切换排版字号：${label}`);
  }

  async function runCheckUpdate(force: boolean) {
    if (checkingUpdate) return;
    checkingUpdate = true;
    try {
      const report = await checkForUpdates(force);
      if (report) {
        updateReport = report;
        if (force) {
          bannerDismissed = false;
          if (report.has_update && report.latest_version) {
            toast.ok(
              `发现新版本 v${report.latest_version}（已择优：${report.selected_label ?? "自动"}）`,
            );
          } else if (report.selected_source) {
            toast.info(`当前已是最新版 v${appVersion}（${report.selected_label}）`);
          } else {
            toast.warn(report.decision_reason);
          }
        }
      }
    } catch (e) {
      if (force) toast.error(`检查更新失败：${String(e)}`);
    } finally {
      checkingUpdate = false;
    }
  }

  async function handleApplyUpdate() {
    if (
      applyingUpdate ||
      !updateReport ||
      !updateReport.selected_source ||
      !updateReport.latest_version ||
      !updateReport.appimage_name ||
      !updateReport.appimage_url ||
      !updateReport.checksum_url
    ) {
      return;
    }
    applyingUpdate = true;
    toast.info(`正在通过 ${updateReport.selected_label} 下载并校验 SHA-256 / ELF...`);
    try {
      const res = await applyUpdate({
        source: updateReport.selected_source,
        newVersion: updateReport.latest_version,
        appimageName: updateReport.appimage_name,
        appimageUrl: updateReport.appimage_url,
        checksumUrl: updateReport.checksum_url,
        restartNow: true,
      });
      toast.ok(res.message);
      bannerDismissed = true;
      showReleaseNotesModal = false;
    } catch (e) {
      toast.error(`更新失败（已保护当前版本未改动）：${String(e)}`);
    } finally {
      applyingUpdate = false;
    }
  }

  async function handleSnooze() {
    try {
      await snoozeUpdate(3);
      bannerDismissed = true;
      toast.info("已推迟 3 天后再提醒（随时可在左下角手动点检查更新）");
    } catch {
      bannerDismissed = true;
    }
  }

  async function handleSkipVersion() {
    if (!updateReport?.latest_version) return;
    try {
      await skipUpdateVersion(updateReport.latest_version);
      bannerDismissed = true;
      toast.info(`已跳过 v${updateReport.latest_version}，后续有更新版本会再提醒`);
    } catch {
      bannerDismissed = true;
    }
  }

  onMount(startMakoUpdates);

  onMount(async () => {
    try {
      const boot = await getBootstrap();
      env = boot.env;
      settings = boot.settings;
      trayAvailable = boot.tray_available;
      appVersion = boot.app_version;
      themeStore.init(settings.theme, settings.dark_tint);
      runCheckUpdate(false);
    } catch (e) {
      themeStore.init("dark", "dusk");
      toast.error(`初始化环境失败：${String(e)}`);
    }
  });

  async function quickToggleTheme() {
    const nextTheme = themeStore.resolved === "dark" ? "light" : "dark";
    const nextSettings: AppSettings = { ...settings, theme: nextTheme };
    settings = nextSettings;
    themeStore.set(nextTheme, settings.dark_tint);
    try {
      settings = await saveSettings(nextSettings);
    } catch {
      // Keep local theme applied
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && showReleaseNotesModal) {
      showReleaseNotesModal = false;
    }
  }

  let showUpdateBanner = $derived(
    Boolean(
      updateReport &&
        updateReport.has_update &&
        !updateReport.suppressed_by_user &&
        !bannerDismissed &&
        updateReport.appimage_url &&
        updateReport.checksum_url,
    ),
  );
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="ld-shell h-full w-full p-2.5 sm:p-3 flex gap-3 select-none">
  <!-- Clean Grouped Liquid Glass Sidebar -->
  <aside class="ld-sidebar-glass w-[216px] shrink-0 rounded-2xl p-3 flex flex-col justify-between gap-2 min-h-0">
    <div class="flex flex-col gap-3 min-h-0 flex-1">
      <!-- Brand header -->
      <div class="flex items-center gap-2.5 px-1 pt-0.5 shrink-0">
        <div
          class="h-10 w-10 rounded-xl flex items-center justify-center shrink-0 border border-black/10 shadow-sm"
          style="background: #f6f5f0;"
        >
          <svg viewBox="0 0 256 256" class="h-7 w-7" aria-hidden="true">
            <path
              d="M 128.25 22 A 106 106 0 1 0 128.25 234 L 128.25 206 A 78 78 0 1 1 128.25 50 Z"
              fill="#161615"
            />
            <path
              fill-rule="evenodd"
              clip-rule="evenodd"
              d="M 162.75 57 A 71 71 0 1 0 162.75 199 A 71 71 0 1 0 162.75 57 Z M 139.25 105.75 H 186.25 A 22.25 22.25 0 0 1 186.25 150.25 H 139.25 A 22.25 22.25 0 0 1 139.25 105.75 Z"
              fill="#161615"
            />
            <circle cx="186" cy="128" r="17.5" fill="#161615" />
          </svg>
        </div>
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-1.5">
            <span class="text-base font-bold tracking-tight text-ink leading-none">LinDeck</span>
            <span class="rounded-md bg-accent-soft px-1.5 py-0.5 font-mono text-xs font-semibold text-accent leading-none">
              v{appVersion}
            </span>
          </div>
          <div class="mt-1 text-xs text-ink-muted truncate leading-none">
            {env.is_steamos ? `SteamOS ${env.os_version}` : env.os_name}
          </div>
        </div>
      </div>

      <!-- Grouped Navigation -->
      <nav class="space-y-3 overflow-y-auto min-h-0 flex-1 pr-0.5" aria-label="主导航">
        {#each NAV_GROUPS as grp}
          <div class="space-y-0.5">
            <div class="px-2.5 pb-1 text-xs font-semibold tracking-wide text-ink-subtle">
              {grp.group}
            </div>
            {#each grp.items as item}
              {@const active = activeTab === item.id}
              <button
                type="button"
                onclick={() => (activeTab = item.id)}
                class="ld-sidebar-item w-full rounded-xl px-2.5 py-2 flex items-center gap-2.5 text-left cursor-pointer {active ? 'ld-sidebar-item-active text-ink' : 'text-ink-muted hover:text-ink'}"
              >
                <span
                  class="h-7 w-7 rounded-lg flex items-center justify-center shrink-0 transition-colors {active ? 'bg-accent-soft text-accent' : 'text-ink-subtle'}"
                >
                  {#if item.id === "overview"}
                    <LayoutDashboard class="h-[17px] w-[17px]" />
                  {:else if item.id === "files"}
                    <FolderOpen class="h-[17px] w-[17px]" />
                  {:else if item.id === "storage"}
                    <HardDrive class="h-[17px] w-[17px]" />
                  {:else if item.id === "gamemode"}
                    <Gamepad2 class="h-[17px] w-[17px]" />
                  {:else if item.id === "streaming"}
                    <MonitorPlay class="h-[17px] w-[17px]" />
                  {:else if item.id === "games"}
                    <Sparkles class="h-[17px] w-[17px]" />
                  {:else if item.id === "software"}
                    <AppWindow class="h-[17px] w-[17px]" />
                  {:else if item.id === "mods"}
                    <Puzzle class="h-[17px] w-[17px]" />
                  {:else if item.id === "network"}
                    <Globe class="h-[17px] w-[17px]" />
                  {:else if item.id === "audit"}
                    <FileClock class="h-[17px] w-[17px]" />
                  {:else}
                    <Settings class="h-[17px] w-[17px]" />
                  {/if}
                </span>
                <span class="text-sm {active ? 'font-semibold' : 'font-medium'} leading-none truncate flex-1">
                  {item.label}
                </span>
                {#if item.id === "settings" && updateReport?.has_update}
                  <span class="h-2 w-2 rounded-full bg-ok shrink-0" title="有新版本可更新"></span>
                {/if}
              </button>
            {/each}
          </div>
        {/each}
      </nav>
    </div>

    <!-- Clean Minimal Sidebar Footer -->
    <div class="space-y-2 border-t border-border pt-2.5 shrink-0">
      <button
        type="button"
        disabled={checkingUpdate}
        onclick={() => {
          activeTab = "settings";
          runCheckUpdate(true);
        }}
        class="ld-btn-ghost w-full rounded-xl px-3 py-2 flex items-center justify-between gap-2 text-xs font-medium cursor-pointer disabled:opacity-60"
      >
        <span class="inline-flex items-center gap-1.5 truncate">
          {#if checkingUpdate}
            <RefreshCw class="h-3.5 w-3.5 text-accent animate-spin shrink-0" />
            <span>检查更新中…</span>
          {:else if updateReport?.has_update}
            <ArrowUpCircle class="h-3.5 w-3.5 text-ok shrink-0" />
            <span class="text-ok font-semibold">发现 v{updateReport.latest_version}</span>
          {:else}
            <ArrowUpCircle class="h-3.5 w-3.5 text-accent shrink-0" />
            <span>检查更新</span>
          {/if}
        </span>
        <span class="font-mono text-xs text-ink-subtle shrink-0">双源</span>
      </button>

      <div class="flex items-center justify-between gap-1.5">
        <button
          type="button"
          title="切换全局阅读字号（标准 / 舒适 / 超大）"
          onclick={handleCycleScale}
          class="ld-btn-ghost flex-1 h-9 rounded-xl px-2.5 inline-flex items-center justify-center gap-1.5 text-xs font-medium cursor-pointer"
        >
          <Type class="h-3.5 w-3.5 text-accent shrink-0" />
          <span>字号 · {scaleLabel(themeStore.scale)}</span>
        </button>

        <button
          type="button"
          title="切换深/浅主题"
          aria-label="切换深浅主题"
          onclick={quickToggleTheme}
          class="ld-btn-ghost h-9 w-9 rounded-xl flex items-center justify-center cursor-pointer shrink-0"
        >
          {#if themeStore.resolved === "dark"}
            <Sun class="h-4 w-4 text-warn" />
          {:else}
            <Moon class="h-4 w-4 text-accent" />
          {/if}
        </button>
      </div>

      {#if previewMode}
        <div class="text-center text-xs font-medium text-warn truncate px-1">
          预览模式 · 示例数据
        </div>
      {/if}
    </div>
  </aside>

  <!-- Spacious High-Clarity Main Content Surface -->
  <main
    bind:this={mainScrollEl}
    class="ld-main-glass flex-1 min-w-0 rounded-2xl overflow-y-auto px-5 py-5 sm:px-7 sm:py-6 select-text"
  >
    <div class="mx-auto max-w-[1380px]">
      <!-- Gentle Non-Blocking Top Update Banner -->
      {#if showUpdateBanner && updateReport}
        <div class="mb-5 ld-callout ld-callout-ok flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-2.5 min-w-0 flex-1 text-sm">
            <ArrowUpCircle class="h-4 w-4 text-ok shrink-0" />
            <span class="font-semibold text-ink">
              发现新版本 v{updateReport.latest_version}
            </span>
            {#if updateReport.selected_label}
              <span class="ld-pill bg-accent-soft text-accent font-mono">
                {updateReport.selected_label}
              </span>
            {/if}
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onclick={() => (showReleaseNotesModal = true)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-ink hover:text-accent cursor-pointer"
            >
              <FileText class="h-3.5 w-3.5 text-accent" />
              更新日志
            </button>
            <button
              type="button"
              disabled={applyingUpdate}
              onclick={handleApplyUpdate}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold cursor-pointer disabled:opacity-60"
            >
              <Download class="h-3.5 w-3.5" />
              {applyingUpdate ? "更新中..." : "立即更新"}
            </button>
            <button
              type="button"
              onclick={handleSnooze}
              class="ld-btn-ghost rounded-xl px-2.5 py-1.5 text-xs text-ink-muted cursor-pointer"
            >
              稍后
            </button>
            <button
              type="button"
              onclick={handleSkipVersion}
              class="ld-btn-ghost rounded-xl px-2.5 py-1.5 text-xs text-ink-subtle cursor-pointer"
            >
              跳过
            </button>
          </div>
        </div>
      {/if}

      {#if activeTab === "overview"}
        <OverviewView refreshMs={settings.overview_refresh_ms} />
      {:else if activeTab === "files"}
        <FilesView />
      {:else if activeTab === "storage"}
        <StorageView />
      {:else if activeTab === "gamemode"}
        <GameModeView />
      {:else if activeTab === "streaming"}
        <StreamingView gameMode={env.session_mode === "gamescope"} />
      {:else if activeTab === "games"}
        <GamesView />
      {:else if activeTab === "software"}
        <SoftwareView onNavigateGameMode={() => (activeTab = "gamemode")} />
      {:else if activeTab === "mods"}
        <ModsView onNavigateGameMode={() => (activeTab = "gamemode")} />
      {:else if activeTab === "network"}
        <NetworkView
          defaultPingTarget={settings.ping_target}
          defaultSpeedNode={settings.preferred_speedtest_node}
        />
      {:else if activeTab === "audit"}
        <AuditView />
      {:else}
        <SettingsView
          {env}
          {settings}
          {trayAvailable}
          {appVersion}
          {updateReport}
          {checkingUpdate}
          {applyingUpdate}
          onSettingsChange={(next) => (settings = next)}
          onCheckUpdate={runCheckUpdate}
          onApplyUpdate={handleApplyUpdate}
        />
      {/if}
    </div>
  </main>
</div>

<!-- Release Notes Liquid Glass Modal -->
{#if showReleaseNotesModal && updateReport}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label="版本更新日志"
  >
    <button
      type="button"
      aria-label="关闭更新日志弹窗"
      onclick={() => (showReleaseNotesModal = false)}
      class="fixed inset-0 bg-black/60 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-2xl p-6 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0">
          <div class="rounded-xl p-2.5 bg-accent-soft text-accent shrink-0">
            <ArrowUpCircle class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <h3 class="ld-section-title">
                LinDeck v{updateReport.latest_version} 更新日志
              </h3>
              {#if updateReport.selected_label}
                <span class="ld-pill bg-accent-soft text-accent font-mono">
                  {updateReport.selected_label}
                </span>
              {/if}
            </div>
            <p class="mt-1 text-xs text-ink-muted">
              当前版本 <code class="font-mono text-ink">v{appVersion}</code> → 新版本 <code class="font-mono text-ok font-semibold">v{updateReport.latest_version}</code>
            </p>
          </div>
        </div>
        <button
          type="button"
          onclick={() => (showReleaseNotesModal = false)}
          aria-label="关闭"
          class="rounded-xl p-1.5 text-ink-subtle hover:bg-panel-alt hover:text-ink cursor-pointer shrink-0"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="ld-sub-tile p-4 max-h-[56vh] overflow-y-auto">
        <ReleaseNotesView markdown={updateReport.release_notes ?? ""} />
      </div>

      {#if updateReport.decision_reason}
        <div class="text-xs text-ink-muted leading-relaxed">
          {updateReport.decision_reason}
        </div>
      {/if}

      <div class="flex items-center justify-end gap-2.5 pt-1">
        <button
          type="button"
          onclick={() => (showReleaseNotesModal = false)}
          class="ld-btn-ghost rounded-xl px-4 py-2 text-sm font-medium cursor-pointer"
        >
          关闭
        </button>
        {#if updateReport.appimage_url && updateReport.checksum_url}
          <button
            type="button"
            disabled={applyingUpdate}
            onclick={handleApplyUpdate}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-sm font-semibold cursor-pointer disabled:opacity-60"
          >
            <Download class="h-4 w-4" />
            {applyingUpdate ? "下载校验中..." : "立即更新"}
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<!-- Toast Stack -->
{#if toast.items.length > 0}
  <div class="fixed bottom-4 right-4 z-50 flex flex-col gap-2.5 max-w-md pointer-events-none">
    {#each toast.items as item (item.id)}
      <div
        class="ld-glass-card pointer-events-auto px-4 py-3 flex items-center justify-between gap-3 text-sm shadow-xl border {item.kind === 'error'
          ? 'border-danger/55'
          : item.kind === 'warn'
            ? 'border-warn/55'
            : item.kind === 'ok'
              ? 'border-ok/55'
              : 'border-border-strong'}"
      >
        <span class="text-ink leading-snug">{item.message}</span>
        <button
          type="button"
          class="text-ink-subtle hover:text-ink cursor-pointer shrink-0"
          onclick={() => toast.dismiss(item.id)}
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    {/each}
  </div>
{/if}
