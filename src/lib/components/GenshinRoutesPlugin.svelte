<script lang="ts">
  import { onMount } from "svelte";
  import { ChevronDown, Compass, Download, RefreshCw } from "lucide-svelte";
  import {
    inspectGenshinRoutesPlugin,
    installGenshinRoutesPlugin,
    type GenshinRoutesStatus,
  } from "../games_api";

  let status = $state<GenshinRoutesStatus | null>(null);
  let showGuide = $state(false);
  let confirming = $state(false);
  let checking = $state(false);
  let installing = $state(false);
  let result = $state("");
  let error = $state("");
  let disabled = $derived(status?.installed_version != null && !status.enabled);
  let canInstall = $derived(status?.bundled && status.decky_ready && !status.safe_mode && !disabled);

  async function checkStatus() {
    if (checking || installing) return;
    checking = true;
    confirming = false;
    error = "";
    result = "";
    try {
      status = await inspectGenshinRoutesPlugin();
    } catch (e) {
      status = null;
      error = `检测 Decky 插件失败，${String(e)}`;
    } finally {
      checking = false;
    }
  }

  onMount(() => { void checkStatus(); });

  async function confirmInstall() {
    if (!confirming || !canInstall || installing || checking) return;
    installing = true;
    confirming = false;
    error = "";
    result = "";
    try {
      const installed = await installGenshinRoutesPlugin(true);
      result = installed.restarted_decky
        ? "助手已安装，Decky 已重启。请在游戏模式按「…」检查插件列表。"
        : "助手已安装，未确认 Decky 运行状态。请到「游戏模式与插件」检查服务。";
      showGuide = true;
      status = await inspectGenshinRoutesPlugin();
    } catch (e) {
      error = String(e);
    } finally {
      installing = false;
    }
  }
</script>

<section class="ld-sub-tile px-3.5 py-3 space-y-2.5 min-w-0" aria-label="原神跑图助手">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex items-center gap-2.5 flex-1 min-w-[220px]">
      <span class="h-9 w-9 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
        <Compass class="h-5 w-5" />
      </span>
      <div class="min-w-0 space-y-1">
        <div class="flex items-center gap-2 flex-wrap">
          <h3 class="text-sm font-semibold text-ink">原神跑图助手</h3>
          <span class="text-xs text-ink-muted">独立 Decky 插件</span>
          {#if status?.installed_version != null}
            <span class="text-xs {disabled ? 'text-warn' : 'text-ok'}">
              {disabled ? "已停用" : "已安装"} {status.installed_version}
            </span>
          {/if}
        </div>
        <p class="text-xs text-ink-muted">蒙德与璃月 · 9 条路线 · 46 个宝箱和神瞳 · 本地记录进度</p>
        <p class="text-xs text-ink-muted">可选实验功能「视觉导航」需手动开启，仅本次游戏有效。</p>
      </div>
    </div>
    <div class="flex items-center flex-wrap gap-2 text-xs">
      <button
        type="button"
        class="ld-btn-ghost inline-flex items-center gap-1 px-2.5 py-2 rounded-lg cursor-pointer"
        aria-expanded={showGuide}
        onclick={() => (showGuide = !showGuide)}
      >
        使用说明
        <ChevronDown class="h-3.5 w-3.5 transition-transform {showGuide ? 'rotate-180' : ''}" />
      </button>
      {#if canInstall}
        <button
          type="button"
          class="ld-btn-pri inline-flex items-center gap-1.5 px-3 py-2 rounded-lg font-medium cursor-pointer disabled:opacity-55"
          disabled={installing || checking || confirming}
          onclick={() => (confirming = true)}
        >
          {#if installing}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />正在安装…
          {:else}
            <Download class="h-3.5 w-3.5" />
            {status?.installed_version != null ? "重新安装" : "安装跑图助手"}
          {/if}
        </button>
      {:else}
        <button
          type="button"
          disabled={checking || installing}
          class="ld-btn-ghost inline-flex items-center gap-1.5 px-2.5 py-2 rounded-lg cursor-pointer disabled:opacity-55"
          onclick={checkStatus}
        >
          <RefreshCw class="h-3.5 w-3.5 {checking ? 'animate-spin' : ''}" />
          {checking ? "检测中…" : "重新检测"}
        </button>
      {/if}
    </div>
  </div>

  {#if status && !canInstall}
    <div class="text-xs text-ink-muted leading-relaxed">
      {#if !status.decky_ready}
        请先到「游戏模式与插件 → 找回小插头」安装或修复 Decky Loader。
      {:else if status.safe_mode}
        正处于安全模式，请在「游戏模式与插件」中退出安全模式后再安装。
      {:else if disabled}
        请在「游戏模式与插件 → 已装管理」中重新启用跑图助手。
      {/if}
      {#if !status.bundled && status.installed_version == null}
        此版本未内置插件包。可在「游戏模式与插件 → 导入本地 .zip」选择
        <code class="font-mono break-all">LinDeckGenshinRoutes-0.2.0.zip</code>。
      {/if}
    </div>
  {/if}

  {#if confirming}
    <div class="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-amber-500/35 bg-amber-500/10 p-3 text-xs">
      <p class="flex-1 min-w-[200px] leading-relaxed text-ink">
        将安装跑图助手 0.2.0 并<strong>重启 Decky</strong>，其他插件会短暂中断。保留已有设置，可能需要管理员授权。
      </p>
      <div class="flex items-center gap-2">
        <button type="button" class="ld-btn-ghost rounded-lg px-3 py-2 cursor-pointer" onclick={() => (confirming = false)}>取消</button>
        <button type="button" class="ld-btn-pri rounded-lg px-3 py-2 cursor-pointer" onclick={confirmInstall}>确认安装并重启 Decky</button>
      </div>
    </div>
  {/if}
  {#if result}<p role="status" class="text-xs text-ink-body">{result}</p>{/if}
  {#if error}<p role="alert" class="text-xs text-danger break-words">{error}</p>{/if}

  {#if showGuide}
    <ol class="border-t border-border pt-2.5 pl-4 list-decimal space-y-1 text-xs text-ink-body leading-relaxed">
      <li>回到游戏模式，在《原神》中按「…」，打开小插头，选择「原神跑图助手」。</li>
      <li>选择路线，传送到起点，打开「游戏内悬浮路线」。如果快捷方式改过名，可以手动绑定当前游戏。</li>
      <li>地图上方为北，绿点标记上一站，数字标记当前目标。联网使用米游社底图，离线显示方向简图。</li>
      <li>如需试用视觉导航，请靠近所选路线，将游戏小地图固定为北向上，再手动开启。退出游戏后需重新开启。</li>
      <li>助手在本机从 Gamescope 画面裁取小地图，估算位置和角色朝向。识别不可靠时，会回到上次手动确认的路线进度。</li>
      <li>在侧栏点「已收集，前往下一点」保存进度，也可试用背键。助手不读取游戏内存，也不操控角色。</li>
    </ol>
  {/if}
</section>
