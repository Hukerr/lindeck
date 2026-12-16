<script lang="ts">
  import { onMount } from "svelte";
  import { CheckCircle2, Copy, FileClock, RefreshCw, Search, XCircle } from "lucide-svelte";
  import { getDbStats, listAuditLogs } from "../api";
  import { formatBytes, formatTimeShort } from "../format";
  import { toast } from "../toast.svelte";
  import type { AuditEntry, DbStats } from "../types";

  let logs = $state<AuditEntry[]>([]);
  let stats = $state<DbStats | null>(null);
  let category = $state("all");
  let query = $state("");
  let loading = $state(true);

  const CATEGORIES = [
    { id: "all", label: "全部" },
    { id: "update", label: "更新" },
    { id: "files", label: "文件" },
    { id: "steam", label: "Steam" },
    { id: "gamemode", label: "插件" },
    { id: "software", label: "软件" },
    { id: "ime", label: "输入法" },
    { id: "cache", label: "缓存" },
    { id: "system", label: "系统" },
    { id: "network", label: "网络" },
    { id: "settings", label: "设置" },
  ];

  function categoryTitle(cat: string): string {
    return CATEGORIES.find((c) => c.id === cat)?.label ?? cat;
  }

  async function loadAudit() {
    loading = true;
    try {
      const [rows, st] = await Promise.all([
        listAuditLogs(category === "all" ? undefined : category, 250),
        getDbStats(),
      ]);
      logs = rows;
      stats = st;
    } catch (e) {
      toast.error(`读取审计日志失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    loadAudit();
  });

  let filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return logs;
    return logs.filter(
      (l) =>
        l.target.toLowerCase().includes(q) ||
        l.action.toLowerCase().includes(q) ||
        l.detail.toLowerCase().includes(q),
    );
  });

  async function copyAuditJson() {
    try {
      await navigator.clipboard.writeText(JSON.stringify(filtered, null, 2));
      toast.ok(`已复制 ${filtered.length} 条审计记录 JSON`);
    } catch {
      toast.warn("当前环境不允许直接写入剪贴板");
    }
  }
</script>

<div class="space-y-5">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="ld-page-title">本地操作审计日志</h1>
      <p class="text-xs text-ink-muted">
        每一次清理、开关切换、测速与配置写入均落盘至本地 SQLite WAL，可随时追溯核对
      </p>
    </div>
    <div class="flex items-center gap-2">
      <button
        type="button"
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
        onclick={copyAuditJson}
      >
        <Copy class="h-3.5 w-3.5" />
        复制 JSON
      </button>
      <button
        type="button"
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
        onclick={loadAudit}
        disabled={loading}
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        刷新
      </button>
    </div>
  </div>

  <!-- Stats strip -->
  <div class="grid grid-cols-2 gap-3.5 sm:grid-cols-3">
    <div class="ld-glass-card p-3.5">
      <div class="text-xs text-ink-muted">累计审计记录</div>
      <div class="mt-1 text-xl font-semibold tabular-nums text-ink">{stats?.audit_count ?? logs.length} 条</div>
    </div>
    <div class="ld-glass-card p-3.5">
      <div class="text-xs text-ink-muted">累计安全释放空间</div>
      <div class="mt-1 text-xl font-semibold tabular-nums text-ok">
        {formatBytes(stats?.total_freed_bytes ?? 0)}
      </div>
    </div>
    <div class="ld-glass-card p-3.5 col-span-2 sm:col-span-1">
      <div class="text-xs text-ink-muted">数据库模式与大小</div>
      <div class="mt-1 font-mono text-sm font-semibold text-ink uppercase">
        SQLite {stats?.journal_mode ?? "WAL"} · {formatBytes(stats?.db_size_bytes ?? 0)}
      </div>
    </div>
  </div>

  <!-- Single-Row Filter & Search Bar -->
  <div class="flex flex-wrap items-center justify-between gap-2.5">
    <div class="ld-seg flex flex-wrap items-center gap-0.5">
      {#each CATEGORIES as c}
        <button
          type="button"
          class="rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer whitespace-nowrap {category === c.id ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
          onclick={() => {
            category = c.id;
            loadAudit();
          }}
        >
          {c.label}
        </button>
      {/each}
    </div>

    <div class="relative shrink-0">
      <Search class="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
      <input
        type="text"
        bind:value={query}
        placeholder="搜索目标或详情…"
        class="w-52 rounded-xl border border-border bg-panel-alt pl-9 pr-3 py-1.5 text-xs text-ink outline-none focus:border-accent"
      />
    </div>
  </div>

  <!-- Log Table -->
  <section class="ld-glass-card overflow-hidden">
    {#if loading}
      <div class="p-8 text-center text-xs text-ink-muted">正在加载本地 SQLite 审计记录...</div>
    {:else if filtered.length === 0}
      <div class="p-8 text-center text-xs text-ink-subtle flex flex-col items-center gap-2">
        <FileClock class="h-5 w-5 text-ink-subtle" />
        暂无匹配的审计记录
      </div>
    {:else}
      <div class="divide-y divide-border">
        {#each filtered as row (row.id)}
          <div class="px-4 py-3 flex flex-wrap items-start justify-between gap-3 hover:bg-panel-alt/50">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                {#if row.status === "ok"}
                  <CheckCircle2 class="h-3.5 w-3.5 text-ok shrink-0" />
                {:else}
                  <XCircle class="h-3.5 w-3.5 text-danger shrink-0" />
                {/if}
                <span class="rounded-md bg-accent-soft px-2 py-0.5 text-xs font-medium text-accent">
                  {categoryTitle(row.category)}
                </span>
                <span class="text-sm font-semibold text-ink truncate">{row.target}</span>
                <span class="font-mono text-xs text-ink-subtle">{row.action}</span>
              </div>
              <div class="font-mono text-xs text-ink-muted break-all">{row.detail}</div>
            </div>

            <div class="flex flex-col items-end gap-1 shrink-0">
              <span class="font-mono text-xs text-ink-subtle tabular-nums">
                {formatTimeShort(row.timestamp)}
              </span>
              {#if row.freed_bytes > 0}
                <span class="rounded-md bg-emerald-500/15 px-2 py-0.5 font-mono text-xs font-semibold text-ok tabular-nums">
                  +{formatBytes(row.freed_bytes)}
                </span>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>
