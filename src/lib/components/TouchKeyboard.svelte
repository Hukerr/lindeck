<script lang="ts">
  import { onMount } from "svelte";
  import { Check, Keyboard, MoveVertical, TextCursorInput, X } from "lucide-svelte";
  import { touchKeyboard, type TouchKeyboardStatus } from "../ime_api";
  import notice from "../pinyin.NOTICE.txt?raw";

  let status = $state<TouchKeyboardStatus | null>(null);
  let busy = $state(false);
  let error = $state("");
  let confirmStop = $state(false);
  let authorize = $state(false);
  let sample = $state("");
  let testBox: HTMLInputElement;
  let destroyed = false;
  let request = 0;

  async function refresh() {
    if (busy || document.hidden) return;
    const id = ++request;
    try {
      const current = await touchKeyboard("status");
      if (destroyed || request !== id) return;
      status = current;
      if (current.running) authorize = false;
      if (!current.running) confirmStop = false;
    } catch (e) {
      if (!destroyed && request === id) error = String(e);
    }
  }

  onMount(() => {
    void refresh();
    const timer = window.setInterval(refresh, 2500);
    return () => {
      destroyed = true;
      window.clearInterval(timer);
    };
  });

  async function change(action: "show" | "stop") {
    if (busy) return;
    busy = true;
    ++request;
    error = "";
    confirmStop = false;
    try {
      const current = await touchKeyboard(action, authorize);
      if (destroyed) return;
      status = current;
      authorize = false;
      if (action === "show" && current.running) {
        testBox.focus({ preventScroll: true });
        testBox.scrollIntoView({ block: "start", behavior: "instant" });
      }
    } catch (e) {
      if (!destroyed) error = String(e);
    } finally {
      if (!destroyed) busy = false;
    }
  }
</script>

<svelte:window onfocus={refresh} />

<section class="ld-glass-card min-w-0 overflow-hidden">
  <div class="flex flex-wrap items-center justify-between gap-3 px-5 py-4 border-b border-border/80">
    <div class="flex items-center gap-3">
      <div class="rounded-xl bg-accent-soft text-accent p-2.5">
        <Keyboard class="w-5 h-5" />
      </div>
      <div>
        <h2 class="ld-section-title">掌机触屏键盘</h2>
        <p class="mt-1 text-xs text-ink-muted">26 键全键盘 · 离线拼音 · 桌面悬浮窗</p>
      </div>
    </div>
    <div class="flex gap-2 items-center">
      {#if status?.running}
        <button type="button" disabled={busy} class="ld-btn-ghost rounded-xl text-sm px-3 py-2.5 cursor-pointer"
          onclick={() => confirmStop = !confirmStop}>关闭键盘</button>
      {/if}
      <button type="button" class="ld-btn-pri flex items-center gap-2 rounded-xl text-sm font-semibold px-5 py-2.5 cursor-pointer disabled:opacity-50"
        disabled={busy || !status || !!status.unavailable} onclick={() => change("show")}>
        <Keyboard class="w-4 h-4" />
        {busy ? "请稍候…" : status?.running ? "显示键盘" : "打开键盘"}
      </button>
    </div>
  </div>
  <div class="p-5 space-y-4">
    {#if error || status?.unavailable}
      <p class="text-sm text-warn" role="status">{error || status?.unavailable}</p>
    {/if}
    {#if confirmStop}
      <div class="bg-warn/10 rounded-xl p-3 flex items-center gap-3 text-sm">
        <p class="flex-1 text-ink">关闭会丢弃键盘里尚未上屏的文字。</p>
        <button type="button" class="ld-btn-ghost rounded-lg px-3 py-2 cursor-pointer"
          onclick={() => confirmStop = false}>保留</button>
        <button type="button" class="ld-btn-pri rounded-lg px-3 py-2 cursor-pointer"
          onclick={() => change("stop")}>确认关闭</button>
      </div>
    {/if}
    <div class="relative">
      <input bind:this={testBox} bind:value={sample} aria-label="触屏键盘试打" autocomplete="off"
        inputmode="none" spellcheck={false} placeholder="在这里试打，或切到要输入文字的应用"
        class="w-full bg-panel-alt/60 rounded-xl text-base text-ink border border-border focus:border-accent focus:outline-none pl-4 pr-12 py-3 scroll-mt-6" />
      {#if sample}
        <button class="absolute right-1 top-1/2 -translate-y-1/2 p-2.5 text-ink-muted cursor-pointer" type="button"
          aria-label="清空试打" onclick={() => { sample = ""; testBox.focus(); }}><X class="w-4 h-4" /></button>
      {/if}
    </div>
    {#if status?.running}
      <div class="flex flex-wrap items-center gap-2 text-sm text-ink-muted">
        <span class="inline-flex gap-1 items-center font-medium text-ok">
          <Check class="w-4 h-4" />键盘已打开
        </span>
        试试混拼 <b class="text-ink font-mono">nihaosj</b>，点空格选「你好世界」。
      </div>
    {:else if status?.wayland}
      <label class="flex gap-3 text-sm items-start cursor-pointer">
        <input type="checkbox" bind:checked={authorize} disabled={busy} class="w-4 h-4 mt-0.5 accent-accent" />
        <span>
          <span class="font-medium text-ink">请求本次 Wayland 键盘控制权限</span>
          <span class="block text-xs mt-1 text-ink-muted leading-relaxed">
            原生 Wayland 窗口无法自动粘贴时再选。系统会弹出授权框，只请求模拟按键，关闭键盘后结束。
          </span>
        </span>
      </label>
    {/if}
    <p class="text-xs text-ink-muted leading-relaxed">
      上屏使用系统剪贴板，可能留下复制历史。<span class="text-warn">请勿输入密码、验证码或其他敏感信息。</span>
    </p>
  </div>
</section>

<div class="grid grid-cols-2 gap-3">
  <section class="ld-glass-card p-4">
    <h3 class="ld-card-title flex items-center gap-2"><TextCursorInput class="h-4 w-4 text-accent" />选词与改字</h3>
    <p class="text-sm text-ink-muted mt-2 leading-relaxed">空格选首词，滑动候选栏翻页。带「≈」的是纠错建议。点「原文」可直接输入字母。</p>
    <p class="text-sm text-ink-muted mt-2 leading-relaxed">滑动空格修改拼音，长按退格连续删除。点「整句」可先编辑，再上屏或复制。</p>
  </section>
  <section class="ld-glass-card p-4">
    <h3 class="ld-card-title flex items-center gap-2"><MoveVertical class="h-4 w-4 text-accent" />移开与唤回</h3>
    <p class="text-sm text-ink-muted mt-2 leading-relaxed">挡住输入框时点「上移」。收起后点屏幕右侧的「键盘」，也可以从 LinDeck 托盘菜单打开。</p>
    <p class="text-sm text-ink-muted mt-2 leading-relaxed">只在桌面模式使用，退出 LinDeck 时关闭。游戏模式仍可用 Steam + X。</p>
  </section>
</div>
<details class="text-xs text-ink-muted">
  <summary class="cursor-pointer py-1">离线词库与开源许可</summary>
  <p class="mt-2">LinDeck 将 Android PinyinIME 的 65,105 条读音记录编成全拼、简拼和混拼索引，并补充常用词。选词偏好与接续词在关闭键盘时清空。</p>
  <pre class="mt-2 whitespace-pre-wrap break-words max-h-48 overflow-auto">{notice}</pre>
</details>
