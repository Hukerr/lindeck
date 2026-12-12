import { invoke } from "@tauri-apps/api/core";
import {
  cleanSteamEntry,
  cleanUserCacheEntry,
  isTauriRuntime,
  scanStorageOverview,
} from "./api";
import type { StorageOverviewPayload, StorageSteamScan } from "./types";

export interface InstalledGameSize {
  appid: number;
  game_name: string;
  library_path: string;
  is_removable_lib: boolean;
  install_dir_path: string | null;
  game_bytes: number;
  shadercache_bytes: number;
  compatdata_bytes: number;
  total_bytes: number;
}

export interface BatchCleanupResult {
  cleaned_count: number;
  failed_count: number;
  total_freed_bytes: number;
  cleaned_labels: string[];
  errors: string[];
}

export interface StorageSteamScanExtended extends StorageSteamScan {
  installed_games?: InstalledGameSize[];
  total_games_bytes?: number;
}

export interface StorageOverviewPayloadExtended
  extends Omit<StorageOverviewPayload, "steam_scan"> {
  steam_scan: StorageSteamScanExtended;
}

interface PreviewGameSeed {
  appid: number;
  game_name: string;
  library_path: string;
  is_removable_lib: boolean;
  install_dir_path: string;
  game_bytes: number;
}

const PREVIEW_INSTALLED_GAMES: PreviewGameSeed[] = [
  {
    appid: 1086940,
    game_name: "Baldur's Gate 3",
    library_path: "/run/media/mmcblk0p1",
    is_removable_lib: true,
    install_dir_path: "/run/media/mmcblk0p1/steamapps/common/Baldurs Gate 3",
    game_bytes: 142_400_000_000,
  },
  {
    appid: 2358720,
    game_name: "Black Myth: Wukong",
    library_path: "/home/deck/.local/share/Steam",
    is_removable_lib: false,
    install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/BlackMythWukong",
    game_bytes: 128_500_000_000,
  },
  {
    appid: 1593500,
    game_name: "God of War",
    library_path: "/run/media/mmcblk0p1",
    is_removable_lib: true,
    install_dir_path: "/run/media/mmcblk0p1/steamapps/common/GodOfWar",
    game_bytes: 69_800_000_000,
  },
  {
    appid: 1245620,
    game_name: "ELDEN RING",
    library_path: "/run/media/mmcblk0p1",
    is_removable_lib: true,
    install_dir_path: "/run/media/mmcblk0p1/steamapps/common/ELDEN RING",
    game_bytes: 68_543_210_000,
  },
  {
    appid: 582010,
    game_name: "Monster Hunter: World",
    library_path: "/home/deck/.local/share/Steam",
    is_removable_lib: false,
    install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/Monster Hunter World",
    game_bytes: 54_200_000_000,
  },
  {
    appid: 1145350,
    game_name: "Hades II",
    library_path: "/home/deck/.local/share/Steam",
    is_removable_lib: false,
    install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/Hades II",
    game_bytes: 12_600_000_000,
  },
  {
    appid: 1868140,
    game_name: "DAVE THE DIVER",
    library_path: "/home/deck/.local/share/Steam",
    is_removable_lib: false,
    install_dir_path: "/home/deck/.local/share/Steam/steamapps/common/Dave the Diver",
    game_bytes: 4_900_000_000,
  },
];

/**
 * Scan storage mounts, block devices, Steam libraries, and installed game sizes.
 * In browser-preview mode (`!isTauriRuntime()`), augments legacy mock payloads with
 * realistic Steam Deck installed-game rankings synced against live shader/compatdata entries.
 */
export async function scanStorageOverviewExtended(): Promise<StorageOverviewPayloadExtended> {
  const payload = (await scanStorageOverview()) as StorageOverviewPayloadExtended;

  if (isTauriRuntime() || Array.isArray(payload.steam_scan.installed_games)) {
    return payload;
  }

  const shaderByApp = new Map<number, number>();
  const compatByApp = new Map<number, number>();
  for (const entry of payload.steam_scan.entries) {
    shaderByApp.set(entry.appid, (shaderByApp.get(entry.appid) ?? 0) + entry.shadercache_bytes);
    compatByApp.set(entry.appid, (compatByApp.get(entry.appid) ?? 0) + entry.compatdata_bytes);
  }

  const installed_games: InstalledGameSize[] = PREVIEW_INSTALLED_GAMES.map((seed) => {
    const shadercache_bytes = shaderByApp.get(seed.appid) ?? 0;
    const compatdata_bytes = compatByApp.get(seed.appid) ?? 0;
    return {
      ...seed,
      shadercache_bytes,
      compatdata_bytes,
      total_bytes: seed.game_bytes + shadercache_bytes + compatdata_bytes,
    };
  }).sort((a, b) => b.total_bytes - a.total_bytes);

  const total_games_bytes = installed_games.reduce((acc, g) => acc + g.game_bytes, 0);

  return {
    ...payload,
    steam_scan: {
      ...payload.steam_scan,
      installed_games,
      total_games_bytes,
    },
  };
}

/**
 * One-click batch cleanup of ALL orphaned Proton prefixes (`compatdata`) across all Steam libraries.
 * Maps 1-to-1 to Tauri command `clean_all_orphaned_steam` -> `steam::clean_all_orphaned_compatdata()`.
 */
export async function cleanAllOrphanedSteam(): Promise<BatchCleanupResult> {
  if (isTauriRuntime()) {
    return invoke<BatchCleanupResult>("clean_all_orphaned_steam");
  }

  const current = await scanStorageOverview();
  const orphans = current.steam_scan.entries.filter(
    (e) => e.is_orphaned_compatdata && !e.installed && !e.protected_runtime && e.compatdata_path,
  );

  const result: BatchCleanupResult = {
    cleaned_count: 0,
    failed_count: 0,
    total_freed_bytes: 0,
    cleaned_labels: [],
    errors: [],
  };

  for (const entry of orphans) {
    if (!entry.compatdata_path) continue;
    try {
      const res = await cleanSteamEntry(entry.compatdata_path, "compatdata", entry.game_name);
      result.cleaned_count += 1;
      result.total_freed_bytes += res.freed_bytes;
      result.cleaned_labels.push(entry.game_name);
    } catch (err) {
      result.failed_count += 1;
      result.errors.push(`${entry.game_name}: ${String(err)}`);
    }
  }

  return result;
}

/**
 * One-click batch cleanup of ALL allowlisted `~/.cache/<subdir>` and `~/.var/app/<app_id>/cache` directories.
 * Maps 1-to-1 to Tauri command `clean_all_user_caches` -> `steam::clean_all_allowlisted_caches()`.
 */
export async function cleanAllUserCaches(): Promise<BatchCleanupResult> {
  if (isTauriRuntime()) {
    return invoke<BatchCleanupResult>("clean_all_user_caches");
  }

  const current = await scanStorageOverview();
  const result: BatchCleanupResult = {
    cleaned_count: 0,
    failed_count: 0,
    total_freed_bytes: 0,
    cleaned_labels: [],
    errors: [],
  };

  for (const item of current.steam_scan.cache_items) {
    try {
      const res = await cleanUserCacheEntry(item.path, item.label);
      result.cleaned_count += 1;
      result.total_freed_bytes += res.freed_bytes;
      result.cleaned_labels.push(item.label);
    } catch (err) {
      result.failed_count += 1;
      result.errors.push(`${item.label}: ${String(err)}`);
    }
  }

  return result;
}
