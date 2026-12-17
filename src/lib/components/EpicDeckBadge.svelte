<script lang="ts">
  import { Ban, CheckCircle2, ChevronDown, CircleAlert, CircleHelp, LoaderCircle } from "lucide-svelte";
  import type { EpicDeckRating } from "../epic_api";

  let { rating }: { rating?: EpicDeckRating } = $props();
  let expanded = $state(false);

  const statuses = {
    verified: {
      label: "已验证", icon: CheckCircle2, color: "text-ok",
      description: "Steam 版通过了掌机兼容性测试，默认设置下即可使用手柄游玩。",
    },
    playable: {
      label: "可玩", icon: CircleAlert, color: "text-warn",
      description: "Steam 版可以游玩，部分操作可能需要触屏、屏幕键盘或手动调整设置。",
    },
    unsupported: {
      label: "不支持", icon: Ban, color: "text-danger",
      description: "Valve 将 Steam 版标为不支持，部分功能或游戏本身可能无法正常运行。",
    },
    unknown: {
      label: "未评级", icon: CircleHelp, color: "text-ink-muted",
      description: "已找到对应的 Steam 游戏，目前没有可用的 Steam Deck 评级。",
    },
    unmatched: {
      label: "暂无评级", icon: CircleHelp, color: "text-ink-muted",
      description: "未找到唯一匹配的 Steam 版本，暂时无法判断这款游戏的兼容性。",
    },
    unavailable: {
      label: "暂时未知", icon: CircleHelp, color: "text-ink-muted",
      description: "本次未能获取兼容性数据。联网后可点「刷新资料」重试。",
    },
    pending: {
      label: "查询中", icon: LoaderCircle, color: "text-ink-muted",
      description: "正在查询对应 Steam 版本的掌机评级，你可以继续浏览或安装。",
    },
  };
  const info = $derived(rating ? statuses[rating.status] ?? statuses.unknown : statuses.pending);
  const Icon = $derived(info.icon);
</script>

<div class="text-xs">
  <button
    type="button"
    class="group flex w-full min-h-5 items-center gap-1.5 rounded-md text-left cursor-pointer hover:text-accent focus-visible:outline-accent"
    aria-expanded={expanded}
    title={info.description}
    onclick={() => (expanded = !expanded)}
  >
    <Icon class="size-3.5 shrink-0 {info.color} {!rating ? 'motion-safe:animate-spin' : ''}" />
    <span class="font-medium text-ink">Steam Deck</span>
    <span class="font-semibold {info.color}">{info.label}</span>
    <span class="ml-auto text-ink-muted group-hover:text-accent">{rating?.appid ? "Steam 版参考" : "说明"}</span>
    <ChevronDown class="size-3.5 text-ink-muted transition-transform {expanded ? 'rotate-180' : ''}" />
  </button>
  {#if expanded}
    <div class="mt-1.5 space-y-1 rounded-lg bg-panel-alt px-2.5 py-2 text-ink-body leading-relaxed">
      <p>{info.description}</p>
      {#if rating?.appid}
        <p>Epic 版的启动器和反作弊组件可能影响实际运行。</p>
        <p class="text-ink-muted break-words">{rating.name} · {rating.checked_at.slice(0, 10)}</p>
      {/if}
    </div>
  {/if}
</div>
