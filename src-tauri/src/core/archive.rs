use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
use crate::core::files::{ensure_user_writable_path, validate_single_entry_name};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;

#[cfg(target_os = "linux")]
const MAX_LISTED_ENTRIES: usize = 500;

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

/// Strictly validate an archive entry path (and optional symlink target) against Zip-Slip & path escapes.
pub fn validate_archive_entry_path(
    raw_path: &str,
    link_target: Option<&str>,
) -> CoreResult<String> {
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

    if let Some(target) = link_target {
        let t = target.trim().replace('\\', "/");
        if t.starts_with('/') {
            return Err(CoreError::SecurityViolation(format!(
                "检测到指向绝对路径的符号链接（安全风险），已拒绝解压：{} -> {}",
                raw_path, target
            )));
        }
        let mut cur_depth: isize = depth.saturating_sub(1) as isize;
        for seg in t.split('/') {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." {
                cur_depth -= 1;
                if cur_depth < 0 {
                    return Err(CoreError::SecurityViolation(format!(
                        "检测到逃逸目标目录的符号链接（安全风险），已拒绝解压：{} -> {}",
                        raw_path, target
                    )));
                }
            } else {
                cur_depth += 1;
            }
        }
    }

    Ok(rel.to_string())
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

/// Parse `bsdtar -tvf` or GNU `tar -tvf` output lines, validating every entry and link target.
pub fn parse_tar_verbose_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let mut out = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first_char = trimmed.chars().next().unwrap_or('-');
        if !matches!(first_char, '-' | 'd' | 'l' | 'h' | 'c' | 'b' | 'p') {
            continue;
        }
        let is_dir = first_char == 'd';
        let is_link = first_char == 'l' || first_char == 'h';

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

        let (raw_path, link_target) = if is_link {
            if let Some((left, right)) = raw_tail.split_once(" -> ") {
                (left, Some(right))
            } else if let Some((left, right)) = raw_tail.split_once(" link to ") {
                (left, Some(right))
            } else {
                (raw_tail, None)
            }
        } else {
            (raw_tail, None)
        };

        let safe_rel = validate_archive_entry_path(raw_path, link_target)?;
        let entry_is_dir = is_dir || raw_path.ends_with('/');
        if let Some(info) = build_entry_info(safe_rel, entry_is_dir, size_bytes) {
            out.push(info);
        }
    }

    Ok(out)
}

/// Parse `unzip -l` output into validated archive entries.
pub fn parse_unzip_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let mut out = Vec::new();
    let mut in_table = false;

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("----") {
            in_table = !in_table;
            continue;
        }
        if !in_table || trimmed.is_empty() {
            continue;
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
        let safe_rel = validate_archive_entry_path(raw_path, None)?;
        if let Some(info) = build_entry_info(safe_rel, is_dir, size_bytes) {
            out.push(info);
        }
    }

    Ok(out)
}

/// Parse `7z l -slt` technical listing into validated archive entries.
pub fn parse_7z_slt_listing(output: &str) -> CoreResult<Vec<ArchiveEntryInfo>> {
    let mut out = Vec::new();
    let mut past_header = false;
    let mut cur_path: Option<String> = None;
    let mut cur_size: u64 = 0;
    let mut cur_is_dir = false;
    let mut cur_symlink: Option<String> = None;

    let flush = |out: &mut Vec<ArchiveEntryInfo>,
                 cur_path: &mut Option<String>,
                 cur_size: &mut u64,
                 cur_is_dir: &mut bool,
                 cur_symlink: &mut Option<String>|
     -> CoreResult<()> {
        if let Some(raw_p) = cur_path.take() {
            let safe_rel = validate_archive_entry_path(&raw_p, cur_symlink.as_deref())?;
            let is_dir = *cur_is_dir || raw_p.ends_with('/') || raw_p.ends_with('\\');
            if let Some(info) = build_entry_info(safe_rel, is_dir, *cur_size) {
                out.push(info);
            }
        }
        *cur_size = 0;
        *cur_is_dir = false;
        *cur_symlink = None;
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
            flush(&mut out, &mut cur_path, &mut cur_size, &mut cur_is_dir, &mut cur_symlink)?;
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
                "Symbolic Link" => cur_symlink = Some(v.to_string()),
                _ => {}
            }
        }
    }
    flush(&mut out, &mut cur_path, &mut cur_size, &mut cur_is_dir, &mut cur_symlink)?;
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

#[cfg(target_os = "linux")]
fn list_archive_entries_linux(
    archive: &Path,
    format: ArchiveFormat,
) -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
    let run_bsdtar = || -> CoreResult<(Vec<ArchiveEntryInfo>, String)> {
        let out = host_command("bsdtar")
            .env("LC_TIME", "C")
            .args(["-tvf"])
            .arg(archive)
            .output()?;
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
        let out = host_command("tar")
            .env("LC_TIME", "C")
            .args(["-tvf"])
            .arg(archive)
            .output()?;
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
        let out = host_command("unzip")
            .env("LC_TIME", "C")
            .args(["-l"])
            .arg(archive)
            .output()?;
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
        let out = host_command(bin)
            .args(["l", "-slt", "--"])
            .arg(archive)
            .output()?;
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

    match format {
        ArchiveFormat::Zip => {
            if tool_exists("bsdtar") {
                if let Ok(res) = run_bsdtar() {
                    return Ok(res);
                }
            }
            if tool_exists("unzip") {
                return run_unzip();
            }
            if let Some(bin) = pick_7z_bin() {
                return run_7z(bin);
            }
            Err(CoreError::CommandFailed(
                "系统未找到 bsdtar / unzip / 7z 解压工具".into(),
            ))
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarZst => {
            if tool_exists("bsdtar") {
                if let Ok(res) = run_bsdtar() {
                    return Ok(res);
                }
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
                return run_7z(bin);
            }
            if tool_exists("bsdtar") {
                return run_bsdtar();
            }
            Err(CoreError::CommandFailed(
                "未找到 7z 或 bsdtar 工具，无法解析 .7z 压缩包".into(),
            ))
        }
        ArchiveFormat::Rar => {
            if tool_exists("bsdtar") {
                if let Ok(res) = run_bsdtar() {
                    return Ok(res);
                }
            }
            if let Some(bin) = pick_7z_bin() {
                if let Ok(res) = run_7z(bin) {
                    return Ok(res);
                }
            }
            if tool_exists("unrar") {
                let out = host_command("unrar")
                    .args(["lb", "--"])
                    .arg(archive)
                    .output()?;
                if out.status.success() {
                    let mut entries = Vec::new();
                    for line in String::from_utf8_lossy(&out.stdout).lines() {
                        let raw = line.trim();
                        if raw.is_empty() {
                            continue;
                        }
                        let is_dir = raw.ends_with('/') || raw.ends_with('\\');
                        let safe_rel = validate_archive_entry_path(raw, None)?;
                        if let Some(info) = build_entry_info(safe_rel, is_dir, 0) {
                            entries.push(info);
                        }
                    }
                    return Ok((entries, "unrar".into()));
                }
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
    format: ArchiveFormat,
) -> CoreResult<String> {
    let run_bsdtar = || -> CoreResult<String> {
        let out = host_command("bsdtar")
            .args([
                "--no-same-owner",
                "--no-same-permissions",
                "-xf",
            ])
            .arg(archive)
            .arg("-C")
            .arg(dest_dir)
            .output()?;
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
        let out = host_command("tar")
            .args(["--no-same-owner", "--no-same-permissions", "-xf"])
            .arg(archive)
            .arg("-C")
            .arg(dest_dir)
            .output()?;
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
        let out = host_command("unzip")
            .args(["-q", "-o"])
            .arg(archive)
            .arg("-d")
            .arg(dest_dir)
            .output()?;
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
        let out = host_command(bin)
            .args(["x", "-y", &out_flag, "--"])
            .arg(archive)
            .output()?;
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

    match format {
        ArchiveFormat::Zip => {
            if tool_exists("bsdtar") {
                if let Ok(t) = run_bsdtar() {
                    return Ok(t);
                }
            }
            if tool_exists("unzip") {
                return run_unzip();
            }
            if let Some(bin) = pick_7z_bin() {
                return run_7z(bin);
            }
            Err(CoreError::CommandFailed("未找到可用的 ZIP 解压工具".into()))
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarZst => {
            if tool_exists("bsdtar") {
                if let Ok(t) = run_bsdtar() {
                    return Ok(t);
                }
            }
            if tool_exists("tar") {
                return run_gnu_tar();
            }
            Err(CoreError::CommandFailed("未找到可用的 TAR 解压工具".into()))
        }
        ArchiveFormat::SevenZ => {
            if let Some(bin) = pick_7z_bin() {
                return run_7z(bin);
            }
            if tool_exists("bsdtar") {
                return run_bsdtar();
            }
            Err(CoreError::CommandFailed("未找到 7z / bsdtar 解压工具".into()))
        }
        ArchiveFormat::Rar => {
            if tool_exists("unrar") {
                let mut dest_with_slash = dest_dir.to_string_lossy().into_owned();
                if !dest_with_slash.ends_with('/') {
                    dest_with_slash.push('/');
                }
                let out = host_command("unrar")
                    .args(["x", "-o+", "-y", "--"])
                    .arg(archive)
                    .arg(&dest_with_slash)
                    .output()?;
                if out.status.success() {
                    return Ok("unrar".into());
                }
            }
            if tool_exists("bsdtar") {
                if let Ok(t) = run_bsdtar() {
                    return Ok(t);
                }
            }
            if let Some(bin) = pick_7z_bin() {
                return run_7z(bin);
            }
            Err(CoreError::CommandFailed(
                "缺少 RAR 解压工具（建议在 Discover 安装或使用 ZIP / 7Z 格式）".into(),
            ))
        }
    }
}

/// Inspect an archive's contents, validate Zip-Slip safety, and compute Smart Extract recommendation.
pub fn inspect_archive(archive_path: &str) -> CoreResult<ArchiveInspection> {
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
            Ok((all_entries, tool_name)) => {
                let total_entries = all_entries.len();
                let dir_count = all_entries.iter().filter(|e| e.is_dir).count();
                let file_count = total_entries.saturating_sub(dir_count);
                let total_uncompressed_bytes: u64 = all_entries.iter().map(|e| e.size_bytes).sum();
                let (single_root_dir, smart_will_create_folder, smart_hint) =
                    analyze_archive_layout(&all_entries, &suggested_folder_name);

                let truncated = total_entries > MAX_LISTED_ENTRIES;
                let entries = if truncated {
                    all_entries.into_iter().take(MAX_LISTED_ENTRIES).collect()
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
        let tool_used = match run_extract_linux(&archive_buf, &actual_dest, format) {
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
                let mut cmd = host_command("zip");
                cmd.current_dir(&parent_dir)
                    .args(["-r", "-q"])
                    .arg(&output_path);
                for item in &safe_rel_args {
                    cmd.arg(item);
                }
                let out = cmd.output()?;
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
                let out = cmd.output()?;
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
                    .args(["a", "-tzip", "-y"])
                    .arg(&output_path)
                    .arg("--");
                for item in &rel_names {
                    cmd.arg(item);
                }
                let out = cmd.output()?;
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
            let out = cmd.output()?;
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
            let out = cmd.output()?;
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

    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut buf = Vec::with_capacity(max_bytes.min(16 * 1024));
    let mut reached_limit = false;

    if let Some(mut stdout) = child.stdout.take() {
        let mut limited = stdout.by_ref().take((max_bytes as u64).saturating_add(1));
        limited.read_to_end(&mut buf)?;
        if buf.len() > max_bytes {
            buf.truncate(max_bytes);
            reached_limit = true;
        }
        drop(stdout);
    }

    if reached_limit {
        // Stop streaming remaining megabytes of large binary members (e.g., .pak magic checks)
        let _ = child.kill();
        let _ = child.wait();
        return Ok(buf);
    }

    let status = child.wait()?;
    if !status.success() && buf.is_empty() {
        let mut err_str = String::new();
        if let Some(stderr) = child.stderr.take() {
            let _ = stderr.take(1024).read_to_string(&mut err_str);
        }
        let err_trim = err_str.trim();
        return Err(CoreError::CommandFailed(if err_trim.is_empty() {
            "无法从压缩包读取指定条目内容".into()
        } else {
            err_trim.to_string()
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
        let (entries, _tool) = list_archive_entries_linux(path, format)?;
        let mut out = Vec::with_capacity(entries.len().min(limit));
        for entry in entries.into_iter().take(limit) {
            let safe = validate_archive_entry_path(&entry.path, None)?;
            out.push(safe);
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
            cmd.args(["e", "-so", "-y", "--"])
                .arg(archive_path)
                .arg(&clean_member);
            read_bounded_child_stdout(cmd, limit)
        };

        let run_unrar = || -> CoreResult<Vec<u8>> {
            let mut cmd = host_command("unrar");
            cmd.args(["p", "-inul", "--"])
                .arg(archive_path)
                .arg(&clean_member);
            read_bounded_child_stdout(cmd, limit)
        };

        match format {
            ArchiveFormat::Zip => {
                if tool_exists("bsdtar") {
                    if let Ok(bytes) = read_member_with_bsdtar(archive_path, &clean_member, limit) {
                        if !bytes.is_empty() {
                            return Ok(bytes);
                        }
                    }
                }
                if tool_exists("unzip") {
                    if let Ok(bytes) = run_unzip() {
                        return Ok(bytes);
                    }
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
                    if let Ok(bytes) = read_member_with_bsdtar(archive_path, &clean_member, limit) {
                        return Ok(bytes);
                    }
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
                    if let Ok(bytes) = run_7z(bin) {
                        return Ok(bytes);
                    }
                }
                if tool_exists("bsdtar") {
                    return read_member_with_bsdtar(archive_path, &clean_member, limit);
                }
                Err(CoreError::UnsupportedPlatform(
                    "系统缺少 7z / bsdtar，无法读取 7Z 成员".into(),
                ))
            }
            ArchiveFormat::Rar => {
                if tool_exists("unrar") {
                    if let Ok(bytes) = run_unrar() {
                        return Ok(bytes);
                    }
                }
                if tool_exists("bsdtar") {
                    if let Ok(bytes) = read_member_with_bsdtar(archive_path, &clean_member, limit) {
                        return Ok(bytes);
                    }
                }
                if let Some(bin) = pick_7z_bin() {
                    return run_7z(bin);
                }
                Err(CoreError::UnsupportedPlatform(
                    "系统缺少 unrar / bsdtar / 7z，无法读取 RAR 成员".into(),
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
}
