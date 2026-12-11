<script lang="ts">
  import { onMount } from "svelte";
  import {
    AppWindow,
    Archive,
    Camera,
    Copy,
    Download,
    ExternalLink,
    File,
    FileCode2,
    FileText,
    Film,
    Folder,
    FolderOpen,
    FolderSearch,
    Gamepad2,
    HardDrive,
    Home,
    Image,
    Monitor,
    Package,
    Play,
    RefreshCw,
    Save,
    Search,
    ShieldCheck,
  } from "lucide-svelte";
  import {
    chmodAppimageExecutable,
    getFileFinderBootstrap,
    openFileDefault,
    revealInFileManager,
    searchFiles,
  } from "../api";
  import { formatBytes, formatTimeShort } from "../format";
  import { toast } from "../toast.svelte";
  import type {
    FileEntry,
    FileFinderBootstrap,
    FileSearchRequest,
    FileSearchResponse,
  } from "../types";

  let boot = $state<FileFinderBootstrap | null>(null);
  let loading = $state(true);
  let subTab = $state<"places" | "games" | "results">("places");

  // Search state (Everything-like quick bar)
  let query = $state("");
  let scope = $state<FileSearchRequest["scope"]>("all");
  let category = $state<FileSearchRequest["category"]>("all");
  let includeHidden = $state(false);
  let searching = $state(false);
  let searchRes = $state<FileSearchResponse | null>(null);

  // Game folders filter
  let gameFilter = $state("");

  const CATEGORIES: { id: FileSearchRequest["category"]; label: string }[] = [
    { id: "all", label: "全部文件" },
    { id: "appimage", label: "AppImage 软件" },
    { id: "save", label: "游戏存档 / 配置" },
    { id: "archive", label: "压缩包 / 安装包" },
    { id: "image", label: "图片 / 截图" },
    { id: "video", label: "视频" },
    { id: "doc", label: "文档" },
    { id: "large", label: "大文件 (>100MB)" },
  ];

  async function loadBootstrap() {
    loading = true;
    try {
      boot = await getFileFinderBootstrap();
    } catch (e) {
      toast.error(`加载常用目录失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    loadBootstrap();
  });

  async function handleSearch(overrideCategory?: FileSearchRequest["category"]) {
    if (overrideCategory) {
      category = overrideCategory;
    }
    searching = true;
    subTab = "results";
    try {
      searchRes = await searchFiles({
        query: query.trim(),
        scope,
        category,
        include_hidden: includeHidden,
        min_size_mb: category === "large" ? 100 : 0,
        max_results: 150,
      });
    } catch (e) {
      toast.error(`搜索文件失败：${String(e)}`);
    } finally {
      searching = false;
    }
  }

  function handleSearchKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      handleSearch();
    }
  }

  async function handleReveal(path: string) {
    try {
      const msg = await revealInFileManager(path);
      toast.ok(msg);
    } catch (e) {
      toast.error(`无法打开文件管理器：${String(e)}`);
    }
  }

  async function handleOpen(path: string) {
    try {
      const msg = await openFileDefault(path);
      toast.ok(msg);
    } catch (e) {
      toast.error(`打开失败：${String(e)}`);
    }
  }

  async function handleChmodLaunch(entry: FileEntry, launch: boolean) {
    try {
      const msg = await chmodAppimageExecutable(entry.path, launch);
      toast.ok(msg);
      // Refresh current list so needs_chmod_x badge updates immediately
      if (subTab === "results" && searchRes) {
        await handleSearch();
      } else {
        await loadBootstrap();
      }
    } catch (e) {
      toast.error(`赋予执行权限失败：${String(e)}`);
    }
  }

  async function copyPath(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      toast.ok("已复制完整路径到剪贴板");
    } catch {
      toast.warn("当前环境不允许直接写入剪贴板");
    }
  }

  let filteredGames = $derived.by(() => {
    const list = boot?.game_folders ?? [];
    const q = gameFilter.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (g) => g.game_name.toLowerCase().includes(q) || String(g.appid).includes(q),
    );
  });

  function categoryBadge(cat: string): string {
    switch (cat) {
      case "appimage":
        return "AppImage";
      case "save":
        return "存档/配置";
      case "archive":
        return "压缩包";
      case "image":
        return "图片";
      case "video":
        return "视频";
      case "doc":
        return "文档";
      case "folder":
        return "文件夹";
      case "executable":
        return "程序";
      default:
        return "文件";
    }
  }
</script>

<div class="space-y-4">
  <!-- Header -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-lg font-semibold tracking-tight text-ink">文件速找（Windows 习惯助手）</h1>
      <p class="text-xs text-ink-muted">
        把 Linux 路径翻译成 Windows 常用入口，支持全盘关键词秒搜、Dolphin 精准选中定位、以及一键找游戏安装目录与模拟 C 盘存档
      </p>
    </div>
    <button
      type="button"
      class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
      onclick={loadBootstrap}
      disabled={loading}
    >
      <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
      刷新目录
    </button>
  </div>

  <!-- Everything-style Search Card -->
  <section class="ld-glass-card p-4 space-y-3">
    <div class="flex flex-wrap items-center gap-2">
      <div class="relative flex-1 min-w-[220px]">
        <Search class="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-accent" />
        <input
          type="text"
          bind:value={query}
          onkeydown={handleSearchKeydown}
          placeholder="像 Windows Everything 一样搜文件名，例如：AppImage、ER0000、mod、zip..."
          class="w-full rounded-xl border border-border bg-panel-alt pl-9 pr-3 py-2 text-xs text-ink outline-none focus:border-accent"
        />
      </div>

      <select
        bind:value={scope}
        aria-label="选择搜索范围"
        class="rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
      >
        <option value="all">全部盘符（主目录 + SD 卡）</option>
        <option value="downloads">仅下载目录 (Downloads)</option>
        <option value="home">仅主目录 (Home)</option>
        <option value="microsd">仅 microSD / 外置盘</option>
        <option value="steam">仅 Steam 游戏库</option>
      </select>

      <button
        type="button"
        disabled={searching}
        onclick={() => handleSearch()}
        class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium cursor-pointer shrink-0 disabled:opacity-60"
      >
        <FolderSearch class="h-3.5 w-3.5" />
        {searching ? "搜索中..." : "立即找文件"}
      </button>
    </div>

    <!-- Category quick pills + Hidden files toggle -->
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-1.5">
        {#each CATEGORIES as cat}
          <button
            type="button"
            onclick={() => handleSearch(cat.id)}
            class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors {category === cat.id && subTab === 'results'
              ? 'bg-accent text-white shadow-sm'
              : 'bg-panel-alt text-ink-muted hover:text-ink'}"
          >
            {cat.label}
          </button>
        {/each}
      </div>

      <label class="inline-flex items-center gap-1.5 text-[11px] text-ink-muted cursor-pointer select-none">
        <input
          type="checkbox"
          bind:checked={includeHidden}
          class="rounded border-border accent-[var(--accent-main)] cursor-pointer"
        />
        包含 Linux 隐藏文件 (<code class="font-mono">.xxx</code>)
      </label>
    </div>
  </section>

  <!-- Sub-view Switcher -->
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="ld-seg inline-flex items-center gap-1">
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'places' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "places")}
      >
        常用位置与最近文件
      </button>
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'games' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "games")}
      >
        游戏目录与模拟 C 盘存档 ({boot?.game_folders.length ?? 0})
      </button>
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'results' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => {
          subTab = "results";
          if (!searchRes) handleSearch();
        }}
      >
        搜索结果 {searchRes ? `(${searchRes.items.length})` : ""}
      </button>
    </div>

    {#if subTab === "results" && searchRes}
      <span class="font-mono text-[11px] text-ink-subtle tabular-nums">
        扫描 {searchRes.scanned_entries.toLocaleString()} 项 · 用时 {searchRes.elapsed_ms} ms
        {searchRes.truncated ? "（已截断，可加关键词缩小范围）" : ""}
      </span>
    {/if}
  </div>

  <!-- Tab 1: Windows-style Quick Places + Recent Files -->
  {#if subTab === "places"}
    <section class="ld-glass-card p-4 space-y-3">
      <div class="flex items-center justify-between">
        <div>
          <h2 class="text-sm font-semibold text-ink">Windows 视角常用位置直达</h2>
          <p class="text-[11px] text-ink-muted">点击卡片即刻在 KDE Dolphin 文件管理器中打开对应目录</p>
        </div>
        <span class="text-[11px] text-ink-subtle">点击右侧按钮可复制 Linux 真实路径</span>
      </div>

      <div class="grid grid-cols-2 gap-3 xl:grid-cols-4">
        {#each boot?.quick_places ?? [] as place (place.id)}
          <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-2.5 hover:border-border-strong transition-colors">
            <button
              type="button"
              class="text-left cursor-pointer flex-1"
              onclick={() => handleReveal(place.path)}
            >
              <div class="flex items-center justify-between gap-2">
                <div class="h-8 w-8 rounded-xl bg-accent-soft text-accent flex items-center justify-center shrink-0">
                  {#if place.icon === "downloads"}
                    <Download class="h-4 w-4" />
                  {:else if place.icon === "desktop"}
                    <Monitor class="h-4 w-4" />
                  {:else if place.icon === "home"}
                    <Home class="h-4 w-4" />
                  {:else if place.icon === "microsd"}
                    <HardDrive class="h-4 w-4" />
                  {:else if place.icon === "steam_common"}
                    <Gamepad2 class="h-4 w-4" />
                  {:else if place.icon === "screenshots"}
                    <Camera class="h-4 w-4" />
                  {:else if place.icon === "flatpak"}
                    <Package class="h-4 w-4" />
                  {:else if place.icon === "apps"}
                    <AppWindow class="h-4 w-4" />
                  {:else}
                    <Folder class="h-4 w-4" />
                  {/if}
                </div>
                {#if place.is_removable}
                  <span class="rounded bg-accent-soft px-1.5 py-0.5 text-[10px] font-medium text-accent">外置盘</span>
                {/if}
              </div>

              <div class="mt-2.5 text-xs font-semibold text-ink truncate">{place.title}</div>
              <div class="mt-0.5 text-[11px] text-accent/90 truncate">{place.windows_hint}</div>
              <div class="mt-1 text-[10px] text-ink-muted line-clamp-1">{place.subtitle}</div>
            </button>

            <div class="flex items-center justify-between border-t border-border pt-2 gap-1.5">
              <span class="font-mono text-[10px] text-ink-subtle truncate" title={place.path}>
                {place.path}
              </span>
              <button
                type="button"
                title="复制路径"
                aria-label="复制路径"
                onclick={() => copyPath(place.path)}
                class="rounded-md p-1 text-ink-subtle hover:text-ink hover:bg-panel-alt cursor-pointer shrink-0"
              >
                <Copy class="h-3 w-3" />
              </button>
            </div>
          </div>
        {/each}
      </div>
    </section>

    <!-- Recent Files -->
    <section class="ld-glass-card overflow-hidden">
      <div class="px-4 py-3 border-b border-border flex items-center justify-between">
        <div>
          <h2 class="text-sm font-semibold text-ink">最近下载与修改的文件</h2>
          <p class="text-[11px] text-ink-muted">类似 Windows 资源管理器首页「最近使用」，刚下的压缩包 / Mod / AppImage 秒定位</p>
        </div>
        <button
          type="button"
          class="text-xs text-accent hover:underline cursor-pointer"
          onclick={() => handleSearch("large")}
        >
          查看全盘大文件 →
        </button>
      </div>

      {#if !boot || boot.recent_files.length === 0}
        <div class="p-6 text-center text-xs text-ink-subtle">近期暂无文件记录</div>
      {:else}
        <div class="divide-y divide-border">
          {#each boot.recent_files as f (f.path)}
            {@render fileRow(f)}
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <!-- Tab 2: Steam Games & Proton Fake Windows C: Saves -->
  {#if subTab === "games"}
    <section class="ld-glass-card overflow-hidden">
      <div class="px-4 py-3 border-b border-border flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="text-sm font-semibold text-ink">游戏安装目录与 Proton 模拟 C 盘存档速查</h2>
          <p class="text-[11px] text-ink-muted">
            不用再记数字 AppID！每个 Windows 游戏独立对应一份模拟 <code class="font-mono">C:\Users\steamuser\</code>（含 Documents 与 AppData 存档）
          </p>
        </div>
        <div class="relative">
          <Search class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
          <input
            type="text"
            bind:value={gameFilter}
            placeholder="筛选游戏名或 AppID..."
            class="w-48 rounded-xl border border-border bg-panel-alt pl-8 pr-3 py-1.5 text-xs text-ink outline-none focus:border-accent"
          />
        </div>
      </div>

      {#if filteredGames.length === 0}
        <div class="p-8 text-center text-xs text-ink-subtle">
          未找到已安装 Steam 游戏记录（确认 microSD 卡已挂载后可点右上角刷新）。
        </div>
      {:else}
        <div class="divide-y divide-border">
          {#each filteredGames as g (`${g.library_path}:${g.appid}`)}
            <div class="px-4 py-3 flex flex-wrap items-center justify-between gap-3 hover:bg-panel-alt/50">
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <Gamepad2 class="h-4 w-4 text-accent shrink-0" />
                  <span class="text-xs font-semibold text-ink">{g.game_name}</span>
                  <span class="font-mono text-[10px] text-ink-subtle">#{g.appid}</span>
                  <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-[10px] text-ink-subtle">
                    {g.is_removable_lib ? "microSD" : "内置 SSD"}
                  </span>
                  {#if g.size_on_disk > 0}
                    <span class="font-mono text-[10px] text-ink-muted tabular-nums">
                      {formatBytes(g.size_on_disk)}
                    </span>
                  {/if}
                </div>
                <div class="mt-1 font-mono text-[10px] text-ink-subtle truncate">
                  {g.install_path ?? g.library_path}
                </div>
              </div>

              <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                {#if g.install_path}
                  <button
                    type="button"
                    onclick={() => handleReveal(g.install_path!)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                  >
                    <FolderOpen class="h-3 w-3 text-accent" />
                    游戏本体目录
                  </button>
                {/if}
                {#if g.proton_saves_path}
                  <button
                    type="button"
                    onclick={() => handleReveal(g.proton_saves_path!)}
                    class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                  >
                    <Save class="h-3 w-3" />
                    模拟 C 盘存档
                  </button>
                {/if}
                {#if g.proton_drive_c_path}
                  <button
                    type="button"
                    onclick={() => handleReveal(g.proton_drive_c_path!)}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer"
                  >
                    <HardDrive class="h-3 w-3 text-ink-muted" />
                    C 盘根
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <!-- Tab 3: Search Results -->
  {#if subTab === "results"}
    <section class="ld-glass-card overflow-hidden">
      {#if searching}
        <div class="p-8 text-center text-xs text-ink-muted">正在高速检索本地目录与 microSD...</div>
      {:else if !searchRes || searchRes.items.length === 0}
        <div class="p-8 text-center text-xs text-ink-subtle">
          没有匹配的文件。可以试试更换关键词、切换搜索范围，或勾选「包含 Linux 隐藏文件」。
        </div>
      {:else}
        <div class="divide-y divide-border">
          {#each searchRes.items as f (f.path)}
            {@render fileRow(f)}
          {/each}
        </div>
      {/if}
    </section>
  {/if}
</div>

{#snippet fileRow(f: FileEntry)}
  <div class="px-4 py-2.5 flex flex-wrap items-center justify-between gap-3 hover:bg-panel-alt/50 transition-colors">
    <div class="min-w-0 flex-1">
      <div class="flex flex-wrap items-center gap-2">
        <span class="text-accent shrink-0">
          {#if f.category === "appimage"}
            <AppWindow class="h-4 w-4 text-ok" />
          {:else if f.category === "save"}
            <Save class="h-4 w-4 text-warn" />
          {:else if f.category === "archive"}
            <Archive class="h-4 w-4 text-accent" />
          {:else if f.category === "image"}
            <Image class="h-4 w-4 text-accent" />
          {:else if f.category === "video"}
            <Film class="h-4 w-4 text-accent" />
          {:else if f.category === "doc"}
            <FileText class="h-4 w-4 text-ink-muted" />
          {:else if f.category === "folder"}
            <Folder class="h-4 w-4 text-warn" />
          {:else if f.category === "executable"}
            <FileCode2 class="h-4 w-4 text-ok" />
          {:else}
            <File class="h-4 w-4 text-ink-muted" />
          {/if}
        </span>

        <span class="text-xs font-semibold text-ink truncate max-w-[340px]" title={f.name}>
          {f.name}
        </span>

        <span class="rounded bg-panel-alt px-1.5 py-0.5 text-[10px] text-ink-muted">
          {f.location_badge}
        </span>
        <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-[10px] text-ink-subtle">
          {categoryBadge(f.category)}
        </span>

        {#if f.needs_chmod_x}
          <span class="inline-flex items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-warn">
            <ShieldCheck class="h-2.5 w-2.5" />
            未赋执行权限
          </span>
        {/if}
      </div>

      <div class="mt-0.5 flex flex-wrap items-center gap-3 font-mono text-[10px] text-ink-subtle">
        {#if !f.is_dir}
          <span class="tabular-nums text-ink-muted">{formatBytes(f.size_bytes)}</span>
        {/if}
        {#if f.modified_at}
          <span class="tabular-nums">{formatTimeShort(f.modified_at)}</span>
        {/if}
        <span class="truncate max-w-[440px]" title={f.path}>{f.path}</span>
      </div>
    </div>

    <div class="flex flex-wrap items-center gap-1.5 shrink-0">
      {#if f.needs_chmod_x}
        <button
          type="button"
          onclick={() => handleChmodLaunch(f, true)}
          class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
        >
          <Play class="h-3 w-3" />
          赋权并运行
        </button>
      {/if}
      <button
        type="button"
        onclick={() => handleReveal(f.path)}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
        title="在 Dolphin 文件管理器中打开所在目录并选中"
      >
        <FolderOpen class="h-3 w-3 text-accent" />
        定位文件
      </button>
      {#if !f.is_dir}
        <button
          type="button"
          onclick={() => handleOpen(f.path)}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer"
          title="使用默认程序打开"
        >
          <ExternalLink class="h-3 w-3" />
          打开
        </button>
      {/if}
      <button
        type="button"
        onclick={() => copyPath(f.path)}
        class="ld-btn-ghost rounded-lg p-1.5 text-ink-subtle hover:text-ink cursor-pointer"
        title="复制完整路径"
        aria-label="复制完整路径"
      >
        <Copy class="h-3 w-3" />
      </button>
    </div>
  </div>
{/snippet}
