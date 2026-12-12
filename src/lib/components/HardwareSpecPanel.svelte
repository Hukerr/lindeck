<script lang="ts">
  import { onMount } from "svelte";
  import {
    BatteryCharging,
    BatteryFull,
    Bluetooth,
    Check,
    ChevronDown,
    ChevronUp,
    CircuitBoard,
    Copy,
    Cpu,
    Download,
    Gamepad2,
    HardDrive,
    MemoryStick,
    Monitor,
    Network,
    RefreshCw,
    ShieldCheck,
    Wifi,
  } from "lucide-svelte";
  import {
    exportHardwareSpecTxt,
    getHardwareSpec,
    type HardwareSpecReport,
  } from "../hardware_api";
  import { formatBytes } from "../format";
  import { toast } from "../toast.svelte";

  let spec = $state<HardwareSpecReport | null>(null);
  let loading = $state(true);
  let exporting = $state(false);
  let copied = $state(false);
  let showPlainText = $state(false);

  async function loadSpec(silent = false) {
    loading = true;
    try {
      spec = await getHardwareSpec();
      if (!silent) toast.ok("硬件配置单已刷新");
    } catch (e) {
      toast.error(`读取硬件配置单失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    loadSpec(true);
  });

  async function handleCopySpec() {
    if (!spec) return;
    try {
      await navigator.clipboard.writeText(spec.plain_text_sheet);
      copied = true;
      toast.ok("已复制纯文本配置单到剪贴板（已自动隐藏序列号与隐私信息）");
      setTimeout(() => {
        copied = false;
      }, 2000);
    } catch {
      toast.warn("当前环境限制剪贴板写入，可展开下方「纯文本预览」手动复制");
      showPlainText = true;
    }
  }

  async function handleExportTxt() {
    if (exporting) return;
    exporting = true;
    try {
      const res = await exportHardwareSpecTxt();
      toast.ok(`已导出配置单至「下载」目录：${res.filename}`);
    } catch (e) {
      toast.error(`导出失败：${String(e)}`);
    } finally {
      exporting = false;
    }
  }

  function formatStorageGb(bytes: number): string {
    if (!bytes) return "—";
    if (bytes >= 1_000_000_000_000) return `${(bytes / 1_000_000_000_000).toFixed(2)} TB`;
    return `${Math.round(bytes / 1_000_000_000)} GB`;
  }

  function mediaKindLabel(kind: string): string {
    switch (kind) {
      case "nvme":
        return "NVMe SSD";
      case "microsd":
        return "microSD 卡";
      case "usb":
        return "USB 外置盘";
      case "hdd":
        return "机械硬盘";
      case "ssd":
        return "SATA SSD";
      default:
        return "存储设备";
    }
  }

  function batteryStatusText(status: string): string {
    switch (status.toLowerCase()) {
      case "charging":
        return "充电中";
      case "discharging":
        return "电池供电";
      case "full":
        return "已充满";
      case "not charging":
        return "外接供电（达充电上限）";
      default:
        return status || "未知";
    }
  }
</script>

{#if loading && !spec}
  <div class="ld-glass-card p-8 text-center text-xs text-ink-muted">
    正在免提权读取主板 DMI、APU、显卡、存储、显示与无线硬件配置...
  </div>
{:else if spec}
  <div class="space-y-3.5">
    <!-- Top Hero Banner (Windows/图吧风格配置单头部) -->
    <section class="ld-glass-card p-4 flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-3 min-w-0">
        <div class="h-11 w-11 rounded-2xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
          <Gamepad2 class="h-5 w-5" />
        </div>
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-base font-semibold tracking-tight text-ink truncate">
              {spec.summary_title}
            </h2>
            <span class="inline-flex items-center gap-1 rounded-md bg-ok/12 px-2 py-0.5 text-[10px] font-medium text-ok shrink-0">
              <ShieldCheck class="h-3 w-3" />
              隐私已脱敏
            </span>
          </div>
          <div class="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-ink-muted">
            <span class="font-mono">{spec.platform_badge}</span>
            <span>·</span>
            <span>{spec.system.desktop_env} ({spec.system.display_server})</span>
          </div>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2 shrink-0">
        <button
          type="button"
          onclick={handleCopySpec}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
        >
          {#if copied}
            <Check class="h-3.5 w-3.5" />
            已复制配置单
          {:else}
            <Copy class="h-3.5 w-3.5" />
            复制配置单
          {/if}
        </button>
        <button
          type="button"
          onclick={handleExportTxt}
          disabled={exporting}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          <Download class="h-3.5 w-3.5" />
          {exporting ? "保存中..." : "导出 .txt"}
        </button>
        <button
          type="button"
          onclick={() => loadSpec(false)}
          disabled={loading}
          title="重新采集硬件配置"
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
          刷新
        </button>
      </div>
    </section>

    <!-- Main 2-Column Hardware Bento Grid -->
    <div class="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
      <!-- 1. System & Motherboard / BIOS -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex items-center justify-between">
          <h3 class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink">
            <CircuitBoard class="h-4 w-4 text-accent" />
            整机、主板与 BIOS
          </h3>
          <span class="font-mono text-[10px] text-ink-subtle">{spec.system.arch}</span>
        </div>
        <div class="ld-sub-tile divide-y divide-border/60 text-xs">
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">设备型号</span>
            <span class="font-medium text-ink text-right truncate" title={spec.system.device_model}>
              {spec.system.device_model}
            </span>
          </div>
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">主板型号</span>
            <span class="font-mono text-[11px] text-ink text-right truncate">
              {[spec.system.manufacturer, spec.system.board_name, spec.system.board_version && `Rev.${spec.system.board_version}`]
                .filter(Boolean)
                .join(" ") || "—"}
            </span>
          </div>
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">BIOS 固件</span>
            <span class="font-mono text-[11px] text-ink text-right truncate">
              {spec.system.bios_version
                ? `${spec.system.bios_version}${spec.system.bios_date ? ` (${spec.system.bios_date})` : ""}`
                : "—"}
            </span>
          </div>
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">系统与内核</span>
            <span class="font-mono text-[11px] text-ink text-right truncate" title={spec.system.kernel_version}>
              {spec.system.os_pretty} · {spec.system.kernel_version || "Linux"}
            </span>
          </div>
        </div>
      </section>

      <!-- 2. CPU / APU -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex items-center justify-between">
          <h3 class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink">
            <Cpu class="h-4 w-4 text-accent" />
            处理器 (CPU / APU)
          </h3>
          <span class="rounded-md bg-accent-soft px-2 py-0.5 font-mono text-[10px] font-semibold text-accent tabular-nums">
            {spec.cpu.physical_cores} 核 {spec.cpu.logical_threads} 线程
          </span>
        </div>
        <div class="ld-sub-tile divide-y divide-border/60 text-xs">
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">处理器型号</span>
            <span class="font-medium text-ink text-right truncate" title={spec.cpu.model}>
              {spec.cpu.model}
            </span>
          </div>
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">频率规格</span>
            <span class="font-mono text-[11px] text-ink tabular-nums text-right">
              {#if spec.cpu.max_mhz}
                最高 {(spec.cpu.max_mhz / 1000).toFixed(2)} GHz
                {#if spec.cpu.current_mhz}
                  · 当前 {(spec.cpu.current_mhz / 1000).toFixed(2)} GHz
                {/if}
              {:else if spec.cpu.current_mhz}
                当前 {(spec.cpu.current_mhz / 1000).toFixed(2)} GHz
              {:else}
                —
              {/if}
            </span>
          </div>
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">缓存 / 调度</span>
            <span class="font-mono text-[11px] text-ink text-right truncate">
              {spec.cpu.cache_summary || "—"}
              {spec.cpu.governor ? ` · ${spec.cpu.governor}` : ""}
            </span>
          </div>
          {#if spec.cpu.isa_highlights.length > 0}
            <div class="px-3 py-2 flex items-center justify-between gap-2">
              <span class="text-ink-muted shrink-0">指令集支持</span>
              <div class="flex flex-wrap justify-end gap-1">
                {#each spec.cpu.isa_highlights as flag}
                  <span class="rounded bg-panel border border-border px-1.5 py-0.2 font-mono text-[10px] text-ink-muted">
                    {flag}
                  </span>
                {/each}
              </div>
            </div>
          {/if}
        </div>
      </section>

      <!-- 3. Graphics / GPU -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex items-center justify-between">
          <h3 class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink">
            <Monitor class="h-4 w-4 text-accent" />
            图形处理器 (GPU) 与驱动栈
          </h3>
          <span class="font-mono text-[10px] text-ink-subtle">
            {spec.gpus.length} 个图形设备
          </span>
        </div>

        {#if spec.gpus.length === 0}
          <div class="ld-sub-tile p-3 text-xs text-ink-subtle">未检测到独立或集成 GPU 详情</div>
        {:else}
          <div class="space-y-2">
            {#each spec.gpus as gpu}
              <div class="ld-sub-tile divide-y divide-border/60 text-xs">
                <div class="px-3 py-2 flex items-center justify-between gap-3">
                  <span class="text-ink-muted shrink-0">显卡型号</span>
                  <span class="font-medium text-ink text-right truncate" title={gpu.name}>
                    {gpu.name}
                  </span>
                </div>
                <div class="px-3 py-2 flex items-center justify-between gap-3">
                  <span class="text-ink-muted shrink-0">内核驱动 / 显存</span>
                  <span class="font-mono text-[11px] text-ink tabular-nums text-right">
                    {gpu.driver || "默认驱动"}
                    {#if gpu.vram_total_bytes && gpu.vram_total_bytes > 0}
                      · 专用显存 {formatBytes(gpu.vram_total_bytes)}
                    {/if}
                  </span>
                </div>
                {#if gpu.mesa_or_gl_version}
                  <div class="px-3 py-2 flex items-center justify-between gap-3">
                    <span class="text-ink-muted shrink-0">OpenGL / Mesa</span>
                    <span class="font-mono text-[11px] text-ink text-right truncate" title={gpu.mesa_or_gl_version}>
                      {gpu.mesa_or_gl_version}
                    </span>
                  </div>
                {/if}
                {#if gpu.vulkan_driver}
                  <div class="px-3 py-2 flex items-center justify-between gap-3">
                    <span class="text-ink-muted shrink-0">Vulkan 驱动</span>
                    <span class="font-mono text-[11px] text-ok text-right truncate">
                      {gpu.vulkan_driver}
                    </span>
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </section>

      <!-- 4. Memory & Storage -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex items-center justify-between">
          <h3 class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink">
            <MemoryStick class="h-4 w-4 text-accent" />
            内存与硬盘 / microSD
          </h3>
          <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
            RAM {formatBytes(spec.memory.total_bytes)} · {spec.storage.length} 块盘
          </span>
        </div>

        <div class="ld-sub-tile px-3 py-2.5 space-y-1">
          <div class="flex items-center justify-between gap-2 text-xs">
            <span class="font-medium text-ink">系统内存 (RAM)</span>
            <span class="font-mono text-[11px] font-semibold text-ink tabular-nums">
              {formatBytes(spec.memory.total_bytes)}
              {#if spec.memory.swap_total_bytes > 0}
                <span class="font-normal text-ink-subtle">
                  (+ Swap {formatBytes(spec.memory.swap_total_bytes)})
                </span>
              {/if}
            </span>
          </div>
          <div class="text-[11px] text-ink-muted">{spec.memory.detail_note}</div>
        </div>

        {#if spec.storage.length > 0}
          <div class="space-y-1.5">
            {#each spec.storage as disk}
              <div class="ld-sub-tile px-3 py-2 flex items-center justify-between gap-2.5">
                <div class="flex items-center gap-2 min-w-0">
                  <HardDrive class="h-3.5 w-3.5 shrink-0 {disk.media_kind === 'microsd' ? 'text-warn' : 'text-accent'}" />
                  <div class="min-w-0">
                    <div class="text-xs font-medium text-ink truncate" title={disk.model}>
                      {disk.model}
                    </div>
                    <div class="text-[10px] font-mono text-ink-subtle truncate">
                      {mediaKindLabel(disk.media_kind)} · /dev/{disk.name}
                      {disk.mount_points.length > 0 ? ` · ${disk.mount_points.join(", ")}` : ""}
                    </div>
                  </div>
                </div>
                <span class="font-mono text-xs font-semibold text-ink tabular-nums shrink-0">
                  {formatStorageGb(disk.size_bytes)}
                </span>
              </div>
            {/each}
          </div>
        {/if}
      </section>

      <!-- 5. Displays -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex items-center justify-between">
          <h3 class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink">
            <Monitor class="h-4 w-4 text-accent" />
            屏幕与外接显示器
          </h3>
          <span class="font-mono text-[10px] text-ink-subtle">
            {spec.displays.length} 台已连接
          </span>
        </div>

        {#if spec.displays.length === 0}
          <div class="ld-sub-tile p-3 text-xs text-ink-subtle">
            未检测到显示器 EDID/kscreen 信息
          </div>
        {:else}
          <div class="space-y-2">
            {#each spec.displays as disp}
              <div class="ld-sub-tile px-3 py-2.5 flex items-center justify-between gap-3">
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5">
                    <span class="text-xs font-medium text-ink truncate">{disp.friendly_name}</span>
                    {#if disp.primary}
                      <span class="rounded bg-accent-soft px-1.5 py-0.2 text-[10px] font-medium text-accent shrink-0">
                        主屏
                      </span>
                    {/if}
                  </div>
                  <div class="mt-0.5 text-[11px] font-mono text-ink-muted tabular-nums">
                    {disp.resolution || "自动模式"}
                    {disp.refresh_hz ? ` @ ${disp.refresh_hz} Hz` : ""}
                    {disp.scale ? ` · 缩放 ${Math.round(disp.scale * 100)}%` : ""}
                  </div>
                </div>
                <span class="rounded-md bg-ok/12 px-2 py-0.5 text-[10px] font-medium text-ok shrink-0">
                  已连接
                </span>
              </div>
            {/each}
          </div>
        {/if}
      </section>

      <!-- 6. Network, Bluetooth & Power -->
      <section class="ld-glass-card p-4 space-y-2.5">
        <div class="flex items-center justify-between">
          <h3 class="inline-flex items-center gap-1.5 text-xs font-semibold text-ink">
            <Wifi class="h-4 w-4 text-accent" />
            无线网卡、蓝牙与电源电池
          </h3>
        </div>

        <div class="space-y-2">
          {#if spec.network_devices.length > 0}
            <div class="ld-sub-tile divide-y divide-border/60 text-xs">
              {#each spec.network_devices as net}
                <div class="px-3 py-2 flex items-center justify-between gap-2">
                  <div class="flex items-center gap-2 min-w-0">
                    {#if net.kind === "wifi"}
                      <Wifi class="h-3.5 w-3.5 text-accent shrink-0" />
                    {:else if net.kind === "bluetooth"}
                      <Bluetooth class="h-3.5 w-3.5 text-accent shrink-0" />
                    {:else}
                      <Network class="h-3.5 w-3.5 text-ink-muted shrink-0" />
                    {/if}
                    <span class="font-medium text-ink truncate" title={net.name}>{net.name}</span>
                  </div>
                  <span class="font-mono text-[10px] text-ink-subtle shrink-0">
                    {net.driver || net.interface}
                  </span>
                </div>
              {/each}
            </div>
          {/if}

          <div class="ld-sub-tile px-3 py-2.5 flex items-center justify-between gap-3 text-xs">
            <div class="flex items-center gap-2 min-w-0">
              {#if spec.power.status.toLowerCase() === "charging"}
                <BatteryCharging class="h-4 w-4 text-ok shrink-0" />
              {:else}
                <BatteryFull class="h-4 w-4 text-ok shrink-0" />
              {/if}
              <div class="min-w-0">
                <div class="font-medium text-ink truncate">
                  {#if spec.power.battery_present}
                    {spec.power.battery_model || "内置锂电池"}
                    {spec.power.battery_technology ? ` (${spec.power.battery_technology})` : ""}
                  {:else}
                    交流直供设备（无内置电池）
                  {/if}
                </div>
                <div class="text-[11px] text-ink-muted tabular-nums">
                  {#if spec.power.battery_present}
                    {batteryStatusText(spec.power.status)}
                    {#if spec.power.energy_full_wh && spec.power.energy_design_wh}
                      · 满充 {spec.power.energy_full_wh.toFixed(1)} / 设计 {spec.power.energy_design_wh.toFixed(1)} Wh
                    {/if}
                    {spec.power.ac_label ? ` · ${spec.power.ac_label}` : ""}
                  {:else}
                    {spec.power.ac_label || "外接电源供电"}
                  {/if}
                </div>
              </div>
            </div>

            {#if spec.power.battery_present && spec.power.health_pct != null}
              <span class="rounded-md bg-ok/12 px-2 py-0.5 font-mono text-[11px] font-semibold text-ok tabular-nums shrink-0">
                健康 {spec.power.health_pct.toFixed(1)}%
              </span>
            {/if}
          </div>
        </div>
      </section>
    </div>

    <!-- Collapsible Plain-Text Spec Sheet Preview -->
    <section class="ld-glass-card overflow-hidden">
      <button
        type="button"
        onclick={() => (showPlainText = !showPlainText)}
        class="w-full px-4 py-2.5 flex items-center justify-between text-xs font-medium text-ink-muted hover:text-ink cursor-pointer transition-colors"
      >
        <span>纯文本配置单预览（复制 / 导出内容，已自动脱敏）</span>
        {#if showPlainText}
          <ChevronUp class="h-4 w-4" />
        {:else}
          <ChevronDown class="h-4 w-4" />
        {/if}
      </button>
      {#if showPlainText}
        <div class="border-t border-border bg-panel-alt/60 p-3.5">
          <pre class="font-mono text-[11px] leading-relaxed text-ink whitespace-pre-wrap select-text overflow-x-auto">{spec.plain_text_sheet}</pre>
        </div>
      {/if}
    </section>
  </div>
{/if}
