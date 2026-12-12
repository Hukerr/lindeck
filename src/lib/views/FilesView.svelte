<script lang="ts">
  import { onMount, tick } from "svelte";
  import { portal } from "../portal";
  import {
    AppWindow,
    Archive,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Camera,
    Check,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    ClipboardPaste,
    Copy,
    CornerDownLeft,
    Download,
    ExternalLink,
    Eye,
    EyeOff,
    File,
    FileCode2,
    FileText,
    Film,
    Folder,
    FolderInput,
    FolderOpen,
    FolderOutput,
    FolderPlus,
    FolderSearch,
    Gamepad2,
    HardDrive,
    House,
    Image,
    Info,
    LayoutGrid,
    List,
    Monitor,
    Package,
    Pencil,
    Play,
    RefreshCw,
    Save,
    Scissors,
    Search,
    ShieldCheck,
    Sparkles,
    Trash2,
    TriangleAlert,
    X,
  } from "lucide-svelte";
  import { createAppDesktopShortcut } from "../api";
  import {
    explorerChmodAppimage,
    explorerCompressEntries,
    explorerCopyMove,
    explorerEntryProperties,
    explorerExtractArchive,
    explorerInspectArchive,
    explorerListDir,
    explorerMkdir,
    explorerPreviewText,
    explorerRename,
    explorerSetExecutable,
    explorerTrash,
    explorerVirtualDrives,
    getFileFinderBootstrap,
    isPreviewableTextFile,
    isSupportedArchiveName,
    isTauriRuntime,
    openFileDefault,
    revealInFileManager,
    searchFiles,
    stripArchiveExtension,
  } from "../explorer_api";
  import ArchiveInspectorModal from "../components/ArchiveInspectorModal.svelte";
  import CompressModal from "../components/CompressModal.svelte";
  import PropertiesModal from "../components/PropertiesModal.svelte";
  import type {
    ArchiveInspection,
    CompressArchiveFormat,
    DirectoryListing,
    EntryProperties,
    ExplorerClipboard,
    ExplorerSortKey,
    ExplorerViewMode,
    ExtractArchiveMode,
    FileEntry,
    FileFinderBootstrap,
    FileSearchRequest,
    FileSearchResponse,
    QuickPlace,
    TextFilePreview,
    VirtualDrive,
  } from "../explorer_types";
  import { clampPct, formatBytes, formatTimeShort } from "../format";
  import { toast } from "../toast.svelte";

  // ==================== Core Explorer State ====================

  let drives = $state<VirtualDrive[]>([]);
  let boot = $state<FileFinderBootstrap | null>(null);
  let listing = $state<DirectoryListing | null>(null);
  let loadingDir = $state(true);
  let dirError = $state<string | null>(null);

  let centerMode = $state<"browser" | "games" | "search">("browser");
  let viewMode = $state<ExplorerViewMode>("list");
  let includeHidden = $state(false);
  let sortBy = $state<ExplorerSortKey>("name");
  let sortDesc = $state(false);

  // History stack for Windows-style Back / Forward
  let navHistory = $state<string[]>([]);
  let navIndex = $state(-1);

  // Interactive address bar raw-path editor & collapsed deep-breadcrumb state
  let editingPath = $state(false);
  let rawPathInput = $state("");
  let pathInputEl = $state<HTMLInputElement | null>(null);
  let breadcrumbScrollEl = $state<HTMLDivElement | null>(null);
  let collapsedCrumbsMenu = $state<{ x: number; y: number } | null>(null);

  // Selection & Clipboard
  let selectedPaths = $state<string[]>([]);
  let lastSelectedIndex = $state(-1);
  let clipboard = $state<ExplorerClipboard | null>(null);
  let busyOp = $state(false);

  // Inline Search state
  let searchQuery = $state("");
  let searchScope = $state<FileSearchRequest["scope"]>("all");
  let searchCategory = $state<FileSearchRequest["category"]>("all");
  let searching = $state(false);
  let searchRes = $state<FileSearchResponse | null>(null);

  // Steam Games quick filter
  let gameFilter = $state("");

  // Right Preview Drawer
  let previewOpen = $state(false);
  let previewLoading = $state(false);
  let previewError = $state<string | null>(null);
  let previewData = $state<TextFilePreview | null>(null);

  // Context Menu
  let ctxMenu = $state<{
    x: number;
    y: number;
    entry: FileEntry | null;
  } | null>(null);

  // Modals: New Folder / Rename / Trash Confirm
  let modalKind = $state<"mkdir" | "rename" | "trash" | null>(null);
  let modalInput = $state("");
  let modalTarget = $state<FileEntry | null>(null);
  let modalTrashEntries = $state<FileEntry[]>([]);
  let modalError = $state<string | null>(null);
  let modalInputEl = $state<HTMLInputElement | null>(null);

  // Windows-Style Archive Inspector / Extract Modal
  let archiveModalOpen = $state(false);
  let archiveLoading = $state(false);
  let archiveExtracting = $state(false);
  let archiveError = $state<string | null>(null);
  let archiveInspection = $state<ArchiveInspection | null>(null);
  let archiveCustomInit = $state(false);

  // Windows-Style Compress Modal
  let compressModalOpen = $state(false);
  let compressBusy = $state(false);
  let compressError = $state<string | null>(null);
  let compressTargets = $state<FileEntry[]>([]);

  // Windows-Style Properties Modal
  let propsModalOpen = $state(false);
  let propsLoading = $state(false);
  let propsTogglingExec = $state(false);
  let propsError = $state<string | null>(null);
  let propsData = $state<EntryProperties | null>(null);

  // Monotonic request tokens to discard stale async responses
  let dirReqSeq = 0;
  let navOpSeq = 0;
  let searchReqSeq = 0;
  let previewReqSeq = 0;
  let archiveReqSeq = 0;
  let propsReqSeq = 0;

  const SEARCH_CATEGORIES: { id: FileSearchRequest["category"]; label: string }[] = [
    { id: "all", label: "全部" },
    { id: "appimage", label: "AppImage" },
    { id: "save", label: "存档/配置" },
    { id: "archive", label: "压缩包" },
    { id: "image", label: "图片" },
    { id: "doc", label: "文档" },
    { id: "large", label: "大文件 >100MB" },
  ];

  // ==================== Derived State ====================

  let currentPath = $derived(listing?.current_path ?? drives[0]?.path ?? "~");
  let canGoBack = $derived(navIndex > 0);
  let canGoForward = $derived(navIndex >= 0 && navIndex < navHistory.length - 1);
  let canGoUp = $derived(Boolean(listing?.can_go_up && listing?.parent_path));

  let activeEntries = $derived<FileEntry[]>(
    centerMode === "search" ? (searchRes?.items ?? []) : (listing?.entries ?? []),
  );

  let selectedSet = $derived(new Set(selectedPaths));

  let selectedEntries = $derived.by(() => {
    const map = new Map<string, FileEntry>();
    for (const e of activeEntries) map.set(e.path, e);
    return selectedPaths.map((p) => map.get(p)).filter((e): e is FileEntry => Boolean(e));
  });

  let singleSelected = $derived(selectedEntries.length === 1 ? selectedEntries[0] : null);

  let selectedArchive = $derived(
    singleSelected && !singleSelected.is_dir && isSupportedArchiveName(singleSelected.name)
      ? singleSelected
      : null,
  );

  let canPreviewSelected = $derived(
    Boolean(singleSelected && !singleSelected.is_dir && isPreviewableTextFile(singleSelected.name)),
  );

  let selectedTotalBytes = $derived(
    selectedEntries.reduce((acc, e) => acc + (e.is_dir ? 0 : e.size_bytes), 0),
  );

  let allSelected = $derived(
    activeEntries.length > 0 && selectedPaths.length === activeEntries.length,
  );

  let cutPathSet = $derived(
    new Set(clipboard?.mode === "cut" ? clipboard.paths : []),
  );

  let quickAccessItems = $derived.by<QuickPlace[]>(() => {
    const raw = boot?.quick_places ?? [];
    const filtered = raw.filter(
      (p) => !p.id.startsWith("removable:") && p.id !== "home" && (!isTauriRuntime() || p.exists),
    );
    if (!isTauriRuntime() && drives[0]?.path) {
      const homeBase = drives[0].path.replace(/\/$/, "");
      if (!filtered.some((p) => p.id === "pictures")) {
        const docIdx = filtered.findIndex((p) => p.id === "documents");
        const picPlace: QuickPlace = {
          id: "pictures",
          title: "图片",
          windows_hint: "相当于 Windows 的「图片」",
          path: `${homeBase}/Pictures`,
          icon: "pictures",
          exists: true,
          is_removable: false,
          subtitle: "屏幕截图与本地图片",
        };
        if (docIdx >= 0) filtered.splice(docIdx + 1, 0, picPlace);
        else filtered.push(picPlace);
      }
      if (!filtered.some((p) => p.id === "local_apps")) {
        filtered.push({
          id: "local_apps",
          title: "本地软件",
          windows_hint: "AppImage 便携软件目录",
          path: `${homeBase}/Applications`,
          icon: "apps",
          exists: true,
          is_removable: false,
          subtitle: "便携 AppImage 工具",
        });
      }
    }
    return filtered;
  });

  let filteredGames = $derived.by(() => {
    const list = boot?.game_folders ?? [];
    const q = gameFilter.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (g) => g.game_name.toLowerCase().includes(q) || String(g.appid).includes(q),
    );
  });

  let previewLines = $derived(previewData ? previewData.content.split("\n") : []);

  // Windows-11 style breadcrumb collapse when path depth > 5: `[drive] › … › [last 3 segments]`
  let breadcrumbDisplay = $derived.by(() => {
    const all = listing?.breadcrumbs ?? [];
    if (all.length <= 5) {
      return {
        head: null as (typeof all)[number] | null,
        collapsed: [] as typeof all,
        tail: all,
      };
    }
    return {
      head: all[0],
      collapsed: all.slice(1, -3),
      tail: all.slice(-3),
    };
  });

  $effect(() => {
    // Keep the active (rightmost) breadcrumb visible whenever path changes
    const _path = listing?.current_path;
    const _mode = centerMode;
    if (_mode === "browser" && _path && breadcrumbScrollEl) {
      tick().then(() => {
        if (breadcrumbScrollEl) {
          breadcrumbScrollEl.scrollLeft = breadcrumbScrollEl.scrollWidth;
        }
      });
    }
  });

  function clearPreview() {
    previewReqSeq += 1;
    previewOpen = false;
    previewData = null;
    previewError = null;
    previewLoading = false;
  }

  // ==================== Navigation & Loading ====================

  async function initExplorer() {
    loadingDir = true;
    try {
      const [vDrives, finderBoot] = await Promise.all([
        explorerVirtualDrives(),
        getFileFinderBootstrap(),
      ]);
      drives = vDrives;
      boot = finderBoot;

      // Default landing: Downloads if available, otherwise home C:
      const dlPlace = finderBoot.quick_places.find((p) => p.id === "downloads" && p.exists);
      const startPath = dlPlace?.path ?? vDrives[0]?.path ?? "~";
      try {
        await navigateTo(startPath, { pushHistory: true });
      } catch {
        const fallback = vDrives[0]?.path ?? "~";
        await navigateTo(fallback, { pushHistory: true });
      }
    } catch (e) {
      dirError = `初始化文件管理器失败：${String(e)}`;
      loadingDir = false;
    }
  }

  onMount(() => {
    initExplorer();
  });

  async function loadDirectory(
    targetPath: string,
    opts?: { selectPath?: string; silent?: boolean },
  ): Promise<DirectoryListing | null> {
    const seq = ++dirReqSeq;
    if (!opts?.silent) loadingDir = true;
    dirError = null;
    try {
      const res = await explorerListDir(targetPath, includeHidden, sortBy, sortDesc);
      if (seq !== dirReqSeq) return null;
      listing = res;
      if (opts?.selectPath) {
        const exists = res.entries.some((e) => e.path === opts.selectPath);
        selectedPaths = exists ? [opts.selectPath] : [];
      } else {
        selectedPaths = [];
      }
      lastSelectedIndex = -1;
      return res;
    } catch (e) {
      if (seq !== dirReqSeq) return null;
      const msg = String(e);
      dirError = msg;
      toast.error(`无法打开目录：${msg}`);
      return null;
    } finally {
      if (seq === dirReqSeq) {
        loadingDir = false;
      }
    }
  }

  async function navigateTo(
    targetPath: string,
    opts?: { pushHistory?: boolean; selectPath?: string },
  ) {
    closeContextMenu();
    clearPreview();
    const opSeq = ++navOpSeq;
    editingPath = false;
    centerMode = "browser";
    const push = opts?.pushHistory ?? true;
    const res = await loadDirectory(targetPath, { selectPath: opts?.selectPath });
    if (res && push && opSeq === navOpSeq) {
      const curTop = navHistory[navIndex];
      if (curTop !== res.current_path) {
        const nextHist = navHistory.slice(0, navIndex + 1);
        nextHist.push(res.current_path);
        if (nextHist.length > 60) nextHist.shift();
        navHistory = nextHist;
        navIndex = nextHist.length - 1;
      }
    }
  }

  async function goBack() {
    if (!canGoBack) return;
    closeContextMenu();
    clearPreview();
    const opSeq = ++navOpSeq;
    const prevIndex = navIndex;
    const targetIndex = prevIndex - 1;
    navIndex = targetIndex;
    centerMode = "browser";
    const res = await loadDirectory(navHistory[targetIndex]);
    if (!res && opSeq === navOpSeq) {
      navIndex = prevIndex;
    }
  }

  async function goForward() {
    if (!canGoForward) return;
    closeContextMenu();
    clearPreview();
    const opSeq = ++navOpSeq;
    const prevIndex = navIndex;
    const targetIndex = prevIndex + 1;
    navIndex = targetIndex;
    centerMode = "browser";
    const res = await loadDirectory(navHistory[targetIndex]);
    if (!res && opSeq === navOpSeq) {
      navIndex = prevIndex;
    }
  }

  async function goUp() {
    if (!listing?.parent_path) return;
    await navigateTo(listing.parent_path);
  }

  async function refreshCurrent() {
    closeContextMenu();
    if (centerMode === "search") {
      await runSearch();
      return;
    }
    const [vDrives, finderBoot] = await Promise.all([
      explorerVirtualDrives().catch(() => drives),
      getFileFinderBootstrap().catch(() => boot),
    ]);
    drives = vDrives;
    boot = finderBoot;
    if (centerMode === "browser") {
      await loadDirectory(currentPath);
    }
  }

  async function startEditPath() {
    rawPathInput = currentPath;
    editingPath = true;
    await tick();
    pathInputEl?.focus();
    pathInputEl?.select();
  }

  async function submitRawPath() {
    const val = rawPathInput.trim();
    editingPath = false;
    if (!val || val === currentPath) return;
    await navigateTo(val);
  }

  function handlePathInputKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      submitRawPath();
    } else if (e.key === "Escape") {
      e.preventDefault();
      editingPath = false;
    }
  }

  async function toggleHiddenFiles() {
    includeHidden = !includeHidden;
    if (centerMode === "browser") {
      await loadDirectory(currentPath);
    } else if (centerMode === "search") {
      await runSearch();
    }
  }

  async function toggleSort(key: ExplorerSortKey) {
    if (sortBy === key) {
      sortDesc = !sortDesc;
    } else {
      sortBy = key;
      sortDesc = key === "modified" || key === "size";
    }
    if (centerMode === "browser") {
      await loadDirectory(currentPath, { silent: true });
    }
  }

  // ==================== Selection ====================

  function handleRowClick(entry: FileEntry, idx: number, e: MouseEvent) {
    closeContextMenu();
    if (e.shiftKey && lastSelectedIndex >= 0 && activeEntries.length > 0) {
      const start = Math.min(lastSelectedIndex, idx);
      const end = Math.max(lastSelectedIndex, idx);
      selectedPaths = activeEntries.slice(start, end + 1).map((x) => x.path);
    } else if (e.ctrlKey || e.metaKey) {
      if (selectedSet.has(entry.path)) {
        selectedPaths = selectedPaths.filter((p) => p !== entry.path);
      } else {
        selectedPaths = [...selectedPaths, entry.path];
      }
      lastSelectedIndex = idx;
    } else {
      selectedPaths = [entry.path];
      lastSelectedIndex = idx;
    }
  }

  function toggleCheckbox(entry: FileEntry, idx: number, e: Event) {
    e.stopPropagation();
    if (selectedSet.has(entry.path)) {
      selectedPaths = selectedPaths.filter((p) => p !== entry.path);
    } else {
      selectedPaths = [...selectedPaths, entry.path];
    }
    lastSelectedIndex = idx;
  }

  function toggleSelectAll() {
    if (allSelected) {
      selectedPaths = [];
    } else {
      selectedPaths = activeEntries.map((e) => e.path);
    }
  }

  // ==================== Open, Preview & AppImage Launch ====================

  async function openEntryInApp(entry: FileEntry) {
    closeContextMenu();
    if (entry.is_dir) {
      await navigateTo(entry.path);
      return;
    }
    if (entry.needs_chmod_x) {
      await handleChmodAppimage(entry, true);
      return;
    }
    if (isSupportedArchiveName(entry.name)) {
      await openArchiveInspector(entry, false);
      return;
    }
    if (isPreviewableTextFile(entry.name)) {
      await openPreview(entry);
      return;
    }
    await handleOpenExternal(entry.path);
  }

  // ==================== Windows-Style Archive & Properties Actions ====================

  async function openArchiveInspector(entry: FileEntry, openCustomPanel = false) {
    closeContextMenu();
    const seq = ++archiveReqSeq;
    archiveCustomInit = openCustomPanel;
    archiveModalOpen = true;
    archiveLoading = true;
    archiveError = null;
    archiveInspection = null;
    try {
      const res = await explorerInspectArchive(entry.path);
      if (seq !== archiveReqSeq) return;
      archiveInspection = res;
    } catch (e) {
      if (seq !== archiveReqSeq) return;
      archiveError = String(e);
    } finally {
      if (seq === archiveReqSeq) {
        archiveLoading = false;
      }
    }
  }

  function closeArchiveModal() {
    archiveReqSeq += 1;
    archiveModalOpen = false;
    archiveError = null;
    archiveCustomInit = false;
  }

  async function runExtractArchive(
    archivePath: string,
    mode: ExtractArchiveMode,
    customDestDir: string | null = null,
    createSubfolder = true,
  ) {
    if (archiveExtracting || busyOp) return;
    closeContextMenu();
    archiveExtracting = true;
    busyOp = true;
    try {
      const res = await explorerExtractArchive(archivePath, mode, customDestDir, createSubfolder);
      const outName = res.output_dir.split("/").filter(Boolean).pop() ?? res.output_dir;
      toast.ok(
        `解压完成（${res.extracted_count} 项 · ${res.tool_used}）→ ${
          res.created_subfolder ? `已新建文件夹「${outName}」` : outName
        }`,
      );
      closeArchiveModal();
      if (centerMode === "browser") {
        if (mode === "custom" && customDestDir && customDestDir !== currentPath) {
          await navigateTo(res.output_dir);
        } else {
          await loadDirectory(currentPath, { selectPath: res.select_path, silent: true });
        }
      }
    } catch (e) {
      const msg = String(e);
      if (archiveModalOpen) archiveError = msg;
      toast.error(`解压失败：${msg}`);
    } finally {
      archiveExtracting = false;
      busyOp = false;
    }
  }

  function openCompressDialog(items?: FileEntry[]) {
    closeContextMenu();
    const list = items ?? selectedEntries;
    if (list.length === 0) return;
    compressTargets = list;
    compressError = null;
    compressModalOpen = true;
  }

  async function runQuickZip(items?: FileEntry[]) {
    closeContextMenu();
    const list = items ?? selectedEntries;
    if (list.length === 0 || busyOp) return;
    const baseName =
      list.length === 1
        ? (() => {
            const n = list[0].name;
            const dot = !list[0].is_dir ? n.lastIndexOf(".") : -1;
            return dot > 0 ? n.slice(0, dot) : n;
          })()
        : `打包归档_${list.length}项`;
    await executeCompress(list, baseName, "zip");
  }

  async function executeCompress(
    list: FileEntry[],
    archiveName: string,
    format: CompressArchiveFormat,
  ) {
    if (list.length === 0 || compressBusy) return;
    compressBusy = true;
    busyOp = true;
    compressError = null;
    try {
      const destDir = list[0].parent_dir || currentPath;
      const res = await explorerCompressEntries(
        list.map((e) => e.path),
        destDir,
        archiveName,
        format,
      );
      toast.ok(
        `已打包为「${res.output_name}」（${formatBytes(res.archive_size_bytes)} · ${res.tool_used}）`,
      );
      compressModalOpen = false;
      if (centerMode === "browser") {
        await loadDirectory(currentPath, { selectPath: res.output_path, silent: true });
      }
    } catch (e) {
      const msg = String(e);
      if (compressModalOpen) compressError = msg;
      toast.error(`压缩失败：${msg}`);
    } finally {
      compressBusy = false;
      busyOp = false;
    }
  }

  async function openPropertiesModal(entry?: FileEntry) {
    closeContextMenu();
    const target = entry ?? singleSelected;
    if (!target) return;
    const seq = ++propsReqSeq;
    propsModalOpen = true;
    propsLoading = true;
    propsError = null;
    propsData = null;
    try {
      const res = await explorerEntryProperties(target.path);
      if (seq !== propsReqSeq || !propsModalOpen) return;
      propsData = res;
    } catch (e) {
      if (seq !== propsReqSeq || !propsModalOpen) return;
      propsError = String(e);
    } finally {
      if (seq === propsReqSeq) {
        propsLoading = false;
      }
    }
  }

  async function handleTogglePropsExecutable(next: boolean) {
    if (!propsData || propsTogglingExec) return;
    propsTogglingExec = true;
    try {
      propsData = await explorerSetExecutable(propsData.path, next);
      toast.ok(next ? "已允许作为程序运行 (u+x)" : "已取消可执行权限");
      if (centerMode === "browser") {
        await loadDirectory(currentPath, { selectPath: propsData.path, silent: true });
      }
    } catch (e) {
      toast.error(`修改权限失败：${String(e)}`);
    } finally {
      propsTogglingExec = false;
    }
  }

  async function openPreview(entry: FileEntry) {
    closeContextMenu();
    const seq = ++previewReqSeq;
    previewOpen = true;
    previewLoading = true;
    previewError = null;
    try {
      const res = await explorerPreviewText(entry.path, 65536);
      if (seq !== previewReqSeq || !previewOpen) return;
      previewData = res;
    } catch (e) {
      if (seq !== previewReqSeq || !previewOpen) return;
      previewData = null;
      previewError = String(e);
    } finally {
      if (seq === previewReqSeq) {
        previewLoading = false;
      }
    }
  }

  async function handleChmodAppimage(entry: FileEntry, launch: boolean) {
    closeContextMenu();
    try {
      const msg = await explorerChmodAppimage(entry.path, launch);
      toast.ok(msg);
      if (centerMode === "browser") {
        await loadDirectory(currentPath, { selectPath: entry.path, silent: true });
      } else if (centerMode === "search") {
        await runSearch();
      }
    } catch (e) {
      toast.error(`赋权启动失败：${String(e)}`);
    }
  }

  function isDesktopShortcutCandidate(entry: FileEntry | null): boolean {
    if (!entry || entry.is_dir) return false;
    const ext = entry.extension.toLowerCase();
    const lower = entry.name.toLowerCase();
    return (
      entry.category === "appimage" ||
      ext === "appimage" ||
      ext === "sh" ||
      lower.endsWith(".appimage") ||
      lower.endsWith(".sh")
    );
  }

  async function handleSendToDesktopShortcut(entry: FileEntry) {
    closeContextMenu();
    try {
      const res = await createAppDesktopShortcut(entry.path);
      toast.ok(res.message || `已将「${entry.name}」发送到桌面快捷方式`);
    } catch (e) {
      toast.error(`创建桌面快捷方式失败：${String(e)}`);
    }
  }

  async function handleOpenExternal(path: string) {
    closeContextMenu();
    try {
      const msg = await openFileDefault(path);
      toast.ok(msg);
    } catch (e) {
      toast.error(`打开失败：${String(e)}`);
    }
  }

  async function handleRevealDolphin(path: string) {
    closeContextMenu();
    try {
      const msg = await revealInFileManager(path);
      toast.ok(msg);
    } catch (e) {
      toast.error(`无法启动 Dolphin：${String(e)}`);
    }
  }

  async function copyTextToClipboard(text: string, label = "已复制路径到剪贴板") {
    closeContextMenu();
    try {
      await navigator.clipboard.writeText(text);
      toast.ok(label);
    } catch {
      toast.warn("当前浏览器上下文限制了剪贴板写入");
    }
  }

  // ==================== File Mutations: Copy, Cut, Paste, Mkdir, Rename, Trash ====================

  function stageClipboard(mode: "copy" | "cut", items?: FileEntry[]) {
    closeContextMenu();
    const list = items ?? selectedEntries;
    if (list.length === 0) return;
    clipboard = {
      mode,
      paths: list.map((e) => e.path),
      names: list.map((e) => e.name),
    };
    toast.info(
      `已${mode === "cut" ? "剪切" : "复制"} ${list.length} 个项目，进入目标文件夹后点「粘贴」即可`,
    );
  }

  async function handlePaste() {
    closeContextMenu();
    if (!clipboard || clipboard.paths.length === 0 || busyOp) return;
    if (centerMode !== "browser") {
      toast.warn("请先打开要粘贴进入的文件夹");
      return;
    }
    busyOp = true;
    const isMove = clipboard.mode === "cut";
    try {
      const res = await explorerCopyMove(clipboard.paths, currentPath, isMove);
      if (isMove && res.succeeded.length > 0) {
        clipboard = null;
      }
      if (res.errors.length > 0) {
        toast.warn(`部分项目未完成：${res.errors.join("；")}`);
      } else if (res.succeeded.length > 0) {
        toast.ok(
          `已${isMove ? "移动" : "复制"} ${res.succeeded.length} 个项目${
            res.total_bytes > 0 ? `（${formatBytes(res.total_bytes)}）` : ""
          }`,
        );
      } else if (res.skipped.length > 0) {
        toast.info(`已跳过同目录项目（${res.skipped.length} 项）`);
      }
      await loadDirectory(currentPath, {
        selectPath: res.succeeded[0]?.path,
        silent: true,
      });
    } catch (e) {
      toast.error(`${isMove ? "移动" : "复制"}失败：${String(e)}`);
    } finally {
      busyOp = false;
    }
  }

  async function openMkdirModal() {
    closeContextMenu();
    if (centerMode !== "browser") {
      centerMode = "browser";
    }
    modalKind = "mkdir";
    modalInput = "新建文件夹";
    modalTarget = null;
    modalError = null;
    await tick();
    modalInputEl?.focus();
    modalInputEl?.select();
  }

  async function openRenameModal(entry?: FileEntry) {
    closeContextMenu();
    const target = entry ?? singleSelected;
    if (!target) return;
    modalKind = "rename";
    modalTarget = target;
    modalInput = target.name;
    modalError = null;
    await tick();
    if (modalInputEl) {
      modalInputEl.focus();
      const dot = !target.is_dir ? target.name.lastIndexOf(".") : -1;
      if (dot > 0) {
        modalInputEl.setSelectionRange(0, dot);
      } else {
        modalInputEl.select();
      }
    }
  }

  function openTrashModal(items?: FileEntry[]) {
    closeContextMenu();
    const targets = items ?? selectedEntries;
    if (targets.length === 0) return;
    modalKind = "trash";
    modalTrashEntries = targets;
    modalError = null;
  }

  function closeModal() {
    modalKind = null;
    modalError = null;
    modalTarget = null;
    modalTrashEntries = [];
  }

  async function submitModal() {
    if (busyOp) return;
    modalError = null;

    if (modalKind === "mkdir") {
      const name = modalInput.trim();
      if (!name) {
        modalError = "请输入文件夹名称";
        return;
      }
      busyOp = true;
      try {
        const created = await explorerMkdir(currentPath, name);
        toast.ok(`已新建文件夹「${created.name}」`);
        closeModal();
        await loadDirectory(currentPath, { selectPath: created.path, silent: true });
      } catch (e) {
        modalError = String(e);
      } finally {
        busyOp = false;
      }
      return;
    }

    if (modalKind === "rename" && modalTarget) {
      const nextName = modalInput.trim();
      if (!nextName) {
        modalError = "请输入新名称";
        return;
      }
      busyOp = true;
      try {
        const renamed = await explorerRename(modalTarget.path, nextName);
        toast.ok(`已重命名为「${renamed.name}」`);
        if (previewData?.path === modalTarget.path) {
          previewData = { ...previewData, path: renamed.path, name: renamed.name };
        }
        closeModal();
        if (centerMode === "browser") {
          await loadDirectory(currentPath, { selectPath: renamed.path, silent: true });
        } else if (centerMode === "search") {
          await runSearch();
        }
      } catch (e) {
        modalError = String(e);
      } finally {
        busyOp = false;
      }
      return;
    }

    if (modalKind === "trash" && modalTrashEntries.length > 0) {
      busyOp = true;
      const paths = modalTrashEntries.map((e) => e.path);
      try {
        const res = await explorerTrash(paths);
        if (previewData && paths.includes(previewData.path)) {
          previewOpen = false;
          previewData = null;
        }
        if (clipboard) {
          const removed = new Set(paths);
          const remaining = clipboard.paths.filter((p) => !removed.has(p));
          if (remaining.length === 0) clipboard = null;
        }
        toast.ok(`已将 ${res.trashed_count} 个项目安全移入系统回收站`);
        closeModal();
        if (centerMode === "browser") {
          await loadDirectory(currentPath, { silent: true });
        } else if (centerMode === "search") {
          await runSearch();
        }
      } catch (e) {
        modalError = String(e);
      } finally {
        busyOp = false;
      }
    }
  }

  // ==================== Search ====================

  async function runSearch(overrideCategory?: FileSearchRequest["category"]) {
    if (overrideCategory) searchCategory = overrideCategory;
    closeContextMenu();
    const seq = ++searchReqSeq;
    searching = true;
    centerMode = "search";
    selectedPaths = [];
    try {
      const res = await searchFiles({
        query: searchQuery.trim(),
        scope: searchScope,
        category: searchCategory,
        include_hidden: includeHidden,
        min_size_mb: searchCategory === "large" ? 100 : 0,
        max_results: 150,
      });
      if (seq !== searchReqSeq) return;
      searchRes = res;
    } catch (e) {
      if (seq !== searchReqSeq) return;
      toast.error(`搜索文件失败：${String(e)}`);
    } finally {
      if (seq === searchReqSeq) {
        searching = false;
      }
    }
  }

  function clearSearch() {
    searchQuery = "";
    searchCategory = "all";
    centerMode = "browser";
  }

  // ==================== Context Menu & Keyboard Shortcuts ====================

  function openContextMenu(e: MouseEvent, entry: FileEntry | null) {
    e.preventDefault();
    e.stopPropagation();
    if (entry && !selectedSet.has(entry.path)) {
      selectedPaths = [entry.path];
    }
    const isArch = Boolean(entry && !entry.is_dir && isSupportedArchiveName(entry.name));
    const isShortcutCandidate = isDesktopShortcutCandidate(entry);
    const menuW = 232;
    const menuH = entry
      ? isArch
        ? 520
        : isShortcutCandidate
          ? 472
          : 415
      : 165;
    const clampedH = Math.min(menuH, window.innerHeight - 16);
    const x = Math.max(8, Math.min(e.clientX, window.innerWidth - menuW - 8));
    const y = Math.max(8, Math.min(e.clientY, window.innerHeight - clampedH - 8));
    ctxMenu = { x, y, entry };
  }

  function closeContextMenu() {
    if (ctxMenu) ctxMenu = null;
    if (collapsedCrumbsMenu) collapsedCrumbsMenu = null;
  }

  function toggleCollapsedCrumbsMenu(e: MouseEvent) {
    e.stopPropagation();
    if (collapsedCrumbsMenu) {
      collapsedCrumbsMenu = null;
      return;
    }
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const menuW = 240;
    const menuH = 260;
    const clampedH = Math.min(menuH, window.innerHeight - 16);
    const x = Math.max(8, Math.min(rect.left, window.innerWidth - menuW - 8));
    const y = Math.max(8, Math.min(rect.bottom + 6, window.innerHeight - clampedH - 8));
    collapsedCrumbsMenu = { x, y };
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      if (ctxMenu || collapsedCrumbsMenu) {
        closeContextMenu();
        return;
      }
      if (archiveModalOpen) {
        closeArchiveModal();
        return;
      }
      if (compressModalOpen) {
        compressModalOpen = false;
        return;
      }
      if (propsModalOpen) {
        propsModalOpen = false;
        return;
      }
      if (modalKind) {
        closeModal();
        return;
      }
    }

    const tag = (e.target as HTMLElement | null)?.tagName;
    if (
      tag === "INPUT" ||
      tag === "TEXTAREA" ||
      tag === "SELECT" ||
      modalKind ||
      archiveModalOpen ||
      compressModalOpen ||
      propsModalOpen
    ) {
      return;
    }

    if (e.key === "F5") {
      e.preventDefault();
      refreshCurrent();
    } else if (e.key === "F2" && singleSelected) {
      e.preventDefault();
      openRenameModal(singleSelected);
    } else if (e.altKey && e.key === "Enter" && singleSelected) {
      e.preventDefault();
      openPropertiesModal(singleSelected);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && activeEntries.length > 0) {
      e.preventDefault();
      selectedPaths = activeEntries.map((x) => x.path);
    } else if (e.key === "Delete" && selectedEntries.length > 0) {
      e.preventDefault();
      openTrashModal();
    } else if (e.key === "Backspace" && centerMode === "browser" && canGoUp) {
      e.preventDefault();
      goUp();
    } else if (e.altKey && e.key === "ArrowLeft" && canGoBack) {
      e.preventDefault();
      goBack();
    } else if (e.altKey && e.key === "ArrowRight" && canGoForward) {
      e.preventDefault();
      goForward();
    } else if (e.altKey && e.key === "ArrowUp" && centerMode === "browser" && canGoUp) {
      e.preventDefault();
      goUp();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c" && selectedEntries.length > 0) {
      e.preventDefault();
      stageClipboard("copy");
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "x" && selectedEntries.length > 0) {
      e.preventDefault();
      stageClipboard("cut");
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "v" && clipboard && centerMode === "browser") {
      e.preventDefault();
      handlePaste();
    }
  }

  // ==================== Helpers ====================

  function typeLabel(entry: FileEntry): string {
    if (entry.is_dir) return "文件夹";
    if (isSupportedArchiveName(entry.name)) {
      const lower = entry.name.toLowerCase();
      if (lower.endsWith(".tar.gz") || lower.endsWith(".tgz")) return "TAR.GZ";
      if (lower.endsWith(".tar.xz") || lower.endsWith(".txz")) return "TAR.XZ";
      if (lower.endsWith(".tar.bz2") || lower.endsWith(".tbz2")) return "TAR.BZ2";
      if (lower.endsWith(".tar.zst") || lower.endsWith(".tzst")) return "TAR.ZST";
      return entry.extension ? entry.extension.toUpperCase() : "压缩包";
    }
    if (entry.extension) return entry.extension.toUpperCase();
    switch (entry.category) {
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
      case "executable":
        return "程序";
      default:
        return "文件";
    }
  }

  function isPathInside(path: string, root: string): boolean {
    if (!path || !root) return false;
    return path === root || path.startsWith(root.endsWith("/") ? root : `${root}/`);
  }
</script>

<svelte:window onclick={closeContextMenu} onkeydown={handleWindowKeydown} />

<div class="h-[calc(100vh-64px)] min-h-[540px] flex flex-col gap-2.5 min-w-0">
  <!-- ==================== Top Explorer Bar ==================== -->
  <header class="ld-glass-card px-2.5 py-2 flex items-center gap-2 shrink-0 min-w-0">
    <!-- History & Up & Refresh -->
    <div class="flex items-center gap-1 shrink-0">
      <button
        type="button"
        title="后退 (Alt+←)"
        aria-label="后退"
        disabled={!canGoBack}
        onclick={goBack}
        class="ld-btn-ghost h-7 w-7 rounded-lg flex items-center justify-center cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <ArrowLeft class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="前进 (Alt+→)"
        aria-label="前进"
        disabled={!canGoForward}
        onclick={goForward}
        class="ld-btn-ghost h-7 w-7 rounded-lg flex items-center justify-center cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <ArrowRight class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="上一级目录 (Backspace)"
        aria-label="上一级目录"
        disabled={!canGoUp || centerMode !== "browser"}
        onclick={goUp}
        class="ld-btn-ghost h-7 w-7 rounded-lg flex items-center justify-center cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <ArrowUp class="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        title="刷新 (F5)"
        aria-label="刷新"
        onclick={refreshCurrent}
        class="ld-btn-ghost h-7 w-7 rounded-lg flex items-center justify-center cursor-pointer"
      >
        <RefreshCw class="h-3.5 w-3.5 {loadingDir || searching ? 'animate-spin text-accent' : ''}" />
      </button>
    </div>

    <!-- Interactive Windows Breadcrumb / Raw Path Bar -->
    <div
      class="flex-1 min-w-0 h-8 rounded-xl border border-border bg-panel-alt px-2 flex items-center gap-1 overflow-hidden focus-within:border-accent transition-colors"
    >
      {#if editingPath}
        <FolderOpen class="h-3.5 w-3.5 text-accent shrink-0" />
        <input
          bind:this={pathInputEl}
          type="text"
          bind:value={rawPathInput}
          onkeydown={handlePathInputKeydown}
          onblur={() => (editingPath = false)}
          placeholder="输入 Linux 路径，如 ~/Downloads 或 /run/media/mmcblk0p1"
          class="flex-1 min-w-0 bg-transparent text-xs font-mono text-ink outline-none px-1"
        />
        <button
          type="button"
          onmousedown={(e) => {
            e.preventDefault();
            submitRawPath();
          }}
          class="rounded-md bg-accent text-white px-2 py-0.5 text-[11px] font-medium cursor-pointer shrink-0 inline-flex items-center gap-1"
        >
          <CornerDownLeft class="h-3 w-3" />
          前往
        </button>
      {:else}
        <div
          bind:this={breadcrumbScrollEl}
          class="flex items-center gap-0.5 min-w-0 flex-1 overflow-x-auto no-scrollbar"
        >
          {#if centerMode === "games"}
            <span class="inline-flex items-center gap-1.5 px-1.5 text-xs font-semibold text-ink shrink-0">
              <Gamepad2 class="h-3.5 w-3.5 text-accent" />
              Steam 游戏本体与模拟 C 盘存档
            </span>
          {:else if centerMode === "search"}
            <span class="inline-flex items-center gap-1.5 px-1.5 text-xs font-semibold text-ink shrink-0">
              <FolderSearch class="h-3.5 w-3.5 text-accent" />
              搜索结果{searchQuery.trim() ? `：${searchQuery.trim()}` : ""}
            </span>
          {:else if listing && listing.breadcrumbs.length > 0}
            {#if breadcrumbDisplay.head}
              <button
                type="button"
                onclick={() => navigateTo(breadcrumbDisplay.head!.path)}
                title={breadcrumbDisplay.head.path}
                class="rounded-md px-1.5 py-0.5 text-xs truncate max-w-[120px] cursor-pointer transition-colors shrink-0 text-ink-muted hover:text-ink hover:bg-panel"
              >
                {breadcrumbDisplay.head.label}
              </button>
              <ChevronRight class="h-3 w-3 text-ink-subtle shrink-0" />
              <button
                type="button"
                onclick={toggleCollapsedCrumbsMenu}
                title="展开中间 {breadcrumbDisplay.collapsed.length} 级目录（{breadcrumbDisplay.collapsed.map((c) => c.label).join(' › ')}）"
                aria-label="展开隐藏的中间路径"
                class="rounded-md px-1.5 py-0.5 text-xs font-mono cursor-pointer transition-colors shrink-0 {collapsedCrumbsMenu
                  ? 'bg-accent-soft text-accent'
                  : 'text-ink-muted hover:text-ink hover:bg-panel'}"
              >
                …
              </button>
              <ChevronRight class="h-3 w-3 text-ink-subtle shrink-0" />
            {/if}

            {#each breadcrumbDisplay.tail as seg, idx (seg.path)}
              {@const isLast = idx === breadcrumbDisplay.tail.length - 1}
              {#if idx > 0}
                <ChevronRight class="h-3 w-3 text-ink-subtle shrink-0" />
              {/if}
              <button
                type="button"
                onclick={() => navigateTo(seg.path)}
                title={seg.path}
                class="rounded-md px-1.5 py-0.5 text-xs truncate cursor-pointer transition-colors shrink-0 {isLast
                  ? 'max-w-[180px] font-semibold text-ink bg-accent-soft/60'
                  : 'max-w-[125px] text-ink-muted hover:text-ink hover:bg-panel'}"
              >
                {seg.label}
              </button>
            {/each}
          {:else}
            <span class="text-xs text-ink-subtle px-1">正在加载路径...</span>
          {/if}

          <!-- Click empty space to toggle raw path input (Windows 11 behavior) -->
          <button
            type="button"
            aria-label="编辑原始路径"
            title="点击手动输入 Linux 路径"
            onclick={startEditPath}
            class="flex-1 min-w-[20px] h-6 cursor-text"
          ></button>
        </div>

        <div class="flex items-center gap-0.5 shrink-0 pl-1 border-l border-border/70">
          <button
            type="button"
            title="手动输入路径"
            aria-label="手动输入路径"
            onclick={startEditPath}
            class="rounded-md p-1 text-ink-subtle hover:text-ink hover:bg-panel cursor-pointer"
          >
            <Pencil class="h-3 w-3" />
          </button>
          <button
            type="button"
            title="复制当前路径"
            aria-label="复制当前路径"
            onclick={() => copyTextToClipboard(currentPath)}
            class="rounded-md p-1 text-ink-subtle hover:text-ink hover:bg-panel cursor-pointer"
          >
            <Copy class="h-3 w-3" />
          </button>
        </div>
      {/if}
    </div>

    <!-- Compact Inline Search Box -->
    <div class="relative w-[178px] xl:w-[224px] shrink-0">
      <Search class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
      <input
        type="text"
        bind:value={searchQuery}
        onkeydown={(e) => {
          if (e.key === "Enter") runSearch();
        }}
        placeholder="搜文件、Mod、AppImage..."
        class="w-full h-8 rounded-xl border border-border bg-panel-alt pl-8 pr-7 text-xs text-ink outline-none focus:border-accent"
      />
      {#if searchQuery || centerMode === "search"}
        <button
          type="button"
          title="清除搜索并返回目录"
          aria-label="清除搜索"
          onclick={clearSearch}
          class="absolute right-2 top-1/2 -translate-y-1/2 text-ink-subtle hover:text-ink cursor-pointer"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      {/if}
    </div>
  </header>

  <!-- ==================== Command Ribbon ==================== -->
  <section class="ld-glass-card px-2.5 py-1.5 flex flex-wrap items-center justify-between gap-1.5 shrink-0 min-w-0">
    <div class="flex flex-wrap items-center gap-1 min-w-0">
      <button
        type="button"
        onclick={openMkdirModal}
        disabled={busyOp}
        class="inline-flex items-center gap-1.5 rounded-lg bg-accent-soft px-2.5 py-1 text-xs font-medium text-accent hover:brightness-110 cursor-pointer transition-all disabled:opacity-45"
      >
        <FolderPlus class="h-3.5 w-3.5" />
        <span>新建文件夹</span>
      </button>

      <span class="h-4 w-px bg-border mx-0.5 hidden sm:inline-block"></span>

      <button
        type="button"
        title="复制选中项 (Ctrl+C)"
        disabled={selectedEntries.length === 0}
        onclick={() => stageClipboard("copy")}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <Copy class="h-3.5 w-3.5" />
        <span>复制</span>
      </button>

      <button
        type="button"
        title="剪切选中项 (Ctrl+X)"
        disabled={selectedEntries.length === 0}
        onclick={() => stageClipboard("cut")}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <Scissors class="h-3.5 w-3.5" />
        <span>剪切</span>
      </button>

      <div class="inline-flex items-center">
        <button
          type="button"
          title="粘贴到当前目录 (Ctrl+V)"
          disabled={!clipboard || centerMode !== "browser" || busyOp}
          onclick={handlePaste}
          class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed transition-all {clipboard
            ? 'ld-btn-pri'
            : 'ld-btn-ghost'}"
        >
          <ClipboardPaste class="h-3.5 w-3.5" />
          <span>粘贴</span>
          {#if clipboard}
            <span class="rounded-full bg-white/25 px-1.5 text-[10px] font-mono tabular-nums">
              {clipboard.paths.length}
            </span>
          {/if}
        </button>
        {#if clipboard}
          <button
            type="button"
            title="清空剪贴板"
            aria-label="清空剪贴板"
            onclick={() => (clipboard = null)}
            class="ml-0.5 rounded-md p-1 text-ink-subtle hover:text-ink hover:bg-panel-alt cursor-pointer"
          >
            <X class="h-3 w-3" />
          </button>
        {/if}
      </div>

      <button
        type="button"
        title="重命名选中项 (F2)"
        disabled={!singleSelected || busyOp}
        onclick={() => openRenameModal()}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <Pencil class="h-3.5 w-3.5" />
        <span>重命名</span>
      </button>

      <button
        type="button"
        title="安全移入系统回收站 (Delete)"
        disabled={selectedEntries.length === 0 || busyOp}
        onclick={() => openTrashModal()}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer hover:text-danger hover:border-danger/40 disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>移入回收站</span>
      </button>

      <button
        type="button"
        title="在右侧抽屉预览文本/配置文件"
        disabled={!canPreviewSelected}
        onclick={() => singleSelected && openPreview(singleSelected)}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed {previewOpen && singleSelected && previewData?.path === singleSelected.path
          ? 'border-accent/50 text-accent'
          : ''}"
      >
        <FileText class="h-3.5 w-3.5" />
        <span>预览</span>
      </button>

      <span class="h-4 w-px bg-border mx-0.5 hidden sm:inline-block"></span>

      {#if selectedArchive}
        <button
          type="button"
          title="Windows 智能解压：有根目录则直接解出，散落文件则自动新建文件夹"
          disabled={busyOp}
          onclick={() => selectedArchive && runExtractArchive(selectedArchive.path, "smart")}
          class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-45"
        >
          <Sparkles class="h-3.5 w-3.5" />
          <span>智能解压</span>
        </button>
        <button
          type="button"
          title="内置浏览压缩包内容并选择解压方式"
          disabled={busyOp}
          onclick={() => selectedArchive && openArchiveInspector(selectedArchive, false)}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-45"
        >
          <Archive class="h-3.5 w-3.5 text-accent" />
          <span>查看包内容</span>
        </button>
      {:else if selectedEntries.length > 0 && centerMode === "browser"}
        <button
          type="button"
          title="将选中项目打包为 Windows 通用 ZIP 或 tar.gz"
          disabled={busyOp}
          onclick={() => openCompressDialog()}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35"
        >
          <Archive class="h-3.5 w-3.5 text-accent" />
          <span>压缩</span>
        </button>
      {/if}

      <button
        type="button"
        title="查看选中项目属性与大小统计 (Alt+Enter)"
        disabled={!singleSelected}
        onclick={() => singleSelected && openPropertiesModal(singleSelected)}
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed"
      >
        <Info class="h-3.5 w-3.5" />
        <span>属性</span>
      </button>
    </div>

    <!-- Right Ribbon Toggles -->
    <div class="flex items-center gap-1.5 shrink-0">
      <button
        type="button"
        onclick={toggleHiddenFiles}
        title="显示或隐藏 Linux .xxx 隐藏文件"
        class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer transition-colors {includeHidden
          ? 'border-accent/50 bg-accent-soft text-accent'
          : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
      >
        {#if includeHidden}
          <Eye class="h-3 w-3" />
        {:else}
          <EyeOff class="h-3 w-3" />
        {/if}
        <span>隐藏文件</span>
      </button>

      <div class="ld-seg inline-flex items-center gap-0.5" role="group" aria-label="视图切换">
        <button
          type="button"
          onclick={() => (viewMode = "list")}
          title="详细列表视图"
          class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium cursor-pointer transition-all {viewMode === 'list'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <List class="h-3 w-3" />
          <span>列表</span>
        </button>
        <button
          type="button"
          onclick={() => (viewMode = "grid")}
          title="大图标网格视图"
          class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium cursor-pointer transition-all {viewMode === 'grid'
            ? 'ld-seg-active text-ink'
            : 'text-ink-muted hover:text-ink'}"
        >
          <LayoutGrid class="h-3 w-3" />
          <span>图标</span>
        </button>
      </div>
    </div>
  </section>

  <!-- ==================== Split Explorer Workspace ==================== -->
  <div class="ld-glass-card flex-1 min-h-0 flex overflow-hidden min-w-0">
    <!-- Left Navigation Rail (~196px) -->
    <aside class="w-[196px] shrink-0 border-r border-border bg-panel-alt/35 overflow-y-auto p-2.5 space-y-3.5 select-none">
      <!-- Section 1: This PC (Virtual Drives) -->
      <div class="space-y-1.5">
        <div class="px-1.5 text-[10px] font-semibold uppercase tracking-wider text-ink-subtle">
          此电脑（盘符）
        </div>
        <div class="space-y-1.5">
          {#each drives as d (d.path)}
            {@const activeExact = centerMode === "browser" && currentPath === d.path}
            {@const insideDrive = centerMode === "browser" && isPathInside(currentPath, d.path)}
            {@const pct = clampPct(d.usage_pct)}
            <button
              type="button"
              onclick={() => navigateTo(d.path)}
              title={d.path}
              class="w-full rounded-xl border p-2 text-left cursor-pointer transition-all {activeExact
                ? 'border-accent/50 bg-accent-soft/80 shadow-xs'
                : insideDrive
                  ? 'border-border-strong bg-panel/70'
                  : 'border-border/60 bg-panel/40 hover:bg-panel/80 hover:border-border-strong'}"
            >
              <div class="flex items-center gap-2 min-w-0">
                <span
                  class="h-6 w-6 rounded-lg flex items-center justify-center shrink-0 text-[11px] font-mono font-bold {d.is_removable
                    ? 'bg-amber-500/15 text-warn'
                    : 'bg-accent-soft text-accent'}"
                >
                  {d.letter}
                </span>
                <div class="min-w-0 flex-1">
                  <div class="text-[11px] font-semibold text-ink truncate">
                    {d.is_removable ? d.label : "用户主盘 (SSD)"}
                  </div>
                  {#if d.total_bytes > 0}
                    <div class="text-[10px] font-mono text-ink-subtle tabular-nums truncate">
                      {formatBytes(d.available_bytes)} 可用
                    </div>
                  {:else}
                    <div class="text-[10px] text-ink-subtle truncate">
                      {d.is_removable ? "外置扩展盘" : "内置主目录"}
                    </div>
                  {/if}
                </div>
              </div>
              {#if d.total_bytes > 0}
                <div class="mt-1.5 h-1.5 w-full rounded-full bg-[var(--bg-track)] overflow-hidden">
                  <div
                    class="h-full rounded-full transition-all {pct >= 90
                      ? 'bg-danger'
                      : pct >= 78
                        ? 'bg-warn'
                        : 'bg-accent'}"
                    style="width: {pct}%"
                  ></div>
                </div>
              {/if}
            </button>
          {/each}
        </div>
      </div>

      <!-- Section 2: Quick Access -->
      <div class="space-y-1">
        <div class="px-1.5 text-[10px] font-semibold uppercase tracking-wider text-ink-subtle">
          快速访问
        </div>
        {#each quickAccessItems as place (place.id)}
          {@const active = centerMode === "browser" && currentPath === place.path}
          <button
            type="button"
            onclick={() => navigateTo(place.path)}
            title="{place.windows_hint} · {place.path}"
            class="w-full rounded-lg px-2 py-1.5 flex items-center gap-2 text-left text-xs cursor-pointer transition-colors {active
              ? 'bg-accent-soft text-accent font-semibold'
              : 'text-ink-muted hover:text-ink hover:bg-panel/70'}"
          >
            <span class="shrink-0 {active ? 'text-accent' : 'text-ink-subtle'}">
              {#if place.icon === "downloads"}
                <Download class="h-3.5 w-3.5" />
              {:else if place.icon === "desktop"}
                <Monitor class="h-3.5 w-3.5" />
              {:else if place.icon === "documents"}
                <FileText class="h-3.5 w-3.5" />
              {:else if place.icon === "pictures"}
                <Image class="h-3.5 w-3.5" />
              {:else if place.icon === "steam_common"}
                <Gamepad2 class="h-3.5 w-3.5" />
              {:else if place.icon === "screenshots"}
                <Camera class="h-3.5 w-3.5" />
              {:else if place.icon === "flatpak"}
                <Package class="h-3.5 w-3.5" />
              {:else if place.icon === "apps"}
                <AppWindow class="h-3.5 w-3.5" />
              {:else}
                <Folder class="h-3.5 w-3.5" />
              {/if}
            </span>
            <span class="truncate flex-1">{place.title}</span>
          </button>
        {/each}
      </div>

      <!-- Section 3: Steam Games & Proton Saves -->
      <div class="space-y-1 border-t border-border/70 pt-2.5">
        <div class="px-1.5 text-[10px] font-semibold uppercase tracking-wider text-ink-subtle">
          游戏与存档
        </div>
        <button
          type="button"
          onclick={() => {
            closeContextMenu();
            clearPreview();
            centerMode = "games";
            selectedPaths = [];
          }}
          class="w-full rounded-xl px-2.5 py-2 flex items-center justify-between gap-2 text-left text-xs cursor-pointer transition-all {centerMode === 'games'
            ? 'ld-btn-pri font-semibold'
            : 'ld-btn-ghost text-ink hover:border-accent/40'}"
        >
          <span class="inline-flex items-center gap-2 min-w-0">
            <Gamepad2 class="h-3.5 w-3.5 shrink-0 {centerMode === 'games' ? '' : 'text-accent'}" />
            <span class="truncate">Steam 游戏与存档</span>
          </span>
          <span
            class="rounded-md px-1.5 py-0.2 font-mono text-[10px] shrink-0 {centerMode === 'games'
              ? 'bg-white/20 text-white'
              : 'bg-panel-alt text-ink-subtle'}"
          >
            {boot?.game_folders.length ?? 0}
          </span>
        </button>
      </div>
    </aside>

    <!-- ==================== Center Explorer Canvas ==================== -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <section
      class="flex-1 min-w-0 flex flex-col overflow-hidden"
      oncontextmenu={(e) => {
        if (centerMode === "browser") openContextMenu(e, null);
      }}
    >
      {#if centerMode === "browser"}
        {#if loadingDir && !listing}
          <div class="flex-1 flex items-center justify-center text-xs text-ink-muted">
            正在读取目录内容...
          </div>
        {:else if dirError && !listing}
          <div class="flex-1 flex flex-col items-center justify-center gap-3 p-6 text-center">
            <TriangleAlert class="h-8 w-8 text-warn" />
            <div class="text-xs text-ink-muted max-w-md">{dirError}</div>
            <button
              type="button"
              onclick={() => navigateTo(drives[0]?.path ?? "~")}
              class="ld-btn-pri rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer inline-flex items-center gap-1.5"
            >
              <House class="h-3.5 w-3.5" />
              返回用户主盘 (C:)
            </button>
          </div>
        {:else if listing && listing.entries.length === 0}
          <div class="flex-1 flex flex-col items-center justify-center gap-3 p-6 text-center select-none">
            <div class="h-12 w-12 rounded-2xl bg-panel-alt border border-border flex items-center justify-center text-ink-subtle">
              <FolderOpen class="h-6 w-6" />
            </div>
            <div>
              <div class="text-xs font-semibold text-ink">此文件夹为空</div>
              <div class="text-[11px] text-ink-subtle mt-0.5">
                可以新建文件夹，或从其他目录复制文件粘贴到这里
              </div>
            </div>
            <div class="flex items-center gap-2">
              <button
                type="button"
                onclick={openMkdirModal}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer"
              >
                <FolderPlus class="h-3.5 w-3.5 text-accent" />
                新建文件夹
              </button>
              {#if clipboard}
                <button
                  type="button"
                  onclick={handlePaste}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer"
                >
                  <ClipboardPaste class="h-3.5 w-3.5" />
                  粘贴 ({clipboard.paths.length})
                </button>
              {/if}
            </div>
          </div>
        {:else if listing && viewMode === "list"}
          <!-- Sortable Table Header -->
          <div
            class="grid items-center gap-2 px-3 py-1.5 border-b border-border bg-panel-alt/50 text-[11px] font-medium text-ink-subtle shrink-0 select-none {previewOpen
              ? 'grid-cols-[24px_minmax(0,1fr)_74px]'
              : 'grid-cols-[24px_minmax(0,1fr)_126px_74px_76px]'}"
          >
            <div class="flex items-center justify-center">
              <input
                type="checkbox"
                checked={allSelected}
                onchange={toggleSelectAll}
                aria-label="全选"
                class="rounded border-border accent-[var(--accent-main)] cursor-pointer"
              />
            </div>

            <button
              type="button"
              onclick={() => toggleSort("name")}
              class="flex items-center gap-1 text-left hover:text-ink cursor-pointer truncate"
            >
              <span>名称</span>
              {#if sortBy === "name"}
                {#if sortDesc}<ChevronDown class="h-3 w-3 text-accent" />{:else}<ChevronUp class="h-3 w-3 text-accent" />{/if}
              {/if}
            </button>

            {#if !previewOpen}
              <button
                type="button"
                onclick={() => toggleSort("modified")}
                class="flex items-center gap-1 text-left hover:text-ink cursor-pointer truncate"
              >
                <span>修改日期</span>
                {#if sortBy === "modified"}
                  {#if sortDesc}<ChevronDown class="h-3 w-3 text-accent" />{:else}<ChevronUp class="h-3 w-3 text-accent" />{/if}
                {/if}
              </button>

              <button
                type="button"
                onclick={() => toggleSort("type")}
                class="flex items-center gap-1 text-left hover:text-ink cursor-pointer truncate"
              >
                <span>类型</span>
                {#if sortBy === "type"}
                  {#if sortDesc}<ChevronDown class="h-3 w-3 text-accent" />{:else}<ChevronUp class="h-3 w-3 text-accent" />{/if}
                {/if}
              </button>
            {/if}

            <button
              type="button"
              onclick={() => toggleSort("size")}
              class="flex items-center justify-end gap-1 text-right hover:text-ink cursor-pointer truncate"
            >
              <span>大小</span>
              {#if sortBy === "size"}
                {#if sortDesc}<ChevronDown class="h-3 w-3 text-accent" />{:else}<ChevronUp class="h-3 w-3 text-accent" />{/if}
              {/if}
            </button>
          </div>

          <!-- File List Rows -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            onclick={(e) => {
              if (e.target === e.currentTarget) selectedPaths = [];
            }}
            class="flex-1 overflow-y-auto divide-y divide-border/45 select-none"
          >
            {#each listing.entries as entry, idx (entry.path)}
              {@const selected = selectedSet.has(entry.path)}
              {@const isCut = cutPathSet.has(entry.path)}
              {@const previewable = !entry.is_dir && isPreviewableTextFile(entry.name)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                onclick={(e) => handleRowClick(entry, idx, e)}
                ondblclick={() => openEntryInApp(entry)}
                oncontextmenu={(e) => openContextMenu(e, entry)}
                class="group grid items-center gap-2 px-3 py-1.5 text-xs cursor-default transition-colors {previewOpen
                  ? 'grid-cols-[24px_minmax(0,1fr)_74px]'
                  : 'grid-cols-[24px_minmax(0,1fr)_126px_74px_76px]'} {selected
                  ? 'bg-accent-soft/75 text-ink'
                  : 'hover:bg-panel-alt/65 text-ink'} {isCut ? 'opacity-50' : ''}"
              >
                <div class="flex items-center justify-center">
                  <input
                    type="checkbox"
                    checked={selected}
                    onclick={(e) => e.stopPropagation()}
                    onchange={(e) => toggleCheckbox(entry, idx, e)}
                    aria-label="选择 {entry.name}"
                    class="rounded border-border accent-[var(--accent-main)] cursor-pointer"
                  />
                </div>

                <!-- File icon + name + inline action pills -->
                <div class="flex items-center gap-2 min-w-0">
                  <span class="shrink-0">
                    {@render entryIcon(entry, "h-4 w-4")}
                  </span>
                  <span class="truncate font-medium" title={entry.name}>{entry.name}</span>

                  {#if entry.needs_chmod_x}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        handleChmodAppimage(entry, true);
                      }}
                      title="授予执行权限 (u+x) 并立即启动此 AppImage"
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer shrink-0 ml-auto"
                    >
                      <Play class="h-2.5 w-2.5" />
                      赋权运行
                    </button>
                  {:else if !entry.is_dir && isSupportedArchiveName(entry.name)}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        openArchiveInspector(entry, false);
                      }}
                      title="内置预览压缩包并一键智能解压（Windows 风格）"
                      class="rounded-md border border-accent/35 bg-accent-soft/80 px-2 py-0.5 text-[10px] font-medium text-accent hover:brightness-110 cursor-pointer shrink-0 ml-auto inline-flex items-center gap-1"
                    >
                      <FolderOutput class="h-2.5 w-2.5" />
                      解压
                    </button>
                  {:else if previewable}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        openPreview(entry);
                      }}
                      title="在右侧预览此文本/配置文件"
                      class="opacity-0 group-hover:opacity-100 focus:opacity-100 rounded-md border border-border bg-panel px-1.5 py-0.5 text-[10px] text-ink-muted hover:text-accent hover:border-accent/40 cursor-pointer shrink-0 ml-auto transition-opacity"
                    >
                      预览
                    </button>
                  {/if}
                </div>

                {#if !previewOpen}
                  <div class="font-mono text-[11px] text-ink-subtle tabular-nums truncate">
                    {entry.modified_at ? formatTimeShort(entry.modified_at).slice(0, 16) : "—"}
                  </div>
                  <div class="text-[11px] text-ink-subtle truncate">
                    {typeLabel(entry)}
                  </div>
                {/if}

                <div class="font-mono text-[11px] text-ink-muted tabular-nums text-right truncate">
                  {entry.is_dir ? "—" : formatBytes(entry.size_bytes)}
                </div>
              </div>
            {/each}
          </div>
        {:else if listing && viewMode === "grid"}
          <!-- Icon Grid Mode -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            onclick={(e) => {
              if (e.target === e.currentTarget) selectedPaths = [];
            }}
            class="flex-1 overflow-y-auto p-3 select-none"
          >
            <div
              class="grid gap-2.5 {previewOpen
                ? 'grid-cols-2 lg:grid-cols-3'
                : 'grid-cols-3 lg:grid-cols-4 xl:grid-cols-5'}"
            >
              {#each listing.entries as entry, idx (entry.path)}
                {@const selected = selectedSet.has(entry.path)}
                {@const isCut = cutPathSet.has(entry.path)}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  onclick={(e) => handleRowClick(entry, idx, e)}
                  ondblclick={() => openEntryInApp(entry)}
                  oncontextmenu={(e) => openContextMenu(e, entry)}
                  class="group relative rounded-xl border p-2.5 flex flex-col items-center text-center gap-1.5 cursor-default transition-all {selected
                    ? 'border-accent/60 bg-accent-soft/65 shadow-xs'
                    : 'border-border/70 bg-panel-alt/40 hover:bg-panel-alt/90 hover:border-border-strong'} {isCut
                    ? 'opacity-50'
                    : ''}"
                >
                  <input
                    type="checkbox"
                    checked={selected}
                    onclick={(e) => e.stopPropagation()}
                    onchange={(e) => toggleCheckbox(entry, idx, e)}
                    aria-label="选择 {entry.name}"
                    class="absolute top-2 left-2 rounded border-border accent-[var(--accent-main)] cursor-pointer {selected
                      ? 'opacity-100'
                      : 'opacity-0 group-hover:opacity-100'} transition-opacity"
                  />

                  <div class="h-11 w-11 rounded-xl bg-panel flex items-center justify-center border border-border/60 mt-1">
                    {@render entryIcon(entry, "h-6 w-6")}
                  </div>

                  <div class="w-full text-[11px] font-medium text-ink line-clamp-2 break-all leading-snug" title={entry.name}>
                    {entry.name}
                  </div>

                  <div class="text-[10px] font-mono text-ink-subtle tabular-nums">
                    {entry.is_dir ? "文件夹" : formatBytes(entry.size_bytes)}
                  </div>

                  {#if entry.needs_chmod_x}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        handleChmodAppimage(entry, true);
                      }}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer"
                    >
                      <Play class="h-2.5 w-2.5" />
                      赋权运行
                    </button>
                  {:else if !entry.is_dir && isSupportedArchiveName(entry.name)}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        openArchiveInspector(entry, false);
                      }}
                      class="rounded-md border border-accent/35 bg-accent-soft/80 px-2 py-0.5 text-[10px] font-medium text-accent hover:brightness-110 cursor-pointer inline-flex items-center gap-1"
                    >
                      <FolderOutput class="h-2.5 w-2.5" />
                      解压
                    </button>
                  {/if}
                </div>
              {/each}
            </div>
          </div>
        {/if}
      {:else if centerMode === "games"}
        <!-- ==================== Steam Games & Proton Saves Quick-Jump View ==================== -->
        <div class="px-3.5 py-2.5 border-b border-border flex flex-wrap items-center justify-between gap-2 bg-panel-alt/40 shrink-0">
          <div class="min-w-0">
            <div class="text-xs font-semibold text-ink">Steam 游戏本体 & Proton 模拟 C 盘存档</div>
            <div class="text-[11px] text-ink-muted">
              点击任意入口即可<strong>直接在 LinDeck 内置文件管理器</strong>打开浏览，打 Mod / 备份存档不用切出应用
            </div>
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <div class="relative">
              <Search class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle" />
              <input
                type="text"
                bind:value={gameFilter}
                placeholder="筛选游戏名 / AppID..."
                class="w-44 rounded-lg border border-border bg-panel pl-8 pr-2.5 py-1 text-xs text-ink outline-none focus:border-accent"
              />
            </div>
            <button
              type="button"
              onclick={() => (centerMode = "browser")}
              class="ld-btn-ghost rounded-lg px-2.5 py-1 text-xs cursor-pointer"
            >
              返回目录
            </button>
          </div>
        </div>

        <div class="flex-1 overflow-y-auto divide-y divide-border/60">
          {#if filteredGames.length === 0}
            <div class="p-8 text-center text-xs text-ink-subtle">
              未检测到已安装 Steam 游戏（请确认 microSD 卡已挂载后点击顶部刷新）。
            </div>
          {:else}
            {#each filteredGames as g (`${g.library_path}:${g.appid}`)}
              <div class="px-3.5 py-3 flex flex-wrap items-center justify-between gap-2.5 hover:bg-panel-alt/50 transition-colors">
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <Gamepad2 class="h-4 w-4 text-accent shrink-0" />
                    <span class="text-xs font-semibold text-ink truncate">{g.game_name}</span>
                    <span class="font-mono text-[10px] text-ink-subtle">#{g.appid}</span>
                    <span class="rounded bg-panel-alt border border-border px-1.5 py-0.2 font-mono text-[10px] text-ink-muted">
                      {g.is_removable_lib ? "D: microSD" : "C: 内置 SSD"}
                    </span>
                    {#if g.size_on_disk > 0}
                      <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
                        {formatBytes(g.size_on_disk)}
                      </span>
                    {/if}
                  </div>
                  <div class="mt-1 font-mono text-[10px] text-ink-subtle truncate" title={g.install_path ?? g.library_path}>
                    {g.install_path ?? g.library_path}
                  </div>
                </div>

                <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                  {#if g.install_path}
                    <button
                      type="button"
                      onclick={() => navigateTo(g.install_path!)}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
                    >
                      <FolderOpen class="h-3 w-3 text-accent" />
                      浏览游戏本体
                    </button>
                  {/if}
                  {#if g.proton_saves_path}
                    <button
                      type="button"
                      onclick={() => navigateTo(g.proton_saves_path!)}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
                    >
                      <Save class="h-3 w-3" />
                      浏览模拟 C 盘存档
                    </button>
                  {/if}
                  {#if g.proton_drive_c_path}
                    <button
                      type="button"
                      onclick={() => navigateTo(g.proton_drive_c_path!)}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer"
                    >
                      <HardDrive class="h-3 w-3 text-ink-muted" />
                      C 盘根
                    </button>
                  {/if}
                </div>
              </div>
            {/each}
          {/if}
        </div>
      {:else if centerMode === "search"}
        <!-- ==================== Full-Disk / Scoped Search Results View ==================== -->
        <div class="px-3 py-2 border-b border-border bg-panel-alt/40 space-y-2 shrink-0">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-1.5">
              <select
                bind:value={searchScope}
                onchange={() => runSearch()}
                aria-label="搜索范围"
                class="rounded-lg border border-border bg-panel px-2 py-1 text-[11px] text-ink outline-none focus:border-accent"
              >
                <option value="all">全部盘符（C: + SD 卡）</option>
                <option value="downloads">仅下载目录</option>
                <option value="home">仅用户主盘 (C:)</option>
                <option value="microsd">仅 microSD / 外置盘</option>
                <option value="steam">仅 Steam 游戏库</option>
              </select>

              {#each SEARCH_CATEGORIES as cat (cat.id)}
                <button
                  type="button"
                  onclick={() => runSearch(cat.id)}
                  class="rounded-md px-2 py-0.5 text-[11px] font-medium cursor-pointer transition-colors {searchCategory === cat.id
                    ? 'bg-accent text-white'
                    : 'bg-panel text-ink-muted hover:text-ink border border-border/60'}"
                >
                  {cat.label}
                </button>
              {/each}
            </div>

            <div class="flex items-center gap-2 shrink-0">
              {#if searchRes}
                <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
                  {searchRes.items.length} 项 · 扫描 {searchRes.scanned_entries.toLocaleString()} · {searchRes.elapsed_ms} ms
                </span>
              {/if}
              <button
                type="button"
                onclick={clearSearch}
                class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] cursor-pointer"
              >
                返回目录
              </button>
            </div>
          </div>
        </div>

        <div class="flex-1 overflow-y-auto divide-y divide-border/50">
          {#if searching}
            <div class="p-8 text-center text-xs text-ink-muted">正在检索本地磁盘与 microSD...</div>
          {:else if !searchRes || searchRes.items.length === 0}
            <div class="p-8 text-center text-xs text-ink-subtle">
              未找到匹配文件，可切换范围或开启右上角「隐藏文件」重试。
            </div>
          {:else}
            {#each searchRes.items as entry, idx (entry.path)}
              {@const selected = selectedSet.has(entry.path)}
              {@const previewable = !entry.is_dir && isPreviewableTextFile(entry.name)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                onclick={(e) => handleRowClick(entry, idx, e)}
                ondblclick={() => openEntryInApp(entry)}
                oncontextmenu={(e) => openContextMenu(e, entry)}
                class="px-3 py-2 flex items-center justify-between gap-2.5 text-xs transition-colors {selected
                  ? 'bg-accent-soft/75'
                  : 'hover:bg-panel-alt/60'}"
              >
                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-2 min-w-0">
                    <span class="shrink-0">{@render entryIcon(entry, "h-4 w-4")}</span>
                    <span class="font-semibold text-ink truncate" title={entry.name}>{entry.name}</span>
                    <span class="rounded bg-panel-alt border border-border px-1.5 py-0.2 text-[10px] text-ink-muted shrink-0">
                      {entry.location_badge}
                    </span>
                    {#if entry.needs_chmod_x}
                      <span class="inline-flex items-center gap-0.5 rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] text-warn shrink-0">
                        <ShieldCheck class="h-2.5 w-2.5" />
                        未赋权
                      </span>
                    {/if}
                  </div>
                  <div class="mt-0.5 flex items-center gap-3 font-mono text-[10px] text-ink-subtle truncate">
                    {#if !entry.is_dir}
                      <span class="tabular-nums text-ink-muted shrink-0">{formatBytes(entry.size_bytes)}</span>
                    {/if}
                    <span class="truncate" title={entry.path}>{entry.path}</span>
                  </div>
                </div>

                <div class="flex items-center gap-1 shrink-0">
                  {#if entry.needs_chmod_x}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        handleChmodAppimage(entry, true);
                      }}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium cursor-pointer"
                    >
                      <Play class="h-3 w-3" />
                      赋权运行
                    </button>
                  {/if}
                  {#if !entry.is_dir && isSupportedArchiveName(entry.name)}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        openArchiveInspector(entry, false);
                      }}
                      class="ld-btn-pri inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium cursor-pointer"
                    >
                      <FolderOutput class="h-3 w-3" />
                      解压
                    </button>
                  {/if}
                  {#if previewable}
                    <button
                      type="button"
                      onclick={(e) => {
                        e.stopPropagation();
                        openPreview(entry);
                      }}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] cursor-pointer"
                    >
                      <FileText class="h-3 w-3" />
                      预览
                    </button>
                  {/if}
                  <button
                    type="button"
                    onclick={(e) => {
                      e.stopPropagation();
                      if (entry.is_dir) {
                        navigateTo(entry.path);
                      } else {
                        navigateTo(entry.parent_dir, { selectPath: entry.path });
                      }
                    }}
                    class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium cursor-pointer"
                  >
                    <FolderOpen class="h-3 w-3 text-accent" />
                    在内置管理器打开
                  </button>
                </div>
              </div>
            {/each}
          {/if}
        </div>
      {/if}
    </section>

    <!-- ==================== Optional Right Text/Config Preview Drawer ==================== -->
    {#if previewOpen && centerMode !== "games"}
      <aside class="w-[320px] xl:w-[360px] shrink-0 border-l border-border bg-panel-alt/45 flex flex-col overflow-hidden min-w-0">
        <div class="px-3 py-2 border-b border-border flex items-center justify-between gap-2 shrink-0">
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5 min-w-0">
              <FileText class="h-3.5 w-3.5 text-accent shrink-0" />
              <span class="text-xs font-semibold text-ink truncate" title={previewData?.name ?? ""}>
                {previewData?.name ?? "文本预览"}
              </span>
              {#if previewData?.extension}
                <span class="rounded bg-accent-soft px-1.5 py-0.2 font-mono text-[10px] text-accent uppercase shrink-0">
                  {previewData.extension}
                </span>
              {/if}
            </div>
            {#if previewData}
              <div class="text-[10px] font-mono text-ink-subtle tabular-nums mt-0.5">
                {formatBytes(previewData.size_bytes)} · {previewData.line_count} 行
              </div>
            {/if}
          </div>

          <div class="flex items-center gap-1 shrink-0">
            {#if previewData}
              <button
                type="button"
                title="复制预览文本"
                aria-label="复制预览文本"
                onclick={() => previewData && copyTextToClipboard(previewData.content, "已复制文件内容")}
                class="ld-btn-ghost rounded-md p-1 text-ink-subtle hover:text-ink cursor-pointer"
              >
                <Copy class="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                title="用系统默认编辑器打开"
                aria-label="外部打开"
                onclick={() => previewData && handleOpenExternal(previewData.path)}
                class="ld-btn-ghost rounded-md p-1 text-ink-subtle hover:text-ink cursor-pointer"
              >
                <ExternalLink class="h-3.5 w-3.5" />
              </button>
            {/if}
            <button
              type="button"
              title="关闭预览抽屉"
              aria-label="关闭预览"
              onclick={clearPreview}
              class="ld-btn-ghost rounded-md p-1 text-ink-subtle hover:text-ink cursor-pointer"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {#if previewData?.truncated}
          <div class="px-3 py-1 bg-amber-500/12 border-b border-amber-500/25 text-[10px] text-warn shrink-0">
            文件较大，已安全截取前 64 KB 内容预览
          </div>
        {/if}

        <div class="flex-1 overflow-auto p-2.5 select-text">
          {#if previewLoading}
            <div class="p-6 text-center text-xs text-ink-muted">正在读取文件内容...</div>
          {:else if previewError}
            <div class="p-4 text-xs text-warn leading-relaxed">{previewError}</div>
          {:else if previewData}
            <div class="font-mono text-[11px] leading-relaxed text-ink">
              {#each previewLines as line, lineIdx}
                <div class="flex gap-2.5 hover:bg-panel/60 px-1 rounded">
                  <span class="w-7 text-right text-ink-subtle/70 select-none shrink-0 tabular-nums">
                    {lineIdx + 1}
                  </span>
                  <span class="whitespace-pre break-all">{line || " "}</span>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </aside>
    {/if}
  </div>

  <!-- ==================== Bottom Status Bar ==================== -->
  <footer class="ld-glass-card px-3 py-1.5 flex items-center justify-between gap-3 text-[11px] text-ink-muted shrink-0 min-w-0">
    <div class="flex items-center gap-2.5 min-w-0 truncate">
      {#if centerMode === "browser" && listing}
        <span class="tabular-nums shrink-0">
          共 {listing.entries.length} 个项目（{listing.folder_count} 文件夹 · {listing.file_count} 文件）
        </span>
      {:else if centerMode === "games"}
        <span class="tabular-nums shrink-0">共 {filteredGames.length} 款已安装 Steam 游戏</span>
      {:else if centerMode === "search" && searchRes}
        <span class="tabular-nums shrink-0">匹配 {searchRes.items.length} 个项目</span>
      {/if}

      {#if selectedEntries.length > 0}
        <span class="text-border-strong">|</span>
        <span class="text-accent font-medium tabular-nums shrink-0">
          已选 {selectedEntries.length} 项{selectedTotalBytes > 0 ? ` (${formatBytes(selectedTotalBytes)})` : ""}
        </span>
      {/if}

      {#if clipboard}
        <span class="text-border-strong hidden sm:inline">|</span>
        <span class="rounded bg-accent-soft px-1.5 py-0.2 text-[10px] text-accent font-medium shrink-0 hidden sm:inline">
          {clipboard.mode === "cut" ? "剪切板" : "已复制"} {clipboard.paths.length} 项
        </span>
      {/if}
    </div>

    <div class="flex items-center gap-2 min-w-0 max-w-[46%] shrink-0">
      <span class="font-mono text-[10px] text-ink-subtle truncate" title={currentPath}>
        {currentPath}
      </span>
      <button
        type="button"
        onclick={() => handleRevealDolphin(singleSelected?.path ?? currentPath)}
        title="在系统 KDE Dolphin 文件管理器中打开当前目录"
        class="ld-btn-ghost inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] text-ink-muted hover:text-ink cursor-pointer shrink-0"
      >
        <ExternalLink class="h-2.5 w-2.5" />
        <span>Dolphin</span>
      </button>
    </div>
  </footer>
</div>

<!-- ==================== Collapsed Breadcrumbs Dropdown ==================== -->
{#if collapsedCrumbsMenu && breadcrumbDisplay.collapsed.length > 0}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:portal
    onclick={(e) => e.stopPropagation()}
    style="left: {collapsedCrumbsMenu.x}px; top: {collapsedCrumbsMenu.y}px;"
    class="fixed z-50 w-[236px] max-h-[min(260px,calc(100vh-16px))] overflow-y-auto ld-popover p-1.5 space-y-0.5 text-xs select-none"
  >
    <div class="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-ink-subtle">
      中间路径 ({breadcrumbDisplay.collapsed.length} 级)
    </div>
    {#each breadcrumbDisplay.collapsed as seg (seg.path)}
      <button
        type="button"
        onclick={() => navigateTo(seg.path)}
        title={seg.path}
        class="w-full rounded-lg px-2 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-accent-soft hover:text-accent cursor-pointer"
      >
        <Folder class="h-3.5 w-3.5 text-warn shrink-0" />
        <span class="truncate">{seg.label}</span>
      </button>
    {/each}
  </div>
{/if}

<!-- ==================== Floating Right-Click Context Menu ==================== -->
{#if ctxMenu}
  {@const item = ctxMenu.entry}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:portal
    onclick={(e) => e.stopPropagation()}
    style="left: {ctxMenu.x}px; top: {ctxMenu.y}px;"
    class="fixed z-50 w-[232px] max-h-[calc(100vh-16px)] overflow-y-auto ld-popover p-1.5 space-y-0.5 text-xs select-none"
  >
    {#if item}
      {@const isArchItem = !item.is_dir && isSupportedArchiveName(item.name)}
      <button
        type="button"
        onclick={() => openEntryInApp(item)}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-accent-soft hover:text-accent cursor-pointer font-medium"
      >
        <FolderOpen class="h-3.5 w-3.5" />
        <span>{item.is_dir ? "打开文件夹" : isArchItem ? "查看压缩包内容（内置）" : "打开"}</span>
      </button>

      {#if isArchItem}
        <button
          type="button"
          onclick={() => runExtractArchive(item.path, "smart")}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-accent hover:bg-accent-soft cursor-pointer font-semibold"
        >
          <Sparkles class="h-3.5 w-3.5 shrink-0" />
          <span>智能解压（推荐）</span>
        </button>
        <button
          type="button"
          onclick={() => runExtractArchive(item.path, "subfolder")}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
        >
          <FolderOutput class="h-3.5 w-3.5 text-accent shrink-0" />
          <span class="truncate">解压到「{stripArchiveExtension(item.name)}\」</span>
        </button>
        <button
          type="button"
          onclick={() => runExtractArchive(item.path, "here")}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
        >
          <FolderOpen class="h-3.5 w-3.5 text-ink-muted shrink-0" />
          <span>解压到当前文件夹</span>
        </button>
        <button
          type="button"
          onclick={() => openArchiveInspector(item, true)}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
        >
          <FolderInput class="h-3.5 w-3.5 text-ink-muted shrink-0" />
          <span>解压到指定文件夹...</span>
        </button>
      {/if}

      {#if item.category === "appimage"}
        <button
          type="button"
          onclick={() => handleChmodAppimage(item, true)}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ok hover:bg-accent-soft cursor-pointer font-medium"
        >
          <Play class="h-3.5 w-3.5" />
          <span>赋权并运行 (.AppImage)</span>
        </button>
      {/if}

      {#if isDesktopShortcutCandidate(item)}
        <button
          type="button"
          onclick={() => handleSendToDesktopShortcut(item)}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-accent hover:bg-accent-soft cursor-pointer font-medium"
        >
          <Monitor class="h-3.5 w-3.5 shrink-0" />
          <span>发送到桌面快捷方式</span>
        </button>
      {/if}

      {#if !item.is_dir && isPreviewableTextFile(item.name)}
        <button
          type="button"
          onclick={() => openPreview(item)}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-accent-soft hover:text-accent cursor-pointer"
        >
          <FileText class="h-3.5 w-3.5" />
          <span>文本预览</span>
        </button>
      {/if}

      <div class="my-1 border-t border-border"></div>

      <button
        type="button"
        onclick={() => stageClipboard("copy")}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
      >
        <Copy class="h-3.5 w-3.5 text-ink-muted" />
        <span>复制</span>
      </button>

      <button
        type="button"
        onclick={() => stageClipboard("cut")}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
      >
        <Scissors class="h-3.5 w-3.5 text-ink-muted" />
        <span>剪切</span>
      </button>

      {#if clipboard && centerMode === "browser"}
        <button
          type="button"
          onclick={handlePaste}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-accent hover:bg-accent-soft cursor-pointer"
        >
          <ClipboardPaste class="h-3.5 w-3.5" />
          <span>粘贴到此目录 ({clipboard.paths.length})</span>
        </button>
      {/if}

      <button
        type="button"
        onclick={() => openRenameModal(item)}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
      >
        <Pencil class="h-3.5 w-3.5 text-ink-muted" />
        <span>重命名</span>
      </button>

      <button
        type="button"
        onclick={() => openTrashModal()}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-danger hover:bg-red-500/12 cursor-pointer"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>移入回收站</span>
      </button>

      <div class="my-1 border-t border-border"></div>

      {#if centerMode === "browser"}
        <button
          type="button"
          onclick={() => runQuickZip()}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-accent-soft hover:text-accent cursor-pointer"
        >
          <Archive class="h-3.5 w-3.5 text-accent" />
          <span>压缩为 ZIP（Win 通用）</span>
        </button>
        <button
          type="button"
          onclick={() => openCompressDialog()}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
        >
          <Archive class="h-3.5 w-3.5 text-ink-muted" />
          <span>添加到压缩包...</span>
        </button>
        <div class="my-1 border-t border-border"></div>
      {/if}

      <button
        type="button"
        onclick={() => openPropertiesModal(item)}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
      >
        <Info class="h-3.5 w-3.5 text-ink-muted" />
        <span>属性 (Alt+Enter)</span>
      </button>

      <button
        type="button"
        onclick={() => copyTextToClipboard(item.path)}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink-muted hover:text-ink hover:bg-panel-alt cursor-pointer"
      >
        <Copy class="h-3.5 w-3.5" />
        <span>复制完整路径</span>
      </button>

      <button
        type="button"
        onclick={() => handleRevealDolphin(item.path)}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink-muted hover:text-ink hover:bg-panel-alt cursor-pointer"
      >
        <ExternalLink class="h-3.5 w-3.5" />
        <span>用系统 Dolphin 打开</span>
      </button>
    {:else}
      <!-- Empty canvas menu -->
      <button
        type="button"
        onclick={openMkdirModal}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-accent-soft hover:text-accent cursor-pointer"
      >
        <FolderPlus class="h-3.5 w-3.5" />
        <span>新建文件夹</span>
      </button>
      {#if clipboard}
        <button
          type="button"
          onclick={handlePaste}
          class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-accent hover:bg-accent-soft cursor-pointer"
        >
          <ClipboardPaste class="h-3.5 w-3.5" />
          <span>粘贴 ({clipboard.paths.length})</span>
        </button>
      {/if}
      <button
        type="button"
        onclick={refreshCurrent}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink hover:bg-panel-alt cursor-pointer"
      >
        <RefreshCw class="h-3.5 w-3.5 text-ink-muted" />
        <span>刷新</span>
      </button>
      <div class="my-1 border-t border-border"></div>
      <button
        type="button"
        onclick={() => handleRevealDolphin(currentPath)}
        class="w-full rounded-lg px-2.5 py-1.5 flex items-center gap-2 text-left text-ink-muted hover:text-ink hover:bg-panel-alt cursor-pointer"
      >
        <ExternalLink class="h-3.5 w-3.5" />
        <span>用系统 Dolphin 打开</span>
      </button>
    {/if}
  </div>
{/if}

<!-- ==================== Inline Action Modals ==================== -->
{#if modalKind}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:portal
    onclick={closeModal}
    class="fixed inset-0 z-50 bg-black/45 backdrop-blur-xs flex items-center justify-center p-4"
  >
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      onclick={(e) => e.stopPropagation()}
      class="ld-glass-card w-full max-w-md p-4 space-y-3.5 border border-border-strong shadow-2xl"
    >
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2">
          {#if modalKind === "mkdir"}
            <FolderPlus class="h-4 w-4 text-accent" />
            <h3 class="text-sm font-semibold text-ink">新建文件夹</h3>
          {:else if modalKind === "rename"}
            <Pencil class="h-4 w-4 text-accent" />
            <h3 class="text-sm font-semibold text-ink">重命名</h3>
          {:else}
            <Trash2 class="h-4 w-4 text-danger" />
            <h3 class="text-sm font-semibold text-ink">移入系统回收站</h3>
          {/if}
        </div>
        <button
          type="button"
          aria-label="关闭弹窗"
          onclick={closeModal}
          class="rounded-lg p-1 text-ink-subtle hover:text-ink hover:bg-panel-alt cursor-pointer"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      {#if modalKind === "mkdir" || modalKind === "rename"}
        <div class="space-y-2">
          <div class="text-[11px] text-ink-muted truncate" title={currentPath}>
            {modalKind === "mkdir" ? `位置：${listing?.display_path ?? currentPath}` : `原名称：${modalTarget?.name ?? ""}`}
          </div>
          <input
            bind:this={modalInputEl}
            type="text"
            bind:value={modalInput}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                submitModal();
              }
            }}
            placeholder={modalKind === "mkdir" ? "输入文件夹名称..." : "输入新名称..."}
            class="w-full rounded-xl border border-border bg-panel-alt px-3 py-2 text-xs text-ink outline-none focus:border-accent"
          />
        </div>
      {:else if modalKind === "trash"}
        <div class="space-y-2 text-xs">
          <p class="text-ink-muted leading-relaxed">
            确定将以下 <strong class="text-ink">{modalTrashEntries.length}</strong> 个项目移入系统回收站（XDG Trash）吗？移入后仍可在回收站中恢复。
          </p>
          <div class="rounded-xl border border-border bg-panel-alt/70 p-2.5 max-h-36 overflow-y-auto space-y-1">
            {#each modalTrashEntries.slice(0, 8) as t (t.path)}
              <div class="flex items-center gap-2 text-[11px] text-ink truncate">
                <span class="shrink-0">{@render entryIcon(t, "h-3.5 w-3.5")}</span>
                <span class="truncate font-medium">{t.name}</span>
              </div>
            {/each}
            {#if modalTrashEntries.length > 8}
              <div class="text-[10px] text-ink-subtle pl-5">
                ... 以及另外 {modalTrashEntries.length - 8} 个项目
              </div>
            {/if}
          </div>
        </div>
      {/if}

      {#if modalError}
        <div class="rounded-lg bg-red-500/12 border border-danger/35 px-2.5 py-1.5 text-[11px] text-danger">
          {modalError}
        </div>
      {/if}

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={closeModal}
          class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          取消
        </button>
        <button
          type="button"
          disabled={busyOp}
          onclick={submitModal}
          class="inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50 {modalKind === 'trash'
            ? 'bg-danger text-white hover:brightness-110'
            : 'ld-btn-pri'}"
        >
          {#if modalKind === "trash"}
            <Trash2 class="h-3.5 w-3.5" />
            <span>{busyOp ? "移入中..." : "确认移入回收站"}</span>
          {:else}
            <Check class="h-3.5 w-3.5" />
            <span>{busyOp ? "处理中..." : "确定"}</span>
          {/if}
        </button>
      </div>
    </div>
  </div>
{/if}

<!-- ==================== Windows-Style Archive / Compress / Properties Modals ==================== -->
<ArchiveInspectorModal
  open={archiveModalOpen}
  loading={archiveLoading}
  extracting={archiveExtracting}
  error={archiveError}
  inspection={archiveInspection}
  initialCustomMode={archiveCustomInit}
  currentDir={currentPath}
  {drives}
  quickPlaces={quickAccessItems}
  onClose={closeArchiveModal}
  onExtract={(mode, customDest, createSub) => {
    if (archiveInspection) {
      runExtractArchive(archiveInspection.archive_path, mode, customDest, createSub);
    }
  }}
/>

<CompressModal
  open={compressModalOpen}
  busy={compressBusy}
  error={compressError}
  entries={compressTargets}
  destDisplayPath={listing?.display_path ?? currentPath}
  onClose={() => (compressModalOpen = false)}
  onSubmit={(name, fmt) => executeCompress(compressTargets, name, fmt)}
/>

<PropertiesModal
  open={propsModalOpen}
  loading={propsLoading}
  togglingExec={propsTogglingExec}
  error={propsError}
  {propsData}
  onClose={() => (propsModalOpen = false)}
  onCopyPath={(p) => copyTextToClipboard(p)}
  onToggleExecutable={handleTogglePropsExecutable}
  onOpenArchive={(p) => {
    propsModalOpen = false;
    const match = activeEntries.find((e) => e.path === p);
    if (match) openArchiveInspector(match, false);
  }}
/>

<!-- ==================== Reusable File Icon Snippet ==================== -->
{#snippet entryIcon(entry: FileEntry, sizeClass: string)}
  {#if entry.is_dir}
    <Folder class="{sizeClass} text-warn" />
  {:else if entry.category === "appimage"}
    <AppWindow class="{sizeClass} text-ok" />
  {:else if entry.category === "save"}
    <Save class="{sizeClass} text-warn" />
  {:else if entry.category === "archive"}
    <Archive class="{sizeClass} text-accent" />
  {:else if entry.category === "image"}
    <Image class="{sizeClass} text-accent" />
  {:else if entry.category === "video"}
    <Film class="{sizeClass} text-accent" />
  {:else if entry.category === "doc"}
    <FileText class="{sizeClass} text-ink-muted" />
  {:else if entry.category === "executable"}
    <FileCode2 class="{sizeClass} text-ok" />
  {:else}
    <File class="{sizeClass} text-ink-muted" />
  {/if}
{/snippet}

<style>
  .no-scrollbar::-webkit-scrollbar {
    display: none;
  }
  .no-scrollbar {
    -ms-overflow-style: none;
    scrollbar-width: none;
  }
</style>
