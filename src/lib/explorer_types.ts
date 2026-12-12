import type {
  FileEntry,
  FileFinderBootstrap,
  FileSearchRequest,
  FileSearchResponse,
  QuickPlace,
  SteamGameFolders,
} from "./types";

export type {
  FileEntry,
  FileFinderBootstrap,
  FileSearchRequest,
  FileSearchResponse,
  QuickPlace,
  SteamGameFolders,
};

export interface VirtualDrive {
  letter: string;
  label: string;
  subtitle: string;
  path: string;
  kind: "ssd" | "microsd" | "usb" | string;
  total_bytes: number;
  used_bytes: number;
  available_bytes: number;
  usage_pct: number;
  is_removable: boolean;
}

export interface BreadcrumbSegment {
  label: string;
  path: string;
}

export interface DirectoryListing {
  current_path: string;
  display_path: string;
  parent_path: string | null;
  can_go_up: boolean;
  breadcrumbs: BreadcrumbSegment[];
  entries: FileEntry[];
  folder_count: number;
  file_count: number;
  total_size_bytes: number;
}

export interface FileOpResult {
  operation: "copy" | "move" | string;
  succeeded: FileEntry[];
  skipped: string[];
  errors: string[];
  total_bytes: number;
}

export interface TrashResult {
  trashed_count: number;
  trashed_paths: string[];
  trash_dir: string;
  errors: string[];
}

export interface TextFilePreview {
  path: string;
  name: string;
  extension: string;
  content: string;
  size_bytes: number;
  truncated: boolean;
  line_count: number;
}

export type ExplorerSortKey = "name" | "modified" | "type" | "size";
export type ExplorerViewMode = "list" | "grid";

export interface ExplorerClipboard {
  mode: "copy" | "cut";
  paths: string[];
  names: string[];
}
