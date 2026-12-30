<script lang="ts">
  import { onMount, tick } from "svelte";
  import {
    ArrowLeft, ArrowRight, BookOpen, Check, CircleCheck, Download, ExternalLink, Gamepad2,
    Link2, LoaderCircle, Monitor, MonitorPlay, Pencil, Play, Plus, Radar, RefreshCw,
    SlidersHorizontal, Trash2, Wifi, X,
  } from "lucide-svelte";
  import StreamDevices from "../components/StreamDevices.svelte";
  import { manage, presets, sameQuality, streaming as s, type Host, type Pc, type Quality } from "../streaming.svelte";

  let { onBack }: { onBack: () => void } = $props();
  type Modal = "host" | "help" | "quality" | "shortcut" | "forget" | "repair";
  let modal = $state<Modal | null>(null);
  let dialog: HTMLDialogElement;
  let sData = $derived(s.status);
  let installed = $derived(!!sData?.client.scope);
  let pc = $derived(sData?.pcs.find(p => p.id === s.selected));
  let account = $derived(sData?.steam.accounts.find(a => a.id === s.account));
  let links = $derived(account?.links.filter(l => l.pc === pc?.id) ?? []);
  let selectedLink = $derived(links.find(l => l.app === pc?.selected));
  let pcLinks = $derived(sData?.steam.accounts.filter(a => a.links.some(l => l.pc === pc?.id)) ?? []);
  let editing = $state<string | null>(null);
  let name = $state("");
  let host = $state("");
  let quality = $state<Quality>({resolution: "1280x800", fps: 60, mbps: 15});
  let linkApp = $state("");
  let removeLink = $state(false);
  let activeLink = $derived(links.find(l => l.app === linkApp));
  let busy = $derived(!!s.busy);
  let message = $state("");
  const actions = {
    inspect: "正在读取本机状态", discover: "正在查找局域网里的电脑", install: "正在从 Flathub 安装 Moonlight，首次下载可能需要几分钟",
    check: "正在检查更新", repair: "正在重新安装 Moonlight", update: "正在更新 Moonlight", open: "正在打开 Moonlight",
    guide: "正在打开发布页", save: "正在保存", forget: "正在移除记录", pair: "正在打开配对窗口",
    apps: "正在等待电脑返回应用，最长约 45 秒", configure: "正在保存画质和应用",
    shortcut: "正在处理 Steam 游戏库，请等待操作完成", stream: "正在启动 Moonlight",
  };
  onMount(() => { if (!s.busy) void manage({action: "inspect"}); });

  async function show(kind: Modal) {
    s.error = "";
    message = "";
    modal = kind;
    await tick();
    if (!dialog.open) dialog.showModal();
  }

  function close() {
    dialog.close();
    modal = null;
    s.error = "";
  }
  function hostForm(current?: Pc) {
    editing = current?.id ?? null;
    name = current?.name ?? "";
    host = current?.host ?? "";
    s.found = null;
    void show("host");
  }

  function selectPc(id: string) {
    s.selected = id;
    s.error = "";
    message = "";
    if (modal) close();
  }

  function chooseFound(found: Host) {
    const saved = sData?.pcs.find(p => p.host === found.host);
    if (saved) { selectPc(saved.id); return; }
    name = found.name;
    host = found.host;
  }

  async function run(request: Parameters<typeof manage>[0], dismiss = false) {
    message = "";
    if (await manage(request)) {
      if (dismiss) close();
      message = s.status?.message || "";
    }
  }

  function savePc() {
    return run({ action: "save", id: editing, name: name.trim() || host.trim(), host: host.trim() }, true);
  }
  function shortcut(app: string, remove = false) {
    linkApp = app;
    removeLink = remove;
    void show("shortcut");
  }
  function setQuality(q: Quality) {
    quality = { resolution: q.resolution, fps: q.fps, mbps: q.mbps };
  }
  function qualityText(q: Quality) {
    return q.resolution.replace("x","×") + "  ·  " + q.fps + " FPS  ·  " + q.mbps + " Mbps";
  }
  function appTitle(app: string) {
    return app === "Desktop" ? "桌面 · Desktop" : app === "Steam Big Picture" ? "Steam 大屏幕" : app;
  }
  function timeText(t: number) {
    return new Date(t * 1000).toLocaleString("zh-CN", {month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit"});
  }
</script>

{#snippet feedback()}
  {#if s.busy}
    <div class="ld-callout ld-callout-info flex items-center gap-2 text-sm" role="status">
      <LoaderCircle size={18} class="animate-spin shrink-0 text-accent" />{actions[s.busy]}…
    </div>
  {:else if s.error || message}
    <div class="ld-callout {s.error ? 'ld-callout-danger' : 'ld-callout-info'} flex items-center gap-3 text-sm break-words" role="status">
      <span class="min-w-0 flex-1">{s.error || message}</span>
      <button class="icon" aria-label="关闭提示" onclick={() => { s.error = ""; message = ""; }}><X size={16} /></button>
    </div>
  {/if}
{/snippet}

{#snippet hostHelp()}
  <div class="space-y-3 text-sm text-ink-muted">
    <p>在 Windows 电脑上选择一款服务端安装，启动后按提示设置管理账号。发布页会在掌机上打开，安装程序请在电脑上下载。</p>
    {#each ["sunshine", "apollo"] as source}
      {@const sun = source === "sunshine"}
      <div class="ld-sub-tile p-3 flex items-center justify-between gap-3">
        <div>
          <strong class="text-ink">{sun ? "Sunshine" : "Apollo"}</strong>
          <p class="text-xs mt-1">{sun ? "适合直接串流现有显示器" : "可为掌机单独创建虚拟显示器"}</p>
          <code class="text-xs break-all">{sun ? "github.com/SunshineStream/Sunshine" : "github.com/ClassicOldSong/Apollo"}</code>
        </div>
        <button class="ld-btn-ghost" disabled={busy} onclick={() => run({action:"guide",source:sun ? "sunshine" : "apollo"})}>
          发布页 <ExternalLink size={14} />
        </button>
      </div>
    {/each}
    <p>在电脑上用托盘菜单打开管理页面，默认地址为 <code>https://localhost:47990</code>。在「Applications」中确认有桌面或要玩的游戏。</p>
  </div>
{/snippet}

<div class="space-y-4 streaming">
  <header class="flex flex-wrap items-center justify-between gap-2">
    <div>
      <button class="sub mb-1" onclick={onBack} disabled={busy}><ArrowLeft size={16} />返回串流中心</button>
      <h1 class="ld-page-title">Windows 桌面串流</h1>
    </div>
    <div class="row">
      <button class="ld-btn-ghost" disabled={busy} onclick={() => show("help")}><BookOpen size={16} />连接指南</button>
      <button class="ld-btn-ghost" disabled={busy} onclick={() => run({action:"inspect"})}><RefreshCw size={15} />刷新</button>
    </div>
  </header>

  {#if !modal}{@render feedback()}{/if}

  {#if sData}
    {#if sData.pcs.length}
      <div class="row">
        {#each sData.pcs as item (item.id)}
          <button class={pc?.id === item.id ? "chip selected" : "chip ld-btn-ghost"} disabled={busy}
            aria-pressed={pc?.id === item.id} title={item.host} onclick={() => selectPc(item.id)}>
            <Monitor size={16} /><span class="truncate max-w-48">{item.name}</span>
          </button>
        {/each}
        <button class="sub" disabled={busy} onclick={() => hostForm()}><Plus size={16} />添加电脑</button>
      </div>
    {/if}

    <section class="hero relative overflow-hidden rounded-2xl">
      <div class="relative z-10 min-w-0 space-y-3">
        <div class="flex items-center gap-2 text-xs font-semibold tracking-wide text-blue-200">
          <Wifi size={16} />{pc ? pc.host : "Windows PC"}<ArrowRight size={14} />Steam Deck
        </div>
        {#if !installed}
          <h2>在掌机上安装 Moonlight</h2>
          <p>电脑需运行 Sunshine 或 Apollo。只玩 Steam 游戏时，返回串流中心即可。</p>
          {#if sData.client.available}
            <button class="launch" disabled={busy} onclick={() => run({action:"install"})}><Download size={17} />安装 Moonlight</button>
          {:else}
            <p>系统缺少 Flatpak，请在桌面模式中检查 Discover。</p>
          {/if}
        {:else if !pc}
          <h2>连接第一台电脑</h2>
          <p>电脑端启动 Sunshine 或 Apollo 后，在这里查找或填入地址。</p>
          <button class="launch" disabled={busy} onclick={() => hostForm()}><Plus size={18} />添加电脑</button>
        {:else}
          <div class="flex items-center gap-2 min-w-0">
            <h2 class="truncate" title={pc.name}>{pc.name}</h2>
            <button class="icon" aria-label="编辑电脑" title="编辑电脑" disabled={busy} onclick={() => hostForm(pc)}><Pencil size={16} /></button>
          </div>
          {#if pc.selected}
            <p class="font-medium truncate">{appTitle(pc.selected)} <span class="mx-1 opacity-60">/</span> {qualityText(pc.quality)}</p>
            <div class="row">
              <button class="launch" disabled={busy} onclick={() => pc && run({action:"stream", id:pc.id})}><Play size={17} fill="currentColor"/>开始串流</button>
              <button class="ghost-light" disabled={busy || sData.steam.gamescope} onclick={() => pc?.selected && shortcut(pc.selected)}>
                {#if selectedLink?.current}<Check size={17} />已加入 Steam{:else}<Gamepad2 size={18} />{selectedLink ? "同步到 Steam" : "加入 Steam"}{/if}
              </button>
            </div>
          {:else}
            <p>首次连接请先配对。已在 Moonlight 配对过，可以直接读取应用。</p>
            <div class="row">
              <button class="launch" disabled={busy} onclick={() => pc && run({action:"pair",id:pc.id})}><Link2 size={17} />开始配对</button>
              <button class="ghost-light" disabled={busy} onclick={() => pc && run({action:"apps",id:pc.id})}><RefreshCw size={16} />读取应用</button>
            </div>
          {/if}
        {/if}
      </div>
      <div class="devices"><StreamDevices /></div>
    </section>
    {#if !pc}
      <section class="ld-glass-card p-4 space-y-3">
        <h2 class="ld-section-title">首次连接</h2>
        <div class="steps gap-4">
          <div>
            <h3><span>1</span>准备 Windows 电脑</h3>
            <p>在电脑上安装并运行 Sunshine 或 Apollo。让电脑与掌机连到同一路由器。</p>
            <button class="sub mt-2" disabled={busy} onclick={() => show("help")}>查看安装方法 <ArrowRight size={14} /></button>
          </div>
          <div>
            <h3><span>2</span>找到电脑</h3>
            <p>可自动查找，也可在电脑上运行 <code>ipconfig</code>，手动填写 IPv4 地址。</p>
            <button class="sub mt-2" disabled={busy} onclick={() => hostForm()}>添加电脑 <Plus size={15} /></button>
          </div>
          <div>
            <h3><span>3</span>配对后读取应用</h3>
            <p>将掌机显示的 PIN 输入电脑端，再回到这里读取应用、开始串流或加入 Steam。</p>
          </div>
        </div>
      </section>
    {:else}
      {#if installed && !pc.selected}
        <section class="ld-glass-card p-4 space-y-3">
          <h2 class="ld-section-title">完成配对</h2>
          <ol class="list-decimal pl-5 text-sm text-ink-muted space-y-2">
            <li>点「开始配对」，查看 Moonlight 窗口里的四位 PIN。</li>
            <li>在这台电脑的 Sunshine 或 Apollo 管理页面打开「PIN」，输入数字并允许这台掌机连接。</li>
            <li>回到本页点「读取应用」。如果列表为空，请在电脑端的「Applications」中添加桌面或游戏。</li>
          </ol>
        </section>
      {:else if installed && pc.selected}
        <section class="ld-glass-card p-4 space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="ld-section-title">串流设置</h2>
            <div class="row text-xs text-ink-muted">
              {#if pc.fetched_at}<span>上次读取 {timeText(pc.fetched_at)}</span>{/if}
              <button class="sub" disabled={busy} onclick={() => pc && run({action:"apps",id:pc.id})}><RefreshCw size={14}/>刷新应用</button>
            </div>
          </div>
          <div class="settings gap-3">
            <label>启动应用
              <select aria-label="启动应用" disabled={busy} value={pc.selected}
                onchange={e => pc && run({action:"configure",id:pc.id,app:e.currentTarget.value,quality:pc.quality})}>
                {#each pc.apps as app}<option value={app}>{appTitle(app)}</option>{/each}
              </select>
            </label>
            <div class="min-w-0">
              <span class="label">串流画质</span>
              <button class="ld-btn-ghost w-full justify-between" disabled={busy} onclick={() => { if (pc) setQuality(pc.quality); void show("quality"); }}>
                <span class="truncate">{qualityText(pc.quality)}</span><SlidersHorizontal size={16} />
              </button>
            </div>
          </div>
          <p class="text-xs text-ink-muted">LinDeck 为每台电脑分别保存设置。断开串流时，Moonlight 会保留电脑上的游戏进程。</p>
        </section>
      {/if}
      {#if (installed && pc.selected) || pcLinks.length}
        <section class="ld-glass-card p-4 space-y-2">
          <div class="flex flex-wrap gap-2 justify-between items-center">
            <h2 class="ld-card-title inline-flex items-center gap-2"><Gamepad2 size={19} class="text-accent"/>游戏模式快捷方式</h2>
            {#if sData.steam.accounts.length}
              <select class="account" aria-label="Steam 账号" bind:value={s.account} disabled={busy}>
                {#each sData.steam.accounts as a}<option value={a.id}>{a.name} · {a.id}</option>{/each}
              </select>
            {/if}
          </div>
          {#if sData.steam.gamescope}
            <p class="text-sm text-ink-muted">请切回桌面模式添加或移除快捷方式。</p>
          {:else if !account}
            <p class="text-sm text-ink-muted">请在桌面模式登录一次 Steam，再点右上角「刷新」。</p>
          {:else if !account.readable}
            <p class="text-sm text-warn">此账号的快捷方式文件无法读取，已暂停修改。</p>
          {:else if links.length}
            {#each links as link}
              <div class="flex flex-wrap items-center gap-2 border-t border-border pt-2 text-sm">
                <span class="min-w-0 flex-1 break-words">{link.title}</span>
                {#if !installed}
                  <span class="text-warn text-xs">需安装 Moonlight</span>
                {:else if link.current}
                  <span class="text-ok text-xs inline-flex gap-1 items-center"><CircleCheck size={14}/>已同步</span>
                {:else if pc.apps.includes(link.app)}
                  <button class="sub" disabled={busy} onclick={() => shortcut(link.app)}>同步新设置</button>
                {:else}
                  <span class="text-warn text-xs">请核对应用或地址</span>
                {/if}
                <button class="sub danger" disabled={busy} aria-label={"移除 " + link.title} onclick={() => shortcut(link.app, true)}>移除</button>
              </div>
            {/each}
          {:else}
            <p class="text-sm text-ink-muted">{installed && pc.selected ? "将选中的应用加入 Steam，之后从「游戏库 → 非 Steam 游戏」直接启动。每个应用可以单独添加。" : "此账号没有这台电脑的快捷方式。"}</p>
          {/if}
        </section>
      {/if}
      <div class="row">
        <button class="sub" disabled={busy} onclick={() => hostForm(pc)}><Pencil size={14}/>编辑电脑</button>
        {#if installed && pc.selected}<button class="sub" disabled={busy} onclick={() => pc && run({action:"pair",id:pc.id})}><Link2 size={15}/>重新配对</button>{/if}
        <button class="sub danger ml-auto" disabled={busy} onclick={() => show("forget")}><Trash2 size={14}/>移除电脑</button>
      </div>
    {/if}
    {#if installed}
      <div class="ld-sub-tile px-4 py-3 flex flex-wrap gap-3 items-center">
        <MonitorPlay class="text-accent" size={23}/>
        <div class="flex-1">
          <h3 class="font-semibold text-sm">Moonlight {sData.client.version}</h3>
          <p class="text-xs text-ink-muted">Flatpak · {sData.client.scope === "--user" ? "当前用户" : "系统安装"}{s.update === false ? " · 当前已是最新" : ""}</p>
        </div>
        <div class="row">
          <button class="ld-btn-ghost" disabled={busy} onclick={() => run({action:"open"})}>打开 Moonlight</button>
          {#if s.update}
            <button class="ld-btn-pri" disabled={busy} onclick={() => run({action:"update"})}>更新</button>
          {:else}
            <button class="ld-btn-ghost" disabled={busy} onclick={() => run({action:"check"})}>检查更新</button>
          {/if}
          <button class="ld-btn-ghost" disabled={busy} onclick={() => show("repair")}>修复</button>
        </div>
      </div>
    {/if}
  {/if}
</div>

<dialog bind:this={dialog} class="streaming ld-popover text-ink" oncancel={e => { if (busy) e.preventDefault(); else close(); }}
  aria-labelledby="stream-dialog-title">
  {#if modal}
    <header class="flex justify-between items-center gap-3 mb-4">
      <h2 class="ld-section-title" id="stream-dialog-title">
        {#if modal === "host"}{editing ? "编辑电脑" : "添加电脑"}
        {:else if modal === "help"}连接指南
        {:else if modal === "quality"}串流画质
        {:else if modal === "shortcut"}{removeLink ? "移除快捷方式" : activeLink ? "同步快捷方式" : "加入 Steam"}
        {:else if modal === "forget"}移除电脑
        {:else}修复 Moonlight{/if}
      </h2>
      <button class="icon" disabled={busy} aria-label="关闭" onclick={close}><X size={19}/></button>
    </header>
    <div class="space-y-4">
      {#if modal === "host"}
        {#if !editing}
          <p class="text-sm text-ink-muted">先在电脑上启动 Sunshine 或 Apollo。仅查找在本地网络广播的电脑，也可直接填写地址。</p>
          <button class="ld-btn-ghost w-full justify-center" disabled={busy} onclick={() => run({action:"discover"})}>
            <Radar size={17} class="text-accent"/>{s.found === null ? "查找局域网电脑" : "重新查找"}
          </button>
          {#if s.found?.length}
            <div class="space-y-1 max-h-40 overflow-y-auto">
              {#each s.found as found}
                <button class="ld-sub-tile selection w-full" disabled={busy} onclick={() => chooseFound(found)}>
                  <Monitor size={16}/><span class="min-w-0 truncate flex-1 text-left">{found.name}</span>
                  <span class="text-xs font-mono text-ink-muted">{found.host}</span>
                  {#if sData?.pcs.some(p => p.host === found.host)}切换{:else if found.host === host}<Check size={15} class="text-ok"/>{:else}<Plus size={15}/>{/if}
                </button>
              {/each}
            </div>
          {/if}
        {/if}
        <form class="space-y-3" onsubmit={e => { e.preventDefault(); void savePc(); }}>
          <label>电脑的局域网 IPv4 地址<input required inputmode="decimal" bind:value={host} maxlength="15" placeholder="192.168.1.20" disabled={busy}/></label>
          <label>电脑名称（可选）<input bind:value={name} maxlength="48" placeholder="例如 书房电脑" disabled={busy}/></label>
          <p class="text-xs text-ink-muted">{editing ? "更改地址后请重新读取应用，并同步旧的 Steam 入口。" : "电脑端按 Win + R，输入 cmd，运行 ipconfig 即可查看。"}</p>
          <div class="row justify-end">
            <button type="button" class="ld-btn-ghost" disabled={busy} onclick={close}>取消</button>
            <button class="ld-btn-pri" disabled={busy || !host.trim()}>保存电脑</button>
          </div>
        </form>
      {:else if modal === "help"}
        <h3 class="ld-card-title">1. 准备 Windows 服务端</h3>
        {@render hostHelp()}
        <h3 class="ld-card-title">2. 在掌机上配对</h3>
        <p class="text-sm text-ink-muted">安装 Moonlight 后点「添加电脑」，查找或手填私有 IPv4 地址。点「开始配对」，将 Moonlight 显示的 PIN 输入电脑管理页。无需在 LinDeck 中输入密码或 PIN。</p>
        <h3 class="ld-card-title">3. 读取应用并启动</h3>
        <p class="text-sm text-ink-muted">已有配对可直接读取应用。读取或连接时 Moonlight 可能尝试唤醒已知电脑。选好应用后点「开始串流」。想在游戏模式使用，先点「加入 Steam」并确认写入，然后从「游戏库 → 非 Steam 游戏」启动。</p>
        <div class="ld-callout ld-callout-info text-sm">找不到电脑时，请检查 Windows 防火墙的专用网络权限和路由器的设备隔离。当前支持默认端口，无需设置公网端口转发。建议电脑接网线，掌机使用 5 GHz 或 6 GHz Wi-Fi。</div>
      {:else if modal === "quality" && pc}
        <div class="grid grid-cols-2 gap-2">
          {#each presets as q}
            <button class="preset {sameQuality(quality,q) ? 'selected' : 'ld-btn-ghost'}" aria-pressed={sameQuality(quality,q)}
              disabled={busy} onclick={() => setQuality(q)}>
              <strong>{q.name}</strong>
              <span class="block text-xs mt-1">{qualityText(q)}</span>
            </button>
          {/each}
        </div>
        <div class="grid grid-cols-2 gap-3">
          <label>分辨率
            <select bind:value={quality.resolution} disabled={busy}>
              {#each ["1280x720","1280x800","1920x1080","2560x1440","3840x2160"] as res}
                <option value={res}>{res.replace("x","×")}</option>
              {/each}
            </select>
          </label>
          <label>帧率
            <select bind:value={quality.fps} disabled={busy}>
              {#each [30,60,90,120] as fps}<option value={fps}>{fps} FPS</option>{/each}
            </select>
          </label>
        </div>
        <label>码率 · {quality.mbps} Mbps
          <input type="range" min="3" max="150" step="1" bind:value={quality.mbps} disabled={busy}/>
        </label>
        <p class="text-sm text-ink-muted">卡顿时先降低码率。画面比例取决于电脑端显示器，16:9 屏幕可选 1280×720。保存后，下次直连生效，已有 Steam 快捷方式可逐个同步。</p>
        <div class="row justify-end">
          <button class="ld-btn-ghost" disabled={busy} onclick={close}>取消</button>
          <button class="ld-btn-pri" disabled={busy} onclick={() => pc && run({action:"configure",id:pc.id,quality,app:null},true)}>保存画质</button>
        </div>
      {:else if modal === "shortcut" && pc && sData}
        <div class="ld-sub-tile p-3">
          <h3 class="ld-card-title break-words">{activeLink?.title ?? pc.name + " · " + linkApp}</h3>
          {#if !removeLink}<p class="text-sm text-ink-muted mt-1">{pc.host} · {qualityText(pc.quality)}</p>{/if}
        </div>
        {#if sData.steam.accounts.length}
          <label>Steam 账号
            <select bind:value={s.account} disabled={busy || removeLink}>
              {#each sData.steam.accounts as a}<option value={a.id}>{a.name} · {a.id}</option>{/each}
            </select>
          </label>
        {/if}
        {#if !account?.readable || sData.steam.gamescope}
          <p class="text-sm text-warn">请在桌面模式中登录一次 Steam，确认快捷方式可读取后刷新。</p>
        {:else}
          <p class="text-sm text-ink-muted">{removeLink ? "只移除这个入口，电脑端的游戏和配对保留。" : "在游戏模式中从「游戏库 → 非 Steam 游戏」启动。请保持电脑端服务运行。"}</p>
          {#if sData.steam.running}
            <div class="ld-callout ld-callout-warn text-sm">Steam 正在运行。确认后会先退出 Steam，备份并写入快捷方式，再重新启动 Steam。请先保存游戏进度并退出游戏。</div>
          {/if}
          <div class="row justify-end">
            <button class="ld-btn-ghost" disabled={busy} onclick={close}>取消</button>
            <button class="ld-btn-pri" disabled={busy} onclick={() => pc && account && sData && run({
              action:"shortcut",id:pc.id,app:linkApp,account:account.id,remove:removeLink,restart:sData.steam.running,
            },true)}>{removeLink ? "确认移除" : "确认写入"}{sData.steam.running ? "并重启 Steam" : ""}</button>
          </div>
        {/if}
      {:else if modal === "forget" && pc}
        <p class="text-sm break-words">将从 LinDeck 移除「{pc.name}」的地址、应用列表和画质设置。Moonlight 的配对会保留。</p>
        {#if pcLinks.length}
          <div class="ld-callout ld-callout-warn text-sm">
            {pcLinks.map(a => a.name).join("、")} 的 Steam 库中还有这台电脑的快捷方式。移除电脑后，这些入口仍会保留，需在 Steam 里手动管理。
          </div>
        {/if}
        <div class="row justify-end">
          <button class="ld-btn-ghost" disabled={busy} onclick={close}>取消</button>
          <button class="ld-btn-ghost danger" disabled={busy} onclick={() => pc && run({action:"forget",id:pc.id},true)}>确认移除电脑</button>
        </div>
      {:else if modal === "repair"}
        <p class="text-sm text-ink-muted">请先结束串流并关闭 Moonlight。将从现有软件源重新安装稳定版，不主动清除用户配置。</p>
        <div class="row justify-end">
          <button class="ld-btn-ghost" disabled={busy} onclick={close}>取消</button>
          <button class="ld-btn-pri" disabled={busy} onclick={() => run({action:"repair"},true)}>重新安装</button>
        </div>
      {/if}
      {@render feedback()}
    </div>
  {/if}
</dialog>

<style>
  .streaming { container-type: inline-size; }
  .row { display:flex; align-items:center; flex-wrap:wrap; gap:.55rem; }
  button { display:inline-flex; align-items:center; gap:.4rem; border-radius: .7rem; min-height: 2.35rem;
    font-size:.84rem; font-weight: 550; padding:.5rem .83rem; cursor:pointer; max-width:100%; }
  button:disabled { opacity:.55; cursor:default; }
  button :global(svg) { flex-shrink:0; }
  button.icon, button.sub { padding:.25rem .35rem; min-height:2rem; }
  button.sub { color:var(--accent-main); }
  button.danger { color:var(--status-danger); }
  button.icon:hover,button.sub:hover { background:var(--sidebar-hover-bg); }
  button.selected { color:var(--accent-main); background:var(--accent-soft); border:1px solid color-mix(in srgb, var(--accent-main) 45%, transparent); }
  .hero { display:grid; grid-template-columns:minmax(0,1.5fr) minmax(0,1fr); align-items:center; gap:1rem; padding:1.35rem 1.6rem;
    color:white; background:radial-gradient(ellipse at 77% 100%, #2f57b3 0,transparent 64%),linear-gradient(118deg,#111b3b,#172e67 73%,#253f76); }
  .hero h2 { font-size:1.5rem; line-height:1.24; font-weight:700; }
  .hero p { font-size:.875rem; color:#d0defd; }
  .hero .devices { width:min(100%,23rem); justify-self:center; }
  .hero button:focus-visible { outline-color:white; }
  .launch, .ghost-light { min-height:2.6rem; padding:.58rem 1.1rem; }
  .launch { background:#f5f9ff; color:#113066; font-weight:650; }
  .ghost-light { border:1px solid #ffffff55; background:#ffffff0f; }
  .launch:hover { background:#dbeaff; }
  .ghost-light:hover, .hero .icon:hover { background:#ffffff24; }
  .steps,.settings { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); }
  .steps > div + div { border-left:1px solid var(--line-border); padding-left:1rem; }
  .steps h3 { display:flex; align-items:center; gap:.5rem; font-weight:650; font-size:.93rem; }
  .steps h3 span { display:grid; place-content:center; border-radius:50%; width:1.5rem; height:1.5rem; background:var(--accent-soft); color:var(--accent-main); font-size:.82rem; }
  .steps p { font-size:.84rem; color:var(--text-muted); line-height:1.6; margin-top:.5rem; }
  .settings { grid-template-columns:repeat(2,minmax(0,1fr)); }
  label,.label { display:block; font-size:.84rem; font-weight:550; }
  .label { margin-bottom:.4rem; }
  input:not([type=range]),select { display:block; width:100%; border:1px solid var(--line-border-strong); border-radius:.7rem;
    background:var(--bg-panel-alt); font-weight:500; padding:.5rem .65rem; min-height:2.35rem; color:var(--text-ink); margin-top:.4rem; }
  select { cursor:pointer; }
  select.account { max-width:min(100%,16rem); width:auto; margin:0; font-size:.8rem; }
  input[type=range] { display:block; width:100%; accent-color:var(--accent-main); height:2rem; }
  dialog { position:fixed; margin:auto; padding:1.3rem; width:min(33rem,94vw); max-height:90vh; overflow:auto; }
  dialog::backdrop { background:#020a228c; backdrop-filter:blur(4px); }
  button.preset { display:block; text-align:left; padding:.8rem; line-height:1.5; }
  button.selection:hover { background:var(--accent-soft); }
  @container (max-width: 45rem) {
    .hero { grid-template-columns:minmax(0,1fr); padding:1.2rem; }
    .devices { display:none; }
    .steps,.settings { grid-template-columns:minmax(0,1fr); }
    .steps > div + div { border-top:1px solid var(--line-border); border-left:none; padding:.75rem 0 0; }
  }
</style>
