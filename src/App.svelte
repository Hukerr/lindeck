<script lang="ts">
  import { onMount } from "svelte";
  import {
    FileClock,
    FolderSearch,
    Globe,
    HardDrive,
    LayoutDashboard,
    Moon,
    Settings,
    Sun,
    X,
  } from "lucide-svelte";
  import { getBootstrap, isTauriRuntime, saveSettings } from "./lib/api";
  import { themeStore } from "./lib/theme.svelte";
  import { toast } from "./lib/toast.svelte";
  import type { AppSettings, EnvironmentInfo, NavTab } from "./lib/types";
  import AuditView from "./lib/views/AuditView.svelte";
  import FilesView from "./lib/views/FilesView.svelte";
  import NetworkView from "./lib/views/NetworkView.svelte";
  import OverviewView from "./lib/views/OverviewView.svelte";
  import SettingsView from "./lib/views/SettingsView.svelte";
  import StorageView from "./lib/views/StorageView.svelte";

  let activeTab = $state<NavTab>("overview");
  let appVersion = $state("0.2.0");
  let trayAvailable = $state(false);
  let previewMode = $state(!isTauriRuntime());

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
  });

  const NAV_ITEMS: { id: NavTab; label: string; desc: string }[] = [
    { id: "overview", label: "系统总览", desc: "遥测与快捷控制" },
    { id: "files", label: "文件速找", desc: "Windows 习惯找文件" },
    { id: "storage", label: "存储与 Steam", desc: "孤立前缀与缓存" },
    { id: "network", label: "网络与诊断", desc: "双通道 IP 与测速" },
    { id: "audit", label: "操作审计", desc: "SQLite 变更追溯" },
    { id: "settings", label: "偏好设置", desc: "外观与环境信息" },
  ];

  onMount(async () => {
    try {
      const boot = await getBootstrap();
      env = boot.env;
      settings = boot.settings;
      trayAvailable = boot.tray_available;
      appVersion = boot.app_version;
      themeStore.init(settings.theme, settings.dark_tint);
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
</script>

<div class="ld-shell h-full w-full p-2.5 sm:p-3 flex gap-2.5 sm:gap-3 select-none">
  <!-- Floating Liquid Glass Sidebar -->
  <aside class="ld-sidebar-glass w-[212px] shrink-0 rounded-2xl p-3 flex flex-col justify-between">
    <div class="space-y-4">
      <!-- Brand header -->
      <div class="flex items-center gap-2.5 px-1.5 pt-0.5">
        <div
          class="h-9 w-9 rounded-xl flex items-center justify-center shrink-0 border border-white/20 shadow-sm"
          style="background: linear-gradient(145deg, #1b3460, #0d1629);"
        >
          <svg viewBox="0 0 36 36" class="h-6 w-6">
            <rect
              x="4"
              y="10"
              width="28"
              height="16"
              rx="7"
              fill="none"
              stroke="#eef6ff"
              stroke-width="2.4"
            />
            <rect x="11.5" y="13.5" width="13" height="9" rx="2.5" fill="rgba(10,18,34,0.85)" />
            <circle cx="8.5" cy="18" r="1.6" fill="#4cc2ff" />
            <circle cx="27.5" cy="18" r="1.6" fill="#4cc2ff" />
            <rect x="13.5" y="16" width="8.5" height="1.7" rx="0.85" fill="#4cc2ff" />
            <rect x="13.5" y="19.1" width="6" height="1.7" rx="0.85" fill="#34d399" />
          </svg>
        </div>
        <div class="min-w-0">
          <div class="flex items-center gap-1.5">
            <span class="text-sm font-bold tracking-tight text-ink">LinDeck</span>
            <span class="rounded bg-accent-soft px-1.5 py-0.2 font-mono text-[10px] font-medium text-accent">
              v{appVersion}
            </span>
          </div>
          <div class="text-[11px] text-ink-muted truncate">
            {env.is_steamos ? `SteamOS ${env.os_version}` : env.os_name}
          </div>
        </div>
      </div>

      <!-- Navigation -->
      <nav class="space-y-1" aria-label="主导航">
        {#each NAV_ITEMS as item}
          {@const active = activeTab === item.id}
          <button
            type="button"
            onclick={() => (activeTab = item.id)}
            class="ld-sidebar-item w-full rounded-xl px-2.5 py-2 flex items-center gap-2.5 text-left cursor-pointer {active ? 'ld-sidebar-item-active text-ink' : 'text-ink-muted'}"
          >
            <span
              class="h-7 w-7 rounded-lg flex items-center justify-center shrink-0 {active ? 'bg-accent-soft text-accent' : 'bg-panel-alt text-ink-subtle'}"
            >
              {#if item.id === "overview"}
                <LayoutDashboard class="h-4 w-4" />
              {:else if item.id === "files"}
                <FolderSearch class="h-4 w-4" />
              {:else if item.id === "storage"}
                <HardDrive class="h-4 w-4" />
              {:else if item.id === "network"}
                <Globe class="h-4 w-4" />
              {:else if item.id === "audit"}
                <FileClock class="h-4 w-4" />
              {:else}
                <Settings class="h-4 w-4" />
              {/if}
            </span>
            <div class="min-w-0">
              <div class="text-xs font-semibold leading-tight truncate">{item.label}</div>
              <div class="text-[10px] text-ink-subtle truncate mt-0.5">{item.desc}</div>
            </div>
          </button>
        {/each}
      </nav>
    </div>

    <!-- Sidebar Footer -->
    <div class="space-y-2 border-t border-border pt-3">
      {#if previewMode}
        <div class="rounded-lg bg-amber-500/12 border border-amber-500/25 px-2.5 py-1.5 text-[10px] text-warn leading-snug">
          浏览器预览模式 · 使用 SteamOS 示例数据
        </div>
      {/if}
      <div class="flex items-center justify-between px-1">
        <div class="min-w-0">
          <div class="text-[11px] font-medium text-ink truncate">{env.desktop_env}</div>
          <div class="font-mono text-[10px] text-ink-subtle">
            {env.is_appimage ? "AppImage · 桌面模式" : "Linux 桌面模式"}
          </div>
        </div>
        <button
          type="button"
          title="切换深/浅主题"
          aria-label="切换深浅主题"
          onclick={quickToggleTheme}
          class="ld-btn-ghost h-8 w-8 rounded-xl flex items-center justify-center cursor-pointer shrink-0"
        >
          {#if themeStore.resolved === "dark"}
            <Sun class="h-4 w-4 text-warn" />
          {:else}
            <Moon class="h-4 w-4 text-accent" />
          {/if}
        </button>
      </div>
    </div>
  </aside>

  <!-- Main Content Surface -->
  <main class="ld-main-glass flex-1 min-w-0 rounded-2xl overflow-y-auto p-4 sm:p-5 select-text">
    {#if activeTab === "overview"}
      <OverviewView refreshMs={settings.overview_refresh_ms} />
    {:else if activeTab === "files"}
      <FilesView />
    {:else if activeTab === "storage"}
      <StorageView />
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
        onSettingsChange={(next) => (settings = next)}
      />
    {/if}
  </main>
</div>

<!-- Toast Stack -->
{#if toast.items.length > 0}
  <div class="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm pointer-events-none">
    {#each toast.items as item (item.id)}
      <div
        class="ld-glass-card pointer-events-auto px-3.5 py-2.5 flex items-center justify-between gap-3 text-xs shadow-lg border {item.kind === 'error'
          ? 'border-danger/45'
          : item.kind === 'warn'
            ? 'border-warn/45'
            : item.kind === 'ok'
              ? 'border-ok/45'
              : 'border-border-strong'}"
      >
        <span class="text-ink leading-snug">{item.message}</span>
        <button
          type="button"
          class="text-ink-subtle hover:text-ink cursor-pointer shrink-0"
          onclick={() => toast.dismiss(item.id)}
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    {/each}
  </div>
{/if}
