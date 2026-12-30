<script lang="ts">
  import { onMount } from "svelte";
  import { CheckCircle2, ChevronDown, Download, Layers, RefreshCw, RotateCcw, Trash2, Wrench } from "lucide-svelte";
  import { formatTimeShort } from "../format";
  import { mako, manageMako } from "../mako.svelte";

  let { ready, checking, safe, otherBusy, recover, installed, copy }: {
    ready: boolean;
    checking: boolean;
    safe: boolean;
    otherBusy: boolean;
    recover: () => void;
    installed: () => void;
    copy: (key: string, value: string, label: string) => void;
  } = $props();

  let confirm = $state<"remove" | "rollback" | "adopt" | null>(null);
  let s = $derived(mako.status);
  const domestic = "https://gitcode.com/alltogether/lindeck/releases/download/mako-decky";
  const backup = "https://github.com/Hukerr/lindeck/releases/download/mako-decky";
  let filename = $derived("MAKO-Decky-v" + (s?.latest || "5.9.0") + ".zip");
  let busy = $derived(Boolean(mako.busy || otherBusy));
  let disabled = $derived(busy || checking || !ready || safe || !s || !!s.blocked || s.standalone);
  let needsRepair = $derived(s?.managed && (!s.panel_ready || !s.renderer_ready));
  let button = $derived(!s?.installed ? "一键安装" : !s.managed ? "交给 LinDeck 管理" :
    s.update ? "立即更新" : needsRepair ? "修复安装" : "");
  const secondary = "ld-btn-ghost inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 font-medium cursor-pointer disabled:opacity-50";
  const primary = "ld-btn-pri inline-flex items-center justify-center gap-1.5 rounded-xl px-3.5 py-2 font-semibold cursor-pointer disabled:opacity-50";

  onMount(() => { void manageMako({ action: "inspect" }); });
  $effect(() => {
    mako.confirming = !!confirm;
    return () => { mako.confirming = false; };
  });

  function install() {
    if (s?.installed && !s.managed) confirm = "adopt";
    else void manageMako({ action: s?.managed && !s.update ? "repair" : "install" });
  }

  function proceed() {
    if (!confirm || disabled) return;
    void manageMako({ action: confirm });
    confirm = null;
  }
</script>

{#snippet setting(label: string, checked: boolean, locked: boolean, toggle: () => void)}
  <button type="button" role="switch" aria-checked={checked} aria-label={label} disabled={busy || locked}
    onclick={toggle} class="inline-flex items-center gap-2 text-ink cursor-pointer disabled:opacity-50">
    <span>{label}</span>
    <span class="ld-switch relative inline-flex h-5 w-9 items-center rounded-full p-0.5" style:background-color={checked ? "var(--toggle-on)" : undefined}>
      <span class="h-4 w-4 rounded-full bg-white shadow transition-transform {checked ? 'translate-x-4' : ''}"></span>
    </span>
  </button>
{/snippet}

<section aria-label="MAKO 补帧与画质" class="ld-glass-card space-y-3.5 min-w-0 p-4 text-xs">
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="flex items-start gap-2.5 min-w-0 flex-1 basis-64">
      <span class="h-9 w-9 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
        <Layers class="h-5 w-5" />
      </span>
      <div>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="text-sm font-semibold text-ink">MAKO</h2>
          <span class="rounded-md border border-accent/25 bg-accent-soft px-2 py-0.5 text-accent">原生中文</span>
          {#if s?.enabled && s.panel_ready && s.renderer_ready && ready && !safe && !s.blocked && !s.standalone}
            <span class="inline-flex gap-1 items-center text-ok"><CheckCircle2 class="h-3.5 w-3.5" />已就绪</span>
          {/if}
        </div>
        <p class="mt-1 leading-relaxed text-ink-muted">自带 MAKO FG、缩放和滤镜。使用 LSFG 或 LS1 才需要正版小黄鸭。</p>
      </div>
    </div>
    <div class="flex items-center gap-2 flex-wrap">
      <button type="button" class={secondary} disabled={busy || !!confirm} onclick={() => manageMako({ action: "check" })}>
        <RefreshCw class="h-3.5 w-3.5 {mako.busy === 'check' || mako.busy === 'tick' ? 'animate-spin' : ''}" />
        {mako.busy === "check" ? "检查中…" : "检查更新"}
      </button>
      {#if !checking && (!ready || safe)}
        <button type="button" class={primary} onclick={recover}>{safe ? "查看安全模式" : "检查 Decky"}</button>
      {:else if s?.blocked}
        <button type="button" class={secondary} onclick={installed}>已装管理</button>
      {:else if button && !s?.standalone}
        <button type="button" class={primary} disabled={disabled || !!confirm} onclick={install}>
          {#if mako.busy === "install" || mako.busy === "adopt" || mako.busy === "repair"}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />部署中…
          {:else}
            <Download class="h-3.5 w-3.5" />{button}
          {/if}
        </button>
      {/if}
    </div>
  </div>

  {#if s}
    <dl class="ld-sub-tile grid grid-cols-1 sm:grid-cols-3 gap-x-4 gap-y-2 px-3.5 py-3">
      <div><dt class="text-ink-muted">Decky 插件</dt>
        <dd class="mt-1 text-ink font-medium">{s.installed ? (s.installed === "未知版本" ? s.installed : "v" + s.installed) + (!s.enabled ? " · 已停用" : s.panel_ready ? "" : " · 待修复") : "未安装"}</dd></div>
      <div><dt class="text-ink-muted">配套渲染器</dt>
        <dd class="mt-1 font-medium {s.installed && !s.renderer_ready ? 'text-warn' : 'text-ink'}">
          {s.renderer ? "v" + s.renderer : "未检测到"}{s.standalone ? " · 独立安装" : s.installed && !s.renderer_ready ? " · 待修复" : ""}
        </dd></div>
      <div><dt class="text-ink-muted">镜像稳定版{s.catalog_source ? " · " + (s.catalog_source === "gitcode" ? "GitCode" : "GitHub") : ""}</dt>
        <dd class="mt-1 font-medium {s.update ? 'text-accent' : 'text-ink'}">
          {s.latest ? "v" + s.latest : "待检查"}{s.update ? s.downloaded ? " · 已下载" : " · 可更新" : ""}
        </dd></div>
    </dl>
    {#if !checking && (!ready || safe)}
      <p class="text-warn">{safe ? "请退出 Decky 安全模式后再安装。" : "需要先安装并启动 Decky Loader。"}</p>
    {:else if s.blocked || s.standalone}
      <p class="text-warn">{s.blocked || "当前渲染器由独立版管理。已保留原安装，请在 MAKO 面板中检查共享渲染器。"}</p>
    {:else if !s.installed}
      <p class="text-ink-muted">一键安装包含面板和渲染器，会重启 Decky。请先退出游戏，安装后在游戏模式选择要启用的游戏。</p>
    {:else if !s.managed}
      <p class="text-ink-muted">已检测到手动安装。启用管理前，LinDeck 只检查版本，不会自动替换。</p>
    {:else if needsRepair}
      <p class="text-warn">{!s.panel_ready ? "MAKO 面板文件不完整" : "配套渲染器未通过本机检查"}，已暂缓自动安装。退出游戏后点击「{s.update ? "修复" : "修复安装"}」重新部署当前版本。</p>
    {/if}

    <div class="flex flex-wrap items-center gap-x-5 gap-y-2">
      {@render setting("每日检查更新", s.auto_check, false, () => manageMako({
        action: "preferences", auto_check: !s?.auto_check, auto_install: false,
      }))}
      {@render setting("空闲时自动安装", s.auto_install && !s.standalone && (!s.installed || s.managed), !s.auto_check || !!s.standalone || (!!s.installed && !s.managed), () => manageMako({
        action: "preferences", auto_check: true, auto_install: !s?.auto_install,
      }))}
      {#if s.last_check > 0}
        <span class="ml-auto text-ink-subtle tabular-nums">上次检查 {formatTimeShort(new Date(s.last_check * 1000).toISOString()).slice(0, 16)}</span>
      {/if}
    </div>
    <p class="text-ink-muted leading-relaxed">
      安装并启用后，LinDeck 运行时每 24 小时检查一次。缺少 Decky 免密授权时只下载并提醒，游戏运行期间暂缓安装。
    </p>

    <details class="text-ink-muted leading-relaxed">
      <summary class="cursor-pointer text-accent">下载来源与本地安装</summary>
      <p class="mt-1.5">LinDeck 每天同步一次 MAKO Decky 正式版原包。检查版本和下载安装包都优先用 GitCode，国内源不可用或校验失败时改用 LinDeck 的 GitHub 镜像。</p>
      <p>也可把 <code class="select-all">{filename}</code> 放进主目录下的 Downloads 或「下载」文件夹，再点安装。文件大小和 SHA-256 必须与清单一致。</p>
      <p>MAKO FG 模型和着色器仅限非商业研究和教育用途。原包保留全部署名与许可。</p>
      <div class="mt-2 flex flex-wrap gap-2">
        <button type="button" class={secondary}
          onclick={() => copy("mako-cn", domestic + "/" + filename, "GitCode 下载地址")}>复制国内下载地址</button>
        <button type="button" class={secondary}
          onclick={() => copy("mako-gh", backup + "/" + filename, "GitHub 下载地址")}>复制 GitHub 下载地址</button>
        <button type="button" class={secondary}
          onclick={() => copy("mako-terms", domestic + "/ATTRIBUTION.md", "许可与来源说明地址")}>复制许可与来源说明地址</button>
      </div>
    </details>

    {#if confirm}
      <div class="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 space-y-2.5" role="alert">
        <p class="text-ink leading-relaxed">
          {#if confirm === "remove"}
            请先在 MAKO「为游戏添加启动选项」中关闭各游戏的开关，避免游戏启动失败。将卸载面板和原生渲染器，保留配置与共享 Flatpak 扩展。
          {:else if confirm === "rollback"}
            将恢复 v{s.previous} 的插件和配套渲染器，暂停自动安装。请先退出游戏。
          {:else}
            将用 LinDeck 镜像中的 MAKO 正式版原包替换当前面板和配套渲染器，重启 Decky。手动安装的旧包无法自动回退，请先自行留存。
          {/if}
        </p>
        <div class="flex flex-wrap gap-2">
          <button type="button" class={secondary} onclick={() => (confirm = null)}>取消</button>
          <button type="button" class={primary} disabled={disabled} onclick={proceed}>
            {confirm === "remove" ? "已清理启动项，卸载" : confirm === "rollback" ? "确认回退" : "确认接管"}
          </button>
        </div>
      </div>
    {/if}
  {/if}

  <div aria-live="polite" class="empty:hidden leading-relaxed break-words {mako.error ? 'text-danger' : 'text-accent'}">
    {#if mako.busy && mako.busy !== "preferences"}
      {mako.busy === "inspect" ? "读取本机状态…" : mako.busy === "remove" ? "正在卸载…" : mako.busy === "tick" || mako.busy === "check" ? "正在检查 MAKO 更新…" : "正在校验并部署面板与渲染器，请保持 LinDeck 开启。"}
    {:else if mako.error || s?.notice}
      {mako.error || s?.notice}
    {/if}
  </div>

  <div class="border-t border-border pt-2.5 flex flex-wrap items-start justify-between gap-2">
    <details class="flex-1 min-w-0 basis-60 group">
      <summary class="cursor-pointer flex items-center gap-1.5 font-medium text-accent py-1.5">
        <ChevronDown class="h-3.5 w-3.5 group-open:rotate-180" />首次在游戏模式启用
      </summary>
      <ol class="ml-5 list-decimal space-y-1.5 leading-relaxed text-ink-muted">
        <li>按右侧「···」，进入 Decky 小插头，打开 MAKO。</li>
        <li>在「使用说明 → 为游戏添加启动选项」中搜索游戏并打开开关。若已有复杂启动项，按面板提示手动合并。</li>
        <li>启动游戏，保存该游戏的配置。选 MAKO FG，打开「启用帧生成（重启）」，先试 2 倍。</li>
        <li>重启游戏，在「实时状态」确认效果。切换到小黄鸭前，先关闭这个游戏的 MAKO 启动项。</li>
      </ol>
    </details>
    {#if s?.managed && !s.standalone}
      <div class="flex gap-1.5 flex-wrap">
        {#if !needsRepair || s.update}
          <button type="button" class={secondary} disabled={disabled || !!confirm} onclick={() => manageMako({ action: "repair" })}>
            <Wrench class="h-3.5 w-3.5" />修复
          </button>
        {/if}
        {#if s.previous}
          <button type="button" class={secondary} disabled={disabled || !!confirm} onclick={() => (confirm = "rollback")}>
            <RotateCcw class="h-3.5 w-3.5" />回退 v{s.previous}
          </button>
        {/if}
        <button type="button" class="{secondary} text-danger" disabled={disabled || !!confirm} onclick={() => (confirm = "remove")}>
          <Trash2 class="h-3.5 w-3.5" />卸载
        </button>
      </div>
    {/if}
  </div>
</section>
