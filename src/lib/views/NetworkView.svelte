<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    Activity,
    Gauge,
    Globe,
    Network,
    Play,
    Radio,
    RefreshCw,
    Route,
    Shield,
    Square,
    Wifi,
  } from "lucide-svelte";
  import {
    getNetworkSnapshot,
    pingOnce,
    probeDualIp,
    speedtestHttps,
    ttlTraceroute,
  } from "../api";
  import { formatBytes } from "../format";
  import { toast } from "../toast.svelte";
  import type {
    DualIpReport,
    NetworkSnapshot,
    PingSample,
    SpeedtestResult,
    TraceHop,
  } from "../types";

  let { defaultPingTarget = "1.1.1.1", defaultSpeedNode = "cloudflare" }: {
    defaultPingTarget?: string;
    defaultSpeedNode?: string;
  } = $props();

  let dualIp = $state<DualIpReport | null>(null);
  let snapshot = $state<NetworkSnapshot | null>(null);
  let ipLoading = $state(false);
  let snapLoading = $state(false);

  // Ping & TTL Traceroute state
  let pingTarget = $state("1.1.1.1");
  let pingRunning = $state(false);
  let pingSeq = $state(0);
  let pingSamples = $state<PingSample[]>([]);
  let pingTimer: ReturnType<typeof setInterval> | null = null;
  let pingInFlight = false;
  let pingRunToken = 0;

  let traceRunning = $state(false);
  let traceHops = $state<TraceHop[]>([]);

  // HTTPS Speedtest state
  let speedNode = $state("cloudflare");
  let speedRunning = $state(false);
  let speedResult = $state<SpeedtestResult | null>(null);

  async function refreshIp() {
    ipLoading = true;
    try {
      dualIp = await probeDualIp();
    } catch (e) {
      toast.error(`双通道公网 IP 探测失败：${String(e)}`);
    } finally {
      ipLoading = false;
    }
  }

  async function refreshSnapshot() {
    snapLoading = true;
    try {
      snapshot = await getNetworkSnapshot();
    } catch (e) {
      toast.error(`读取网卡与端口信息失败：${String(e)}`);
    } finally {
      snapLoading = false;
    }
  }

  async function runOnePing(token = pingRunToken) {
    if (!pingRunning || token !== pingRunToken || pingInFlight) return;
    const target = pingTarget.trim();
    if (!target) return;
    pingInFlight = true;
    const nextSeq = pingSeq + 1;
    pingSeq = nextSeq;
    try {
      const sample = await pingOnce(target, nextSeq);
      if (!pingRunning || token !== pingRunToken) return;
      pingSamples = [...pingSamples.slice(-29), sample];
    } catch (e) {
      if (!pingRunning || token !== pingRunToken) return;
      stopPing();
      toast.error(`Ping 失败：${String(e)}`);
    } finally {
      if (token === pingRunToken) {
        pingInFlight = false;
      }
    }
  }

  function startPing() {
    if (pingRunning) return;
    if (pingTimer) {
      clearInterval(pingTimer);
      pingTimer = null;
    }
    const token = ++pingRunToken;
    pingInFlight = false;
    pingSamples = [];
    pingSeq = 0;
    pingRunning = true;
    runOnePing(token);
    pingTimer = setInterval(() => runOnePing(token), 1000);
  }

  function stopPing() {
    pingRunning = false;
    pingRunToken += 1;
    pingInFlight = false;
    if (pingTimer) {
      clearInterval(pingTimer);
      pingTimer = null;
    }
  }

  async function handleTraceroute() {
    if (traceRunning) return;
    const target = pingTarget.trim();
    if (!target) return;
    traceRunning = true;
    traceHops = [];
    try {
      traceHops = await ttlTraceroute(target, 14);
      toast.ok(`已完成到 ${target} 的免 root TTL 路由追踪（${traceHops.length} 跳）`);
    } catch (e) {
      toast.error(`TTL 路由追踪失败：${String(e)}`);
    } finally {
      traceRunning = false;
    }
  }

  async function handleSpeedtest() {
    if (speedRunning) return;
    speedRunning = true;
    try {
      speedResult = await speedtestHttps(speedNode);
      toast.ok(`测速完成：${speedResult.mbps.toFixed(1)} Mbps（零写盘）`);
    } catch (e) {
      toast.error(`HTTPS 测速失败：${String(e)}`);
    } finally {
      speedRunning = false;
    }
  }

  onMount(() => {
    pingTarget = defaultPingTarget || "1.1.1.1";
    speedNode = defaultSpeedNode || "cloudflare";
    refreshIp();
    refreshSnapshot();
  });

  onDestroy(() => {
    stopPing();
  });

  // Ping summary stats
  let pingStats = $derived.by(() => {
    const valid = pingSamples.filter((s) => s.ok && s.rtt_ms != null).map((s) => s.rtt_ms as number);
    const total = pingSamples.length;
    const lost = total - valid.length;
    const lossPct = total > 0 ? (lost / total) * 100 : 0;
    if (valid.length === 0) {
      return { latest: null, min: null, avg: null, max: null, jitter: null, lossPct };
    }
    const min = Math.min(...valid);
    const max = Math.max(...valid);
    const avg = valid.reduce((a, b) => a + b, 0) / valid.length;
    let jitterSum = 0;
    for (let i = 1; i < valid.length; i++) {
      jitterSum += Math.abs(valid[i] - valid[i - 1]);
    }
    const jitter = valid.length > 1 ? jitterSum / (valid.length - 1) : 0;
    return { latest: valid[valid.length - 1], min, avg, max, jitter, lossPct };
  });

  // SVG path geometry for Ping jitter chart (viewBox 420x110)
  let chartGeometry = $derived.by(() => {
    const validVals = pingSamples.map((s) => (s.ok && s.rtt_ms != null ? s.rtt_ms : null));
    const nums = validVals.filter((v): v is number => v != null);
    const maxVal = Math.max(20, ...(nums.length ? nums : [50])) * 1.15;
    const w = 420;
    const h = 104;
    const padX = 8;
    const padY = 10;
    const n = Math.max(2, validVals.length);

    const pts: { x: number; y: number; ok: boolean; rtt: number | null }[] = [];
    validVals.forEach((v, idx) => {
      const x = padX + (idx / (n - 1)) * (w - padX * 2);
      const y = v != null ? h - padY - (v / maxVal) * (h - padY * 2) : h - padY;
      pts.push({ x, y, ok: v != null, rtt: v });
    });

    const linePath = pts
      .filter((p) => p.ok)
      .map((p, idx) => `${idx === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
      .join(" ");

    const okPts = pts.filter((p) => p.ok);
    const areaPath =
      okPts.length >= 2
        ? `${linePath} L${okPts[okPts.length - 1].x.toFixed(1)},${(h - padY).toFixed(1)} L${okPts[0].x.toFixed(1)},${(h - padY).toFixed(1)} Z`
        : "";

    return { pts, linePath, areaPath, maxVal };
  });
</script>

<div class="space-y-5">
  <!-- Header -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="ld-page-title">网络与双通道分流诊断</h1>
      <p class="text-xs text-ink-muted">
        国内直连（<code class="font-mono">--noproxy '*'</code>）与海外代理严格分通道隔离、零跨区回退，搭配免 root 路由抖动与零写盘测速
      </p>
    </div>
    <button
      type="button"
      class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
      onclick={() => {
        refreshIp();
        refreshSnapshot();
      }}
      disabled={ipLoading || snapLoading}
    >
      <RefreshCw class="h-3.5 w-3.5 {ipLoading || snapLoading ? 'animate-spin' : ''}" />
      重新探测
    </button>
  </div>

  <!-- Split-routing / Overlay status strip (Crisp single-row layout) -->
  <div class="ld-sub-tile px-4 py-2.5 flex flex-wrap items-center justify-between gap-2">
    <div class="flex items-center gap-2 text-xs min-w-0">
      <Shield class="h-4 w-4 shrink-0 {dualIp?.overlay.split_active ? 'text-ok' : 'text-ink-subtle'}" />
      <span class="font-semibold text-ink truncate">
        {dualIp?.overlay.summary ?? snapshot?.overlay.summary ?? "正在检测 TUN / 代理分流状态..."}
      </span>
      {#if dualIp?.is_split_routed}
        <span class="ld-pill bg-emerald-500/15 text-ok shrink-0">
          已分流
        </span>
      {/if}
    </div>
    <div class="flex items-center gap-1.5 shrink-0">
      {#each (dualIp?.overlay.tunnel_interfaces ?? []).slice(0, 2) as iface}
        <span class="rounded-md bg-accent-soft px-2 py-0.5 font-mono text-xs text-accent whitespace-nowrap">
          {iface}
        </span>
      {/each}
      {#each (dualIp?.overlay.proxy_processes ?? []).slice(0, 2) as proc}
        <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted whitespace-nowrap">
          {proc}
        </span>
      {/each}
    </div>
  </div>

  <!-- Row 1: Dual-Channel Isolated Public IP Cards (Symmetric Single-Line Headers) -->
  <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
    <!-- CN Direct -->
    <section class="ld-glass-card p-4 space-y-2.5">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <Radio class="h-4 w-4 text-ok shrink-0" />
          <h2 class="text-sm font-semibold text-ink whitespace-nowrap">国内直连出口</h2>
        </div>
        <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted whitespace-nowrap shrink-0">
          直连 · 仅国内源
        </span>
      </div>

      {#if ipLoading && !dualIp}
        <div class="text-xs text-ink-subtle py-3">正在探测国内直连 HTTPS-443 出口...</div>
      {:else if dualIp?.cn_direct.ok}
        <div class="flex items-baseline justify-between gap-2">
          <span class="font-mono text-xl font-semibold tracking-tight text-ink tabular-nums">
            {dualIp.cn_direct.ip}
          </span>
          <span class="font-mono text-xs text-ok tabular-nums">{dualIp.cn_direct.latency_ms} ms</span>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-ink-muted">
          <span>
            {[dualIp.cn_direct.country, dualIp.cn_direct.region, dualIp.cn_direct.city]
              .filter(Boolean)
              .join(" · ") || "未知归属地"}
            {#if dualIp.cn_direct.isp}
              · {dualIp.cn_direct.isp}
            {/if}
          </span>
          <span class="font-mono text-xs text-ink-subtle">源：{dualIp.cn_direct.provider}</span>
        </div>
      {:else}
        <div class="ld-sub-tile p-3 text-xs text-danger">
          探测失败（严禁跨区回退）：{dualIp?.cn_direct.error ?? "无响应"}
        </div>
      {/if}
    </section>

    <!-- Global / Proxy -->
    <section class="ld-glass-card p-4 space-y-2.5">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <Globe class="h-4 w-4 text-accent shrink-0" />
          <h2 class="text-sm font-semibold text-ink whitespace-nowrap">海外 / 代理出口</h2>
        </div>
        <span class="rounded-md bg-panel-alt border border-border px-2 py-0.5 font-mono text-xs text-ink-muted whitespace-nowrap shrink-0">
          TUN · 仅海外源
        </span>
      </div>

      {#if ipLoading && !dualIp}
        <div class="text-xs text-ink-subtle py-3">正在探测海外 / 代理 HTTPS-443 出口...</div>
      {:else if dualIp?.global_proxy.ok}
        <div class="flex items-baseline justify-between gap-2">
          <span class="font-mono text-xl font-semibold tracking-tight text-ink tabular-nums">
            {dualIp.global_proxy.ip}
          </span>
          <span class="font-mono text-xs text-accent tabular-nums">{dualIp.global_proxy.latency_ms} ms</span>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-ink-muted">
          <span>
            {[dualIp.global_proxy.country, dualIp.global_proxy.region, dualIp.global_proxy.city]
              .filter(Boolean)
              .join(" · ") || "Unknown"}
            {#if dualIp.global_proxy.isp}
              · {dualIp.global_proxy.isp}
            {/if}
          </span>
          <span class="font-mono text-xs text-ink-subtle">源：{dualIp.global_proxy.provider}</span>
        </div>
      {:else}
        <div class="ld-sub-tile p-3 text-xs text-warn">
          探测失败（严禁回退国内源）：{dualIp?.global_proxy.error ?? "无响应"}
        </div>
      {/if}
    </section>
  </div>

  <!-- Row 2: Ping / TTL Jitter + Zero-Disk HTTPS Speedtest -->
  <div class="grid grid-cols-1 gap-3.5 lg:grid-cols-12">
    <!-- Continuous Ping + TTL Traceroute -->
    <section class="ld-glass-card p-4 lg:col-span-7 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Activity class="h-4 w-4 text-accent" />
          <h2 class="text-sm font-semibold text-ink">连续 Ping 抖动与免 root TTL 追踪</h2>
        </div>
        <div class="flex items-center gap-1">
          {#each ["1.1.1.1", "223.5.5.5", "github.com"] as preset}
            <button
              type="button"
              class="rounded-md px-2 py-0.5 font-mono text-xs cursor-pointer transition-colors {pingTarget === preset ? 'bg-accent-soft text-accent' : 'bg-panel-alt text-ink-subtle hover:text-ink'}"
              onclick={() => (pingTarget = preset)}
            >
              {preset}
            </button>
          {/each}
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <input
          type="text"
          bind:value={pingTarget}
          placeholder="输入域名或 IPv4（例如 1.1.1.1）"
          class="min-w-[170px] flex-1 rounded-xl border border-border bg-panel-alt px-3 py-1.5 font-mono text-xs text-ink outline-none focus:border-accent"
        />
        {#if pingRunning}
          <button
            type="button"
            class="rounded-xl bg-danger px-3 py-1.5 text-xs font-medium text-white inline-flex items-center gap-1.5 cursor-pointer"
            onclick={stopPing}
          >
            <Square class="h-3 w-3" />
            停止 Ping
          </button>
        {:else}
          <button
            type="button"
            class="ld-btn-pri rounded-xl px-3 py-1.5 text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer"
            onclick={startPing}
          >
            <Play class="h-3 w-3" />
            开始连续 Ping
          </button>
        {/if}
        <button
          type="button"
          disabled={traceRunning}
          class="ld-btn-ghost rounded-xl px-3 py-1.5 text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer disabled:opacity-50"
          onclick={handleTraceroute}
        >
          <Route class="h-3.5 w-3.5 text-accent" />
          {traceRunning ? "追踪中..." : "TTL 逐跳"}
        </button>
      </div>

      <!-- SVG Latency Jitter Chart -->
      <div class="ld-sub-tile p-3 space-y-2">
        <div class="flex flex-wrap items-center justify-between gap-2 font-mono text-xs tabular-nums">
          <span class="text-ink-muted">
            最新 <strong class="text-ink">{pingStats.latest != null ? `${pingStats.latest.toFixed(1)} ms` : "—"}</strong>
          </span>
          <span class="text-ink-muted">
            均/最小/最大 <strong class="text-ink">{pingStats.avg != null ? `${pingStats.avg.toFixed(1)} / ${pingStats.min?.toFixed(1)} / ${pingStats.max?.toFixed(1)} ms` : "—"}</strong>
          </span>
          <span class="text-ink-muted">
            抖动 <strong class="text-accent">{pingStats.jitter != null ? `${pingStats.jitter.toFixed(1)} ms` : "—"}</strong>
            · 丢包 <strong class="{pingStats.lossPct > 0 ? 'text-danger' : 'text-ok'}">{pingStats.lossPct.toFixed(0)}%</strong>
          </span>
        </div>

        <svg viewBox="0 0 420 104" class="h-24 w-full overflow-visible">
          <defs>
            <linearGradient id="pingAreaGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color="var(--accent-main)" stop-opacity="0.34" />
              <stop offset="100%" stop-color="var(--accent-main)" stop-opacity="0.02" />
            </linearGradient>
          </defs>
          <line x1="8" y1="94" x2="412" y2="94" stroke="var(--line-border)" stroke-width="1" />
          <line x1="8" y1="52" x2="412" y2="52" stroke="var(--line-border)" stroke-dasharray="3 3" stroke-width="1" />
          {#if chartGeometry.areaPath}
            <path d={chartGeometry.areaPath} fill="url(#pingAreaGrad)" />
          {/if}
          {#if chartGeometry.linePath}
            <path
              d={chartGeometry.linePath}
              fill="none"
              stroke="var(--accent-main)"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          {/if}
          {#each chartGeometry.pts as p}
            <circle
              cx={p.x}
              cy={p.y}
              r={p.ok ? 2.5 : 3}
              fill={p.ok ? "var(--accent-main)" : "var(--status-danger)"}
            />
          {/each}
          {#if pingSamples.length === 0}
            <text x="210" y="56" text-anchor="middle" fill="var(--text-subtle)" font-size="11">
              点击「开始连续 Ping」绘制实时延迟抖动曲线
            </text>
          {/if}
        </svg>
      </div>

      <!-- TTL Hops List -->
      {#if traceHops.length > 0}
        <div class="ld-sub-tile p-2.5 max-h-36 overflow-y-auto space-y-1">
          {#each traceHops as hop}
            <div class="flex items-center justify-between font-mono text-xs px-1.5 py-0.5 rounded hover:bg-panel-alt/50">
              <div class="flex items-center gap-2.5">
                <span class="w-7 text-ink-subtle">#{hop.ttl}</span>
                <span class="{hop.timeout ? 'text-ink-subtle' : hop.reached ? 'text-ok font-semibold' : 'text-ink'}">
                  {hop.timeout ? "* (请求超时)" : hop.ip ?? "—"}
                </span>
                {#if hop.reached}
                  <span class="rounded bg-emerald-500/15 px-1.5 py-0.2 text-xs text-ok">目标可达</span>
                {/if}
              </div>
              <span class="text-ink-muted tabular-nums">
                {hop.rtt_ms != null ? `${hop.rtt_ms.toFixed(1)} ms` : "—"}
              </span>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <!-- Multi-stream Zero-Disk HTTPS Speedtest -->
    <section class="ld-glass-card p-4 lg:col-span-5 flex flex-col justify-between gap-3">
      <div class="space-y-3">
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Gauge class="h-4 w-4 text-ok" />
            <h2 class="text-sm font-semibold text-ink">零落盘多流 HTTPS 测速</h2>
          </div>
          <span class="rounded-md bg-panel-alt px-2 py-0.5 font-mono text-xs text-ink-subtle">
            -o /dev/null
          </span>
        </div>

        <div class="flex items-center gap-2">
          <select
            bind:value={speedNode}
            aria-label="选择测速节点"
            class="flex-1 rounded-xl border border-border bg-panel-alt px-3 py-1.5 text-xs text-ink outline-none focus:border-accent"
          >
            <option value="cloudflare">Cloudflare (40 MB 并发)</option>
            <option value="cloudflare_lite">Cloudflare Lite (16 MB)</option>
          </select>
          <button
            type="button"
            disabled={speedRunning}
            onclick={handleSpeedtest}
            class="ld-btn-pri rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer shrink-0 disabled:opacity-60"
          >
            {speedRunning ? "测速中..." : "一键测速"}
          </button>
        </div>

        <div class="ld-sub-tile p-4 text-center space-y-1.5">
          {#if speedResult}
            <div class="font-mono text-3xl font-bold tracking-tight text-ink tabular-nums">
              {speedResult.mbps.toFixed(1)}
              <span class="text-sm font-medium text-ink-muted">Mbps</span>
            </div>
            <div class="font-mono text-xs text-ok tabular-nums">
              ≈ {speedResult.mb_per_sec.toFixed(1)} MB/s · {formatBytes(speedResult.total_bytes)} / {(speedResult.elapsed_ms / 1000).toFixed(2)}s
            </div>
            <div class="pt-2 grid grid-cols-4 gap-1.5">
              {#each speedResult.stream_mbps as s, idx}
                <div class="rounded-lg bg-panel-alt px-2 py-1.5 text-center">
                  <div class="text-xs text-ink-subtle">流 {idx + 1}</div>
                  <div class="font-mono text-xs font-semibold text-ink tabular-nums">{s.toFixed(1)}</div>
                </div>
              {/each}
            </div>
          {:else}
            <div class="py-5 text-xs text-ink-subtle">
              4 路并发 HTTPS-443 内存丢弃测速，保护 Steam Deck SSD 与 microSD 写入寿命
            </div>
          {/if}
        </div>
      </div>

      <div class="text-xs text-ink-subtle">
        测速结果将自动记入 SQLite 审计日志，便于对比不同 Wi-Fi / 代理节点带宽。
      </div>
    </section>
  </div>

  <!-- Row 3: NIC / DNS & Listening Ports -->
  <div class="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
    <!-- Interfaces & DNS -->
    <section class="ld-glass-card p-4 space-y-3">
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2">
          <Wifi class="h-4 w-4 text-accent" />
          <h2 class="text-sm font-semibold text-ink">网卡与 DNS (<code class="font-mono text-xs">nmcli</code>)</h2>
        </div>
        {#if snapshot && snapshot.dns_servers.length > 0}
          <span class="font-mono text-xs text-ink-subtle">
            DNS: {snapshot.dns_servers.join(", ")}
          </span>
        {/if}
      </div>

      <div class="space-y-2">
        {#each snapshot?.interfaces ?? [] as iface}
          <div class="ld-sub-tile px-3 py-2.5 flex items-center justify-between gap-2">
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="font-mono text-xs font-semibold text-ink">{iface.name}</span>
                <span class="rounded bg-panel-alt px-1.5 py-0.5 text-xs font-mono text-ink-subtle">
                  {iface.kind}
                </span>
                {#if iface.is_tunnel}
                  <span class="rounded bg-accent-soft px-1.5 py-0.5 text-xs font-medium text-accent">TUN</span>
                {/if}
                {#if iface.connection}
                  <span class="text-xs text-ink-muted truncate">{iface.connection}</span>
                {/if}
              </div>
              <div class="mt-0.5 font-mono text-xs text-ink-subtle">
                {iface.ipv4 || "无 IPv4"} {iface.gateway ? `· GW ${iface.gateway}` : ""}
              </div>
            </div>
            <span class="rounded-md px-2 py-0.5 text-xs font-medium shrink-0 {iface.state === 'connected' ? 'bg-emerald-500/15 text-ok' : 'bg-panel-alt text-ink-subtle'}">
              {iface.state}
            </span>
          </div>
        {:else}
          <div class="ld-sub-tile p-4 text-center text-xs text-ink-subtle">未检测到活跃网卡</div>
        {/each}
      </div>
    </section>

    <!-- Listening Ports -->
    <section class="ld-glass-card p-4 space-y-3">
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2">
          <Network class="h-4 w-4 text-warn" />
          <h2 class="text-sm font-semibold text-ink">本机监听端口 (<code class="font-mono text-xs">ss -tulpnH</code>)</h2>
        </div>
        <span class="text-xs text-ink-subtle tabular-nums">
          {snapshot?.listening_ports.length ?? 0} 个端口
        </span>
      </div>

      <div class="max-h-56 overflow-y-auto space-y-1.5 pr-1">
        {#each snapshot?.listening_ports ?? [] as p, idx (`${p.proto}:${p.local_addr}:${p.port}:${p.pid ?? "nopid"}:${idx}`)}
          <div class="ld-sub-tile px-3 py-2 flex items-center justify-between gap-2 text-xs">
            <div class="flex items-center gap-2 min-w-0">
              <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-xs uppercase text-ink-muted">
                {p.proto}
              </span>
              <span class="font-mono font-semibold text-ink tabular-nums">:{p.port}</span>
              <span class="font-mono text-xs text-ink-subtle truncate">{p.local_addr}</span>
            </div>
            <div class="flex items-center gap-2 shrink-0">
              {#if p.process}
                <span class="font-mono text-xs text-ink-muted">
                  {p.process}{p.pid ? ` (${p.pid})` : ""}
                </span>
              {/if}
              <span class="rounded px-1.5 py-0.5 text-xs {p.is_loopback ? 'bg-panel-alt text-ink-subtle' : 'bg-amber-500/15 text-warn'}">
                {p.is_loopback ? "仅本机" : "局域网可见"}
              </span>
            </div>
          </div>
        {:else}
          <div class="ld-sub-tile p-4 text-center text-xs text-ink-subtle">暂无监听端口记录</div>
        {/each}
      </div>
    </section>
  </div>
</div>
