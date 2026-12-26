<script lang="ts">
  import { onMount } from "svelte";
  import { version as routesVersion } from "../../../decky-genshin/plugin.json";
  import { version as videoVersion } from "../../../decky-genshin-video/plugin.json";
  import { ChevronDown, Compass, Download, Film, RefreshCw, Wrench } from "lucide-svelte";
  import { diagnoseDeckyRecovery, installOrSwitchDeckyLoader, repairDeckyServiceAndCef } from "../gamemode_api";
  import {
    inspectGenshinPlugin,
    installGenshinPlugin,
    type GenshinPluginKind,
    type GenshinPluginStatus,
  } from "../games_api";

  let { kind }: { kind: GenshinPluginKind } = $props();
  let video = $derived(kind === "video");
  let label = $derived(video ? "视频跟跑助手" : "跑图助手");
  let version = $derived(video ? videoVersion : routesVersion);
  let directory = $derived(video ? "LinDeckGenshinVideo" : "LinDeckGenshinRoutes");
  let status = $state<GenshinPluginStatus | null>(null);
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

  function isOlder(installed: string, bundled: string) {
    if (!/^\d+\.\d+\.\d+$/.test(installed)) return false;
    const local = installed.split(".").map(Number);
    const target = bundled.split(".").map(Number);
    const idx = local.findIndex((part, i) => part !== target[i]);
    return idx !== -1 && local[idx] < target[idx];
  }

  async function checkStatus() {
    if (busy) return;
    checking = true;
    confirming = false;
    repair = null;
    repairHint = "";
    error = "";
    result = "";
    try {
      status = await inspectGenshinPlugin(kind);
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
      status = await inspectGenshinPlugin(kind);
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
      // Fixing the loader must not reinstall either plugin.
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
      status = await inspectGenshinPlugin(kind);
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
      const installed = await installGenshinPlugin(kind, true);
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

<section class="ld-sub-tile px-3.5 py-3 space-y-2.5 min-w-0" aria-label="原神{label}">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex items-center gap-2.5 flex-1 min-w-[220px]">
      <span class="h-9 w-9 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
        {#if video}<Film class="h-5 w-5" />{:else}<Compass class="h-5 w-5" />{/if}
      </span>
      <div class="min-w-0 space-y-1">
        <div class="flex items-center gap-2 flex-wrap">
          <h3 class="text-sm font-semibold text-ink">原神{label}</h3>
          <span class="text-xs text-ink-muted">独立 Decky 插件</span>
          {#if status?.installed_version != null}
            <span class="text-xs {disabled || status.restart_blocker ? 'text-warn' : 'text-ok'}">
              {disabled ? "已停用" : status.restart_blocker ? "文件已写入" : "已安装"} {status.installed_version}
            </span>
          {/if}
        </div>
        {#if video}
          <p class="text-xs text-ink-muted">B 站「你的影月月」· 9 个地区 · 687 个分 P</p>
          <p class="text-xs text-ink-muted">在游戏浮窗里边看边跑，支持点位跳转、倍速和断点续播。需联网，可单独安装。</p>
        {:else}
          <p class="text-xs text-ink-muted">九区攻略跟跑 · 任务自动指引 · 独立地下地图 · 自定义背键</p>
          <p class="text-xs text-ink-muted">圆图随角色转向，显示距离和下一步。侧栏顶部可关闭助手并保留断点。</p>
        {/if}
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
            {#if status?.installed_version == null}
              安装{label}
            {:else if isOlder(status.installed_version, version)}
              更新到 {version}
            {:else}
              重新安装
            {/if}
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
        请在「游戏模式与插件 → 已装管理」中重新启用{label}。
      {/if}
      {#if !status.bundled && status.installed_version == null}
        此版本未内置插件包。可在「游戏模式与插件 → 导入本地 .zip」选择
        <code class="font-mono break-all">{directory}-{version}.zip</code>。
      {/if}
    </div>
  {/if}

  {#if confirming}
    <div class="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-amber-500/35 bg-amber-500/10 p-3 text-xs">
      <p class="flex-1 min-w-[200px] leading-relaxed text-ink">
        将安装{label} {version} 并<strong>重启 Decky</strong>，其他插件会短暂中断。保留已有设置，可能需要管理员授权。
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
      <li>回到游戏模式，在《原神》中按「…」，打开小插头，选择「原神{label}」。</li>
      {#if video}
        <li>在「章节」选择地区、攻略和分 P。从头播放或选择点位提前 5 秒开始。自定义快捷方式可在「设置」中绑定。</li>
        <li>收起侧栏后浮窗继续播放。「播放」里可以暂停、前进或后退 10 秒、调节音量和倍速。关闭视频会保存本机进度。</li>
        <li>在「设置」调整浮窗大小、位置和自动连播。背键默认关闭，开启前请先取消相同的 Steam Input 或地图助手背键映射。</li>
        <li>可在「播放」中用手机哔哩哔哩扫码登录。默认优先选择 720P，侧栏显示实际播放分辨率。可选清晰度由 B 站和账号权限决定。</li>
      {:else}
        <li>在游戏里把小地图固定为北向上。新用户直接点「开始跑图」，默认从蒙德风起地出发。若 Steam 快捷方式改了名，先确认当前游戏是原神再绑定。</li>
        <li>想换国家，点「地区」再选一个全收集地区。拿到奖励后确认，机关按提示核对。退出游戏后再进，点「继续跑图」。</li>
        <li>沿用旧进度时可点「接着全收集」。没建过副本且已有进度时会先保留原档。已确认的点自动略过，缺的点会继续安排。已切回原档时，先看清当前用的是哪份存档。</li>
        <li>「地区 → 待回访」汇总暂缓、跨日和待核目标。点「更多功能」可查任务与道具、最近断点、原片或专项。预览分段和地图时，点「跳到这里」才移动断点。按 B 返回。</li>
        <li>去地下矿区、渊下宫、旧日之海、远古圣山或霜月时，按提示在游戏内切图，再点「已切图，继续跑图」。</li>
        <li>在「任务 → 开启自动指引」收起侧栏，保持游戏左侧的简中追踪目标可见。也可点「手动选任务」指定起始步骤，自己翻步或「只自动跟这条」。手动翻步不读画面。点「切回自动识别」可重新跟随游戏目标。</li>
        <li>遇到前置任务，在「跟跑」或待回访的目标上点「查相关任务」。机关有分步提示时可展开「查看机关操作」。查阅和返程都不会确认收集。</li>
        <li>在「任务 → 查阅任务库」查看攻略、视频或联网更新。邀约可搜结局名，隐藏任务和旅闻可按本地攻略手动翻步。</li>
        <li>临时去做任务，在「跟跑」点「记住这里，去做任务」，回来点「带我回去」。已经离开了可直接点「怎么回到当前点」，看锚点、已知入口和目标。返程手动切步，不记收集。</li>
        <li>蒙德与龙脊雪山沿途会收石堆和木匣。做「山中之物」时到碎片附近点「带我找深赤之石」，破冰并启动后再勾手记。</li>
        <li>璃月沿途收木匣和石堆。地中之盐的封印未开，可暂缓同门的三处目标。九颗追叙之石没备齐可暂缓靖世九柱。到地下火药库第二把钥匙旁可走密道进天工峡密室。</li>
        <li>稻妻从离岛开始。整段进不去时可暂缓。水月池先捞四只木匣再二次排水。进入渊下宫后跟着收键纹、解封和领奖。</li>
        <li>须弥沿路收石堆与木匣。地下锚点没开可从地表走，缺道具时展开「查看前置与来源」。在尖碑按图案找圣章石，补到后点「回去复原」。</li>
        <li>枫丹从海露港出发，水下可查借力方法。凝水体或高塔位置不同，在「任务与道具」调整剧情地形。从佩特莉可镇跟「谐律上的咏叙诗」进旧日之海。</li>
        <li>纳塔从救龙伙伴开始。缺曜石环可只暂缓秘藏。找不到火神瞳起跳点时，完成进场步骤，再看有没有「先去取瞳起点」。跟「纳华钦之跃」入山，取得跨图道具后按提示回纳塔。</li>
        <li>挪德卡莱从七区连跑到霜月。一次性剧情秘境可将剩余目标转待核。至冬镜门先按提示入门，再看门内方向。缺材料时可以只留当前一处待回访。</li>
        <li>空之神殿在「地区 → 更多功能 → 蒙德」里，进度单独计算。</li>
        <li>「设置 → 到点后」可选 1、3、5、9 秒或手动切点。升级会保留原来的停留时间。取景偏了，在「校准小地图」里点「自动对准」。</li>
        <li>青色箭头朝上，地形随角色转向，金色标记指向当前目标。只有青点时按北向上看图。丢失定位后暂停切点，白圈「起」表示路线起点。退出游戏后需重新开启定位。</li>
        <li>不跑图时，在侧栏顶部点「关闭跑图助手」，浮窗和定位都会停止。下次可从断点继续导航。</li>
        <li>在「设置 → 背键」启用操作。显示已连接 Deck 内置手柄后，四键都给助手用时可关闭原神布局里的「启用背部握把按键」。保留游戏映射的键请在助手中选「不使用」。收起侧栏后，默认松开 R4 确认、R5 跳过待核。</li>
        <li>自动切点只记待核。地下矿区需要核对高度并手动确认，背键无响应时可用侧栏操作。</li>
      {/if}
    </ol>
  {/if}
</section>
