<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import {
    AlertTriangle,
    Archive,
    ArchiveRestore,
    ArrowLeft,
    ArrowRight,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    ClipboardCheck,
    Cpu,
    Download,
    FileText,
    FolderOpen,
    Gamepad2,
    HardDrive,
    Info,
    Layers,
    ListOrdered,
    Play,
    RefreshCw,
    RotateCcw,
    Settings2,
    ShieldAlert,
    ShieldCheck,
    SlidersHorizontal,
    Stethoscope,
    Trash2,
    Wrench,
    X,
  } from "lucide-svelte";
  import bloodborneCover from "../../assets/games/bloodborne-cover.svg";
  import {
    applyBloodborneSteamdeckPreset,
    backupBloodborneSaves,
    cancelBloodborneRuntimeInstall,
    getBloodborneInstallProgress,
    inspectBloodborneBackupZip,
    inspectBloodborneGameDir,
    inspectBloodborneHub,
    inspectBloodborneSaves,
    launchBloodborne,
    migrateBloodborneSavesToSsd,
    openBloodborneFolder,
    pickBloodborneFolder,
    previewBloodbornePresetDiff,
    readBloodborneRecentLog,
    removeBloodborneSteamShortcut,
    repairBloodborneRuntimePermissions,
    restoreBloodborneSavesBackup,
    revertBloodbornePreset,
    rollbackBloodborneRuntime,
    setBloodborneGamePaths,
    skipBloodborneRemoteVersion,
    startBloodborneRuntimeInstall,
    syncBloodborneSteamShortcut,
    type BloodborneBackupFormat,
    type BloodborneBackupInspectResult,
    type BloodborneGameDirCheck,
    type BloodborneHubOverview,
    type BloodborneInstallProgress,
    type BloodborneLaunchMode,
    type BloodborneOpenFolderKind,
    type BloodbornePresetDiff,
    type BloodborneRecentLog,
    type BloodborneSavesOverview,
  } from "../bloodborne_api";
  import { formatBytes, formatTimeShort } from "../format";
  import { launchManagedGame } from "../games_api";
  import { toast } from "../toast.svelte";

  type BloodborneStageId = "prereq" | "setup" | "runtime";
  type SavesSubTabId = "backups" | "saves";

  interface Props {
    selectedAccountId?: string;
    onBack: () => void;
    onHubChanged?: () => void;
    onOpenShortcutsTab?: () => void;
    coverUrl?: string;
  }

  let {
    selectedAccountId = "",
    onBack,
    onHubChanged,
    onOpenShortcutsTab,
    coverUrl = bloodborneCover,
  }: Props = $props();

  // ==================== Core Hub & Stage State ====================

  let hub = $state<BloodborneHubOverview | null>(null);
  let loading = $state<boolean>(true);
  let checkingRemote = $state<boolean>(false);
  let activeStage = $state<BloodborneStageId>("prereq");
  let stageInitialized = false;
  let pathsInitialized = false;
  let hubReqSeq = 0;
  let destroyed = false;

  // Runtime Install / Upgrade / Rollback / Repair
  let installProgress = $state<BloodborneInstallProgress | null>(null);
  let busyStartInstall = $state<boolean>(false);
  let busyCancelInstall = $state<boolean>(false);
  let busyRollback = $state<boolean>(false);
  let confirmRollbackOpen = $state<boolean>(false);
  let busyRepair = $state<boolean>(false);
  let busySkipVersion = $state<boolean>(false);
  let installPollTimer: ReturnType<typeof setInterval> | null = null;
  let installPollInFlight = false;

  // Game & DLC Path Form (Stage ② Step 2)
  let gameDirDraft = $state<string>("");
  let dlcDirDraft = $state<string>("");
  let lastSyncedGameDir = $state<string>("");
  let lastSyncedDlcDir = $state<string>("");
  let previewGameCheck = $state<BloodborneGameDirCheck | null>(null);
  let busyPickKind = $state<string | null>(null);
  let busyInspectGameDir = $state<boolean>(false);
  let busySaveGamePaths = $state<boolean>(false);

  // Preset Diff & Apply / Revert (Stage ② Step 3)
  let presetDiff = $state<BloodbornePresetDiff | null>(null);
  let showPresetDiff = $state<boolean>(false);
  let busyPreviewDiff = $state<boolean>(false);
  let busyApplyPreset = $state<boolean>(false);
  let busyRevertPreset = $state<boolean>(false);

  // Steam Shortcut Sync & Removal (Stage ② Step 3)
  let shortcutAccountId = $state<string>("");
  let shortcutRestartSteam = $state<boolean>(true);
  let busySyncShortcut = $state<boolean>(false);
  let busyRemoveShortcut = $state<boolean>(false);
  let confirmRemoveShortcut = $state<boolean>(false);

  // Daily Launch & Layer-2 Chinese Diagnosis (Stage ③)
  let busyLaunchMode = $state<BloodborneLaunchMode | "steam" | null>(null);
  let launchDiagnosis = $state<string | null>(null);

  // Saves, Trophies & Backups Panel (Stage ③)
  let savesOverview = $state<BloodborneSavesOverview | null>(null);
  let loadingSaves = $state<boolean>(false);
  let savesExpanded = $state<boolean>(true);
  let activeSaveTab = $state<SavesSubTabId>("backups");
  let backupFormat = $state<BloodborneBackupFormat>("lindeck_snapshot");
  let includeBbportIni = $state<boolean>(true);
  let backupExportTarget = $state<string>("ssd");
  let customExportDir = $state<string>("");
  let busyCreateBackup = $state<boolean>(false);
  let busyMigrateSaves = $state<boolean>(false);
  let busyRestorePath = $state<string | null>(null);
  let pendingRestorePath = $state<string | null>(null);
  let pendingRestoreIni = $state<boolean>(false);
  let pendingExternalRestore = $state<{ path: string; name: string } | null>(null);
  let pendingExternalRestoreIni = $state<boolean>(false);
  let restoreInspect = $state<BloodborneBackupInspectResult | null>(null);
  let busyInspectRestore = $state<boolean>(false);
  let restoreInspectError = $state<string | null>(null);
  let restoreSourceSid = $state<string>("");
  let restoreTargetMode = $state<"current" | "original">("current");
  let restoreCrossRegionConfirmed = $state<boolean>(false);
  let restoreInspectSeq = 0;
  let savesReqSeq = 0;

  // Quick Folders & Recent Log Viewer (Stage ③)
  let busyOpenFolder = $state<BloodborneOpenFolderKind | null>(null);
  let recentLog = $state<BloodborneRecentLog | null>(null);
  let logExpanded = $state<boolean>(false);
  let busyReadLog = $state<boolean>(false);
  let dismissRemoteError = $state<boolean>(false);

  // ==================== Derived State ====================

  let runtimeHealth = $derived<string>(
    hub?.runtime_health || (hub?.runtime_installed ? "ready" : "not_installed"),
  );

  let runtimeHealthy = $derived<boolean>(runtimeHealth === "ready");

  let runtimeHealthMeta = $derived(getRuntimeHealthMeta(runtimeHealth));

  let gameStorage = $derived(storageBadgeMeta(hub?.game_dir_storage ?? "unset"));

  let isAnyProcessRunning = $derived<boolean>(
    Boolean(hub?.is_game_running || hub?.is_launcher_running),
  );

  let pathsDirty = $derived<boolean>(
    gameDirDraft !== lastSyncedGameDir || dlcDirDraft !== lastSyncedDlcDir,
  );

  let dynamicRemoteSizeLabel = $derived<string>(
    hub?.latest_remote_size_bytes
      ? formatBytes(hub.latest_remote_size_bytes)
      : "",
  );

  let effectiveRestoreSourceSid = $derived<string>(
    restoreSourceSid ||
      (restoreInspect &&
      !restoreInspect.requires_source_selection &&
      restoreInspect.source_save_ids.length === 1
        ? restoreInspect.source_save_ids[0]
        : ""),
  );

  let effectiveRestoreTargetSid = $derived<string>(
    restoreInspect?.detected_format === "upstream_compat"
      ? restoreTargetMode === "original" &&
        effectiveRestoreSourceSid &&
        effectiveRestoreSourceSid !== "SPRJ0005"
        ? effectiveRestoreSourceSid
        : (restoreInspect.current_game_save_id ??
            restoreInspect.recommended_target_save_id ??
            effectiveRestoreSourceSid)
      : "",
  );

  let restoreNeedsCrossRegionConfirm = $derived<boolean>(
    Boolean(
      restoreInspect?.detected_format === "upstream_compat" &&
        effectiveRestoreSourceSid &&
        effectiveRestoreSourceSid !== "SPRJ0005" &&
        effectiveRestoreTargetSid &&
        effectiveRestoreSourceSid.toUpperCase() !==
          effectiveRestoreTargetSid.toUpperCase(),
    ),
  );

  let restoreCanConfirm = $derived<boolean>(
    !busyInspectRestore &&
      !restoreInspectError &&
      (!restoreInspect?.requires_source_selection || Boolean(restoreSourceSid)) &&
      (!restoreNeedsCrossRegionConfirm || restoreCrossRegionConfirmed),
  );

  let isInstallActive = $derived<boolean>(Boolean(installProgress?.active));

  let activeGameCheck = $derived<BloodborneGameDirCheck | null>(
    previewGameCheck ?? hub?.game_check ?? null,
  );

  let showUpdateBanner = $derived<boolean>(
    Boolean(
      hub?.update_available &&
        hub.latest_remote_version &&
        hub.latest_remote_version !== hub.skipped_version,
    ),
  );

  let prereqReady = $derived<boolean>(
    Boolean(
      runtimeHealthy &&
        hub?.vulkan_1_3_supported !== false &&
        hub?.memory_ok !== false,
    ),
  );

  let deploymentReady = $derived<boolean>(
    Boolean(
      runtimeHealthy &&
        hub?.game_check?.ready_to_play &&
        hub?.managed_shortcut_present &&
        !hub?.managed_shortcut_has_stale_proton,
    ),
  );

  let exportTargets = $derived(
    savesOverview?.export_targets ?? hub?.microsd_mounts ?? [],
  );

  let launchDiagNeedsFuse = $derived<boolean>(
    Boolean(
      launchDiagnosis &&
        /fuse|appimage_extract_and_run|cannot mount/i.test(launchDiagnosis),
    ),
  );

  let launchDiagNeedsPerm = $derived<boolean>(
    Boolean(
      launchDiagnosis &&
        /权限|noexec|退出码\s*126|permission/i.test(launchDiagnosis),
    ),
  );

  let logDiagNeedsFuse = $derived<boolean>(
    Boolean(
      recentLog?.diagnosis &&
        /fuse|appimage_extract_and_run|cannot mount/i.test(recentLog.diagnosis),
    ),
  );

  let logDiagNeedsPerm = $derived<boolean>(
    Boolean(
      recentLog?.diagnosis &&
        /权限|noexec|permission/i.test(recentLog.diagnosis),
    ),
  );

  // ==================== Sync Steam Account Default ====================

  $effect(() => {
    const accounts = hub?.steam_accounts ?? [];
    if (accounts.length === 0) return;
    if (selectedAccountId && accounts.some((a) => a.account_id === selectedAccountId)) {
      if (!shortcutAccountId || !accounts.some((a) => a.account_id === shortcutAccountId)) {
        shortcutAccountId = selectedAccountId;
      }
      return;
    }
    if (!shortcutAccountId || !accounts.some((a) => a.account_id === shortcutAccountId)) {
      const preferred = accounts.find((a) => a.most_recent) ?? accounts[0];
      shortcutAccountId = preferred.account_id;
    }
  });

  // ==================== Install Progress Polling & Lifecycle ====================

  function stopInstallPoller() {
    if (installPollTimer) {
      clearInterval(installPollTimer);
      installPollTimer = null;
    }
    installPollInFlight = false;
  }

  function startInstallPoller() {
    if (destroyed || installPollTimer) return;
    installPollTimer = setInterval(async () => {
      if (destroyed || installPollInFlight) return;
      installPollInFlight = true;
      try {
        const snap = await getBloodborneInstallProgress();
        if (destroyed) return;
        installProgress = snap;
        if (!snap.active) {
          stopInstallPoller();
          if (snap.stage === "done") {
            toast.ok(snap.message || "《血源诅咒》运行器安装/更新完成");
            await Promise.all([refreshHub(false, false), refreshSaves(false)]);
            onHubChanged?.();
          } else if (snap.stage === "cancelled") {
            toast.info(snap.message || "已取消下载（已完成分片保留）");
          } else if (snap.stage === "error") {
            toast.error(`安装运行器失败：${snap.error || snap.message || "未知错误"}`);
          }
        }
      } catch {
        // Ignore transient polling errors
      } finally {
        installPollInFlight = false;
      }
    }, 450);
  }

  async function resumeInstallMonitor() {
    try {
      const snap = await getBloodborneInstallProgress();
      if (destroyed) return;
      if (snap.active) {
        installProgress = snap;
        startInstallPoller();
      } else if (snap.stage !== "idle" && snap.message) {
        installProgress = snap;
      }
    } catch {
      // Ignore on mount
    }
  }

  async function refreshHub(showToast = false, checkRemote = false) {
    const seq = ++hubReqSeq;
    if (checkRemote) {
      checkingRemote = true;
      dismissRemoteError = false;
    } else {
      loading = true;
    }
    try {
      const data = await inspectBloodborneHub({ checkRemote });
      if (destroyed || seq !== hubReqSeq) return;
      hub = data;
      previewGameCheck = null;

      const latestGameDir = data.game_dir ?? "";
      const latestDlcDir = data.dlc_dir ?? "";
      if (!pathsInitialized || !pathsDirty) {
        gameDirDraft = latestGameDir;
        dlcDirDraft = latestDlcDir;
        lastSyncedGameDir = latestGameDir;
        lastSyncedDlcDir = latestDlcDir;
        pathsInitialized = true;
      }

      if (!stageInitialized) {
        const ready = Boolean(
          data.runtime_health === "ready" &&
            data.game_check?.ready_to_play &&
            data.managed_shortcut_present &&
            !data.managed_shortcut_has_stale_proton,
        );
        activeStage = ready ? "runtime" : "prereq";
        stageInitialized = true;
      }

      if (checkRemote) {
        if (data.remote_check_error) {
          toast.warn(`检查远端运行器版本失败：${data.remote_check_error}`);
        } else if (data.update_available && data.latest_remote_version) {
          toast.info(`发现新版血源运行器：${data.latest_remote_version}`);
        } else {
          toast.ok(
            `当前已是最新可用版本（${data.runtime_version ?? data.latest_remote_version ?? "未安装"}）`,
          );
        }
      } else if (showToast) {
        toast.ok(
          `《血源诅咒》专区状态已刷新（运行器 ${data.runtime_version ?? getRuntimeHealthMeta(data.runtime_health).label}）`,
        );
      }
    } catch (e) {
      if (destroyed || seq !== hubReqSeq) return;
      toast.error(`读取《血源诅咒》环境状态失败：${String(e)}`);
    } finally {
      if (!destroyed && seq === hubReqSeq) {
        loading = false;
        checkingRemote = false;
      }
    }
  }

  async function refreshSaves(showToast = false) {
    const seq = ++savesReqSeq;
    loadingSaves = true;
    try {
      const data = await inspectBloodborneSaves();
      if (destroyed || seq !== savesReqSeq) return;
      savesOverview = data;
      if (showToast) {
        toast.ok(
          `已刷新存档与备份（${data.save_slots.length} 个存档文件 · ${data.backups.length} 份历史备份）`,
        );
      }
    } catch (e) {
      if (destroyed || seq !== savesReqSeq) return;
      if (showToast) {
        toast.error(`读取存档与备份列表失败：${String(e)}`);
      }
    } finally {
      if (!destroyed && seq === savesReqSeq) {
        loadingSaves = false;
      }
    }
  }

  async function refreshAll(showToast = false) {
    await Promise.all([refreshHub(showToast, false), refreshSaves(false)]);
  }

  onMount(() => {
    void refreshHub(false, false);
    void refreshSaves(false);
    void resumeInstallMonitor();
  });

  onDestroy(() => {
    destroyed = true;
    stopInstallPoller();
  });

  // ==================== Display Helpers ====================

  function formatMemoryGb(mb: number): string {
    if (!Number.isFinite(mb) || mb <= 0) return "0 GB";
    return `${(mb / 1024).toFixed(1)} GB`;
  }

  function getRuntimeHealthMeta(health: string): {
    label: string;
    badgeClass: string;
    textClass: string;
  } {
    switch (health) {
      case "ready":
        return {
          label: "已就绪",
          badgeClass: "bg-emerald-500/12 border-emerald-500/25 text-ok",
          textClass: "text-ok",
        };
      case "missing_exec_perm":
        return {
          label: "缺少执行权限",
          badgeClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          textClass: "text-warn",
        };
      case "missing_wrapper":
        return {
          label: "启动脚本缺失",
          badgeClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          textClass: "text-warn",
        };
      case "corrupted":
        return {
          label: "本体损坏",
          badgeClass: "bg-rose-500/12 border-rose-500/35 text-danger",
          textClass: "text-danger",
        };
      default:
        return {
          label: "未安装",
          badgeClass: "bg-amber-500/12 border-amber-500/30 text-warn",
          textClass: "text-warn",
        };
    }
  }

  function storageBadgeMeta(loc: string): { label: string; cls: string } {
    switch (loc) {
      case "microsd":
        return {
          label: "TF 卡",
          cls: "bg-accent-soft border-accent/30 text-accent",
        };
      case "ssd":
        return {
          label: "内置 SSD",
          cls: "bg-emerald-500/12 border-emerald-500/25 text-ok",
        };
      case "custom":
        return {
          label: "自定义路径",
          cls: "bg-amber-500/12 border-amber-500/30 text-warn",
        };
      default:
        return {
          label: "未配置",
          cls: "bg-panel border-border text-ink-muted",
        };
    }
  }

  function verificationTierMeta(tier: string): {
    label: string;
    cls: string;
  } {
    switch (tier) {
      case "verified":
        return {
          label: "已验证 1.09 版本",
          cls: "bg-emerald-500/12 border-emerald-500/30 text-ok",
        };
      case "supported_unverified":
        return {
          label: "支持的零售版（待实机校验）",
          cls: "bg-amber-500/12 border-amber-500/30 text-warn",
        };
      default:
        return {
          label: "不支持的版本",
          cls: "bg-rose-500/12 border-rose-500/35 text-danger",
        };
    }
  }

  function formatUpscalerLabel(upscaler: string, preset: string): string {
    const u = (upscaler || "").toLowerCase();
    if (u === "fsr3" || u === "fsr") {
      const q = preset === "0" ? "Native/Ultra" : preset === "1" ? "Quality" : preset === "2" ? "Balanced" : preset === "3" ? "Performance" : `档位 ${preset || "1"}`;
      return `FSR 3.1 (${q})`;
    }
    if (u === "fsr4") return "FSR 4";
    if (!u || u === "off" || u === "none") return "原生无超分";
    return upscaler.toUpperCase();
  }

  // ==================== Actions: Runtime ====================

  async function handleStartInstall() {
    if (busyStartInstall || isInstallActive || isAnyProcessRunning) return;
    busyStartInstall = true;
    try {
      const snap = await startBloodborneRuntimeInstall();
      if (destroyed) return;
      installProgress = snap;
      if (snap.active) {
        startInstallPoller();
        toast.info("已开始通过 Ed25519 验签镜像下载运行器，切换页面不会中断。");
      } else if (snap.stage === "done") {
        toast.ok(snap.message || "《血源诅咒》运行器已安装就绪");
        await refreshHub(false, false);
        onHubChanged?.();
      }
    } catch (e) {
      toast.error(`启动运行器安装失败：${String(e)}`);
    } finally {
      busyStartInstall = false;
    }
  }

  async function handleCancelInstall() {
    if (busyCancelInstall || !isInstallActive) return;
    busyCancelInstall = true;
    try {
      const cancelled = await cancelBloodborneRuntimeInstall();
      if (cancelled) {
        toast.info("正在安全取消下载（已完成分片将保留以便断点续传）…");
      }
    } catch (e) {
      toast.error(`取消下载失败：${String(e)}`);
    } finally {
      busyCancelInstall = false;
    }
  }

  async function handleConfirmRollback() {
    if (busyRollback || isAnyProcessRunning || isInstallActive) return;
    busyRollback = true;
    try {
      const res = await rollbackBloodborneRuntime();
      confirmRollbackOpen = false;
      toast.ok(res.message);
      await refreshHub(false, false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`离线回滚运行器失败：${String(e)}`);
    } finally {
      busyRollback = false;
    }
  }

  async function handleRepairPermissions(useExtractAndRun?: boolean | null) {
    if (busyRepair) return;
    busyRepair = true;
    try {
      const res = await repairBloodborneRuntimePermissions({
        useExtractAndRun: useExtractAndRun ?? null,
      });
      toast.ok(res.message);
      await refreshHub(false, false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`修复运行权限与脚本失败：${String(e)}`);
    } finally {
      busyRepair = false;
    }
  }

  async function handleSkipRemoteVersion(version: string | null) {
    if (busySkipVersion) return;
    busySkipVersion = true;
    try {
      await skipBloodborneRemoteVersion({ version });
      toast.info(version ? `已跳过版本 ${version} 的更新提醒` : "已恢复新版本更新提醒");
      await refreshHub(false, false);
    } catch (e) {
      toast.error(`更新版本跳过设置失败：${String(e)}`);
    } finally {
      busySkipVersion = false;
    }
  }

  // ==================== Actions: Game Directory & Preset & Steam ====================

  async function handlePickFolder(kind: "game" | "dlc" | "backup_export" | "backup_zip") {
    if (busyPickKind !== null) return;
    busyPickKind = kind;
    try {
      const picked = await pickBloodborneFolder({ kind });
      if (!picked || destroyed) return;
      if (kind === "game") {
        gameDirDraft = picked;
        await handleInspectGameDir(false);
      } else if (kind === "dlc") {
        dlcDirDraft = picked;
        if (gameDirDraft.trim()) {
          await handleInspectGameDir(false);
        }
      } else if (kind === "backup_export") {
        customExportDir = picked;
        backupExportTarget = "custom";
        toast.info(`备份导出目录已设为：${picked}`);
      } else if (kind === "backup_zip") {
        await openRestoreConfirmation(
          picked,
          true,
          picked.split("/").pop() || picked,
        );
      }
    } catch (e) {
      toast.error(`打开文件选择器失败：${String(e)}`);
    } finally {
      busyPickKind = null;
    }
  }

  async function handleInspectGameDir(showToast = true) {
    const dir = gameDirDraft.trim();
    if (!dir) {
      toast.warn("请先输入或浏览选择已解包的《血源诅咒》v1.09 游戏目录");
      return;
    }
    if (busyInspectGameDir) return;
    busyInspectGameDir = true;
    try {
      const check = await inspectBloodborneGameDir({
        gameDir: dir,
        dlcDir: dlcDirDraft.trim() || null,
      });
      if (destroyed) return;
      previewGameCheck = check;
      if (showToast) {
        if (check.ready_to_play) {
          toast.ok(`Layer-1 体检通过：${check.edition_label}`);
        } else {
          toast.warn("目录体检发现阻塞项，请查看下方逐项结果");
        }
      }
    } catch (e) {
      toast.error(`体检游戏目录失败：${String(e)}`);
    } finally {
      busyInspectGameDir = false;
    }
  }

  async function handleSaveGamePaths() {
    const dir = gameDirDraft.trim();
    if (!dir) {
      toast.warn("请先选择已解包的《血源诅咒》v1.09 游戏目录");
      return;
    }
    if (busySaveGamePaths) return;
    busySaveGamePaths = true;
    try {
      const res = await setBloodborneGamePaths({
        gameDir: dir,
        dlcDir: dlcDirDraft.trim() || null,
      });
      if (destroyed) return;
      previewGameCheck = res.game_check;
      gameDirDraft = res.game_dir;
      dlcDirDraft = res.dlc_dir ?? "";
      lastSyncedGameDir = res.game_dir;
      lastSyncedDlcDir = res.dlc_dir ?? "";
      if (res.game_check.ready_to_play) {
        toast.ok(res.message);
      } else {
        toast.warn(res.message);
      }
      await refreshHub(false, false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`保存游戏目录失败：${String(e)}`);
    } finally {
      busySaveGamePaths = false;
    }
  }

  async function handleTogglePresetDiff() {
    if (showPresetDiff && presetDiff) {
      showPresetDiff = false;
      return;
    }
    if (busyPreviewDiff) return;
    busyPreviewDiff = true;
    try {
      const diff = await previewBloodbornePresetDiff();
      if (destroyed) return;
      presetDiff = diff;
      showPresetDiff = true;
    } catch (e) {
      toast.error(`生成配置差异预览失败：${String(e)}`);
    } finally {
      busyPreviewDiff = false;
    }
  }

  async function handleApplyPreset() {
    if (busyApplyPreset) return;
    busyApplyPreset = true;
    try {
      const res = await applyBloodborneSteamdeckPreset();
      toast.ok(res.message);
      await refreshHub(false, false);
      if (showPresetDiff) {
        presetDiff = await previewBloodbornePresetDiff();
      }
    } catch (e) {
      toast.error(`应用 Steam Deck 均衡预设失败：${String(e)}`);
    } finally {
      busyApplyPreset = false;
    }
  }

  async function handleRevertPreset() {
    if (busyRevertPreset) return;
    busyRevertPreset = true;
    try {
      const res = await revertBloodbornePreset();
      toast.ok(res.message);
      await refreshHub(false, false);
      if (showPresetDiff) {
        presetDiff = await previewBloodbornePresetDiff();
      }
    } catch (e) {
      toast.error(`恢复原配置失败：${String(e)}`);
    } finally {
      busyRevertPreset = false;
    }
  }

  async function handleSyncSteamShortcut() {
    if (busySyncShortcut || !runtimeHealthy) return;
    busySyncShortcut = true;
    try {
      const res = await syncBloodborneSteamShortcut({
        accountId: shortcutAccountId.trim() || selectedAccountId.trim() || null,
        restartSteam: shortcutRestartSteam,
      });
      toast.ok(res.message);
      await refreshHub(false, false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`同步 Steam 游戏模式快捷方式失败：${String(e)}`);
    } finally {
      busySyncShortcut = false;
    }
  }

  async function handleConfirmRemoveShortcut() {
    if (busyRemoveShortcut) return;
    busyRemoveShortcut = true;
    try {
      const removed = await removeBloodborneSteamShortcut({
        accountId: shortcutAccountId.trim() || selectedAccountId.trim() || null,
        restartSteam: shortcutRestartSteam,
      });
      confirmRemoveShortcut = false;
      if (removed) {
        toast.ok("已移除「血源诅咒 · LinDeck」Steam 快捷方式");
      } else {
        toast.info("未发现需要移除的 LinDeck 快捷方式");
      }
      await refreshHub(false, false);
      onHubChanged?.();
    } catch (e) {
      toast.error(`移除 Steam 快捷方式失败：${String(e)}`);
    } finally {
      busyRemoveShortcut = false;
    }
  }

  // ==================== Actions: Launch, Saves, Folders & Logs ====================

  async function handleLaunch(mode: BloodborneLaunchMode) {
    if (busyLaunchMode !== null || !runtimeHealthy) return;
    busyLaunchMode = mode;
    launchDiagnosis = null;
    try {
      const res = await launchBloodborne({ mode });
      if (destroyed) return;
      if (res.launched) {
        toast.ok(res.message);
      } else {
        launchDiagnosis = res.message;
        toast.warn("启动未正常保持，请查看上方中文诊断与快捷修复建议");
      }
      await refreshHub(false, false);
    } catch (e) {
      if (destroyed) return;
      const errMsg = String(e);
      launchDiagnosis = errMsg;
      toast.error(`启动《血源诅咒》失败：${errMsg}`);
    } finally {
      busyLaunchMode = null;
    }
  }

  async function handleLaunchViaSteam() {
    const appid = hub?.managed_shortcut_appid;
    if (!appid || busyLaunchMode !== null || !runtimeHealthy) return;
    busyLaunchMode = "steam";
    try {
      const res = await launchManagedGame(appid);
      toast.ok(res.message);
    } catch (e) {
      toast.error(`通过 Steam 拉起失败：${String(e)}`);
    } finally {
      busyLaunchMode = null;
    }
  }

  function resolveSelectedExportDir(): string | null {
    if (backupExportTarget === "ssd") return null;
    if (backupExportTarget === "custom") {
      return customExportDir.trim() || null;
    }
    const found = exportTargets.find((m) => m.mount_path === backupExportTarget);
    return found?.recommended_backup_dir ?? null;
  }

  async function handleCreateBackup() {
    if (busyCreateBackup) return;
    const exportDir = resolveSelectedExportDir();
    if (backupExportTarget === "custom" && !exportDir) {
      toast.warn("请先选择自定义导出目录");
      return;
    }
    busyCreateBackup = true;
    try {
      const res = await backupBloodborneSaves({
        format: backupFormat,
        includeBbportIni: backupFormat === "lindeck_snapshot" && includeBbportIni,
        exportDir,
      });
      toast.ok(res.message);
      activeSaveTab = "backups";
      await Promise.all([refreshSaves(false), refreshHub(false, false)]);
    } catch (e) {
      toast.error(`创建安全备份失败：${String(e)}`);
    } finally {
      busyCreateBackup = false;
    }
  }

  function clearPendingRestore() {
    pendingRestorePath = null;
    pendingExternalRestore = null;
    restoreInspect = null;
    restoreInspectError = null;
    restoreSourceSid = "";
    restoreTargetMode = "current";
    restoreCrossRegionConfirmed = false;
  }

  async function openRestoreConfirmation(
    zipPath: string,
    isExternal: boolean,
    displayName?: string,
  ) {
    const seq = ++restoreInspectSeq;
    restoreInspect = null;
    restoreInspectError = null;
    restoreSourceSid = "";
    restoreTargetMode = "current";
    restoreCrossRegionConfirmed = false;
    if (isExternal) {
      pendingRestorePath = null;
      pendingExternalRestore = {
        path: zipPath,
        name: displayName || zipPath.split("/").pop() || zipPath,
      };
      pendingExternalRestoreIni = false;
    } else {
      pendingExternalRestore = null;
      pendingRestorePath = zipPath;
      pendingRestoreIni = false;
    }
    busyInspectRestore = true;
    try {
      const info = await inspectBloodborneBackupZip({ zipPath });
      if (destroyed || seq !== restoreInspectSeq) return;
      restoreInspect = info;
      if (!info.requires_source_selection && info.source_save_ids.length === 1) {
        restoreSourceSid = info.source_save_ids[0];
      }
    } catch (e) {
      if (destroyed || seq !== restoreInspectSeq) return;
      restoreInspectError = String(e);
    } finally {
      if (!destroyed && seq === restoreInspectSeq) {
        busyInspectRestore = false;
      }
    }
  }

  async function handleConfirmRestore(zipPath: string, restoreIni: boolean) {
    if (busyRestorePath !== null || isAnyProcessRunning || !restoreCanConfirm) return;
    busyRestorePath = zipPath;
    try {
      const isUpstream = restoreInspect?.detected_format === "upstream_compat";
      const res = await restoreBloodborneSavesBackup({
        zipPath,
        restoreBbportIni: restoreIni,
        sourceSaveId: isUpstream && effectiveRestoreSourceSid ? effectiveRestoreSourceSid : null,
        targetSaveId: isUpstream && effectiveRestoreTargetSid ? effectiveRestoreTargetSid : null,
        confirmCrossRegion: restoreNeedsCrossRegionConfirm ? restoreCrossRegionConfirmed : false,
      });
      clearPendingRestore();
      toast.ok(res.message);
      await Promise.all([refreshSaves(false), refreshHub(false, false)]);
    } catch (e) {
      toast.error(`恢复存档备份失败：${String(e)}`);
    } finally {
      busyRestorePath = null;
    }
  }

  async function handleMigrateSavesToSsd() {
    if (busyMigrateSaves || isAnyProcessRunning) return;
    busyMigrateSaves = true;
    try {
      const res = await migrateBloodborneSavesToSsd();
      toast.ok(res.message);
      await Promise.all([refreshSaves(false), refreshHub(false, false)]);
      onHubChanged?.();
    } catch (e) {
      toast.error(`迁回内置 SSD 失败：${String(e)}`);
    } finally {
      busyMigrateSaves = false;
    }
  }

  async function handleOpenFolder(kind: BloodborneOpenFolderKind) {
    if (busyOpenFolder !== null) return;
    busyOpenFolder = kind;
    try {
      const msg = await openBloodborneFolder({ kind });
      toast.info(msg);
    } catch (e) {
      toast.error(`打开目录失败：${String(e)}`);
    } finally {
      busyOpenFolder = null;
    }
  }

  async function handleReadRecentLog(jumpToRuntime = false) {
    if (jumpToRuntime) {
      activeStage = "runtime";
      await tick();
    }
    if (busyReadLog) return;
    busyReadLog = true;
    try {
      const log = await readBloodborneRecentLog();
      if (destroyed) return;
      recentLog = log;
      logExpanded = true;
      if (log.diagnosis) {
        toast.warn(`日志诊断：${log.diagnosis}`);
      } else if (log.content) {
        toast.info(`已读取最近日志尾部（${log.line_count} 行）`);
      } else {
        toast.info("尚未发现运行日志文件");
      }
    } catch (e) {
      toast.error(`读取最近运行日志失败：${String(e)}`);
    } finally {
      busyReadLog = false;
    }
  }
</script>

<section class="ld-glass-card p-4 space-y-4 min-w-0">
  <!-- ==================== Compact Hero Header ==================== -->
  <div class="flex flex-wrap items-start justify-between gap-3 min-w-0">
    <div class="min-w-0 space-y-2 flex-1">
      <!-- Top Breadcrumb & Live Status Pills -->
      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          onclick={onBack}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium cursor-pointer shrink-0"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          <span>返回非 Steam 游戏</span>
        </button>

        {#if hub}
          <span
            class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[10px] font-medium {runtimeHealthMeta.badgeClass}"
          >
            <span>运行器：{runtimeHealthMeta.label}</span>
          </span>
        {/if}

        {#if isAnyProcessRunning}
          <span
            class="inline-flex items-center gap-1.5 rounded-full bg-accent-soft border border-accent/30 px-2.5 py-0.5 text-[10px] font-medium text-accent"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-accent animate-pulse"></span>
            <span>{hub?.is_game_running ? "血源游戏运行中" : "设置启动器运行中"}</span>
          </span>
        {/if}

        {#if onOpenShortcutsTab}
          <button
            type="button"
            onclick={onOpenShortcutsTab}
            class="text-[11px] text-accent hover:underline cursor-pointer ml-auto sm:ml-1"
          >
            查看全部已托管快捷方式 →
          </button>
        {/if}
      </div>

      <!-- Cover Thumbnail + Title + Subtitle -->
      <div class="flex flex-wrap items-center gap-3 min-w-0">
        <div
          class="h-12 w-22 sm:h-13 sm:w-24 rounded-xl overflow-hidden border border-border bg-black/45 shrink-0 shadow-sm"
        >
          <img
            src={coverUrl}
            alt="《血源诅咒》原生 Linux 掌机优化版封面"
            class="h-full w-full object-cover object-center"
          />
        </div>
        <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-base font-semibold text-ink tracking-tight">《血源诅咒》</h2>
            <span
              class="inline-flex items-center gap-1 rounded-full bg-amber-500/12 border border-amber-500/30 px-2 py-0.5 text-[10px] font-medium text-warn"
            >
              <span class="h-1.5 w-1.5 rounded-full bg-warn"></span>
              <span>实验性 · 掌机优化版（无 DLSS）</span>
            </span>
          </div>
          <p class="text-[11px] text-ink-muted mt-0.5 leading-relaxed">
            基于 <code class="font-mono text-ink">ayozetr/bloodborne_linux</code> 纯开源自构建 · 支持 AMD FSR 3.1/FSR 4、16:10 自适应、中文菜单 · 需自备干净 v1.09 解包目录
          </p>
        </div>
      </div>
    </div>

    <!-- Top-Right Quick Actions -->
    <div class="flex flex-wrap items-center gap-2 shrink-0">
      <button
        type="button"
        onclick={() => refreshAll(true)}
        disabled={loading}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <RefreshCw class="h-3.5 w-3.5 {loading ? 'animate-spin' : ''}" />
        <span>刷新状态</span>
      </button>
      <button
        type="button"
        onclick={() => refreshHub(false, true)}
        disabled={checkingRemote || isInstallActive}
        class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
      >
        <Download class="h-3.5 w-3.5 text-accent {checkingRemote ? 'animate-pulse' : ''}" />
        <span>{checkingRemote ? "检查中…" : "检查运行器更新"}</span>
      </button>
    </div>
  </div>

  <!-- ==================== 4-Cell Path Distribution Telemetry Strip ==================== -->
  <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5 min-w-0">
    <!-- Cell 1: Game Directory -->
    <div class="ld-sub-tile px-3 py-2.5 space-y-1 min-w-0">
      <div class="flex items-center justify-between gap-1.5">
        <span class="text-[10px] font-medium text-ink-subtle inline-flex items-center gap-1">
          <HardDrive class="h-3 w-3 text-accent shrink-0" />
          <span>游戏目录</span>
        </span>
        <div class="flex items-center gap-1 shrink-0">
          <span class="rounded border px-1.5 py-0.2 text-[9px] font-medium {gameStorage.cls}">
            {gameStorage.label}
          </span>
          {#if hub?.game_dir}
            <span
              class="rounded border px-1.5 py-0.2 text-[9px] font-medium {hub.game_dir_mounted
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-rose-500/12 border-rose-500/35 text-danger'}"
            >
              {hub.game_dir_mounted ? "已挂载" : "未挂载"}
            </span>
          {/if}
        </div>
      </div>
      <div class="text-xs font-semibold text-ink truncate">
        {#if hub?.game_check?.title_id}
          {hub.game_check.title_id} · v{hub.game_check.app_version ?? "未知"}
        {:else if hub?.game_dir}
          已指定目录
        {:else}
          尚未指定 v1.09 目录
        {/if}
      </div>
      <p class="font-mono text-[10px] text-ink-subtle truncate" title={hub?.game_dir ?? ""}>
        {hub?.game_dir ?? "前往「② 三步开箱部署」选择解包目录"}
      </p>
    </div>

    <!-- Cell 2: Runtime Binary -->
    <div class="ld-sub-tile px-3 py-2.5 space-y-1 min-w-0">
      <div class="flex items-center justify-between gap-1.5">
        <span class="text-[10px] font-medium text-ink-subtle inline-flex items-center gap-1">
          <Cpu class="h-3 w-3 text-accent shrink-0" />
          <span>运行器</span>
        </span>
        <div class="flex items-center gap-1 shrink-0">
          <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-[9px] text-ink-muted">
            内置 SSD
          </span>
          {#if runtimeHealthy}
            <span class="rounded border border-emerald-500/25 bg-emerald-500/12 px-1.5 py-0.2 text-[9px] font-medium text-ok">
              Ed25519 已验签
            </span>
          {:else}
            <span class="rounded border px-1.5 py-0.2 text-[9px] font-medium {runtimeHealthMeta.badgeClass}">
              {runtimeHealthMeta.label}
            </span>
          {/if}
        </div>
      </div>
      <div class="text-xs font-semibold font-mono text-ink truncate" title={hub?.runtime_version ?? ""}>
        {hub?.runtime_version ?? (hub ? runtimeHealthMeta.label : "扫描中…")}
      </div>
      <p class="text-[10px] text-ink-subtle font-mono truncate tabular-nums">
        {hub?.runtime_installed
          ? `${formatBytes(hub.runtime_size_bytes)} · ${hub.provider}`
          : "GitCode / GitHub 双源 Ed25519 镜像"}
      </p>
    </div>

    <!-- Cell 3: Saves Directory -->
    <div
      class="rounded-xl border px-3 py-2.5 space-y-1 min-w-0 {hub?.saves_on_removable_warning
        ? 'border-amber-500/50 bg-amber-500/10'
        : 'ld-sub-tile'}"
    >
      <div class="flex items-center justify-between gap-1.5">
        <span class="text-[10px] font-medium text-ink-subtle inline-flex items-center gap-1">
          <Archive class="h-3 w-3 {hub?.saves_on_removable_warning ? 'text-warn' : 'text-accent'} shrink-0" />
          <span>存档目录</span>
        </span>
        {#if hub?.saves_on_removable_warning}
          <button
            type="button"
            onclick={handleMigrateSavesToSsd}
            disabled={busyMigrateSaves || isAnyProcessRunning}
            class="rounded border border-amber-500/45 bg-amber-500/20 hover:bg-amber-500/30 px-1.5 py-0.2 text-[9px] font-semibold text-warn cursor-pointer disabled:opacity-50 shrink-0"
          >
            {busyMigrateSaves ? "迁移中…" : "点击迁回 SSD"}
          </button>
        {:else}
          {@const saveLoc = storageBadgeMeta(hub?.saves_storage_location ?? "ssd")}
          <span class="rounded border px-1.5 py-0.2 text-[9px] font-medium shrink-0 {saveLoc.cls}">
            {saveLoc.label}
          </span>
        {/if}
      </div>
      {#if hub?.saves_on_removable_warning}
        <div class="text-xs font-semibold text-warn truncate">位于外置存储！建议迁回 SSD</div>
      {:else}
        <div class="text-xs font-semibold text-ink font-mono tabular-nums truncate">
          {hub ? `${formatBytes(hub.saves_total_bytes)} · ${hub.save_file_count} 存档 / ${hub.trophy_count} 奖杯` : "扫描中…"}
        </div>
      {/if}
      <p class="text-[10px] text-ink-subtle font-mono truncate tabular-nums">
        {hub?.latest_backup_at
          ? `最近备份 ${formatTimeShort(hub.latest_backup_at)}`
          : "尚未创建快照（支持双格式备份）"}
      </p>
    </div>

    <!-- Cell 4: Steam Gaming Mode Entry -->
    <div class="ld-sub-tile px-3 py-2.5 space-y-1 min-w-0">
      <div class="flex items-center justify-between gap-1.5">
        <span class="text-[10px] font-medium text-ink-subtle inline-flex items-center gap-1">
          <Gamepad2 class="h-3 w-3 text-accent shrink-0" />
          <span>Steam 入口</span>
        </span>
        {#if hub?.managed_shortcut_has_stale_proton}
          <span class="rounded border border-amber-500/35 bg-amber-500/12 px-1.5 py-0.2 text-[9px] font-medium text-warn shrink-0">
            含残留 Proton
          </span>
        {:else if hub?.managed_shortcut_present}
          <span class="rounded border border-emerald-500/25 bg-emerald-500/12 px-1.5 py-0.2 text-[9px] font-medium text-ok shrink-0">
            原生 Linux
          </span>
        {:else}
          <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-[9px] text-ink-muted shrink-0">
            待配置
          </span>
        {/if}
      </div>
      <div class="text-xs font-semibold text-ink truncate">
        {hub?.managed_shortcut_present
          ? "已加入游戏模式 · 原生 Linux"
          : "待加入 Steam 游戏模式"}
      </div>
      <p class="text-[10px] text-ink-subtle font-mono truncate tabular-nums">
        {hub?.managed_shortcut_present && hub.managed_shortcut_appid
          ? `${hub.managed_shortcut_name ?? "血源诅咒 · LinDeck"} · AppID ${hub.managed_shortcut_appid}`
          : "--play 直启 · 零 Proton 兼容层开销"}
      </p>
    </div>
  </div>

  <!-- ==================== Conditional Alert Banners ==================== -->

  <!-- 0. Invalid / Escaped Custom User Dir Warning -->
  {#if hub?.user_dir_warning}
    <div class="rounded-xl border border-amber-500/45 bg-amber-500/12 px-3.5 py-2.5 flex items-start gap-2 text-xs text-ink">
      <ShieldAlert class="h-4 w-4 text-warn shrink-0 mt-0.5" />
      <div class="min-w-0 space-y-0.5">
        <p class="font-semibold text-ink">上游自定义存档目录配置存在安全异常，已阻止自动遍历</p>
        <p class="text-[11px] text-ink-muted break-all">{hub.user_dir_warning}</p>
      </div>
    </div>
  {/if}

  <!-- 1. Saves on Removable Media Warning -->
  {#if hub?.saves_on_removable_warning}
    <div class="rounded-xl border border-amber-500/45 bg-amber-500/12 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
      <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
        <ShieldAlert class="h-4 w-4 text-warn shrink-0 mt-0.5" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-ink">
            检测到《血源诅咒》存档目录当前位于外置存储，拔插 TF 卡可能导致存档损坏或回档！
          </p>
          <p class="text-[11px] text-ink-muted font-mono truncate" title={hub.effective_user_dir}>
            当前路径：{hub.effective_user_dir}
          </p>
        </div>
      </div>
      <button
        type="button"
        onclick={handleMigrateSavesToSsd}
        disabled={busyMigrateSaves || isAnyProcessRunning}
        class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        <HardDrive class="h-3.5 w-3.5" />
        <span>{busyMigrateSaves ? "正在安全迁回…" : "一键安全迁回内置 SSD"}</span>
      </button>
    </div>
  {/if}

  <!-- 2. Runtime Health Exception Banner -->
  {#if hub && (runtimeHealth === "missing_exec_perm" || runtimeHealth === "missing_wrapper")}
    <div class="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
      <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
        <Wrench class="h-4 w-4 text-warn shrink-0 mt-0.5" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-ink">
            {runtimeHealth === "missing_exec_perm"
              ? "检测到《血源诅咒》运行器缺少可执行权限"
              : "检测到《血源诅咒》启动封装脚本 (launch-bloodborne.sh) 缺失"}
          </p>
          <p class="text-[11px] text-ink-muted">
            {hub.runtime_health_detail || "点击右侧即可一键无损修复运行权限并重建启动脚本，不改动存档与游戏目录。"}
          </p>
        </div>
      </div>
      <button
        type="button"
        onclick={() => handleRepairPermissions(null)}
        disabled={busyRepair}
        class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        <Wrench class="h-3.5 w-3.5" />
        <span>{busyRepair ? "修复中…" : "一键修复运行权限与脚本"}</span>
      </button>
    </div>
  {:else if hub && runtimeHealth === "corrupted"}
    <div class="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
      <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
        <AlertTriangle class="h-4 w-4 text-danger shrink-0 mt-0.5" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-danger">检测到《血源诅咒》运行器 AppImage 校验异常或文件损坏</p>
          <p class="text-[11px] text-ink-muted">
            {hub.runtime_health_detail || "请重新从 Ed25519 验签镜像下载安装，或先一键修复运行权限与脚本（存档与游戏目录完全独立）。"}
          </p>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-1.5 shrink-0">
        <button
          type="button"
          onclick={() => handleRepairPermissions(null)}
          disabled={busyRepair}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
        >
          <Wrench class="h-3.5 w-3.5 text-accent" />
          <span>修复权限与脚本</span>
        </button>
        <button
          type="button"
          onclick={handleStartInstall}
          disabled={busyStartInstall || isInstallActive || isAnyProcessRunning}
          class="rounded-lg border border-rose-500/45 bg-rose-500/18 hover:bg-rose-500/28 text-danger inline-flex items-center gap-1.5 px-3 py-1.5 text-[11px] font-semibold cursor-pointer disabled:opacity-50"
        >
          <Download class="h-3.5 w-3.5" />
          <span>{isInstallActive ? "下载中…" : "重新下载安装"}</span>
        </button>
      </div>
    </div>
  {/if}

  <!-- 3. Stale Proton Mapping Banner -->
  {#if hub?.managed_shortcut_has_stale_proton}
    <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2 text-xs text-ink min-w-0">
        <AlertTriangle class="h-4 w-4 text-warn shrink-0" />
        <span>
          检测到 Steam 快捷方式残留了 Proton 兼容层绑定（《血源诅咒》为原生 Linux 运行器，无需 Proton）。
        </span>
      </div>
      <button
        type="button"
        onclick={handleSyncSteamShortcut}
        disabled={busySyncShortcut || !runtimeHealthy}
        class="ld-btn-pri rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50 shrink-0"
      >
        {busySyncShortcut ? "清理中…" : "一键清除残留 Proton"}
      </button>
    </div>
  {/if}

  <!-- 4. Running Process Guard Banner -->
  {#if isAnyProcessRunning}
    <div class="rounded-xl border border-accent/35 bg-accent-soft/45 px-3.5 py-2.5 flex items-center gap-2 text-xs text-ink">
      <Info class="h-4 w-4 text-accent shrink-0" />
      <span>
        检测到《血源诅咒》{hub?.is_game_running ? "游戏进程" : "设置启动器"}正在运行。为保障二进制与存档一致性，请先退出游戏后再执行升级、回滚运行器或恢复存档。
      </span>
    </div>
  {/if}

  <!-- 5. Remote Update Available Banner -->
  {#if showUpdateBanner && hub?.latest_remote_version}
    <div class="rounded-xl border border-accent/40 bg-accent-soft/40 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
      <div class="flex items-start gap-2 text-xs text-ink min-w-0 flex-1">
        <Download class="h-4 w-4 text-accent shrink-0 mt-0.5" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-ink">
            发现新版本运行器 <code class="font-mono text-accent">{hub.latest_remote_version}</code>
          </p>
          <p class="text-[11px] text-ink-muted">
            当前版本 {hub.runtime_version ?? "未安装"} · 升级前自动保留当前版用于离线回滚，并支持分片断点续传。
          </p>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-1.5 shrink-0">
        <button
          type="button"
          onclick={handleStartInstall}
          disabled={busyStartInstall || isInstallActive || isAnyProcessRunning}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
        >
          <Download class="h-3.5 w-3.5" />
          <span>{isInstallActive ? "升级进行中…" : "一键升级（自动保留当前版回滚）"}</span>
        </button>
        <button
          type="button"
          onclick={() => handleSkipRemoteVersion(hub?.latest_remote_version ?? null)}
          disabled={busySkipVersion}
          class="ld-btn-ghost rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-ink-muted cursor-pointer disabled:opacity-50"
        >
          跳过此版本
        </button>
      </div>
    </div>
  {/if}

  <!-- 6. Remote Check Error Notice -->
  {#if hub?.remote_check_error && !dismissRemoteError}
    <div class="rounded-xl border border-border-strong bg-panel-alt/70 px-3.5 py-2 flex items-center justify-between gap-2 text-[11px] text-ink-muted">
      <span class="inline-flex items-center gap-1.5 min-w-0 truncate">
        <Info class="h-3.5 w-3.5 text-warn shrink-0" />
        <span class="truncate">远端更新检查未成功：{hub.remote_check_error}</span>
      </span>
      <button
        type="button"
        onclick={() => (dismissRemoteError = true)}
        aria-label="关闭远端检查提示"
        class="rounded-md p-1 text-ink-subtle hover:text-ink cursor-pointer shrink-0"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>
  {/if}

  <!-- 7. Desktop 2-Second Launch Chinese Diagnosis Banner -->
  {#if launchDiagnosis}
    <div class="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-3 space-y-2 min-w-0">
      <div class="flex items-start justify-between gap-2">
        <div class="flex items-start gap-2 min-w-0 flex-1">
          <Stethoscope class="h-4 w-4 text-danger shrink-0 mt-0.5" />
          <div class="space-y-0.5 min-w-0">
            <p class="text-xs font-semibold text-danger">启动异常中文病因诊断（2 秒窗口捕获）</p>
            <p class="text-[11px] text-ink leading-relaxed break-words">{launchDiagnosis}</p>
          </div>
        </div>
        <button
          type="button"
          onclick={() => (launchDiagnosis = null)}
          aria-label="关闭启动诊断提示"
          class="rounded-md p-1 text-ink-muted hover:text-ink cursor-pointer shrink-0"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
      <div class="flex flex-wrap items-center gap-1.5 pl-6">
        {#if launchDiagNeedsFuse && !hub?.use_extract_and_run}
          <button
            type="button"
            onclick={() => handleRepairPermissions(true)}
            disabled={busyRepair}
            class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
          >
            <Wrench class="h-3 w-3" />
            <span>开启 APPIMAGE_EXTRACT_AND_RUN=1 兜底</span>
          </button>
        {/if}
        {#if launchDiagNeedsPerm}
          <button
            type="button"
            onclick={() => handleRepairPermissions(null)}
            disabled={busyRepair}
            class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
          >
            <Wrench class="h-3 w-3" />
            <span>一键修复运行权限与脚本</span>
          </button>
        {/if}
        <button
          type="button"
          onclick={() => handleReadRecentLog(true)}
          disabled={busyReadLog}
          class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
        >
          <FileText class="h-3 w-3 text-accent" />
          <span>查看最近运行日志</span>
        </button>
      </div>
    </div>
  {/if}

  <!-- ==================== 3-Stage Stepper Navigation Bar ==================== -->
  <div
    class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 pt-0.5"
    role="tablist"
    aria-label="血源诅咒三阶段操作切换"
  >
    <!-- Stage 1 Pill -->
    <button
      type="button"
      role="tab"
      aria-selected={activeStage === "prereq"}
      onclick={() => (activeStage = "prereq")}
      class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {activeStage === 'prereq'
        ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
        : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <span
            class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeStage === 'prereq'
              ? 'bg-accent text-accent-ink'
              : prereqReady
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-panel border border-border text-ink-muted'}"
          >
            1
          </span>
          <span class="text-xs font-semibold text-ink truncate">环境与运行器体检</span>
        </div>
        <span
          class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {prereqReady
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
        >
          {prereqReady ? "体检通过" : "装前体检"}
        </span>
      </div>
      <p class="text-[11px] text-ink-muted mt-1 truncate">
        Vulkan 1.3 · 内存/字体/TF 卡 · 验签更新与离线回滚
      </p>
    </button>

    <!-- Stage 2 Pill -->
    <button
      type="button"
      role="tab"
      aria-selected={activeStage === "setup"}
      onclick={() => (activeStage = "setup")}
      class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {activeStage === 'setup'
        ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
        : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <span
            class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeStage === 'setup'
              ? 'bg-accent text-accent-ink'
              : deploymentReady
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-panel border border-border text-ink-muted'}"
          >
            2
          </span>
          <span class="text-xs font-semibold text-ink truncate">三步开箱部署</span>
        </div>
        <span
          class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {deploymentReady
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : 'bg-accent-soft border-accent/25 text-accent'}"
        >
          {deploymentReady ? "已完成部署" : "标准 3 步"}
        </span>
      </div>
      <p class="text-[11px] text-ink-muted mt-1 truncate">
        运行器就绪 → 指定 v1.09 目录 → 均衡预设与游戏模式
      </p>
    </button>

    <!-- Stage 3 Pill -->
    <button
      type="button"
      role="tab"
      aria-selected={activeStage === "runtime"}
      onclick={() => (activeStage = "runtime")}
      class="text-left rounded-xl border p-3 transition-all cursor-pointer min-w-0 {activeStage === 'runtime'
        ? 'border-accent/55 bg-accent-soft/55 shadow-sm'
        : 'border-border bg-panel-alt/55 hover:border-border-strong hover:bg-panel-alt'}"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <span
            class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeStage === 'runtime'
              ? 'bg-accent text-accent-ink'
              : deploymentReady
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-panel border border-border text-ink-muted'}"
          >
            3
          </span>
          <span class="text-xs font-semibold text-ink truncate">日常启动、存档备份与排障</span>
        </div>
        <span
          class="rounded-md border px-1.5 py-0.5 text-[10px] font-medium shrink-0 {hub?.backup_count
            ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
            : 'bg-panel-alt border-border text-ink-muted'}"
        >
          {hub ? `${hub.backup_count} 份备份` : "启动与备份"}
        </span>
      </div>
      <p class="text-[11px] text-ink-muted mt-1 truncate">
        --play 直启 / 中文启动器 · 双格式安全存档 · 日志诊断
      </p>
    </button>
  </div>

  <!-- ========================================================================
       Reusable Install Progress Block Snippet
       ======================================================================== -->
  {#snippet installProgressBox()}
    {#if installProgress && (installProgress.active || installProgress.stage === "done" || installProgress.stage === "cancelled" || installProgress.stage === "error")}
      <div class="rounded-xl border border-border bg-panel p-3 space-y-2 text-[11px]">
        <div class="flex items-start justify-between gap-2 min-w-0">
          <span
            class="font-medium {installProgress.stage === 'error'
              ? 'text-danger break-words leading-relaxed'
              : installProgress.stage === 'done'
                ? 'text-ok'
                : installProgress.stage === 'cancelled'
                  ? 'text-warn'
                  : 'text-ink'}"
          >
            {installProgress.message || "正在处理运行器安装任务…"}
          </span>
          <span class="font-mono text-[10px] text-ink-muted shrink-0 tabular-nums">
            {#if installProgress.total_chunks > 1 && installProgress.stage === "downloading"}
              分片 {installProgress.current_chunk}/{installProgress.total_chunks} ·
            {/if}
            {installProgress.percent.toFixed(0)}%
          </span>
        </div>

        {#if installProgress.active || installProgress.stage === "done"}
          <div class="h-1.5 w-full rounded-full bg-border overflow-hidden">
            <div
              class="h-full rounded-full transition-all duration-300 {installProgress.stage === 'done' ? 'bg-ok' : 'bg-accent'}"
              style={`width: ${Math.max(4, Math.min(100, installProgress.percent))}%`}
            ></div>
          </div>
        {/if}

        <div class="flex flex-wrap items-center justify-between gap-2 text-[10px] font-mono text-ink-subtle tabular-nums">
          <span>
            {installProgress.source || "Ed25519 验签镜像"}
            {#if installProgress.build_version}
              · {installProgress.build_version}
            {/if}
          </span>
          {#if installProgress.total_bytes > 0}
            <span>
              {formatBytes(installProgress.downloaded_bytes)} / {formatBytes(installProgress.total_bytes)}
            </span>
          {/if}
        </div>

        {#if installProgress.pre_upgrade_backup_path}
          <p class="text-[10px] text-ok truncate" title={installProgress.pre_upgrade_backup_path}>
            升级前已自动留存安全存档快照：{installProgress.pre_upgrade_backup_path}
          </p>
        {/if}
      </div>
    {/if}
  {/snippet}

  <!-- ========================================================================
       STAGE ①: 环境与运行器体检
       ======================================================================== -->
  {#if activeStage === "prereq"}
    <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3.5 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <ClipboardCheck class="h-4 w-4 text-accent shrink-0" />
          <h3 class="text-sm font-semibold text-ink">阶段一 · 本机硬件环境与运行器体检</h3>
        </div>
        <span class="text-[11px] text-ink-subtle">
          原生 x86-64 Linux 直接执行运行器，零 Proton 兼容层开销
        </span>
      </div>

      <!-- 4-Card Environment Telemetry Grid -->
      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5 min-w-0">
        <!-- Card 1: Vulkan 1.3 GPU -->
        <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
          <div class="flex items-center justify-between gap-1.5">
            <span class="text-xs font-semibold text-ink">Vulkan 1.3 GPU</span>
            <span
              class="rounded border px-1.5 py-0.2 text-[10px] font-medium shrink-0 {hub?.vulkan_1_3_supported === true
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : hub?.vulkan_1_3_supported === false
                  ? 'bg-rose-500/12 border-rose-500/35 text-danger'
                  : 'bg-panel border-border text-ink-muted'}"
            >
              {hub?.vulkan_1_3_supported === true
                ? "支持 1.3"
                : hub?.vulkan_1_3_supported === false
                  ? "版本不足"
                  : "待核验"}
            </span>
          </div>
          <p class="text-[11px] font-medium text-ink truncate" title={hub?.vulkan_gpu_name ?? ""}>
            {hub?.vulkan_gpu_name ?? "正在检测 Vulkan 显卡…"}
          </p>
          <p class="text-[10px] text-ink-subtle leading-snug line-clamp-2" title={hub?.vulkan_detail ?? ""}>
            {hub?.vulkan_detail || "需要支持 Vulkan 1.3 的 RADV / Mesa 驱动"}
          </p>
        </div>

        <!-- Card 2: Available Memory (~6 GB line) -->
        <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
          <div class="flex items-center justify-between gap-1.5">
            <span class="text-xs font-semibold text-ink">可用内存</span>
            <span
              class="rounded border px-1.5 py-0.2 text-[10px] font-medium shrink-0 {hub?.memory_ok
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
            >
              {hub?.memory_ok ? "充裕" : "偏紧 (< 6 GB)"}
            </span>
          </div>
          <p class="text-[11px] font-semibold font-mono text-ink tabular-nums">
            {hub
              ? `${formatMemoryGb(hub.free_memory_mb)} 可用 / ${formatMemoryGb(hub.total_memory_mb)}`
              : "检测中…"}
          </p>
          <p class="text-[10px] text-ink-subtle leading-snug">
            建议保留约 6 GB 以上可用内存，避免着色器编译期 OOM 闪退
          </p>
        </div>

        <!-- Card 3: CJK Font -->
        <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
          <div class="flex items-center justify-between gap-1.5">
            <span class="text-xs font-semibold text-ink">中文字体</span>
            <span
              class="rounded border px-1.5 py-0.2 text-[10px] font-medium shrink-0 {hub?.cjk_font_detected
                ? 'bg-emerald-500/12 border-emerald-500/25 text-ok'
                : 'bg-amber-500/12 border-amber-500/30 text-warn'}"
            >
              {hub?.cjk_font_detected ? "已检测到" : "自动兜底"}
            </span>
          </div>
          <p class="text-[11px] font-medium text-ink truncate">
            {hub?.cjk_font_detected ? "支持中文启动器与悬浮菜单" : "未发现常见 Noto CJK 字体"}
          </p>
          <p class="font-mono text-[10px] text-ink-subtle truncate" title={hub?.cjk_font_path ?? ""}>
            {hub?.cjk_font_path ?? "启动脚本将通过 fc-match 自动查找"}
          </p>
        </div>

        <!-- Card 4: Storage Space (Internal SSD + MicroSD) -->
        <div class="ld-sub-tile p-3 space-y-1.5 min-w-0">
          <div class="flex items-center justify-between gap-1.5">
            <span class="text-xs font-semibold text-ink">存储空间</span>
            <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-[10px] text-ink-muted shrink-0">
              {hub ? `${hub.microsd_mounts.length} 张 TF 卡` : "扫描中"}
            </span>
          </div>
          <p class="text-[11px] font-semibold font-mono text-ink tabular-nums">
            内置 SSD 余 {hub?.internal_free_bytes != null ? formatBytes(hub.internal_free_bytes) : "—"}
          </p>
          {#if hub && hub.microsd_mounts.length > 0}
            <p class="font-mono text-[10px] text-ink-subtle truncate tabular-nums" title={hub.microsd_mounts[0].mount_path}>
              {hub.microsd_mounts[0].label} · 余 {formatBytes(hub.microsd_mounts[0].free_bytes)}
            </p>
          {:else}
            <p class="text-[10px] text-ink-subtle">
              未检测到外置 TF 卡（解包游戏目录约需 32–35 GB）
            </p>
          {/if}
        </div>
      </div>

      <!-- Runtime Management & Offline Rollback Card -->
      <div class="ld-sub-tile p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-start justify-between gap-2.5">
          <div class="space-y-1 min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-2">
              <ShieldCheck class="h-4 w-4 text-accent shrink-0" />
              <h4 class="text-xs sm:text-sm font-semibold text-ink">
                运行器管理与离线回滚（LinDeck 掌机优化版）
              </h4>
              <span class="rounded border px-1.5 py-0.5 text-[10px] font-medium {runtimeHealthMeta.badgeClass}">
                {runtimeHealthMeta.label}
              </span>
              {#if hub?.runtime_version}
                <span class="rounded border border-border bg-panel px-1.5 py-0.5 font-mono text-[10px] text-ink">
                  {hub.runtime_version}
                </span>
              {/if}
              {#if hub?.runtime_size_bytes}
                <span class="font-mono text-[10px] text-ink-subtle tabular-nums">
                  {formatBytes(hub.runtime_size_bytes)}
                </span>
              {/if}
            </div>
            <p class="text-[11px] text-ink-muted leading-relaxed">
              LinDeck 掌机优化版：保留 AMD FSR 3.1/FSR 4 与开源组件，已精简 NVIDIA DLSS 闭源组件与非商用手柄素材，更新与回滚均由 LinDeck 托管 — 上游设置页若提示由 RecompLauncher 管理属正常现象。
            </p>
          </div>
        </div>

        {#if hub}
          <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-[10px] font-mono text-ink-subtle">
            <span class="truncate max-w-full" title={hub.runtime_path}>
              本体：{hub.runtime_path}
            </span>
            {#if hub.upstream_tag}
              <span class="shrink-0">上游基线：{hub.upstream_tag}</span>
            {/if}
            {#if hub.skipped_version}
              <button
                type="button"
                onclick={() => handleSkipRemoteVersion(null)}
                disabled={busySkipVersion}
                class="text-accent hover:underline cursor-pointer shrink-0"
              >
                已跳过 {hub.skipped_version}（点击恢复提醒）
              </button>
            {/if}
          </div>
        {/if}

        <!-- Live Chunked Install Progress -->
        {@render installProgressBox()}

        <!-- Action Buttons Row -->
        <div class="flex flex-wrap items-center gap-2">
          {#if isInstallActive}
            <button
              type="button"
              onclick={handleCancelInstall}
              disabled={busyCancelInstall}
              class="rounded-xl border border-rose-500/40 bg-rose-500/15 hover:bg-rose-500/25 text-danger inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <X class="h-3.5 w-3.5" />
              <span>{busyCancelInstall ? "正在取消…" : "取消下载（保留已完成分片）"}</span>
            </button>
          {:else}
            <button
              type="button"
              onclick={handleStartInstall}
              disabled={busyStartInstall || isAnyProcessRunning}
              title={runtimeHealthy && !hub?.update_available
                ? "若当前版本校验正常将直接跳过重复下载，绝不覆盖上一可用回滚版本"
                : undefined}
              class="{!runtimeHealthy || hub?.update_available ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Download class="h-3.5 w-3.5" />
              <span>
                {busyStartInstall
                  ? "正在启动下载…"
                  : runtimeHealth === "corrupted"
                    ? `重新下载修复运行器${dynamicRemoteSizeLabel ? `（${dynamicRemoteSizeLabel}）` : ""}`
                    : runtimeHealthy && hub?.update_available && hub?.latest_remote_version
                      ? `一键更新至 ${hub.latest_remote_version}${dynamicRemoteSizeLabel ? `（${dynamicRemoteSizeLabel}）` : ""}`
                      : runtimeHealthy
                        ? "检查并校验运行器（保留回滚版）"
                        : `一键安装运行器${dynamicRemoteSizeLabel ? `（${dynamicRemoteSizeLabel}）` : "（Ed25519 验签镜像）"}`}
              </span>
            </button>
          {/if}

          {#if hub?.rollback_available && hub.previous_version}
            {#if confirmRollbackOpen}
              <div class="flex flex-wrap items-center gap-1.5 rounded-xl border border-amber-500/40 bg-amber-500/10 px-2.5 py-1.5 text-[11px]">
                <span class="text-ink">
                  确认回退至 <code class="font-mono font-semibold">{hub.previous_version}</code>？（仅回退运行器，不改动游戏存档）
                </span>
                <button
                  type="button"
                  onclick={handleConfirmRollback}
                  disabled={busyRollback || isAnyProcessRunning || isInstallActive}
                  class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <RotateCcw class="h-3 w-3" />
                  <span>{busyRollback ? "回滚中…" : "确认离线回滚"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => (confirmRollbackOpen = false)}
                  disabled={busyRollback}
                  class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer"
                >
                  取消
                </button>
              </div>
            {:else}
              <button
                type="button"
                onclick={() => (confirmRollbackOpen = true)}
                disabled={isAnyProcessRunning || isInstallActive}
                title={hub.previous_installed_at
                  ? `保留于 ${formatTimeShort(hub.previous_installed_at)} · 仅回退运行器，不改动游戏存档`
                  : "仅回退运行器，不改动游戏存档"}
                class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <RotateCcw class="h-3.5 w-3.5 text-accent" />
                <span>一键离线回滚上一版本 ({hub.previous_version})</span>
              </button>
            {/if}
          {/if}

          <button
            type="button"
            onclick={() => handleRepairPermissions(null)}
            disabled={busyRepair || !hub?.runtime_installed}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Wrench class="h-3.5 w-3.5 text-accent" />
            <span>{busyRepair ? "修复中…" : "修复权限与脚本"}</span>
          </button>
        </div>

        <!-- FUSE Extract-and-Run Fallback Switch -->
        <div class="rounded-xl border border-border bg-panel px-3 py-2.5 flex flex-wrap items-center justify-between gap-3">
          <div class="space-y-0.5 min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-1.5">
              <span class="text-xs font-medium text-ink">
                FUSE 挂载失败兜底（<code class="font-mono text-[11px]">APPIMAGE_EXTRACT_AND_RUN=1</code>）
              </span>
              {#if hub?.use_extract_and_run}
                <span class="rounded bg-accent-soft border border-accent/25 px-1.5 py-0.2 text-[9px] font-semibold text-accent">
                  已开启
                </span>
              {/if}
            </div>
            <p class="text-[10px] text-ink-subtle">
              默认关闭以获得最快启动速度；仅当系统缺少 FUSE 或启动报挂载错误时开启。
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={Boolean(hub?.use_extract_and_run)}
            aria-label="切换 FUSE 免挂载兜底模式"
            disabled={busyRepair}
            onclick={() => handleRepairPermissions(!(hub?.use_extract_and_run ?? false))}
            class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11px] font-medium cursor-pointer transition-colors disabled:opacity-50 shrink-0 {hub?.use_extract_and_run
              ? 'border-accent bg-accent-soft text-accent'
              : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
          >
            <span
              class="h-2 w-2 rounded-full {hub?.use_extract_and_run ? 'bg-accent' : 'bg-ink-subtle'}"
            ></span>
            <span>{hub?.use_extract_and_run ? "已开启兜底" : "未开启（标准模式）"}</span>
          </button>
        </div>
      </div>

      <!-- Stage 1 Footer Navigation -->
      <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
        <span class="text-[11px] text-ink-muted">
          {#if deploymentReady}
            运行器、游戏目录与 Steam 游戏模式入口均已就绪，可直接前往日常启动与存档备份。
          {:else}
            确认环境体检无阻塞后，按「运行器 → 指定 v1.09 目录 → 均衡预设与游戏模式」3 步完成部署。
          {/if}
        </span>
        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            onclick={() => (activeStage = "setup")}
            class="{deploymentReady ? 'ld-btn-ghost' : 'ld-btn-pri'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
          >
            <span>下一步：进入「② 三步开箱部署」</span>
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
          {#if runtimeHealthy}
            <button
              type="button"
              onclick={() => (activeStage = "runtime")}
              class="{deploymentReady ? 'ld-btn-pri' : 'ld-btn-ghost'} inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
            >
              <span>直接进入「③ 启动与存档」</span>
              <ArrowRight class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>
      </div>
    </div>

  <!-- ========================================================================
       STAGE ②: 三步开箱部署
       ======================================================================== -->
  {:else if activeStage === "setup"}
    <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3.5 min-w-0">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <ListOrdered class="h-4 w-4 text-accent shrink-0" />
          <h3 class="text-sm font-semibold text-ink">阶段二 · 三步开箱部署</h3>
          {#if deploymentReady}
            <span class="rounded-md bg-emerald-500/12 border border-emerald-500/25 px-1.5 py-0.5 text-[10px] font-medium text-ok">
              已完成部署
            </span>
          {/if}
        </div>
        <span class="text-[11px] text-ink-subtle">
          仅提供纯开源运行器与本地部署工具，不提供任何 PS4 游戏文件或固件
        </span>
      </div>

      <!-- STEP 1: Runtime Readiness -->
      <div class="ld-sub-tile p-3.5 space-y-2.5 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2.5">
          <div class="flex items-center gap-2 min-w-0">
            <span
              class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {runtimeHealthy
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-accent text-accent-ink'}"
            >
              1
            </span>
            <h4 class="text-xs font-semibold text-ink">步骤 1 · 运行器就绪状态</h4>
            <span class="rounded border px-1.5 py-0.2 text-[10px] font-medium {runtimeHealthMeta.badgeClass}">
              {runtimeHealthy ? `已就绪 · ${hub?.runtime_version ?? ""}` : runtimeHealthMeta.label}
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-1.5 shrink-0">
            {#if runtimeHealthy}
              <span class="inline-flex items-center gap-1 text-[11px] text-ok font-medium">
                <CheckCircle2 class="h-3.5 w-3.5" />
                <span>Ed25519 验签就绪（{formatBytes(hub?.runtime_size_bytes)}）</span>
              </span>
              <button
                type="button"
                onclick={() => (activeStage = "prereq")}
                class="ld-btn-ghost rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                管理更新 / 回滚
              </button>
            {:else if runtimeHealth === "missing_exec_perm" || runtimeHealth === "missing_wrapper"}
              <button
                type="button"
                onclick={() => handleRepairPermissions(null)}
                disabled={busyRepair}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Wrench class="h-3.5 w-3.5" />
                <span>{busyRepair ? "修复中…" : "一键修复权限与脚本"}</span>
              </button>
            {:else if isInstallActive}
              <button
                type="button"
                onclick={handleCancelInstall}
                disabled={busyCancelInstall}
                class="rounded-lg border border-rose-500/40 bg-rose-500/15 text-danger inline-flex items-center gap-1 px-2.5 py-1 text-[11px] font-medium cursor-pointer"
              >
                <X class="h-3 w-3" />
                <span>取消下载</span>
              </button>
            {:else}
              <button
                type="button"
                onclick={handleStartInstall}
                disabled={busyStartInstall || isAnyProcessRunning}
                class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
              >
                <Download class="h-3.5 w-3.5" />
                <span>
                  {dynamicRemoteSizeLabel
                    ? `一键安装血源运行器（${dynamicRemoteSizeLabel}）`
                    : "一键安装血源运行器（Ed25519 验签镜像）"}
                </span>
              </button>
            {/if}
          </div>
        </div>

        {#if !runtimeHealthy || isInstallActive}
          {@render installProgressBox()}
        {/if}
      </div>

      <!-- STEP 2: Game & DLC Directory Selection + Layer-1 Preflight -->
      <div class="ld-sub-tile p-3.5 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <span
              class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {activeGameCheck?.ready_to_play
                ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                : 'bg-accent text-accent-ink'}"
            >
              2
            </span>
            <h4 class="text-xs font-semibold text-ink">
              步骤 2 · 指定《血源诅咒》v1.09 解包游戏目录（支持内置 SSD / TF 卡）
            </h4>
          </div>
          {#if activeGameCheck?.ready_to_play}
            <span class="rounded border border-emerald-500/25 bg-emerald-500/12 px-1.5 py-0.5 text-[10px] font-medium text-ok shrink-0">
              Layer-1 体检通过
            </span>
          {/if}
        </div>

        <!-- Pitfall Avoidance Callout -->
        <div class="rounded-lg border border-border bg-panel px-3 py-2 flex items-start gap-2 text-[11px] text-ink-muted">
          <Info class="h-3.5 w-3.5 text-accent shrink-0 mt-0.5" />
          <p class="leading-relaxed">
            需选择已解包目录（含 <code class="font-mono text-ink">eboot.bin</code>、<code class="font-mono text-ink">sce_module/libc.prx</code>、<code class="font-mono text-ink">sce_module/libSceFios2.prx</code>、<code class="font-mono text-ink">sce_sys/param.sfo</code>、<code class="font-mono text-ink">dvdroot_ps4/shader/</code>），<strong class="text-ink">不能直接选 .pkg 文件</strong>；支持内置 SSD 或 TF 卡。
          </p>
        </div>

        <!-- Directory Inputs -->
        <div class="grid grid-cols-1 lg:grid-cols-2 gap-3 min-w-0">
          <label class="space-y-1 min-w-0">
            <span class="text-[11px] text-ink-muted">v1.09 解包游戏根目录（必填）</span>
            <div class="flex items-center gap-1.5">
              <input
                type="text"
                bind:value={gameDirDraft}
                placeholder="/run/media/deck/SD512G/Games/Bloodborne/CUSA03023"
                class="flex-1 min-w-0 rounded-lg border border-border bg-panel px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
              />
              <button
                type="button"
                onclick={() => handlePickFolder("game")}
                disabled={busyPickKind !== null}
                class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <FolderOpen class="h-3.5 w-3.5 text-accent" />
                <span>{busyPickKind === "game" ? "选择中…" : "浏览选择"}</span>
              </button>
            </div>
          </label>

          <label class="space-y-1 min-w-0">
            <span class="text-[11px] text-ink-muted">《老猎人》DLC 授权目录（可选）</span>
            <div class="flex items-center gap-1.5">
              <input
                type="text"
                bind:value={dlcDirDraft}
                placeholder="年度版 / 老猎人版已内置 DLC 可留空"
                class="flex-1 min-w-0 rounded-lg border border-border bg-panel px-2.5 py-1.5 font-mono text-[11px] text-ink placeholder:text-ink-subtle focus:outline-none focus:border-accent"
              />
              <button
                type="button"
                onclick={() => handlePickFolder("dlc")}
                disabled={busyPickKind !== null}
                class="ld-btn-ghost shrink-0 inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
              >
                <FolderOpen class="h-3.5 w-3.5 text-accent" />
                <span>{busyPickKind === "dlc" ? "选择中…" : "浏览选择"}</span>
              </button>
              {#if dlcDirDraft.trim()}
                <button
                  type="button"
                  onclick={() => (dlcDirDraft = "")}
                  class="ld-btn-ghost shrink-0 rounded-lg px-2 py-1.5 text-[11px] text-ink-muted hover:text-danger cursor-pointer"
                  title="清空 DLC 目录"
                >
                  清空 DLC
                </button>
              {/if}
            </div>
          </label>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-[10px] text-ink-subtle">
            {#if activeGameCheck?.includes_old_hunters_dlc}
              当前识别为年度版 / 老猎人版（已内置《老猎人》DLC），无需额外指定 DLC 目录。
            {:else if activeGameCheck?.title_id}
              当前识别为本体版（{activeGameCheck.title_id}），如需游玩《老猎人》DLC 请补充指定 DLC 目录。
            {:else}
              年度版（CUSA03173）及老猎人版（CUSA03023 等）均内置 DLC，本体版需单独指定 DLC 目录。
            {/if}
          </span>
          <div class="flex flex-wrap items-center gap-2 shrink-0">
            {#if pathsDirty && hub}
              <button
                type="button"
                onclick={() => {
                  gameDirDraft = hub?.game_dir ?? "";
                  dlcDirDraft = hub?.dlc_dir ?? "";
                  lastSyncedGameDir = gameDirDraft;
                  lastSyncedDlcDir = dlcDirDraft;
                  previewGameCheck = null;
                }}
                class="ld-btn-ghost rounded-lg px-2.5 py-1.5 text-[11px] text-ink-muted hover:text-ink cursor-pointer"
                title="放弃未保存输入并同步上游最新目录"
              >
                同步最新路径
              </button>
            {/if}
            <button
              type="button"
              onclick={() => handleInspectGameDir(true)}
              disabled={busyInspectGameDir || !gameDirDraft.trim()}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <ClipboardCheck class="h-3.5 w-3.5 text-accent" />
              <span>{busyInspectGameDir ? "体检中…" : "仅预检目录"}</span>
            </button>
            <button
              type="button"
              onclick={handleSaveGamePaths}
              disabled={busySaveGamePaths || !gameDirDraft.trim() || isAnyProcessRunning}
              title={isAnyProcessRunning ? "请先退出《血源诅咒》与上游启动器后再保存配置" : undefined}
              class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Check class="h-3.5 w-3.5" />
              <span>{busySaveGamePaths ? "保存体检中…" : "保存并体检"}</span>
            </button>
          </div>
        </div>

        <!-- Layer-1 Inspection Result Card -->
        {#if activeGameCheck}
          {@const tierMeta = verificationTierMeta(activeGameCheck.verification_tier)}
          <div class="rounded-xl border border-border bg-panel p-3 space-y-2.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                <span class="text-xs font-semibold text-ink">{activeGameCheck.edition_label}</span>
                {#if activeGameCheck.app_version}
                  <span class="rounded border border-border bg-panel-alt px-1.5 py-0.2 font-mono text-[10px] text-ink">
                    v{activeGameCheck.app_version}
                  </span>
                {/if}
                {#if activeGameCheck.region_label}
                  <span class="rounded border border-border bg-panel-alt px-1.5 py-0.2 text-[10px] text-ink-muted">
                    {activeGameCheck.region_label}
                  </span>
                {/if}
                <span class="rounded border px-1.5 py-0.2 text-[10px] font-medium {tierMeta.cls}">
                  {tierMeta.label}
                </span>
              </div>
              <span
                class="text-[11px] font-semibold shrink-0 {activeGameCheck.ready_to_play ? 'text-ok' : 'text-danger'}"
              >
                {activeGameCheck.ready_to_play ? "可启动游戏" : "存在阻塞项"}
              </span>
            </div>

            {#if activeGameCheck.verification_tier === "supported_unverified"}
              <div class="rounded-lg border border-amber-500/30 bg-amber-500/8 px-2.5 py-1.5 text-[10px] text-ink-muted leading-relaxed">
                版本层级说明：上游开发与全流程回归验证以 <code class="font-mono text-ink">CUSA03173</code>（欧版年度版）与 <code class="font-mono text-ink">CUSA00900</code>（美版本体）为基准；当前零售版（如 <code class="font-mono text-ink">{activeGameCheck.title_id}</code>）属于上游支持列表，已完成文件结构检查，建议实机进游戏确认画面与菜单显示。
              </div>
            {/if}

            {#if activeGameCheck.blocking_issues.length > 0}
              <div class="rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-2 space-y-1 text-[11px] text-danger">
                {#each activeGameCheck.blocking_issues as issue, i (`blk-${i}`)}
                  <div class="flex items-start gap-1.5">
                    <AlertTriangle class="h-3.5 w-3.5 shrink-0 mt-0.5" />
                    <span>{issue}</span>
                  </div>
                {/each}
              </div>
            {/if}

            {#if activeGameCheck.warnings.length > 0 || activeGameCheck.dlc_warnings.length > 0}
              <div class="rounded-lg border border-amber-500/30 bg-amber-500/8 px-2.5 py-2 space-y-1 text-[11px] text-warn">
                {#each [...activeGameCheck.warnings, ...activeGameCheck.dlc_warnings] as w, i (`w-${i}`)}
                  <div class="flex items-start gap-1.5">
                    <Info class="h-3.5 w-3.5 shrink-0 mt-0.5" />
                    <span class="text-ink-muted">{w}</span>
                  </div>
                {/each}
              </div>
            {/if}

            {#if activeGameCheck.checks.length > 0}
              <div class="grid grid-cols-1 md:grid-cols-2 gap-1.5 min-w-0">
                {#each activeGameCheck.checks as item (item.id)}
                  <div class="rounded-lg border border-border/80 bg-panel-alt/55 px-2.5 py-1.5 flex items-start gap-2 min-w-0">
                    {#if item.status === "pass"}
                      <CheckCircle2 class="h-3.5 w-3.5 text-ok shrink-0 mt-0.5" />
                    {:else if item.status === "warn"}
                      <AlertTriangle class="h-3.5 w-3.5 text-warn shrink-0 mt-0.5" />
                    {:else}
                      <X class="h-3.5 w-3.5 text-danger shrink-0 mt-0.5" />
                    {/if}
                    <div class="min-w-0">
                      <div class="text-[11px] font-medium text-ink truncate">{item.label}</div>
                      <div class="text-[10px] text-ink-subtle leading-snug">{item.detail}</div>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <!-- STEP 3: Steam Deck Balanced Preset & Steam Gaming Mode Shortcut -->
      <div class="grid grid-cols-1 xl:grid-cols-2 gap-3 min-w-0">
        <!-- Left: Steam Deck Balanced Preset -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span
                  class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {hub?.preset_applied
                    ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                    : 'bg-accent text-accent-ink'}"
                >
                  3
                </span>
                <h4 class="text-xs font-semibold text-ink truncate">
                  步骤 3A · Steam Deck 均衡预设
                </h4>
              </div>
              <span
                class="text-[10px] font-medium shrink-0 {hub?.preset_applied ? 'text-ok' : 'text-accent'}"
              >
                {hub?.preset_applied ? "已匹配预设" : "推荐应用"}
              </span>
            </div>

            <!-- Target Preset Chips -->
            <div class="flex flex-wrap items-center gap-1.5">
              <span class="rounded border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink">
                output_res=auto (16:10 自适应)
              </span>
              <span class="rounded border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink">
                aspect_ratio=auto
              </span>
              <span class="rounded border border-border bg-panel px-2 py-0.5 text-[10px] font-medium text-ink">
                FSR 3.1 Quality
              </span>
              <span class="rounded border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink">
                40 FPS 锁帧
              </span>
              <span class="rounded border border-border bg-panel px-2 py-0.5 text-[10px] text-ink-muted">
                帧生成关闭
              </span>
              <span class="rounded border border-border bg-panel px-2 py-0.5 text-[10px] text-ink-muted">
                全屏 + 简体中文
              </span>
            </div>

            <p class="text-[10px] text-ink-muted leading-relaxed">
              外接高分辨率显示器（1080p/4K）时，如帧率下降可在游戏内按 <strong class="text-ink">L3+R3</strong> 菜单降低输出分辨率；40 FPS 为 OLED 掌机推荐目标，实际帧率视场景而定。
            </p>

            <!-- Collapsible Exact Field-Level Preset Diff Table -->
            {#if showPresetDiff && presetDiff}
              <div class="rounded-xl border border-border bg-panel p-2.5 space-y-2 min-w-0">
                <div class="flex items-center justify-between gap-2 text-[10px]">
                  <span class="font-medium text-ink">{presetDiff.summary}</span>
                  <button
                    type="button"
                    onclick={() => (showPresetDiff = false)}
                    class="text-ink-subtle hover:text-ink cursor-pointer shrink-0"
                  >
                    收起
                  </button>
                </div>
                <div class="overflow-x-auto">
                  <table class="w-full text-left border-collapse text-[10px]">
                    <thead>
                      <tr class="border-b border-border text-ink-subtle">
                        <th class="py-1 pr-2 font-medium">配置项</th>
                        <th class="py-1 px-2 font-medium">当前值</th>
                        <th class="py-1 pl-2 font-medium">目标值</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y divide-border/60 font-mono">
                      {#each presetDiff.items as row (`${row.file}:${row.key}`)}
                        <tr class={row.will_change ? "bg-accent-soft/25" : ""}>
                          <td class="py-1 pr-2 font-sans text-ink">
                            <span>{row.label}</span>
                            <span class="text-[9px] text-ink-subtle ml-1 font-mono">{row.key}</span>
                          </td>
                          <td class="py-1 px-2 text-ink-muted">{row.current_value}</td>
                          <td class="py-1 pl-2 {row.will_change ? 'text-accent font-semibold' : 'text-ok'}">
                            {row.target_value}
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
                <p class="text-[9px] text-ink-subtle">
                  仅合并白名单显示与语言字段，绝不读取或修改联机密码、账号与 Token。
                </p>
              </div>
            {/if}
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={handleTogglePresetDiff}
              disabled={busyPreviewDiff}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <SlidersHorizontal class="h-3.5 w-3.5 text-accent" />
              <span>
                {busyPreviewDiff ? "对比中…" : showPresetDiff ? "收起变更项" : "预览变更项"}
              </span>
            </button>
            <button
              type="button"
              onclick={handleApplyPreset}
              disabled={busyApplyPreset || isAnyProcessRunning}
              title={isAnyProcessRunning ? "请先退出《血源诅咒》与上游启动器后再应用预设" : undefined}
              class="{hub?.preset_applied ? 'ld-btn-ghost' : 'ld-btn-pri'} flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Check class="h-3.5 w-3.5" />
              <span>
                {busyApplyPreset
                  ? "正在写入预设…"
                  : hub?.preset_applied
                    ? "重新写入均衡预设"
                    : "一键应用均衡预设"}
              </span>
            </button>
            {#if hub?.preset_can_revert}
              <button
                type="button"
                onclick={handleRevertPreset}
                disabled={busyRevertPreset || isAnyProcessRunning}
                title={isAnyProcessRunning ? "请先退出《血源诅咒》与上游启动器后再还原配置" : undefined}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-xl px-2.5 py-2 text-xs font-medium text-ink-muted hover:text-ink cursor-pointer disabled:opacity-50"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                <span>{busyRevertPreset ? "恢复中…" : "恢复原配置"}</span>
              </button>
            {/if}
          </div>
        </div>

        <!-- Right: Add to Steam Gaming Mode -->
        <div class="ld-sub-tile p-3.5 flex flex-col justify-between gap-3 min-w-0">
          <div class="space-y-2.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span
                  class="inline-flex h-5 w-5 items-center justify-center rounded-full text-[11px] font-bold shrink-0 {hub?.managed_shortcut_present
                    ? 'bg-emerald-500/20 text-ok border border-emerald-500/40'
                    : 'bg-accent text-accent-ink'}"
                >
                  3
                </span>
                <h4 class="text-xs font-semibold text-ink truncate">
                  步骤 3B · 加入 Steam 游戏模式
                </h4>
              </div>
              {#if hub?.managed_shortcut_present}
                <span class="rounded border border-emerald-500/25 bg-emerald-500/12 px-1.5 py-0.5 text-[10px] font-medium text-ok shrink-0">
                  已加入 · 原生 Linux
                </span>
              {/if}
            </div>

            <p class="text-[11px] text-ink-muted leading-relaxed">
              写入「血源诅咒 · LinDeck」原生 Linux 非 Steam 快捷方式，以 <code class="font-mono text-ink">--play</code> 参数直入游戏并保留 Steam Input 手柄与悬浮层。
            </p>

            {#if hub && hub.steam_accounts.length > 0}
              <label class="block space-y-1">
                <span class="text-[10px] text-ink-subtle">目标 Steam 账号</span>
                <select
                  bind:value={shortcutAccountId}
                  class="w-full rounded-lg border border-border bg-panel px-2.5 py-1.5 text-xs text-ink focus:outline-none focus:border-accent"
                >
                  {#each hub.steam_accounts as acc (acc.account_id)}
                    <option value={acc.account_id}>
                      {acc.persona_name} ({acc.account_id}){acc.most_recent ? " · 最近登录" : ""}
                    </option>
                  {/each}
                </select>
              </label>
            {/if}

            <label class="inline-flex items-center gap-2 text-[11px] text-ink-muted cursor-pointer">
              <input
                type="checkbox"
                bind:checked={shortcutRestartSteam}
                class="accent-accent rounded"
              />
              <span>写入后自动安全重启 Steam 立即生效</span>
            </label>

            {#if hub && hub.external_bloodborne_shortcuts.length > 0}
              <div class="rounded-lg border border-border bg-panel px-2.5 py-2 space-y-1 text-[10px] text-ink-muted">
                <div class="flex items-start gap-1.5">
                  <Info class="h-3.5 w-3.5 text-accent shrink-0 mt-0.5" />
                  <span>
                    已检测到外部血源入口（例如通过上游自带 Add to Steam 创建），LinDeck 不会覆盖它：
                  </span>
                </div>
                {#each hub.external_bloodborne_shortcuts as ext, idx (`ext-${idx}`)}
                  <div class="font-mono text-ink-subtle truncate pl-5" title={ext}>• {ext}</div>
                {/each}
              </div>
            {/if}
          </div>

          <div class="space-y-2">
            <button
              type="button"
              onclick={handleSyncSteamShortcut}
              disabled={busySyncShortcut || !runtimeHealthy}
              class="{hub?.managed_shortcut_present ? 'ld-btn-ghost' : 'ld-btn-pri'} w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Gamepad2 class="h-3.5 w-3.5" />
              <span>
                {busySyncShortcut
                  ? "正在同步至 Steam…"
                  : "同步「血源诅咒 · LinDeck」至游戏模式（--play 直启 · 原生 Linux）"}
              </span>
            </button>

            {#if hub?.managed_shortcut_present}
              {#if confirmRemoveShortcut}
                <div class="flex items-center justify-between gap-2 rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-[11px]">
                  <span class="text-danger">仅移除 LinDeck 快捷方式，不删除游戏与存档</span>
                  <div class="flex items-center gap-1.5 shrink-0">
                    <button
                      type="button"
                      onclick={handleConfirmRemoveShortcut}
                      disabled={busyRemoveShortcut}
                      class="rounded-md border border-rose-500/45 bg-rose-500/20 px-2 py-0.5 text-[11px] font-semibold text-danger cursor-pointer disabled:opacity-50"
                    >
                      {busyRemoveShortcut ? "移除中…" : "确认移除"}
                    </button>
                    <button
                      type="button"
                      onclick={() => (confirmRemoveShortcut = false)}
                      class="ld-btn-ghost rounded-md px-2 py-0.5 text-[11px] text-ink-muted cursor-pointer"
                    >
                      取消
                    </button>
                  </div>
                </div>
              {:else}
                <button
                  type="button"
                  onclick={() => (confirmRemoveShortcut = true)}
                  class="ld-btn-ghost w-full inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-ink-muted hover:text-danger cursor-pointer"
                >
                  <Trash2 class="h-3 w-3" />
                  <span>移除 LinDeck 快捷方式</span>
                </button>
              {/if}
            {/if}
          </div>
        </div>
      </div>

      <!-- Stage 2 Footer Navigation -->
      <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-border/70">
        <button
          type="button"
          onclick={() => (activeStage = "prereq")}
          class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium cursor-pointer"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          <span>返回「① 环境与运行器体检」</span>
        </button>
        <button
          type="button"
          onclick={() => (activeStage = "runtime")}
          class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-medium cursor-pointer"
        >
          <span>进入「③ 日常启动、存档备份与排障」</span>
          <ArrowRight class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

  <!-- ========================================================================
       STAGE ③: 日常启动、存档备份与排障
       ======================================================================== -->
  {:else}
    <div class="space-y-3.5 min-w-0">
      <!-- Guidance Banner if Runtime or Game Dir not ready -->
      {#if hub && (!runtimeHealthy || !hub.game_check?.ready_to_play)}
        <div class="rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 flex flex-wrap items-center justify-between gap-2.5">
          <div class="flex items-start gap-2 min-w-0 flex-1">
            <Info class="h-4 w-4 text-warn shrink-0 mt-0.5" />
            <div class="text-[11px] text-ink-muted">
              <span class="font-semibold text-ink">
                {!runtimeHealthy ? "尚未安装血源运行器" : "尚未通过 v1.09 游戏目录体检"}
              </span>
              — 请先前往「② 三步开箱部署」完成配置，再进行日常启动。
            </div>
          </div>
          <button
            type="button"
            onclick={() => (activeStage = "setup")}
            class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer shrink-0"
          >
            <span>前往「② 三步开箱部署」</span>
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
        </div>
      {/if}

      <!-- Dual-Entry Launch Card -->
      <div class="rounded-xl border border-border bg-panel-alt/50 p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 min-w-0">
            <Play class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">双入口快速启动</h3>
          </div>
          {#if hub}
            <div class="flex flex-wrap items-center gap-1.5 text-[10px] font-mono text-ink-muted">
              <span class="rounded border border-border bg-panel px-1.5 py-0.5">
                分辨率 {hub.current_output_res || "auto"}
              </span>
              <span class="rounded border border-border bg-panel px-1.5 py-0.5">
                {formatUpscalerLabel(hub.current_upscaler, hub.current_preset)}
              </span>
              <span class="rounded border border-border bg-panel px-1.5 py-0.5">
                上限 {hub.current_fps_limit || 40} FPS
              </span>
            </div>
          {/if}
        </div>

        <div class="flex flex-wrap items-center gap-2.5">
          <button
            type="button"
            onclick={() => handleLaunch("play")}
            disabled={!runtimeHealthy || !hub?.game_check?.ready_to_play || busyLaunchMode !== null}
            class="ld-btn-pri inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Play class="h-3.5 w-3.5" />
            <span>{busyLaunchMode === "play" ? "正在启动游戏…" : "直接开始游戏（--play）"}</span>
          </button>

          <button
            type="button"
            onclick={() => handleLaunch("launcher")}
            disabled={!runtimeHealthy || busyLaunchMode !== null}
            class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
          >
            <Settings2 class="h-3.5 w-3.5 text-accent" />
            <span>
              {busyLaunchMode === "launcher"
                ? "正在打开启动器…"
                : "打开中文设置启动器（调画质 / 联机 / Mod）"}
            </span>
          </button>

          {#if hub?.managed_shortcut_present && hub.managed_shortcut_appid}
            <button
              type="button"
              onclick={handleLaunchViaSteam}
              disabled={!runtimeHealthy || busyLaunchMode !== null}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium cursor-pointer disabled:opacity-50"
            >
              <Gamepad2 class="h-3.5 w-3.5 text-accent" />
              <span>{busyLaunchMode === "steam" ? "拉起中…" : "通过 Steam 启动"}</span>
            </button>
          {/if}
        </div>

        <div class="rounded-lg border border-border/80 bg-panel px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-[11px] text-ink-muted">
          <span>
            进游戏后长按 <strong class="font-mono text-ink">L3 + R3</strong> 呼出中文悬浮菜单，可随时微调输出分辨率、FSR 档位、锁帧或退出游戏。
          </span>
          <button
            type="button"
            onclick={() => (activeStage = "setup")}
            class="text-accent hover:underline cursor-pointer shrink-0 text-[11px]"
          >
            调整预设或目录 →
          </button>
        </div>
      </div>

      <!-- Secure Saves & Trophies Backup Panel -->
      <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Archive class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">安全存档与奖杯备份</h3>
            {#if savesOverview}
              <span class="rounded-full border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink-muted tabular-nums">
                存档 {savesOverview.save_slots.length} 文件 · {formatBytes(savesOverview.savedata_total_bytes)}
              </span>
              <span class="rounded-full border border-border bg-panel px-2 py-0.5 font-mono text-[10px] text-ink-muted tabular-nums">
                奖杯 {savesOverview.trophies.length} 组 · 备份 {savesOverview.backups.length} 份
              </span>
            {:else if loadingSaves}
              <span class="text-[10px] text-ink-subtle">正在扫描存档…</span>
            {/if}
          </div>

          <div class="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onclick={() => refreshSaves(true)}
              disabled={loadingSaves}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <RefreshCw class="h-3 w-3 {loadingSaves ? 'animate-spin' : ''}" />
              <span>刷新</span>
            </button>
            <button
              type="button"
              onclick={() => (savesExpanded = !savesExpanded)}
              aria-expanded={savesExpanded}
              class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium cursor-pointer"
            >
              {#if savesExpanded}
                <ChevronUp class="h-3.5 w-3.5" />
                <span>收起</span>
              {:else}
                <ChevronDown class="h-3.5 w-3.5" />
                <span>展开</span>
              {/if}
            </button>
          </div>
        </div>

        <!-- Explicit Privacy & Security Scope Statement -->
        <div class="rounded-lg border border-emerald-500/25 bg-emerald-500/8 px-3 py-2 flex items-start gap-2 text-[11px] text-ink-muted">
          <ShieldCheck class="h-3.5 w-3.5 text-ok shrink-0 mt-0.5" />
          <span>
            仅备份存档、奖杯及可选 <code class="font-mono text-ink">bbport.ini</code>，严格排除 <code class="font-mono text-ink">settings.json</code> 中的联机密码、账户与 Token、成就缓存及日志。
          </span>
        </div>

        {#if savesExpanded}
          <!-- Backup Controls Row -->
          <div class="rounded-xl border border-border bg-panel p-3 space-y-2.5 min-w-0">
            <!-- Format Switcher + Optional bbport.ini -->
            <div class="flex flex-wrap items-center justify-between gap-2.5">
              <div class="ld-seg inline-flex flex-wrap items-center gap-1" role="radiogroup" aria-label="选择存档备份格式">
                <button
                  type="button"
                  role="radio"
                  aria-checked={backupFormat === "lindeck_snapshot"}
                  onclick={() => (backupFormat = "lindeck_snapshot")}
                  class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors {backupFormat === 'lindeck_snapshot'
                    ? 'ld-seg-active text-ink font-semibold'
                    : 'text-ink-muted hover:text-ink'}"
                >
                  LinDeck 完整安全快照
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={backupFormat === "upstream_compat"}
                  onclick={() => (backupFormat = "upstream_compat")}
                  class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors {backupFormat === 'upstream_compat'
                    ? 'ld-seg-active text-ink font-semibold'
                    : 'text-ink-muted hover:text-ink'}"
                >
                  上游兼容存档导出
                </button>
              </div>

              {#if backupFormat === "lindeck_snapshot"}
                <label class="inline-flex items-center gap-1.5 text-[11px] text-ink-muted cursor-pointer">
                  <input
                    type="checkbox"
                    bind:checked={includeBbportIni}
                    class="accent-accent rounded"
                  />
                  <span>同时包含画质配置 (<code class="font-mono text-ink">bbport.ini</code>)</span>
                </label>
              {:else}
                <span class="text-[10px] text-ink-subtle font-mono">
                  结构：&lt;存档ID&gt;_SPRJ0005/userdata*（可直接导入独立版 bbport）
                </span>
              {/if}
            </div>

            <!-- Export Destination Chips + Action Buttons -->
            <div class="flex flex-wrap items-center justify-between gap-2.5 pt-1 border-t border-border/60">
              <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                <span class="text-[10px] text-ink-subtle shrink-0">导出位置：</span>
                <button
                  type="button"
                  onclick={() => (backupExportTarget = "ssd")}
                  class="rounded-lg border px-2 py-1 text-[10px] font-medium cursor-pointer transition-colors {backupExportTarget === 'ssd'
                    ? 'border-accent bg-accent-soft text-ink'
                    : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
                >
                  内置 SSD (~/Games/Bloodborne/backups)
                </button>
                {#each exportTargets as m (m.mount_path)}
                  <button
                    type="button"
                    onclick={() => (backupExportTarget = m.mount_path)}
                    title={m.recommended_backup_dir}
                    class="rounded-lg border px-2 py-1 text-[10px] font-medium cursor-pointer transition-colors {backupExportTarget === m.mount_path
                      ? 'border-accent bg-accent-soft text-ink'
                      : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
                  >
                    {m.label}（余 {formatBytes(m.free_bytes)}）
                  </button>
                {/each}
                <button
                  type="button"
                  onclick={() => handlePickFolder("backup_export")}
                  disabled={busyPickKind !== null}
                  class="rounded-lg border px-2 py-1 text-[10px] font-medium cursor-pointer transition-colors {backupExportTarget === 'custom'
                    ? 'border-accent bg-accent-soft text-ink'
                    : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
                >
                  {backupExportTarget === "custom" && customExportDir
                    ? `自定义：${customExportDir.split("/").pop() || customExportDir}`
                    : "选择其他目录…"}
                </button>
              </div>

              <div class="flex flex-wrap items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onclick={handleCreateBackup}
                  disabled={busyCreateBackup}
                  class="ld-btn-pri inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <Archive class="h-3.5 w-3.5" />
                  <span>{busyCreateBackup ? "正在安全打包…" : "立即创建备份"}</span>
                </button>
                <button
                  type="button"
                  onclick={() => handlePickFolder("backup_zip")}
                  disabled={busyPickKind !== null || busyRestorePath !== null || isAnyProcessRunning}
                  class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                >
                  <ArchiveRestore class="h-3.5 w-3.5 text-accent" />
                  <span>{busyPickKind === "backup_zip" ? "选择中…" : "选择外部 ZIP 恢复"}</span>
                </button>
              </div>
            </div>
          </div>

          <!-- Reusable Pre-Restore ZIP Inspection & Cross-Region / Multi-ID Selector -->
          {#snippet restoreInspectDetails()}
            {#if busyInspectRestore}
              <p class="text-[11px] text-ink-muted">正在预检备份包结构与存档地区 ID…</p>
            {:else if restoreInspectError}
              <div class="rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-danger">
                预检失败：{restoreInspectError}
              </div>
            {:else if restoreInspect}
              <div class="space-y-2 text-[11px]">
                <div class="flex flex-wrap items-center gap-1.5 text-[10px] font-mono text-ink-subtle">
                  <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-ink">
                    {restoreInspect.detected_format === "upstream_compat" ? "上游兼容导出" : "LinDeck 完整快照"}
                  </span>
                  <span>{restoreInspect.entry_count} 文件 · {formatBytes(restoreInspect.total_uncompressed_bytes)}</span>
                  {#if restoreInspect.current_game_save_id}
                    <span>· 当前游戏 ID {restoreInspect.current_game_save_id}</span>
                  {/if}
                </div>

                {#if restoreInspect.requires_source_selection}
                  <div class="rounded-lg border border-border bg-panel p-2 space-y-1.5">
                    <p class="text-[11px] font-medium text-ink">
                      该备份包包含多个地区存档，请选择要导入的源存档版本：
                    </p>
                    <div class="flex flex-wrap items-center gap-1.5">
                      {#each restoreInspect.source_save_ids as sid (sid)}
                        <button
                          type="button"
                          onclick={() => {
                            restoreSourceSid = sid;
                            restoreCrossRegionConfirmed = false;
                          }}
                          class="rounded-lg border px-2 py-1 font-mono text-[10px] font-medium cursor-pointer transition-colors {restoreSourceSid === sid
                            ? 'border-accent bg-accent-soft text-ink'
                            : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
                        >
                          {sid}
                        </button>
                      {/each}
                      {#if restoreInspect.has_bare_sprj0005}
                        <button
                          type="button"
                          onclick={() => {
                            restoreSourceSid = "SPRJ0005";
                            restoreCrossRegionConfirmed = false;
                          }}
                          class="rounded-lg border px-2 py-1 font-mono text-[10px] font-medium cursor-pointer transition-colors {restoreSourceSid === 'SPRJ0005'
                            ? 'border-accent bg-accent-soft text-ink'
                            : 'border-border bg-panel-alt text-ink-muted hover:text-ink'}"
                        >
                          SPRJ0005（无 ID 前缀）
                        </button>
                      {/if}
                    </div>
                  </div>
                {/if}

                {#if restoreInspect.detected_format === "upstream_compat" && effectiveRestoreSourceSid && effectiveRestoreSourceSid !== "SPRJ0005" && restoreInspect.current_game_save_id && effectiveRestoreSourceSid.toUpperCase() !== restoreInspect.current_game_save_id.toUpperCase()}
                  <div class="rounded-lg border border-amber-500/40 bg-amber-500/10 p-2.5 space-y-2">
                    <div class="flex items-start gap-1.5 text-[11px] text-ink">
                      <AlertTriangle class="h-3.5 w-3.5 text-warn shrink-0 mt-0.5" />
                      <span>
                        跨地区导入提醒：源存档 ID 为 <code class="font-mono font-semibold">{effectiveRestoreSourceSid}</code>，当前游戏有效存档 ID 为 <code class="font-mono font-semibold">{restoreInspect.current_game_save_id}</code>。
                      </span>
                    </div>
                    <div class="flex flex-wrap items-center gap-1.5 pl-5">
                      <button
                        type="button"
                        onclick={() => {
                          restoreTargetMode = "current";
                          restoreCrossRegionConfirmed = false;
                        }}
                        class="rounded-lg border px-2 py-1 text-[10px] font-medium cursor-pointer {restoreTargetMode === 'current'
                          ? 'border-accent bg-accent-soft text-ink'
                          : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                      >
                        导入到当前游戏 {restoreInspect.current_game_save_id}（推荐，可直接读档）
                      </button>
                      <button
                        type="button"
                        onclick={() => {
                          restoreTargetMode = "original";
                          restoreCrossRegionConfirmed = false;
                        }}
                        class="rounded-lg border px-2 py-1 text-[10px] font-medium cursor-pointer {restoreTargetMode === 'original'
                          ? 'border-accent bg-accent-soft text-ink'
                          : 'border-border bg-panel text-ink-muted hover:text-ink'}"
                      >
                        保留原目录 {effectiveRestoreSourceSid}
                      </button>
                    </div>
                    {#if restoreNeedsCrossRegionConfirm}
                      <label class="inline-flex items-center gap-1.5 pl-5 text-[11px] text-ink cursor-pointer">
                        <input
                          type="checkbox"
                          bind:checked={restoreCrossRegionConfirmed}
                          class="accent-accent rounded"
                        />
                        <span>确认将 {effectiveRestoreSourceSid} 跨区导入并整目录替换 {effectiveRestoreTargetSid}/SPRJ0005</span>
                      </label>
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}
          {/snippet}

          <!-- Inline 2-Click Confirmation for External Picked ZIP -->
          {#if pendingExternalRestore}
            <div class="rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2.5 space-y-2 min-w-0">
              <div class="flex flex-wrap items-start justify-between gap-2.5">
                <div class="flex items-start gap-2 text-[11px] min-w-0 flex-1">
                  <ArchiveRestore class="h-4 w-4 text-warn shrink-0 mt-0.5" />
                  <div class="min-w-0 space-y-0.5">
                    <p class="font-semibold text-ink truncate" title={pendingExternalRestore.path}>
                      确认恢复外部备份包：{pendingExternalRestore.name}
                    </p>
                    <p class="text-ink-muted">
                      自动兼容 LinDeck 快照与上游导出包（DEFLATED），采用目录级事务替换并在恢复前自动留存安全快照。
                    </p>
                  </div>
                </div>
                <div class="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onclick={() =>
                      pendingExternalRestore &&
                      handleConfirmRestore(pendingExternalRestore.path, pendingExternalRestoreIni)}
                    disabled={busyRestorePath !== null || isAnyProcessRunning || !restoreCanConfirm}
                    class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                  >
                    <RotateCcw class="h-3 w-3" />
                    <span>{busyRestorePath ? "恢复中…" : "确认恢复"}</span>
                  </button>
                  <button
                    type="button"
                    onclick={clearPendingRestore}
                    disabled={busyRestorePath !== null}
                    class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer"
                  >
                    取消
                  </button>
                </div>
              </div>
              <div class="pl-6 space-y-2">
                {@render restoreInspectDetails()}
                {#if !restoreInspect || restoreInspect.has_bbport_ini}
                  <label class="inline-flex items-center gap-1.5 text-[11px] text-ink-muted cursor-pointer">
                    <input
                      type="checkbox"
                      bind:checked={pendingExternalRestoreIni}
                      class="accent-accent rounded"
                    />
                    <span>若快照内含 <code class="font-mono text-ink">bbport.ini</code>，同时恢复画质配置</span>
                  </label>
                {/if}
              </div>
            </div>
          {/if}

          <!-- Sub-Tabs: History Backups vs Current Saves & Trophies -->
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="ld-seg inline-flex items-center gap-0.5" role="tablist" aria-label="血源存档与备份切换">
              <button
                type="button"
                role="tab"
                aria-selected={activeSaveTab === "backups"}
                onclick={() => (activeSaveTab = "backups")}
                class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors {activeSaveTab === 'backups'
                  ? 'ld-seg-active text-ink font-semibold'
                  : 'text-ink-muted hover:text-ink'}"
              >
                历史备份 ({savesOverview?.backups.length ?? 0})
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeSaveTab === "saves"}
                onclick={() => (activeSaveTab = "saves")}
                class="rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors {activeSaveTab === 'saves'
                  ? 'ld-seg-active text-ink font-semibold'
                  : 'text-ink-muted hover:text-ink'}"
              >
                当前存档与奖杯 ({(savesOverview?.save_slots.length ?? 0) + (savesOverview?.trophies.length ?? 0)})
              </button>
            </div>
            {#if savesOverview}
              <span class="font-mono text-[10px] text-ink-subtle truncate max-w-full sm:max-w-[360px]" title={savesOverview.effective_user_dir}>
                用户目录：{savesOverview.effective_user_dir}
              </span>
            {/if}
          </div>

          <!-- Backups List -->
          {#if activeSaveTab === "backups"}
            {#if !savesOverview || savesOverview.backups.length === 0}
              <div class="rounded-lg border border-dashed border-border bg-panel/45 px-4 py-5 text-center text-[11px] text-ink-muted">
                暂无历史备份，点击上方「立即创建备份」即可生成安全存档快照或上游兼容导出包。
              </div>
            {:else}
              <div class="space-y-1.5 min-w-0">
                {#each savesOverview.backups as b (b.path)}
                  <div class="ld-sub-tile px-3 py-2 space-y-2 min-w-0">
                    <div class="flex flex-wrap items-center justify-between gap-2.5 min-w-0">
                      <div class="min-w-0 flex-1 space-y-0.5">
                        <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                          <span class="font-mono text-xs font-medium text-ink truncate" title={b.path}>
                            {b.file_name}
                          </span>
                          <span
                            class="rounded border px-1.5 py-0.2 text-[10px] font-medium shrink-0 {b.format === 'upstream_compat'
                              ? 'border-accent/30 bg-accent-soft text-accent'
                              : 'border-emerald-500/25 bg-emerald-500/10 text-ok'}"
                          >
                            {b.format === "upstream_compat" ? "上游兼容" : "LinDeck 快照"}
                          </span>
                          {#if b.has_bbport_ini}
                            <span class="rounded border border-border bg-panel px-1.5 py-0.2 font-mono text-[9px] text-ink-muted shrink-0">
                              含 bbport.ini
                            </span>
                          {/if}
                          <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-[10px] text-ink-muted shrink-0">
                            {b.location_label}
                          </span>
                          <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                            {formatBytes(b.size_bytes)}
                          </span>
                        </div>
                        <p class="font-mono text-[10px] text-ink-subtle tabular-nums">
                          创建于 {formatTimeShort(b.created_at)}
                          {#if b.save_id}
                            · 存档 ID {b.save_id}
                          {/if}
                        </p>
                      </div>

                      <div class="flex items-center gap-1.5 shrink-0">
                        {#if pendingRestorePath !== b.path}
                          <button
                            type="button"
                            onclick={() => openRestoreConfirmation(b.path, false, b.file_name)}
                            disabled={busyRestorePath !== null || isAnyProcessRunning}
                            class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                          >
                            <ArchiveRestore class="h-3 w-3 text-accent" />
                            <span>恢复此备份</span>
                          </button>
                        {/if}
                      </div>
                    </div>

                    {#if pendingRestorePath === b.path}
                      <div class="pt-2 border-t border-border/70 space-y-2 text-[11px]">
                        {@render restoreInspectDetails()}
                        <div class="flex flex-wrap items-center justify-between gap-2">
                          <div class="flex flex-wrap items-center gap-3">
                            <span class="text-warn font-medium">目录级事务替换 · 恢复前会自动先生成当前存档的安全快照</span>
                            {#if b.has_bbport_ini}
                              <label class="inline-flex items-center gap-1.5 text-ink-muted cursor-pointer">
                                <input
                                  type="checkbox"
                                  bind:checked={pendingRestoreIni}
                                  class="accent-accent rounded"
                                />
                                <span>一并恢复 bbport.ini</span>
                              </label>
                            {/if}
                          </div>
                          <div class="flex items-center gap-1.5 shrink-0">
                            <button
                              type="button"
                              onclick={() => handleConfirmRestore(b.path, pendingRestoreIni)}
                              disabled={busyRestorePath !== null || isAnyProcessRunning || !restoreCanConfirm}
                              class="ld-btn-pri inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer disabled:opacity-50"
                            >
                              <RotateCcw class="h-3 w-3" />
                              <span>{busyRestorePath === b.path ? "恢复中…" : "确认恢复"}</span>
                            </button>
                            <button
                              type="button"
                              onclick={clearPendingRestore}
                              disabled={busyRestorePath !== null}
                              class="ld-btn-ghost rounded-lg px-2 py-1 text-[11px] text-ink-muted cursor-pointer"
                            >
                              取消
                            </button>
                          </div>
                        </div>
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}

          <!-- Current Save Files & Trophies List -->
          {:else}
            {#if !savesOverview || (savesOverview.save_slots.length === 0 && savesOverview.trophies.length === 0)}
              <div class="rounded-lg border border-dashed border-border bg-panel/45 px-4 py-5 text-center text-[11px] text-ink-muted">
                当前用户目录下尚未检测到《血源诅咒》存档或奖杯文件（进入游戏保存后会自动出现在此）。
              </div>
            {:else}
              <div class="grid grid-cols-1 md:grid-cols-2 gap-2 min-w-0">
                {#each savesOverview.save_slots as slot (slot.path)}
                  <div class="ld-sub-tile px-3 py-2 space-y-0.5 min-w-0">
                    <div class="flex items-center justify-between gap-2">
                      <div class="flex items-center gap-1.5 min-w-0">
                        <span class="font-mono text-xs font-medium text-ink truncate" title={slot.path}>
                          {slot.file_name}
                        </span>
                        <span class="rounded border border-border bg-panel px-1.5 py-0.2 font-mono text-[9px] text-ink-muted shrink-0">
                          ID {slot.save_id}
                        </span>
                        {#if slot.is_backup_file}
                          <span class="rounded border border-border bg-panel px-1.5 py-0.2 text-[9px] text-ink-subtle shrink-0">
                            游戏内备份
                          </span>
                        {/if}
                      </div>
                      <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                        {formatBytes(slot.size_bytes)}
                      </span>
                    </div>
                    <p class="font-mono text-[10px] text-ink-subtle tabular-nums">
                      更新于 {formatTimeShort(slot.modified_at)}
                    </p>
                  </div>
                {/each}

                {#each savesOverview.trophies as tr (tr.path)}
                  <div class="ld-sub-tile px-3 py-2 space-y-0.5 min-w-0">
                    <div class="flex items-center justify-between gap-2">
                      <div class="flex items-center gap-1.5 min-w-0">
                        <span class="font-mono text-xs font-medium text-ink truncate" title={tr.path}>
                          {tr.name}
                        </span>
                        <span class="rounded border border-accent/25 bg-accent-soft px-1.5 py-0.2 text-[9px] font-medium text-accent shrink-0">
                          奖杯 · {tr.file_count} 文件
                        </span>
                      </div>
                      <span class="font-mono text-[10px] text-ink-subtle shrink-0 tabular-nums">
                        {formatBytes(tr.size_bytes)}
                      </span>
                    </div>
                    <p class="font-mono text-[10px] text-ink-subtle tabular-nums">
                      更新于 {formatTimeShort(tr.modified_at)}
                    </p>
                  </div>
                {/each}
              </div>
            {/if}
          {/if}
        {/if}
      </div>

      <!-- Quick Folders & Recent Log Diagnostics Panel -->
      <div class="rounded-xl border border-border bg-panel-alt/45 p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Layers class="h-4 w-4 text-accent shrink-0" />
            <h3 class="text-sm font-semibold text-ink">快捷目录与最近日志诊断</h3>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onclick={() => handleReadRecentLog(false)}
              disabled={busyReadLog}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <Stethoscope class="h-3.5 w-3.5 text-accent" />
              <span>{busyReadLog ? "读取诊断中…" : "读取最近运行日志与中文诊断"}</span>
            </button>
            {#if recentLog}
              <button
                type="button"
                onclick={() => (logExpanded = !logExpanded)}
                aria-expanded={logExpanded}
                class="ld-btn-ghost inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-[11px] font-medium cursor-pointer"
              >
                {#if logExpanded}
                  <ChevronUp class="h-3.5 w-3.5" />
                  <span>收起日志</span>
                {:else}
                  <ChevronDown class="h-3.5 w-3.5" />
                  <span>展开日志</span>
                {/if}
              </button>
            {/if}
          </div>
        </div>

        <!-- 5 Quick Open Folder Buttons -->
        <div class="flex flex-wrap items-center gap-1.5">
          {#each [
            { kind: "game" as const, label: "游戏目录" },
            { kind: "saves" as const, label: "存档目录" },
            { kind: "backups" as const, label: "备份目录" },
            { kind: "logs" as const, label: "日志目录" },
            { kind: "runtime" as const, label: "运行器目录" },
          ] as btn (btn.kind)}
            <button
              type="button"
              onclick={() => handleOpenFolder(btn.kind)}
              disabled={busyOpenFolder !== null}
              class="ld-btn-ghost inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px] font-medium cursor-pointer disabled:opacity-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-accent" />
              <span>{busyOpenFolder === btn.kind ? "打开中…" : btn.label}</span>
            </button>
          {/each}
        </div>

        <!-- Collapsible Recent Log Viewer & Chinese Diagnosis -->
        {#if recentLog && logExpanded}
          <div class="rounded-xl border border-border bg-panel p-3 space-y-2.5 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2 text-[10px] font-mono text-ink-subtle">
              <span class="truncate" title={recentLog.log_path ?? ""}>
                {recentLog.file_name ?? "未找到日志文件"}
                {#if recentLog.modified_at}
                  · {formatTimeShort(recentLog.modified_at)}
                {/if}
              </span>
              <span class="shrink-0 tabular-nums">
                {recentLog.line_count} 行{recentLog.truncated ? "（已截断尾部）" : ""}
              </span>
            </div>

            {#if recentLog.diagnosis}
              <div class="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 space-y-1.5">
                <div class="flex items-start gap-2 text-[11px] text-ink">
                  <Stethoscope class="h-3.5 w-3.5 text-warn shrink-0 mt-0.5" />
                  <div class="space-y-0.5 min-w-0">
                    <p class="font-semibold text-warn">自动中文病因诊断</p>
                    <p class="leading-relaxed">{recentLog.diagnosis}</p>
                  </div>
                </div>
                {#if logDiagNeedsFuse || logDiagNeedsPerm}
                  <div class="flex flex-wrap items-center gap-1.5 pl-5">
                    {#if logDiagNeedsFuse && !hub?.use_extract_and_run}
                      <button
                        type="button"
                        onclick={() => handleRepairPermissions(true)}
                        disabled={busyRepair}
                        class="ld-btn-pri rounded-md px-2.5 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                      >
                        开启 FUSE 免挂载兜底
                      </button>
                    {/if}
                    {#if logDiagNeedsPerm}
                      <button
                        type="button"
                        onclick={() => handleRepairPermissions(null)}
                        disabled={busyRepair}
                        class="ld-btn-pri rounded-md px-2.5 py-1 text-[10px] font-medium cursor-pointer disabled:opacity-50"
                      >
                        修复运行权限与脚本
                      </button>
                    {/if}
                  </div>
                {/if}
              </div>
            {:else if recentLog.content}
              <div class="inline-flex items-center gap-1.5 rounded-md border border-emerald-500/25 bg-emerald-500/10 px-2 py-0.5 text-[10px] text-ok">
                <CheckCircle2 class="h-3 w-3" />
                <span>最近日志尾部未检出已知启动报错特征</span>
              </div>
            {/if}

            {#if recentLog.content}
              <pre class="max-h-56 overflow-auto rounded-lg border border-border bg-panel-alt p-2.5 font-mono text-[10px] text-ink-muted whitespace-pre-wrap break-all">{recentLog.content}</pre>
            {:else}
              <p class="text-[11px] text-ink-subtle">日志目录中暂无日志内容。</p>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>
