<script lang="ts">
  import { portal } from "../portal";
  import {
    AppWindow,
    Archive,
    Copy,
    File,
    Folder,
    Info,
    ShieldCheck,
    X,
  } from "lucide-svelte";
  import type { EntryProperties } from "../explorer_types";
  import { formatBytes, formatTimeShort } from "../format";

  let {
    open = false,
    loading = false,
    togglingExec = false,
    error = null,
    propsData = null,
    onClose,
    onCopyPath,
    onToggleExecutable,
    onOpenArchive,
  }: {
    open: boolean;
    loading: boolean;
    togglingExec: boolean;
    error: string | null;
    propsData: EntryProperties | null;
    onClose: () => void;
    onCopyPath: (path: string) => void;
    onToggleExecutable: (next: boolean) => void;
    onOpenArchive: (path: string) => void;
  } = $props();
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:portal
    onclick={onClose}
    class="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-4"
  >
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      onclick={(e) => e.stopPropagation()}
      class="ld-glass-card w-full max-w-md p-4 space-y-3.5 border border-border-strong shadow-2xl"
    >
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2 min-w-0">
          <Info class="h-4 w-4 text-accent shrink-0" />
          <h3 class="text-sm font-semibold text-ink truncate">属性</h3>
        </div>
        <button
          type="button"
          aria-label="关闭属性窗口"
          onclick={onClose}
          class="rounded-lg p-1 text-ink-subtle hover:text-ink hover:bg-panel-alt cursor-pointer shrink-0"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      {#if loading}
        <div class="py-8 text-center text-xs text-ink-muted">正在计算文件与文件夹属性...</div>
      {:else if error}
        <div class="rounded-xl bg-red-500/12 border border-danger/35 p-3 text-xs text-danger">
          {error}
        </div>
      {:else if propsData}
        <!-- Top Item Banner -->
        <div class="ld-sub-tile p-3 flex items-center gap-3">
          <div class="h-10 w-10 rounded-xl bg-panel flex items-center justify-center border border-border shrink-0">
            {#if propsData.is_dir}
              <Folder class="h-5 w-5 text-warn" />
            {:else if propsData.is_archive}
              <Archive class="h-5 w-5 text-accent" />
            {:else if propsData.category === "appimage"}
              <AppWindow class="h-5 w-5 text-ok" />
            {:else}
              <File class="h-5 w-5 text-ink-muted" />
            {/if}
          </div>
          <div class="min-w-0 flex-1">
            <div class="text-xs font-semibold text-ink truncate" title={propsData.name}>
              {propsData.name}
            </div>
            <div class="text-[11px] text-ink-muted mt-0.5">{propsData.type_label}</div>
          </div>
        </div>

        <!-- Windows-Style Details Table -->
        <div class="ld-sub-tile divide-y divide-border/60 text-xs">
          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">模拟位置</span>
            <span class="text-ink text-right truncate" title={propsData.windows_display_path}>
              {propsData.windows_display_path}
            </span>
          </div>

          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">真实路径</span>
            <div class="flex items-center gap-1.5 min-w-0">
              <span class="font-mono text-[11px] text-ink-muted truncate" title={propsData.path}>
                {propsData.path}
              </span>
              <button
                type="button"
                title="复制路径"
                onclick={() => onCopyPath(propsData.path)}
                class="rounded p-1 text-ink-subtle hover:text-ink hover:bg-panel cursor-pointer shrink-0"
              >
                <Copy class="h-3 w-3" />
              </button>
            </div>
          </div>

          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">占用大小</span>
            <span class="font-mono text-[11px] font-semibold text-ink tabular-nums text-right">
              {formatBytes(propsData.size_bytes)}
              {#if propsData.scan_truncated}
                <span class="font-normal text-ink-subtle">（已统计前 25,000 项）</span>
              {/if}
            </span>
          </div>

          {#if propsData.is_dir}
            <div class="px-3 py-2 flex items-center justify-between gap-3">
              <span class="text-ink-muted shrink-0">包含项目</span>
              <span class="font-mono text-[11px] text-ink tabular-nums">
                {propsData.contained_files} 个文件，{propsData.contained_folders} 个文件夹
              </span>
            </div>
          {/if}

          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">修改时间</span>
            <span class="font-mono text-[11px] text-ink tabular-nums">
              {propsData.modified_at ? formatTimeShort(propsData.modified_at) : "—"}
            </span>
          </div>

          <div class="px-3 py-2 flex items-center justify-between gap-3">
            <span class="text-ink-muted shrink-0">Linux 权限</span>
            <span class="font-mono text-[11px] text-ink-muted">
              {propsData.permissions_human} ({propsData.permissions_octal})
            </span>
          </div>
        </div>

        <!-- Executable Toggle (Windows-friendly permission switch for .AppImage / .sh) -->
        {#if propsData.can_toggle_executable}
          <div class="ld-sub-tile px-3 py-2.5 flex items-center justify-between gap-3">
            <div class="min-w-0">
              <div class="flex items-center gap-1.5 text-xs font-medium text-ink">
                <ShieldCheck class="h-3.5 w-3.5 text-ok shrink-0" />
                <span>允许作为程序运行 (u+x)</span>
              </div>
              <div class="text-[10px] text-ink-muted mt-0.5">
                相当于 Windows 中信任可执行程序，开启后双击即可直接运行
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={propsData.is_executable}
              aria-label="切换可执行权限"
              disabled={togglingExec}
              onclick={() => onToggleExecutable(!propsData.is_executable)}
              class="ld-switch relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 cursor-pointer disabled:opacity-50"
            >
              <span
                class="inline-block h-5 w-5 rounded-full bg-white shadow transition-transform duration-150 {propsData.is_executable
                  ? 'translate-x-5'
                  : 'translate-x-0'}"
              ></span>
            </button>
          </div>
        {/if}

        <div class="flex items-center justify-between gap-2 pt-1">
          {#if propsData.is_archive}
            <button
              type="button"
              onclick={() => onOpenArchive(propsData.path)}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
            >
              <Archive class="h-3.5 w-3.5" />
              <span>查看 / 解压此压缩包</span>
            </button>
          {:else}
            <span></span>
          {/if}
          <button
            type="button"
            onclick={onClose}
            class="ld-btn-ghost rounded-xl px-4 py-1.5 text-xs font-medium cursor-pointer"
          >
            确定
          </button>
        </div>
      {/if}
    </div>
  </div>
{/if}
