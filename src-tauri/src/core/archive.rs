use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{ensure_user_writable_path, validate_single_entry_name};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg(any(target_os = "linux", test))]
use crate::core::host_cmd::host_command;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::run_command_with_timeout;
#[cfg(target_os = "linux")]
use std::time::Duration;

const MAX_LISTED_ENTRIES: usize = 500;
pub const MAX_ARCHIVE_TOTAL_UNCOMPRESSED_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub const MAX_ARCHIVE_TOTAL_ENTRIES: usize = 100_000;

// ==================== Archive Data Models ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    TarGz,
    TarXz,
    TarBz2,
    TarZst,
    Tar,
    SevenZ,
    Rar,
}

impl ArchiveFormat {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::TarGz => "TAR.GZ",
            Self::TarXz => "TAR.XZ",
            Self::TarBz2 => "TAR.BZ2",
            Self::TarZst => "TAR.ZST",
            Self::Tar => "TAR",
            Self::SevenZ => "7Z",
            Self::Rar => "RAR",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ArchiveEntryInfo {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub depth: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ArchiveInspection {
    pub archive_path: String,
    pub archive_name: String,
    pub format: String,
    pub archive_size_bytes: u64,
    pub suggested_folder_name: String,
    pub total_entries: usize,
    pub file_count: usize,
    pub dir_count: usize,
    pub total_uncompressed_bytes: u64,
    pub single_root_dir: Option<String>,
    pub smart_will_create_folder: bool,
    pub smart_hint: String,
    pub entries: Vec<ArchiveEntryInfo>,
    pub truncated: bool,
    pub can_extract: bool,
    pub tool_name: String,
    pub missing_tool_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ExtractArchiveResult {
    pub archive_path: String,
    pub output_dir: String,
    pub select_path: String,
    /// "smart" | "subfolder" | "here" | "custom"
    pub mode_used: String,
    pub created_subfolder: bool,
    pub extracted_count: usize,
    pub tool_used: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CompressArchiveResult {
    pub output_path: String,
    pub output_name: String,
    pub format: String,
    pub source_count: usize,
    pub archive_size_bytes: u64,
    pub tool_used: String,
    pub elapsed_ms: u64,
}

// ==================== Pure Format Detection, Security & Parsers ====================

/// Detect archive format from filename, prioritizing compound tar extensions (`.tar.gz`, `.tar.xz`, etc.).
pub fn detect_archive_format(name: &str) -> Option<ArchiveFormat> {
    let lower = name.trim().to_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Some(ArchiveFormat::TarGz)
    } else if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
        Some(ArchiveFormat::TarXz)
    } else if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") {
        Some(ArchiveFormat::TarBz2)
    } else if lower.ends_with(".tar.zst") || lower.ends_with(".tzst") {
        Some(ArchiveFormat::TarZst)
    } else if lower.ends_with(".tar") {
        Some(ArchiveFormat::Tar)
    } else if lower.ends_with(".zip") {
        Some(ArchiveFormat::Zip)
    } else if lower.ends_with(".7z") {
        Some(ArchiveFormat::SevenZ)
    } else if lower.ends_with(".rar") {
        Some(ArchiveFormat::Rar)
    } else {
        None
    }
}

/// Strip single or compound archive extension cleanly (e.g. `MyMod.tar.gz` -> `MyMod`).
pub fn strip_archive_extension(name: &str) -> String {
    let trimmed = name.trim();
    let lower = trimmed.to_lowercase();
    let compound_suffixes = [
        ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".txz", ".tbz2", ".tzst", ".tar",
        ".zip", ".7z", ".rar",
    ];
    for suf in compound_suffixes {
        if lower.ends_with(suf) && trimmed.len() > suf.len() {
            let stem = trimmed[..trimmed.len() - suf.len()].trim();
            if !stem.is_empty() && stem != "." && stem != ".." {
                return stem.to_string();
            }
        }
    }
    "解压文件".to_string()
}

fn validate_archive_rel_path(raw_path: &str) -> CoreResult<(String, usize)> {
    let cleaned = raw_path.trim().replace('\\', "/");
    if cleaned.is_empty() {
        return Err(CoreError::InvalidInput("压缩包内存在空路径条目".into()));
    }
    if cleaned.contains('\0') || cleaned.contains('\n') || cleaned.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "压缩包条目包含非法控制字符，已阻止解压".into(),
        ));
    }

    // Strip leading `./` repeatedly (common in tar archives created with `tar -czf out.tar.gz .`)
    let mut rel = cleaned.as_str();
    while let Some(rest) = rel.strip_prefix("./") {
        rel = rest;
    }

    if rel.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "检测到绝对路径条目（Zip-Slip 风险），已拒绝解压：{}",
            raw_path
        )));
    }
    if rel.len() >= 2 && rel.as_bytes()[0].is_ascii_alphabetic() && rel.as_bytes()[1] == b':' {
        return Err(CoreError::SecurityViolation(format!(
            "检测到带盘符的路径条目（Zip-Slip 风险），已拒绝解压：{}",
            raw_path
        )));
    }

    let mut depth: usize = 0;
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(CoreError::SecurityViolation(format!(
                "检测到路径穿越条目 '..'（Zip-Slip 风险），已拒绝解压：{}",
                raw_path
            )));
        }
        depth += 1;
    }

    Ok((rel.to_string(), depth))
}

fn resolve_relative_archive_target(
    entry_rel: &str,
    link_target: &str,
    is_hardlink: bool,
) -> CoreResult<String> {
    let t = link_target.trim().replace('\\', "/");
    if t.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "检测到空链接目标（安全风险），已拒绝解压：{}",
            entry_rel
        )));
    }
    if t.contains('\0') || t.contains('\n') || t.contains('\r') {
        return Err(CoreError::SecurityViolation(
            "压缩包链接目标包含非法控制字符，已阻止解压".into(),
        ));
    }
    if t.starts_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "检测到指向绝对路径的链接（安全风险），已拒绝解压：{} -> {}",
            entry_rel, link_target
        )));
    }
    if t.len() >= 2 && t.as_bytes()[0].is_ascii_alphabetic() && t.as_bytes()[1] == b':' {
        return Err(CoreError::SecurityViolation(format!(
            "检测到带盘符的链接目标（安全风险），已拒绝解压：{} -> {}",
            entry_rel, link_target
        )));
    }
    if !is_hardlink && t.ends_with('/') {
        return Err(CoreError::SecurityViolation(format!(
            "检测到指向目录的符号链接（安全风险），已拒绝解压：{} -> {}",
            entry_rel, link_target
        )));
    }

    let mut segments: Vec<&str> = if is_hardlink {
        // Tar hardlink targets resolve from archive root (depth = 0).
        Vec::new()
    } else {
        let mut parent_segs: Vec<&str> = entry_rel
            .trim_end_matches('/')
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        if !parent_segs.is_empty() {
            parent_segs.pop();
        }
        parent_segs
    };

    let raw_segs: Vec<&str> = t.split('/').filter(|s| !s.is_empty()).collect();
    if !is_hardlink
        && raw_segs
            .last()
            .is_some_and(|last| *last == "." || *last == "..")
    {
        return Err(CoreError::SecurityViolation(format!(
            "检测到指向目录 '.'/'..' 的符号链接（安全风险），已拒绝解压：{} -> {}",
            entry_rel, link_target
        )));
    }

    for seg in raw_segs {
        if seg == "." {
            continue;
        }
        if seg == ".." {
            if segments.pop().is_none() {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到逃逸目标目录的{}（安全风险），已拒绝解压：{} -> {}",
                    if is_hardlink { "硬链接" } else { "符号链接" },
                    entry_rel,
                    link_target
                )));
            }
        } else {
            segments.push(seg);
        }
    }

    if segments.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "检测到指向压缩包根目录的链接（安全风险），已拒绝解压：{} -> {}",
            entry_rel, link_target
        )));
    }

    Ok(segments.join("/"))
}

/// Strictly validate an archive entry path and optional symlink/hardlink target against Zip-Slip,
/// root-relative hardlink escapes, and directory-symlink traversal.
pub fn validate_archive_entry_link(
    raw_path: &str,
    link_target: Option<&str>,
    is_hardlink: bool,
) -> CoreResult<String> {
    let (rel, _depth) = validate_archive_rel_path(raw_path)?;

    if let Some(target) = link_target {
        let _ = resolve_relative_archive_target(&rel, target, is_hardlink)?;
    }

    Ok(rel)
}

/// Strictly validate an archive entry path (and optional symlink target) against Zip-Slip & path escapes.
pub fn validate_archive_entry_path(
    raw_path: &str,
    link_target: Option<&str>,
) -> CoreResult<String> {
    validate_archive_entry_link(raw_path, link_target, false)
}

#[derive(Default)]
struct ArchiveSecurityTracker {
    symlinks: HashMap<String, String>,
    pending_links: Vec<(String, String, bool)>,
    all_entries: Vec<String>,
    seen_dirs: HashSet<String>,
    seen_entries: HashSet<(String, bool)>,
}

fn has_symlink_prefix(symlinks: &HashMap<String, String>, norm_path: &str) -> bool {
    let mut cur = norm_path;
    while let Some((prefix, _)) = cur.rsplit_once('/') {
        if symlinks.contains_key(prefix) {
            return true;
        }
        cur = prefix;
    }
    false
}

fn resolve_target_with_symlinks(
    entry_norm: &str,
    link_target: &str,
    is_hardlink: bool,
    symlinks: &HashMap<String, String>,
) -> CoreResult<String> {
    let t = link_target.trim().replace('\\', "/");
    let mut cur_segs: Vec<String> = if is_hardlink {
        Vec::new()
    } else {
        let mut parent: Vec<String> = entry_norm
            .trim_end_matches('/')
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .map(str::to_string)
            .collect();
        if !parent.is_empty() {
            parent.pop();
        }
        parent
    };

    let mut remaining: VecDeque<String> = t
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let mut symlink_hops: usize = 0;

    while let Some(seg) = remaining.pop_front() {
        if seg == "." {
            continue;
        }
        if seg == ".." {
            if cur_segs.pop().is_none() {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到经由符号链接逃逸目标目录的{}（安全风险），已拒绝解压：{} -> {}",
                    if is_hardlink { "硬链接" } else { "符号链接" },
                    entry_norm,
                    link_target
                )));
            }
            continue;
        }

        cur_segs.push(seg);
        let candidate = cur_segs.join("/");
        if let Some(sym_target) = symlinks.get(&candidate) {
            symlink_hops += 1;
            if symlink_hops > 32 {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到循环或过深链式符号链接（安全风险）：{} -> {}",
                    entry_norm, link_target
                )));
            }
            // Expand the intermediate symlink segment WITHOUT pre-collapsing subsequent `..`
            cur_segs.pop();
            let sym_t = sym_target.trim().replace('\\', "/");
            let sym_segs: Vec<String> = sym_t
                .split('/')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            for s in sym_segs.into_iter().rev() {
                remaining.push_front(s);
            }
        }
    }

    if cur_segs.is_empty() {
        return Err(CoreError::SecurityViolation(format!(
            "检测到指向压缩包根目录的链接（安全风险），已拒绝解压：{} -> {}",
            entry_norm, link_target
        )));
    }

    if symlink_hops > 0 {
        return Err(CoreError::SecurityViolation(format!(
            "检测到链式符号链接或经由符号链接的目标（安全风险），已拒绝解压：{} -> {}",
            entry_norm, link_target
        )));
    }

    Ok(cur_segs.join("/"))
}

impl ArchiveSecurityTracker {
    fn validate_and_record(
        &mut self,
        raw_path: &str,
        link_target: Option<&str>,
        is_hardlink: bool,
        is_dir: bool,
        size_bytes: u64,
        out: &mut Vec<ArchiveEntryInfo>,
    ) -> CoreResult<()> {
        let safe_rel = validate_archive_entry_link(raw_path, link_target, is_hardlink)?;
        let norm = safe_rel
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect::<Vec<_>>()
            .join("/");
        if norm.is_empty() {
            return Ok(());
        }

        if let Some(target) = link_target {
            if !is_hardlink {
                if is_dir || raw_path.trim().ends_with('/') {
                    return Err(CoreError::SecurityViolation(format!(
                        "检测到目录型符号链接（安全风险）：{} -> {}",
                        raw_path, target
                    )));
                }
                self.symlinks.insert(norm.clone(), target.to_string());
            }
            self.pending_links
                .push((norm.clone(), target.to_string(), is_hardlink));
        }

        self.all_entries.push(norm.clone());

        let mut prefix = String::new();
        let parts: Vec<&str> = norm.split('/').collect();
        for (i, seg) in parts.iter().enumerate() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(seg);
            if i + 1 < parts.len() || is_dir {
                self.seen_dirs.insert(prefix.clone());
            }
        }

        let entry_is_dir = is_dir || raw_path.ends_with('/') || raw_path.ends_with('\\');
        if let Some(info) = build_entry_info(safe_rel, entry_is_dir, size_bytes) {
            if self.seen_entries.insert((info.path.clone(), info.is_dir)) {
                out.push(info);
            }
        }
        Ok(())
    }

    /// Pass 2: validate all collected entries and links against the complete symlink map
    /// so both forward and reverse entry orders are caught deterministically.
    fn finalize(&self) -> CoreResult<()> {
        for norm in &self.all_entries {
            if has_symlink_prefix(&self.symlinks, norm) {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到经由符号链接目录前缀的路径穿越（安全风险）：{}",
                    norm
                )));
            }
        }
        for (sym_path, sym_target) in &self.symlinks {
            if self.seen_dirs.contains(sym_path) {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到目录冲突或前置目录穿越符号链接（安全风险）：{} -> {}",
                    sym_path, sym_target
                )));
            }
        }
        for (entry_norm, target, is_hardlink) in &self.pending_links {
            let resolved =
                resolve_target_with_symlinks(entry_norm, target, *is_hardlink, &self.symlinks)?;
            if !is_hardlink && (resolved == *entry_norm || self.seen_dirs.contains(&resolved)) {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到指向自身或目录的符号链接（安全风险）：{} -> {}",
                    entry_norm, target
                )));
            }
        }
        Ok(())
    }
}

fn build_entry_info(clean_rel: String, is_dir: bool, size_bytes: u64) -> Option<ArchiveEntryInfo> {
    let trimmed = clean_rel.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    if parts.is_empty() {
        return None;
    }
    let name = parts.last().copied().unwrap_or(trimmed).to_string();
    let depth = parts.len().saturating_sub(1);
    Some(ArchiveEntryInfo {
        path: if is_dir {
            format!("{}/", trimmed)
        } else {
            trimmed.to_string()
        },
        name,
        is_dir,
        size_bytes: if is_dir { 0 } else { size_bytes },
        depth,
    })
}

/// Analyze archive entries to decide Windows/Bandizip-style Smart Extract behavior:
/// - Single top-level folder -> extract directly here (avoid `Foo/Foo/` nesting)
/// - Multiple root items or bare root file -> auto-create `<archive_name>/` subfolder (prevent tarbomb)
pub fn analyze_archive_layout(
    entries: &[ArchiveEntryInfo],
    suggested_folder: &str,
) -> (Option<String>, bool, String) {
    let mut top_segments: BTreeSet<String> = BTreeSet::new();
    let mut has_nested_under_top = false;
    let mut single_top_is_dir = false;

    for e in entries {
        let trimmed = e.path.trim_end_matches('/');
        let mut split = trimmed.split('/');
        let Some(first) = split.next() else {
            continue;
        };
        if first.is_empty() || first == "." || first == "__MACOSX" || first == ".DS_Store" {
            continue;
        }
        top_segments.insert(first.to_string());
        if split.next().is_some() {
            has_nested_under_top = true;
        } else if e.is_dir {
            single_top_is_dir = true;
        }
    }

    if top_segments.len() == 1 && (has_nested_under_top || single_top_is_dir) {
        let root_name = top_segments.into_iter().next().unwrap_or_default();
        let hint = format!(
            "智能识别：包内已含独立顶层文件夹「{}」，「智能解压」将直接解出，避免文件夹套娃",
            root_name
        );
        (Some(root_name), false, hint)
    } else if entries.is_empty() {
        (
            None,
            true,
            format!("智能解压将自动创建「{}/」文件夹并解压", suggested_folder),
        )
    } else {
        let hint = format!(
            "智能识别：包内包含 {} 个散落顶层项目，「智能解压」将自动新建「{}/」防止弄乱当前目录",
            top_segments.len().max(1),
            suggested_folder
        );
        (None, true, hint)
    }
}

/// Parse `bsdtar -tvf` or GNU `tar -tvf` output lines, validating every entry, device node,
/// hardlink (root-relative), and symlink target (including multi-delimiter & chained symlinks).
pub fn parse_tar_verbose_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let mut out = Vec::new();
    let mut tracker = ArchiveSecurityTracker::default();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first_char = trimmed.chars().next().unwrap_or('-');
        if !matches!(first_char, '-' | 'd' | 'l' | 'h' | 'c' | 'b' | 'p') {
            continue;
        }
        if matches!(first_char, 'p' | 'c' | 'b') {
            return Err(CoreError::SecurityViolation(format!(
                "检测到设备节点或 FIFO 管道条目（安全风险），已拒绝解压：{}",
                trimmed
            )));
        }
        let is_dir = first_char == 'd';
        let is_link = first_char == 'l' || first_char == 'h';
        let is_hardlink = first_char == 'h';

        // Tokenize preserving the tail path (which may contain spaces!)
        let mut cursor = trimmed;
        let mut tokens: Vec<&str> = Vec::new();
        let mut path_tail: Option<&str> = None;

        // Detect GNU tar (`perms owner/group size YYYY-MM-DD HH:MM path`) vs bsdtar (`perms links user group size Mon DD HH:MM path`)
        let first_few: Vec<&str> = trimmed.split_whitespace().take(9).collect();
        if first_few.len() < 6 {
            continue;
        }

        let (size_bytes, skip_fields) = if first_few
            .get(3)
            .is_some_and(|t| t.len() == 10 && t.chars().nth(4) == Some('-'))
        {
            // GNU tar: 5 metadata columns before path
            let sz = first_few.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            (sz, 5usize)
        } else if first_few.len() >= 9 {
            // bsdtar: 8 metadata columns before path
            let sz = first_few.get(4).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            (sz, 8usize)
        } else {
            let sz = first_few.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            (sz, 5usize)
        };

        for _ in 0..skip_fields {
            cursor = cursor.trim_start();
            if let Some(idx) = cursor.find(char::is_whitespace) {
                tokens.push(&cursor[..idx]);
                cursor = &cursor[idx..];
            } else {
                cursor = "";
                break;
            }
        }
        let rest = cursor.trim_start();
        if !rest.is_empty() {
            path_tail = Some(rest);
        }

        let Some(raw_tail) = path_tail else {
            continue;
        };

        if is_link {
            let delim = if is_hardlink {
                if raw_tail.contains(" link to ") {
                    " link to "
                } else {
                    " -> "
                }
            } else if raw_tail.contains(" -> ") {
                " -> "
            } else {
                " link to "
            };

            let mut candidates: Vec<(&str, &str)> = Vec::new();
            for (idx, _) in raw_tail.match_indices(delim) {
                candidates.push((&raw_tail[..idx], &raw_tail[idx + delim.len()..]));
            }
            if delim != " -> " {
                for (idx, _) in raw_tail.match_indices(" -> ") {
                    candidates.push((&raw_tail[..idx], &raw_tail[idx + 4..]));
                }
            } else if raw_tail.contains(" link to ") {
                for (idx, _) in raw_tail.match_indices(" link to ") {
                    candidates.push((&raw_tail[..idx], &raw_tail[idx + 9..]));
                }
            }

            if candidates.is_empty() {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到缺少链接目标的异常链接条目，已拒绝解压：{}",
                    raw_tail
                )));
            }

            // Validate EVERY candidate delimiter split to defeat embedded `" -> "` / `" link to "` filename tricks
            for (cand_left, cand_right) in &candidates {
                validate_archive_entry_link(cand_left, Some(cand_right), is_hardlink)?;
            }

            let (best_left, best_right) = raw_tail
                .rsplit_once(delim)
                .unwrap_or(candidates[candidates.len() - 1]);
            tracker.validate_and_record(
                best_left,
                Some(best_right),
                is_hardlink,
                is_dir,
                size_bytes,
                &mut out,
            )?;
        } else {
            tracker.validate_and_record(raw_tail, None, false, is_dir, size_bytes, &mut out)?;
        }
    }

    tracker.finalize()?;
    Ok(out)
}

/// Parse `unzip -l` output into validated archive entries.
/// Strictly enters the table only after observing the `Length ... Name` header followed by `----...`,
/// and returns to `SeekingHeader` on closing `----...` so crafted ZIP comments cannot spoof an early exit.
pub fn parse_unzip_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum UnzipTableState {
        SeekingHeader,
        SeekingDivider,
        InTable,
    }

    let is_unzip_header = |line: &str| -> bool {
        let cols: Vec<&str> = line.split_whitespace().collect();
        cols.len() >= 4
            && cols.first().is_some_and(|c| c.eq_ignore_ascii_case("Length"))
            && cols.last().is_some_and(|c| c.eq_ignore_ascii_case("Name"))
    };

    let mut out = Vec::new();
    let mut tracker = ArchiveSecurityTracker::default();
    let mut state = UnzipTableState::SeekingHeader;

    for line in output.lines() {
        let trimmed = line.trim();
        match state {
            UnzipTableState::SeekingHeader => {
                if is_unzip_header(trimmed) {
                    state = UnzipTableState::SeekingDivider;
                }
                continue;
            }
            UnzipTableState::SeekingDivider => {
                if trimmed.starts_with("----")
                    && trimmed.chars().all(|c| c == '-' || c.is_whitespace())
                {
                    state = UnzipTableState::InTable;
                } else if !trimmed.is_empty() {
                    // Reset if non-divider appeared immediately after false header match
                    state = if is_unzip_header(trimmed) {
                        UnzipTableState::SeekingDivider
                    } else {
                        UnzipTableState::SeekingHeader
                    };
                }
                continue;
            }
            UnzipTableState::InTable => {
                if is_unzip_header(trimmed) {
                    state = UnzipTableState::SeekingDivider;
                    continue;
                }
                if trimmed.starts_with("----")
                    && trimmed.chars().all(|c| c == '-' || c.is_whitespace())
                {
                    state = UnzipTableState::SeekingHeader;
                    continue;
                }
                if trimmed.is_empty() {
                    continue;
                }
            }
        }

        // Format: "<length>  <YYYY-MM-DD|MM-DD-YYYY> <HH:MM>   <path>"
        let mut cursor = trimmed;
        let mut cols = Vec::with_capacity(3);
        for _ in 0..3 {
            cursor = cursor.trim_start();
            if let Some(idx) = cursor.find(char::is_whitespace) {
                cols.push(&cursor[..idx]);
                cursor = &cursor[idx..];
            } else {
                cursor = "";
                break;
            }
        }
        if cols.len() < 3 {
            continue;
        }
        let Ok(size_bytes) = cols[0].parse::<u64>() else {
            continue;
        };
        let raw_path = cursor.trim_start();
        if raw_path.is_empty() {
            continue;
        }
        let is_dir = raw_path.ends_with('/') || raw_path.ends_with('\\');
        tracker.validate_and_record(raw_path, None, false, is_dir, size_bytes, &mut out)?;
    }

    tracker.finalize()?;
    Ok(out)
}

/// Parse `7z l -slt` technical listing into validated archive entries,
/// inspecting BOTH `Symbolic Link` and `Hard Link` as well as `Mode`/`Characteristics` for devices/FIFOs.
pub fn parse_7z_slt_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let mut out = Vec::new();
    let mut tracker = ArchiveSecurityTracker::default();
    let mut past_header = false;
    let mut cur_path: Option<String> = None;
    let mut cur_size: u64 = 0;
    let mut cur_is_dir = false;
    let mut cur_symlink: Option<String> = None;
    let mut cur_hardlink: Option<String> = None;
    let mut cur_mode: Option<String> = None;
    let mut cur_chars: Option<String> = None;

    let flush = |out: &mut Vec<ArchiveEntryInfo>,
                 tracker: &mut ArchiveSecurityTracker,
                 cur_path: &mut Option<String>,
                 cur_size: &mut u64,
                 cur_is_dir: &mut bool,
                 cur_symlink: &mut Option<String>,
                 cur_hardlink: &mut Option<String>,
                 cur_mode: &mut Option<String>,
                 cur_chars: &mut Option<String>|
     -> CoreResult<()> {
        if let Some(raw_p) = cur_path.take() {
            if let Some(ref mode) = cur_mode {
                let m = mode.trim();
                if m.starts_with(|c| matches!(c, 'p' | 'c' | 'b')) {
                    return Err(CoreError::SecurityViolation(format!(
                        "检测到 7z 设备节点或 FIFO 条目（安全风险），已拒绝解压：{}",
                        raw_p
                    )));
                }
                if m.starts_with('l') && cur_symlink.is_none() {
                    return Err(CoreError::SecurityViolation(format!(
                        "检测到缺少目标的 7z 符号链接（安全风险），已拒绝解压：{}",
                        raw_p
                    )));
                }
            }
            if let Some(ref chars) = cur_chars {
                let lower_c = chars.to_ascii_lowercase();
                if (lower_c.contains("symlink") || lower_c.contains("reparse"))
                    && cur_symlink.is_none()
                {
                    return Err(CoreError::SecurityViolation(format!(
                        "检测到未声明目标的 7z 符号链接/重解析点（安全风险），已拒绝解压：{}",
                        raw_p
                    )));
                }
            }
            if cur_symlink.is_some() && cur_hardlink.is_some() {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到同时包含软硬链接声明的异常条目，已拒绝解压：{}",
                    raw_p
                )));
            }

            let is_dir = *cur_is_dir || raw_p.ends_with('/') || raw_p.ends_with('\\');
            if let Some(ref sym) = *cur_symlink {
                tracker.validate_and_record(&raw_p, Some(sym), false, is_dir, *cur_size, out)?;
            } else if let Some(ref hard) = *cur_hardlink {
                tracker.validate_and_record(&raw_p, Some(hard), true, is_dir, *cur_size, out)?;
            } else {
                tracker.validate_and_record(&raw_p, None, false, is_dir, *cur_size, out)?;
            }
        }
        *cur_size = 0;
        *cur_is_dir = false;
        *cur_symlink = None;
        *cur_hardlink = None;
        *cur_mode = None;
        *cur_chars = None;
        Ok(())
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed == "----------" {
            past_header = true;
            continue;
        }
        if !past_header {
            continue;
        }
        if trimmed.is_empty() {
            flush(
                &mut out,
                &mut tracker,
                &mut cur_path,
                &mut cur_size,
                &mut cur_is_dir,
                &mut cur_symlink,
                &mut cur_hardlink,
                &mut cur_mode,
                &mut cur_chars,
            )?;
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(" = ") {
            match k.trim() {
                "Path" => cur_path = Some(v.to_string()),
                "Size" => cur_size = v.trim().parse::<u64>().unwrap_or(0),
                "Folder" => cur_is_dir = v.trim() == "+",
                "Attributes" => {
                    if v.trim().starts_with('D') {
                        cur_is_dir = true;
                    }
                }
                "Mode" => cur_mode = Some(v.to_string()),
                "Characteristics" => cur_chars = Some(v.to_string()),
                "Symbolic Link" => {
                    let t = v.trim();
                    if !t.is_empty() {
                        cur_symlink = Some(t.to_string());
                    }
                }
                "Hard Link" => {
                    let t = v.trim();
                    if !t.is_empty() {
                        cur_hardlink = Some(t.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    flush(
        &mut out,
        &mut tracker,
        &mut cur_path,
        &mut cur_size,
        &mut cur_is_dir,
        &mut cur_symlink,
        &mut cur_hardlink,
        &mut cur_mode,
        &mut cur_chars,
    )?;
    tracker.finalize()?;
    Ok(out)
}

/// Parse `unrar lt` technical listing (compatible with unrar 5/6/7 `Name:`, `Type:`, `Size:`, `Target:`/`Symlink target:`).
pub fn parse_unrar_lt_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let mut out = Vec::new();
    let mut tracker = ArchiveSecurityTracker::default();
    let mut cur_name: Option<String> = None;
    let mut cur_type = String::new();
    let mut cur_size: u64 = 0;
    let mut cur_target: Option<String> = None;

    let flush = |out: &mut Vec<ArchiveEntryInfo>,
                 tracker: &mut ArchiveSecurityTracker,
                 cur_name: &mut Option<String>,
                 cur_type: &mut String,
                 cur_size: &mut u64,
                 cur_target: &mut Option<String>|
     -> CoreResult<()> {
        if let Some(raw_name) = cur_name.take() {
            let t_lower = cur_type.trim().to_ascii_lowercase();
            if t_lower.contains("fifo")
                || t_lower.contains("device")
                || t_lower.contains("socket")
            {
                return Err(CoreError::SecurityViolation(format!(
                    "检测到 RAR 设备节点或 FIFO 条目（安全风险），已拒绝解压：{}",
                    raw_name
                )));
            }
            let is_symlink = t_lower.contains("symbolic link") || t_lower.contains("symlink");
            let is_hardlink = t_lower.contains("hard link") || t_lower.contains("hardlink");
            let is_dir = t_lower.contains("directory")
                || raw_name.ends_with('/')
                || raw_name.ends_with('\\');

            if is_symlink || is_hardlink {
                let Some(ref target) = *cur_target else {
                    return Err(CoreError::SecurityViolation(format!(
                        "检测到缺少目标的 RAR 链接条目（安全风险），已拒绝解压：{}",
                        raw_name
                    )));
                };
                tracker.validate_and_record(
                    &raw_name,
                    Some(target),
                    is_hardlink,
                    is_dir,
                    *cur_size,
                    out,
                )?;
            } else {
                tracker.validate_and_record(&raw_name, None, false, is_dir, *cur_size, out)?;
            }
        }
        cur_type.clear();
        *cur_size = 0;
        *cur_target = None;
        Ok(())
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(
                &mut out,
                &mut tracker,
                &mut cur_name,
                &mut cur_type,
                &mut cur_size,
                &mut cur_target,
            )?;
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "Name" => {
                    if cur_name.is_some() {
                        flush(
                            &mut out,
                            &mut tracker,
                            &mut cur_name,
                            &mut cur_type,
                            &mut cur_size,
                            &mut cur_target,
                        )?;
                    }
                    if !val.is_empty() {
                        cur_name = Some(val.to_string());
                    }
                }
                "Type" => cur_type = val.to_string(),
                "Size" => {
                    if let Ok(sz) = val.parse::<u64>() {
                        cur_size = sz;
                    }
                }
                "Target" | "Symlink target" | "Link target" => {
                    if !val.is_empty() {
                        cur_target = Some(val.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    flush(
        &mut out,
        &mut tracker,
        &mut cur_name,
        &mut cur_type,
        &mut cur_size,
        &mut cur_target,
    )?;
    tracker.finalize()?;
    Ok(out)
}

/// Resolve a non-colliding path in `dest_dir` using Windows style (`Name (1)`).
pub fn resolve_unique_archive_dest(dest_dir: &Path, desired_name: &str, is_dir: bool) -> PathBuf {
    let direct = dest_dir.join(desired_name);
    if !direct.exists() {
        return direct;
    }

    let (stem, ext) = if is_dir {
        (desired_name.to_string(), String::new())
    } else {
        let lower = desired_name.to_lowercase();
        let compound = [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"]
            .into_iter()
            .find(|s| lower.ends_with(s) && desired_name.len() > s.len());
        if let Some(suf) = compound {
            let split_at = desired_name.len() - suf.len();
            (
                desired_name[..split_at].to_string(),
                desired_name[split_at..].to_string(),
            )
        } else if let Some(dot) = desired_name.rfind('.') {
            if dot > 0 && dot < desired_name.len() - 1 {
                (
                    desired_name[..dot].to_string(),
                    desired_name[dot..].to_string(),
                )
            } else {
                (desired_name.to_string(), String::new())
            }
        } else {
            (desired_name.to_string(), String::new())
        }
    };

    for idx in 1..1000u32 {
        let candidate = dest_dir.join(format!("{} ({}){}", stem, idx, ext));
        if !candidate.exists() {
            return candidate;
        }
    }
    dest_dir.join(format!(
        "{} ({}){}",
        stem,
        chrono::Utc::now().timestamp(),
        ext
    ))
}

// ==================== Linux Native Archive Operations ====================

#[cfg(target_os = "linux")]
fn tool_exists(bin: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(bin);
        if cand.is_file() {
            return true;
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn pick_7z_bin() -> Option<&'static str> {
    ["7z", "7za", "7zz"].into_iter().find(|b| tool_exists(b))
}

/// Enforce zip-bomb entry count and uncompressed byte ceilings.
pub fn check_archive_bomb_limits(
    total_entries: usize,
    total_uncompressed_bytes: u64,
) -> CoreResult<()> {
    if total_entries > MAX_ARCHIVE_TOTAL_ENTRIES {
        return Err(CoreError::SecurityViolation(format!(
            "压缩包条目数量过大（{} > {}），疑似压缩包炸弹，已阻止操作",
            total_entries, MAX_ARCHIVE_TOTAL_ENTRIES
        )));
    }
    if total_uncompressed_bytes > MAX_ARCHIVE_TOTAL_UNCOMPRESSED_BYTES {
        return Err(CoreError::SecurityViolation(format!(
            "压缩包声明解压总大小过大（{} 字节 > {} 字节），疑似压缩包炸弹，已阻止操作",
            total_uncompressed_bytes, MAX_ARCHIVE_TOTAL_UNCOMPRESSED_BYTES
        )));
    }
    Ok(())
}

/// Deduplicate `(path, is_dir)` entries preserving original order.
pub fn deduplicate_archive_entries(entries: Vec<ArchiveEntryInfo>) -> Vec<ArchiveEntryInfo> {
    let mut seen = HashSet::with_capacity(entries.len());
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        if seen.insert((entry.path.clone(), entry.is_dir)) {
            out.push(entry);
        }
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn build_zip_compress_command(
    parent_dir: &Path,
    output_path: &Path,
    safe_rel_args: &[String],
) -> std::process::Command {
    let mut cmd = host_command("zip");
    cmd.current_dir(parent_dir)
        .args(["-r", "-q", "-y"])
        .arg(output_path);
    for item in safe_rel_args {
        cmd.arg(item);
    }
    cmd
}

#[cfg(target_os = "linux")]
const ARCHIVE_LIST_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(target_os = "linux")]
const ARCHIVE_OP_TIMEOUT: Duration = Duration::from_secs(300);

#[cfg(target_os = "linux")]
fn list_archive_entries_linux(
    archive: &Path,
    format: ArchiveFormat,
) -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
    let run_bsdtar = || -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
        let mut cmd = host_command("bsdtar");
        cmd.env("LC_TIME", "C")
            .env("LC_ALL", "C")
            .args(["-tvf"])
            .arg(archive);
        let out = run_command_with_timeout(cmd, ARCHIVE_LIST_TIMEOUT)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                "bsdtar 无法读取该压缩包".into()
            } else {
                err
            }));
        }
        let entries = parse_tar_verbose_listing(&String::from_utf8_lossy(&out.stdout))?;
        Ok((entries, "bsdtar".into()))
    };

    let run_gnu_tar = || -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
        let mut cmd = host_command("tar");
        cmd.env("LC_TIME", "C")
            .env("LC_ALL", "C")
            .args(["-tvf"])
            .arg(archive);
        let out = run_command_with_timeout(cmd, ARCHIVE_LIST_TIMEOUT)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                "tar 无法读取该压缩包".into()
            } else {
                err
            }));
        }
        let entries = parse_tar_verbose_listing(&String::from_utf8_lossy(&out.stdout))?;
        Ok((entries, "tar".into()))
    };

    let run_unzip = || -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
        let mut cmd = host_command("unzip");
        cmd.env("LC_TIME", "C")
            .env("LC_ALL", "C")
            .args(["-l"])
            .arg(archive);
        let out = run_command_with_timeout(cmd, ARCHIVE_LIST_TIMEOUT)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                "unzip 无法读取该 ZIP 文件".into()
            } else {
                err
            }));
        }
        let entries = parse_unzip_listing(&String::from_utf8_lossy(&out.stdout))?;
        Ok((entries, "unzip".into()))
    };

    let run_7z = |bin: &str| -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
        let mut cmd = host_command(bin);
        cmd.env("LC_ALL", "C")
            .args(["l", "-slt", "-p-", "--"])
            .arg(archive);
        let out = run_command_with_timeout(cmd, ARCHIVE_LIST_TIMEOUT)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                format!("{} 无法读取该压缩包", bin)
            } else {
                err
            }));
        }
        let entries = parse_7z_slt_listing(&String::from_utf8_lossy(&out.stdout))?;
        Ok((entries, bin.into()))
    };

    let run_unrar = || -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
        let mut cmd = host_command("unrar");
        cmd.env("LC_ALL", "C")
            .args(["lt", "-p-", "--"])
            .arg(archive);
        let out = run_command_with_timeout(cmd, ARCHIVE_LIST_TIMEOUT)?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                "unrar 无法读取该 RAR 文件".into()
            } else {
                err
            }));
        }
        let entries = parse_unrar_lt_listing(&String::from_utf8_lossy(&out.stdout))?;
        Ok((entries, "unrar".into()))
    };

    macro_rules! try_propagate_security {
        ($expr:expr) => {
            match $expr {
                Ok(res) => return Ok(res),
                Err(e @ CoreError::SecurityViolation(_)) => return Err(e),
                Err(_) => {}
            }
        };
    }

    match format {
        ArchiveFormat::Zip => {
            // Prefer bsdtar -> 7z/7za/7zz -> unzip so tools with full symlink/device
            // metadata inspection are always chosen before unzip whenever installed.
            if tool_exists("bsdtar") {
                try_propagate_security!(run_bsdtar());
            }
            if let Some(bin) = pick_7z_bin() {
                try_propagate_security!(run_7z(bin));
            }
            if tool_exists("unzip") {
                return run_unzip();
            }
            Err(CoreError::CommandFailed(
                "系统未找到 bsdtar / 7z / unzip 解压工具".into(),
            ))
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarZst => {
            if tool_exists("bsdtar") {
                try_propagate_security!(run_bsdtar());
            }
            if tool_exists("tar") {
                return run_gnu_tar();
            }
            Err(CoreError::CommandFailed(
                "系统未找到 bsdtar / tar 解压工具".into(),
            ))
        }
        ArchiveFormat::SevenZ => {
            if let Some(bin) = pick_7z_bin() {
                try_propagate_security!(run_7z(bin));
            }
            if tool_exists("bsdtar") {
                return run_bsdtar();
            }
            Err(CoreError::CommandFailed(
                "未找到 7z 或 bsdtar 工具，无法解析 .7z 压缩包".into(),
            ))
        }
        ArchiveFormat::Rar => {
            // Unified RAR tool order: bsdtar -> 7z/7za/7zz -> unrar lt
            if tool_exists("bsdtar") {
                try_propagate_security!(run_bsdtar());
            }
            if let Some(bin) = pick_7z_bin() {
                try_propagate_security!(run_7z(bin));
            }
            if tool_exists("unrar") {
                return run_unrar();
            }
            Err(CoreError::CommandFailed(
                "当前系统缺少 RAR 解压组件（unrar / bsdtar-rar）".into(),
            ))
        }
    }
}

#[cfg(target_os = "linux")]
fn run_extract_linux(
    archive: &Path,
    dest_dir: &Path,
    _format: ArchiveFormat,
    required_tool: &str,
) -> CoreResult<String> {
    let run_bsdtar = || -> CoreResult<String> {
        let mut cmd = host_command("bsdtar");
        cmd.args([
            "--no-same-owner",
            "--no-same-permissions",
            "-xf",
        ])
        .arg(archive)
        .arg("-C")
        .arg(dest_dir);
        let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
        if out.status.success() {
            Ok("bsdtar".into())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(CoreError::CommandFailed(if err.is_empty() {
                "bsdtar 解压失败".into()
            } else {
                err
            }))
        }
    };

    let run_gnu_tar = || -> CoreResult<String> {
        let mut cmd = host_command("tar");
        cmd.args(["--no-same-owner", "--no-same-permissions", "-xf"])
            .arg(archive)
            .arg("-C")
            .arg(dest_dir);
        let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
        if out.status.success() {
            Ok("tar".into())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(CoreError::CommandFailed(if err.is_empty() {
                "tar 解压失败".into()
            } else {
                err
            }))
        }
    };

    let run_unzip = || -> CoreResult<String> {
        let mut cmd = host_command("unzip");
        cmd.args(["-q", "-o"])
            .arg(archive)
            .arg("-d")
            .arg(dest_dir);
        let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
        if out.status.success() {
            Ok("unzip".into())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(CoreError::CommandFailed(if err.is_empty() {
                "unzip 解压失败".into()
            } else {
                err
            }))
        }
    };

    let run_7z = |bin: &str| -> CoreResult<String> {
        let out_flag = format!("-o{}", dest_dir.to_string_lossy());
        let mut cmd = host_command(bin);
        cmd.args(["x", "-y", "-p-", &out_flag, "--"])
            .arg(archive);
        let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
        if out.status.success() {
            Ok(bin.into())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(CoreError::CommandFailed(if err.is_empty() {
                format!("{} 解压失败", bin)
            } else {
                err
            }))
        }
    };

    let run_unrar = || -> CoreResult<String> {
        let mut dest_with_slash = dest_dir.to_string_lossy().into_owned();
        if !dest_with_slash.ends_with('/') {
            dest_with_slash.push('/');
        }
        let mut cmd = host_command("unrar");
        cmd.args(["x", "-o+", "-y", "-p-", "--"])
            .arg(archive)
            .arg(&dest_with_slash);
        let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
        if out.status.success() {
            Ok("unrar".into())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(CoreError::CommandFailed(if err.is_empty() {
                "unrar 解压失败".into()
            } else {
                err
            }))
        }
    };

    // Enforce using the exact same tool that performed listing & security validation (no silent fallback!).
    match required_tool.trim() {
        "bsdtar" => run_bsdtar(),
        "tar" => run_gnu_tar(),
        "unzip" => run_unzip(),
        bin @ ("7z" | "7za" | "7zz") => run_7z(bin),
        "unrar" => run_unrar(),
        other => Err(CoreError::CommandFailed(format!(
            "无法使用未授权或未知的解压工具：{}",
            other
        ))),
    }
}

/// Inspect an archive's contents, validate Zip-Slip safety, and compute Smart Extract recommendation
/// with an explicit cap on the returned `entries` slice (`max_listed_entries`).
pub fn inspect_archive_with_entry_limit(
    archive_path: &str,
    max_listed_entries: usize,
) -> CoreResult<ArchiveInspection> {
    let trimmed = archive_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("压缩包路径不能为空".into()));
    }
    let path = PathBuf::from(trimmed);
    let meta = std::fs::metadata(&path)
        .map_err(|_| CoreError::NotFound(format!("找不到压缩包：{}", path.display())))?;
    if !meta.is_file() {
        return Err(CoreError::InvalidInput("目标不是普通压缩文件".into()));
    }

    let archive_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let format = detect_archive_format(&archive_name).ok_or_else(|| {
        CoreError::InvalidInput(format!("暂不支持该压缩格式：{}", archive_name))
    })?;
    let suggested_folder_name = strip_archive_extension(&archive_name);

    #[cfg(target_os = "linux")]
    {
        match list_archive_entries_linux(&path, format) {
            Ok((raw_entries, tool_name)) => {
                let all_entries = deduplicate_archive_entries(raw_entries);
                let total_entries = all_entries.len();
                let dir_count = all_entries.iter().filter(|e| e.is_dir).count();
                let file_count = total_entries.saturating_sub(dir_count);
                let total_uncompressed_bytes: u64 = all_entries
                    .iter()
                    .fold(0u64, |acc, e| acc.saturating_add(e.size_bytes));
                check_archive_bomb_limits(total_entries, total_uncompressed_bytes)?;
                let (single_root_dir, smart_will_create_folder, smart_hint) =
                    analyze_archive_layout(&all_entries, &suggested_folder_name);

                let effective_limit = max_listed_entries.clamp(1, MAX_ARCHIVE_TOTAL_ENTRIES);
                let truncated = total_entries > effective_limit;
                let entries = if truncated {
                    all_entries.into_iter().take(effective_limit).collect()
                } else {
                    all_entries
                };

                Ok(ArchiveInspection {
                    archive_path: path.to_string_lossy().into_owned(),
                    archive_name,
                    format: format.label().to_string(),
                    archive_size_bytes: meta.len(),
                    suggested_folder_name,
                    total_entries,
                    file_count,
                    dir_count,
                    total_uncompressed_bytes,
                    single_root_dir,
                    smart_will_create_folder,
                    smart_hint,
                    entries,
                    truncated,
                    can_extract: true,
                    tool_name,
                    missing_tool_hint: None,
                })
            }
            Err(CoreError::SecurityViolation(msg)) => Err(CoreError::SecurityViolation(msg)),
            Err(e) => Ok(ArchiveInspection {
                archive_path: path.to_string_lossy().into_owned(),
                archive_name,
                format: format.label().to_string(),
                archive_size_bytes: meta.len(),
                suggested_folder_name,
                can_extract: false,
                missing_tool_hint: Some(e.to_string()),
                smart_hint: "无法预览此压缩包内容，请确认文件未损坏或未加密".into(),
                ..ArchiveInspection::default()
            }),
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = max_listed_entries;
        Ok(ArchiveInspection {
            archive_path: path.to_string_lossy().into_owned(),
            archive_name,
            format: format.label().to_string(),
            archive_size_bytes: meta.len(),
            suggested_folder_name,
            can_extract: false,
            missing_tool_hint: Some("压缩包解压功能仅在 SteamOS / Linux 原生运行时可用".into()),
            ..ArchiveInspection::default()
        })
    }
}

/// Inspect an archive's contents, validate Zip-Slip safety, and compute Smart Extract recommendation.
pub fn inspect_archive(archive_path: &str) -> CoreResult<ArchiveInspection> {
    inspect_archive_with_entry_limit(archive_path, MAX_LISTED_ENTRIES)
}

/// Extract an archive using Windows-style modes:
/// - `"smart"` (Bandizip style: single top-level folder -> extract here; scattered files -> auto-create subfolder)
/// - `"subfolder"` (always create `<archive_name>/` subfolder)
/// - `"here"` (extract directly into archive's parent folder)
/// - `"custom"` (extract into `custom_dest_dir`, optionally creating subfolder when `create_subfolder == true`)
pub fn extract_archive_windows_style(
    archive_path: &str,
    mode: &str,
    custom_dest_dir: Option<&str>,
    create_subfolder: bool,
) -> CoreResult<ExtractArchiveResult> {
    let started = Instant::now();
    let home = resolve_home_dir();
    let archive_buf = PathBuf::from(archive_path.trim());

    let inspection = inspect_archive(archive_path)?;
    if !inspection.can_extract {
        return Err(CoreError::CommandFailed(
            inspection
                .missing_tool_hint
                .unwrap_or_else(|| "当前系统不支持解压该压缩包".into()),
        ));
    }
    check_archive_bomb_limits(inspection.total_entries, inspection.total_uncompressed_bytes)?;

    let format = detect_archive_format(&inspection.archive_name)
        .ok_or_else(|| CoreError::InvalidInput("不支持的压缩包格式".into()))?;

    let base_dest_raw = match mode {
        "custom" => custom_dest_dir
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CoreError::InvalidInput("请选择解压目标文件夹".into()))?
            .to_string(),
        _ => archive_buf
            .parent()
            .ok_or_else(|| CoreError::InvalidInput("无法定位压缩包所在目录".into()))?
            .to_string_lossy()
            .into_owned(),
    };

    let base_dest = ensure_user_writable_path(&base_dest_raw, &home, true)?;
    if !base_dest.exists() {
        std::fs::create_dir_all(&base_dest)?;
    }
    if !base_dest.is_dir() {
        return Err(CoreError::InvalidInput(format!(
            "解压目标不是文件夹：{}",
            base_dest.display()
        )));
    }

    let should_create_sub = match mode {
        "smart" => inspection.smart_will_create_folder,
        "subfolder" => true,
        "here" => false,
        "custom" => create_subfolder,
        other => {
            return Err(CoreError::InvalidInput(format!(
                "未知解压模式：{}",
                other
            )));
        }
    };

    let (actual_dest, created_subfolder) = if should_create_sub {
        let folder = resolve_unique_archive_dest(&base_dest, &inspection.suggested_folder_name, true);
        std::fs::create_dir_all(&folder)?;
        (folder, true)
    } else {
        (base_dest.clone(), false)
    };

    #[cfg(target_os = "linux")]
    {
        let tool_used =
            match run_extract_linux(&archive_buf, &actual_dest, format, &inspection.tool_name) {
                Ok(t) => t,
                Err(e) => {
                    if created_subfolder {
                        let _ = std::fs::remove_dir(&actual_dest);
                    }
                    return Err(e);
                }
            };

        let select_path = if created_subfolder {
            actual_dest.to_string_lossy().into_owned()
        } else if let Some(ref single_root) = inspection.single_root_dir {
            actual_dest.join(single_root).to_string_lossy().into_owned()
        } else {
            actual_dest.to_string_lossy().into_owned()
        };

        Ok(ExtractArchiveResult {
            archive_path: inspection.archive_path,
            output_dir: actual_dest.to_string_lossy().into_owned(),
            select_path,
            mode_used: mode.to_string(),
            created_subfolder,
            extracted_count: inspection.total_entries,
            tool_used,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (format, &actual_dest, started);
        if created_subfolder {
            let _ = std::fs::remove_dir(&actual_dest);
        }
        Err(CoreError::UnsupportedPlatform(
            "解压操作仅在 SteamOS / Linux 环境下执行".into(),
        ))
    }
}

/// Compress one or more selected files/folders into a Windows-compatible `.zip` or `.tar.gz` archive.
pub fn compress_entries_windows_style(
    sources: &[String],
    dest_dir: &str,
    archive_name: &str,
    format: &str,
) -> CoreResult<CompressArchiveResult> {
    let started = Instant::now();
    if sources.is_empty() {
        return Err(CoreError::InvalidInput("请先选择要压缩的文件或文件夹".into()));
    }

    let fmt_norm = match format.trim().to_lowercase().as_str() {
        "zip" => "zip",
        "tar_gz" | "tar.gz" | "tgz" => "tar_gz",
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的压缩格式：{}（仅支持 zip / tar_gz）",
                other
            )));
        }
    };

    let home = resolve_home_dir();
    let dest_root = ensure_user_writable_path(dest_dir, &home, true)?;
    if !dest_root.is_dir() {
        return Err(CoreError::InvalidInput("输出目录不存在或不是文件夹".into()));
    }

    // Validate all sources exist and share a common parent directory so archived paths are clean relative names
    let mut common_parent: Option<PathBuf> = None;
    let mut rel_names: Vec<String> = Vec::with_capacity(sources.len());

    for raw in sources {
        let p = PathBuf::from(raw.trim());
        if !p.exists() {
            return Err(CoreError::NotFound(format!("找不到要压缩的项目：{}", p.display())));
        }
        let parent = p
            .parent()
            .ok_or_else(|| CoreError::InvalidInput("无法确定源文件所在目录".into()))?
            .to_path_buf();
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| CoreError::InvalidInput("源文件名包含无效编码".into()))?
            .to_string();

        if let Some(ref existing) = common_parent {
            if existing != &parent {
                return Err(CoreError::InvalidInput(
                    "批量压缩的项目必须位于同一目录下".into(),
                ));
            }
        } else {
            common_parent = Some(parent);
        }
        rel_names.push(name);
    }

    let parent_dir = common_parent.ok_or_else(|| CoreError::InvalidInput("未提供源文件".into()))?;

    let mut clean_name = validate_single_entry_name(archive_name)?;
    let lower = clean_name.to_lowercase();
    if fmt_norm == "zip" && !lower.ends_with(".zip") {
        clean_name.push_str(".zip");
    } else if fmt_norm == "tar_gz" && !lower.ends_with(".tar.gz") && !lower.ends_with(".tgz") {
        clean_name.push_str(".tar.gz");
    }

    let output_path = resolve_unique_archive_dest(&dest_root, &clean_name, false);
    let output_name = output_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| clean_name.clone());

    #[cfg(target_os = "linux")]
    let tool_used: String = {
        // Prefix relative items with `./` if they start with `-` to prevent CLI option injection
        let safe_rel_args: Vec<String> = rel_names
            .iter()
            .map(|n| {
                if n.starts_with('-') {
                    format!("./{}", n)
                } else {
                    n.clone()
                }
            })
            .collect();

        if fmt_norm == "zip" {
            if tool_exists("zip") {
                let cmd = build_zip_compress_command(&parent_dir, &output_path, &safe_rel_args);
                let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(CoreError::CommandFailed(if err.is_empty() {
                        "zip 压缩失败".into()
                    } else {
                        err
                    }));
                }
                "zip".into()
            } else if tool_exists("bsdtar") {
                let mut cmd = host_command("bsdtar");
                cmd.args(["--format", "zip", "-cf"])
                    .arg(&output_path)
                    .arg("-C")
                    .arg(&parent_dir)
                    .arg("--");
                for item in &rel_names {
                    cmd.arg(item);
                }
                let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(CoreError::CommandFailed(if err.is_empty() {
                        "bsdtar 创建 ZIP 失败".into()
                    } else {
                        err
                    }));
                }
                "bsdtar".into()
            } else if let Some(bin) = pick_7z_bin() {
                let mut cmd = host_command(bin);
                cmd.current_dir(&parent_dir)
                    .args(["a", "-tzip", "-y", "-p-"])
                    .arg(&output_path)
                    .arg("--");
                for item in &rel_names {
                    cmd.arg(item);
                }
                let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(CoreError::CommandFailed(if err.is_empty() {
                        format!("{} 创建 ZIP 失败", bin)
                    } else {
                        err
                    }));
                }
                bin.into()
            } else {
                return Err(CoreError::CommandFailed(
                    "系统未找到 zip / bsdtar / 7z 压缩工具".into(),
                ));
            }
        } else if tool_exists("tar") {
            let mut cmd = host_command("tar");
            cmd.args(["-czf"])
                .arg(&output_path)
                .arg("-C")
                .arg(&parent_dir)
                .arg("--");
            for item in &rel_names {
                cmd.arg(item);
            }
            let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(CoreError::CommandFailed(if err.is_empty() {
                    "tar.gz 压缩失败".into()
                } else {
                    err
                }));
            }
            "tar".into()
        } else if tool_exists("bsdtar") {
            let mut cmd = host_command("bsdtar");
            cmd.args(["-czf"])
                .arg(&output_path)
                .arg("-C")
                .arg(&parent_dir)
                .arg("--");
            for item in &rel_names {
                cmd.arg(item);
            }
            let out = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(CoreError::CommandFailed(if err.is_empty() {
                    "bsdtar 创建 tar.gz 失败".into()
                } else {
                    err
                }));
            }
            "bsdtar".into()
        } else {
            return Err(CoreError::CommandFailed(
                "系统未找到 tar / bsdtar 压缩工具".into(),
            ));
        }
    };

    #[cfg(target_os = "linux")]
    {
        let archive_size_bytes = std::fs::metadata(&output_path).map(|m| m.len()).unwrap_or(0);

        Ok(CompressArchiveResult {
            output_path: output_path.to_string_lossy().into_owned(),
            output_name,
            format: if fmt_norm == "zip" {
                "ZIP".into()
            } else {
                "TAR.GZ".into()
            },
            source_count: rel_names.len(),
            archive_size_bytes,
            tool_used,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (&parent_dir, &rel_names, &output_path, &output_name, started);
        Err(CoreError::UnsupportedPlatform(
            "压缩操作仅在 SteamOS / Linux 环境下执行".into(),
        ))
    }
}

// ==================== Mod Inspection Helpers (Untruncated Listing & Bounded Member Read) ====================

const DEFAULT_MAX_UNTRUNCATED_ENTRIES: usize = 20_000;
const HARD_MAX_UNTRUNCATED_ENTRIES: usize = 100_000;
const DEFAULT_MAX_MEMBER_BYTES: usize = 128 * 1024;
const HARD_MAX_MEMBER_BYTES: usize = 4 * 1024 * 1024;

#[cfg(target_os = "linux")]
fn read_bounded_child_stdout(
    mut cmd: std::process::Command,
    max_bytes: usize,
) -> CoreResult<Vec<u8>> {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let reached_limit = Arc::new(AtomicBool::new(false));
    let reached_limit_flag = Arc::clone(&reached_limit);

    let stdout_handle = std::thread::spawn(move || -> std::io::Result<Vec<u8>> {
        let mut buf = Vec::with_capacity(max_bytes.min(16 * 1024));
        if let Some(stdout) = stdout_pipe {
            let mut limited = stdout.take((max_bytes as u64).saturating_add(1));
            limited.read_to_end(&mut buf)?;
            if buf.len() > max_bytes {
                buf.truncate(max_bytes);
                reached_limit_flag.store(true, Ordering::Release);
            }
        }
        Ok(buf)
    });

    // Drain stderr concurrently on a separate thread to avoid stdout/stderr pipe deadlocks.
    let stderr_handle = std::thread::spawn(move || -> String {
        let mut err_buf = Vec::new();
        if let Some(stderr) = stderr_pipe {
            let _ = stderr.take(4096).read_to_end(&mut err_buf);
        }
        String::from_utf8_lossy(&err_buf).trim().to_string()
    });

    let started = Instant::now();
    let status = loop {
        if reached_limit.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let buf = stdout_handle
                .join()
                .map_err(|_| CoreError::CommandFailed("读取压缩包条目输出线程异常退出".into()))??;
            return Ok(buf);
        }
        match child.try_wait()? {
            Some(st) => break st,
            None => {
                if started.elapsed() >= ARCHIVE_LIST_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CoreError::CommandFailed("读取压缩包成员内容超时".into()));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    };

    let buf = stdout_handle
        .join()
        .map_err(|_| CoreError::CommandFailed("读取压缩包条目输出线程异常退出".into()))??;
    let err_trim = stderr_handle.join().unwrap_or_default();

    if !status.success() && buf.is_empty() {
        return Err(CoreError::CommandFailed(if err_trim.is_empty() {
            "无法从压缩包读取指定条目内容".into()
        } else {
            err_trim
        }));
    }

    Ok(buf)
}

#[cfg(target_os = "linux")]
fn read_member_with_bsdtar(
    archive_path: &Path,
    member: &str,
    limit: usize,
) -> CoreResult<Vec<u8>> {
    let mut cmd = host_command("bsdtar");
    cmd.args(["-xOf"])
        .arg(archive_path)
        .arg("--")
        .arg(member);
    let res = read_bounded_child_stdout(cmd, limit);
    if res.as_ref().map(|b| !b.is_empty()).unwrap_or(false) {
        return res;
    }
    // Retry with `./` prefix in case tar archive stored entries relative to `.`
    if !member.starts_with("./") {
        let mut cmd2 = host_command("bsdtar");
        cmd2.args(["-xOf"])
            .arg(archive_path)
            .arg("--")
            .arg(format!("./{}", member));
        if let Ok(bytes) = read_bounded_child_stdout(cmd2, limit) {
            if !bytes.is_empty() {
                return Ok(bytes);
            }
        }
    }
    res
}

#[cfg(target_os = "linux")]
fn read_member_with_tar(
    archive_path: &Path,
    member: &str,
    limit: usize,
) -> CoreResult<Vec<u8>> {
    let mut cmd = host_command("tar");
    cmd.args(["-xOf"])
        .arg(archive_path)
        .arg("--")
        .arg(member);
    let res = read_bounded_child_stdout(cmd, limit);
    if res.as_ref().map(|b| !b.is_empty()).unwrap_or(false) {
        return res;
    }
    if !member.starts_with("./") {
        let mut cmd2 = host_command("tar");
        cmd2.args(["-xOf"])
            .arg(archive_path)
            .arg("--")
            .arg(format!("./{}", member));
        if let Ok(bytes) = read_bounded_child_stdout(cmd2, limit) {
            if !bytes.is_empty() {
                return Ok(bytes);
            }
        }
    }
    res
}

/// List archive entry paths without the 500-entry UI truncation limit, bounded by `max_entries`
/// (default 20,000, hard cap 100,000). Every entry is strictly validated against Zip-Slip and
/// escaping symlinks via [`validate_archive_entry_path`].
pub fn list_archive_entry_paths_untruncated(
    path: &Path,
    max_entries: usize,
) -> CoreResult<Vec<String>> {
    let meta = std::fs::metadata(path)
        .map_err(|_| CoreError::NotFound(format!("找不到压缩包：{}", path.display())))?;
    if !meta.is_file() {
        return Err(CoreError::InvalidInput("目标不是普通压缩文件".into()));
    }

    let archive_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let format = detect_archive_format(&archive_name).ok_or_else(|| {
        CoreError::InvalidInput(format!("暂不支持该压缩格式：{}", archive_name))
    })?;

    let limit = if max_entries == 0 {
        DEFAULT_MAX_UNTRUNCATED_ENTRIES
    } else {
        max_entries.min(HARD_MAX_UNTRUNCATED_ENTRIES)
    };

    #[cfg(target_os = "linux")]
    {
        let (raw_entries, _tool) = list_archive_entries_linux(path, format)?;
        let entries = deduplicate_archive_entries(raw_entries);
        let total_uncompressed_bytes: u64 = entries
            .iter()
            .fold(0u64, |acc, e| acc.saturating_add(e.size_bytes));
        check_archive_bomb_limits(entries.len(), total_uncompressed_bytes)?;
        let mut out = Vec::with_capacity(entries.len().min(limit));
        let mut seen_paths = HashSet::new();
        for entry in entries.into_iter().take(limit) {
            let safe = validate_archive_entry_path(&entry.path, None)?;
            if seen_paths.insert(safe.clone()) {
                out.push(safe);
            }
        }
        Ok(out)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (format, limit);
        Err(CoreError::UnsupportedPlatform(
            "读取压缩包完整条目列表仅在 SteamOS / Linux 环境下支持".into(),
        ))
    }
}

/// Read up to `max_bytes` (default 128 KiB, hard cap 4 MiB) of a single validated member inside
/// an archive without extracting the entire archive to disk.
pub fn read_archive_member_bytes(
    archive_path: &Path,
    member_path: &str,
    max_bytes: usize,
) -> CoreResult<Vec<u8>> {
    let clean_member = validate_archive_entry_path(member_path, None)?;
    if clean_member.is_empty() || clean_member.ends_with('/') {
        return Err(CoreError::InvalidInput("压缩包成员路径不能为空或为目录".into()));
    }

    let meta = std::fs::metadata(archive_path)
        .map_err(|_| CoreError::NotFound(format!("找不到压缩包：{}", archive_path.display())))?;
    if !meta.is_file() {
        return Err(CoreError::InvalidInput("目标不是普通压缩文件".into()));
    }

    let archive_name = archive_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let format = detect_archive_format(&archive_name).ok_or_else(|| {
        CoreError::InvalidInput(format!("暂不支持该压缩格式：{}", archive_name))
    })?;

    let limit = if max_bytes == 0 {
        DEFAULT_MAX_MEMBER_BYTES
    } else {
        max_bytes.min(HARD_MAX_MEMBER_BYTES)
    };

    #[cfg(target_os = "linux")]
    {
        let run_unzip = || -> CoreResult<Vec<u8>> {
            if clean_member.starts_with('-') {
                return Err(CoreError::SecurityViolation(
                    "拒绝以 '-' 开头的压缩包条目传递给 unzip".into(),
                ));
            }
            let mut cmd = host_command("unzip");
            cmd.arg("-p").arg(archive_path).arg(&clean_member);
            read_bounded_child_stdout(cmd, limit)
        };

        let run_7z = |bin: &str| -> CoreResult<Vec<u8>> {
            let mut cmd = host_command(bin);
            cmd.args(["e", "-so", "-y", "-p-", "--"])
                .arg(archive_path)
                .arg(&clean_member);
            read_bounded_child_stdout(cmd, limit)
        };

        let run_unrar = || -> CoreResult<Vec<u8>> {
            let mut cmd = host_command("unrar");
            cmd.args(["p", "-inul", "-p-", "--"])
                .arg(archive_path)
                .arg(&clean_member);
            read_bounded_child_stdout(cmd, limit)
        };

        macro_rules! try_member_propagate_security {
            ($expr:expr) => {
                match $expr {
                    Ok(bytes) => return Ok(bytes),
                    Err(e @ CoreError::SecurityViolation(_)) => return Err(e),
                    Err(_) => {}
                }
            };
        }

        match format {
            ArchiveFormat::Zip => {
                if tool_exists("bsdtar") {
                    match read_member_with_bsdtar(archive_path, &clean_member, limit) {
                        Ok(bytes) if !bytes.is_empty() => return Ok(bytes),
                        Err(e @ CoreError::SecurityViolation(_)) => return Err(e),
                        _ => {}
                    }
                }
                if tool_exists("unzip") {
                    try_member_propagate_security!(run_unzip());
                }
                if let Some(bin) = pick_7z_bin() {
                    return run_7z(bin);
                }
                Err(CoreError::UnsupportedPlatform(
                    "系统缺少 bsdtar / unzip / 7z，无法读取 ZIP 成员".into(),
                ))
            }
            ArchiveFormat::Tar
            | ArchiveFormat::TarGz
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarBz2
            | ArchiveFormat::TarZst => {
                if tool_exists("bsdtar") {
                    try_member_propagate_security!(read_member_with_bsdtar(
                        archive_path,
                        &clean_member,
                        limit
                    ));
                }
                if tool_exists("tar") {
                    return read_member_with_tar(archive_path, &clean_member, limit);
                }
                Err(CoreError::UnsupportedPlatform(
                    "系统缺少 bsdtar / tar，无法读取 TAR 成员".into(),
                ))
            }
            ArchiveFormat::SevenZ => {
                if let Some(bin) = pick_7z_bin() {
                    try_member_propagate_security!(run_7z(bin));
                }
                if tool_exists("bsdtar") {
                    return read_member_with_bsdtar(archive_path, &clean_member, limit);
                }
                Err(CoreError::UnsupportedPlatform(
                    "系统缺少 7z / bsdtar，无法读取 7Z 成员".into(),
                ))
            }
            ArchiveFormat::Rar => {
                if tool_exists("bsdtar") {
                    try_member_propagate_security!(read_member_with_bsdtar(
                        archive_path,
                        &clean_member,
                        limit
                    ));
                }
                if let Some(bin) = pick_7z_bin() {
                    try_member_propagate_security!(run_7z(bin));
                }
                if tool_exists("unrar") {
                    return run_unrar();
                }
                Err(CoreError::UnsupportedPlatform(
                    "系统缺少 bsdtar / 7z / unrar，无法读取 RAR 成员".into(),
                ))
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (format, limit);
        Err(CoreError::UnsupportedPlatform(
            "读取压缩包成员字节仅在 SteamOS / Linux 环境下支持".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_compound_archive_extensions_and_strips_cleanly() {
        assert_eq!(detect_archive_format("mod_v2.tar.gz"), Some(ArchiveFormat::TarGz));
        assert_eq!(detect_archive_format("Backup.TAR.ZST"), Some(ArchiveFormat::TarZst));
        assert_eq!(detect_archive_format("Save.zip"), Some(ArchiveFormat::Zip));
        assert_eq!(detect_archive_format("ROMs.7z"), Some(ArchiveFormat::SevenZ));
        assert_eq!(detect_archive_format("Pack.rar"), Some(ArchiveFormat::Rar));
        assert_eq!(detect_archive_format("notes.txt"), None);

        assert_eq!(strip_archive_extension("Wukong_Mod.tar.gz"), "Wukong_Mod");
        assert_eq!(strip_archive_extension("ProtonGE.tar.xz"), "ProtonGE");
        assert_eq!(strip_archive_extension("SaveBackup.zip"), "SaveBackup");
    }

    #[test]
    fn blocks_zip_slip_and_symlink_escapes() {
        assert!(validate_archive_entry_path("mods/Engine.ini", None).is_ok());
        assert!(validate_archive_entry_path("./mods/Engine.ini", None).is_ok());
        assert!(validate_archive_entry_path("../evil.sh", None).is_err());
        assert!(validate_archive_entry_path("mods/../../etc/passwd", None).is_err());
        assert!(validate_archive_entry_path("/etc/shadow", None).is_err());
        assert!(validate_archive_entry_path("C:\\Windows\\system.ini", None).is_err());

        // Safe relative symlink inside archive
        assert!(validate_archive_entry_path("mod/sub/link", Some("../base.ini")).is_ok());
        // Escaping symlink
        assert!(validate_archive_entry_path("mod/link", Some("../../etc/passwd")).is_err());
        assert!(validate_archive_entry_path("mod/link", Some("/etc/passwd")).is_err());
    }

    #[test]
    fn smart_extract_distinguishes_single_folder_vs_tarbomb() {
        let single_root = vec![
            ArchiveEntryInfo {
                path: "WukongMod/".into(),
                name: "WukongMod".into(),
                is_dir: true,
                size_bytes: 0,
                depth: 0,
            },
            ArchiveEntryInfo {
                path: "WukongMod/Engine.ini".into(),
                name: "Engine.ini".into(),
                is_dir: false,
                size_bytes: 512,
                depth: 1,
            },
            ArchiveEntryInfo {
                path: "__MACOSX/._Engine.ini".into(),
                name: "._Engine.ini".into(),
                is_dir: false,
                size_bytes: 120,
                depth: 1,
            },
        ];
        let (root, create_sub, _) = analyze_archive_layout(&single_root, "WukongMod");
        assert_eq!(root.as_deref(), Some("WukongMod"));
        assert!(!create_sub);

        let tarbomb = vec![
            ArchiveEntryInfo {
                path: "Engine.ini".into(),
                name: "Engine.ini".into(),
                is_dir: false,
                size_bytes: 512,
                depth: 0,
            },
            ArchiveEntryInfo {
                path: "README.txt".into(),
                name: "README.txt".into(),
                is_dir: false,
                size_bytes: 256,
                depth: 0,
            },
        ];
        let (root2, create_sub2, _) = analyze_archive_layout(&tarbomb, "LoosePack");
        assert!(root2.is_none());
        assert!(create_sub2);
    }

    #[test]
    fn parses_bsdtar_gnu_tar_unzip_and_7z_listings() {
        let bsdtar_out = "\
drwxr-xr-x  0 deck   deck        0 Apr  1 12:00 My Mod Folder/
-rw-r--r--  0 deck   deck     4096 Apr  1 12:00 My Mod Folder/Engine Config.ini
";
        let e1 = parse_tar_verbose_listing(bsdtar_out).unwrap();
        assert_eq!(e1.len(), 2);
        assert!(e1[0].is_dir);
        assert_eq!(e1[0].name, "My Mod Folder");
        assert_eq!(e1[1].size_bytes, 4096);
        assert_eq!(e1[1].name, "Engine Config.ini");

        let gnutar_out = "\
drwxr-xr-x deck/deck         0 2026-04-01 12:00 Pack/
-rw-r--r-- deck/deck      2048 2026-04-01 12:00 Pack/save data.sav
";
        let e2 = parse_tar_verbose_listing(gnutar_out).unwrap();
        assert_eq!(e2.len(), 2);
        assert_eq!(e2[1].size_bytes, 2048);
        assert_eq!(e2[1].name, "save data.sav");

        let unzip_out = "\
Archive:  Wukong_Performance_Mod_v2.zip
  Length      Date    Time    Name
---------  ---------- -----   ----
        0  2026-04-01 10:20   WukongMod/
     1024  2026-04-01 10:20   WukongMod/Engine.ini
---------                     -------
     1024                     2 files
";
        let e3 = parse_unzip_listing(unzip_out).unwrap();
        assert_eq!(e3.len(), 2);
        assert_eq!(e3[1].path, "WukongMod/Engine.ini");
        assert_eq!(e3[1].size_bytes, 1024);

        let sevenz_out = "\
----------
Path = RetroPack
Folder = +
Size = 0

Path = RetroPack/bios/readme.txt
Folder = -
Size = 777
";
        let e4 = parse_7z_slt_listing(sevenz_out).unwrap();
        assert_eq!(e4.len(), 2);
        assert!(e4[0].is_dir);
        assert_eq!(e4[1].size_bytes, 777);
        assert_eq!(e4[1].depth, 2);
    }

    #[test]
    fn tar_parser_rejects_malicious_zip_slip_entry() {
        let bad = "-rw-r--r-- deck/deck 12 2026-04-01 12:00 ../../etc/cron.d/pwn\n";
        assert!(parse_tar_verbose_listing(bad).is_err());
    }

    #[test]
    fn mod_helpers_reject_traversal_and_invalid_members() {
        let dummy = Path::new("/nonexistent_lindeck_test.zip");
        assert!(matches!(
            read_archive_member_bytes(dummy, "../etc/passwd", 1024),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            read_archive_member_bytes(dummy, "/etc/shadow", 1024),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            read_archive_member_bytes(dummy, "folder/", 1024),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            list_archive_entry_paths_untruncated(dummy, 1000),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn unzip_listing_ignores_odd_dashes_in_zip_comments() {
        let unzip_with_comment = "\
Archive:  commented.zip
---- odd comment line 1
---- odd comment line 2
---- odd comment line 3
  Length      Date    Time    Name
---------  ---------- -----   ----
        0  2026-05-01 09:00   ModRoot/
     2048  2026-05-01 09:00   ModRoot/pakchunk0.pak
---------                     -------
     2048                     2 files
1234  2026-05-01 09:00   ../../etc/passwd
";
        let entries = parse_unzip_listing(unzip_with_comment).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "ModRoot/");
        assert_eq!(entries[1].path, "ModRoot/pakchunk0.pak");
        assert_eq!(entries[1].size_bytes, 2048);

        // Even with odd comment dashes, a malicious entry INSIDE the table is still caught!
        let unzip_evil_inside = "\
Archive:  evil.zip
---- comment dash
  Length      Date    Time    Name
---------  ---------- -----   ----
       12  2026-05-01 09:00   ../evil.sh
---------                     -------
";
        assert!(matches!(
            parse_unzip_listing(unzip_evil_inside),
            Err(CoreError::SecurityViolation(_))
        ));
    }

    #[test]
    fn unrar_lt_parser_handles_versions_and_rejects_escapes_and_devices() {
        let unrar_ok = "\
Archive: mod.rar
Details: RAR 5

        Name: Mod/
        Type: Directory
        Size: 0

        Name: Mod/config.ini
        Type: File
        Size: 512

        Name: Mod/sub/link.ini
        Type: Symbolic link
        Size: 0
        Symlink target: ../config.ini
";
        let entries = parse_unrar_lt_listing(unrar_ok).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1].size_bytes, 512);

        // Escaping symlink (Target: syntax)
        let unrar_evil_sym = "\
Name: Mod/escape
Type: Symbolic link
Target: ../../etc/passwd
";
        assert!(matches!(
            parse_unrar_lt_listing(unrar_evil_sym),
            Err(CoreError::SecurityViolation(_))
        ));

        // Escaping root-relative hardlink
        let unrar_evil_hard = "\
Name: Mod/sub/deep/hard
Type: Hard link
Target: ../outside
";
        assert!(matches!(
            parse_unrar_lt_listing(unrar_evil_hard),
            Err(CoreError::SecurityViolation(_))
        ));

        // FIFO device rejected
        let unrar_fifo = "\
Name: Mod/pipe
Type: FIFO
Size: 0
";
        assert!(matches!(
            parse_unrar_lt_listing(unrar_fifo),
            Err(CoreError::SecurityViolation(_))
        ));
    }

    #[test]
    fn tar_parser_rejects_devices_root_hardlinks_chained_symlinks_and_arrow_tricks() {
        // Reject FIFO, char, block devices
        for line in [
            "prw-r--r-- deck/deck 0 2026-05-01 12:00 mod/fifo_pipe\n",
            "crw-rw-rw- root/root 0 2026-05-01 12:00 mod/tty0\n",
            "brw-rw---- root/disk 0 2026-05-01 12:00 mod/sda\n",
        ] {
            assert!(
                matches!(parse_tar_verbose_listing(line), Err(CoreError::SecurityViolation(_))),
                "expected device/FIFO line '{}' to be rejected",
                line.trim()
            );
        }

        // Regular file containing " -> " or " link to " must NOT be split as link
        let regular_arrow = "\
-rw-r--r-- deck/deck 42 2026-05-01 12:00 docs/guide -> v2.txt
-rw-r--r-- deck/deck 99 2026-05-01 12:00 docs/see link to readme.txt
";
        let reg_entries = parse_tar_verbose_listing(regular_arrow).unwrap();
        assert_eq!(reg_entries.len(), 2);
        assert_eq!(reg_entries[0].path, "docs/guide -> v2.txt");
        assert_eq!(reg_entries[1].path, "docs/see link to readme.txt");

        // Hardlink resolves from archive root (depth = 0), so `../` even from deep dir MUST fail
        let bad_hardlink = "hrw-r--r-- deck/deck 0 2026-05-01 12:00 a/b/c/hard link to ../secret\n";
        assert!(matches!(
            parse_tar_verbose_listing(bad_hardlink),
            Err(CoreError::SecurityViolation(_))
        ));

        // Multiple " -> " delimiters in symlink: all candidate splits validated -> rejected
        let multi_arrow = "lrwxrwxrwx deck/deck 0 2026-05-01 12:00 a/b -> ../../etc/passwd -> safe\n";
        assert!(matches!(
            parse_tar_verbose_listing(multi_arrow),
            Err(CoreError::SecurityViolation(_))
        ));

        // Traversing through symlink prefix rejected
        let sym_prefix = "\
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 mod/dir -> real
-rw-r--r-- deck/deck 10 2026-05-01 12:00 mod/dir/payload.sh
";
        assert!(matches!(
            parse_tar_verbose_listing(sym_prefix),
            Err(CoreError::SecurityViolation(_))
        ));

        // Chained relative symlinks rejected
        let chained_sym = "\
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 a/l1 -> b/l2
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 a/b/l2 -> ../real.txt
";
        assert!(matches!(
            parse_tar_verbose_listing(chained_sym),
            Err(CoreError::SecurityViolation(_))
        ));

        // Directory symlink (`-> .` or `-> ..` or trailing `/`) rejected
        for dir_sym in [
            "lrwxrwxrwx deck/deck 0 2026-05-01 12:00 a/d1 -> ..\n",
            "lrwxrwxrwx deck/deck 0 2026-05-01 12:00 a/d2 -> sub/\n",
        ] {
            assert!(matches!(
                parse_tar_verbose_listing(dir_sym),
                Err(CoreError::SecurityViolation(_))
            ));
        }
    }

    #[test]
    fn sevenz_slt_checks_hardlinks_and_device_modes() {
        let bad_hard = "\
----------
Path = sub/deep/hard
Folder = -
Size = 0
Hard Link = ../escape
";
        assert!(matches!(
            parse_7z_slt_listing(bad_hard),
            Err(CoreError::SecurityViolation(_))
        ));

        let bad_mode = "\
----------
Path = dev/node
Folder = -
Size = 0
Mode = crw-rw-rw-
";
        assert!(matches!(
            parse_7z_slt_listing(bad_mode),
            Err(CoreError::SecurityViolation(_))
        ));

        let bad_sym_mode_missing_target = "\
----------
Path = mod/sym
Folder = -
Size = 0
Mode = lrwxrwxrwx
";
        assert!(matches!(
            parse_7z_slt_listing(bad_sym_mode_missing_target),
            Err(CoreError::SecurityViolation(_))
        ));
    }

    #[test]
    fn deduplicates_entries_enforces_bomb_limits_and_passes_zip_y_flag() {
        let dup_tar = "\
drwxr-xr-x deck/deck 0 2026-05-01 12:00 Mod/
drwxr-xr-x deck/deck 0 2026-05-01 12:00 Mod/
-rw-r--r-- deck/deck 100 2026-05-01 12:00 Mod/a.txt
-rw-r--r-- deck/deck 100 2026-05-01 12:00 Mod/a.txt
";
        let entries = parse_tar_verbose_listing(dup_tar).unwrap();
        assert_eq!(entries.len(), 2);

        let deduped = deduplicate_archive_entries(vec![
            ArchiveEntryInfo {
                path: "Mod/a.txt".into(),
                name: "a.txt".into(),
                is_dir: false,
                size_bytes: 100,
                depth: 1,
            },
            ArchiveEntryInfo {
                path: "Mod/a.txt".into(),
                name: "a.txt".into(),
                is_dir: false,
                size_bytes: 100,
                depth: 1,
            },
        ]);
        assert_eq!(deduped.len(), 1);

        assert!(check_archive_bomb_limits(100, 1024).is_ok());
        assert!(matches!(
            check_archive_bomb_limits(MAX_ARCHIVE_TOTAL_ENTRIES + 1, 1024),
            Err(CoreError::SecurityViolation(_))
        ));
        assert!(matches!(
            check_archive_bomb_limits(10, MAX_ARCHIVE_TOTAL_UNCOMPRESSED_BYTES + 1),
            Err(CoreError::SecurityViolation(_))
        ));

        let cmd = build_zip_compress_command(
            Path::new("/tmp"),
            Path::new("/tmp/out.zip"),
            &["compatdata".into()],
        );
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.contains(&"-y".to_string()), "zip must receive -y to avoid following symlinks");
    }

    #[test]
    fn rejects_chained_relative_symlink_escape_in_forward_and_reverse_order() {
        // Repro: ./a/b/c/link1 -> ../../x (resolves to a/x), then ./a/b/c/link2 -> link1/../../../y (escapes!)
        let forward_tar = "\
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 ./a/b/c/link1 -> ../../x
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 ./a/b/c/link2 -> link1/../../../y
";
        assert!(
            matches!(
                parse_tar_verbose_listing(forward_tar),
                Err(CoreError::SecurityViolation(_))
            ),
            "forward chained symlink escape must be rejected"
        );

        let reverse_tar = "\
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 ./a/b/c/link2 -> link1/../../../y
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 ./a/b/c/link1 -> ../../x
";
        assert!(
            matches!(
                parse_tar_verbose_listing(reverse_tar),
                Err(CoreError::SecurityViolation(_))
            ),
            "reverse-order chained symlink escape must be rejected"
        );

        // Also verify reverse-order prefix traversal (file inside symlinked path listed BEFORE the symlink)
        let reverse_prefix_tar = "\
-rw-r--r-- deck/deck 12 2026-05-01 12:00 a/b/payload.sh
lrwxrwxrwx deck/deck 0 2026-05-01 12:00 a/b -> ../sub
";
        assert!(
            matches!(
                parse_tar_verbose_listing(reverse_prefix_tar),
                Err(CoreError::SecurityViolation(_))
            ),
            "reverse-order symlink prefix traversal must be rejected"
        );
    }

    #[test]
    fn unzip_listing_cannot_be_spoofed_by_crafted_zip_comment_table() {
        let spoofed_comment_zip = "\
Archive:  spoofed.zip
Length Date Time Name
--------- ---------- ----- ----
0 2026-01-01 00:00 ok.txt
--------- -------
  Length      Date    Time    Name
---------  ---------- -----   ----
       12  2026-05-01 09:00   ../../etc/passwd
---------                     -------
       12                     1 file
";
        assert!(
            matches!(
                parse_unzip_listing(spoofed_comment_zip),
                Err(CoreError::SecurityViolation(_))
            ),
            "crafted fake table inside ZIP comment must not hide malicious entries in real table"
        );

        // Unclosed fake table header/divider inside ZIP comment must also not skip real table
        let unclosed_comment_zip = "\
Archive:  spoofed_unclosed.zip
Length Date Time Name
--------- ---------- ----- ----
  Length      Date    Time    Name
---------  ---------- -----   ----
       12  2026-05-01 09:00   ../../etc/shadow
---------                     -------
       12                     1 file
";
        assert!(
            matches!(
                parse_unzip_listing(unclosed_comment_zip),
                Err(CoreError::SecurityViolation(_))
            ),
            "unclosed fake table inside ZIP comment must not hide malicious entries in real table"
        );
    }
}
