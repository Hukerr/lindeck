<script lang="ts">
  import { Archive, Check, File, Folder, X } from "lucide-svelte";
  import { tick } from "svelte";
  import type { CompressArchiveFormat, FileEntry } from "../explorer_types";
  import { portal } from "../portal";

  let {
    open = false,
    busy = false,
    error = null,
    entries = [],
    destDisplayPath = "",
    onClose,
    onSubmit,
  }: {
    open: boolean;
    busy: boolean;
    error: string | null;
    entries: FileEntry[];
    destDisplayPath: string;
    onClose: () => void;
    onSubmit: (archiveName: string, format: CompressArchiveFormat) => void;
  } = $props();

  let archiveName = $state("");
  let format = $state<CompressArchiveFormat>("zip");
  let inputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (open) {
      format = "zip";
      if (entries.length === 1) {
        const name = entries[0].name;
        const dot = !entries[0].is_dir ? name.lastIndexOf(".") : -1;
        archiveName = dot > 0 ? name.slice(0, dot) : name;
      } else {
        archiveName = `打包归档_${entries.length}项`;
      }
      tick().then(() => {
        inputEl?.focus();
        inputEl?.select();
      });
    }
  });

  function submit() {
    const clean = archiveName.trim();
    if (!clean || busy) return;
    onSubmit(clean, format);
  }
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
        <div class="flex items-center gap-2">
          <Archive class="h-4 w-4 text-accent" />
          <h3 class="text-sm font-semibold text-ink">添加到压缩包</h3>
        </div>
        <button
          type="button"
          aria-label="关闭压缩弹窗"
          onclick={onClose}
          class="rounded-lg p-1 text-ink-subtle hover:text-ink hover:bg-panel-alt cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="space-y-3 text-xs">
        <div class="text-[11px] text-ink-muted truncate" title={destDisplayPath}>
          保存位置：{destDisplayPath}
        </div>

        <!-- Selected items preview -->
        <div class="rounded-xl border border-border bg-panel-alt/65 p-2.5 max-h-28 overflow-y-auto space-y-1">
          {#each entries.slice(0, 6) as item (item.path)}
            <div class="flex items-center gap-2 text-[11px] text-ink truncate">
              {#if item.is_dir}
                <Folder class="h-3.5 w-3.5 text-warn shrink-0" />
              {:else}
                <File class="h-3.5 w-3.5 text-ink-muted shrink-0" />
              {/if}
              <span class="truncate">{item.name}</span>
            </div>
          {/each}
          {#if entries.length > 6}
            <div class="text-[10px] text-ink-subtle pl-5">
              ... 共 {entries.length} 个选中项目
            </div>
          {/if}
        </div>

        <!-- Archive Format Choice -->
        <div class="grid grid-cols-2 gap-2">
          <button
            type="button"
            onclick={() => (format = "zip")}
            class="rounded-xl border p-2.5 text-left cursor-pointer transition-all {format === 'zip'
              ? 'border-accent bg-accent-soft/75 text-ink'
              : 'border-border bg-panel-alt/50 text-ink-muted hover:text-ink'}"
          >
            <div class="flex items-center justify-between">
              <span class="font-mono font-semibold text-xs">.ZIP</span>
              <span class="rounded bg-accent/15 px-1.5 py-0.2 text-[9px] font-medium text-accent">
                推荐
              </span>
            </div>
            <div class="mt-0.5 text-[10px] text-ink-muted">Windows / SteamOS 通用</div>
          </button>

          <button
            type="button"
            onclick={() => (format = "tar_gz")}
            class="rounded-xl border p-2.5 text-left cursor-pointer transition-all {format === 'tar_gz'
              ? 'border-accent bg-accent-soft/75 text-ink'
              : 'border-border bg-panel-alt/50 text-ink-muted hover:text-ink'}"
          >
            <div class="font-mono font-semibold text-xs">.TAR.GZ</div>
            <div class="mt-0.5 text-[10px] text-ink-muted">Linux 标准压缩格式</div>
          </button>
        </div>

        <!-- Archive Name Input -->
        <div class="space-y-1">
          <label for="compress-name-input" class="block text-[11px] font-medium text-ink-muted">
            压缩包文件名
          </label>
          <div class="flex items-center gap-1.5">
            <input
              id="compress-name-input"
              bind:this={inputEl}
              type="text"
              bind:value={archiveName}
              onkeydown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  submit();
                }
              }}
              placeholder="输入压缩包名称..."
              class="flex-1 rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
            />
            <span class="font-mono text-xs text-ink-subtle shrink-0">
              {format === "zip" ? ".zip" : ".tar.gz"}
            </span>
          </div>
        </div>
      </div>

      {#if error}
        <div class="rounded-lg bg-red-500/12 border border-danger/35 px-2.5 py-1.5 text-[11px] text-danger">
          {error}
        </div>
      {/if}

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={onClose}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          disabled={busy || !archiveName.trim()}
          onclick={submit}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        >
          <Check class="h-3.5 w-3.5" />
          <span>{busy ? "正在压缩..." : "开始压缩"}</span>
        </button>
      </div>
    </div>
  </div>
{/if}
