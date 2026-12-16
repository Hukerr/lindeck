<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { portal } from "../portal";
  import {
    Activity,
    BatteryCharging,
    BatteryFull,
    Coffee,
    Cpu,
    Download,
    Fan,
    Folder,
    Gamepad2,
    HardDrive,
    Home,
    ListChecks,
    MemoryStick,
    Pencil,
    Plus,
    RefreshCw,
    Rocket,
    ShieldCheck,
    Terminal,
    Thermometer,
    Trash2,
    X,
    Zap,
  } from "lucide-svelte";
  import {
    deleteBentoShortcut,
    getInhibitStatus,
    getOverviewSnapshot,
    getSshStatus,
    launchShortcut,
    listBentoShortcuts,
    saveBentoShortcut,
    toggleInhibit,
    toggleSsh,
  } from "../api";
  import { clampPct, formatBytes, formatTemp, formatUptime, formatWatts } from "../format";
  import { toast } from "../toast.svelte";
  import HardwareSpecPanel from "../components/HardwareSpecPanel.svelte";
  import type {
    BatteryInfo,
    BentoShortcut,
    InhibitStatus,
    OverviewSnapshot,
    ShortcutKind,
    SshStatus,
  } from "../types";

  let { refreshMs = 2000 }: { refreshMs?: number } = $props();

  let subView = $state<"telemetry" | "hardware">("telemetry");
  let overview = $state<OverviewSnapshot | null>(null);
  let ssh = $state<SshStatus | null>(null);
  let inhibit = $state<InhibitStatus | null>(null);
  let shortcuts = $state<BentoShortcut[]>([]);
  let loading = $state(true);
  let sshBusy = $state(false);
  let inhibitBusy = $state(false);
  let showSensors = $state(false);

  // Bento modal state
  let modalOpen = $state(false);
  let editId = $state("");
  let formTitle = $state("");
  let formSubtitle = $state("");
  let formKind = $state<ShortcutKind>("directory");
  let formTarget = $state("");
  let formIcon = $state("rocket");
  let savingShortcut = $state(false);

  let timer: ReturnType<typeof setInterval> | null = null;

  async function loadAll(silent = false) {
    if (!silent) loading = true;
    try {
      const [ov, sshSt, inhSt, scList] = await Promise.all([
        getOverviewSnapshot(),
        getSshStatus(),
        getInhibitStatus(),
        listBentoShortcuts(),
      ]);
      overview = ov;
      ssh = sshSt;
      inhibit = inhSt;
      shortcuts = scList;
    } catch (e) {
      if (!silent) toast.error(`读取系统遥测失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  async function pollTelemetry() {
    try {
      overview = await getOverviewSnapshot();
    } catch {
      // Ignore transient poll errors
    }
  }

  onMount(() => {
    loadAll();
    timer = setInterval(pollTelemetry, Math.max(1000, refreshMs));
  });

  onDestroy(() => {
    if (timer) clearInterval(timer);
  });

  async function handleToggleSsh() {
    if (!ssh || sshBusy) return;
    sshBusy = true;
    const next = !ssh.active;
    try {
      ssh = await toggleSsh(next);
      toast.ok(next ? "SSH 服务 (sshd) 已开启" : "SSH 服务 (sshd) 已关闭");
    } catch (e) {
      toast.error(`切换 SSH 失败：${String(e)}`);
    } finally {
      sshBusy = false;
    }
  }

  async function handleToggleInhibit() {
    if (!inhibit || inhibitBusy) return;
    inhibitBusy = true;
    const next = !inhibit.active;
    try {
      inhibit = await toggleInhibit(next, "LinDeck 桌面模式临时防休眠");
      toast.ok(next ? "已开启临时防休眠（退出 LinDeck 自动释放）" : "已释放防休眠锁");
    } catch (e) {
      toast.error(`切换防休眠失败：${String(e)}`);
    } finally {
      inhibitBusy = false;
    }
  }

  async function handleLaunch(item: BentoShortcut) {
    try {
      const msg = await launchShortcut(item.kind, item.target, item.title);
      toast.ok(msg);
    } catch (e) {
      toast.error(`启动失败：${String(e)}`);
    }
  }

  function openNewShortcut() {
    editId = "";
    formTitle = "";
    formSubtitle = "";
    formKind = "directory";
    formTarget = "~/Downloads";
    formIcon = "folder";
    modalOpen = true;
  }

  function openEditShortcut(item: BentoShortcut) {
    editId = item.id;
    formTitle = item.title;
    formSubtitle = item.subtitle;
    formKind = (item.kind as ShortcutKind) || "directory";
    formTarget = item.target;
    formIcon = item.icon || "rocket";
    modalOpen = true;
  }

  async function handleSaveShortcut() {
    if (!formTitle.trim() || !formTarget.trim()) {
      toast.warn("请填写名称与目标路径");
      return;
    }
    savingShortcut = true;
    try {
      await saveBentoShortcut({
        id: editId,
        title: formTitle.trim(),
        subtitle: formSubtitle.trim(),
        kind: formKind,
        target: formTarget.trim(),
        icon: formIcon,
        sort_order: editId ? shortcuts.find((s) => s.id === editId)?.sort_order ?? 50 : shortcuts.length * 10 + 10,
        created_at: "",
      });
      shortcuts = await listBentoShortcuts();
      modalOpen = false;
      toast.ok(editId ? "快捷卡片已更新" : "已添加 Bento 快捷卡片");
    } catch (e) {
      toast.error(`保存失败：${String(e)}`);
    } finally {
      savingShortcut = false;
    }
  }

  async function handleDeleteShortcut(item: BentoShortcut) {
    try {
      await deleteBentoShortcut(item.id);
      shortcuts = await listBentoShortcuts();
      toast.info(`已移除「${item.title}」`);
    } catch (e) {
      toast.error(`删除失败：${String(e)}`);
    }
  }

  function kindLabel(kind: string): string {
    switch (kind) {
      case "appimage":
        return "AppImage";
      case "desktop":
        return ".desktop";
      case "script":
        return "脚本";
      default:
        return "目录";
    }
  }

  function batteryStatusLabel(status: string): string {
    switch (status.toLowerCase()) {
      case "charging":
        return "充电中";
      case "discharging":
        return "电池供电";
      case "full":
        return "已充满";
      case "not charging":
        return "电源直供（达到充电上限）";
      default:
        return status || "未知";
    }
  }

  function batterySecondaryLabel(b: BatteryInfo): string {
    if (b.cycle_count != null && b.cycle_count > 0) {
      return `${b.cycle_count} 次循环`;
    }
    if (b.energy_now_wh != null && b.energy_full_wh != null && b.energy_full_wh > 0) {
      return `${b.energy_now_wh.toFixed(1)} / ${b.energy_full_wh.toFixed(1)} Wh`;
    }
    if (b.power_now_w != null) {
      return formatWatts(b.power_now_w);
    }
    return "—";
  }
</script>

<div class="space-y-4">
  <!-- Header row -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0">
      <h1 class="ld-page-title">
        {subView === "hardware" ? "硬件配置单" : "系统总览与快捷控制"}
      </h1>
      <p class="ld-page-desc">
        {#if subView === "hardware"}
          免提权采集主板、APU、显卡、内存、硬盘与无线配置，支持一键复制或脱敏导出
        {:else if overview}
          {overview.cpu.model} · {overview.cpu.cores} 逻辑核 · 已开机 {formatUptime(overview.cpu.uptime_secs)}
        {:else}
          正在读取硬件遥测...
        {/if}
      </p>
    </div>

    <div class="flex items-center gap-2 shrink-0">
      <div class="ld-seg inline-flex items-center gap-0.5" role="tablist" aria-label="系统总览视图切换">
        <button
          type="button"
          role="tab"
          aria-selected={subView === "telemetry"}
          onclick={() => (subView = "telemetry")}
          class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer transition-all {subView === 'telemetry'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <Activity class="h-3.5 w-3.5" />
          <span>实时遥测</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={subView === "hardware"}
          onclick={() => (subView = "hardware")}
          class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer transition-all {subView === 'hardware'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <ListChecks class="h-3.5 w-3.5" />
          <span>硬件配置单</span>
        </button>
      </div>

      {#if subView === "telemetry"}
        <button
          type="button"
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
          onclick={() => loadAll()}
          disabled={loading}
        >
          <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
          刷新遥测
        </button>
      {/if}
    </div>
  </div>

  {#if subView === "hardware"}
    <HardwareSpecPanel />
  {:else}
  <!-- Row 1: 4 Telemetry Glass Cards (lg:grid-cols-4 keeps 4x1 stable at 1280x800 even with scrollbar) -->
  <div class="grid grid-cols-2 gap-4 lg:grid-cols-4">
    <!-- CPU -->
    <section class="ld-glass-card p-4 flex flex-col justify-between gap-3">
      <div class="flex items-center justify-between">
        <span class="inline-flex items-center gap-1.5 text-sm font-medium text-ink-muted">
          <Cpu class="h-4 w-4 text-accent" />
          处理器 CPU
        </span>
        <span class="font-mono text-xs text-ink-subtle tabular-nums">
          {overview ? `${overview.cpu.cores}T` : "—"}
        </span>
      </div>
      <div>
        <div class="flex items-baseline justify-between gap-2">
          <span class="text-2xl font-bold tracking-tight tabular-nums text-ink">
            {overview ? `${overview.cpu.usage_pct.toFixed(1)}%` : "—"}
          </span>
          <span class="font-mono text-xs text-ink-muted tabular-nums truncate">
            {overview ? `Load ${overview.cpu.load_1m.toFixed(2)}` : "—"}
          </span>
        </div>
        <div class="mt-2.5 h-2 w-full overflow-hidden rounded-full" style="background: var(--bg-track)">
          <div
            class="h-full rounded-full transition-all duration-300"
            style="width: {clampPct(overview?.cpu.usage_pct)}%; background: var(--accent-main);"
          ></div>
        </div>
      </div>
    </section>

    <!-- Memory -->
    <section class="ld-glass-card p-4 flex flex-col justify-between gap-3">
      <div class="flex items-center justify-between">
        <span class="inline-flex items-center gap-1.5 text-sm font-medium text-ink-muted">
          <MemoryStick class="h-4 w-4 text-accent" />
          内存 RAM
        </span>
        <span class="font-mono text-xs text-ink-subtle tabular-nums">
          {overview ? formatBytes(overview.memory.total_bytes) : "—"}
        </span>
      </div>
      <div>
        <div class="flex items-baseline justify-between gap-2">
          <span class="text-2xl font-bold tracking-tight tabular-nums text-ink">
            {overview ? `${overview.memory.usage_pct.toFixed(1)}%` : "—"}
          </span>
          <span class="font-mono text-xs text-ink-muted tabular-nums truncate">
            已用 {overview ? formatBytes(overview.memory.used_bytes) : "—"}
          </span>
        </div>
        <div class="mt-2.5 h-2 w-full overflow-hidden rounded-full" style="background: var(--bg-track)">
          <div
            class="h-full rounded-full transition-all duration-300"
            style="width: {clampPct(overview?.memory.usage_pct)}%; background: var(--status-ok);"
          ></div>
        </div>
      </div>
    </section>

    <!-- APU / hwmon -->
    <section class="ld-glass-card p-4 flex flex-col justify-between gap-3">
      <div class="flex items-center justify-between">
        <span class="inline-flex items-center gap-1.5 text-sm font-medium text-ink-muted">
          <Thermometer class="h-4 w-4 text-warn" />
          APU 温度
        </span>
        {#if overview && overview.hwmon.sensors.length > 0}
          <button
            type="button"
            class="text-xs font-medium text-accent hover:underline cursor-pointer"
            onclick={() => (showSensors = !showSensors)}
          >
            {showSensors ? "收起" : `${overview.hwmon.sensors.length} 传感器`}
          </button>
        {/if}
      </div>
      <div class="space-y-1.5">
        <div class="flex items-baseline justify-between gap-2">
          <span class="text-2xl font-bold tracking-tight tabular-nums text-ink">
            {formatTemp(overview?.hwmon.apu_temp_c)}
          </span>
          <span class="inline-flex items-center gap-1 font-mono text-xs text-ink-muted tabular-nums">
            <Zap class="h-3.5 w-3.5 text-warn" />
            {formatWatts(overview?.hwmon.apu_power_w)}
          </span>
        </div>
        <div class="flex items-center justify-between text-xs text-ink-muted">
          <span class="inline-flex items-center gap-1 tabular-nums">
            <Fan class="h-3.5 w-3.5 text-ink-subtle" />
            {overview?.hwmon.fan_rpm != null ? `${overview.hwmon.fan_rpm} RPM` : "风扇静默"}
          </span>
          <span class="font-mono tabular-nums">
            GPU {formatTemp(overview?.hwmon.gpu_temp_c)}
          </span>
        </div>
      </div>
    </section>

    <!-- Battery -->
    <section class="ld-glass-card p-4 flex flex-col justify-between gap-3">
      <div class="flex items-center justify-between gap-1">
        <span class="inline-flex items-center gap-1.5 text-sm font-medium text-ink-muted">
          {#if overview?.battery.status.toLowerCase() === "charging"}
            <BatteryCharging class="h-4 w-4 text-ok" />
          {:else}
            <BatteryFull class="h-4 w-4 text-ok" />
          {/if}
          电池健康
        </span>
        {#if overview?.battery.present && overview.battery.charge_limit_pct != null}
          <span class="rounded-md px-1.5 py-0.5 text-xs font-medium bg-accent-soft text-accent tabular-nums">
            上限 {overview.battery.charge_limit_pct}%
          </span>
        {/if}
      </div>
      {#if overview?.battery.present}
        <div class="space-y-1.5">
          <div class="flex items-baseline justify-between gap-2">
            <span class="text-2xl font-bold tracking-tight tabular-nums text-ink">
              {overview.battery.capacity_pct != null ? `${overview.battery.capacity_pct.toFixed(0)}%` : "—"}
            </span>
            <span class="text-xs text-ink-muted truncate max-w-[120px]">
              {batteryStatusLabel(overview.battery.status)}
            </span>
          </div>
          <div class="flex items-center justify-between text-xs text-ink-muted tabular-nums">
            <span>健康 {overview.battery.health_pct != null ? `${overview.battery.health_pct.toFixed(1)}%` : "—"}</span>
            <span>{batterySecondaryLabel(overview.battery)}</span>
          </div>
        </div>
      {:else}
        <div class="text-xs text-ink-subtle py-2">未检测到电池（台式机或交流供电）</div>
      {/if}
    </section>
  </div>

  <!-- Optional expanded hwmon sensors -->
  {#if showSensors && overview && overview.hwmon.sensors.length > 0}
    <section class="ld-glass-card p-3.5">
      <div class="mb-2 flex items-center justify-between">
        <span class="text-xs font-medium text-ink">
          <code class="font-mono">/sys/class/hwmon</code> 传感器读数明细
        </span>
        <button
          type="button"
          class="text-xs text-ink-subtle hover:text-ink cursor-pointer"
          onclick={() => (showSensors = false)}
        >
          关闭
        </button>
      </div>
      <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
        {#each overview.hwmon.sensors as s}
          <div class="ld-sub-tile px-3 py-2 flex items-center justify-between">
            <div class="min-w-0">
              <div class="text-xs font-medium text-ink truncate">{s.label}</div>
              <div class="text-xs font-mono text-ink-subtle truncate">{s.chip}</div>
            </div>
            <span class="font-mono text-xs font-semibold tabular-nums text-ink">
              {s.value} {s.unit}
            </span>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  <!-- Row 2: Quick System Controls + Storage Mounts Summary -->
  <div class="grid grid-cols-1 gap-4 lg:grid-cols-12">
    <!-- Quick switches -->
    <section class="ld-glass-card p-4 lg:col-span-5 space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="ld-section-title">桌面运维开关</h2>
        <span class="inline-flex items-center gap-1 text-xs text-ok">
          <ShieldCheck class="h-3.5 w-3.5" />
          白名单审计
        </span>
      </div>

      <!-- SSH toggle -->
      <div class="ld-sub-tile px-3.5 py-2.5 flex items-center justify-between gap-3">
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <Terminal class="h-4 w-4 text-accent shrink-0" />
            <span class="text-sm font-semibold text-ink">SSH 远程服务</span>
          </div>
          <p class="mt-0.5 text-xs text-ink-muted leading-snug">
            局域网 SFTP 传文件（切换需授权）
          </p>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={ssh?.active ?? false}
          aria-label="切换 SSH 服务"
          disabled={sshBusy || !ssh?.available}
          onclick={handleToggleSsh}
          class="ld-switch relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 cursor-pointer disabled:opacity-50"
        >
          <span
            class="inline-block h-5 w-5 rounded-full bg-white shadow transition-transform duration-150 {ssh?.active ? 'translate-x-5' : 'translate-x-0'}"
          ></span>
        </button>
      </div>

      <!-- systemd-inhibit toggle -->
      <div class="ld-sub-tile px-3.5 py-2.5 flex items-center justify-between gap-3">
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <Coffee class="h-4 w-4 text-warn shrink-0" />
            <span class="text-sm font-semibold text-ink">临时防休眠</span>
          </div>
          <p class="mt-0.5 text-xs text-ink-muted leading-snug">
            下载或传文件时防熄屏，退出释放
          </p>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={inhibit?.active ?? false}
          aria-label="切换临时防休眠"
          disabled={inhibitBusy}
          onclick={handleToggleInhibit}
          class="ld-switch relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 cursor-pointer disabled:opacity-50"
        >
          <span
            class="inline-block h-5 w-5 rounded-full bg-white shadow transition-transform duration-150 {inhibit?.active ? 'translate-x-5' : 'translate-x-0'}"
          ></span>
        </button>
      </div>
    </section>

    <!-- Mounts quick view -->
    <section class="ld-glass-card p-4 lg:col-span-7 space-y-2.5">
      <div class="flex items-center justify-between">
        <h2 class="ld-section-title">存储卷与 microSD 容量</h2>
        <span class="text-xs text-ink-subtle">内置盘与 TF 卡</span>
      </div>

      {#if overview && overview.mounts.length > 0}
        <div class="space-y-2">
          {#each overview.mounts as m}
            <div class="ld-sub-tile px-3.5 py-2.5">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <HardDrive class="h-4 w-4 shrink-0 {m.kind === 'microsd' ? 'text-accent' : 'text-ink-muted'}" />
                  <span class="text-sm font-medium text-ink truncate" title={m.label}>{m.label}</span>
                  {#if m.read_only}
                    <span class="rounded px-1.5 py-0.5 text-xs font-mono bg-amber-500/15 text-warn shrink-0">
                      只读
                    </span>
                  {/if}
                  <span class="rounded px-1.5 py-0.5 text-xs font-mono text-ink-subtle bg-panel-alt shrink-0">
                    {m.fs_type}
                  </span>
                </div>
                <div class="font-mono text-xs text-ink-muted tabular-nums shrink-0">
                  剩余 <strong class="text-ink font-semibold">{formatBytes(m.available_bytes)}</strong> / {formatBytes(m.total_bytes)}
                </div>
              </div>
              <div class="mt-2 h-2 w-full overflow-hidden rounded-full" style="background: var(--bg-track)">
                <div
                  class="h-full rounded-full transition-all duration-300"
                  style="width: {clampPct(m.usage_pct)}%; background: {m.usage_pct > 85 ? 'var(--status-danger)' : m.usage_pct > 72 ? 'var(--status-warn)' : 'var(--accent-main)'};"
                ></div>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="ld-sub-tile p-4 text-sm text-ink-subtle text-center">暂无可读取挂载卷</div>
      {/if}
    </section>
  </div>

  <!-- Row 3: Bento Custom Shortcuts (Fits 100% cleanly above 800px fold!) -->
  <section class="ld-glass-card p-4 space-y-3">
    <div class="flex items-center justify-between gap-3">
      <div class="flex flex-wrap items-baseline gap-2.5 min-w-0">
        <h2 class="ld-section-title">快捷启动卡片</h2>
        <span class="text-xs text-ink-muted truncate">
          一键打开常用目录、AppImage 或脚本
        </span>
      </div>
      <button
        type="button"
        class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold cursor-pointer shrink-0"
        onclick={openNewShortcut}
      >
        <Plus class="h-3.5 w-3.5" />
        添加卡片
      </button>
    </div>

    <div class="grid grid-cols-2 gap-3 lg:grid-cols-4">
      {#each shortcuts as sc (sc.id)}
        <div
          class="ld-sub-tile group relative p-3.5 flex flex-col justify-between gap-2.5 hover:border-border-strong transition-colors"
        >
          <button
            type="button"
            class="text-left flex-1 cursor-pointer min-w-0"
            onclick={() => handleLaunch(sc)}
          >
            <div class="flex items-center justify-between gap-2">
              <div class="h-8 w-8 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
                {#if sc.icon === "gamepad"}
                  <Gamepad2 class="h-4 w-4" />
                {:else if sc.icon === "hard-drive"}
                  <HardDrive class="h-4 w-4" />
                {:else if sc.icon === "terminal"}
                  <Terminal class="h-4 w-4" />
                {:else if sc.icon === "download"}
                  <Download class="h-4 w-4" />
                {:else if sc.icon === "home"}
                  <Home class="h-4 w-4" />
                {:else if sc.icon === "folder"}
                  <Folder class="h-4 w-4" />
                {:else}
                  <Rocket class="h-4 w-4" />
                {/if}
              </div>
              <span class="rounded-md px-2 py-0.5 text-xs font-mono text-ink-muted bg-panel-alt">
                {kindLabel(sc.kind)}
              </span>
            </div>
            <div class="mt-2.5 text-sm font-semibold text-ink truncate">{sc.title}</div>
            <div class="mt-0.5 text-xs text-ink-muted truncate" title={sc.subtitle || sc.target}>
              {sc.subtitle || sc.target}
            </div>
          </button>

          <div class="flex items-center justify-between gap-1 border-t border-border pt-2">
            <span class="font-mono text-xs text-ink-muted truncate min-w-0 flex-1" title={sc.target}>
              {sc.target}
            </span>
            <div class="flex items-center gap-0.5 shrink-0 opacity-80 group-hover:opacity-100">
              <button
                type="button"
                aria-label="编辑卡片"
                class="rounded-md p-1.5 text-ink-muted hover:text-ink hover:bg-panel-alt cursor-pointer"
                onclick={() => openEditShortcut(sc)}
              >
                <Pencil class="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label="删除卡片"
                class="rounded-md p-1 text-ink-subtle hover:text-danger hover:bg-panel-alt cursor-pointer"
                onclick={() => handleDeleteShortcut(sc)}
              >
                <Trash2 class="h-3 w-3" />
              </button>
            </div>
          </div>
        </div>
      {/each}
    </div>
  </section>
  {/if}
</div>

<!-- Add / Edit Bento Modal -->
{#if modalOpen}
  <div use:portal class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-sm">
    <div class="ld-glass-card w-full max-w-md p-5 space-y-4">
      <div class="flex items-center justify-between">
        <h3 class="text-sm font-semibold text-ink">{editId ? "编辑 Bento 快捷卡片" : "添加 Bento 快捷卡片"}</h3>
        <button
          type="button"
          class="rounded-lg p-1 text-ink-subtle hover:text-ink cursor-pointer"
          onclick={() => (modalOpen = false)}
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="space-y-3">
        <div>
          <label for="bento-title" class="block text-xs font-medium text-ink-muted mb-1">卡片名称</label>
          <input
            id="bento-title"
            type="text"
            bind:value={formTitle}
            placeholder="例如：Moonlight / microSD / Konsole"
            class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
          />
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label for="bento-kind" class="block text-xs font-medium text-ink-muted mb-1">启动类型</label>
            <select
              id="bento-kind"
              bind:value={formKind}
              class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
            >
              <option value="directory">目录 (xdg-open)</option>
              <option value="appimage">本地 AppImage</option>
              <option value="desktop">桌面应用 (.desktop)</option>
              <option value="script">可执行脚本</option>
            </select>
          </div>
          <div>
            <label for="bento-icon" class="block text-xs font-medium text-ink-muted mb-1">图标</label>
            <select
              id="bento-icon"
              bind:value={formIcon}
              class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
            >
              <option value="rocket">启动器</option>
              <option value="folder">目录</option>
              <option value="gamepad">游戏 / Steam</option>
              <option value="hard-drive">存储 / SD 卡</option>
              <option value="terminal">终端</option>
              <option value="download">下载</option>
              <option value="home">主目录</option>
            </select>
          </div>
        </div>

        <div>
          <label for="bento-target" class="block text-xs font-medium text-ink-muted mb-1">目标路径或 Desktop ID</label>
          <input
            id="bento-target"
            type="text"
            bind:value={formTarget}
            placeholder={formKind === "desktop" ? "org.kde.konsole.desktop" : "~/Applications/App.AppImage"}
            class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 font-mono text-xs text-ink outline-none focus:border-accent"
          />
        </div>

        <div>
          <label for="bento-sub" class="block text-xs font-medium text-ink-muted mb-1">简短说明（可选）</label>
          <input
            id="bento-sub"
            type="text"
            bind:value={formSubtitle}
            placeholder="例如：一键打开外置卡目录"
            class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
          />
        </div>
      </div>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          onclick={() => (modalOpen = false)}
        >
          取消
        </button>
        <button
          type="button"
          class="ld-btn-pri rounded-xl px-4 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-60"
          disabled={savingShortcut}
          onclick={handleSaveShortcut}
        >
          {savingShortcut ? "保存中..." : "保存卡片"}
        </button>
      </div>
    </div>
  </div>
{/if}
