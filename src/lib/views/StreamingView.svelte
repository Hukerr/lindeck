<script lang="ts">
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowUpRight, ChevronDown, ChevronRight, Gamepad2, Library, Monitor, Settings } from "lucide-svelte";
  import { isTauriRuntime } from "../api";
  import StreamDevices from "../components/StreamDevices.svelte";
  import { streaming } from "../streaming.svelte";
  import MoonlightView from "./MoonlightView.svelte";

  let { gameMode }: { gameMode: boolean } = $props();
  // Mounting MoonlightView starts the optional client inspection. Remote Play
  // must stay usable even if Flatpak or the saved PC profiles are unavailable.
  let desktop = $state(!!streaming.busy);
  let desktopButton = $state<HTMLButtonElement>();
  let desktopHeader = $state<HTMLElement>();
  let busy = $state(false);
  let feedback = $state("");
  let feedbackFor = $state<"library" | "settings">("library");
  let failed = $state(false);

  async function openSteam(page: "library" | "settings") {
    if (busy) return;
    busy = true;
    feedbackFor = page;
    failed = false;
    feedback = "";
    try {
      const hint = page === "library"
        ? "如未切换，请按 STEAM 键进入「库」。"
        : "在「远程畅玩」中检查开关。";
      if (isTauriRuntime()) {
        await invoke("open_remote_play_page", { page });
        feedback = (page === "library" ? "已请求打开 Steam 游戏库。" : "已请求打开 Steam 设置。") + hint;
      } else {
        feedback = "浏览器预览不会打开 Steam。" + hint;
      }
    } catch {
      failed = true;
      feedback = page === "library"
        ? "Steam 没有打开。请在掌机上按 STEAM 键，选择「库」。"
        : "请在掌机上按 STEAM 键，选择「设置 → 远程畅玩」。";
    } finally {
      busy = false;
    }
  }

  async function switchMode(showDesktop: boolean) {
    feedback = "";
    desktop = showDesktop;
    await tick();
    if (showDesktop) {
      desktopHeader?.focus({ preventScroll: true });
      desktopHeader?.scrollIntoView({ block: "start" });
    } else {
      desktopButton?.focus();
    }
  }
</script>

{#if desktop}
  <div bind:this={desktopHeader} tabindex="-1" class="outline-none">
    <MoonlightView onBack={() => switchMode(false)} />
  </div>
{:else}
  <div class="stream-home space-y-4">
    <h1 class="ld-page-title">串流中心</h1>
    <section class="intro">
      <div>
        <div class="eyebrow"><Gamepad2 size={18} />Steam 远程畅玩<span>无需另装软件</span></div>
        <h2>用掌机玩电脑上的 Steam 游戏</h2>
        <p>电脑保持开机，两边登录同一 Steam 账号。<br />游戏只需装在电脑上。</p>
        <button class="launch" disabled={busy} onclick={() => openSteam("library")}>
          <Library size={18} />打开 Steam 游戏库<ArrowUpRight size={16} />
        </button>
      </div>
      <div class="devices"><StreamDevices /></div>
    </section>
    {#if feedback && feedbackFor === "library"}
      <p role="status" class="ld-callout {failed ? 'ld-callout-danger' : 'ld-callout-info'} text-sm">{feedback}</p>
    {/if}

    <section class="ld-glass-card how">
      <h2 class="ld-section-title">游戏模式下，直接从库里开玩</h2>
      <ol>
        <li><span>1</span><div>按 <b>STEAM</b> 键，进「库」选游戏。</div></li>
        <li><span>2</span><div>看到<b>「流式传输」</b>就直接点。</div></li>
      </ol>
      <p class="tip">如果显示「安装」或「开始游戏」，点旁边的 <b>▼</b>，选你的电脑，再点「流式传输」。</p>
      <details>
        <summary><ChevronDown size={17} />没看到电脑或「流式传输」？</summary>
        <div class="help">
          <p>确认两边 Steam 都在线，电脑和掌机连到同一路由器。首次运行时，先在电脑上启动一次游戏。</p>
          <p>在两边的 Steam「设置 → 远程畅玩」中检查是否已启用。{gameMode ? "掌机上按 STEAM 键可以进入设置。" : ""}</p>
          <button class="ld-btn-ghost" disabled={busy} onclick={() => openSteam("settings")}>
            <Settings size={16} />打开掌机 Steam 设置
          </button>
          {#if feedback && feedbackFor === "settings"}
            <p role="status" class={failed ? "text-danger" : "text-ink"}>{feedback}</p>
          {/if}
        </div>
      </details>
    </section>
    <button bind:this={desktopButton} class="extra ld-sub-tile" disabled={busy} onclick={() => switchMode(true)}>
      <Monitor size={19} />
      <span>串流 Windows 桌面</span>
      <small>{streaming.status?.pcs.length ? "管理已添加的电脑" : "需要额外安装"}</small>
      <ChevronRight size={17} />
    </button>
  </div>
{/if}

<style>
  .stream-home { container-type:inline-size; }
  .intro {
    display:grid; grid-template-columns:minmax(0,1.25fr) minmax(0,1fr); align-items:center; gap:1rem;
    padding:1.55rem 1.8rem; border-radius:1rem; color:white;
    background:radial-gradient(ellipse at 80% 100%,#3055b2 0,transparent 60%),linear-gradient(118deg,#111b3b,#172e67 73%,#253f76);
  }
  .intro h2 { font-size:clamp(1.4rem,3.2cqi,1.9rem); font-weight:700; margin:.75rem 0 .45rem; line-height:1.3; }
  .intro p { font-size:.93rem; line-height:1.65; color:#d7e5ff; }
  .eyebrow,.extra,summary,button { display:flex; align-items:center; gap:.5rem; }
  .eyebrow { color:#cfdeff; font-size:.85rem; font-weight:550; flex-wrap:wrap; }
  .eyebrow span { border-radius:2rem; background:#53e3ba20; color:#a5f4d9; font-size:.76rem; padding:.2rem .6rem; }
  .devices { width:min(100%,24rem); justify-self:center; }
  button,summary { cursor:pointer; font-size:.9rem; font-weight:550; }
  button { min-height:2.6rem; border-radius:.7rem; padding:.6rem 1rem; }
  button:disabled { opacity:.6; cursor:default; }
  button :global(svg),summary :global(svg) { flex-shrink:0; }
  .launch { background:#f5f9ff; color:#113066; margin-top:1.1rem; font-weight:650; }
  .launch:hover { background:#dae8ff; }
  .launch:focus-visible { outline-color:white; }
  .how { padding:1.1rem 1.35rem .75rem; }
  ol { display:grid; gap:.65rem; margin:1rem 0; }
  li { display:flex; align-items:center; gap:.75rem; font-size:.94rem; line-height:1.6; }
  li span { display:grid; place-content:center; border-radius:50%; width:1.55rem; height:1.55rem; flex:none;
    font-size:.82rem; font-weight:650; color:var(--accent-main); background:var(--accent-soft); }
  .tip { font-size:.9rem; line-height:1.65; margin-bottom:.95rem; color:var(--text-muted); }
  .tip b { color:var(--accent-main); }
  details { border-top:1px solid var(--line-border); padding-top:.5rem; }
  summary { list-style:none; color:var(--accent-main); min-height:2.3rem; width:fit-content; }
  summary::-webkit-details-marker { display:none; }
  details[open] summary :global(svg) { transform:rotate(180deg); }
  .help { display:grid; gap:.6rem; justify-items:start; font-size:.875rem; color:var(--text-muted); padding:.4rem 0 .7rem; line-height:1.65; }
  .extra { text-align:left; padding:.84rem 1.2rem; color:var(--text-muted); gap:.7rem; width:100%; }
  .extra span { flex:1; color:var(--text-ink); }
  .extra small { font-size:.81rem; font-weight:400; }
  .extra:hover { background:var(--sidebar-hover-bg); }
  @container (max-width: 41rem) {
    .intro { grid-template-columns:minmax(0,1fr); padding:1.3rem; }
    .devices { display:none; }
    .extra { gap:.4rem; flex-wrap:wrap; }
  }
</style>
