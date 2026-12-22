<script lang="ts">
  import { onMount } from "svelte";
  import {
    ArrowUpCircle,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    Clock3,
    Database,
    Download,
    FileText,
    Globe,
    KeyRound,
    Monitor,
    Palette,
    Radio,
    RefreshCw,
    ShieldCheck,
    Sparkles,
    Trash2,
    Type,
    Upload,
    XCircle,
  } from "lucide-svelte";
  import ReleaseNotesView from "../components/ReleaseNotesView.svelte";
  import {
    createLindeckDesktopShortcut,
    exportConfigJson,
    getDbStats,
    getDesktopShortcutStatus,
    importConfigJson,
    removeLindeckDesktopShortcut,
    saveSettings,
  } from "../api";
  import { formatBytes, formatTimeShort } from "../format";
  import { themeStore, type ReadingScale } from "../theme.svelte";
  import { toast } from "../toast.svelte";
  import type {
    AppSettings,
    DarkTint,
    DbStats,
    DesktopShortcutStatus,
    EnvironmentInfo,
    ThemeMode,
    UpdateCheckReport,
    UpdateSourcePref,
  } from "../types";

  let {
    env,
    settings,
    trayAvailable,
    appVersion,
    updateReport,
    checkingUpdate,
    applyingUpdate,
    onSettingsChange,
    onCheckUpdate,
    onApplyUpdate,
  }: {
    env: EnvironmentInfo;
    settings: AppSettings;
    trayAvailable: boolean;
    appVersion: string;
    updateReport: UpdateCheckReport | null;
    checkingUpdate: boolean;
    applyingUpdate: boolean;
    onSettingsChange: (next: AppSettings) => void;
    onCheckUpdate: (force: boolean) => Promise<void>;
    onApplyUpdate: () => Promise<void>;
  } = $props();

  let dbStats = $state<DbStats | null>(null);
  let shortcutStatus = $state<DesktopShortcutStatus | null>(null);
  let loadingShortcut = $state(true);
  let busyShortcut = $state<"create" | "remove" | null>(null);
  let configText = $state("");
  let showConfigEditor = $state(false);
  let showGitCodeAdvanced = $state(false);
  let showReleaseNotes = $state(false);

  const SCALE_OPTIONS: { id: ReadingScale; name: string; desc: string; sample: string }[] = [
    { id: "standard", name: "标准清晰", desc: "适合外接 1080p/2K 桌面显示器", sample: "14.8px" },
    { id: "comfort", name: "掌机舒适（推荐）", desc: "专为 Steam Deck 7 寸屏调校", sample: "16px" },
    { id: "large", name: "超大护眼", desc: "字号再放大 10%，轻松远距阅读", sample: "17.5px" },
  ];
  let gitcodeRepoInput = $state("alltogether/lindeck");
  let gitcodeTokenInput = $state("");
  let saving = $state(false);

  $effect(() => {
    gitcodeRepoInput = settings.gitcode_repo || "alltogether/lindeck";
    gitcodeTokenInput = settings.gitcode_token || "";
  });

  async function refreshShortcutStatus() {
    loadingShortcut = true;
    try {
      shortcutStatus = await getDesktopShortcutStatus();
    } catch {
      // ignore
    } finally {
      loadingShortcut = false;
    }
  }

  onMount(async () => {
    await Promise.all([
      getDbStats()
        .then((stats) => {
          dbStats = stats;
        })
        .catch(() => {
          // ignore
        }),
      refreshShortcutStatus(),
    ]);
  });

  async function handleCreateDesktopShortcut() {
    if (busyShortcut) return;
    busyShortcut = "create";
    try {
      const res = await createLindeckDesktopShortcut();
      toast.ok(res.message || "已创建并刷新 LinDeck 桌面快捷方式与开始菜单图标");
      await Promise.all([
        refreshShortcutStatus(),
        getDbStats()
          .then((s) => (dbStats = s))
          .catch(() => {}),
      ]);
    } catch (e) {
      toast.error(`创建快捷方式失败：${String(e)}`);
    } finally {
      busyShortcut = null;
    }
  }

  async function handleRemoveDesktopShortcut() {
    if (busyShortcut) return;
    busyShortcut = "remove";
    try {
      await removeLindeckDesktopShortcut();
      toast.ok("已移除 LinDeck 桌面快捷方式与开始菜单图标");
      await Promise.all([
        refreshShortcutStatus(),
        getDbStats()
          .then((s) => (dbStats = s))
          .catch(() => {}),
      ]);
    } catch (e) {
      toast.error(`移除快捷方式失败：${String(e)}`);
    } finally {
      busyShortcut = null;
    }
  }

  async function applySettings(patch: Partial<AppSettings>, silentToast = false) {
    saving = true;
    const next: AppSettings = { ...settings, ...patch };
    themeStore.set(next.theme, next.dark_tint);
    try {
      const saved = await saveSettings(next);
      onSettingsChange(saved);
      if (!silentToast) toast.ok("偏好设置已保存至本地 SQLite");
    } catch (e) {
      toast.error(`保存设置失败：${String(e)}`);
    } finally {
      saving = false;
    }
  }

  async function handleSourcePref(pref: UpdateSourcePref) {
    await applySettings({ update_source_pref: pref }, true);
    toast.info("已更新选源策略，正在检查更新…");
    await onCheckUpdate(true);
  }

  async function handleSaveGitCodeMirror() {
    await applySettings({
      gitcode_repo: gitcodeRepoInput.trim() || "alltogether/lindeck",
      gitcode_token: gitcodeTokenInput.trim(),
    });
    await onCheckUpdate(true);
  }

  async function handleExport() {
    try {
      configText = await exportConfigJson();
      showConfigEditor = true;
      toast.ok("已生成当前配置 JSON（已自动脱敏私有令牌）");
    } catch (e) {
      toast.error(`导出配置失败：${String(e)}`);
    }
  }

  async function handleImport() {
    if (!configText.trim()) {
      toast.warn("请先粘贴配置 JSON 内容");
      return;
    }
    try {
      const imported = await importConfigJson(configText);
      onSettingsChange(imported.settings);
      themeStore.set(imported.settings.theme, imported.settings.dark_tint);
      toast.ok(`导入成功（含 ${imported.bento_shortcuts.length} 张 Bento 卡片）`);
      dbStats = await getDbStats();
    } catch (e) {
      toast.error(`导入失败：${String(e)}`);
    }
  }

  const TINTS: { id: DarkTint; name: string; desc: string; swatch: string }[] = [
    { id: "dusk", name: "Dusk 深空暮蓝", desc: "默认冷静蓝调玻璃", swatch: "linear-gradient(135deg,#2b589c,#0c1322)" },
    { id: "titanium", name: "Titanium 烟熏钛金", desc: "纯中性零色偏", swatch: "linear-gradient(135deg,#666d7a,#121316)" },
    { id: "warm", name: "Warm 暖夜曜石", desc: "柔和暖珀暗玻璃", swatch: "linear-gradient(135deg,#c97c54,#171312)" },
  ];
</script>

<div class="space-y-5">
  <div>
    <h1 class="ld-page-title">偏好设置与智能更新</h1>
    <p class="ld-page-desc">
      外观主题、掌机阅读字号、双源自更新与本地配置管理（配置独立存于用户目录，系统更新不丢失）
    </p>
  </div>

  <!-- Appearance & Reading Comfort (Promoted near top for instant visual ergonomics!) -->
  <section class="ld-glass-card p-5 space-y-5">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-2.5">
        <Palette class="h-5 w-5 text-accent" />
        <div>
          <h2 class="ld-section-title">外观配色与掌机阅读字号</h2>
          <p class="text-xs text-ink-muted">即时生效，支持深浅主题、暗色玻璃底调与全局无级排版字号</p>
        </div>
      </div>

      <div class="ld-seg inline-flex items-center gap-1">
        {#each [
          { id: "dark", label: "深色" },
          { id: "light", label: "浅色" },
          { id: "system", label: "跟随系统" },
        ] as opt}
          <button
            type="button"
            disabled={saving}
            class="rounded-lg px-3.5 py-1.5 text-xs font-medium cursor-pointer {settings.theme === opt.id ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
            onclick={() => applySettings({ theme: opt.id as ThemeMode })}
          >
            {opt.label}
          </button>
        {/each}
      </div>
    </div>

    <!-- Global Reading Scale -->
    <div class="space-y-2.5">
      <div class="flex items-center gap-2 text-sm font-semibold text-ink">
        <Type class="h-4 w-4 text-accent" />
        <span>全局阅读字号与排版舒适度</span>
      </div>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        {#each SCALE_OPTIONS as opt}
          {@const active = themeStore.scale === opt.id}
          <button
            type="button"
            onclick={() => {
              themeStore.setScale(opt.id);
              toast.ok(`已切换排版字号：${opt.name}`);
            }}
            class="ld-sub-tile p-3.5 flex items-center justify-between gap-3 text-left cursor-pointer transition-colors {active ? 'border-accent ring-1 ring-accent/40' : 'hover:border-border-strong'}"
          >
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="text-sm font-semibold text-ink">{opt.name}</span>
                <span class="font-mono text-xs text-accent">{opt.sample}</span>
              </div>
              <div class="mt-1 text-xs text-ink-muted leading-snug">{opt.desc}</div>
            </div>
            {#if active}
              <Check class="h-4 w-4 text-accent shrink-0" />
            {/if}
          </button>
        {/each}
      </div>
    </div>

    <!-- Dark Glass Tints -->
    <div class="space-y-2.5">
      <div class="text-sm font-semibold text-ink">暗色玻璃氛围底调</div>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        {#each TINTS as tint}
          <button
            type="button"
            disabled={saving}
            onclick={() => applySettings({ dark_tint: tint.id })}
            class="ld-sub-tile p-3.5 flex items-center gap-3 text-left cursor-pointer transition-colors {settings.dark_tint === tint.id ? 'border-accent ring-1 ring-accent/40' : 'hover:border-border-strong'}"
          >
            <div class="h-9 w-9 rounded-xl shrink-0 border border-white/15" style="background: {tint.swatch}"></div>
            <div class="min-w-0 flex-1">
              <div class="text-sm font-semibold text-ink truncate">{tint.name}</div>
              <div class="text-xs text-ink-muted truncate">{tint.desc}</div>
            </div>
            {#if settings.dark_tint === tint.id}
              <Check class="h-4 w-4 text-accent shrink-0" />
            {/if}
          </button>
        {/each}
      </div>
    </div>
  </section>

  <!-- Desktop Shortcut & Application Menu Icon -->
  <section class="ld-glass-card p-5 space-y-3.5">
    <div class="flex items-center justify-between gap-4">
      <div class="flex items-center gap-2.5 min-w-0 flex-1">
        <Monitor class="h-5 w-5 text-accent shrink-0" />
        <div class="min-w-0">
          <h2 class="ld-section-title">桌面快捷方式与开始菜单图标</h2>
          <p class="text-xs text-ink-muted mt-0.5">
            在 KDE 桌面与系统菜单生成高清图标，AppImage 自更新后自动保持有效
          </p>
        </div>
      </div>

      <div class="flex items-center gap-2 shrink-0">
        <button
          type="button"
          disabled={busyShortcut !== null}
          onclick={handleCreateDesktopShortcut}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 whitespace-nowrap"
        >
          {#if busyShortcut === "create"}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />
            生成中...
          {:else}
            <Sparkles class="h-3.5 w-3.5" />
            创建 / 刷新图标
          {/if}
        </button>

        <button
          type="button"
          disabled={busyShortcut !== null || (!shortcutStatus?.desktop_exists && !shortcutStatus?.menu_exists)}
          onclick={handleRemoveDesktopShortcut}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium text-ink-muted hover:text-danger cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed whitespace-nowrap"
        >
          {#if busyShortcut === "remove"}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />
            移除中...
          {:else}
            <Trash2 class="h-3.5 w-3.5" />
            移除
          {/if}
        </button>
      </div>
    </div>

    {#if loadingShortcut && !shortcutStatus}
      <div class="ld-sub-tile px-3 py-2.5 text-xs text-ink-subtle">
        正在检测桌面快捷方式与开始菜单图标状态...
      </div>
    {:else if shortcutStatus}
      <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2 text-xs">
        <div class="ld-sub-tile p-3 space-y-1">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs text-ink-muted">桌面快捷方式</span>
            <div class="flex items-center gap-1.5 shrink-0">
              {#if shortcutStatus.desktop_exists}
                <span class="inline-flex items-center gap-1 font-medium text-ok text-xs">
                  <CheckCircle2 class="h-3.5 w-3.5" />
                  已创建
                </span>
                {#if !shortcutStatus.desktop_exec_matches}
                  <span class="rounded bg-amber-500/15 px-1.5 py-0.5 text-xs font-medium text-warn">
                    路径待刷新
                  </span>
                {/if}
              {:else}
                <span class="inline-flex items-center gap-1 font-medium text-ink-subtle text-xs">
                  <XCircle class="h-3.5 w-3.5" />
                  未创建
                </span>
              {/if}
            </div>
          </div>
          <div class="font-mono text-xs text-ink-muted truncate" title={shortcutStatus.desktop_file_path}>
            {shortcutStatus.desktop_file_path}
          </div>
        </div>

        <div class="ld-sub-tile p-3 space-y-1">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs text-ink-muted">开始菜单图标</span>
            {#if shortcutStatus.menu_exists}
              <span class="inline-flex items-center gap-1 font-medium text-ok text-xs">
                <CheckCircle2 class="h-3.5 w-3.5" />
                已创建
              </span>
            {:else}
              <span class="inline-flex items-center gap-1 font-medium text-ink-subtle text-xs">
                <XCircle class="h-3.5 w-3.5" />
                未创建
              </span>
            {/if}
          </div>
          <div class="font-mono text-xs text-ink-muted truncate" title={shortcutStatus.menu_file_path}>
            {shortcutStatus.menu_file_path}
          </div>
        </div>
      </div>

      <div class="ld-sub-tile px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-xs">
        <div class="flex items-center gap-2 min-w-0 flex-1">
          <span class="text-ink-muted shrink-0">
            {shortcutStatus.is_appimage ? "当前 AppImage 路径：" : "当前程序路径："}
          </span>
          <code class="font-mono text-ink truncate" title={shortcutStatus.current_exec_path}>
            {shortcutStatus.current_exec_path}
          </code>
        </div>
        {#if shortcutStatus.is_appimage}
          <span class="rounded bg-accent-soft px-1.5 py-0.5 font-mono text-xs text-accent shrink-0">
            自更新自动保活
          </span>
        {/if}
      </div>
    {/if}
  </section>

  <!-- Smart Dual-Source Self-Updater -->
  <section class="ld-glass-card p-5 space-y-4">
    <div class="flex items-center justify-between gap-4">
      <div class="flex items-center gap-2.5 min-w-0 flex-1">
        <ArrowUpCircle class="h-5 w-5 text-accent shrink-0" />
        <div class="min-w-0">
          <h2 class="ld-section-title">智能双源校验自更新</h2>
          <p class="text-xs text-ink-muted mt-0.5">
            当前 <code class="font-mono text-ink font-semibold">v{appVersion}</code> · GitCode 与 GitHub 双源更新，SHA-256 + ELF 校验
          </p>
        </div>
      </div>

      <div class="flex items-center gap-2 shrink-0">
        <button
          type="button"
          disabled={checkingUpdate || applyingUpdate}
          onclick={() => onCheckUpdate(true)}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-60 whitespace-nowrap"
        >
          <RefreshCw class="h-3.5 w-3.5 {checkingUpdate ? 'animate-spin' : ''}" />
          {checkingUpdate ? "检查中…" : "检查更新"}
        </button>

        {#if updateReport?.has_update && updateReport.appimage_url && updateReport.checksum_url}
          <button
            type="button"
            disabled={applyingUpdate}
            onclick={onApplyUpdate}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold cursor-pointer disabled:opacity-60 whitespace-nowrap"
          >
            <Download class="h-3.5 w-3.5" />
            {applyingUpdate ? "下载校验中..." : `更新至 v${updateReport.latest_version}`}
          </button>
        {/if}
      </div>
    </div>

    <!-- Source Preference Switch -->
    <div class="flex flex-wrap items-center justify-between gap-2.5">
      <div class="text-xs text-ink-muted">下载选源策略</div>
      <div class="ld-seg inline-flex items-center gap-1">
        {#each [
          { id: "auto", label: "智能择优（哪个快用哪个）" },
          { id: "gitcode", label: "优先 GitCode 国内" },
          { id: "github", label: "优先 GitHub 国际" },
        ] as opt}
          <button
            type="button"
            disabled={saving || checkingUpdate}
            onclick={() => handleSourcePref(opt.id as UpdateSourcePref)}
            class="rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer {settings.update_source_pref === opt.id ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
          >
            {opt.label}
          </button>
        {/each}
      </div>
    </div>

    <!-- Dual-Source Live Probe Cards -->
    {#if updateReport}
      <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
        {#each updateReport.probes as probe (probe.source)}
          {@const direct = updateReport.selected_source === "gitcode-direct"}
          {@const isSelected = updateReport.selected_source === probe.source || (direct && probe.source === "gitcode")}
          <div
            class="ld-sub-tile p-3 space-y-1.5 {isSelected ? 'border-accent ring-1 ring-accent/35' : ''}"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 min-w-0">
                {#if probe.source === "gitcode"}
                  <Radio class="h-3.5 w-3.5 text-ok shrink-0" />
                {:else}
                  <Globe class="h-3.5 w-3.5 text-accent shrink-0" />
                {/if}
                <span class="text-xs font-semibold text-ink truncate">{probe.label}</span>
                {#if isSelected || direct}
                  <span class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent shrink-0">
                    {direct ? (isSelected ? "优先直链" : "版本来源") : "当前选用"}
                  </span>
                {/if}
              </div>

              <div class="flex items-center gap-1.5 shrink-0 font-mono text-xs tabular-nums">
                {#if probe.retry_at}
                  <Clock3 class="h-3.5 w-3.5 text-ink-muted" />
                  <span class="text-ink-muted">限流 429</span>
                {:else if probe.ok && probe.cached_at}
                  <Clock3 class="h-3.5 w-3.5 text-ink-muted" />
                  <span class="text-ink-muted">缓存 {formatTimeShort(probe.cached_at).slice(-8)}</span>
                {:else if probe.ok}
                  <CheckCircle2 class="h-3.5 w-3.5 text-ok" />
                  <span class="text-ok">{probe.latency_ms} ms</span>
                {:else}
                  <XCircle class="h-3.5 w-3.5 text-danger" />
                  <span class="text-ink-subtle">不可用</span>
                {/if}
              </div>
            </div>

            <div class="text-xs text-ink-muted">
              {#if probe.retry_at}
                版本查询暂停至 {formatTimeShort(probe.retry_at)}。{direct && isSelected ? "仍可尝试国内直链下载。" : ""}
              {:else if probe.ok}
                <span>
                  最新版本 <strong class="font-mono text-ink">v{probe.version}</strong>
                  · {probe.appimage_url && probe.checksum_url ? "含 AppImage 与 SHA-256 校验" : "缺少 Release 附件"}
                </span>
              {:else}
                <span class="text-ink-subtle break-all">{probe.error || "连接超时或无发行版"}</span>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <div class="ld-sub-tile px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3 text-xs">
        <span class="text-ink-body">{updateReport.decision_reason}</span>
        <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted shrink-0">
          {updateReport.overlay.summary}
        </span>
      </div>

      {#if updateReport.release_notes?.trim()}
        <div class="ld-sub-tile overflow-hidden">
          <button
            type="button"
            onclick={() => (showReleaseNotes = !showReleaseNotes)}
            class="w-full px-4 py-3 flex items-center justify-between gap-2 text-left cursor-pointer hover:bg-panel-alt/60 transition-colors"
          >
            <div class="inline-flex items-center gap-2 text-sm font-semibold text-ink">
              <FileText class="h-4 w-4 text-accent shrink-0" />
              <span>
                {updateReport.latest_version ? `v${updateReport.latest_version} 更新日志` : "版本更新日志"}
              </span>
              {#if updateReport.selected_label}
                <span class="rounded-md bg-accent-soft px-2 py-0.5 font-mono text-xs text-accent">
                  {updateReport.selected_label}
                </span>
              {/if}
            </div>
            <span class="inline-flex items-center gap-1 text-xs font-medium text-ink-muted">
              {showReleaseNotes ? "收起详情" : "展开查看"}
              {#if showReleaseNotes}
                <ChevronUp class="h-4 w-4" />
              {:else}
                <ChevronDown class="h-4 w-4" />
              {/if}
            </span>
          </button>
          {#if showReleaseNotes || updateReport.has_update}
            <div class="border-t border-border px-4 py-3.5 max-h-72 overflow-y-auto">
              <ReleaseNotesView markdown={updateReport.release_notes} />
            </div>
          {/if}
        </div>
      {/if}
    {:else}
      <div class="ld-sub-tile px-3 py-2.5 text-xs text-ink-subtle">
        点击「检查更新」可查询 GitCode 和 GitHub。公开版本信息缓存 2 分钟，GitCode 查询限流时可通过 GitHub 确认版本。
      </div>
    {/if}

    <!-- Optional GitCode Repo / Private Token Config -->
    <div class="pt-0.5">
      <button
        type="button"
        class="inline-flex items-center gap-1.5 text-xs text-accent hover:underline cursor-pointer"
        onclick={() => (showGitCodeAdvanced = !showGitCodeAdvanced)}
      >
        <KeyRound class="h-3 w-3" />
        {showGitCodeAdvanced ? "收起 GitCode 国内源仓库与私有令牌配置" : "配置 GitCode 国内源仓库 / 私有库访问令牌（可选）"}
      </button>

      {#if showGitCodeAdvanced}
        <div class="mt-2.5 ld-sub-tile p-3 space-y-2.5">
          <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <div>
              <label for="gc-repo" class="block text-xs font-medium text-ink-muted mb-1">
                GitCode 仓库路径（组织/仓库名）
              </label>
              <input
                id="gc-repo"
                type="text"
                bind:value={gitcodeRepoInput}
                placeholder="alltogether/lindeck"
                class="w-full rounded-xl border border-border bg-panel-alt px-3 py-1.5 font-mono text-xs text-ink outline-none focus:border-accent"
              />
            </div>
            <div>
              <label for="gc-token" class="block text-xs font-medium text-ink-muted mb-1">
                GitCode 访问令牌（仅私有仓库需要，公开库留空）
              </label>
              <input
                id="gc-token"
                type="password"
                bind:value={gitcodeTokenInput}
                placeholder="留空则免登录公开拉取"
                class="w-full rounded-xl border border-border bg-panel-alt px-3 py-1.5 font-mono text-xs text-ink outline-none focus:border-accent"
              />
            </div>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-xs text-ink-subtle">
              令牌仅保存在本机 SQLite，导出配置 JSON 时自动脱敏，跨域名跳转下载时自动剥离鉴权头。
            </span>
            <button
              type="button"
              disabled={saving || checkingUpdate}
              onclick={handleSaveGitCodeMirror}
              class="ld-btn-pri rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer shrink-0"
            >
              保存并测速
            </button>
          </div>
        </div>
      {/if}
    </div>
  </section>

  <!-- Desktop Mode & Tray -->
  <section class="ld-glass-card p-4 space-y-3.5">
    <div class="flex items-center gap-2">
      <Monitor class="h-4 w-4 text-accent" />
      <h2 class="text-sm font-semibold text-ink">桌面模式与托盘行为</h2>
    </div>

    <div class="ld-sub-tile p-3 flex items-center justify-between gap-3">
      <div>
        <div class="text-xs font-semibold text-ink">关闭主窗口时最小化到 KDE 系统托盘 (SNI)</div>
        <div class="mt-0.5 text-xs text-ink-muted">
          {#if env.session_mode === "gamescope" || !trayAvailable}
            当前环境未检测到可用托盘（或处于 Gamescope），已自动降级为关闭窗口即正常退出。
          {:else}
            当前 KDE SNI 系统托盘可用；关闭后点系统托盘图标即可秒开。
          {/if}
        </div>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={settings.minimize_to_tray_on_close}
        aria-label="最小化到系统托盘"
        disabled={saving}
        onclick={() =>
          applySettings({ minimize_to_tray_on_close: !settings.minimize_to_tray_on_close })}
        class="ld-switch relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 cursor-pointer"
      >
        <span
          class="inline-block h-5 w-5 rounded-full bg-white shadow transition-transform duration-150 {settings.minimize_to_tray_on_close ? 'translate-x-5' : 'translate-x-0'}"
        ></span>
      </button>
    </div>

    <div class="ld-sub-tile p-3 flex flex-wrap items-center justify-between gap-3">
      <div>
        <div class="text-xs font-semibold text-ink">总览遥测采样间隔</div>
        <div class="mt-0.5 text-xs text-ink-muted">仅在前台停留在「系统总览」页时刷新，离开页面即停止轮询</div>
      </div>
      <div class="ld-seg inline-flex items-center gap-1">
        {#each [1000, 2000, 5000] as ms}
          <button
            type="button"
            disabled={saving}
            class="rounded-lg px-3 py-1 text-xs font-mono cursor-pointer {settings.overview_refresh_ms === ms ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => applySettings({ overview_refresh_ms: ms })}
          >
            {ms / 1000}s
          </button>
        {/each}
      </div>
    </div>
  </section>

  <!-- Data & Config Import / Export -->
  <section class="ld-glass-card p-4 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <Database class="h-4 w-4 text-ok" />
        <h2 class="text-sm font-semibold text-ink">本地数据目录与配置迁移</h2>
      </div>
      <div class="flex items-center gap-2">
        <button
          type="button"
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
          onclick={handleExport}
        >
          <Download class="h-3.5 w-3.5" />
          导出 JSON
        </button>
        <button
          type="button"
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
          onclick={() => (showConfigEditor = !showConfigEditor)}
        >
          <Upload class="h-3.5 w-3.5" />
          导入 JSON
        </button>
      </div>
    </div>

    <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2 text-xs">
      <div class="ld-sub-tile p-3 space-y-1">
        <div class="text-xs text-ink-muted">持久化数据目录（免疫 SteamOS 更新）</div>
        <div class="font-mono text-xs text-ink break-all">{env.data_dir}</div>
      </div>
      <div class="ld-sub-tile p-3 space-y-1">
        <div class="text-xs text-ink-muted">SQLite WAL 数据库</div>
        <div class="font-mono text-xs text-ink">
          {dbStats ? `${dbStats.journal_mode.toUpperCase()} · ${formatBytes(dbStats.db_size_bytes)} · ${dbStats.shortcut_count} 张卡片 / ${dbStats.audit_count} 条审计` : "加载中..."}
        </div>
      </div>
    </div>

    {#if showConfigEditor}
      <div class="space-y-2 pt-1">
        <textarea
          bind:value={configText}
          rows="7"
          placeholder="在此查看导出的 JSON，或粘贴之前的 LinDeck 配置 JSON 后点击「应用导入」"
          class="w-full rounded-xl border border-border bg-panel-alt p-3 font-mono text-xs text-ink outline-none focus:border-accent"
        ></textarea>
        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            class="ld-btn-ghost rounded-xl px-3 py-1.5 text-xs cursor-pointer"
            onclick={() => (showConfigEditor = false)}
          >
            收起
          </button>
          <button
            type="button"
            class="ld-btn-pri rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
            onclick={handleImport}
          >
            应用导入
          </button>
        </div>
      </div>
    {/if}
  </section>

  <!-- Runtime Environment & Safety Boundaries -->
  <section class="ld-glass-card p-4 space-y-3">
    <div class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <ShieldCheck class="h-4 w-4 text-ok" />
        <h2 class="text-sm font-semibold text-ink">系统环境与安全红线</h2>
      </div>
      <span class="font-mono text-xs text-ink-subtle">LinDeck v{appVersion}</span>
    </div>

    <div class="grid grid-cols-2 gap-2.5 sm:grid-cols-4 text-xs">
      <div class="ld-sub-tile p-2.5">
        <div class="text-xs text-ink-subtle">操作系统</div>
        <div class="mt-0.5 font-medium text-ink truncate">
          {env.os_name} {env.os_version}
        </div>
      </div>
      <div class="ld-sub-tile p-2.5">
        <div class="text-xs text-ink-subtle">桌面会话</div>
        <div class="mt-0.5 font-medium text-ink truncate">
          {env.desktop_env} {env.is_wayland ? "(Wayland)" : "(X11)"}
        </div>
      </div>
      <div class="ld-sub-tile p-2.5">
        <div class="text-xs text-ink-subtle">内核版本</div>
        <div class="mt-0.5 font-mono text-xs text-ink truncate">
          {env.kernel_version || "—"}
        </div>
      </div>
      <div class="ld-sub-tile p-2.5">
        <div class="text-xs text-ink-subtle">分发形态</div>
        <div class="mt-0.5 font-medium text-ink">
          {env.is_appimage ? "便携 AppImage" : "原生构建"} ({env.arch})
        </div>
      </div>
    </div>

    <p class="text-sm text-ink-muted leading-relaxed">
      LinDeck 严守 SteamOS 工程边界：绝不修改 <code class="font-mono">/usr</code> 只读根分区，所有清理与自更新动作强制通过路径/域名白名单、SHA-256 常量时间与 ELF 魔数校验，提权操作仅限用户主动点击并经 <code class="font-mono">pkexec</code> 固定参数授权，全量行为可在本机 SQLite 审计页追溯。
    </p>
  </section>
</div>
