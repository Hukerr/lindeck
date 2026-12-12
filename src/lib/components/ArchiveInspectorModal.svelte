<script lang="ts">
  import { portal } from "../portal";
  import {
    Archive,
    Check,
    File,
    Folder,
    FolderInput,
    FolderOpen,
    FolderOutput,
    Search,
    ShieldCheck,
    Sparkles,
    TriangleAlert,
    X,
  } from "lucide-svelte";
  import type {
    ArchiveInspection,
    ExtractArchiveMode,
    QuickPlace,
    VirtualDrive,
  } from "../explorer_types";
  import { formatBytes } from "../format";

  let {
    open = false,
    loading = false,
    extracting = false,
    error = null,
    inspection = null,
    initialCustomMode = false,
    currentDir = "",
    drives = [],
    quickPlaces = [],
    onClose,
    onExtract,
  }: {
    open: boolean;
    loading: boolean;
    extracting: boolean;
    error: string | null;
    inspection: ArchiveInspection | null;
    initialCustomMode?: boolean;
    currentDir: string;
    drives: VirtualDrive[];
    quickPlaces: QuickPlace[];
    onClose: () => void;
    onExtract: (
      mode: ExtractArchiveMode,
      customDestDir: string | null,
      createSubfolder: boolean,
    ) => void;
  } = $props();

  let entryFilter = $state("");
  let customPanelOpen = $state(false);
  let customDestPath = $state("");
  let customCreateSub = $state(true);

  $effect(() => {
    if (open) {
      entryFilter = "";
      customPanelOpen = initialCustomMode;
      customDestPath = currentDir;
      customCreateSub = inspection?.smart_will_create_folder ?? true;
    }
  });

  let filteredEntries = $derived.by(() => {
    const list = inspection?.entries ?? [];
    const q = entryFilter.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (e) => e.path.toLowerCase().includes(q) || e.name.toLowerCase().includes(q),
    );
  });

  let quickDestChips = $derived.by(() => {
    const chips: { label: string; path: string }[] = [];
    if (currentDir) chips.push({ label: "当前目录", path: currentDir });
    const wanted = ["desktop", "downloads", "documents"];
    for (const id of wanted) {
      const found = quickPlaces.find((p) => p.id === id);
      if (found && !chips.some((c) => c.path === found.path)) {
        chips.push({ label: `C: ${found.title}`, path: found.path });
      }
    }
    for (const d of drives) {
      if (d.is_removable && !chips.some((c) => c.path === d.path)) {
        chips.push({ label: `${d.letter} microSD`, path: d.path });
      }
    }
    return chips;
  });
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
      class="ld-glass-card w-full max-w-[740px] max-h-[84vh] flex flex-col border border-border-strong shadow-2xl overflow-hidden"
    >
      <!-- Header -->
      <div class="px-4 py-3 border-b border-border flex items-center justify-between gap-3 shrink-0">
        <div class="flex items-center gap-2.5 min-w-0">
          <div class="h-9 w-9 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
            <Archive class="h-4.5 w-4.5" />
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-2 min-w-0">
              <h3 class="text-sm font-semibold text-ink truncate" title={inspection?.archive_name ?? ""}>
                {inspection?.archive_name ?? "正在读取压缩包..."}
              </h3>
              {#if inspection?.format}
                <span class="rounded-md bg-accent-soft px-1.5 py-0.5 font-mono text-[10px] font-semibold text-accent shrink-0">
                  {inspection.format}
                </span>
              {/if}
            </div>
            {#if inspection}
              <div class="text-[11px] text-ink-muted tabular-nums flex flex-wrap items-center gap-2 mt-0.5">
                <span>包大小 {formatBytes(inspection.archive_size_bytes)}</span>
                <span>·</span>
                <span>共 {inspection.file_count} 文件 / {inspection.dir_count} 文件夹</span>
                {#if inspection.total_uncompressed_bytes > 0}
                  <span>·</span>
                  <span>解压约 {formatBytes(inspection.total_uncompressed_bytes)}</span>
                {/if}
              </div>
            {/if}
          </div>
        </div>

        <button
          type="button"
          aria-label="关闭压缩包窗口"
          onclick={onClose}
          class="rounded-lg p-1.5 text-ink-subtle hover:text-ink hover:bg-panel-alt cursor-pointer shrink-0"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Body -->
      <div class="flex-1 min-h-0 flex flex-col overflow-hidden">
        {#if loading}
          <div class="p-10 text-center text-xs text-ink-muted">
            正在解析压缩包目录结构并校验路径安全（Zip-Slip 防护）...
          </div>
        {:else if error}
          <div class="p-6 flex flex-col items-center gap-2.5 text-center">
            <TriangleAlert class="h-8 w-8 text-danger" />
            <div class="text-xs font-semibold text-ink">无法读取该压缩包</div>
            <div class="text-xs text-ink-muted max-w-md leading-relaxed">{error}</div>
          </div>
        {:else if inspection}
          <!-- Smart Extract Advice Banner -->
          <div class="px-4 py-2.5 border-b border-border bg-panel-alt/55 flex flex-wrap items-center justify-between gap-2 shrink-0">
            <div class="flex items-center gap-2 min-w-0 text-[11px]">
              {#if inspection.can_extract}
                <Sparkles class="h-3.5 w-3.5 text-accent shrink-0" />
                <span class="text-ink leading-snug">{inspection.smart_hint}</span>
              {:else}
                <TriangleAlert class="h-3.5 w-3.5 text-warn shrink-0" />
                <span class="text-warn">{inspection.missing_tool_hint ?? inspection.smart_hint}</span>
              {/if}
            </div>
            {#if inspection.can_extract}
              <span class="inline-flex items-center gap-1 rounded-md bg-ok/12 px-1.5 py-0.5 text-[10px] text-ok shrink-0">
                <ShieldCheck class="h-3 w-3" />
                安全校验通过 ({inspection.tool_name})
              </span>
            {/if}
          </div>

          <!-- Optional Custom Destination Panel -->
          {#if customPanelOpen}
            <div class="px-4 py-3 border-b border-border bg-accent-soft/25 space-y-2.5 shrink-0">
              <div class="flex items-center justify-between">
                <span class="text-xs font-semibold text-ink inline-flex items-center gap-1.5">
                  <FolderInput class="h-3.5 w-3.5 text-accent" />
                  选择解压目标位置
                </span>
                <button
                  type="button"
                  onclick={() => (customPanelOpen = false)}
                  class="text-[11px] text-ink-muted hover:text-ink cursor-pointer"
                >
                  收起
                </button>
              </div>

              <div class="flex flex-wrap items-center gap-1.5">
                {#each quickDestChips as chip (chip.path)}
                  <button
                    type="button"
                    onclick={() => (customDestPath = chip.path)}
                    class="rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors {customDestPath === chip.path
                      ? 'border-accent bg-accent text-white'
                      : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                  >
                    {chip.label}
                  </button>
                {/each}
              </div>

              <div class="flex flex-wrap items-center gap-2">
                <input
                  type="text"
                  bind:value={customDestPath}
                  placeholder="输入目标文件夹路径，如 ~/Downloads 或 /run/media/mmcblk0p1"
                  class="flex-1 min-w-[200px] rounded-xl border border-border bg-panel px-3 py-1.5 font-mono text-xs text-ink outline-none focus:border-accent"
                />
                <button
                  type="button"
                  disabled={extracting || !customDestPath.trim() || !inspection.can_extract}
                  onclick={() => onExtract("custom", customDestPath.trim(), customCreateSub)}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
                >
                  <Check class="h-3.5 w-3.5" />
                  {extracting ? "解压中..." : "立即解压到此处"}
                </button>
              </div>

              <label class="inline-flex items-center gap-2 text-[11px] text-ink-muted cursor-pointer select-none">
                <input
                  type="checkbox"
                  bind:checked={customCreateSub}
                  class="rounded border-border accent-[var(--accent-main)]"
                />
                <span>
                  自动在目标目录下新建文件夹 <strong class="text-ink">「{inspection.suggested_folder_name}\」</strong>（推荐，防散落）
                </span>
              </label>
            </div>
          {/if}

          <!-- Search bar inside archive -->
          <div class="px-4 py-2 border-b border-border/70 flex items-center justify-between gap-2 shrink-0">
            <div class="relative flex-1 max-w-xs">
              <Search class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
              <input
                type="text"
                bind:value={entryFilter}
                placeholder="筛选压缩包内文件..."
                class="w-full rounded-lg border border-border bg-panel-alt pl-8 pr-2.5 py-1 text-xs text-ink outline-none focus:border-accent"
              />
            </div>
            <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
              显示 {filteredEntries.length} / {inspection.total_entries} 项{inspection.truncated ? "（已截断前 500 项）" : ""}
            </span>
          </div>

          <!-- Entries list -->
          <div class="flex-1 overflow-y-auto divide-y divide-border/40 text-xs">
            {#if filteredEntries.length === 0}
              <div class="p-8 text-center text-xs text-ink-subtle">没有匹配的压缩包条目</div>
            {:else}
              {#each filteredEntries as item, idx (`${item.path}:${item.is_dir ? "d" : "f"}:${idx}`)}
                <div class="px-4 py-1.5 flex items-center justify-between gap-3 hover:bg-panel-alt/50">
                  <div
                    class="flex items-center gap-2 min-w-0"
                    style="padding-left: {Math.min(item.depth, 5) * 14}px;"
                  >
                    {#if item.is_dir}
                      <Folder class="h-3.5 w-3.5 text-warn shrink-0" />
                    {:else}
                      <File class="h-3.5 w-3.5 text-ink-muted shrink-0" />
                    {/if}
                    <span class="truncate font-mono text-[11px] {item.is_dir ? 'font-semibold text-ink' : 'text-ink-muted'}" title={item.path}>
                      {item.path}
                    </span>
                  </div>
                  <span class="font-mono text-[11px] text-ink-subtle tabular-nums shrink-0">
                    {item.is_dir ? "文件夹" : formatBytes(item.size_bytes)}
                  </span>
                </div>
              {/each}
            {/if}
          </div>
        {/if}
      </div>

      <!-- Footer Windows-Style Extraction Actions -->
      {#if inspection && !loading && !error}
        <div class="px-4 py-3 border-t border-border bg-panel-alt/40 flex flex-wrap items-center justify-between gap-2 shrink-0">
          <button
            type="button"
            disabled={extracting || !inspection.can_extract}
            onclick={() => (customPanelOpen = !customPanelOpen)}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45 shrink-0"
          >
            <FolderInput class="h-3.5 w-3.5 text-accent" />
            <span>指定位置...</span>
          </button>

          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              disabled={extracting || !inspection.can_extract}
              onclick={() => onExtract("here", null, false)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
            >
              <FolderOpen class="h-3.5 w-3.5" />
              <span>解压到当前目录</span>
            </button>

            <button
              type="button"
              disabled={extracting || !inspection.can_extract}
              onclick={() => onExtract("subfolder", null, true)}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
            >
              <FolderOutput class="h-3.5 w-3.5 text-accent" />
              <span class="max-w-[140px] truncate">解压到「{inspection.suggested_folder_name}\」</span>
            </button>

            <button
              type="button"
              disabled={extracting || !inspection.can_extract}
              onclick={() => onExtract("smart", null, false)}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
            >
              <Sparkles class="h-3.5 w-3.5" />
              <span>{extracting ? "正在解压..." : "智能解压（推荐）"}</span>
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>
{/if}
