<script lang="ts">
  import { onMount } from "svelte";
  import { portal } from "../portal";
  import {
    AlertTriangle,
    CheckCircle2,
    Database,
    FolderArchive,
    FolderOpen,
    Gamepad2,
    HardDrive,
    Lock,
    MemoryStick,
    Package,
    RefreshCw,
    Search,
    ShieldAlert,
    ShieldCheck,
    Sparkles,
    Trash2,
    X,
    Zap,
  } from "lucide-svelte";
  import {
    cleanSteamEntry,
    cleanUserCacheEntry,
    revealInFileManager,
  } from "../api";
  import { clampPct, formatBytes } from "../format";
  import {
    cleanAllOrphanedSteam,
    cleanAllUserCaches,
    scanStorageOverviewExtended,
    type InstalledGameSize,
    type StorageOverviewPayloadExtended,
  } from "../storage_extra_api";
  import { toast } from "../toast.svelte";
  import type { MountUsage, SteamCleanupEntry, SystemCacheItem } from "../types";

  type StorageSubTab = "recommended" | "games" | "steam" | "disks";
  type SteamFilterMode = "all" | "orphan" | "installed" | "protected";
  type DriveFilterMode = "all" | "ssd" | "microsd";

  interface ConfirmItemPreview {
    name: string;
    badge?: string;
    bytes: number;
    tooltip?: string;
  }

  interface ConfirmModalState {
    title: string;
    description: string;
    warning?: string;
    bytes: number;
    items?: ConfirmItemPreview[];
    confirmLabel: string;
    tone: "amber" | "danger" | "accent";
    run: () => Promise<void>;
  }

  interface DriveBreakdown {
    mount: MountUsage;
    displayName: string;
    isRemovable: boolean;
    gamesBytes: number;
    shaderBytes: number;
    activeCompatBytes: number;
    reclaimableBytes: number;
    otherUsedBytes: number;
    freeBytes: number;
    gamesPctOfUsed: number;
    shaderPctOfUsed: number;
    activeCompatPctOfUsed: number;
    reclaimablePctOfUsed: number;
  }

  let data = $state<StorageOverviewPayloadExtended | null>(null);
  let loading = $state(true);
  let subTab = $state<StorageSubTab>("recommended");
  let steamFilter = $state<SteamFilterMode>("all");
  let steamSearch = $state("");
  let gameDriveFilter = $state<DriveFilterMode>("all");
  let gameSearch = $state("");
  let busyKey = $state<string | null>(null);
  let executingConfirm = $state(false);
  let confirmModal = $state<ConfirmModalState | null>(null);

  async function runScan() {
    loading = true;
    try {
      data = await scanStorageOverviewExtended();
    } catch (e) {
      toast.error(`扫描存储与 Steam 库失败：${String(e)}`);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    runScan();
  });

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && confirmModal && !executingConfirm) {
      confirmModal = null;
    }
  }

  // ==================== Derived Storage Sense Metrics ====================

  let installedGames = $derived<InstalledGameSize[]>(
    data?.steam_scan.installed_games ?? [],
  );

  let steamEntries = $derived<SteamCleanupEntry[]>(
    data?.steam_scan.entries ?? [],
  );

  let cacheItems = $derived<SystemCacheItem[]>(
    data?.steam_scan.cache_items ?? [],
  );

  let orphanedEntries = $derived.by(() =>
    steamEntries.filter(
      (e) => e.is_orphaned_compatdata && !e.installed && !e.protected_runtime,
    ),
  );

  let totalGamesBytes = $derived.by(() => {
    if (typeof data?.steam_scan.total_games_bytes === "number") {
      return data.steam_scan.total_games_bytes;
    }
    return installedGames.reduce((acc, g) => acc + g.game_bytes, 0);
  });

  let totalShaderBytes = $derived(
    data?.steam_scan.total_shadercache_bytes ?? 0,
  );

  let orphanBytes = $derived(
    data?.steam_scan.orphaned_compatdata_bytes ?? 0,
  );

  let orphanCount = $derived(
    data?.steam_scan.orphaned_compatdata_count ?? orphanedEntries.length,
  );

  let activeCompatBytes = $derived.by(() =>
    Math.max(0, (data?.steam_scan.total_compatdata_bytes ?? 0) - orphanBytes),
  );

  let totalUserCacheBytes = $derived(
    data?.steam_scan.total_user_cache_bytes ?? 0,
  );

  let totalReclaimableBytes = $derived(orphanBytes + totalUserCacheBytes);
  let recommendedCount = $derived(orphanedEntries.length + cacheItems.length);

  function belongsToMount(
    targetPath: string,
    isRemovableLib: boolean,
    mount: MountUsage,
    removableMountCount: number,
  ): boolean {
    const mp = mount.mount_point;
    if (mp && mp !== "/" && (targetPath === mp || targetPath.startsWith(`${mp}/`))) {
      return true;
    }
    if (mount.kind === "home" && !isRemovableLib) {
      return true;
    }
    if (
      (mount.kind === "microsd" || mount.kind === "external") &&
      isRemovableLib &&
      removableMountCount === 1
    ) {
      return true;
    }
    return false;
  }

  function friendlyMountName(mount: MountUsage): string {
    if (mount.kind === "home") return "内置 SSD 主空间";
    if (mount.kind === "microsd") return "microSD 扩展卡";
    if (mount.kind === "external") return "外置存储盘";
    if (mount.kind === "root") return "SteamOS 系统分区";
    return mount.label || mount.mount_point;
  }

  function friendlyMediaLabel(mediaKind: string): string {
    switch (mediaKind.toLowerCase()) {
      case "nvme":
        return "NVMe SSD";
      case "microsd":
        return "microSD 卡";
      case "ssd":
        return "SATA SSD";
      case "usb":
        return "USB 外置盘";
      case "hdd":
        return "机械硬盘";
      default:
        return mediaKind.toUpperCase() || "存储设备";
    }
  }

  function usageColorClass(pct: number): string {
    if (pct >= 92) return "text-danger";
    if (pct >= 80) return "text-warn";
    return "text-ink";
  }

  function usageBarColor(pct: number): string {
    if (pct >= 92) return "var(--status-danger)";
    if (pct >= 80) return "var(--status-warn)";
    return "var(--accent-main)";
  }

  let driveBreakdowns = $derived.by((): DriveBreakdown[] => {
    const allMounts = data?.mounts ?? [];
    const primary = allMounts.filter(
      (m) => m.kind === "home" || m.kind === "microsd" || m.kind === "external",
    );
    const selected =
      primary.length > 0
        ? primary
        : allMounts.filter((m) => m.kind === "root").slice(0, 1);

    const removableCount = selected.filter(
      (m) => m.kind === "microsd" || m.kind === "external",
    ).length;

    const homeMountIdx = selected.findIndex((m) => m.kind === "home");
    const cacheOwnerIdx = homeMountIdx >= 0 ? homeMountIdx : 0;

    return selected.map((mount, idx) => {
      const isRemovable =
        mount.kind === "microsd" || mount.kind === "external";

      let gamesBytes = 0;
      for (const g of installedGames) {
        if (belongsToMount(g.library_path, g.is_removable_lib, mount, removableCount)) {
          gamesBytes += g.game_bytes;
        }
      }

      let shaderBytes = 0;
      let activeCompat = 0;
      let orphanCompat = 0;
      for (const e of steamEntries) {
        if (belongsToMount(e.library_path, e.is_removable_lib, mount, removableCount)) {
          shaderBytes += e.shadercache_bytes;
          if (e.is_orphaned_compatdata) {
            orphanCompat += e.compatdata_bytes;
          } else {
            activeCompat += e.compatdata_bytes;
          }
        }
      }

      const cacheOnDrive = idx === cacheOwnerIdx ? totalUserCacheBytes : 0;
      const reclaimableBytes = orphanCompat + cacheOnDrive;

      const used = Math.max(1, mount.used_bytes);
      const knownTotal = gamesBytes + shaderBytes + activeCompat + reclaimableBytes;
      const scale = knownTotal > used ? used / knownTotal : 1;
      const otherUsedBytes = Math.max(0, mount.used_bytes - knownTotal);

      return {
        mount,
        displayName: friendlyMountName(mount),
        isRemovable,
        gamesBytes,
        shaderBytes,
        activeCompatBytes: activeCompat,
        reclaimableBytes,
        otherUsedBytes,
        freeBytes: Math.max(0, mount.available_bytes),
        gamesPctOfUsed: ((gamesBytes * scale) / used) * 100,
        shaderPctOfUsed: ((shaderBytes * scale) / used) * 100,
        activeCompatPctOfUsed: ((activeCompat * scale) / used) * 100,
        reclaimablePctOfUsed: ((reclaimableBytes * scale) / used) * 100,
      };
    });
  });

  // Lookup largest shadercache SteamCleanupEntry per appid for 1-click shader cleaning on game ranking
  let shaderEntryByAppId = $derived.by(() => {
    const map = new Map<number, SteamCleanupEntry>();
    for (const e of steamEntries) {
      if (!e.shadercache_path || e.shadercache_bytes <= 0 || e.protected_runtime) {
        continue;
      }
      const prev = map.get(e.appid);
      if (!prev || e.shadercache_bytes > prev.shadercache_bytes) {
        map.set(e.appid, e);
      }
    }
    return map;
  });

  let filteredGames = $derived.by(() => {
    const q = gameSearch.trim().toLowerCase();
    return installedGames.filter((g) => {
      if (gameDriveFilter === "ssd" && g.is_removable_lib) return false;
      if (gameDriveFilter === "microsd" && !g.is_removable_lib) return false;
      if (q) {
        return (
          g.game_name.toLowerCase().includes(q) || String(g.appid).includes(q)
        );
      }
      return true;
    });
  });

  let maxGameTotalBytes = $derived.by(() =>
    Math.max(1, ...filteredGames.map((g) => g.total_bytes)),
  );

  let filteredSteamEntries = $derived.by(() => {
    const q = steamSearch.trim().toLowerCase();
    return steamEntries.filter((e) => {
      if (steamFilter === "orphan" && !e.is_orphaned_compatdata) return false;
      if (steamFilter === "installed" && (!e.installed || e.protected_runtime)) {
        return false;
      }
      if (steamFilter === "protected" && !e.protected_runtime) return false;
      if (q) {
        return (
          e.game_name.toLowerCase().includes(q) || String(e.appid).includes(q)
        );
      }
      return true;
    });
  });

  // ==================== Cleanup Actions & Confirmation Modals ====================

  function requestBatchCleanOrphans() {
    if (orphanedEntries.length === 0) return;

    confirmModal = {
      title: `一键清理全部 ${orphanedEntries.length} 个孤立 Proton 前缀`,
      description:
        "以下均为已卸载游戏的遗留 Proton 容器目录，将逐项通过白名单与防符号链接校验后安全删除，并写入操作审计日志。",
      warning:
        "已安装的游戏及受保护的 Proton / Steam Linux Runtime 运行时绝不会被触碰。",
      bytes: orphanBytes,
      confirmLabel: `确认清理全部 (${formatBytes(orphanBytes)})`,
      tone: "amber",
      items: orphanedEntries.map((e) => ({
        name: e.game_name,
        badge: e.is_removable_lib ? "microSD" : "内置 SSD",
        bytes: e.compatdata_bytes,
        tooltip: e.compatdata_path ?? e.library_path,
      })),
      run: async () => {
        busyKey = "batch:orphans";
        try {
          const res = await cleanAllOrphanedSteam();
          if (res.failed_count > 0) {
            toast.warn(
              `已清理 ${res.cleaned_count} 项（释放 ${formatBytes(res.total_freed_bytes)}），另有 ${res.failed_count} 项跳过或失败`,
            );
          } else if (res.cleaned_count > 0) {
            toast.ok(
              `已一键清理 ${res.cleaned_count} 个孤立 Proton 前缀，释放 ${formatBytes(res.total_freed_bytes)}`,
            );
          } else {
            toast.info("当前没有需要清理的孤立 Proton 前缀");
          }
          await runScan();
        } catch (e) {
          toast.error(`批量清理孤立前缀失败：${String(e)}`);
        } finally {
          busyKey = null;
        }
      },
    };
  }

  function requestBatchCleanCaches() {
    if (cacheItems.length === 0) return;

    confirmModal = {
      title: `一键清空全部 ${cacheItems.length} 项系统与 Flatpak 缓存`,
      description:
        "仅清空目录内的临时缓存文件并保留目录本身，所有个人配置、登录态与游戏存档均不受影响。",
      bytes: totalUserCacheBytes,
      confirmLabel: `确认清空缓存 (${formatBytes(totalUserCacheBytes)})`,
      tone: "accent",
      items: cacheItems.map((item) => ({
        name: item.label,
        badge: item.category === "flatpak_cache" ? "Flatpak" : "系统缓存",
        bytes: item.size_bytes,
        tooltip: item.path,
      })),
      run: async () => {
        busyKey = "batch:caches";
        try {
          const res = await cleanAllUserCaches();
          if (res.failed_count > 0) {
            toast.warn(
              `已清空 ${res.cleaned_count} 项缓存（释放 ${formatBytes(res.total_freed_bytes)}），${res.failed_count} 项失败`,
            );
          } else if (res.cleaned_count > 0) {
            toast.ok(
              `已一键清空 ${res.cleaned_count} 项缓存，释放 ${formatBytes(res.total_freed_bytes)}`,
            );
          } else {
            toast.info("当前白名单缓存目录均已干净");
          }
          await runScan();
        } catch (e) {
          toast.error(`批量清空缓存失败：${String(e)}`);
        } finally {
          busyKey = null;
        }
      },
    };
  }

  function requestCleanSteam(
    entry: SteamCleanupEntry,
    kind: "shadercache" | "compatdata",
  ) {
    if (entry.protected_runtime) return;
    const path =
      kind === "shadercache" ? entry.shadercache_path : entry.compatdata_path;
    const bytes =
      kind === "shadercache" ? entry.shadercache_bytes : entry.compatdata_bytes;
    if (!path) return;

    const isInstalledCompat = kind === "compatdata" && entry.installed;
    const kindLabel =
      kind === "shadercache" ? "着色器缓存" : "Proton 前缀容器";

    confirmModal = {
      title: `清理「${entry.game_name}」的${kindLabel}`,
      description:
        kind === "shadercache"
          ? "清理着色器缓存不会影响任何游戏存档，下次启动游戏时 Steam 会自动按需重建。"
          : isInstalledCompat
            ? "该目录存放此游戏的虚拟 Windows C 盘环境与部分本地配置。"
            : "该游戏已卸载，此孤立 Proton 前缀残留可安全删除以回收存储空间。",
      warning: isInstalledCompat
        ? "高风险提示：该游戏仍处于已安装状态，清理 Proton 前缀可能删除未开启 Steam 云同步的本地存档！"
        : undefined,
      bytes,
      confirmLabel: isInstalledCompat ? "仍要清理前缀" : "确认安全清理",
      tone: isInstalledCompat
        ? "danger"
        : kind === "compatdata"
          ? "amber"
          : "accent",
      items: [
        {
          name: `${entry.game_name} (#${entry.appid})`,
          badge: entry.is_removable_lib ? "microSD" : "内置 SSD",
          bytes,
          tooltip: path,
        },
      ],
      run: async () => {
        busyKey = `${entry.appid}:${kind}`;
        try {
          const res = await cleanSteamEntry(path, kind, entry.game_name);
          toast.ok(
            `已清理 ${entry.game_name} 的${kindLabel}，释放 ${formatBytes(res.freed_bytes)}`,
          );
          await runScan();
        } catch (e) {
          toast.error(`清理被拒绝或失败：${String(e)}`);
        } finally {
          busyKey = null;
        }
      },
    };
  }

  function requestCleanCache(item: SystemCacheItem) {
    confirmModal = {
      title: `清空「${item.label}」`,
      description: item.description,
      bytes: item.size_bytes,
      confirmLabel: "确认清空",
      tone: "accent",
      items: [
        {
          name: item.label,
          badge: item.category === "flatpak_cache" ? "Flatpak" : "系统缓存",
          bytes: item.size_bytes,
          tooltip: item.path,
        },
      ],
      run: async () => {
        busyKey = item.id;
        try {
          const res = await cleanUserCacheEntry(item.path, item.label);
          toast.ok(`已清空 ${item.label}，释放 ${formatBytes(res.freed_bytes)}`);
          await runScan();
        } catch (e) {
          toast.error(`清理失败：${String(e)}`);
        } finally {
          busyKey = null;
        }
      },
    };
  }

  async function handleRevealPath(path: string) {
    try {
      const msg = await revealInFileManager(path);
      toast.ok(msg);
    } catch (e) {
      toast.error(`无法在文件管理器中打开：${String(e)}`);
    }
  }

  async function executeConfirm() {
    if (!confirmModal || executingConfirm) return;
    const fn = confirmModal.run;
    executingConfirm = true;
    try {
      await fn();
      confirmModal = null;
    } finally {
      executingConfirm = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4">
  <!-- Header -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-lg font-semibold tracking-tight text-ink">存储感知与空间管家</h1>
      <p class="text-xs text-ink-muted">
        直观掌握内置 SSD 与 microSD 空间去向，一键清理孤立 Proton 前缀与系统缓存
      </p>
    </div>
    <div class="flex items-center gap-2">
      {#if !loading && totalReclaimableBytes > 0}
        <span
          class="inline-flex items-center gap-1.5 rounded-xl border border-amber-500/30 bg-amber-500/12 px-2.5 py-1.5 text-[11px] font-medium text-warn tabular-nums"
        >
          <Sparkles class="h-3.5 w-3.5" />
          可安全回收 {formatBytes(totalReclaimableBytes)}
        </span>
      {:else if !loading}
        <span
          class="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-2.5 py-1.5 text-[11px] font-medium text-ok"
        >
          <ShieldCheck class="h-3.5 w-3.5" />
          空间健康
        </span>
      {/if}
      <button
        type="button"
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
        onclick={runScan}
        disabled={loading || busyKey !== null}
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        重新扫描
      </button>
    </div>
  </div>

  <!-- Top Storage Sense Visual Overview Card -->
  <section class="ld-glass-card p-4 space-y-4">
    <!-- Section Title + Quick Totals -->
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <div
          class="flex h-7 w-7 items-center justify-center rounded-xl bg-accent-soft text-accent"
        >
          <HardDrive class="h-4 w-4" />
        </div>
        <div>
          <h2 class="text-sm font-semibold text-ink">存储感知 · 空间分布</h2>
          <p class="text-[11px] text-ink-muted">
            已识别 {data?.steam_scan.libraries.length ?? 0} 个 Steam 游戏库 · {installedGames.length} 款已安装游戏
          </p>
        </div>
      </div>

      <!-- Unified Color Legend -->
      <div class="flex flex-wrap items-center gap-x-3.5 gap-y-1 text-[11px] text-ink-muted">
        <span class="inline-flex items-center gap-1.5">
          <span class="h-2.5 w-2.5 rounded-full bg-blue-500"></span>
          游戏本体
          <strong class="font-medium text-ink tabular-nums">{formatBytes(totalGamesBytes)}</strong>
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="h-2.5 w-2.5 rounded-full bg-cyan-500"></span>
          着色器缓存
          <strong class="font-medium text-ink tabular-nums">{formatBytes(totalShaderBytes)}</strong>
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="h-2.5 w-2.5 rounded-full bg-purple-500"></span>
          Proton 前缀
          <strong class="font-medium text-ink tabular-nums">{formatBytes(activeCompatBytes)}</strong>
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="h-2.5 w-2.5 rounded-full bg-amber-500"></span>
          可安全回收孤立残留 & 缓存
          <strong class="font-medium text-warn tabular-nums">{formatBytes(totalReclaimableBytes)}</strong>
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="h-2.5 w-2.5 rounded-full bg-slate-500/75"></span>
          其他已用
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span
            class="h-2.5 w-2.5 rounded-full border border-border-strong"
            style="background: var(--bg-track);"
          ></span>
          剩余空间
        </span>
      </div>
    </div>

    <!-- Per-Drive Stacked Proportional Bars -->
    {#if loading && !data}
      <div class="ld-sub-tile p-5 text-center text-xs text-ink-muted">
        正在分析内置 SSD 与 microSD 分区占用...
      </div>
    {:else if driveBreakdowns.length > 0}
      <div class="space-y-3">
        {#each driveBreakdowns as drive (drive.mount.mount_point)}
          <div class="ld-sub-tile px-3.5 py-3 space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                {#if drive.isRemovable}
                  <MemoryStick class="h-4 w-4 text-emerald-500 shrink-0" />
                {:else}
                  <HardDrive class="h-4 w-4 text-accent shrink-0" />
                {/if}
                <span class="text-xs font-semibold text-ink truncate">
                  {drive.displayName}
                </span>
                <span
                  class="rounded-md bg-panel-alt px-1.5 py-0.5 text-[10px] font-medium text-ink-subtle"
                  title={`${drive.mount.device} → ${drive.mount.mount_point} (${drive.mount.fs_type})`}
                >
                  {drive.isRemovable ? "microSD" : "内置 SSD"}
                </span>
              </div>

              <div class="flex items-center gap-3 text-[11px] tabular-nums">
                <span class="text-ink-muted">
                  已用 <strong class="text-ink">{formatBytes(drive.mount.used_bytes)}</strong> / {formatBytes(drive.mount.total_bytes)}
                </span>
                <span class="text-ok font-medium">
                  剩余 {formatBytes(drive.freeBytes)}
                </span>
                <span class="font-mono font-semibold {usageColorClass(drive.mount.usage_pct)}">
                  {drive.mount.usage_pct.toFixed(1)}%
                </span>
              </div>
            </div>

            <!-- Segmented Proportional Capacity Bar -->
            <div
              class="h-3.5 w-full overflow-hidden rounded-full"
              style="background: var(--bg-track);"
              title={`剩余空间：${formatBytes(drive.freeBytes)}`}
            >
              <div
                class="flex h-full items-stretch gap-px overflow-hidden rounded-full transition-all duration-300"
                style="width: {clampPct(drive.mount.usage_pct)}%;"
              >
                {#if drive.gamesBytes > 0}
                  <div
                    class="h-full bg-blue-500 min-w-[4px] transition-all duration-300"
                    style="width: {drive.gamesPctOfUsed}%;"
                    title={`游戏本体：${formatBytes(drive.gamesBytes)}`}
                  ></div>
                {/if}
                {#if drive.shaderBytes > 0}
                  <div
                    class="h-full bg-cyan-500 min-w-[4px] transition-all duration-300"
                    style="width: {drive.shaderPctOfUsed}%;"
                    title={`着色器缓存：${formatBytes(drive.shaderBytes)}`}
                  ></div>
                {/if}
                {#if drive.activeCompatBytes > 0}
                  <div
                    class="h-full bg-purple-500 min-w-[4px] transition-all duration-300"
                    style="width: {drive.activeCompatPctOfUsed}%;"
                    title={`Proton 前缀：${formatBytes(drive.activeCompatBytes)}`}
                  ></div>
                {/if}
                {#if drive.reclaimableBytes > 0}
                  <div
                    class="h-full bg-amber-500 min-w-[5px] transition-all duration-300"
                    style="width: {drive.reclaimablePctOfUsed}%;"
                    title={`可安全回收孤立残留 & 缓存：${formatBytes(drive.reclaimableBytes)}`}
                  ></div>
                {/if}
                {#if drive.otherUsedBytes > 0}
                  <div
                    class="h-full flex-1 min-w-0 bg-slate-500/70 transition-all duration-300"
                    title={`其他已用（系统/应用/个人文件）：${formatBytes(drive.otherUsedBytes)}`}
                  ></div>
                {/if}
              </div>
            </div>

            <!-- Per-drive Micro Breakdown -->
            <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-ink-muted tabular-nums">
              {#if drive.gamesBytes > 0}
                <span>本体 <strong class="text-ink">{formatBytes(drive.gamesBytes)}</strong></span>
              {/if}
              {#if drive.shaderBytes > 0}
                <span>着色器 <strong class="text-ink">{formatBytes(drive.shaderBytes)}</strong></span>
              {/if}
              {#if drive.activeCompatBytes > 0}
                <span>Proton 前缀 <strong class="text-ink">{formatBytes(drive.activeCompatBytes)}</strong></span>
              {/if}
              {#if drive.reclaimableBytes > 0}
                <span class="text-warn font-medium">
                  可安全回收 {formatBytes(drive.reclaimableBytes)}
                </span>
              {/if}
              <span>其他已用 {formatBytes(drive.otherUsedBytes)}</span>
            </div>
          </div>
        {/each}
      </div>
    {/if}

    <!-- Prominent One-Click Smart Action Cards -->
    <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
      <!-- Action Card 1: Batch Clean All Orphaned Proton Prefixes -->
      <div
        class="ld-sub-tile flex flex-col justify-between gap-3 p-3.5 transition-colors {orphanCount > 0 ? 'border-amber-500/35' : ''}"
      >
        <div class="flex items-start justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0">
            <div
              class="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-xl {orphanCount > 0 ? 'bg-amber-500/15 text-warn' : 'bg-emerald-500/12 text-ok'}"
            >
              {#if orphanCount > 0}
                <AlertTriangle class="h-4 w-4" />
              {:else}
                <CheckCircle2 class="h-4 w-4" />
              {/if}
            </div>
            <div class="min-w-0">
              <div class="text-xs font-semibold text-ink">一键清理全部孤立 Proton 前缀</div>
              <p class="mt-0.5 text-[11px] text-ink-muted leading-snug">
                自动识别已卸载游戏的 compatdata 遗留容器，严格保护已安装游戏与 Proton 运行时
              </p>
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2 pt-0.5">
          <div class="flex items-baseline gap-2 tabular-nums">
            <span class="text-lg font-semibold {orphanCount > 0 ? 'text-warn' : 'text-ink-subtle'}">
              {formatBytes(orphanBytes)}
            </span>
            <span class="text-[11px] text-ink-muted">
              {orphanCount > 0 ? `${orphanCount} 个孤立残留` : "无孤立残留"}
            </span>
          </div>

          {#if orphanCount > 0}
            <button
              type="button"
              disabled={busyKey !== null || loading}
              onclick={requestBatchCleanOrphans}
              class="inline-flex items-center gap-1.5 rounded-xl border border-amber-500/40 bg-amber-500/20 px-3 py-1.5 text-xs font-semibold text-warn transition-all hover:bg-amber-500/30 cursor-pointer disabled:opacity-45"
            >
              <Zap class="h-3.5 w-3.5" />
              {busyKey === "batch:orphans" ? "正在清理..." : "一键清理全部"}
            </button>
          {:else}
            <span
              class="inline-flex items-center gap-1 rounded-xl bg-emerald-500/12 px-2.5 py-1 text-[11px] font-medium text-ok"
            >
              <CheckCircle2 class="h-3.5 w-3.5" />
              已干净
            </span>
          {/if}
        </div>
      </div>

      <!-- Action Card 2: Batch Clean All System / Flatpak Caches -->
      <div
        class="ld-sub-tile flex flex-col justify-between gap-3 p-3.5 transition-colors {cacheItems.length > 0 ? 'border-cyan-500/30' : ''}"
      >
        <div class="flex items-start justify-between gap-3">
          <div class="flex items-start gap-2.5 min-w-0">
            <div
              class="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-xl {cacheItems.length > 0 ? 'bg-accent-soft text-accent' : 'bg-emerald-500/12 text-ok'}"
            >
              {#if cacheItems.length > 0}
                <FolderArchive class="h-4 w-4" />
              {:else}
                <CheckCircle2 class="h-4 w-4" />
              {/if}
            </div>
            <div class="min-w-0">
              <div class="text-xs font-semibold text-ink">一键清空全部系统/Flatpak 缓存</div>
              <p class="mt-0.5 text-[11px] text-ink-muted leading-snug">
                仅清空白名单 Mesa 着色器、缩略图与应用临时缓存，绝不触碰个人配置与存档
              </p>
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2 pt-0.5">
          <div class="flex items-baseline gap-2 tabular-nums">
            <span class="text-lg font-semibold {cacheItems.length > 0 ? 'text-ink' : 'text-ink-subtle'}">
              {formatBytes(totalUserCacheBytes)}
            </span>
            <span class="text-[11px] text-ink-muted">
              {cacheItems.length > 0 ? `${cacheItems.length} 项白名单缓存` : "缓存已清空"}
            </span>
          </div>

          {#if cacheItems.length > 0}
            <button
              type="button"
              disabled={busyKey !== null || loading}
              onclick={requestBatchCleanCaches}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
            >
              <Sparkles class="h-3.5 w-3.5" />
              {busyKey === "batch:caches" ? "正在清空..." : "一键清空缓存"}
            </button>
          {:else}
            <span
              class="inline-flex items-center gap-1 rounded-xl bg-emerald-500/12 px-2.5 py-1 text-[11px] font-medium text-ok"
            >
              <CheckCircle2 class="h-3.5 w-3.5" />
              已干净
            </span>
          {/if}
        </div>
      </div>
    </div>
  </section>

  <!-- 4 Clean Tabs Navigation -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="ld-seg inline-flex flex-wrap items-center gap-1">
      <button
        type="button"
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'recommended' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "recommended")}
      >
        <Sparkles class="h-3.5 w-3.5 {recommendedCount > 0 ? 'text-warn' : 'text-ok'}" />
        推荐清理
        {#if recommendedCount > 0}
          <span class="rounded-md bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-warn tabular-nums">
            {recommendedCount}
          </span>
        {/if}
      </button>

      <button
        type="button"
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'games' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "games")}
      >
        <Gamepad2 class="h-3.5 w-3.5 text-blue-500" />
        游戏空间排行
        <span class="text-[10px] text-ink-subtle tabular-nums">({installedGames.length})</span>
      </button>

      <button
        type="button"
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'steam' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "steam")}
      >
        <Package class="h-3.5 w-3.5 text-purple-500" />
        全部 Steam 前缀
        <span class="text-[10px] text-ink-subtle tabular-nums">({steamEntries.length})</span>
      </button>

      <button
        type="button"
        class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-all {subTab === 'disks' ? 'ld-seg-active text-ink' : 'text-ink-muted hover:text-ink'}"
        onclick={() => (subTab = "disks")}
      >
        <Database class="h-3.5 w-3.5 text-accent" />
        硬盘与分区
        <span class="text-[10px] text-ink-subtle tabular-nums">({data?.block_devices.length ?? 0})</span>
      </button>
    </div>

    <!-- Contextual Tab Controls -->
    {#if subTab === "games"}
      <div class="flex flex-wrap items-center gap-2">
        <div class="ld-seg inline-flex items-center gap-1">
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {gameDriveFilter === 'all' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (gameDriveFilter = "all")}
          >
            全部位置
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {gameDriveFilter === 'ssd' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (gameDriveFilter = "ssd")}
          >
            内置 SSD
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {gameDriveFilter === 'microsd' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (gameDriveFilter = "microsd")}
          >
            microSD
          </button>
        </div>

        <div class="relative">
          <Search
            class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle"
          />
          <input
            type="text"
            bind:value={gameSearch}
            placeholder="搜索已安装游戏..."
            class="w-44 rounded-xl border border-border bg-panel-alt pl-8 pr-3 py-1.5 text-xs text-ink outline-none focus:border-accent"
          />
        </div>
      </div>
    {:else if subTab === "steam"}
      <div class="flex flex-wrap items-center gap-2">
        <div class="ld-seg inline-flex items-center gap-1">
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {steamFilter === 'all' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (steamFilter = "all")}
          >
            全部
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {steamFilter === 'orphan' ? 'ld-seg-active text-warn' : 'text-ink-muted'}"
            onclick={() => (steamFilter = "orphan")}
          >
            孤立残留
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {steamFilter === 'installed' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (steamFilter = "installed")}
          >
            已安装
          </button>
          <button
            type="button"
            class="rounded-md px-2.5 py-1 text-[11px] font-medium cursor-pointer {steamFilter === 'protected' ? 'ld-seg-active text-ink' : 'text-ink-muted'}"
            onclick={() => (steamFilter = "protected")}
          >
            受保护
          </button>
        </div>

        <div class="relative">
          <Search
            class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-subtle"
          />
          <input
            type="text"
            bind:value={steamSearch}
            placeholder="搜索游戏名或 AppID..."
            class="w-44 rounded-xl border border-border bg-panel-alt pl-8 pr-3 py-1.5 text-xs text-ink outline-none focus:border-accent"
          />
        </div>
      </div>
    {/if}
  </div>

  <!-- ==================== Tab 1: 推荐清理 (Default) ==================== -->
  {#if subTab === "recommended"}
    {#if loading && !data}
      <div class="ld-glass-card p-8 text-center text-xs text-ink-muted">
        正在扫描可安全回收的孤立前缀与系统缓存...
      </div>
    {:else if orphanedEntries.length === 0 && cacheItems.length === 0}
      <section class="ld-glass-card p-8 text-center space-y-3">
        <div
          class="mx-auto flex h-11 w-11 items-center justify-center rounded-2xl bg-emerald-500/15 text-ok"
        >
          <ShieldCheck class="h-6 w-6" />
        </div>
        <div>
          <h3 class="text-sm font-semibold text-ink">非常干净！暂无建议清理的残留项目</h3>
          <p class="mt-1 text-xs text-ink-muted">
            未检测到已卸载游戏的孤立 Proton 前缀或白名单系统缓存。你可以前往「游戏空间排行」查看各大游戏的空间占比。
          </p>
        </div>
        <button
          type="button"
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          onclick={() => (subTab = "games")}
        >
          <Gamepad2 class="h-3.5 w-3.5 text-blue-500" />
          查看游戏空间排行
        </button>
      </section>
    {:else}
      <div class="space-y-4">
        <!-- Recommended Group A: Orphaned Proton Prefixes -->
        {#if orphanedEntries.length > 0}
          <section class="ld-glass-card p-4 space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <AlertTriangle class="h-4 w-4 text-warn shrink-0" />
                <h2 class="text-sm font-semibold text-ink">
                  已卸载游戏的孤立 Proton 前缀 ({orphanedEntries.length})
                </h2>
                <span class="rounded-md bg-amber-500/15 px-2 py-0.5 text-[11px] font-semibold text-warn tabular-nums">
                  可回收 {formatBytes(orphanBytes)}
                </span>
              </div>
              <button
                type="button"
                disabled={busyKey !== null}
                onclick={requestBatchCleanOrphans}
                class="inline-flex items-center gap-1 rounded-lg border border-amber-500/35 bg-amber-500/15 px-2.5 py-1 text-[11px] font-semibold text-warn hover:bg-amber-500/25 cursor-pointer disabled:opacity-45"
              >
                <Zap class="h-3 w-3" />
                全部清理
              </button>
            </div>

            <div class="grid grid-cols-1 gap-2.5 xl:grid-cols-2">
              {#each orphanedEntries as entry (`orphan:${entry.library_path}:${entry.appid}`)}
                <div
                  class="ld-sub-tile flex items-center justify-between gap-3 px-3.5 py-3 hover:border-amber-500/35 transition-colors"
                  title={entry.compatdata_path ?? entry.library_path}
                >
                  <div class="min-w-0 flex-1 space-y-1">
                    <div class="flex flex-wrap items-center gap-1.5">
                      <Gamepad2 class="h-3.5 w-3.5 text-warn shrink-0" />
                      <span class="text-xs font-semibold text-ink truncate">
                        {entry.game_name}
                      </span>
                      <span
                        class="rounded-md bg-panel-alt px-1.5 py-0.5 text-[10px] font-medium text-ink-subtle"
                        title={entry.library_path}
                      >
                        {entry.is_removable_lib ? "microSD" : "内置 SSD"}
                      </span>
                    </div>
                    <div class="flex flex-wrap items-center gap-2.5 text-[11px] text-ink-muted tabular-nums">
                      <span class="rounded bg-amber-500/12 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                        已卸载 · 安全可删
                      </span>
                      <span>
                        前缀 <strong class="text-ink">{formatBytes(entry.compatdata_bytes)}</strong>
                      </span>
                      {#if entry.shadercache_bytes > 0}
                        <span>
                          着色器 <strong class="text-ink">{formatBytes(entry.shadercache_bytes)}</strong>
                        </span>
                      {/if}
                    </div>
                  </div>

                  <div class="flex items-center gap-1.5 shrink-0">
                    {#if entry.shadercache_path && entry.shadercache_bytes > 0}
                      <button
                        type="button"
                        disabled={busyKey !== null}
                        onclick={() => requestCleanSteam(entry, "shadercache")}
                        title={`清理着色器缓存：${entry.shadercache_path}`}
                        class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-40"
                      >
                        <Sparkles class="h-3 w-3 text-cyan-500" />
                        清着色器
                      </button>
                    {/if}
                    <button
                      type="button"
                      disabled={busyKey !== null}
                      onclick={() => requestCleanSteam(entry, "compatdata")}
                      class="inline-flex items-center gap-1 rounded-lg border border-amber-500/35 bg-amber-500/18 px-2.5 py-1.5 text-[11px] font-semibold text-warn hover:bg-amber-500/28 cursor-pointer disabled:opacity-40"
                    >
                      <Trash2 class="h-3 w-3" />
                      清理
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </section>
        {/if}

        <!-- Recommended Group B: System & Flatpak Allowlisted Caches -->
        {#if cacheItems.length > 0}
          <section class="ld-glass-card p-4 space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <FolderArchive class="h-4 w-4 text-accent shrink-0" />
                <h2 class="text-sm font-semibold text-ink">
                  系统与 Flatpak 可安全回收缓存 ({cacheItems.length})
                </h2>
                <span class="rounded-md bg-accent-soft px-2 py-0.5 text-[11px] font-semibold text-accent tabular-nums">
                  可回收 {formatBytes(totalUserCacheBytes)}
                </span>
              </div>
              <button
                type="button"
                disabled={busyKey !== null}
                onclick={requestBatchCleanCaches}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-45"
              >
                <Sparkles class="h-3 w-3 text-accent" />
                全部清空
              </button>
            </div>

            <div class="grid grid-cols-1 gap-2.5 xl:grid-cols-2">
              {#each cacheItems as item (item.id)}
                <div
                  class="ld-sub-tile flex items-center justify-between gap-3 px-3.5 py-3 hover:border-border-strong transition-colors"
                  title={item.path}
                >
                  <div class="min-w-0 flex-1 space-y-1">
                    <div class="flex flex-wrap items-center gap-1.5">
                      <span class="text-xs font-semibold text-ink truncate">{item.label}</span>
                      {#if item.category === "flatpak_cache"}
                        <span class="inline-flex items-center gap-1 rounded-md bg-purple-500/15 px-1.5 py-0.5 text-[10px] font-medium text-ink">
                          <span class="h-1.5 w-1.5 rounded-full bg-purple-500"></span>
                          Flatpak 应用
                        </span>
                      {:else}
                        <span class="rounded-md bg-accent-soft px-1.5 py-0.5 text-[10px] font-medium text-accent">
                          系统缓存
                        </span>
                      {/if}
                    </div>
                    <p class="text-[11px] text-ink-muted line-clamp-1">{item.description}</p>
                  </div>

                  <div class="flex items-center gap-2.5 shrink-0">
                    <span class="font-mono text-xs font-semibold tabular-nums text-ink">
                      {formatBytes(item.size_bytes)}
                    </span>
                    <button
                      type="button"
                      disabled={busyKey !== null}
                      onclick={() => requestCleanCache(item)}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium hover:text-danger cursor-pointer disabled:opacity-40"
                    >
                      <Trash2 class="h-3 w-3" />
                      清空
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </section>
        {/if}
      </div>
    {/if}
  {/if}

  <!-- ==================== Tab 2: 游戏空间排行 ==================== -->
  {#if subTab === "games"}
    <section class="ld-glass-card overflow-hidden">
      {#if loading && !data}
        <div class="p-8 text-center text-xs text-ink-muted">正在统计已安装游戏体积排行...</div>
      {:else if filteredGames.length === 0}
        <div class="p-8 text-center text-xs text-ink-subtle">
          {installedGames.length === 0
            ? "未在已发现的 Steam 游戏库中检测到已安装游戏。"
            : "当前位置或关键词下没有匹配的已安装游戏。"}
        </div>
      {:else}
        <div class="divide-y divide-border">
          {#each filteredGames as game, idx (`game:${game.library_path}:${game.appid}`)}
            {@const total = Math.max(1, game.total_bytes)}
            {@const barScalePct = Math.max(4, (game.total_bytes / maxGameTotalBytes) * 100)}
            {@const bodyPct = (game.game_bytes / total) * 100}
            {@const shaderPct = (game.shadercache_bytes / total) * 100}
            {@const compatPct = (game.compatdata_bytes / total) * 100}
            {@const shaderEntry = shaderEntryByAppId.get(game.appid)}

            <div class="px-4 py-3 hover:bg-panel-alt/55 transition-colors space-y-2">
              <div class="flex flex-wrap items-center justify-between gap-2.5">
                <div class="flex items-center gap-2 min-w-0 flex-1">
                  <span
                    class="inline-flex h-5 min-w-[24px] items-center justify-center rounded-md px-1 font-mono text-[10px] font-semibold tabular-nums shrink-0 {idx < 3 ? 'bg-accent-soft text-accent' : 'bg-panel-alt text-ink-subtle'}"
                  >
                    #{idx + 1}
                  </span>
                  <span
                    class="text-xs font-semibold text-ink truncate"
                    title={game.install_dir_path ?? game.library_path}
                  >
                    {game.game_name}
                  </span>
                  <span class="font-mono text-[10px] text-ink-subtle shrink-0">
                    #{game.appid}
                  </span>
                  <span
                    class="rounded-md px-1.5 py-0.5 text-[10px] font-medium shrink-0 {game.is_removable_lib ? 'bg-emerald-500/15 text-ok' : 'bg-blue-500/15 text-accent'}"
                    title={game.library_path}
                  >
                    {game.is_removable_lib ? "microSD" : "内置 SSD"}
                  </span>
                </div>

                <div class="flex items-center gap-2 shrink-0">
                  <span class="font-mono text-xs font-semibold tabular-nums text-ink">
                    {formatBytes(game.total_bytes)}
                  </span>

                  {#if shaderEntry}
                    <button
                      type="button"
                      disabled={busyKey !== null}
                      onclick={() => requestCleanSteam(shaderEntry, "shadercache")}
                      title={`清理着色器缓存 (${formatBytes(shaderEntry.shadercache_bytes)}) · ${shaderEntry.shadercache_path}`}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-40"
                    >
                      <Sparkles class="h-3 w-3 text-cyan-500" />
                      清着色器
                    </button>
                  {/if}

                  {#if game.install_dir_path}
                    <button
                      type="button"
                      onclick={() => game.install_dir_path && handleRevealPath(game.install_dir_path)}
                      title={`在文件管理器中定位：${game.install_dir_path}`}
                      aria-label={`打开 ${game.game_name} 安装目录`}
                      class="ld-btn-ghost inline-flex items-center justify-center rounded-lg p-1.5 text-ink-muted hover:text-ink cursor-pointer"
                    >
                      <FolderOpen class="h-3.5 w-3.5" />
                    </button>
                  {/if}
                </div>
              </div>

              <!-- Proportional Stacked Bar per Game -->
              <div
                class="h-2 w-full overflow-hidden rounded-full"
                style="background: var(--bg-track);"
              >
                <div
                  class="flex h-full items-stretch gap-px overflow-hidden rounded-full transition-all duration-300"
                  style="width: {clampPct(barScalePct)}%;"
                >
                  {#if game.game_bytes > 0}
                    <div
                      class="h-full bg-blue-500"
                      style="width: {bodyPct}%;"
                      title={`游戏本体：${formatBytes(game.game_bytes)}`}
                    ></div>
                  {/if}
                  {#if game.shadercache_bytes > 0}
                    <div
                      class="h-full bg-cyan-500 min-w-[3px]"
                      style="width: {shaderPct}%;"
                      title={`着色器缓存：${formatBytes(game.shadercache_bytes)}`}
                    ></div>
                  {/if}
                  {#if game.compatdata_bytes > 0}
                    <div
                      class="h-full bg-purple-500 min-w-[3px]"
                      style="width: {compatPct}%;"
                      title={`Proton 前缀：${formatBytes(game.compatdata_bytes)}`}
                    ></div>
                  {/if}
                </div>
              </div>

              <!-- Per-game Breakdown Meta -->
              <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-ink-muted tabular-nums">
                <span class="inline-flex items-center gap-1.5">
                  <span class="h-2 w-2 rounded-full bg-blue-500"></span>
                  本体 <strong class="text-ink">{formatBytes(game.game_bytes)}</strong>
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <span class="h-2 w-2 rounded-full bg-cyan-500"></span>
                  着色器 <strong class="text-ink">{formatBytes(game.shadercache_bytes)}</strong>
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <span class="h-2 w-2 rounded-full bg-purple-500"></span>
                  Proton 前缀 <strong class="text-ink">{formatBytes(game.compatdata_bytes)}</strong>
                </span>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <!-- ==================== Tab 3: 全部 Steam 前缀 ==================== -->
  {#if subTab === "steam"}
    <section class="ld-glass-card overflow-hidden">
      {#if loading && !data}
        <div class="p-8 text-center text-xs text-ink-muted">正在读取 Steam 着色器与 Proton 前缀列表...</div>
      {:else if filteredSteamEntries.length === 0}
        <div class="p-8 text-center text-xs text-ink-subtle">
          当前筛选条件下无 Steam 着色器或 Proton 前缀记录。
        </div>
      {:else}
        <!-- Table Header -->
        <div
          class="hidden md:grid md:grid-cols-[minmax(0,1fr)_92px_96px_88px_180px] items-center gap-3 border-b border-border bg-panel-alt/60 px-4 py-2 text-[11px] font-medium text-ink-muted"
        >
          <span>游戏 / Steam 组件</span>
          <span class="text-right">着色器</span>
          <span class="text-right">Proton 前缀</span>
          <span class="text-right">合计</span>
          <span class="text-right">快捷操作</span>
        </div>

        <div class="divide-y divide-border">
          {#each filteredSteamEntries as entry (`all:${entry.library_path}:${entry.appid}`)}
            <div
              class="grid grid-cols-1 md:grid-cols-[minmax(0,1fr)_92px_96px_88px_180px] items-center gap-2.5 md:gap-3 px-4 py-2.5 hover:bg-panel-alt/55 transition-colors"
              title={entry.compatdata_path ?? entry.shadercache_path ?? entry.library_path}
            >
              <!-- Name & Badges -->
              <div class="min-w-0">
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if entry.protected_runtime}
                    <Lock class="h-3.5 w-3.5 shrink-0 text-ink-subtle" />
                  {:else}
                    <Gamepad2
                      class="h-3.5 w-3.5 shrink-0 {entry.is_orphaned_compatdata ? 'text-warn' : 'text-accent'}"
                    />
                  {/if}
                  <span class="text-xs font-semibold text-ink truncate">
                    {entry.game_name}
                  </span>
                  <span class="font-mono text-[10px] text-ink-subtle">#{entry.appid}</span>

                  {#if entry.is_orphaned_compatdata}
                    <span class="rounded-md bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-warn">
                      孤立残留
                    </span>
                  {:else if entry.protected_runtime}
                    <span
                      class="inline-flex items-center gap-1 rounded-md bg-panel-alt px-1.5 py-0.5 text-[10px] font-medium text-ink-muted"
                      title="受保护的 Proton / Steam Linux Runtime 组件，已锁定防止误删"
                    >
                      <Lock class="h-2.5 w-2.5" />
                      运行时锁定
                    </span>
                  {:else if entry.installed}
                    <span class="rounded-md bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                      已安装
                    </span>
                  {/if}

                  <span
                    class="rounded-md bg-panel-alt px-1.5 py-0.5 text-[10px] font-medium text-ink-subtle"
                    title={entry.library_path}
                  >
                    {entry.is_removable_lib ? "microSD" : "内置 SSD"}
                  </span>
                </div>
              </div>

              <!-- Shader Size -->
              <div
                class="flex items-center justify-between md:justify-end text-[11px] font-mono tabular-nums"
                title={entry.shadercache_path ?? "无着色器缓存"}
              >
                <span class="text-ink-muted md:hidden">着色器</span>
                <span class={entry.shadercache_bytes > 0 ? "text-ink" : "text-ink-subtle"}>
                  {entry.shadercache_bytes > 0 ? formatBytes(entry.shadercache_bytes) : "—"}
                </span>
              </div>

              <!-- Compatdata Size -->
              <div
                class="flex items-center justify-between md:justify-end text-[11px] font-mono tabular-nums"
                title={entry.compatdata_path ?? "无 Proton 前缀"}
              >
                <span class="text-ink-muted md:hidden">Proton 前缀</span>
                <span
                  class={entry.is_orphaned_compatdata
                    ? "font-semibold text-warn"
                    : entry.compatdata_bytes > 0
                      ? "text-ink"
                      : "text-ink-subtle"}
                >
                  {entry.compatdata_bytes > 0 ? formatBytes(entry.compatdata_bytes) : "—"}
                </span>
              </div>

              <!-- Total Size -->
              <div class="flex items-center justify-between md:justify-end text-xs font-mono font-semibold tabular-nums text-ink">
                <span class="text-[11px] font-sans font-normal text-ink-muted md:hidden">合计</span>
                <span>{formatBytes(entry.total_bytes)}</span>
              </div>

              <!-- Actions -->
              <div class="flex items-center justify-end gap-1.5 shrink-0">
                {#if entry.protected_runtime}
                  <span
                    class="inline-flex items-center gap-1 rounded-lg bg-panel-alt px-2.5 py-1 text-[11px] text-ink-subtle"
                    title="系统运行时组件已锁定，不可清理"
                  >
                    <Lock class="h-3 w-3" />
                    已受保护
                  </span>
                {:else}
                  {#if entry.shadercache_path && entry.shadercache_bytes > 0}
                    <button
                      type="button"
                      disabled={busyKey !== null}
                      onclick={() => requestCleanSteam(entry, "shadercache")}
                      title={entry.shadercache_path}
                      class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-40"
                    >
                      <Sparkles class="h-3 w-3 text-cyan-500" />
                      清着色器
                    </button>
                  {/if}
                  {#if entry.compatdata_path && entry.compatdata_bytes > 0}
                    <button
                      type="button"
                      disabled={busyKey !== null}
                      onclick={() => requestCleanSteam(entry, "compatdata")}
                      title={entry.compatdata_path}
                      class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-40 {entry.is_orphaned_compatdata ? 'border border-amber-500/35 bg-amber-500/20 text-warn hover:bg-amber-500/30' : 'ld-btn-ghost text-danger'}"
                    >
                      <Trash2 class="h-3 w-3" />
                      {entry.is_orphaned_compatdata ? "清孤立" : "清前缀"}
                    </button>
                  {/if}
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  <!-- ==================== Tab 4: 硬盘与分区 ==================== -->
  {#if subTab === "disks"}
    <div class="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
      <!-- Physical Hardware Cards -->
      <section class="ld-glass-card p-4 space-y-3">
        <div class="flex items-center justify-between">
          <h2 class="text-sm font-semibold text-ink">物理存储硬件</h2>
          <span class="text-[11px] text-ink-muted tabular-nums">
            共 {data?.block_devices.length ?? 0} 块设备
          </span>
        </div>

        {#if !data || data.block_devices.length === 0}
          <div class="ld-sub-tile p-6 text-center text-xs text-ink-subtle">
            暂无物理块设备信息。
          </div>
        {:else}
          <div class="space-y-2.5">
            {#each data.block_devices as dev (dev.name)}
              <div
                class="ld-sub-tile p-3.5 space-y-2"
                title={`/dev/${dev.name} · 传输接口 ${dev.transport || "unknown"}`}
              >
                <div class="flex items-center justify-between gap-2">
                  <div class="flex items-center gap-2.5 min-w-0">
                    <div
                      class="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl {dev.removable ? 'bg-emerald-500/15 text-ok' : 'bg-accent-soft text-accent'}"
                    >
                      {#if dev.removable || dev.media_kind === "microsd"}
                        <MemoryStick class="h-4 w-4" />
                      {:else}
                        <HardDrive class="h-4 w-4" />
                      {/if}
                    </div>
                    <div class="min-w-0">
                      <div class="text-xs font-semibold text-ink truncate">{dev.model}</div>
                      <div class="mt-0.5 flex flex-wrap items-center gap-1.5">
                        <span class="rounded bg-panel-alt px-1.5 py-0.5 text-[10px] font-medium text-ink-muted">
                          {friendlyMediaLabel(dev.media_kind)}
                        </span>
                        {#if dev.removable}
                          <span class="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-ok">
                            可热插拔
                          </span>
                        {/if}
                        <span class="font-mono text-[10px] text-ink-subtle">
                          /dev/{dev.name}
                        </span>
                      </div>
                    </div>
                  </div>

                  <span class="font-mono text-sm font-semibold tabular-nums text-ink shrink-0">
                    {formatBytes(dev.size_bytes)}
                  </span>
                </div>

                {#if dev.mount_points.length > 0}
                  <div class="flex flex-wrap items-center gap-1.5 pt-0.5 text-[10px] text-ink-muted">
                    <span>挂载分区：</span>
                    {#each dev.mount_points as mp}
                      <span class="rounded-md bg-panel-alt px-1.5 py-0.5 font-mono text-ink-subtle">
                        {mp}
                      </span>
                    {/each}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </section>

      <!-- Mount Capacity Bars -->
      <section class="ld-glass-card p-4 space-y-3">
        <div class="flex items-center justify-between">
          <h2 class="text-sm font-semibold text-ink">分区容量与只读状态</h2>
          <span class="text-[11px] text-ink-muted tabular-nums">
            共 {data?.mounts.length ?? 0} 个挂载点
          </span>
        </div>

        {#if !data || data.mounts.length === 0}
          <div class="ld-sub-tile p-6 text-center text-xs text-ink-subtle">
            暂无已挂载分区信息。
          </div>
        {:else}
          <div class="space-y-2.5">
            {#each data.mounts as m (m.mount_point)}
              <div
                class="ld-sub-tile p-3.5 space-y-2"
                title={`${m.device} → ${m.mount_point} (${m.fs_type})`}
              >
                <div class="flex items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                    <span class="text-xs font-semibold text-ink truncate">
                      {friendlyMountName(m)}
                    </span>
                    <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-[10px] text-ink-subtle">
                      {m.mount_point}
                    </span>
                    <span class="rounded bg-panel-alt px-1.5 py-0.5 font-mono text-[10px] uppercase text-ink-subtle">
                      {m.fs_type}
                    </span>
                    {#if m.read_only}
                      <span
                        class="inline-flex items-center gap-1 rounded-md bg-amber-500/18 px-1.5 py-0.5 text-[10px] font-semibold text-warn"
                        title="SteamOS 不可变系统根分区处于只读保护状态，防止意外修改系统文件"
                      >
                        <Lock class="h-2.5 w-2.5" />
                        只读 RO
                      </span>
                    {/if}
                  </div>

                  <span class="font-mono text-xs font-semibold tabular-nums {usageColorClass(m.usage_pct)}">
                    {m.usage_pct.toFixed(1)}%
                  </span>
                </div>

                <div
                  class="h-2 w-full overflow-hidden rounded-full"
                  style="background: var(--bg-track);"
                >
                  <div
                    class="h-full rounded-full transition-all duration-300"
                    style="width: {clampPct(m.usage_pct)}%; background: {usageBarColor(m.usage_pct)};"
                  ></div>
                </div>

                <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] text-ink-muted tabular-nums">
                  <span>
                    已用 <strong class="text-ink">{formatBytes(m.used_bytes)}</strong> / {formatBytes(m.total_bytes)}
                  </span>
                  <span class="text-ok">剩余 {formatBytes(m.available_bytes)}</span>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </section>
    </div>
  {/if}
</div>

<!-- Safe Cleanup Confirmation Modal (Single & Batch) -->
{#if confirmModal}
  <div
    use:portal
    class="fixed inset-0 z-50 flex items-center justify-center p-4"
    role="dialog"
    aria-modal="true"
    aria-label={confirmModal.title}
  >
    <button
      type="button"
      aria-label="关闭确认弹窗"
      disabled={executingConfirm}
      onclick={() => (confirmModal = null)}
      class="fixed inset-0 bg-black/55 backdrop-blur-sm cursor-default"
    ></button>

    <div class="ld-glass-card relative z-10 w-full max-w-lg p-5 space-y-4">
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0">
          <div
            class="rounded-xl p-2 shrink-0 {confirmModal.tone === 'danger' ? 'bg-red-500/15 text-danger' : confirmModal.tone === 'amber' ? 'bg-amber-500/15 text-warn' : 'bg-accent-soft text-accent'}"
          >
            <ShieldAlert class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <h3 class="text-sm font-semibold text-ink">{confirmModal.title}</h3>
            <p class="mt-1 text-xs text-ink-muted leading-relaxed">
              {confirmModal.description}
            </p>
          </div>
        </div>
        <button
          type="button"
          disabled={executingConfirm}
          onclick={() => (confirmModal = null)}
          aria-label="关闭"
          class="rounded-lg p-1 text-ink-subtle hover:bg-panel-alt hover:text-ink cursor-pointer disabled:opacity-40"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      {#if confirmModal.warning}
        <div
          class="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-[11px] text-warn flex items-start gap-2"
        >
          <AlertTriangle class="h-3.5 w-3.5 mt-0.5 shrink-0" />
          <span>{confirmModal.warning}</span>
        </div>
      {/if}

      {#if confirmModal.items && confirmModal.items.length > 0}
        <div class="ld-sub-tile max-h-52 overflow-y-auto divide-y divide-border">
          {#each confirmModal.items as item, idx (`confirm-item-${idx}`)}
            <div
              class="flex items-center justify-between gap-2.5 px-3 py-2 text-xs"
              title={item.tooltip ?? item.name}
            >
              <div class="flex items-center gap-2 min-w-0">
                <span class="font-medium text-ink truncate">{item.name}</span>
                {#if item.badge}
                  <span class="rounded bg-panel-alt px-1.5 py-0.5 text-[10px] text-ink-subtle shrink-0">
                    {item.badge}
                  </span>
                {/if}
              </div>
              <span class="font-mono text-[11px] font-semibold tabular-nums text-ink shrink-0">
                {formatBytes(item.bytes)}
              </span>
            </div>
          {/each}
        </div>
      {/if}

      <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div class="inline-flex items-center gap-1.5 rounded-xl bg-panel-alt px-3 py-1.5 text-xs text-ink tabular-nums">
          <span class="text-ink-muted">预计释放：</span>
          <strong class="font-mono font-semibold text-ink">{formatBytes(confirmModal.bytes)}</strong>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            disabled={executingConfirm}
            class="ld-btn-ghost rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-45"
            onclick={() => (confirmModal = null)}
          >
            取消
          </button>
          <button
            type="button"
            disabled={executingConfirm}
            class="rounded-xl px-4 py-1.5 text-xs font-semibold text-white shadow hover:brightness-110 cursor-pointer disabled:opacity-50 {confirmModal.tone === 'danger' ? 'bg-danger' : confirmModal.tone === 'amber' ? 'bg-amber-600' : 'ld-btn-pri'}"
            onclick={executeConfirm}
          >
            {executingConfirm ? "正在安全清理..." : confirmModal.confirmLabel}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
