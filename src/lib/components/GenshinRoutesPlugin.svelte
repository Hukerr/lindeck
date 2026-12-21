<script lang="ts">
  import { onMount } from "svelte";
  import { version as routesVersion } from "../../../decky-genshin/plugin.json";
  import { ChevronDown, Compass, Download, RefreshCw, Wrench } from "lucide-svelte";
  import { diagnoseDeckyRecovery, installOrSwitchDeckyLoader, repairDeckyServiceAndCef } from "../gamemode_api";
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
  let repair = $state<"repair" | "stable" | null>(null);
  let repairing = $state(false);
  let repairHint = $state("");
  let busy = $derived(checking || installing || repairing);
  let result = $state("");
  let error = $state("");
  let disabled = $derived(status?.installed_version != null && !status.enabled);
  let canInstall = $derived(status?.bundled && status.decky_ready && !status.restart_blocker && !status.safe_mode && !disabled);

  async function checkStatus() {
    if (busy) return;
    checking = true;
    confirming = false;
    repair = null;
    repairHint = "";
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

  async function planRepair() {
    if (busy) return;
    checking = true;
    error = result = repairHint = "";
    repair = null;
    try {
      const report = await diagnoseDeckyRecovery(true);
      status = await inspectGenshinRoutesPlugin();
      if (!status.restart_blocker) {
        result = "Decky 的重启条件已恢复，请到游戏模式确认插件是否出现。";
      } else {
        repairHint = report.icon_hint;
        if (report.icon_action === "repair" || report.icon_action === "stable") {
          repair = report.icon_action;
        }
      }
    } catch (e) {
      error = String(e);
    } finally {
      checking = false;
    }
  }

  async function confirmRepair() {
    if (busy || !repair) return;
    repairing = true;
    error = result = "";
    try {
      // Never reinstall the routes ZIP as a side effect of fixing the loader.
      const report = await diagnoseDeckyRecovery(true);
      if (report.icon_action !== repair) {
        error = "Decky 状态已变化，请重新检测。";
        return;
      }
      const done = repair === "stable"
        ? await installOrSwitchDeckyLoader("stable")
        : await repairDeckyServiceAndCef();
      const message = done.message + (done.backup_path ? " 配置备份位于 " + done.backup_path : "");
      if (done.ok) result = message;
      else error = message;
    } catch (e) {
      error = String(e);
    } finally {
      repair = null;
      repairHint = "";
      await rereadAfterAction();
      repairing = false;
    }
  }

  async function rereadAfterAction() {
    try {
      status = await inspectGenshinRoutesPlugin();
    } catch {
      status = null;
      error = [error, "未能复检插件状态，请重新检测。"].filter(Boolean).join(" ");
    }
  }

  async function confirmInstall() {
    if (!confirming || !canInstall || busy) return;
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
    } catch (e) {
      error = String(e);
    } finally {
      await rereadAfterAction();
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
            <span class="text-xs {disabled || status.restart_blocker ? 'text-warn' : 'text-ok'}">
              {disabled ? "已停用" : status.restart_blocker ? "文件已写入" : "已安装"} {status.installed_version}
            </span>
          {/if}
        </div>
        <p class="text-xs text-ink-muted">九区攻略跟跑 · 独立地下地图 · 自定义背键</p>
        <p class="text-xs text-ink-muted">圆图随角色转向，显示距离和下一步。侧栏顶部可关闭助手并保留断点。</p>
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
          disabled={busy || confirming}
          onclick={() => (confirming = true)}
        >
          {#if installing}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />正在安装…
          {:else}
            <Download class="h-3.5 w-3.5" />
            {["0.1.0", "0.2.0", "0.3.0", "0.3.1", "0.4.0", "0.5.0", "0.6.0", "0.7.0", "0.7.1", "0.8.0", "0.8.1", "0.8.2", "0.8.3"].includes(status?.installed_version ?? "") ? "更新到 " + routesVersion : status?.installed_version != null ? "重新安装" : "安装跑图助手"}
          {/if}
        </button>
      {:else}
        <button
          type="button"
          disabled={busy}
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
      {#if status.restart_blocker}
        <div class="space-y-2 rounded-lg bg-warn/10 border border-warn/30 p-3">
          <p class="font-semibold text-warn">Decky 服务暂时无法安全重启</p>
          <p class="break-words text-ink-body">{status.restart_blocker}</p>
          {#if status.installed_version && !disabled}
            <p>已找到助手文件。先修复 Decky，再到游戏模式确认加载，无需反复安装助手。</p>
          {/if}
          {#if repairHint && repairHint !== status.restart_blocker}
            <p class="text-ink-body">{repairHint}</p>
          {/if}
          {#if repair}
            <p>将备份已有配置，{repair === "stable" ? "联网下载并安装正式版 Decky Loader" : "离线修复服务目录、系统服务和 CEF 标记"}，并重启 Decky。其他插件会短暂中断，可能需要管理员授权。</p>
            <div class="flex flex-wrap items-center gap-2">
              <button type="button" disabled={busy} class="ld-btn-pri rounded-lg px-3 py-2 cursor-pointer" onclick={confirmRepair}>
                {repairing ? "正在修复并复检…" : "确认修复并重启 Decky"}
              </button>
              <button type="button" disabled={busy} class="ld-btn-ghost rounded-lg px-3 py-2 cursor-pointer" onclick={() => { repair = null; repairHint = ""; }}>取消</button>
            </div>
          {:else if !repairHint}
            <button type="button" disabled={busy} class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-3 py-2 cursor-pointer disabled:opacity-50" onclick={planRepair}>
              <Wrench class="h-3.5 w-3.5" />检查 Decky 修复方案
            </button>
          {/if}
        </div>
      {:else if !status.decky_ready}
        请先到「游戏模式与插件 → 找回小插头」安装或修复 Decky Loader。
      {:else if status.safe_mode}
        正处于安全模式，请在「游戏模式与插件」中退出安全模式后再安装。
      {:else if disabled}
        请在「游戏模式与插件 → 已装管理」中重新启用跑图助手。
      {/if}
      {#if !status.bundled && status.installed_version == null}
        此版本未内置插件包。可在「游戏模式与插件 → 导入本地 .zip」选择
        <code class="font-mono break-all">LinDeckGenshinRoutes-{routesVersion}.zip</code>。
      {/if}
    </div>
  {/if}

  {#if confirming}
    <div class="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-amber-500/35 bg-amber-500/10 p-3 text-xs">
      <p class="flex-1 min-w-[200px] leading-relaxed text-ink">
        将安装跑图助手 {routesVersion} 并<strong>重启 Decky</strong>，其他插件会短暂中断。保留已有设置，可能需要管理员授权。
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
      <li>把游戏小地图固定为北向上，点「开始跟跑」。默认收起侧栏回到游戏。若 Steam 快捷方式改了名，先确认当前游戏是原神再绑定。</li>
      <li>「路线」可选九个地区、独立分段或最近断点。「璃月」下可选「地表全收」，进入层岩巨渊地下后再选「矿区连跑」。各条路线单独保留断点。</li>
      <li>「设置 → 到点后」可选 1、3、5、9 秒或手动切点。升级会保留原来的停留时间。取景偏了，在「校准小地图」里点「自动对准」。</li>
      <li>青色箭头朝上，地形随角色转向，金色标记指向当前目标。只有青点时按北向上看图。丢失定位后暂停切点，白圈「起」表示路线起点。退出游戏后需重新开启定位。</li>
      <li>不跑图时，在侧栏顶部点「关闭跑图助手」，浮窗和定位都会停止。下次可从断点继续导航。</li>
      <li>「设置 → 背键」可单独分配 L4、R4、L5、R5。先在 Steam Input 里取消要交给助手的按键映射。收起侧栏后，默认按 R4 确认、R5 跳过待核。</li>
      <li>自动切点只记待核。地下矿区需要核对高度并手动确认，背键无响应时可用侧栏操作。</li>
    </ol>
  {/if}
</section>
