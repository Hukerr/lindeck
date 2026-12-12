import { invoke } from "@tauri-apps/api/core";
import {
  chmodAppimageExecutable,
  getFileFinderBootstrap,
  isTauriRuntime,
  openFileDefault,
  revealInFileManager,
  searchFiles as apiSearchFiles,
} from "./api";
import type {
  ArchiveEntryInfo,
  ArchiveInspection,
  BreadcrumbSegment,
  CompressArchiveFormat,
  CompressArchiveResult,
  DirectoryListing,
  EntryProperties,
  ExplorerSortKey,
  ExtractArchiveMode,
  ExtractArchiveResult,
  FileEntry,
  FileOpResult,
  FileSearchRequest,
  FileSearchResponse,
  TextFilePreview,
  TrashResult,
  VirtualDrive,
} from "./explorer_types";

export {
  chmodAppimageExecutable,
  getFileFinderBootstrap,
  isTauriRuntime,
  openFileDefault,
  revealInFileManager,
};

// ==================== Shared Helpers ====================

const PREVIEWABLE_EXTS = new Set([
  "txt",
  "ini",
  "cfg",
  "conf",
  "json",
  "toml",
  "md",
  "markdown",
  "log",
  "sh",
  "bash",
  "zsh",
  "desktop",
  "vdf",
  "acf",
  "yaml",
  "yml",
  "xml",
  "csv",
  "env",
  "properties",
  "service",
  "rules",
  "list",
  "rc",
]);

const PREVIEWABLE_EXACT = new Set([
  "readme",
  "license",
  "makefile",
  "dockerfile",
  ".bashrc",
  ".profile",
  ".zshrc",
  ".bash_profile",
  ".gitconfig",
]);

export function isPreviewableTextFile(name: string): boolean {
  const lower = name.trim().toLowerCase();
  if (!lower) return false;
  if (PREVIEWABLE_EXACT.has(lower)) return true;
  const dot = lower.lastIndexOf(".");
  if (dot <= 0 || dot === lower.length - 1) return false;
  return PREVIEWABLE_EXTS.has(lower.slice(dot + 1));
}

const ARCHIVE_SUFFIXES = [
  ".tar.gz",
  ".tar.xz",
  ".tar.bz2",
  ".tar.zst",
  ".tgz",
  ".txz",
  ".tbz2",
  ".tzst",
  ".tar",
  ".zip",
  ".7z",
  ".rar",
];

export function isSupportedArchiveName(name: string): boolean {
  const lower = name.trim().toLowerCase();
  return ARCHIVE_SUFFIXES.some((suf) => lower.endsWith(suf) && lower.length > suf.length);
}

export function stripArchiveExtension(name: string): string {
  const trimmed = name.trim();
  const lower = trimmed.toLowerCase();
  for (const suf of ARCHIVE_SUFFIXES) {
    if (lower.endsWith(suf) && trimmed.length > suf.length) {
      return trimmed.slice(0, trimmed.length - suf.length);
    }
  }
  return trimmed || "解压文件";
}

export function archiveFormatLabel(name: string): string | null {
  const lower = name.trim().toLowerCase();
  if (lower.endsWith(".tar.gz") || lower.endsWith(".tgz")) return "TAR.GZ";
  if (lower.endsWith(".tar.xz") || lower.endsWith(".txz")) return "TAR.XZ";
  if (lower.endsWith(".tar.bz2") || lower.endsWith(".tbz2")) return "TAR.BZ2";
  if (lower.endsWith(".tar.zst") || lower.endsWith(".tzst")) return "TAR.ZST";
  if (lower.endsWith(".tar")) return "TAR";
  if (lower.endsWith(".zip")) return "ZIP";
  if (lower.endsWith(".7z")) return "7Z";
  if (lower.endsWith(".rar")) return "RAR";
  return null;
}

// ==================== Stateful Preview-Mode Virtual Filesystem ====================

interface MockVfsNode {
  path: string;
  is_dir: boolean;
  size_bytes: number;
  modified_ts: number;
  is_executable?: boolean;
  content?: string;
}

const MOCK_HOME = "/home/deck";
const MOCK_SD = "/run/media/mmcblk0p1";

const MOCK_DRIVES: VirtualDrive[] = [
  {
    letter: "C:",
    label: "用户主盘 (内置 SSD)",
    subtitle: "内置存储 · 相当于 Windows C 盘",
    path: MOCK_HOME,
    kind: "ssd",
    total_bytes: 472_000_000_000,
    used_bytes: 318_400_000_000,
    available_bytes: 153_600_000_000,
    usage_pct: 67.5,
    is_removable: false,
  },
  {
    letter: "D:",
    label: "microSD 卡 (mmcblk0p1)",
    subtitle: "microSD 扩展卡 · 外置盘",
    path: MOCK_SD,
    kind: "microsd",
    total_bytes: 511_000_000_000,
    used_bytes: 389_200_000_000,
    available_bytes: 121_800_000_000,
    usage_pct: 76.2,
    is_removable: true,
  },
];

const NOW_SEC = Math.floor(Date.now() / 1000);

function seedPreviewVfs(): Map<string, MockVfsNode> {
  const map = new Map<string, MockVfsNode>();

  const addDir = (p: string, minsAgo = 60) => {
    const clean = normalizePosix(p);
    const parts = clean.split("/").filter(Boolean);
    let acc = "";
    for (const seg of parts) {
      acc += "/" + seg;
      if (!map.has(acc)) {
        map.set(acc, {
          path: acc,
          is_dir: true,
          size_bytes: 0,
          modified_ts: NOW_SEC - minsAgo * 60,
        });
      }
    }
  };

  const addFile = (
    p: string,
    sizeBytes: number,
    minsAgo: number,
    opts?: { executable?: boolean; content?: string },
  ) => {
    const clean = normalizePosix(p);
    const parent = parentOf(clean);
    if (parent) addDir(parent, minsAgo + 5);
    const content = opts?.content;
    map.set(clean, {
      path: clean,
      is_dir: false,
      size_bytes: content != null ? new TextEncoder().encode(content).length : sizeBytes,
      modified_ts: NOW_SEC - minsAgo * 60,
      is_executable: opts?.executable ?? false,
      content,
    });
  };

  // Home root & standard folders
  addDir("/home/deck/Downloads", 5);
  addDir("/home/deck/Desktop", 30);
  addDir("/home/deck/Documents", 90);
  addDir("/home/deck/Pictures", 120);
  addDir("/home/deck/Applications", 45);
  addDir("/home/deck/Videos", 360);
  addDir("/home/deck/.local/share/Trash/files", 60);
  addDir("/home/deck/.local/share/Trash/info", 60);

  // Hidden home config
  addFile("/home/deck/.bashrc", 0, 1440, {
    content: `# SteamOS Deck user shell profile\nexport EDITOR=nano\nexport PATH="$HOME/Applications:$PATH"\nalias ll='ls -la --color=auto'\n`,
  });

  // Downloads (Default landing folder)
  addDir("/home/deck/Downloads/Mods", 12);
  addFile("/home/deck/Downloads/Mods/wukong_fps_boost.ini", 0, 12, {
    content: `[/Script/Engine.RendererSettings]\nr.VolumetricFog=0\nr.Shadow.MaxResolution=1024\nr.Lumen.Reflections.Allow=0\nr.Tonemapper.Sharpen=0.6\n\n[SteamDeckPreset]\nTargetFPS=45\nRefreshRateHz=90\nTDPWatts=12\n`,
  });
  addFile("/home/deck/Downloads/Mods/README.md", 0, 18, {
    content: `# 黑神话：悟空 Steam Deck 45Hz 帧数优化包\n\n## 安装步骤\n1. 复制 \`wukong_fps_boost.ini\` 内容到游戏配置目录中的 \`Engine.ini\`\n2. 路径：\`C: 用户主盘 › .local › share › Steam › steamapps › common › BlackMythWukong\`\n3. 在游戏内开启 FSR 3 质量模式 + 90Hz/45fps 锁帧。\n`,
  });

  addFile("/home/deck/Downloads/LinDeck-0.3.1-x86_64.AppImage", 82_400_000, 6, {
    executable: false,
  });
  addFile("/home/deck/Downloads/Wukong_Performance_Mod_v2.zip", 164_500_000, 28);
  addFile("/home/deck/Downloads/GE-Proton9-25.tar.gz", 428_000_000, 35);
  addFile("/home/deck/Downloads/Engine.ini", 0, 15, {
    content: `; Steam Deck OLED 推荐画质微调配置\n[/Script/Engine.RendererSettings]\nr.ScreenPercentage=75\nr.AmbientOcclusionLevels=1\nr.BloomQuality=2\nr.MotionBlurQuality=0\nr.DefaultFeature.AntiAliasing=2\n\n[SystemSettings]\nfx.Niagara.QualityLevel=1\nsg.ShadowQuality=1\nsg.PostProcessQuality=2\n`,
  });
  addFile("/home/deck/Downloads/deck_notes.txt", 0, 42, {
    content: `Steam Deck 桌面模式日常备忘\n============================\n- 按 Steam + X 调出屏幕虚拟键盘\n- 刚下载的 .AppImage 点一下「赋权运行」即可直接启动\n- microSD 卡已映射为 D 盘，无需手输 /run/media/mmcblk0p1\n- 删除的文件默认进入系统回收站，不会直接永久清空\n`,
  });
  addFile("/home/deck/Downloads/proton_tweaks.json", 0, 58, {
    content: JSON.stringify(
      {
        profile: "Steam Deck OLED 90Hz",
        proton_version: "GE-Proton9-25",
        env: {
          DXVK_ASYNC: "1",
          PROTON_ENABLE_NVAPI: "0",
          WINE_FULLSCREEN_FSR: "1",
        },
        games: ["Black Myth: Wukong", "ELDEN RING"],
      },
      null,
      2,
    ),
  });
  addFile("/home/deck/Downloads/.download_cache", 0, 240, {
    content: `# Hidden download cache metadata\nlast_sync=2026-12-12T02:10:00Z\nentries=4\n`,
  });

  // Desktop
  addFile("/home/deck/Desktop/LinDeck.desktop", 0, 95, {
    content: `[Desktop Entry]\nType=Application\nName=LinDeck 系统控制中心\nComment=SteamOS 桌面模式原生系统管家\nExec=/home/deck/Applications/LinDeck.AppImage\nIcon=utilities-system-monitor\nTerminal=false\nCategories=System;Utility;\n`,
  });
  addFile("/home/deck/Desktop/Steam.desktop", 0, 600, {
    content: `[Desktop Entry]\nType=Application\nName=Steam\nExec=/usr/bin/steam-runtime %U\nIcon=steam\n`,
  });
  addFile("/home/deck/Desktop/快捷键说明.md", 0, 180, {
    content: `# LinDeck 内置文件管理器快捷键\n\n- **双击文件夹**：直接在 LinDeck 内部进入\n- **F2**：重命名当前选中项\n- **Delete**：安全移入回收站\n- **Ctrl+C / Ctrl+X / Ctrl+V**：跨盘复制、剪切与粘贴\n- **Backspace**：返回上一级目录\n`,
  });

  // Documents
  addFile("/home/deck/Documents/SteamDeck_优化清单.md", 0, 320, {
    content: `# Steam Deck 桌面优化清单\n\n1. 定期清理已卸载游戏的孤立 Proton 前缀\n2. 给新下载的 AppImage 一键赋权运行\n3. 游戏存档集中在模拟 C 盘 \`users/steamuser/\`\n`,
  });
  addFile("/home/deck/Documents/proton_launch_options.txt", 0, 410, {
    content: `# 常用 Steam 启动项参考\nMANGOHUD=1 %command%\nPROTON_USE_WINED3D=0 DXVK_HUD=fps %command%\nLANG=zh_CN.UTF-8 %command%\n`,
  });

  // Pictures
  addFile("/home/deck/Pictures/SteamDeck_HDR_Capture_01.png", 4_850_000, 125);
  addFile("/home/deck/Pictures/EldenRing_Boss_Victory.png", 6_120_000, 310);

  // Applications
  addFile("/home/deck/Applications/LinDeck.AppImage", 81_900_000, 180, {
    executable: true,
  });
  addFile("/home/deck/Applications/ProtonUp-Qt-2.10.AppImage", 54_200_000, 75, {
    executable: false,
  });

  // Steam Built-in SSD Library & Saves
  addFile(
    "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong/b1/Saved/Config/Windows/Engine.ini",
    0,
    55,
    {
      content: `[/Script/Engine.RendererSettings]\nr.Fog=1\nr.ShadowQuality=2\nr.PostProcessAAQuality=4\n`,
    },
  );
  addFile(
    "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong/b1.exe",
    142_800_000,
    1800,
  );
  addFile(
    "/home/deck/.local/share/Steam/steamapps/compatdata/2358720/pfx/drive_c/users/steamuser/AppData/Local/b1/Saved/SaveGames/ArchiveSaveFile.sav",
    12_480_000,
    40,
  );
  addDir(
    "/home/deck/.local/share/Steam/steamapps/compatdata/2358720/pfx/drive_c/users/steamuser/Documents",
    200,
  );
  addFile(
    "/home/deck/.local/share/Steam/userdata/100001/760/remote/1245620/screenshots/20260401_elden.jpg",
    3_420_000,
    240,
  );

  // Discover Flatpak AppData
  addDir("/home/deck/.var/app/org.mozilla.firefox/config", 400);
  addDir("/home/deck/.var/app/net.davidotek.pupgui2/data", 400);

  // D: microSD Card
  addFile(
    "/run/media/mmcblk0p1/steamapps/common/ELDEN RING/Game/eldenring.exe",
    94_200_000,
    2400,
  );
  addFile(
    "/run/media/mmcblk0p1/steamapps/common/ELDEN RING/Game/modengine2_config.toml",
    0,
    80,
    {
      content: `[modengine]\ndebug = false\nexternal_dlls = []\n\n[extension.mod_loader]\nenabled = true\nloose_params = false\nmods = [\n  { enabled = true, name = "seamlesscoop", path = "mod/seamless" }\n]\n`,
    },
  );
  addFile(
    "/run/media/mmcblk0p1/steamapps/compatdata/1245620/pfx/drive_c/users/steamuser/AppData/Roaming/EldenRing/ER0000.sl2",
    28_672_000,
    30,
  );
  addFile("/run/media/mmcblk0p1/Emulation/RetroDeck_ROM_Archive.7z", 1_920_000_000, 1440);
  addFile("/run/media/mmcblk0p1/Games_Backup/shader_tuning.cfg", 0, 110, {
    content: `# microSD Shader & Frame Pacing Notes\nfps_limit=40\ntearing_allowed=false\nhalf_rate_shading=false\n`,
  });

  return map;
}

const mockVfs = seedPreviewVfs();

function normalizePosix(raw: string): string {
  const trimmed = raw.trim().replace(/\\/g, "/");
  let expanded = trimmed;
  if (expanded === "" || expanded === "~") {
    expanded = MOCK_HOME;
  } else if (expanded.startsWith("~/")) {
    expanded = MOCK_HOME + expanded.slice(1);
  }
  const parts = expanded.split("/");
  const stack: string[] = [];
  for (const part of parts) {
    if (!part || part === ".") continue;
    if (part === "..") {
      stack.pop();
    } else {
      stack.push(part);
    }
  }
  return "/" + stack.join("/");
}

function parentOf(p: string): string | null {
  const clean = normalizePosix(p);
  if (clean === "/") return null;
  const idx = clean.lastIndexOf("/");
  if (idx <= 0) return "/";
  return clean.slice(0, idx);
}

function baseNameOf(p: string): string {
  const clean = normalizePosix(p);
  if (clean === "/") return "/";
  const idx = clean.lastIndexOf("/");
  return clean.slice(idx + 1);
}

function classifyMockFile(name: string, isDir: boolean): [string, string] {
  if (isDir) return ["folder", ""];
  const lower = name.toLowerCase();
  if (lower.endsWith(".appimage")) return ["appimage", "appimage"];
  const dot = lower.lastIndexOf(".");
  const ext = dot > 0 ? lower.slice(dot + 1) : "";
  switch (ext) {
    case "zip":
    case "7z":
    case "rar":
    case "tar":
    case "gz":
    case "xz":
    case "zst":
    case "bz2":
    case "tgz":
    case "txz":
    case "tbz2":
    case "tzst":
      return ["archive", ext];
    case "sav":
    case "save":
    case "sl2":
    case "dat":
    case "ini":
    case "cfg":
    case "conf":
    case "toml":
    case "json":
    case "xml":
    case "vdf":
    case "acf":
    case "yaml":
    case "yml":
      return ["save", ext];
    case "png":
    case "jpg":
    case "jpeg":
    case "webp":
    case "gif":
    case "svg":
      return ["image", ext];
    case "mp4":
    case "mkv":
    case "webm":
    case "mov":
      return ["video", ext];
    case "pdf":
    case "txt":
    case "md":
    case "log":
    case "csv":
      return ["doc", ext];
    case "sh":
    case "desktop":
    case "exe":
    case "bin":
      return ["executable", ext];
    default:
      return ["other", ext];
  }
}

function mockLocationBadge(p: string): string {
  if (p.startsWith("/run/media/") || p.startsWith("/media/")) return "microSD / 外置盘";
  if (p.startsWith(MOCK_HOME + "/")) {
    const first = p.slice(MOCK_HOME.length + 1).split("/")[0];
    const map: Record<string, string> = {
      Downloads: "下载",
      Desktop: "桌面",
      Documents: "文档",
      Pictures: "图片",
      Videos: "视频",
      Applications: "本地应用",
      ".local": "Steam / 应用数据",
      ".var": "Flatpak 数据",
    };
    return map[first] ?? "主目录";
  }
  if (p === MOCK_HOME) return "主目录";
  return "系统路径";
}

function nodeToFileEntry(node: MockVfsNode): FileEntry {
  const name = baseNameOf(node.path);
  const [category, extension] = classifyMockFile(name, node.is_dir);
  const isExec = !node.is_dir && Boolean(node.is_executable);
  return {
    name,
    path: node.path,
    parent_dir: parentOf(node.path) ?? "/",
    is_dir: node.is_dir,
    size_bytes: node.is_dir ? 0 : node.size_bytes,
    modified_at: new Date(node.modified_ts * 1000).toISOString(),
    modified_ts: node.modified_ts,
    category,
    extension,
    location_badge: mockLocationBadge(node.path),
    is_executable: isExec,
    needs_chmod_x: category === "appimage" && !isExec,
  };
}

function mockBuildBreadcrumbs(path: string): BreadcrumbSegment[] {
  const clean = normalizePosix(path);
  const homeChildLabels: Record<string, string> = {
    Downloads: "下载",
    Desktop: "桌面",
    Documents: "文档",
    Pictures: "图片",
    Videos: "视频",
    Music: "音乐",
    Applications: "本地软件",
  };

  if (clean === MOCK_SD || clean.startsWith(MOCK_SD + "/")) {
    const out: BreadcrumbSegment[] = [{ label: "D: mmcblk0p1", path: MOCK_SD }];
    const rel = clean.slice(MOCK_SD.length).split("/").filter(Boolean);
    let cur = MOCK_SD;
    for (const seg of rel) {
      cur = `${cur}/${seg}`;
      out.push({ label: seg, path: cur });
    }
    return out;
  }

  if (clean === MOCK_HOME || clean.startsWith(MOCK_HOME + "/")) {
    const out: BreadcrumbSegment[] = [{ label: "C: 用户主盘", path: MOCK_HOME }];
    const rel = clean.slice(MOCK_HOME.length).split("/").filter(Boolean);
    let cur = MOCK_HOME;
    rel.forEach((seg, idx) => {
      cur = `${cur}/${seg}`;
      out.push({ label: idx === 0 ? (homeChildLabels[seg] ?? seg) : seg, path: cur });
    });
    return out;
  }

  const segs = clean.split("/").filter(Boolean);
  const out: BreadcrumbSegment[] = [{ label: "根目录 (/)", path: "/" }];
  let cur = "";
  for (const seg of segs) {
    cur += "/" + seg;
    out.push({ label: seg, path: cur });
  }
  return out;
}

const MOCK_FORBIDDEN = [
  "/usr",
  "/bin",
  "/sbin",
  "/lib",
  "/etc",
  "/boot",
  "/proc",
  "/sys",
  "/dev",
];

function mockAssertWritable(p: string, allowHomeRoot: boolean): string {
  const clean = normalizePosix(p);
  if (
    clean === "/" ||
    MOCK_FORBIDDEN.some((pre) => clean === pre || clean.startsWith(pre + "/"))
  ) {
    throw new Error(`禁止修改受保护的系统路径：${clean}`);
  }
  if (!allowHomeRoot && (clean === MOCK_HOME || clean === MOCK_SD)) {
    throw new Error(`禁止删除、移动或重命名根目录：${clean}`);
  }
  return clean;
}

function validateName(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) throw new Error("名称不能为空");
  if (
    trimmed === "." ||
    trimmed === ".." ||
    trimmed.includes("..") ||
    trimmed.includes("/") ||
    trimmed.includes("\\") ||
    trimmed.includes("\0")
  ) {
    throw new Error("名称不能包含路径分隔符 (/、\\)、.. 或控制字符");
  }
  return trimmed;
}

function mockResolveCollision(destDir: string, origName: string, isDir: boolean): string {
  const direct = `${destDir}/${origName}`;
  if (!mockVfs.has(direct)) return direct;
  let stem = origName;
  let ext = "";
  if (!isDir) {
    const dot = origName.lastIndexOf(".");
    if (dot > 0 && dot < origName.length - 1) {
      stem = origName.slice(0, dot);
      ext = origName.slice(dot);
    }
  }
  for (let i = 1; i < 999; i += 1) {
    const cand = `${destDir}/${stem} (${i})${ext}`;
    if (!mockVfs.has(cand)) return cand;
  }
  return `${destDir}/${stem} (${Date.now()})${ext}`;
}

// ==================== Unified Explorer API (Tauri IPC + Preview VFS) ====================

export async function explorerVirtualDrives(): Promise<VirtualDrive[]> {
  if (isTauriRuntime()) return invoke("explorer_virtual_drives");
  return MOCK_DRIVES.map((d) => ({ ...d }));
}

export async function explorerListDir(
  path: string,
  includeHidden = false,
  sortBy: ExplorerSortKey = "name",
  sortDesc = false,
): Promise<DirectoryListing> {
  if (isTauriRuntime()) {
    return invoke("explorer_list_dir", { path, includeHidden, sortBy, sortDesc });
  }
  const clean = normalizePosix(path);
  const target = mockVfs.get(clean);
  if (!target) {
    throw new Error(`目录不存在：${clean}`);
  }
  if (!target.is_dir) {
    throw new Error(`目标不是文件夹：${clean}`);
  }

  const entries: FileEntry[] = [];
  let folderCount = 0;
  let fileCount = 0;
  let totalSize = 0;

  for (const node of mockVfs.values()) {
    if (node.path === clean) continue;
    if (parentOf(node.path) !== clean) continue;
    const name = baseNameOf(node.path);
    if (!includeHidden && name.startsWith(".")) continue;
    const entry = nodeToFileEntry(node);
    if (entry.is_dir) folderCount += 1;
    else {
      fileCount += 1;
      totalSize += entry.size_bytes;
    }
    entries.push(entry);
  }

  entries.sort((a, b) => {
    if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
    let cmp = 0;
    if (sortBy === "size") cmp = a.size_bytes - b.size_bytes;
    else if (sortBy === "modified") cmp = a.modified_ts - b.modified_ts;
    else if (sortBy === "type") cmp = a.extension.localeCompare(b.extension);
    if (cmp === 0) cmp = a.name.toLowerCase().localeCompare(b.name.toLowerCase());
    return sortDesc ? -cmp : cmp;
  });

  const breadcrumbs = mockBuildBreadcrumbs(clean);
  const parentPath = parentOf(clean);
  return {
    current_path: clean,
    display_path: breadcrumbs.map((b) => b.label).join(" › "),
    parent_path: parentPath,
    can_go_up: parentPath !== null,
    breadcrumbs,
    entries,
    folder_count: folderCount,
    file_count: fileCount,
    total_size_bytes: totalSize,
  };
}

export async function explorerMkdir(parentDir: string, folderName: string): Promise<FileEntry> {
  if (isTauriRuntime()) {
    return invoke("explorer_mkdir", { parentDir, folderName });
  }
  const cleanParent = mockAssertWritable(parentDir, true);
  const cleanName = validateName(folderName);
  const parentNode = mockVfs.get(cleanParent);
  if (!parentNode || !parentNode.is_dir) {
    throw new Error(`父目录不存在：${cleanParent}`);
  }
  const full = `${cleanParent}/${cleanName}`;
  if (mockVfs.has(full)) {
    throw new Error(`同名文件或文件夹已存在：${cleanName}`);
  }
  const node: MockVfsNode = {
    path: full,
    is_dir: true,
    size_bytes: 0,
    modified_ts: Math.floor(Date.now() / 1000),
  };
  mockVfs.set(full, node);
  return nodeToFileEntry(node);
}

export async function explorerRename(targetPath: string, newName: string): Promise<FileEntry> {
  if (isTauriRuntime()) {
    return invoke("explorer_rename", { targetPath, newName });
  }
  const cleanTarget = mockAssertWritable(targetPath, false);
  const cleanName = validateName(newName);
  const node = mockVfs.get(cleanTarget);
  if (!node) throw new Error(`找不到目标：${cleanTarget}`);

  const parent = parentOf(cleanTarget);
  if (!parent) throw new Error("无法确定父目录");
  const dest = `${parent}/${cleanName}`;
  if (dest === cleanTarget) return nodeToFileEntry(node);
  if (mockVfs.has(dest)) throw new Error(`目标名称已存在：${cleanName}`);

  const prefix = cleanTarget + "/";
  const toMove = Array.from(mockVfs.values()).filter(
    (n) => n.path === cleanTarget || n.path.startsWith(prefix),
  );
  for (const item of toMove) {
    mockVfs.delete(item.path);
  }
  const nowSec = Math.floor(Date.now() / 1000);
  for (const item of toMove) {
    const nextPath = item.path === cleanTarget ? dest : dest + item.path.slice(cleanTarget.length);
    mockVfs.set(nextPath, {
      ...item,
      path: nextPath,
      modified_ts: item.path === cleanTarget ? nowSec : item.modified_ts,
    });
  }
  return nodeToFileEntry(mockVfs.get(dest)!);
}

export async function explorerCopyMove(
  sources: string[],
  destDir: string,
  isMove: boolean,
): Promise<FileOpResult> {
  if (isTauriRuntime()) {
    return invoke("explorer_copy_move", { sources, destDir, isMove });
  }
  if (sources.length === 0) throw new Error("未选择任何源文件");
  const cleanDest = mockAssertWritable(destDir, true);
  const destNode = mockVfs.get(cleanDest);
  if (!destNode || !destNode.is_dir) throw new Error(`目标文件夹不存在：${cleanDest}`);

  const succeeded: FileEntry[] = [];
  const skipped: string[] = [];
  const errors: string[] = [];
  let totalBytes = 0;

  for (const rawSrc of sources) {
    const cleanSrc = isMove ? mockAssertWritable(rawSrc, false) : normalizePosix(rawSrc);
    const srcNode = mockVfs.get(cleanSrc);
    if (!srcNode) {
      errors.push(`找不到源项目：${cleanSrc}`);
      continue;
    }
    if (srcNode.is_dir && (cleanDest === cleanSrc || cleanDest.startsWith(cleanSrc + "/"))) {
      throw new Error(
        `不能将文件夹「${baseNameOf(cleanSrc)}」${isMove ? "移动" : "复制"}到自身或其子目录中`,
      );
    }
    if (isMove && parentOf(cleanSrc) === cleanDest) {
      skipped.push(baseNameOf(cleanSrc));
      continue;
    }

    const finalDest = mockResolveCollision(cleanDest, baseNameOf(cleanSrc), srcNode.is_dir);
    const prefix = cleanSrc + "/";
    const subtree = Array.from(mockVfs.values()).filter(
      (n) => n.path === cleanSrc || n.path.startsWith(prefix),
    );
    const nowSec = Math.floor(Date.now() / 1000);

    for (const item of subtree) {
      const nextPath =
        item.path === cleanSrc ? finalDest : finalDest + item.path.slice(cleanSrc.length);
      if (!item.is_dir) totalBytes += item.size_bytes;
      mockVfs.set(nextPath, {
        ...item,
        path: nextPath,
        modified_ts: nowSec,
      });
    }
    if (isMove) {
      for (const item of subtree) {
        mockVfs.delete(item.path);
      }
    }
    succeeded.push(nodeToFileEntry(mockVfs.get(finalDest)!));
  }

  return {
    operation: isMove ? "move" : "copy",
    succeeded,
    skipped,
    errors,
    total_bytes: totalBytes,
  };
}

export async function explorerTrash(paths: string[]): Promise<TrashResult> {
  if (isTauriRuntime()) {
    return invoke("explorer_trash", { paths });
  }
  if (paths.length === 0) throw new Error("未选择要移入回收站的项目");

  const cleaned = paths.map((p) => mockAssertWritable(p, false));
  const trashedPaths: string[] = [];
  for (const p of cleaned) {
    const node = mockVfs.get(p);
    if (!node) throw new Error(`找不到项目：${p}`);
    const prefix = p + "/";
    for (const key of Array.from(mockVfs.keys())) {
      if (key === p || key.startsWith(prefix)) {
        mockVfs.delete(key);
      }
    }
    trashedPaths.push(p);
  }
  return {
    trashed_count: trashedPaths.length,
    trashed_paths: trashedPaths,
    trash_dir: "/home/deck/.local/share/Trash",
    errors: [],
  };
}

export async function explorerPreviewText(
  path: string,
  maxBytes = 65536,
): Promise<TextFilePreview> {
  if (isTauriRuntime()) {
    return invoke("explorer_preview_text", { path, maxBytes });
  }
  const clean = normalizePosix(path);
  const node = mockVfs.get(clean);
  if (!node) throw new Error(`文件不存在：${clean}`);
  if (node.is_dir) throw new Error("仅支持预览普通文本文件，无法预览文件夹");
  const name = baseNameOf(clean);
  if (!isPreviewableTextFile(name)) {
    throw new Error("不支持该二进制格式的纯文本预览，可点击「外部打开」或「赋权运行」");
  }
  const raw = node.content ?? `# ${name}\n(空文本文件)\n`;
  const limit = Math.max(512, Math.min(65536, maxBytes || 65536));
  const truncated = raw.length > limit;
  const content = truncated ? raw.slice(0, limit) : raw;
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : "txt";
  return {
    path: clean,
    name,
    extension: ext,
    content,
    size_bytes: node.size_bytes,
    truncated,
    line_count: content ? content.split("\n").length : 0,
  };
}

export async function explorerChmodAppimage(path: string, launch: boolean): Promise<string> {
  const msg = await chmodAppimageExecutable(path, launch);
  if (!isTauriRuntime()) {
    const node = mockVfs.get(normalizePosix(path));
    if (node) {
      node.is_executable = true;
    }
  }
  return msg;
}

// ==================== Windows-Style Archive & Properties API ====================

function mockArchiveEntriesFor(name: string): {
  entries: ArchiveEntryInfo[];
  singleRoot: string | null;
} {
  const lower = name.toLowerCase();
  if (lower.includes("proton")) {
    return {
      singleRoot: "GE-Proton9-25",
      entries: [
        { path: "GE-Proton9-25/", name: "GE-Proton9-25", is_dir: true, size_bytes: 0, depth: 0 },
        { path: "GE-Proton9-25/proton", name: "proton", is_dir: false, size_bytes: 64_512, depth: 1 },
        { path: "GE-Proton9-25/compatibilitytool.vdf", name: "compatibilitytool.vdf", is_dir: false, size_bytes: 682, depth: 1 },
        { path: "GE-Proton9-25/files/", name: "files", is_dir: true, size_bytes: 0, depth: 1 },
        { path: "GE-Proton9-25/files/bin/wine64", name: "wine64", is_dir: false, size_bytes: 28_400_000, depth: 3 },
        { path: "GE-Proton9-25/files/lib64/dxvk/d3d11.dll", name: "d3d11.dll", is_dir: false, size_bytes: 4_120_000, depth: 4 },
      ],
    };
  }
  if (lower.includes("wukong")) {
    return {
      singleRoot: null,
      entries: [
        { path: "Engine.ini", name: "Engine.ini", is_dir: false, size_bytes: 2_048, depth: 0 },
        { path: "README_中文安装说明.txt", name: "README_中文安装说明.txt", is_dir: false, size_bytes: 1_536, depth: 0 },
        { path: "Paks/", name: "Paks", is_dir: true, size_bytes: 0, depth: 0 },
        { path: "Paks/Wukong_Deck45FPS_P.pak", name: "Wukong_Deck45FPS_P.pak", is_dir: false, size_bytes: 162_400_000, depth: 1 },
        { path: "Paks/ShaderPreset.json", name: "ShaderPreset.json", is_dir: false, size_bytes: 4_200, depth: 1 },
      ],
    };
  }
  const stem = stripArchiveExtension(name);
  return {
    singleRoot: stem,
    entries: [
      { path: `${stem}/`, name: stem, is_dir: true, size_bytes: 0, depth: 0 },
      { path: `${stem}/README.txt`, name: "README.txt", is_dir: false, size_bytes: 1_024, depth: 1 },
      { path: `${stem}/config.ini`, name: "config.ini", is_dir: false, size_bytes: 512, depth: 1 },
    ],
  };
}

export async function explorerInspectArchive(path: string): Promise<ArchiveInspection> {
  if (isTauriRuntime()) {
    return invoke("explorer_inspect_archive", { path });
  }
  const clean = normalizePosix(path);
  const node = mockVfs.get(clean);
  if (!node || node.is_dir) {
    throw new Error(`找不到压缩包：${clean}`);
  }
  const name = baseNameOf(clean);
  const fmt = archiveFormatLabel(name);
  if (!fmt) {
    throw new Error(`暂不支持该压缩格式：${name}`);
  }
  const suggested = stripArchiveExtension(name);
  const { entries, singleRoot } = mockArchiveEntriesFor(name);
  const dirCount = entries.filter((e) => e.is_dir).length;
  const fileCount = entries.length - dirCount;
  const totalUncomp = entries.reduce((acc, e) => acc + e.size_bytes, 0);
  const smartCreate = singleRoot === null;

  return {
    archive_path: clean,
    archive_name: name,
    format: fmt,
    archive_size_bytes: node.size_bytes,
    suggested_folder_name: suggested,
    total_entries: entries.length,
    file_count: fileCount,
    dir_count: dirCount,
    total_uncompressed_bytes: totalUncomp,
    single_root_dir: singleRoot,
    smart_will_create_folder: smartCreate,
    smart_hint: smartCreate
      ? `智能识别：包内包含多个散落顶层项目，「智能解压」将自动新建「${suggested}/」防止弄乱当前目录`
      : `智能识别：包内已含独立顶层文件夹「${singleRoot}」，「智能解压」将直接解出，避免文件夹套娃`,
    entries,
    truncated: false,
    can_extract: true,
    tool_name: "bsdtar",
    missing_tool_hint: null,
  };
}

export async function explorerExtractArchive(
  path: string,
  mode: ExtractArchiveMode,
  customDestDir: string | null = null,
  createSubfolder = true,
): Promise<ExtractArchiveResult> {
  if (isTauriRuntime()) {
    return invoke("explorer_extract_archive", {
      path,
      mode,
      customDestDir,
      createSubfolder,
    });
  }
  const inspect = await explorerInspectArchive(path);
  const baseDest =
    mode === "custom" && customDestDir
      ? mockAssertWritable(customDestDir, true)
      : mockAssertWritable(parentOf(inspect.archive_path) ?? MOCK_HOME, true);

  const shouldCreateSub =
    mode === "smart"
      ? inspect.smart_will_create_folder
      : mode === "subfolder"
        ? true
        : mode === "here"
          ? false
          : createSubfolder;

  const nowSec = Math.floor(Date.now() / 1000);
  let outputDir = baseDest;
  if (shouldCreateSub) {
    outputDir = mockResolveCollision(baseDest, inspect.suggested_folder_name, true);
    mockVfs.set(outputDir, {
      path: outputDir,
      is_dir: true,
      size_bytes: 0,
      modified_ts: nowSec,
    });
  }

  for (const item of inspect.entries) {
    const relClean = item.path.replace(/\/$/, "");
    const full = normalizePosix(`${outputDir}/${relClean}`);
    const parts = full.split("/").filter(Boolean);
    let acc = "";
    for (let i = 0; i < parts.length - 1; i += 1) {
      acc += "/" + parts[i];
      if (!mockVfs.has(acc)) {
        mockVfs.set(acc, { path: acc, is_dir: true, size_bytes: 0, modified_ts: nowSec });
      }
    }
    mockVfs.set(full, {
      path: full,
      is_dir: item.is_dir,
      size_bytes: item.is_dir ? 0 : item.size_bytes,
      modified_ts: nowSec,
      content:
        !item.is_dir && isPreviewableTextFile(item.name)
          ? `# Extracted from ${inspect.archive_name}\n# Entry: ${item.path}\n`
          : undefined,
    });
  }

  const selectPath = shouldCreateSub
    ? outputDir
    : inspect.single_root_dir
      ? normalizePosix(`${outputDir}/${inspect.single_root_dir}`)
      : outputDir;

  return {
    archive_path: inspect.archive_path,
    output_dir: outputDir,
    select_path: selectPath,
    mode_used: mode,
    created_subfolder: shouldCreateSub,
    extracted_count: inspect.total_entries,
    tool_used: "bsdtar",
    elapsed_ms: 42,
  };
}

export async function explorerCompressEntries(
  sources: string[],
  destDir: string,
  archiveName: string,
  format: CompressArchiveFormat,
): Promise<CompressArchiveResult> {
  if (isTauriRuntime()) {
    return invoke("explorer_compress_entries", {
      sources,
      destDir,
      archiveName,
      format,
    });
  }
  if (sources.length === 0) throw new Error("请先选择要压缩的文件或文件夹");
  const cleanDest = mockAssertWritable(destDir, true);
  let cleanName = validateName(archiveName);
  const lower = cleanName.toLowerCase();
  if (format === "zip" && !lower.endsWith(".zip")) cleanName += ".zip";
  if (format === "tar_gz" && !lower.endsWith(".tar.gz") && !lower.endsWith(".tgz")) {
    cleanName += ".tar.gz";
  }

  let totalBytes = 0;
  for (const s of sources) {
    const cleanSrc = normalizePosix(s);
    const prefix = cleanSrc + "/";
    for (const node of mockVfs.values()) {
      if (node.path === cleanSrc || node.path.startsWith(prefix)) {
        if (!node.is_dir) totalBytes += node.size_bytes;
      }
    }
  }
  const finalPath = mockResolveCollision(cleanDest, cleanName, false);
  const compressedSize = Math.max(1024, Math.round(totalBytes * 0.65));
  mockVfs.set(finalPath, {
    path: finalPath,
    is_dir: false,
    size_bytes: compressedSize,
    modified_ts: Math.floor(Date.now() / 1000),
  });

  return {
    output_path: finalPath,
    output_name: baseNameOf(finalPath),
    format: format === "zip" ? "ZIP" : "TAR.GZ",
    source_count: sources.length,
    archive_size_bytes: compressedSize,
    tool_used: format === "zip" ? "zip" : "tar",
    elapsed_ms: 28,
  };
}

export async function explorerEntryProperties(path: string): Promise<EntryProperties> {
  if (isTauriRuntime()) {
    return invoke("explorer_entry_properties", { path });
  }
  const clean = normalizePosix(path);
  const node = mockVfs.get(clean);
  if (!node) throw new Error(`找不到项目：${clean}`);

  const name = baseNameOf(clean);
  const [category, extension] = classifyMockFile(name, node.is_dir);
  const fmt = !node.is_dir ? archiveFormatLabel(name) : null;

  let sizeBytes = node.is_dir ? 0 : node.size_bytes;
  let containedFiles = 0;
  let containedFolders = 0;
  if (node.is_dir) {
    const prefix = clean + "/";
    for (const item of mockVfs.values()) {
      if (!item.path.startsWith(prefix)) continue;
      if (item.is_dir) containedFolders += 1;
      else {
        containedFiles += 1;
        sizeBytes += item.size_bytes;
      }
    }
  }

  const crumbs = mockBuildBreadcrumbs(clean);
  const isExec = !node.is_dir && Boolean(node.is_executable);
  return {
    name,
    path: clean,
    parent_dir: parentOf(clean) ?? "/",
    windows_display_path: crumbs.map((c) => c.label).join(" › "),
    is_dir: node.is_dir,
    is_symlink: false,
    symlink_target: null,
    category,
    extension,
    type_label: node.is_dir
      ? "文件夹"
      : fmt
        ? `${fmt} 压缩包`
        : category === "appimage"
          ? "AppImage 便携程序"
          : extension
            ? `${extension.toUpperCase()} 文件`
            : "文件",
    size_bytes: sizeBytes,
    contained_files: containedFiles,
    contained_folders: containedFolders,
    scan_truncated: false,
    modified_at: new Date(node.modified_ts * 1000).toISOString(),
    created_at: null,
    is_executable: isExec,
    can_toggle_executable: !node.is_dir && (category === "appimage" || category === "executable"),
    permissions_octal: node.is_dir || isExec ? "0755" : "0644",
    permissions_human: node.is_dir || isExec ? "rwxr-xr-x" : "rw-r--r--",
    is_archive: fmt !== null,
    archive_format: fmt,
  };
}

export async function explorerSetExecutable(
  path: string,
  executable: boolean,
): Promise<EntryProperties> {
  if (isTauriRuntime()) {
    return invoke("explorer_set_executable", { path, executable });
  }
  const clean = normalizePosix(path);
  const node = mockVfs.get(clean);
  if (!node || node.is_dir) throw new Error(`找不到文件：${clean}`);
  node.is_executable = executable;
  return explorerEntryProperties(clean);
}

export async function searchFiles(request: FileSearchRequest): Promise<FileSearchResponse> {
  if (isTauriRuntime()) return apiSearchFiles(request);
  const start = performance.now();
  const q = request.query.trim().toLowerCase();
  const tokens = q ? q.split(/\s+/) : [];
  const minBytes =
    request.category === "large"
      ? Math.max(100, request.min_size_mb) * 1024 * 1024
      : request.min_size_mb * 1024 * 1024;

  const items: FileEntry[] = [];
  let scanned = 0;

  for (const node of mockVfs.values()) {
    scanned += 1;
    if (node.path === MOCK_HOME || node.path === MOCK_SD) continue;
    if (node.path.includes("/.local/share/Trash")) continue;

    if (request.scope === "downloads" && !node.path.startsWith(`${MOCK_HOME}/Downloads/`)) continue;
    if (request.scope === "home" && !node.path.startsWith(`${MOCK_HOME}/`)) continue;
    if (request.scope === "microsd" && !node.path.startsWith(`${MOCK_SD}/`)) continue;
    if (request.scope === "steam" && !node.path.includes("/steamapps/")) continue;

    const name = baseNameOf(node.path);
    const hasHiddenSegment = node.path
      .split("/")
      .some((seg) => seg.startsWith(".") && seg !== ".local" && seg !== ".var");
    if (!request.include_hidden && (name.startsWith(".") || hasHiddenSegment)) continue;

    if (node.is_dir && (tokens.length === 0 || request.category !== "all" || minBytes > 0)) {
      continue;
    }
    if (!node.is_dir && minBytes > 0 && node.size_bytes < minBytes) continue;

    const entry = nodeToFileEntry(node);
    if (
      request.category !== "all" &&
      request.category !== "large" &&
      entry.category !== request.category
    ) {
      continue;
    }
    const lowerName = entry.name.toLowerCase();
    if (tokens.length > 0 && !tokens.every((t) => lowerName.includes(t))) continue;

    items.push(entry);
  }

  if (request.category === "large") {
    items.sort((a, b) => b.size_bytes - a.size_bytes);
  } else {
    items.sort((a, b) => b.modified_ts - a.modified_ts);
  }

  return {
    items: items.slice(0, Math.max(10, Math.min(400, request.max_results || 150))),
    scanned_entries: scanned,
    truncated: false,
    elapsed_ms: Math.max(1, Math.round(performance.now() - start)),
  };
}
