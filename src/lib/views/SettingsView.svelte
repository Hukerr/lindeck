<script lang="ts">
  import { onMount } from "svelte";
  import {
    Check,
    Database,
    Download,
    Monitor,
    Palette,
    ShieldCheck,
    Upload,
  } from "lucide-svelte";
  import {
    exportConfigJson,
    getDbStats,
    importConfigJson,
    saveSettings,
  } from "../api";
  import { formatBytes } from "../format";
  import { themeStore } from "../theme.svelte";
  import { toast } from "../toast.svelte";
  import type {
    AppSettings,
    DarkTint,
    DbStats,
    EnvironmentInfo,
    ThemeMode,
  } from "../types";

  let {
    env,
    settings,
    trayAvailable,
    appVersion,
    onSettingsChange,
  }: {
    env: EnvironmentInfo;
    settings: AppSettings;
    trayAvailable: boolean;
    appVersion: string;
    onSettingsChange: (next: AppSettings) => void;
  } = $props();

  let dbStats = $state<DbStats | null>(null);
  let configText = $state("");
  let showConfigEditor = $state(false);
  let saving = $state(false);

  onMount(async () => {
    try {
      dbStats = await getDbStats();
    } catch {
      // ignore
    }
  });

  async function applySettings(patch: Partial<AppSettings>) {
    saving = true;
    const next: AppSettings = { ...settings, ...patch };
    themeStore.set(next.theme, next.dark_tint);
    try {
      const saved = await saveSettings(next);
      onSettingsChange(saved);
      toast.ok("偏好设置已保存至本地 SQLite");
    } catch (e) {
      toast.error(`保存设置失败：${String(e)}`);
    } finally {
      saving = false;
    }
  }

  async function handleExport() {
    try {
      configText = await exportConfigJson();
      showConfigEditor = true;
      toast.ok("已生成当前配置 JSON，可复制备份");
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

<div class="space-y-4">
  <div>
    <h1 class="text-lg font-semibold tracking-tight text-ink">偏好设置与运行环境</h1>
    <p class="text-xs text-ink-muted">
      所有配置存入 <code class="font-mono">$XDG_DATA_HOME/lindeck/</code>，免疫 SteamOS 只读根分区大版本更新
    </p>
  </div>

  <!-- Appearance -->
  <section class="ld-glass-card p-4 space-y-4">
    <div class="flex items-center gap-2">
      <Palette class="h-4 w-4 text-accent" />
      <h2 class="text-sm font-semibold text-ink">Liquid Glass 外观与配色</h2>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <div class="text-xs font-medium text-ink">主题模式</div>
        <div class="text-[11px] text-ink-muted">支持深色、浅色或自动跟随 KDE Plasma 配色方案</div>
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
            class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer {settings.theme === opt.id ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
            onclick={() => applySettings({ theme: opt.id as ThemeMode })}
          >
            {opt.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="space-y-2">
      <div class="text-xs font-medium text-ink">暗色玻璃氛围底调</div>
      <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
        {#each TINTS as tint}
          <button
            type="button"
            disabled={saving}
            onclick={() => applySettings({ dark_tint: tint.id })}
            class="ld-sub-tile p-3 flex items-center gap-3 text-left cursor-pointer transition-colors {settings.dark_tint === tint.id ? 'border-accent ring-1 ring-accent/40' : 'hover:border-border-strong'}"
          >
            <div class="h-8 w-8 rounded-lg shrink-0 border border-white/15" style="background: {tint.swatch}"></div>
            <div class="min-w-0 flex-1">
              <div class="text-xs font-semibold text-ink truncate">{tint.name}</div>
              <div class="text-[11px] text-ink-muted truncate">{tint.desc}</div>
            </div>
            {#if settings.dark_tint === tint.id}
              <Check class="h-4 w-4 text-accent shrink-0" />
            {/if}
          </button>
        {/each}
      </div>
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
        <div class="mt-0.5 text-[11px] text-ink-muted">
          {#if env.session_mode === "gamescope" || !trayAvailable}
            当前环境未检测到可用托盘（或处于 Gamescope），已自动降级为关闭窗口即正常退出。
          {:else}
            当前 KDE SNI 系统托盘可用；关闭后点左上/右下托盘图标即可秒开。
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
        <div class="mt-0.5 text-[11px] text-ink-muted">仅在前台停留在「系统总览」页时刷新，离开页面即停止轮询</div>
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
        <div class="text-[11px] text-ink-muted">持久化数据目录（免疫 SteamOS 更新）</div>
        <div class="font-mono text-[11px] text-ink break-all">{env.data_dir}</div>
      </div>
      <div class="ld-sub-tile p-3 space-y-1">
        <div class="text-[11px] text-ink-muted">SQLite WAL 数据库</div>
        <div class="font-mono text-[11px] text-ink">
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
          class="w-full rounded-xl border border-border bg-panel-alt p-3 font-mono text-[11px] text-ink outline-none focus:border-accent"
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
        <div class="text-[10px] text-ink-subtle">操作系统</div>
        <div class="mt-0.5 font-medium text-ink truncate">
          {env.os_name} {env.os_version}
        </div>
      </div>
      <div class="ld-sub-tile p-2.5">
        <div class="text-[10px] text-ink-subtle">桌面会话</div>
        <div class="mt-0.5 font-medium text-ink truncate">
          {env.desktop_env} {env.is_wayland ? "(Wayland)" : "(X11)"}
        </div>
      </div>
      <div class="ld-sub-tile p-2.5">
        <div class="text-[10px] text-ink-subtle">内核版本</div>
        <div class="mt-0.5 font-mono text-[11px] text-ink truncate">
          {env.kernel_version || "—"}
        </div>
      </div>
      <div class="ld-sub-tile p-2.5">
        <div class="text-[10px] text-ink-subtle">分发形态</div>
        <div class="mt-0.5 font-medium text-ink">
          {env.is_appimage ? "便携 AppImage" : "原生构建"} ({env.arch})
        </div>
      </div>
    </div>

    <p class="text-[11px] text-ink-muted leading-relaxed">
      LinDeck 严守 SteamOS 工程边界：绝不修改 <code class="font-mono">/usr</code> 只读根分区，所有清理动作强制通过路径白名单与符号链接防逃逸校验，提权操作仅限用户主动点击并经 <code class="font-mono">pkexec</code> 固定参数授权，全量行为可在本机 SQLite 审计页追溯。
    </p>
  </section>
</div>
