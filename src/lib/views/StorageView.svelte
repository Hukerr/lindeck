<script lang="ts">
  import { onMount } from "svelte";
  import {
    AlertTriangle,
    Database,
    FolderArchive,
    Gamepad2,
    HardDrive,
    Lock,
    RefreshCw,
    Search,
    ShieldAlert,
    Sparkles,
    Trash2,
  } from "lucide-svelte";
  import { cleanSteamEntry, cleanUserCacheEntry, scanStorageOverview } from "../api";
  import { clampPct, formatBytes } from "../format";
  import { toast } from "../toast.svelte";
  import type { SteamCleanupEntry, StorageOverviewPayload, SystemCacheItem } from "../types";

  let data = $state<StorageOverviewPayload | null>(null);
  let loading = $state(true);
  let subTab = $state<"steam" | "cache" | "disks">("steam");
  let filterMode = $state<"all" | "orphan" | "installed">("all");
  let searchQuery = $state("");
  let busyKey = $state<string | null>(null);

  // Two-step safe confirm state
  let confirmTarget = $state<{
    title: string;
    detail: string;
    bytes: number;
    run: () => Promise<void>;
  } | null>(null);

  async function runScan() {
    loading = true;
    try {
      data = await scanStorageOverview();
    } catch (e) {
      toast.error(`扫描存储与 Steam 库失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    runScan();
  });

  let filteredEntries = $derived.by(() => {
    const list = data?.steam_scan.entries ?? [];
    const q = searchQuery.trim().toLowerCase();
    return list.filter((e) => {
      if (filterMode === "orphan" && !e.is_orphaned_compatdata) return false;
      if (filterMode === "installed" && !e.installed) return false;
      if (q) {
        return (
          e.game_name.toLowerCase().includes(q) ||
          String(e.appid).includes(q) ||
          e.library_path.toLowerCase().includes(q)
        );
      }
      return true;
    });
  });

  function requestCleanSteam(entry: SteamCleanupEntry, kind: "shadercache" | "compatdata") {
    const path = kind === "shadercache" ? entry.shadercache_path : entry.compatdata_path;
    const bytes = kind === "shadercache" ? entry.shadercache_bytes : entry.compatdata_bytes;
    if (!path) return;

    const kindLabel = kind === "shadercache" ? "着色器缓存 (shadercache)" : "Proton 前缀 (compatdata)";
    const warnNote =
      kind === "compatdata" && entry.installed
        ? "注意：该游戏当前处于已安装状态，清理 Proton 前缀可能删除未使用 Steam 云同步的本地存档！"
        : kind === "compatdata"
          ? "该游戏已卸载，此目录为孤立 Proton 前缀残留，删除后可安全回收空间并写入审计日志。"
          : "清理着色器缓存不会影响游戏存档，下次启动游戏时 Steam 会自动重建。";

    confirmTarget = {
      title: `清理「${entry.game_name}」的 ${kindLabel}`,
      detail: `${warnNote}\n路径：${path}`,
      bytes,
      run: async () => {
        busyKey = `${entry.appid}:${kind}`;
        try {
          const res = await cleanSteamEntry(path, kind, entry.game_name);
          toast.ok(`已清理 ${entry.game_name}，释放 ${formatBytes(res.freed_bytes)}`);
          await runScan();
        } catch (e) {
          toast.error(`清理被拒绝或失败：${String(e)}`);
        } finally {
          busyKey = null;
        }
      },
    };
  }

  function requestCleanCache(item: SystemCacheItem) {
    confirmTarget = {
      title: `清空「${item.label}」`,
      detail: `${item.description}\n路径：${item.path}`,
      bytes: item.size_bytes,
      run: async () => {
        busyKey = item.id;
        try {
          const res = await cleanUserCacheEntry(item.path, item.label);
          toast.ok(`已清空 ${item.label}，释放 ${formatBytes(res.freed_bytes)}`);
          await runScan();
        } catch (e) {
          toast.error(`清理失败：${String(e)}`);
        } finally {
          busyKey = null;
        }
      },
    };
  }

  async function executeConfirm() {
    if (!confirmTarget) return;
    const fn = confirmTarget.run;
    confirmTarget = null;
    await fn();
  }
</script>

<div class="space-y-4">
  <!-- Header -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-lg font-semibold tracking-tight text-ink">存储分析与 Steam 专项清理</h1>
      <p class="text-xs text-ink-muted">
        解析内置盘与 microSD 多库 <code class="font-mono">libraryfolders.vdf</code>，自动识别已卸载游戏的孤立 Proton 前缀
      </p>
    </div>
    <button
      type="button"
      class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
      onclick={runScan}
      disabled={loading}
    >
      <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
      重新扫描
    </button>
  </div>

  <!-- 4 Summary Tiles -->
  <div class="grid grid-cols-2 gap-3.5 xl:grid-cols-4">
    <div class="ld-glass-card p-3.5">
      <div class="text-[11px] font-medium text-ink-muted">已发现 Steam 游戏库</div>
      <div class="mt-1.5 flex items-baseline justify-between">
        <span class="text-xl font-semibold tabular-nums text-ink">
          {data ? data.steam_scan.libraries.length : "—"} 个
        </span>
        <span class="text-[11px] text-ink-subtle">
          {data
            ? `${data.steam_scan.libraries.filter((l) => l.is_removable).length} 个外置/SD`
            : ""}
        </span>
      </div>
    </div>

    <div class="ld-glass-card p-3.5">
      <div class="text-[11px] font-medium text-ink-muted">着色器缓存 (shadercache)</div>
      <div class="mt-1.5 text-xl font-semibold tabular-nums text-ink">
        {data ? formatBytes(data.steam_scan.total_shadercache_bytes) : "—"}
      </div>
    </div>

    <div class="ld-glass-card p-3.5">
      <div class="text-[11px] font-medium text-ink-muted">Proton 前缀总计 (compatdata)</div>
      <div class="mt-1.5 text-xl font-semibold tabular-nums text-ink">
        {data ? formatBytes(data.steam_scan.total_compatdata_bytes) : "—"}
      </div>
    </div>

    <div class="ld-glass-card p-3.5 border-amber-500/30">
      <div class="flex items-center justify-between">
        <span class="text-[11px] font-medium text-warn">孤立 Proton 前缀（可安全回收）</span>
        <AlertTriangle class="h-3.5 w-3.5 text-warn" />
      </div>
      <div class="mt-1.5 flex items-baseline justify-between">
        <span class="text-xl font-semibold tabular-nums text-warn">
          {data ? formatBytes(data.steam_scan.orphaned_compatdata_bytes) : "—"}
        </span>
        <span class="text-[11px] text-ink-muted tabular-nums">
          {data ? `${data.steam_scan.orphaned_compatdata_count} 项残留` : ""}
        </span>
      </div>
    </div>
  </div>

  <!-- Sub-tab Segmented Bar -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="ld-seg inline-flex items-center gap-1">
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'steam' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "steam")}
      >
        Steam 缓存与前缀 ({data?.steam_scan.entries.length ?? 0})
      </button>
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'cache' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "cache")}
      >
        系统与 Flatpak 缓存 ({data?.steam_scan.cache_items.length ?? 0})
      </button>
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'disks' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "disks")}
      >
        磁盘与块设备 ({data?.block_devices.length ?? 0})
      </button>
    </div>

    {#if subTab === "steam"}
      <div class="flex flex-wrap items-center gap-2">
        <div class="ld-seg inline-flex items-center gap-1">
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {filterMode === 'all' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (filterMode = "all")}
          >
            全部
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {filterMode === 'orphan' ? 'ld-seg-active text-warn' : 'text-ink-muted'}"
            onclick={() => (filterMode = "orphan")}
          >
            仅孤立前缀
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {filterMode === 'installed' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (filterMode = "installed")}
          >
            已安装
          </button>
        </div>

        <div class="relative">
          <Search class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
          <input
            type="text"
            bind:value={searchQuery}
            placeholder="搜索游戏名或 AppID..."
            class="w-48 rounded-xl border border-border bg-panel-alt pl-8 pr-3 py-1.5 text-xs text-ink outline-none focus:border-accent"
          />
        </div>
      </div>
    {/if}
  </div>

  <!-- Sub-tab 1: Steam Entries -->
  {#if subTab === "steam"}
    <section class="ld-glass-card overflow-hidden">
      {#if loading}
        <div class="p-8 text-center text-xs text-ink-muted">正在遍历 Steam 游戏库并计算缓存体积...</div>
      {:else if filteredEntries.length === 0}
        <div class="p-8 text-center text-xs text-ink-subtle">
          当前筛选条件下无 Steam 缓存/前缀记录。
        </div>
      {:else}
        <div class="divide-y divide-border">
          {#each filteredEntries as entry (`${entry.library_path}:${entry.appid}`)}
            <div class="flex flex-wrap items-center justify-between gap-3 px-4 py-3 hover:bg-panel-alt/60 transition-colors">
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <Gamepad2 class="h-4 w-4 shrink-0 {entry.is_orphaned_compatdata ? 'text-warn' : 'text-accent'}" />
                  <span class="text-xs font-semibold text-ink truncate">{entry.game_name}</span>
                  <span class="font-mono text-[10px] text-ink-subtle">#{entry.appid}</span>

                  {#if entry.is_orphaned_compatdata}
                    <span class="rounded-md bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                      已卸载 · 孤立前缀
                    </span>
                  {:else if entry.protected_runtime}
                    <span class="inline-flex items-center gap-1 rounded-md bg-panel-alt px-1.5 py-0.5 text-[10px] text-ink-muted">
                      <Lock class="h-2.5 w-2.5" />
                      运行时受保护
                    </span>
                  {:else if entry.installed}
                    <span class="rounded-md bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                      已安装
                    </span>
                  {/if}

                  <span class="rounded-md bg-panel-alt px-1.5 py-0.5 text-[10px] font-mono text-ink-subtle">
                    {entry.is_removable_lib ? "microSD" : "内置 SSD"}
                  </span>
                </div>

                <div class="mt-1 flex flex-wrap items-center gap-4 text-[11px] text-ink-muted tabular-nums">
                  <span>着色器：<strong class="text-ink">{formatBytes(entry.shadercache_bytes)}</strong></span>
                  <span>Proton 前缀：<strong class="text-ink">{formatBytes(entry.compatdata_bytes)}</strong></span>
                  <span class="font-mono text-[10px] text-ink-subtle truncate max-w-[320px]">{entry.library_path}</span>
                </div>
              </div>

              <div class="flex items-center gap-2 shrink-0">
                {#if entry.shadercache_path && entry.shadercache_bytes > 0}
                  <button
                    type="button"
                    disabled={entry.protected_runtime || busyKey === `${entry.appid}:shadercache`}
                    onclick={() => requestCleanSteam(entry, "shadercache")}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-40"
                  >
                    <Sparkles class="h-3 w-3 text-accent" />
                    清着色器
                  </button>
                {/if}
                {#if entry.compatdata_path && entry.compatdata_bytes > 0}
                  <button
                    type="button"
                    disabled={entry.protected_runtime || busyKey === `${entry.appid}:compatdata`}
                    onclick={() => requestCleanSteam(entry, "compatdata")}
                    class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-40 {entry.is_orphaned_compatdata ? 'bg-amber-500/20 text-warn border border-amber-500/35 hover:bg-amber-500/30' : 'ld-btn-ghost text-danger'}"
                  >
                    <Trash2 class="h-3 w-3" />
                    {entry.is_orphaned_compatdata ? "清理孤立前缀" : "清前缀"}
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <!-- Sub-tab 2: System & Flatpak Caches -->
  {#if subTab === "cache"}
    <section class="ld-glass-card p-4 space-y-3">
      <div class="flex items-center justify-between">
        <div>
          <h2 class="text-sm font-semibold text-ink">白名单用户缓存与 Flatpak 缓存</h2>
          <p class="text-[11px] text-ink-muted">
            仅扫描允许清空的 <code class="font-mono">~/.cache/*</code> 与 <code class="font-mono">~/.var/app/*/cache</code> 目录，绝不越界删除配置与个人数据
          </p>
        </div>
        <span class="font-mono text-xs font-semibold text-ink tabular-nums">
          可清理合计：{formatBytes(data?.steam_scan.total_user_cache_bytes ?? 0)}
        </span>
      </div>

      {#if !data || data.steam_scan.cache_items.length === 0}
        <div class="ld-sub-tile p-6 text-center text-xs text-ink-subtle">当前白名单缓存目录均已干净。</div>
      {:else}
        <div class="space-y-2.5">
          {#each data.steam_scan.cache_items as item (item.id)}
            <div class="ld-sub-tile px-3.5 py-3 flex flex-wrap items-center justify-between gap-3">
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-2">
                  <FolderArchive class="h-4 w-4 text-accent shrink-0" />
                  <span class="text-xs font-semibold text-ink">{item.label}</span>
                  <span class="rounded px-1.5 py-0.5 text-[10px] font-mono bg-panel-alt text-ink-subtle">
                    {item.category === "flatpak_cache" ? "Flatpak" : "~/.cache"}
                  </span>
                </div>
                <p class="mt-0.5 text-[11px] text-ink-muted">{item.description}</p>
                <div class="mt-0.5 font-mono text-[10px] text-ink-subtle truncate">{item.path}</div>
              </div>
              <div class="flex items-center gap-3 shrink-0">
                <span class="font-mono text-xs font-semibold tabular-nums text-ink">
                  {formatBytes(item.size_bytes)}
                </span>
                <button
                  type="button"
                  disabled={busyKey === item.id}
                  onclick={() => requestCleanCache(item)}
                  class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-danger cursor-pointer disabled:opacity-40"
                >
                  <Trash2 class="h-3 w-3" />
                  清空
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <!-- Sub-tab 3: Disks & Block Devices -->
  {#if subTab === "disks"}
    <div class="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
      <section class="ld-glass-card p-4 space-y-3">
        <h2 class="text-sm font-semibold text-ink">挂载点空间明细</h2>
        <div class="space-y-2.5">
          {#each data?.mounts ?? [] as m}
            <div class="ld-sub-tile p-3">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <HardDrive class="h-4 w-4 text-accent shrink-0" />
                  <span class="text-xs font-semibold text-ink truncate">{m.label}</span>
                  {#if m.read_only}
                    <span class="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-mono text-warn">RO</span>
                  {/if}
                </div>
                <span class="font-mono text-xs tabular-nums text-ink">{m.usage_pct.toFixed(1)}%</span>
              </div>
              <div class="mt-1 flex items-center justify-between font-mono text-[10px] text-ink-subtle">
                <span>{m.device} → {m.mount_point} ({m.fs_type})</span>
                <span>{formatBytes(m.used_bytes)} / {formatBytes(m.total_bytes)}</span>
              </div>
              <div class="mt-2 h-1.5 w-full overflow-hidden rounded-full" style="background: var(--bg-track)">
                <div
                  class="h-full rounded-full"
                  style="width: {clampPct(m.usage_pct)}%; background: var(--accent-main);"
                ></div>
              </div>
            </div>
          {/each}
        </div>
      </section>

      <section class="ld-glass-card p-4 space-y-3">
        <h2 class="text-sm font-semibold text-ink">物理存储设备 (<code class="font-mono text-xs">lsblk</code>)</h2>
        <div class="space-y-2.5">
          {#each data?.block_devices ?? [] as dev}
            <div class="ld-sub-tile p-3 space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <Database class="h-4 w-4 text-ok shrink-0" />
                  <span class="text-xs font-semibold text-ink truncate">{dev.model}</span>
                </div>
                <span class="font-mono text-xs font-semibold tabular-nums text-ink">
                  {formatBytes(dev.size_bytes)}
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-2 text-[11px] text-ink-muted">
                <span class="font-mono">/dev/{dev.name}</span>
                <span class="rounded bg-panel-alt px-1.5 py-0.5 text-[10px] font-mono uppercase">{dev.media_kind}</span>
                {#if dev.removable}
                  <span class="rounded bg-accent-soft px-1.5 py-0.5 text-[10px] text-accent">可移除</span>
                {/if}
                {#if dev.mount_points.length > 0}
                  <span class="font-mono text-[10px] text-ink-subtle">
                    挂载：{dev.mount_points.join(", ")}
                  </span>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      </section>
    </div>
  {/if}
</div>

<!-- Safe Cleanup Confirmation Modal -->
{#if confirmTarget}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-sm">
    <div class="ld-glass-card w-full max-w-md p-5 space-y-4">
      <div class="flex items-start gap-3">
        <div class="rounded-xl bg-amber-500/15 p-2 text-warn shrink-0">
          <ShieldAlert class="h-5 w-5" />
        </div>
        <div class="min-w-0">
          <h3 class="text-sm font-semibold text-ink">{confirmTarget.title}</h3>
          <p class="mt-1 text-xs text-ink-muted whitespace-pre-line break-all">
            {confirmTarget.detail}
          </p>
          <div class="mt-2.5 inline-flex items-center gap-1.5 rounded-lg bg-panel-alt px-2.5 py-1 font-mono text-xs text-ink">
            预计释放：<strong>{formatBytes(confirmTarget.bytes)}</strong>
          </div>
        </div>
      </div>

      <div class="flex items-center justify-end gap-2">
        <button
          type="button"
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          onclick={() => (confirmTarget = null)}
        >
          取消
        </button>
        <button
          type="button"
          class="rounded-xl bg-danger px-4 py-1.5 text-xs font-medium text-white shadow hover:brightness-110 cursor-pointer"
          onclick={executeConfirm}
        >
          确认安全清理
        </button>
      </div>
    </div>
  </div>
{/if}
