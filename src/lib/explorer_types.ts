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

export interface ArchiveEntryInfo {
  path: string;
  name: string;
  is_dir: boolean;
  size_bytes: number;
  depth: number;
}

export interface ArchiveInspection {
  archive_path: string;
  archive_name: string;
  format: string;
  archive_size_bytes: number;
  suggested_folder_name: string;
  total_entries: number;
  file_count: number;
  dir_count: number;
  total_uncompressed_bytes: number;
  single_root_dir: string | null;
  smart_will_create_folder: boolean;
  smart_hint: string;
  entries: ArchiveEntryInfo[];
  truncated: boolean;
  can_extract: boolean;
  tool_name: string;
  missing_tool_hint: string | null;
}

export type ExtractArchiveMode = "smart" | "subfolder" | "here" | "custom";

export interface ExtractArchiveResult {
  archive_path: string;
  output_dir: string;
  select_path: string;
  mode_used: ExtractArchiveMode | string;
  created_subfolder: boolean;
  extracted_count: number;
  tool_used: string;
  elapsed_ms: number;
}

export type CompressArchiveFormat = "zip" | "tar_gz";

export interface CompressArchiveResult {
  output_path: string;
  output_name: string;
  format: string;
  source_count: number;
  archive_size_bytes: number;
  tool_used: string;
  elapsed_ms: number;
}

export interface EntryProperties {
  name: string;
  path: string;
  parent_dir: string;
  windows_display_path: string;
  is_dir: boolean;
  is_symlink: boolean;
  symlink_target: string | null;
  category: string;
  extension: string;
  type_label: string;
  size_bytes: number;
  contained_files: number;
  contained_folders: number;
  scan_truncated: boolean;
  modified_at: string;
  created_at: string | null;
  is_executable: boolean;
  can_toggle_executable: boolean;
  permissions_octal: string;
  permissions_human: string;
  is_archive: boolean;
  archive_format: string | null;
}
