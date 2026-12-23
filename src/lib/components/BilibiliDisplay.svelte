<script lang="ts">
  import { Check, Gamepad2, Monitor, RotateCcw } from "lucide-svelte";
  import { DEFAULT_WINDOWS_DISPLAY, type WindowsDisplaySettings } from "../software_api";

  let {
    settings = DEFAULT_WINDOWS_DISPLAY,
    running,
    disabled,
    onChange,
  }: {
    settings: WindowsDisplaySettings;
    running: boolean;
    disabled: boolean;
    onChange: (settings: WindowsDisplaySettings) => void;
  } = $props();

  const toggles = [
    { key: "hide_title_bar", label: "隐藏系统标题栏", detail: "保留哔哩哔哩的窗口按钮" },
    { key: "fit_work_area", label: "适配桌面可用区域", detail: "启动时最大化，给任务栏留出空间" },
  ] as const;
  const scales = [null, 80, 90, 100] as const;
  const handheld: WindowsDisplaySettings = {
    hide_title_bar: true,
    fit_work_area: true,
    scale_percent: 90,
  };

  function matches(preset: WindowsDisplaySettings) {
    return settings.hide_title_bar === preset.hide_title_bar &&
      settings.fit_work_area === preset.fit_work_area &&
      settings.scale_percent === preset.scale_percent;
  }
</script>

<section aria-label="窗口与缩放" class="ld-sub-tile p-4 space-y-3 min-w-0">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex flex-wrap items-center gap-2">
      <Monitor class="h-4 w-4 text-accent" />
      <h3 class="text-sm font-semibold text-ink">窗口与缩放</h3>
      <span class="text-xs {running ? 'text-warn' : 'text-ink-muted'}">
        {running ? "请从系统托盘完全退出哔哩哔哩，再重新启动" : "下次启动 Windows 客户端时生效"}
      </span>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <button
        type="button"
        title="开启两项窗口设置并将界面缩放设为 90%"
        disabled={disabled || matches(handheld)}
        onclick={() => onChange(handheld)}
        class="ld-btn-ghost inline-flex min-h-9 items-center gap-1.5 rounded-xl px-3 text-xs font-medium text-accent cursor-pointer disabled:cursor-default"
      >
        {#if matches(handheld)}
          <Check class="h-4 w-4" /> 已选掌机推荐
        {:else}
          <Gamepad2 class="h-4 w-4" /> 应用掌机推荐
        {/if}
      </button>
      <button
        type="button"
        disabled={disabled || matches(DEFAULT_WINDOWS_DISPLAY)}
        onclick={() => onChange(DEFAULT_WINDOWS_DISPLAY)}
        class="ld-btn-ghost inline-flex min-h-9 items-center gap-1.5 rounded-xl px-3 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RotateCcw class="h-3.5 w-3.5" /> 恢复默认
      </button>
    </div>
  </div>

  <div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-[1fr_1fr_minmax(17rem,1.2fr)] gap-2.5">
    {#each toggles as toggle (toggle.key)}
      {@const enabled = settings[toggle.key]}
      <button
        type="button"
        role="switch"
        aria-label={toggle.label}
        aria-checked={enabled}
        {disabled}
        onclick={() => onChange({ ...settings, [toggle.key]: !enabled })}
        class="min-w-0 flex items-center justify-between gap-2 rounded-xl border border-border bg-panel p-3 text-left hover:border-border-strong cursor-pointer disabled:opacity-60"
      >
        <span class="space-y-1">
          <span class="block text-sm font-medium text-ink">{toggle.label}</span>
          <span class="block text-xs leading-relaxed text-ink-muted">{toggle.detail}</span>
        </span>
        <span class="inline-flex h-5 w-9 shrink-0 rounded-full p-0.5 transition-colors {enabled ? 'bg-accent' : 'bg-ink-subtle/60'}">
          <span class="h-4 w-4 rounded-full bg-white shadow transition-transform {enabled ? 'translate-x-4' : ''}"></span>
        </span>
      </button>
    {/each}

    <div class="min-w-0 rounded-xl border border-border bg-panel px-3 py-2.5 space-y-1.5 sm:col-span-2 xl:col-span-1">
      <div class="flex flex-wrap items-center justify-between gap-1">
        <span class="text-sm font-medium text-ink">界面缩放</span>
        <span class="text-xs text-ink-muted">掌机推荐 90%</span>
      </div>
      <div class="ld-seg grid grid-cols-[1.5fr_1fr_1fr_1fr] gap-0.5" role="group" aria-label="界面缩放">
        {#each scales as scale (scale)}
          {@const active = settings.scale_percent === scale}
          <button
            type="button"
            aria-pressed={active}
            disabled={disabled || active}
            onclick={() => onChange({ ...settings, scale_percent: scale })}
            class="min-h-8 rounded-lg text-xs tabular-nums font-medium cursor-pointer disabled:cursor-default {active
              ? 'ld-seg-active text-ink'
              : 'text-ink-muted hover:text-ink'}"
          >
            {scale === null ? "跟随系统" : `${scale}%`}
          </button>
        {/each}
      </div>
    </div>
  </div>
</section>
