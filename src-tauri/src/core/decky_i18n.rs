//! Safe, compatibility-first Chinese localization engine for Decky Loader v3 plugins.
//!
//! Architecture invariants:
//! - Pure Rust, ZERO Tauri runtime imports, `#[serde(default)]` on all serde structs.
//! - Read-only 5-way empirical auto-detection (`lindeck_patched` / `needs_repatch` /
//!   `native_zh` / `steam_tokens` / `patch_available` / `english_only`) that inspects
//!   installed bytes dynamically so native Chinese plugins are NEVER overwritten and
//!   false-positive traps (Japanese Kanji in `Decky LSFG-VK`, empty English `zhCn`
//!   stubs in `HLTB for Deck`, JSDoc comments in `Wine Cellar`) are cleanly rejected.
//! - JS-token-safe surgical UI string patcher that NEVER mutates comments, regexes,
//!   object keys, RPC calls (`call`, `callable`, `callPluginMethod`, `fetch`, `import`),
//!   equality comparisons, or non-UI props (`className`, `bottomSeparator`, etc.), and
//!   verifies identical `{ } ( ) [ ]` balance before committing any file.

use crate::core::error::{CoreError, CoreResult};
use crate::core::updater::encode_hex;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const MAX_JS_BYTES: usize = 16 * 1024 * 1024;
const MAX_LOCALE_FILE_BYTES: usize = 2 * 1024 * 1024;

pub const LINDECK_I18N_META_FILE: &str = ".lindeck-i18n.json";
pub const LINDECK_I18N_BACKUP_REL: &str = "dist/index.js.lindeck-orig";

// ==================== Public Data Models (All #[serde(default)]) ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct I18nPackEntry {
    /// "prop" | "text" | "i18n_table" | "locale"
    pub ctx: String,
    /// Required when ctx == "prop" (e.g. "label", "title", "description", "children").
    pub key: Option<String>,
    pub en: String,
    pub zh: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct I18nPack {
    pub schema_version: u32,
    pub id: String,
    pub match_dirs: Vec<String>,
    pub match_names: Vec<String>,
    /// "js_ui_literals"
    pub mode: String,
    pub min_matches: usize,
    pub version: String,
    pub entries: Vec<I18nPackEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct I18nPacksBundle {
    pub schema_version: u32,
    pub generated_at: String,
    pub packs: Vec<I18nPack>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct I18nPatchMeta {
    pub schema_version: u32,
    pub pack_id: String,
    pub pack_version: String,
    pub applied_at: String,
    pub applied_entries: usize,
    pub orig_sha256: String,
    pub patched_sha256: String,
    pub backup_rel_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PluginI18nDetection {
    /// "lindeck_patched" | "pack_upgradable" | "needs_repatch" | "native_zh" | "steam_tokens" | "patch_available" | "english_only"
    pub status: String,
    pub label: String,
    pub pack_id: Option<String>,
    pub matched_entries: usize,
    pub can_apply: bool,
    pub can_restore: bool,
    pub needs_repatch: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JsPatchOutput {
    pub patched_js: String,
    pub matched_entries: usize,
    pub total_replacements: usize,
    pub orig_sha256: String,
    pub patched_sha256: String,
}

// ==================== Embedded Offline Fallback Packs ====================

const EMBEDDED_PACKS_BUNDLE_JSON: &str =
    include_str!(concat!(env!("OUT_DIR"), "/embedded_i18n_packs.json"));

/// Parse a pack version string (e.g. `"2"`, `"2.1"`, `"v2.0.3"`) into comparable numeric segments.
fn parse_pack_version_rank(raw: &str) -> Vec<u32> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return vec![1];
    }
    let parts: Vec<u32> = trimmed
        .split(['.', '-', '_'])
        .filter_map(|seg| seg.parse::<u32>().ok())
        .collect();
    if parts.is_empty() {
        vec![1]
    } else {
        parts
    }
}

/// Compare two pack version strings (`remote` vs `current`), padding trailing zeros so `"2"` == `"2.0"`.
fn compare_pack_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let va = parse_pack_version_rank(a);
    let vb = parse_pack_version_rank(b);
    let max_len = va.len().max(vb.len());
    for i in 0..max_len {
        let xa = *va.get(i).unwrap_or(&0);
        let xb = *vb.get(i).unwrap_or(&0);
        match xa.cmp(&xb) {
            std::cmp::Ordering::Equal => continue,
            ord => return ord,
        }
    }
    std::cmp::Ordering::Equal
}

/// Load all compile-time embedded fallback packs (automatically bundled by `build.rs`).
pub fn embedded_i18n_packs() -> Vec<I18nPack> {
    let Ok(parsed) = serde_json::from_str::<Vec<I18nPack>>(EMBEDDED_PACKS_BUNDLE_JSON) else {
        return Vec::new();
    };
    parsed
        .into_iter()
        .filter(|pack| !pack.id.trim().is_empty() && !pack.entries.is_empty())
        .collect()
}

/// Parse a remote `i18n-packs.json` bundle (supports both `{schema_version, packs: [...]}`
/// and a bare JSON array `[...]`).
pub fn parse_i18n_packs_bundle_json(json_str: &str) -> CoreResult<I18nPacksBundle> {
    let val: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| CoreError::InvalidInput(format!("汉化词典包 JSON 解析失败：{}", e)))?;

    if val.is_array() {
        let packs: Vec<I18nPack> = serde_json::from_value(val)
            .map_err(|e| CoreError::InvalidInput(format!("汉化词典包数组解析失败：{}", e)))?;
        return Ok(I18nPacksBundle {
            schema_version: 1,
            generated_at: String::new(),
            packs,
        });
    }

    let bundle: I18nPacksBundle = serde_json::from_value(val)
        .map_err(|e| CoreError::InvalidInput(format!("汉化词典包结构解析失败：{}", e)))?;
    Ok(bundle)
}

/// Load effective i18n packs by merging cached remote `i18n-packs.json` (if present & valid)
/// with embedded offline fallback packs. Remote packs win only when they are new or at least
/// as recent/rich as the embedded pack so a stale on-disk cache can never downgrade newer packs.
pub fn load_effective_i18n_packs(cache_path: Option<&Path>) -> Vec<I18nPack> {
    let mut by_id: HashMap<String, I18nPack> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for pack in embedded_i18n_packs() {
        let key = pack.id.trim().to_ascii_lowercase();
        if !key.is_empty() {
            if !by_id.contains_key(&key) {
                order.push(key.clone());
            }
            by_id.insert(key, pack);
        }
    }

    if let Some(path) = cache_path {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if !meta.file_type().is_symlink() && meta.is_file() && meta.len() <= 8 * 1024 * 1024 {
                if let Ok(raw) = std::fs::read_to_string(path) {
                    if let Ok(bundle) = parse_i18n_packs_bundle_json(&raw) {
                        for pack in bundle.packs {
                            let key = pack.id.trim().to_ascii_lowercase();
                            if !key.is_empty() && !pack.entries.is_empty() {
                                let should_replace = match by_id.get(&key) {
                                    None => true,
                                    Some(existing) => match compare_pack_versions(
                                        &pack.version,
                                        &existing.version,
                                    ) {
                                        std::cmp::Ordering::Greater => true,
                                        std::cmp::Ordering::Equal => {
                                            pack.entries.len() >= existing.entries.len()
                                        }
                                        std::cmp::Ordering::Less => false,
                                    },
                                };
                                if should_replace {
                                    if !by_id.contains_key(&key) {
                                        order.push(key.clone());
                                    }
                                    by_id.insert(key, pack);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    order.into_iter().filter_map(|k| by_id.remove(&k)).collect()
}

fn normalize_match_key(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Match an installed or catalog plugin against available dictionary packs.
pub fn find_matching_pack<'a>(
    packs: &'a [I18nPack],
    dir_name: &str,
    plugin_name: &str,
) -> Option<&'a I18nPack> {
    let dir_norm = normalize_match_key(dir_name);
    let name_norm = normalize_match_key(plugin_name);

    // Pass 1: exact case-insensitive match on match_dirs or match_names
    for pack in packs {
        if pack
            .match_dirs
            .iter()
            .any(|d| !d.trim().is_empty() && d.eq_ignore_ascii_case(dir_name.trim()))
            || pack
                .match_names
                .iter()
                .any(|n| !n.trim().is_empty() && n.eq_ignore_ascii_case(plugin_name.trim()))
        {
            return Some(pack);
        }
    }

    // Pass 2: normalized alphanumeric match on match_dirs, match_names, or pack.id
    for pack in packs {
        let id_norm = normalize_match_key(&pack.id);
        let dir_hit = !dir_norm.is_empty()
            && (pack
                .match_dirs
                .iter()
                .any(|d| normalize_match_key(d) == dir_norm)
                || id_norm == dir_norm);
        let name_hit = !name_norm.is_empty()
            && (pack
                .match_names
                .iter()
                .any(|n| normalize_match_key(n) == name_norm)
                || pack
                    .match_dirs
                    .iter()
                    .any(|d| normalize_match_key(d) == name_norm)
                || id_norm == name_norm);
        if dir_hit || name_hit {
            return Some(pack);
        }
    }

    None
}

// ==================== Pure-Rust JavaScript Lexer ====================

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsTokenKind {
    Ident(String),
    StringLit { quote: char, decoded: String },
    TemplateText(String),
    RegexLit,
    Number,
    Punct(String),
}

#[derive(Debug, Clone)]
struct JsToken {
    start: usize,
    end: usize,
    kind: JsTokenKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct DelimiterCounts {
    lbrace: usize,
    rbrace: usize,
    lparen: usize,
    rparen: usize,
    lbracket: usize,
    rbracket: usize,
}

fn is_ecmascript_whitespace(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{FEFF}'
}

fn is_ident_start_byte(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_ident_continue_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn token_is_member_dot(tok: Option<&JsToken>) -> bool {
    matches!(
        tok.map(|t| &t.kind),
        Some(JsTokenKind::Punct(p)) if p == "." || p == "?."
    )
}

fn can_start_regex(tokens: &[JsToken]) -> bool {
    let Some(tok) = tokens.last() else {
        return true;
    };
    let prev = tokens.len().checked_sub(2).and_then(|j| tokens.get(j));
    match &tok.kind {
        JsTokenKind::Punct(p) => {
            if p == ")" {
                // Control-flow headers like `if (...) /re/`, `while (...) /re/`, `for (...) /re/`,
                // `for await (...) /re/`, `with (...) /re/` can be followed by a regex literal;
                // expression parens `(a + b) / 2` and calls `fn() / 2` are division.
                let mut depth = 0usize;
                let mut idx = tokens.len();
                while idx > 0 {
                    idx -= 1;
                    if let JsTokenKind::Punct(ref kp) = tokens[idx].kind {
                        if kp == ")" {
                            depth += 1;
                        } else if kp == "(" {
                            depth -= 1;
                            if depth == 0 {
                                if idx >= 1 {
                                    let before_open = idx.checked_sub(2).and_then(|m| tokens.get(m));
                                    if !token_is_member_dot(before_open) {
                                        if let JsTokenKind::Ident(ref kw) = tokens[idx - 1].kind {
                                            if matches!(
                                                kw.as_str(),
                                                "if" | "while" | "for" | "with"
                                            ) {
                                                return true;
                                            }
                                            if kw == "await" && idx >= 2 {
                                                let before_for =
                                                    idx.checked_sub(3).and_then(|m| tokens.get(m));
                                                if !token_is_member_dot(before_for)
                                                    && matches!(
                                                        &tokens[idx - 2].kind,
                                                        JsTokenKind::Ident(f) if f == "for"
                                                    )
                                                {
                                                    return true;
                                                }
                                            }
                                        }
                                    }
                                }
                                return false;
                            }
                        }
                    }
                }
                false
            } else {
                !matches!(p.as_str(), "]" | "++" | "--")
            }
        }
        JsTokenKind::Ident(w) => {
            if token_is_member_dot(prev) {
                return false;
            }
            matches!(
                w.as_str(),
                "return"
                    | "case"
                    | "throw"
                    | "in"
                    | "of"
                    | "typeof"
                    | "void"
                    | "delete"
                    | "new"
                    | "else"
                    | "do"
                    | "yield"
                    | "await"
                    | "export"
                    | "default"
            )
        }
        JsTokenKind::StringLit { .. }
        | JsTokenKind::TemplateText(_)
        | JsTokenKind::RegexLit
        | JsTokenKind::Number => false,
    }
}

fn parse_hex_u32(slice: &[u8]) -> Option<u32> {
    let s = std::str::from_utf8(slice).ok()?;
    u32::from_str_radix(s, 16).ok()
}

/// Decode a JS string body (without outer quotes), expanding `\uXXXX`, `\u{XXXXX}`, `\xXX`, and standard escapes.
fn decode_js_string_inner(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'n' => {
                    out.push('\n');
                    i += 1;
                }
                b'r' => {
                    out.push('\r');
                    i += 1;
                }
                b't' => {
                    out.push('\t');
                    i += 1;
                }
                b'b' => {
                    out.push('\u{0008}');
                    i += 1;
                }
                b'f' => {
                    out.push('\u{000C}');
                    i += 1;
                }
                b'v' => {
                    out.push('\u{000B}');
                    i += 1;
                }
                b'0' => {
                    out.push('\0');
                    i += 1;
                }
                b'\\' => {
                    out.push('\\');
                    i += 1;
                }
                b'"' => {
                    out.push('"');
                    i += 1;
                }
                b'\'' => {
                    out.push('\'');
                    i += 1;
                }
                b'`' => {
                    out.push('`');
                    i += 1;
                }
                b'\n' => {
                    // Line continuation
                    i += 1;
                }
                b'\r' => {
                    i += 1;
                    if i < bytes.len() && bytes[i] == b'\n' {
                        i += 1;
                    }
                }
                b'x' if i + 2 < bytes.len() => {
                    if let Some(code) = parse_hex_u32(&bytes[i + 1..i + 3]) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                            i += 3;
                            continue;
                        }
                    }
                    out.push('x');
                    i += 1;
                }
                b'u' => {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                        if let Some(close_rel) = bytes[i + 2..].iter().position(|&b| b == b'}') {
                            let hex = &bytes[i + 2..i + 2 + close_rel];
                            if !hex.is_empty() && hex.len() <= 6 {
                                if let Some(code) = parse_hex_u32(hex) {
                                    if let Some(ch) = char::from_u32(code) {
                                        out.push(ch);
                                        i = i + 2 + close_rel + 1;
                                        continue;
                                    }
                                }
                            }
                        }
                        out.push('u');
                        i += 1;
                    } else if i + 4 < bytes.len() {
                        if let Some(u1) = parse_hex_u32(&bytes[i + 1..i + 5]) {
                            // Handle UTF-16 surrogate pair \uD800..\uDBFF followed by \uDC00..\uDFFF
                            if (0xD800..=0xDBFF).contains(&u1)
                                && i + 10 < bytes.len()
                                && bytes[i + 5] == b'\\'
                                && bytes[i + 6] == b'u'
                            {
                                if let Some(u2) = parse_hex_u32(&bytes[i + 7..i + 11]) {
                                    if (0xDC00..=0xDFFF).contains(&u2) {
                                        let combined =
                                            0x10000 + (((u1 - 0xD800) << 10) | (u2 - 0xDC00));
                                        if let Some(ch) = char::from_u32(combined) {
                                            out.push(ch);
                                            i += 11;
                                            continue;
                                        }
                                    }
                                }
                            }
                            if let Some(ch) = char::from_u32(u1) {
                                out.push(ch);
                                i += 5;
                                continue;
                            }
                        }
                        out.push('u');
                        i += 1;
                    } else {
                        out.push('u');
                        i += 1;
                    }
                }
                _ => {
                    if let Some(ch) = raw[i..].chars().next() {
                        out.push(ch);
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
            }
        } else if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

/// Encode a Rust string into a valid JS string literal matching `quote` (`"` or `'`).
fn encode_js_string_literal(s: &str, quote: char) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    out.push(quote);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' if quote == '"' => out.push_str("\\\""),
            '\'' if quote == '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            other => out.push(other),
        }
    }
    out.push(quote);
    out
}

/// Lex JavaScript source into semantic tokens (comments stripped, regexes & template
/// expressions properly tracked, exact byte spans preserved).
fn lex_js(src: &str) -> Result<(Vec<JsToken>, DelimiterCounts), String> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut tokens: Vec<JsToken> = Vec::with_capacity(len / 8);
    let mut counts = DelimiterCounts::default();
    let mut i = 0usize;

    // Track brace depths at which an open template literal `${` started
    let mut brace_depth = 0usize;
    let mut template_expr_depths: Vec<usize> = Vec::new();

    // Skip optional UTF-8 BOM
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }

    while i < len {
        let b = bytes[i];

        // 1. Whitespace (ASCII + Unicode/ECMAScript whitespace such as U+00A0, U+FEFF, U+2028, U+2029)
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0B | 0x0C) {
            i += 1;
            continue;
        }
        if b >= 0x80 {
            if let Some(ch) = src[i..].chars().next() {
                if is_ecmascript_whitespace(ch) {
                    i += ch.len_utf8();
                    continue;
                }
            }
        }

        // 2. Comments or Regex or Division
        if b == b'/' {
            if i + 1 < len && bytes[i + 1] == b'/' {
                i += 2;
                while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
                continue;
            }
            if i + 1 < len && bytes[i + 1] == b'*' {
                i += 2;
                let mut closed = false;
                while i + 1 < len {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err("Unterminated block comment in JavaScript bundle".into());
                }
                continue;
            }
            if can_start_regex(&tokens) {
                // Attempt regex literal scan; falls back to `/` if newline/EOF reached
                let start = i;
                let mut j = i + 1;
                let mut in_class = false;
                let mut closed = false;
                while j < len {
                    let c = bytes[j];
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    if c == b'\\' {
                        j += 2;
                        continue;
                    }
                    if c == b'[' {
                        in_class = true;
                    } else if c == b']' && in_class {
                        in_class = false;
                    } else if c == b'/' && !in_class {
                        j += 1;
                        while j < len && bytes[j].is_ascii_alphabetic() {
                            j += 1;
                        }
                        closed = true;
                        break;
                    }
                    j += 1;
                }
                if closed {
                    tokens.push(JsToken {
                        start,
                        end: j,
                        kind: JsTokenKind::RegexLit,
                    });
                    i = j;
                    continue;
                }
            }
        }

        // 3. Quoted string literals ("..." or '...')
        if b == b'"' || b == b'\'' {
            let quote = b as char;
            let start = i;
            i += 1;
            let content_start = i;
            let mut closed = false;
            while i < len {
                let c = bytes[i];
                if c == b'\\' {
                    if i + 1 < len && bytes[i + 1] == b'\r' && i + 2 < len && bytes[i + 2] == b'\n'
                    {
                        i += 3;
                    } else {
                        i += 2;
                    }
                    continue;
                }
                if c == b {
                    let content_end = i;
                    i += 1;
                    let raw_inner = &src[content_start..content_end];
                    let decoded = decode_js_string_inner(raw_inner);
                    tokens.push(JsToken {
                        start,
                        end: i,
                        kind: JsTokenKind::StringLit { quote, decoded },
                    });
                    closed = true;
                    break;
                }
                if c == b'\n' || c == b'\r' {
                    return Err(format!("Unterminated string literal near byte {}", start));
                }
                i += 1;
            }
            if !closed {
                return Err(format!("Unterminated string literal at EOF (byte {})", start));
            }
            continue;
        }

        // 4. Template literal (`...` or resuming tail after `}` of `${...}`)
        let resuming_template = b == b'}'
            && brace_depth > 0
            && template_expr_depths.last().copied() == Some(brace_depth - 1);
        if b == b'`' || resuming_template {
            if resuming_template {
                template_expr_depths.pop();
                brace_depth -= 1;
                counts.rbrace += 1;
                tokens.push(JsToken {
                    start: i,
                    end: i + 1,
                    kind: JsTokenKind::Punct("}".into()),
                });
            }
            let start = i;
            i += 1;
            let content_start = i;
            let mut closed = false;
            while i < len {
                let c = bytes[i];
                if c == b'\\' {
                    i += 2;
                    continue;
                }
                if c == b'`' {
                    let raw_chunk = &src[content_start..i];
                    i += 1;
                    tokens.push(JsToken {
                        start,
                        end: i,
                        kind: JsTokenKind::TemplateText(decode_js_string_inner(raw_chunk)),
                    });
                    closed = true;
                    break;
                }
                if c == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    let raw_chunk = &src[content_start..i];
                    tokens.push(JsToken {
                        start,
                        end: i,
                        kind: JsTokenKind::TemplateText(decode_js_string_inner(raw_chunk)),
                    });
                    template_expr_depths.push(brace_depth);
                    brace_depth += 1;
                    counts.lbrace += 1;
                    tokens.push(JsToken {
                        start: i,
                        end: i + 2,
                        kind: JsTokenKind::Punct("${".into()),
                    });
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(format!("Unterminated template literal near byte {}", start));
            }
            continue;
        }

        // 5. Numbers
        if b.is_ascii_digit() || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            if b == b'0'
                && i + 1 < len
                && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
            {
                i += 2;
                while i < len && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
                    i += 1;
                    if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
                        i += 1;
                    }
                    while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                        i += 1;
                    }
                }
            }
            if i < len && bytes[i] == b'n' {
                i += 1;
            }
            tokens.push(JsToken {
                start,
                end: i,
                kind: JsTokenKind::Number,
            });
            continue;
        }

        // 6. Identifiers / Keywords
        let starts_ident = if b < 0x80 {
            is_ident_start_byte(b)
        } else {
            src[i..]
                .chars()
                .next()
                .map(|ch| !is_ecmascript_whitespace(ch))
                .unwrap_or(false)
        };
        if starts_ident {
            let start = i;
            if b < 0x80 {
                i += 1;
            } else if let Some(ch) = src[i..].chars().next() {
                i += ch.len_utf8();
            } else {
                i += 1;
            }
            while i < len {
                let cb = bytes[i];
                if cb < 0x80 {
                    if is_ident_continue_byte(cb) {
                        i += 1;
                    } else {
                        break;
                    }
                } else if let Some(ch) = src[i..].chars().next() {
                    if is_ecmascript_whitespace(ch) {
                        break;
                    }
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(JsToken {
                start,
                end: i,
                kind: JsTokenKind::Ident(src[start..i].to_string()),
            });
            continue;
        }

        // 7. Punctuators (3-char, 2-char, 1-char)
        let start = i;
        let rem = &src[i..];
        let matched_punct: &str = if rem.starts_with("===") {
            "==="
        } else if rem.starts_with("!==") {
            "!=="
        } else if rem.starts_with("...") {
            "..."
        } else if rem.starts_with(">>>") {
            ">>>"
        } else if rem.starts_with("&&=") {
            "&&="
        } else if rem.starts_with("||=") {
            "||="
        } else if rem.starts_with("??=") {
            "??="
        } else if rem.starts_with("**=") {
            "**="
        } else if rem.starts_with("==") {
            "=="
        } else if rem.starts_with("!=") {
            "!="
        } else if rem.starts_with("<=") {
            "<="
        } else if rem.starts_with(">=") {
            ">="
        } else if rem.starts_with("=>") {
            "=>"
        } else if rem.starts_with("++") {
            "++"
        } else if rem.starts_with("--") {
            "--"
        } else if rem.starts_with("&&") {
            "&&"
        } else if rem.starts_with("||") {
            "||"
        } else if rem.starts_with("??") {
            "??"
        } else if rem.starts_with("?.") {
            "?."
        } else if rem.starts_with("+=") {
            "+="
        } else if rem.starts_with("-=") {
            "-="
        } else if rem.starts_with("*=") {
            "*="
        } else if rem.starts_with("/=") {
            "/="
        } else if rem.starts_with("%=") {
            "%="
        } else if rem.starts_with("<<") {
            "<<"
        } else if rem.starts_with(">>") {
            ">>"
        } else {
            &src[i..i + 1]
        };

        match matched_punct {
            "{" => {
                brace_depth += 1;
                counts.lbrace += 1;
            }
            "}" => {
                brace_depth = brace_depth.saturating_sub(1);
                counts.rbrace += 1;
            }
            "(" => counts.lparen += 1,
            ")" => counts.rparen += 1,
            "[" => counts.lbracket += 1,
            "]" => counts.rbracket += 1,
            _ => {}
        }

        i += matched_punct.len();
        tokens.push(JsToken {
            start,
            end: i,
            kind: JsTokenKind::Punct(matched_punct.to_string()),
        });
    }

    if !template_expr_depths.is_empty() {
        return Err("Unterminated template expression at EOF".into());
    }

    Ok((tokens, counts))
}

// ==================== Empirical 5-Way Auto-Detection ====================

fn is_cjk_ideograph(ch: char) -> bool {
    matches!(ch as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)
}

fn contains_kana_or_hangul(s: &str) -> bool {
    s.chars().any(|ch| {
        matches!(
            ch as u32,
            0x3040..=0x30FF // Hiragana + Katakana
                | 0x31F0..=0x31FF // Katakana Phonetic Extensions
                | 0xFF65..=0xFF9F // Halfwidth Katakana
                | 0xAC00..=0xD7AF // Hangul Syllables
                | 0x1100..=0x11FF // Hangul Jamo
        )
    })
}

fn contains_kana(s: &str) -> bool {
    s.chars().any(|ch| {
        matches!(
            ch as u32,
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF65..=0xFF9F
        )
    })
}

/// Characters that appear in Simplified Chinese UI strings and do NOT exist in
/// standard Japanese Shinjitai Kanji — eliminates false positives from Japanese `ja.json`
/// bundles (such as `Decky LSFG-VK` v0.14.4).
fn contains_simplified_chinese_marker(s: &str) -> bool {
    const SC_EXCLUSIVE: &str = "设启关闭载显隐删选认语网络游戏档页标签题图驱动连开检测录频帧补译简欢请输击备还览获错误败态权电盘键蓝证换导级默评项确账码宽带个为这说时们会从对进过发经样么让给总热统环计处调优缓据储扫缩译库栏键块";
    if s.chars().any(|c| SC_EXCLUSIVE.contains(c)) {
        return true;
    }
    const ZH_UI_WORDS: &[&str] = &[
        "插件",
        "菜单",
        "保存",
        "取消",
        "版本",
        "关于",
        "退出",
        "刷新",
        "重置",
        "修复",
        "禁用",
        "完成",
        "正在",
        "安装",
        "卸载",
        "更新",
        "启动",
        "停止",
        "重启",
        "清空",
        "清理",
        "工具",
        "帮助",
        "首页",
        "我的",
        "全部",
        "未知",
        "可用",
        "成功",
        "提示",
        "警告",
        "需要",
        "允许",
        "禁止",
        "推荐",
        "高级",
        "通用",
        "常规",
        "外观",
        "性能",
        "亮度",
        "声音",
        "音乐",
        "视频",
        "文件",
        "目录",
        "下载",
        "上传",
        "复制",
        "新建",
        "添加",
        "移除",
        "返回",
        "休眠",
        "功耗",
        "音量",
        "静音",
        "封面",
        "主题",
        "攻略",
        "手柄",
        "蓝牙",
        "兼容",
    ];
    ZH_UI_WORDS.iter().any(|w| s.contains(w))
}

fn is_lone_language_label(s: &str) -> bool {
    matches!(
        s.trim(),
        "中文"
            | "简体中文"
            | "繁體中文"
            | "繁体中文"
            | "中文(简体)"
            | "中文（简体）"
            | "中文 (简体)"
            | "中文(繁體)"
            | "汉语"
            | "漢語"
    )
}

fn is_valid_zh_ui_candidate(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > 360 {
        return false;
    }
    if is_lone_language_label(trimmed) {
        return false;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return false;
    }
    if contains_kana_or_hangul(trimmed) {
        return false;
    }
    trimmed.chars().any(is_cjk_ideograph)
}

fn count_distinct_zh_strings_in_json_value(
    val: &serde_json::Value,
    cjk_set: &mut HashSet<String>,
    sc_set: &mut HashSet<String>,
) {
    match val {
        serde_json::Value::String(s) => {
            if is_valid_zh_ui_candidate(s) {
                let t = s.trim().to_string();
                if contains_simplified_chinese_marker(&t) {
                    sc_set.insert(t.clone());
                }
                cjk_set.insert(t);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                count_distinct_zh_strings_in_json_value(item, cjk_set, sc_set);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                count_distinct_zh_strings_in_json_value(v, cjk_set, sc_set);
            }
        }
        _ => {}
    }
}

fn is_zh_locale_filename(fname_lower: &str) -> bool {
    let valid_ext = fname_lower.ends_with(".mo")
        || fname_lower.ends_with(".po")
        || fname_lower.ends_with(".json")
        || fname_lower.ends_with(".ftl");
    if !valid_ext {
        return false;
    }
    let stem = fname_lower
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(fname_lower);
    matches!(
        stem,
        "zh" | "zh-cn" | "zh_cn" | "zh-hans" | "zh_hans" | "schinese" | "zh-sg" | "zh_sg"
    ) || stem.starts_with("zh-cn")
        || stem.starts_with("zh_cn")
        || stem.starts_with("zh-hans")
        || stem.starts_with("zh_hans")
        || stem.contains("schinese")
}

fn verify_external_zh_locale_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.len() == 0
        || meta.len() as usize > MAX_LOCALE_FILE_BYTES
    {
        return false;
    }
    let lower = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if lower.ends_with(".mo") {
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        if bytes.len() < 28 {
            return false;
        }
        let magic_ok = bytes.starts_with(&[0xDE, 0x12, 0x04, 0x95])
            || bytes.starts_with(&[0x95, 0x04, 0x12, 0xDE]);
        if !magic_ok {
            return false;
        }
        if bytes.len() >= 400 {
            return true;
        }
        // Small synthetic .mo: check UTF-8 NUL-separated string table for real CJK entries
        let mut cjk = 0usize;
        for chunk in bytes[28..].split(|&b| b == 0) {
            if let Ok(s) = std::str::from_utf8(chunk) {
                if is_valid_zh_ui_candidate(s) {
                    cjk += 1;
                }
            }
        }
        return cjk >= 3;
    }

    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let mut cjk_set = HashSet::new();
    let mut sc_set = HashSet::new();

    if lower.ends_with(".json") {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
            count_distinct_zh_strings_in_json_value(&val, &mut cjk_set, &mut sc_set);
        }
        return cjk_set.len() >= 5 && sc_set.len() >= 3;
    }

    if lower.ends_with(".po") {
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("msgstr") {
                if let Some(start) = rest.find('"') {
                    if let Some(end) = rest.rfind('"') {
                        if end > start {
                            let decoded = decode_js_string_inner(&rest[start + 1..end]);
                            if is_valid_zh_ui_candidate(&decoded) {
                                let t = decoded.trim().to_string();
                                if contains_simplified_chinese_marker(&t) {
                                    sc_set.insert(t.clone());
                                }
                                cjk_set.insert(t);
                            }
                        }
                    }
                }
            }
        }
        return cjk_set.len() >= 5 && sc_set.len() >= 3;
    }

    if lower.ends_with(".ftl") {
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((_, val)) = trimmed.split_once('=') {
                if is_valid_zh_ui_candidate(val) {
                    let t = val.trim().to_string();
                    if contains_simplified_chinese_marker(&t) {
                        sc_set.insert(t.clone());
                    }
                    cjk_set.insert(t);
                }
            }
        }
        return cjk_set.len() >= 5 && sc_set.len() >= 3;
    }

    false
}

/// Check external runtime locale directories (`translations/`, `locales/`, `i18n/`, `lang/`, `localization/`)
/// for a verified non-empty Simplified Chinese locale asset (catches `PowerTools`, `SimpleDeckyTDP`, gettext `LC_MESSAGES`, etc.).
fn detect_external_zh_locale(plugin_dir: &Path) -> Option<String> {
    const LOCALE_DIRS: &[&str] = &["translations", "locales", "i18n", "lang", "localization"];

    for sub in LOCALE_DIRS {
        let dir = plugin_dir.join(sub);
        let Ok(meta) = std::fs::symlink_metadata(&dir) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(em) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if em.file_type().is_symlink() {
                continue;
            }
            let fname_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if em.is_file() {
                if is_zh_locale_filename(&fname_lower) && verify_external_zh_locale_file(&p) {
                    return Some(format!("{}/{}", sub, entry.file_name().to_string_lossy()));
                }
            } else if em.is_dir()
                && (fname_lower == "zh"
                    || fname_lower == "zh-cn"
                    || fname_lower == "zh_cn"
                    || fname_lower == "zh-hans"
                    || fname_lower == "zh_hans"
                    || fname_lower == "schinese")
            {
                if let Ok(nested) = std::fs::read_dir(&p) {
                    for ne in nested.flatten() {
                        let np = ne.path();
                        let Ok(nm) = std::fs::symlink_metadata(&np) else {
                            continue;
                        };
                        if nm.file_type().is_symlink() {
                            continue;
                        }
                        let nl = ne.file_name().to_string_lossy().to_ascii_lowercase();
                        if nm.is_file()
                            && (nl.ends_with(".mo")
                                || nl.ends_with(".po")
                                || nl.ends_with(".json")
                                || nl.ends_with(".ftl"))
                            && verify_external_zh_locale_file(&np)
                        {
                            return Some(format!(
                                "{}/{}/{}",
                                sub,
                                entry.file_name().to_string_lossy(),
                                ne.file_name().to_string_lossy()
                            ));
                        } else if nm.is_dir() && nl == "lc_messages" {
                            if let Ok(lc_entries) = std::fs::read_dir(&np) {
                                for lce in lc_entries.flatten() {
                                    let lcp = lce.path();
                                    let lcl = lce
                                        .file_name()
                                        .to_string_lossy()
                                        .to_ascii_lowercase();
                                    if (lcl.ends_with(".mo") || lcl.ends_with(".po"))
                                        && verify_external_zh_locale_file(&lcp)
                                    {
                                        return Some(format!(
                                            "{}/{}/{}/{}",
                                            sub,
                                            entry.file_name().to_string_lossy(),
                                            ne.file_name().to_string_lossy(),
                                            lce.file_name().to_string_lossy()
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

#[derive(Debug, Default)]
struct JsI18nAudit {
    distinct_cjk: usize,
    distinct_sc: usize,
    kana_strings: usize,
    steam_token_refs: usize,
    hardcoded_en_ui_props: usize,
}

fn audit_js_tokens_for_i18n(tokens: &[JsToken]) -> JsI18nAudit {
    let mut cjk_set: HashSet<String> = HashSet::new();
    let mut sc_set: HashSet<String> = HashSet::new();
    let mut kana_strings = 0usize;
    let mut steam_token_refs = 0usize;
    let mut hardcoded_en_ui_props = 0usize;

    for (i, tok) in tokens.iter().enumerate() {
        match &tok.kind {
            JsTokenKind::Ident(ident) => {
                if ident == "m_mapTokens"
                    || ident == "m_mapFallbackTokens"
                    || ident == "LocalizeString"
                {
                    steam_token_refs += 1;
                }
            }
            JsTokenKind::StringLit { decoded, .. } => {
                if contains_kana(decoded) {
                    kana_strings += 1;
                } else if is_valid_zh_ui_candidate(decoded) {
                    let t = decoded.trim().to_string();
                    if contains_simplified_chinese_marker(&t) {
                        sc_set.insert(t.clone());
                    }
                    cjk_set.insert(t);
                }

                // Count hardcoded English UI props (used to distinguish compact Steam-token plugins
                // like `Bluetooth` from large English plugins like `TabMaster` that use 1 helper).
                if i >= 2 {
                    if let (JsTokenKind::Ident(prop), JsTokenKind::Punct(colon)) =
                        (&tokens[i - 2].kind, &tokens[i - 1].kind)
                    {
                        if colon == ":"
                            && matches!(
                                prop.as_str(),
                                "label" | "title" | "description" | "strTitle" | "header"
                            )
                        {
                            let trimmed = decoded.trim();
                            if trimmed.len() >= 3
                                && !trimmed.starts_with('#')
                                && trimmed.chars().any(|c| c.is_ascii_alphabetic())
                                && !trimmed.chars().any(is_cjk_ideograph)
                            {
                                hardcoded_en_ui_props += 1;
                            }
                        }
                    }
                }
            }
            JsTokenKind::TemplateText(decoded) => {
                if contains_kana(decoded) {
                    kana_strings += 1;
                } else if is_valid_zh_ui_candidate(decoded) {
                    let t = decoded.trim().to_string();
                    if contains_simplified_chinese_marker(&t) {
                        sc_set.insert(t.clone());
                    }
                    cjk_set.insert(t);
                }
            }
            _ => {}
        }
    }

    JsI18nAudit {
        distinct_cjk: cjk_set.len(),
        distinct_sc: sc_set.len(),
        kana_strings,
        steam_token_refs,
        hardcoded_en_ui_props,
    }
}

fn is_native_zh_from_audit(audit: &JsI18nAudit, js_byte_len: usize) -> bool {
    if audit.kana_strings >= 5 {
        // Bundle contains a Japanese table (e.g. Decky LSFG-VK ja.json):
        // require strict Simplified-Chinese-exclusive markers to avoid Kanji false positives!
        audit.distinct_sc >= 8
    } else if js_byte_len < 80 * 1024 {
        audit.distinct_cjk >= 8 || (audit.distinct_cjk >= 5 && audit.distinct_sc >= 4)
    } else {
        audit.distinct_cjk >= 8 && audit.distinct_sc >= 4
    }
}

fn is_steam_tokens_from_audit(audit: &JsI18nAudit, js_byte_len: usize) -> bool {
    js_byte_len < 120 * 1024 && audit.steam_token_refs >= 1 && audit.hardcoded_en_ui_props < 6
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    encode_hex(&digest)
}

fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() as usize > max_bytes {
        return None;
    }
    std::fs::read(path).ok()
}

/// Empirical 5-way auto-detection of a Decky plugin's localization status (pure read-only userspace).
pub fn detect_plugin_i18n_status(
    plugin_dir: &Path,
    dir_name: &str,
    plugin_name: &str,
    packs: &[I18nPack],
) -> PluginI18nDetection {
    let dist_js_path = plugin_dir.join("dist").join("index.js");
    let backup_path = plugin_dir.join(LINDECK_I18N_BACKUP_REL);
    let meta_path = plugin_dir.join(LINDECK_I18N_META_FILE);

    let js_bytes = read_regular_file_bounded(&dist_js_path, MAX_JS_BYTES);
    let current_js_sha = js_bytes.as_deref().map(sha256_bytes_hex);
    let backup_exists = std::fs::symlink_metadata(&backup_path)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);

    let existing_meta: Option<I18nPatchMeta> = read_regular_file_bounded(&meta_path, 64 * 1024)
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| serde_json::from_str::<I18nPatchMeta>(&s).ok())
        .filter(|m| !m.patched_sha256.trim().is_empty());

    // 1. Check .lindeck-i18n.json FIRST: exact match -> lindeck_patched (or pack_upgradable if a richer pack is available!)
    if let Some(ref meta) = existing_meta {
        if let Some(ref cur_sha) = current_js_sha {
            if cur_sha.eq_ignore_ascii_case(meta.patched_sha256.trim()) {
                if backup_exists {
                    if let Some(pack) = find_matching_pack(packs, dir_name, plugin_name) {
                        let version_newer =
                            compare_pack_versions(&pack.version, &meta.pack_version)
                                == std::cmp::Ordering::Greater;
                        let maybe_richer = version_newer || pack.entries.len() > meta.applied_entries;
                        if maybe_richer {
                            if let Some(orig_text) = read_regular_file_bounded(&backup_path, MAX_JS_BYTES)
                                .and_then(|b| String::from_utf8(b).ok())
                            {
                                if let Ok(upgraded) = apply_i18n_pack_to_js(&orig_text, pack) {
                                    let strictly_more = upgraded.matched_entries > meta.applied_entries;
                                    let newer_diff = version_newer
                                        && upgraded.matched_entries >= meta.applied_entries
                                        && !upgraded.patched_sha256.eq_ignore_ascii_case(cur_sha);
                                    if strictly_more || newer_diff {
                                        return PluginI18nDetection {
                                            status: "pack_upgradable".into(),
                                            label: format!(
                                                "词典可升级 ({}→{} 处)",
                                                meta.applied_entries, upgraded.matched_entries
                                            ),
                                            pack_id: Some(pack.id.clone()),
                                            matched_entries: upgraded.matched_entries,
                                            can_apply: true,
                                            can_restore: true,
                                            needs_repatch: false,
                                            detail: format!(
                                                "词典「{}」已扩容升级（当前 {} 处 → 新版 {} 处），点击一键即可基于原版备份无损补全中文",
                                                pack.id, meta.applied_entries, upgraded.matched_entries
                                            ),
                                        };
                                    }
                                }
                            }
                        }
                    }
                }
                return PluginI18nDetection {
                    status: "lindeck_patched".into(),
                    label: format!("已汉化 ({} 处)", meta.applied_entries),
                    pack_id: Some(meta.pack_id.clone()),
                    matched_entries: meta.applied_entries,
                    can_apply: false,
                    can_restore: backup_exists,
                    needs_repatch: false,
                    detail: format!(
                        "已应用 LinDeck 汉化词典「{}」（共 {} 处界面文案，支持一键还原英文原版）",
                        meta.pack_id, meta.applied_entries
                    ),
                };
            }
        }
    }

    // 2. External runtime locale files (PowerTools zh-CN.mo / SimpleDeckyTDP / locales/zh-CN.json)
    if let Some(ext_rel) = detect_external_zh_locale(plugin_dir) {
        return PluginI18nDetection {
            status: "native_zh".into(),
            label: "原生中文".into(),
            pack_id: None,
            matched_entries: 0,
            can_apply: false,
            can_restore: false,
            needs_repatch: false,
            detail: format!("检测到插件自带外部中文语言包（{}），无需额外汉化", ext_rel),
        };
    }

    // 3. Inspect dist/index.js (comment-stripped, \uXXXX decoded, Kana/Hangul excluded)
    let js_text = js_bytes.and_then(|b| String::from_utf8(b).ok());
    if let Some(ref src) = js_text {
        if let Ok((tokens, _)) = lex_js(src) {
            let audit = audit_js_tokens_for_i18n(&tokens);

            if is_native_zh_from_audit(&audit, src.len()) {
                return PluginI18nDetection {
                    status: "native_zh".into(),
                    label: "原生中文".into(),
                    pack_id: None,
                    matched_entries: audit.distinct_sc.max(audit.distinct_cjk),
                    can_apply: false,
                    can_restore: false,
                    needs_repatch: false,
                    detail: format!(
                        "插件已内置简体中文界面（检测到 {} 条中文文案），自动跳过保护",
                        audit.distinct_cjk
                    ),
                };
            }

            if is_steam_tokens_from_audit(&audit, src.len()) {
                return PluginI18nDetection {
                    status: "steam_tokens".into(),
                    label: "原生中文 (跟随Steam)".into(),
                    pack_id: None,
                    matched_entries: audit.steam_token_refs,
                    can_apply: false,
                    can_restore: false,
                    needs_repatch: false,
                    detail: "插件直接调用 Steam 系统原生本地化词条，已自动随 Steam 中文显示".into(),
                };
            }
        }
    }

    // 4. Stale patch detection (plugin updated after previous LinDeck localization, and new version still lacks native zh)
    let matched_pack = find_matching_pack(packs, dir_name, plugin_name);
    if let Some(ref prev_meta) = existing_meta {
        let can_repatch = match (matched_pack, js_text.as_deref()) {
            (Some(pack), Some(src)) => apply_i18n_pack_to_js(src, pack).is_ok(),
            _ => false,
        };
        let pack_entries = matched_pack.map(|p| p.entries.len()).unwrap_or(0);
        return PluginI18nDetection {
            status: "needs_repatch".into(),
            label: "插件已更新 · 可重新汉化".into(),
            pack_id: matched_pack
                .map(|p| p.id.clone())
                .or_else(|| Some(prev_meta.pack_id.clone())),
            matched_entries: pack_entries,
            can_apply: can_repatch,
            can_restore: false,
            needs_repatch: true,
            detail: "检测到插件已被更新（dist/index.js 哈希变化），点击「重新汉化」即可为新版本补全中文".into(),
        };
    }

    // 5. Available dictionary pack check (dry-run verified against real dist/index.js!)
    if let Some(pack) = matched_pack {
        if let Some(ref src) = js_text {
            if let Ok(dry_run) = apply_i18n_pack_to_js(src, pack) {
                return PluginI18nDetection {
                    status: "patch_available".into(),
                    label: format!("支持一键汉化 ({} 处)", dry_run.matched_entries),
                    pack_id: Some(pack.id.clone()),
                    matched_entries: dry_run.matched_entries,
                    can_apply: true,
                    can_restore: false,
                    needs_repatch: false,
                    detail: format!(
                        "已匹配词典「{}」，预检命中 {} 处安全界面文案，可一键汉化并随时还原",
                        pack.id, dry_run.matched_entries
                    ),
                };
            }
        }
    }

    PluginI18nDetection {
        status: "english_only".into(),
        label: "纯英文".into(),
        pack_id: None,
        matched_entries: 0,
        can_apply: false,
        can_restore: false,
        needs_repatch: false,
        detail: "未检测到内置中文或可安全匹配的汉化词典，保持英文原版零风险运行".into(),
    }
}

// ==================== JS-Token-Safe UI String Patcher ====================

const FORBIDDEN_CALL_NAMES: &[&str] = &[
    "call",
    "callable",
    "callPluginMethod",
    "callServerMethod",
    "fetch",
    "require",
    "import",
    "addEventListener",
    "removeEventListener",
    "getItem",
    "setItem",
    "removeItem",
    "querySelector",
    "querySelectorAll",
    "getElementById",
    "getElementsByClassName",
    "createEvent",
    "dispatchEvent",
    "postMessage",
    "log",
    "warn",
    "error",
    "info",
    "debug",
    "trace",
    "addRoute",
    "removeRoute",
    "registerRoute",
    "navigate",
    "setAttribute",
    "getAttribute",
    "startsWith",
    "endsWith",
    "includes",
    "indexOf",
    "split",
    "match",
    "replace",
    "RegExp",
    "URL",
    "Error",
    "TypeError",
];

const FORBIDDEN_PROP_KEYS: &[&str] = &[
    "className",
    "class",
    "id",
    "key",
    "type",
    "src",
    "href",
    "style",
    "color",
    "name",
    "value",
    "method",
    "url",
    "endpoint",
    "route",
    "path",
    "bottomSeparator",
    "layout",
    "icon",
    "role",
    "htmlFor",
    "rel",
    "target",
    "action",
];

const SAFE_UI_TEXT_PROPS: &[&str] = &[
    "children",
    "label",
    "title",
    "description",
    "text",
    "header",
    "placeholder",
    "tooltip",
    "strTitle",
    "strDescription",
    "strOKButtonText",
    "strCancelButtonText",
    "strMiddleButtonText",
    "strText",
    "heading",
    "subtitle",
    "subTitle",
    "subtext",
    "message",
    "okText",
    "cancelText",
    "confirmText",
    "buttonText",
    "caption",
    "footer",
    "body",
    "helperText",
    "emptyText",
    "errorText",
    "statusText",
    "secondaryText",
    "hint",
    "info",
    "summary",
    "detail",
    "dialogTitle",
    "modalTitle",
    "tabTitle",
    "sectionTitle",
    "desc",
    "ariaLabel",
    "okButtonText",
    "cancelButtonText",
    "confirmButtonText",
    "closeButtonText",
    "onText",
    "offText",
    "yesText",
    "noText",
    "descriptionText",
    "titleText",
    "labelText",
    "headerText",
    "footerText",
];

#[derive(Debug, Clone)]
enum ScopeFrame {
    Call {
        is_forbidden_call: bool,
        is_create_element: bool,
        is_t_fallback: bool,
        t_arg0_is_string_lit: bool,
        t_has_safe_context: bool,
        arg_index: usize,
    },
    Paren,
    Brace {
        is_locale_obj: bool,
        is_skip_locale_obj: bool,
    },
    Bracket {
        is_children_array: bool,
    },
}

fn resolve_callee_before_lparen<'a>(
    tokens: &'a [JsToken],
    lparen_idx: usize,
) -> Option<(&'a str, Option<&'a str>)> {
    if lparen_idx == 0 {
        return None;
    }
    match &tokens[lparen_idx - 1].kind {
        JsTokenKind::Ident(name) => {
            let receiver = if lparen_idx >= 3 && token_is_member_dot(tokens.get(lparen_idx - 2)) {
                match &tokens[lparen_idx - 3].kind {
                    JsTokenKind::Ident(r) => Some(r.as_str()),
                    _ => None,
                }
            } else {
                None
            };
            Some((name.as_str(), receiver))
        }
        JsTokenKind::Punct(p) if p == ")" => {
            // Support indirect/comma calls like `(0, api.call)(...)`, `(0, r.jsx)(...)`, `(0, n.fetch)(...)`
            let mut depth = 0usize;
            let mut open_idx = None;
            let mut k = lparen_idx;
            while k > 0 {
                k -= 1;
                if let JsTokenKind::Punct(ref kp) = tokens[k].kind {
                    if kp == ")" {
                        depth += 1;
                    } else if kp == "(" {
                        depth -= 1;
                        if depth == 0 {
                            open_idx = Some(k);
                            break;
                        }
                    }
                }
            }
            let open_i = open_idx?;
            if open_i >= 1 {
                let before_open = open_i.checked_sub(2).and_then(|m| tokens.get(m));
                if !token_is_member_dot(before_open) {
                    if let JsTokenKind::Ident(ref kw) = tokens[open_i - 1].kind {
                        if matches!(
                            kw.as_str(),
                            "if" | "for" | "while" | "switch" | "catch" | "with"
                        ) {
                            return None;
                        }
                    }
                }
            }
            if lparen_idx >= open_i + 3 {
                if let JsTokenKind::Ident(name) = &tokens[lparen_idx - 2].kind {
                    let receiver = if lparen_idx >= open_i + 5
                        && token_is_member_dot(tokens.get(lparen_idx - 3))
                    {
                        match &tokens[lparen_idx - 4].kind {
                            JsTokenKind::Ident(r) => Some(r.as_str()),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    return Some((name.as_str(), receiver));
                }
            }
            None
        }
        _ => None,
    }
}

fn is_comparison_punct(tok: Option<&JsToken>) -> bool {
    matches!(
        tok.map(|t| &t.kind),
        Some(JsTokenKind::Punct(p)) if matches!(p.as_str(), "===" | "!==" | "==" | "!=")
    )
}

fn is_target_locale_identifier(ident: &str) -> bool {
    matches!(
        ident,
        "zhCn"
            | "zhCN"
            | "zh_CN"
            | "zh_cn"
            | "zhHans"
            | "zh_Hans"
            | "schinese"
            | "zhCN_default"
            | "en"
            | "enUS"
            | "en_US"
            | "en_us"
            | "enUs"
            | "english"
            | "en_default"
            | "enUS_default"
            | "template"
            | "en_GB"
            | "enGB"
    )
}

fn is_skip_locale_identifier(ident: &str) -> bool {
    matches!(
        ident,
        "ja" | "jp"
            | "jaJP"
            | "ja_JP"
            | "japanese"
            | "ko"
            | "kr"
            | "koKR"
            | "ko_KR"
            | "korean"
            | "de"
            | "deDE"
            | "fr"
            | "frFR"
            | "es"
            | "esES"
            | "it"
            | "pt"
            | "ptBR"
            | "ru"
            | "ruRU"
            | "pl"
            | "uk"
            | "tr"
            | "vi"
            | "nl"
            | "sv"
            | "cs"
            | "hu"
            | "th"
            | "zhTw"
            | "zhTW"
            | "zh_TW"
            | "tchinese"
    )
}

/// Resolve the object property key feeding a string literal at `idx`, supporting direct `key: "str"`,
/// ternary `key: cond ? "a" : "b"` (including nested branches), and logical `key: cond && "a"` / `||` / `??`.
fn resolve_enclosing_prop_key(tokens: &[JsToken], idx: usize) -> Option<String> {
    if idx < 2 {
        return None;
    }

    // Fast path: direct `key: "str"` (excluding ternary `cond ? a.b : "str"`)
    if matches!(&tokens[idx - 1].kind, JsTokenKind::Punct(p) if p == ":") {
        let prev3 = idx.checked_sub(3).and_then(|j| tokens.get(j));
        let looks_like_prop = match prev3.map(|t| &t.kind) {
            None => true,
            Some(JsTokenKind::Punct(p)) => p == "{" || p == ",",
            _ => false,
        };
        if looks_like_prop {
            match &tokens[idx - 2].kind {
                JsTokenKind::Ident(k) => {
                    if FORBIDDEN_PROP_KEYS.contains(&k.as_str()) {
                        return None;
                    }
                    return Some(k.clone());
                }
                JsTokenKind::StringLit { decoded, .. } => {
                    if FORBIDDEN_PROP_KEYS.contains(&decoded.as_str()) {
                        return None;
                    }
                    return Some(decoded.clone());
                }
                _ => {}
            }
        }
    }

    // Extended path: ternary `key: cond ? "A" : "B"` or logical `key: cond && "A"` / `||` / `??`
    let prev_is_expr_op = matches!(
        &tokens[idx - 1].kind,
        JsTokenKind::Punct(p) if matches!(p.as_str(), "?" | ":" | "&&" | "||" | "??")
    );
    if !prev_is_expr_op {
        return None;
    }

    let mut depth: i32 = 0;
    let scan_limit = idx.saturating_sub(32);
    let mut j = idx - 1;
    while j > scan_limit {
        j -= 1;
        match &tokens[j].kind {
            JsTokenKind::Punct(p) => match p.as_str() {
                ")" | "]" | "}" => depth += 1,
                "(" | "[" | "{" => {
                    if depth == 0 {
                        return None;
                    }
                    depth -= 1;
                }
                "," | ";" => {
                    if depth == 0 {
                        return None;
                    }
                }
                ":" if depth == 0 => {
                    if j >= 1 {
                        let before_k = j.checked_sub(2).and_then(|m| tokens.get(m));
                        let at_prop_start = match before_k.map(|t| &t.kind) {
                            None => true,
                            Some(JsTokenKind::Punct(bp)) => matches!(bp.as_str(), "{" | ","),
                            _ => false,
                        };
                        if at_prop_start {
                            match &tokens[j - 1].kind {
                                JsTokenKind::Ident(k) => {
                                    if !FORBIDDEN_PROP_KEYS.contains(&k.as_str()) {
                                        return Some(k.clone());
                                    }
                                    return None;
                                }
                                JsTokenKind::StringLit { decoded, .. } => {
                                    if !FORBIDDEN_PROP_KEYS.contains(&decoded.as_str()) {
                                        return Some(decoded.clone());
                                    }
                                    return None;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    None
}

/// Match exact `raw_val` or whitespace-trimmed `raw_val` while preserving outer spaces.
fn lookup_with_outer_ws<'p, F>(raw_val: &str, lookup: F) -> Option<(usize, String)>
where
    F: Fn(&str) -> Option<(usize, &'p str)>,
{
    if let Some((idx, zh)) = lookup(raw_val) {
        return Some((idx, zh.to_string()));
    }
    let trimmed = raw_val.trim();
    if trimmed.len() != raw_val.len() && !trimmed.is_empty() {
        if let Some((idx, zh)) = lookup(trimmed) {
            let lead_len = raw_val.len() - raw_val.trim_start().len();
            let trail_len = raw_val.len() - raw_val.trim_end().len();
            let lead = &raw_val[..lead_len];
            let trail = &raw_val[raw_val.len() - trail_len..];
            return Some((idx, format!("{}{}{}", lead, zh, trail)));
        }
    }
    None
}

/// Apply a curated dictionary pack to a plugin's `dist/index.js` source using a pure-Rust
/// JS-token-safe structural context tracker and post-patch delimiter balance verifier.
pub fn apply_i18n_pack_to_js(source_js: &str, pack: &I18nPack) -> CoreResult<JsPatchOutput> {
    if pack.entries.is_empty() {
        return Err(CoreError::InvalidInput("汉化词典包为空，无法应用".into()));
    }

    let (tokens, before_counts) = lex_js(source_js)
        .map_err(|e| CoreError::InvalidInput(format!("源 dist/index.js 词法解析失败：{}", e)))?;

    // Index pack entries by key -> en -> (idx, zh) for ctx == "prop",
    // by en for ctx == "text", and by en for ctx == "i18n_table" / "locale".
    let mut prop_map: HashMap<&str, HashMap<&str, (usize, &str)>> = HashMap::new();
    let mut text_map: HashMap<&str, (usize, &str)> = HashMap::new();
    let mut locale_map: HashMap<&str, (usize, &str)> = HashMap::new();

    for (entry_idx, entry) in pack.entries.iter().enumerate() {
        if entry.en.is_empty() || entry.zh.is_empty() {
            continue;
        }
        match entry.ctx.trim() {
            "prop" => {
                if let Some(ref k) = entry.key {
                    let key = k.trim();
                    if !key.is_empty() && !FORBIDDEN_PROP_KEYS.contains(&key) {
                        prop_map
                            .entry(key)
                            .or_default()
                            .entry(entry.en.as_str())
                            .or_insert((entry_idx, entry.zh.as_str()));
                    }
                }
            }
            "text" => {
                text_map
                    .entry(entry.en.as_str())
                    .or_insert((entry_idx, entry.zh.as_str()));
            }
            "i18n_table" | "locale" => {
                locale_map
                    .entry(entry.en.as_str())
                    .or_insert((entry_idx, entry.zh.as_str()));
            }
            _ => {}
        }
    }

    // Pre-pass: collect single-assignment `var|let|const IDENT = "StringLit"` bindings so
    // Rollup-hoisted locale tables (`var clean$1 = "Clean"; var zhCn = { clean: clean$1 }`) can be patched safely.
    let mut hoisted_decl_counts: HashMap<&str, usize> = HashMap::new();
    let mut hoisted_decl_tok: HashMap<&str, usize> = HashMap::new();
    if tokens.len() >= 4 {
        for j in 0..(tokens.len() - 3) {
            if matches!(&tokens[j].kind, JsTokenKind::Ident(kw) if kw == "var" || kw == "let" || kw == "const")
            {
                if let (
                    JsTokenKind::Ident(var_name),
                    JsTokenKind::Punct(eq),
                    JsTokenKind::StringLit { .. },
                ) = (&tokens[j + 1].kind, &tokens[j + 2].kind, &tokens[j + 3].kind)
                {
                    if eq == "=" {
                        let c = hoisted_decl_counts.entry(var_name.as_str()).or_insert(0);
                        *c += 1;
                        hoisted_decl_tok.insert(var_name.as_str(), j + 3);
                    }
                }
            }
        }
    }

    let mut stack: Vec<ScopeFrame> = Vec::with_capacity(64);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut edited_starts: HashSet<usize> = HashSet::new();
    let mut matched_entry_indices: HashSet<usize> = HashSet::new();

    for i in 0..tokens.len() {
        let tok = &tokens[i];
        match &tok.kind {
            JsTokenKind::Punct(p) => match p.as_str() {
                "(" => {
                    if let Some((callee, receiver)) = resolve_callee_before_lparen(&tokens, i) {
                        let callee_is_control_flow = matches!(
                            callee,
                            "if" | "for" | "while" | "switch" | "catch" | "with"
                        ) && receiver.is_none();
                        if callee_is_control_flow {
                            stack.push(ScopeFrame::Paren);
                        } else {
                            let is_forbidden_call = FORBIDDEN_CALL_NAMES.contains(&callee);
                            // Only classic `createElement(type, props, ...children)` puts UI children at arg_index >= 2.
                            // Modern `jsx`/`jsxs`/`jsxDEV` put React `key` at arg_index == 2!
                            let is_create_element = callee == "createElement";
                            let is_t_fallback = matches!(callee, "t" | "tr" | "i18n");
                            let t_has_safe_context = if is_t_fallback {
                                let explicit_i18n_receiver = receiver
                                    .map(|r| {
                                        matches!(
                                            r.to_ascii_lowercase().as_str(),
                                            "i18n"
                                                | "i18next"
                                                | "intl"
                                                | "l10n"
                                                | "locale"
                                                | "translator"
                                                | "localization"
                                        )
                                    })
                                    .unwrap_or(false)
                                    || matches!(callee, "tr" | "i18n");
                                let prop_safe = matches!(&tokens[i - 1].kind, JsTokenKind::Ident(id) if matches!(id.as_str(), "t" | "tr" | "i18n"))
                                    && resolve_enclosing_prop_key(&tokens, i - 1)
                                        .map(|k| SAFE_UI_TEXT_PROPS.contains(&k.as_str()))
                                        .unwrap_or(false);
                                let jsx_child_safe = stack
                                    .iter()
                                    .rev()
                                    .find(|f| !matches!(f, ScopeFrame::Paren))
                                    .map(|f| {
                                        matches!(
                                            f,
                                            ScopeFrame::Call {
                                                is_create_element: true,
                                                arg_index,
                                                ..
                                            } if *arg_index >= 2
                                        ) || matches!(
                                            f,
                                            ScopeFrame::Bracket {
                                                is_children_array: true,
                                            }
                                        )
                                    })
                                    .unwrap_or(false);
                                explicit_i18n_receiver || prop_safe || jsx_child_safe
                            } else {
                                false
                            };
                            stack.push(ScopeFrame::Call {
                                is_forbidden_call,
                                is_create_element,
                                is_t_fallback,
                                t_arg0_is_string_lit: false,
                                t_has_safe_context,
                                arg_index: 0,
                            });
                        }
                    } else {
                        stack.push(ScopeFrame::Paren);
                    }
                }
                ")" => {
                    while let Some(top) = stack.pop() {
                        if matches!(top, ScopeFrame::Call { .. } | ScopeFrame::Paren) {
                            break;
                        }
                    }
                }
                "{" | "${" => {
                    let mut is_locale_obj = false;
                    let mut is_skip_locale_obj = false;
                    if p == "{" {
                        // Inherit enclosing locale object status (e.g. `en: { translation: { ... } }`)
                        for frame in stack.iter().rev() {
                            if let ScopeFrame::Brace {
                                is_locale_obj: enc_loc,
                                is_skip_locale_obj: enc_skip,
                            } = frame
                            {
                                is_locale_obj = *enc_loc;
                                is_skip_locale_obj = *enc_skip;
                                break;
                            }
                        }
                        if !is_skip_locale_obj && i >= 2 {
                            let prev1 = &tokens[i - 1].kind;
                            let prev2 = &tokens[i - 2].kind;
                            if matches!(prev1, JsTokenKind::Punct(op) if op == "=" || op == ":") {
                                let name_opt = match prev2 {
                                    JsTokenKind::Ident(id) => Some(id.as_str()),
                                    JsTokenKind::StringLit { decoded, .. } => {
                                        Some(decoded.as_str())
                                    }
                                    _ => None,
                                };
                                if let Some(nm) = name_opt {
                                    if is_skip_locale_identifier(nm) {
                                        is_skip_locale_obj = true;
                                        is_locale_obj = false;
                                    } else if is_target_locale_identifier(nm) {
                                        is_locale_obj = true;
                                    }
                                }
                            }
                        }
                    }
                    stack.push(ScopeFrame::Brace {
                        is_locale_obj,
                        is_skip_locale_obj,
                    });
                }
                "}" => {
                    while let Some(top) = stack.pop() {
                        if matches!(top, ScopeFrame::Brace { .. }) {
                            break;
                        }
                    }
                }
                "[" => {
                    let is_children_array = i >= 2
                        && matches!(&tokens[i - 1].kind, JsTokenKind::Punct(c) if c == ":")
                        && matches!(&tokens[i - 2].kind, JsTokenKind::Ident(k) if k == "children");
                    stack.push(ScopeFrame::Bracket { is_children_array });
                }
                "]" => {
                    while let Some(top) = stack.pop() {
                        if matches!(top, ScopeFrame::Bracket { .. }) {
                            break;
                        }
                    }
                }
                "," => {
                    if let Some(ScopeFrame::Call { arg_index, .. }) = stack.last_mut() {
                        *arg_index += 1;
                    }
                }
                _ => {}
            },
            JsTokenKind::Ident(ident_name) => {
                // Support Rollup-hoisted string bindings referenced inside a target locale object:
                // e.g. `var clean$1 = "Clean"; var zhCn = { clean: clean$1 };`
                if let Some(ScopeFrame::Brace {
                    is_locale_obj: true,
                    is_skip_locale_obj: false,
                }) = stack.last()
                {
                    if i >= 2
                        && matches!(&tokens[i - 1].kind, JsTokenKind::Punct(p) if p == ":")
                        && hoisted_decl_counts.get(ident_name.as_str()).copied() == Some(1)
                    {
                        if let Some(&decl_tok_idx) = hoisted_decl_tok.get(ident_name.as_str()) {
                            let decl_tok = &tokens[decl_tok_idx];
                            if !edited_starts.contains(&decl_tok.start) {
                                if let JsTokenKind::StringLit { quote, decoded } = &decl_tok.kind {
                                    let repl = lookup_with_outer_ws(decoded, |en| {
                                        locale_map
                                            .get(en)
                                            .or_else(|| text_map.get(en))
                                            .copied()
                                    });
                                    if let Some((entry_idx, zh_text)) = repl {
                                        let encoded = encode_js_string_literal(&zh_text, *quote);
                                        edits.push((decl_tok.start, decl_tok.end, encoded));
                                        edited_starts.insert(decl_tok.start);
                                        matched_entry_indices.insert(entry_idx);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            JsTokenKind::StringLit { quote, decoded } => {
                // Global safety denylist: NEVER touch inside forbidden RPC/fetch/import/console calls
                let inside_forbidden_call = stack.iter().any(|f| {
                    matches!(
                        f,
                        ScopeFrame::Call {
                            is_forbidden_call: true,
                            ..
                        }
                    )
                });
                if inside_forbidden_call {
                    continue;
                }

                // Never mutate non-Chinese/non-English foreign locale tables (ja/ko/de/fr/es/ru/zhTw...)
                let inside_skip_locale = stack.iter().any(|f| {
                    matches!(
                        f,
                        ScopeFrame::Brace {
                            is_skip_locale_obj: true,
                            ..
                        }
                    )
                });
                if inside_skip_locale {
                    continue;
                }

                // Track `t("KEY", "Fallback")` 1st string key argument before checking replacements
                let prev_tok = i.checked_sub(1).and_then(|j| tokens.get(j));
                let next_tok = tokens.get(i + 1);
                if let Some(ScopeFrame::Call {
                    is_t_fallback: true,
                    arg_index: 0,
                    t_arg0_is_string_lit,
                    ..
                }) = stack.last_mut()
                {
                    if matches!(prev_tok.map(|t| &t.kind), Some(JsTokenKind::Punct(p)) if p == "(")
                        && matches!(next_tok.map(|t| &t.kind), Some(JsTokenKind::Punct(p)) if p == ",")
                    {
                        *t_arg0_is_string_lit = true;
                    }
                }

                // NEVER touch equality comparisons (`===`, `!==`, `==`, `!=`) or `case "...":`
                if is_comparison_punct(prev_tok) || is_comparison_punct(next_tok) {
                    continue;
                }
                if matches!(prev_tok.map(|t| &t.kind), Some(JsTokenKind::Ident(w)) if w == "case") {
                    continue;
                }

                // NEVER touch object property keys: `{ "foo": ... }` or `, "foo": ...`
                if matches!(next_tok.map(|t| &t.kind), Some(JsTokenKind::Punct(p)) if p == ":")
                    && matches!(
                        prev_tok.map(|t| &t.kind),
                        Some(JsTokenKind::Punct(p)) if p == "{" || p == ","
                    )
                {
                    continue;
                }

                // Try matching safe UI contexts
                let mut replacement: Option<(usize, String)> = None;

                // Context 0: Direct string value inside an inline locale table (`zhCn`, `en`, `template`, ...)
                if matches!(
                    stack.last(),
                    Some(ScopeFrame::Brace {
                        is_locale_obj: true,
                        is_skip_locale_obj: false,
                    })
                ) && matches!(prev_tok.map(|t| &t.kind), Some(JsTokenKind::Punct(p)) if p == ":")
                {
                    replacement = lookup_with_outer_ws(decoded, |en| {
                        locale_map.get(en).or_else(|| text_map.get(en)).copied()
                    });
                }

                // Context 1: Object property value (`prop` exact key match, or `text` on SAFE_UI_TEXT_PROPS)
                if replacement.is_none() {
                    if let Some(prop_key) = resolve_enclosing_prop_key(&tokens, i) {
                        if let Some(key_entries) = prop_map.get(prop_key.as_str()) {
                            replacement =
                                lookup_with_outer_ws(decoded, |en| key_entries.get(en).copied());
                        }
                        if replacement.is_none() && SAFE_UI_TEXT_PROPS.contains(&prop_key.as_str())
                        {
                            replacement =
                                lookup_with_outer_ws(decoded, |en| text_map.get(en).copied());
                        }
                    }
                }

                // Context 2: Direct UI text contexts for `ctx == "text"` (skipping transparent Paren wrappers)
                if replacement.is_none() {
                    let effective_frame = stack
                        .iter()
                        .rev()
                        .find(|f| !matches!(f, ScopeFrame::Paren));
                    let is_safe_text_context = match effective_frame {
                        // Direct 3rd+ positional arg of `createElement` ONLY (NOT jsx/jsxs/jsxDEV `key`!)
                        Some(ScopeFrame::Call {
                            is_create_element: true,
                            arg_index,
                            ..
                        }) if *arg_index >= 2 => true,
                        // Direct 2nd positional arg (English fallback) of explicit `t("KEY", "English fallback")`
                        Some(ScopeFrame::Call {
                            is_t_fallback: true,
                            t_arg0_is_string_lit: true,
                            t_has_safe_context: true,
                            arg_index: 1,
                            ..
                        }) => true,
                        // String element inside `children: [...]`
                        Some(ScopeFrame::Bracket {
                            is_children_array: true,
                        }) => true,
                        _ => false,
                    };

                    if is_safe_text_context {
                        replacement = lookup_with_outer_ws(decoded, |en| text_map.get(en).copied());
                    }
                }

                if let Some((entry_idx, zh_text)) = replacement {
                    if !edited_starts.contains(&tok.start) {
                        let encoded = encode_js_string_literal(&zh_text, *quote);
                        edits.push((tok.start, tok.end, encoded));
                        edited_starts.insert(tok.start);
                        matched_entry_indices.insert(entry_idx);
                    }
                }
            }
            _ => {}
        }
    }

    let min_required = pack.min_matches.max(1);
    let matched_entries = matched_entry_indices.len();
    if matched_entries < min_required {
        return Err(CoreError::InvalidInput(format!(
            "词典「{}」安全预检仅命中 {} 项（最低要求 {} 项），已自动跳过修改以确保插件兼容性",
            pack.id, matched_entries, min_required
        )));
    }

    // Sort edits by byte offset (required because Rollup-hoisted vars precede their locale object)
    edits.sort_by_key(|(start, _, _)| *start);

    // Splice surgical span replacements in a single forward pass
    let mut patched_js = String::with_capacity(source_js.len() + edits.len() * 16);
    let mut cursor = 0usize;
    for (start, end, repl) in &edits {
        if *start < cursor || *end < *start || *end > source_js.len() {
            continue;
        }
        patched_js.push_str(&source_js[cursor..*start]);
        patched_js.push_str(repl);
        cursor = *end;
    }
    patched_js.push_str(&source_js[cursor..]);

    // Post-patch safety gate: re-lex and verify 100% identical { } ( ) [ ] balance
    let (_, after_counts) = lex_js(&patched_js).map_err(|e| {
        CoreError::SecurityViolation(format!("汉化后 JS 词法自检失败，已中止写入：{}", e))
    })?;
    if before_counts != after_counts {
        return Err(CoreError::SecurityViolation(
            "汉化后 JS 括号平衡校验不一致，已自动中止以保护原插件".into(),
        ));
    }

    Ok(JsPatchOutput {
        orig_sha256: sha256_bytes_hex(source_js.as_bytes()),
        patched_sha256: sha256_bytes_hex(patched_js.as_bytes()),
        matched_entries,
        total_replacements: edits.len(),
        patched_js,
    })
}

// ==================== Staging & Patch Preparation Helpers ====================

/// Apply safe Chinese localization directly inside a user-owned staged plugin directory
/// BEFORE `decky-plugin-op.sh install` deploys it (zero extra pkexec/restart!).
/// Returns `Ok(Some(meta))` if localized, `Ok(None)` if skipped (native zh or no matching pack).
pub fn localize_staged_plugin_dir(
    plugin_dir: &Path,
    dir_name: &str,
    plugin_name: &str,
    packs: &[I18nPack],
) -> CoreResult<Option<I18nPatchMeta>> {
    let detection = detect_plugin_i18n_status(plugin_dir, dir_name, plugin_name, packs);
    if detection.status != "patch_available"
        && detection.status != "needs_repatch"
        && detection.status != "pack_upgradable"
    {
        return Ok(None);
    }

    let Some(pack) = find_matching_pack(packs, dir_name, plugin_name) else {
        return Ok(None);
    };

    let dist_js = plugin_dir.join("dist").join("index.js");
    let backup_path = plugin_dir.join(LINDECK_I18N_BACKUP_REL);
    let source_path = if detection.status == "pack_upgradable" {
        &backup_path
    } else {
        &dist_js
    };
    let orig_bytes = read_regular_file_bounded(source_path, MAX_JS_BYTES)
        .ok_or_else(|| CoreError::NotFound("暂存插件缺少原版 dist/index.js".into()))?;
    let source_js = String::from_utf8(orig_bytes.clone())
        .map_err(|_| CoreError::InvalidInput("dist/index.js 不是有效的 UTF-8 文本".into()))?;

    let patched = match apply_i18n_pack_to_js(&source_js, pack) {
        Ok(p) => p,
        Err(_) => return Ok(None),
    };

    // Preserve unmodified backup inside dist/index.js.lindeck-orig (or refresh on plugin upgrade!)
    if let Ok(bm) = std::fs::symlink_metadata(&backup_path) {
        if bm.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(
                "拒绝覆盖符号链接类型的原版 JS 备份文件".into(),
            ));
        }
    }
    if (!backup_path.exists() || detection.status == "needs_repatch")
        && detection.status != "pack_upgradable"
    {
        std::fs::write(&backup_path, &orig_bytes)?;
    }

    // Write patched dist/index.js + .lindeck-i18n.json atomically in staging
    std::fs::write(&dist_js, patched.patched_js.as_bytes())?;

    let meta = I18nPatchMeta {
        schema_version: 1,
        pack_id: pack.id.clone(),
        pack_version: if pack.version.trim().is_empty() {
            "1".into()
        } else {
            pack.version.clone()
        },
        applied_at: Utc::now().to_rfc3339(),
        applied_entries: patched.matched_entries,
        orig_sha256: patched.orig_sha256,
        patched_sha256: patched.patched_sha256,
        backup_rel_path: LINDECK_I18N_BACKUP_REL.into(),
    };
    let meta_json = serde_json::to_string_pretty(&meta)?;
    std::fs::write(plugin_dir.join(LINDECK_I18N_META_FILE), meta_json.as_bytes())?;

    Ok(Some(meta))
}

/// Prepare patched `dist/index.js` and `.lindeck-i18n.json` inside a userspace `staging_i18n_dir`
/// for an already-installed (root-owned) plugin so `decky-plugin-op.sh i18n-apply` can deploy it.
pub fn stage_i18n_patch_for_installed_plugin(
    plugin_dir: &Path,
    dir_name: &str,
    plugin_name: &str,
    staging_i18n_dir: &Path,
    packs: &[I18nPack],
) -> CoreResult<(PluginI18nDetection, Option<I18nPatchMeta>)> {
    let detection = detect_plugin_i18n_status(plugin_dir, dir_name, plugin_name, packs);
    if detection.status != "patch_available"
        && detection.status != "needs_repatch"
        && detection.status != "pack_upgradable"
    {
        return Ok((detection, None));
    }

    let Some(pack) = find_matching_pack(packs, dir_name, plugin_name) else {
        return Ok((detection, None));
    };

    let source_path = if detection.status == "pack_upgradable" {
        plugin_dir.join(LINDECK_I18N_BACKUP_REL)
    } else {
        plugin_dir.join("dist").join("index.js")
    };
    let orig_bytes = read_regular_file_bounded(&source_path, MAX_JS_BYTES)
        .ok_or_else(|| CoreError::NotFound(format!("插件「{}」缺少可用的原版 JS 文件", dir_name)))?;
    let source_js = String::from_utf8(orig_bytes)
        .map_err(|_| CoreError::InvalidInput("dist/index.js 不是有效的 UTF-8 文本".into()))?;

    let patched = apply_i18n_pack_to_js(&source_js, pack)?;

    let staged_dist = staging_i18n_dir.join("dist");
    std::fs::create_dir_all(&staged_dist)?;
    std::fs::write(staged_dist.join("index.js"), patched.patched_js.as_bytes())?;

    let meta = I18nPatchMeta {
        schema_version: 1,
        pack_id: pack.id.clone(),
        pack_version: if pack.version.trim().is_empty() {
            "1".into()
        } else {
            pack.version.clone()
        },
        applied_at: Utc::now().to_rfc3339(),
        applied_entries: patched.matched_entries,
        orig_sha256: patched.orig_sha256,
        patched_sha256: patched.patched_sha256,
        backup_rel_path: LINDECK_I18N_BACKUP_REL.into(),
    };
    let meta_json = serde_json::to_string_pretty(&meta)?;
    std::fs::write(
        staging_i18n_dir.join(LINDECK_I18N_META_FILE),
        meta_json.as_bytes(),
    )?;

    Ok((detection, Some(meta)))
}

// ==================== Pure-Rust Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn mk_temp_plugin(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lindeck_i18n_{}_{}", tag, Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        dir
    }

    #[test]
    fn loads_all_30_embedded_packs_with_valid_schema() {
        let packs = embedded_i18n_packs();
        assert!(
            packs.len() >= 30,
            "expected >= 30 embedded packs, got {}",
            packs.len()
        );
        for pack in &packs {
            assert_eq!(pack.schema_version, 1, "pack {} bad schema", pack.id);
            assert!(!pack.id.is_empty());
            assert!(!pack.match_dirs.is_empty(), "pack {} missing match_dirs", pack.id);
            assert!(!pack.match_names.is_empty(), "pack {} missing match_names", pack.id);
            assert_eq!(pack.mode, "js_ui_literals");
            assert!(pack.min_matches >= 1);
            assert!(
                pack.entries.len() >= pack.min_matches,
                "pack {} has fewer entries ({}) than min_matches ({})",
                pack.id,
                pack.entries.len(),
                pack.min_matches
            );
            for entry in &pack.entries {
                assert!(
                    matches!(entry.ctx.as_str(), "prop" | "text" | "i18n_table" | "locale"),
                    "pack {} bad ctx {}",
                    pack.id,
                    entry.ctx
                );
                if entry.ctx == "prop" {
                    let key = entry.key.as_deref().unwrap_or("");
                    assert!(!key.is_empty(), "pack {} prop missing key", pack.id);
                    assert!(
                        !FORBIDDEN_PROP_KEYS.contains(&key),
                        "pack {} uses forbidden prop key {}",
                        pack.id,
                        key
                    );
                }
                assert!(!entry.en.is_empty());
                assert!(!entry.zh.is_empty());
            }
        }
    }

    #[test]
    fn rejects_japanese_kanji_false_positive_like_decky_lsfg_vk() {
        let dir = mk_temp_plugin("lsfg_ja");
        // Simulates Decky LSFG-VK v0.14.4: full Japanese table (Kana + Kanji) and English UI fallbacks
        let js = r#"
            const ja = {
                title: "設定",
                enable: "フレーム生成を有効にする",
                scale: "フロースケールを設定します",
                perf: "パフォーマンスモードを有効化",
                reset: "デフォルトに戻す",
                save: "設定を保存する",
                info: "詳細情報を表示する",
                status: "インストール済み",
                ratio: "倍率",
                valid: "有効",
                invalid: "無効",
                lang: "言語",
                apply: "適用",
                update: "更新",
                delete: "削除"
            };
            function Panel() {
                return SP_JSX.jsxs(PanelSection, {
                    title: "Configuration",
                    children: [
                        SP_JSX.jsx(SliderField, { label: t("MULT", "FPS Multiplier") }),
                        SP_JSX.jsx(SliderField, { label: t("SCALE", "Flow Scale") }),
                        SP_JSX.jsx(ToggleField, { label: t("PERF", "Performance Mode") }),
                        SP_JSX.jsx(ButtonItem, { label: "Install lsfg-vk" })
                    ]
                });
            }
        "#;
        std::fs::write(dir.join("dist/index.js"), js).unwrap();

        let packs = embedded_i18n_packs();
        let det = detect_plugin_i18n_status(&dir, "Decky LSFG-VK", "Decky LSFG-VK", &packs);
        assert_eq!(
            det.status, "patch_available",
            "Japanese Kanji must NOT trigger native_zh, got {:?}",
            det
        );
        assert_eq!(det.pack_id.as_deref(), Some("decky-lsfg-vk"));
        assert!(det.can_apply);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_zh_cn_english_stub_like_hltb() {
        let dir = mk_temp_plugin("hltb_stub");
        let js = r#"
            var zhCn = {
                mainStory: "Main Story",
                mainPlusSides: "Main + Extras",
                completionist: "Completionist",
                allStyles: "All Styles"
            };
            const ui = createElement(PanelSection, { title: "Settings" },
                createElement(ToggleField, { label: "Hide HLTB" }),
                createElement(ButtonItem, { label: "Clear Cache" })
            );
        "#;
        std::fs::write(dir.join("dist/index.js"), js).unwrap();

        let packs = embedded_i18n_packs();
        let det = detect_plugin_i18n_status(&dir, "HLTB for Deck", "HLTB for Deck", &packs);
        assert_eq!(det.status, "patch_available", "empty zhCn stub must be patch_available");
        assert_eq!(det.pack_id.as_deref(), Some("hltb-for-deck"));

        let pack = find_matching_pack(&packs, "HLTB for Deck", "HLTB for Deck").unwrap();
        let patched = apply_i18n_pack_to_js(js, pack).unwrap();
        assert!(patched.patched_js.contains("主线通关"));
        assert!(patched.patched_js.contains("全收集"));
        assert!(patched.patched_js.contains("隐藏通关时长"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_jsdoc_cjk_comment_like_wine_cellar() {
        let dir = mk_temp_plugin("wine_cellar_comment");
        let js = r#"
            /*
             * Example from dependency JSDoc:
             * localeSort(['中文', '简体中文', '设置', '启用', '关闭', '管理', '插件', '加载', '更新', '删除'])
             */
            // 注释里的中文设置、启用、关闭、管理兼容层、插件、更新、下载、删除、保存
            function View() {
                return createElement(PanelSection, { title: "Compatibility Tools" },
                    createElement(ButtonItem, { label: "Manage Compatibility Tools" }),
                    createElement(ButtonItem, { label: "Installed Compatibility Tools" }),
                    createElement(ButtonItem, { label: "Refresh" })
                );
            }
        "#;
        std::fs::write(dir.join("dist/index.js"), js).unwrap();

        let packs = embedded_i18n_packs();
        let det = detect_plugin_i18n_status(&dir, "Wine Cellar", "Wine Cellar", &packs);
        assert_eq!(
            det.status, "patch_available",
            "JSDoc comment CJK must NOT trigger native_zh, got {:?}",
            det
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_powertools_external_mo_and_unicode_escaped_native_zh() {
        // Case A: PowerTools external translations/zh-CN.mo (dist/index.js has 0 CJK)
        let pt_dir = mk_temp_plugin("powertools_mo");
        std::fs::write(pt_dir.join("dist/index.js"), "export default function(){ return null; }")
            .unwrap();
        std::fs::create_dir_all(pt_dir.join("translations")).unwrap();
        let mut fake_mo = vec![0xDE, 0x12, 0x04, 0x95]; // Valid little-endian gettext .mo magic
        fake_mo.resize(512, 0);
        std::fs::write(pt_dir.join("translations/zh-CN.mo"), &fake_mo).unwrap();

        let packs = embedded_i18n_packs();
        let det_pt = detect_plugin_i18n_status(&pt_dir, "PowerTools", "PowerTools", &packs);
        assert_eq!(det_pt.status, "native_zh");
        assert!(!det_pt.can_apply);

        // Case B: Bundled \uXXXX Unicode escapes (like Decky Guide)
        let guide_dir = mk_temp_plugin("decky_guide_unicode");
        let unicode_js = r#"
            const zh = {
                a: "\u8bbe\u7f6e\u4e2d\u5fc3",
                b: "\u542f\u7528\u63d2\u4ef6",
                c: "\u5173\u95ed\u653b\u7565",
                d: "\u5237\u65b0\u5217\u8868",
                e: "\u6e38\u620f\u653b\u7565",
                f: "\u9009\u62e9\u7ae0\u8282",
                g: "\u7f51\u7edc\u8fde\u63a5",
                h: "\u663e\u793a\u56fe\u7247",
                i: "\u9690\u85cf\u83dc\u5355"
            };
        "#;
        std::fs::write(guide_dir.join("dist/index.js"), unicode_js).unwrap();
        let det_guide = detect_plugin_i18n_status(&guide_dir, "Decky Guide", "Decky Guide", &packs);
        assert_eq!(det_guide.status, "native_zh");

        let _ = std::fs::remove_dir_all(&pt_dir);
        let _ = std::fs::remove_dir_all(&guide_dir);
    }

    #[test]
    fn detects_bluetooth_steam_native_token_delegation() {
        let dir = mk_temp_plugin("bluetooth_tokens");
        let js = r#"
            const loc = (k) => LocalizationManager.m_mapTokens.get(k);
            function BluetoothPanel() {
                const a = LocalizationManager.m_mapTokens.get("Settings_Bluetooth_Title");
                const b = LocalizationManager.m_mapTokens.get("Settings_Bluetooth_Paired");
                const c = LocalizationManager.m_mapTokens.get("Settings_Bluetooth_Connect");
                const d = LocalizationManager.m_mapTokens.get("Settings_Bluetooth_Disconnect");
                return createElement("div", null, a, b, c, d);
            }
        "#;
        std::fs::write(dir.join("dist/index.js"), js).unwrap();

        let packs = embedded_i18n_packs();
        let det = detect_plugin_i18n_status(&dir, "Bluetooth", "Bluetooth", &packs);
        assert_eq!(det.status, "steam_tokens");
        assert!(!det.can_apply);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_js_patcher_preserves_rpc_calls_keys_and_comparisons_while_translating_ui() {
        let pack = I18nPack {
            schema_version: 1,
            id: "test-plugin".into(),
            match_dirs: vec!["TestPlugin".into()],
            match_names: vec!["Test Plugin".into()],
            mode: "js_ui_literals".into(),
            min_matches: 3,
            version: "1".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Enable".into(),
                    zh: "启用".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("title".into()),
                    en: "Settings".into(),
                    zh: "设置".into(),
                },
                I18nPackEntry {
                    ctx: "text".into(),
                    key: None,
                    en: "Manage Themes".into(),
                    zh: "管理主题".into(),
                },
            ],
        };

        let source = r#"
            const RPC = { "Enable": 1 };
            async function run(state) {
                if (state === "Enable") {
                    await call("Enable", { label: "Enable" });
                    await serverApi.callPluginMethod("Manage Themes", {});
                    fetch("https://example.com/Enable");
                }
                const re = /Enable\/Settings/gi;
                // label: "Enable" inside comment must stay untouched
                return createElement(PanelSection, { title: "Settings", className: "Enable", bottomSeparator: "Enable" },
                    createElement(ToggleField, { label: "Enable" }),
                    createElement("div", null, "Manage Themes")
                );
            }
        "#;

        let out = apply_i18n_pack_to_js(source, &pack).unwrap();
        assert_eq!(out.matched_entries, 3);
        assert_eq!(out.total_replacements, 3);

        // Protected non-UI contexts MUST remain untouched!
        assert!(out.patched_js.contains(r#"const RPC = { "Enable": 1 };"#));
        assert!(out.patched_js.contains(r#"if (state === "Enable")"#));
        assert!(out
            .patched_js
            .contains(r#"await call("Enable", { label: "Enable" });"#));
        assert!(out
            .patched_js
            .contains(r#"callPluginMethod("Manage Themes", {})"#));
        assert!(out.patched_js.contains(r#"className: "Enable""#));
        assert!(out.patched_js.contains(r#"bottomSeparator: "Enable""#));
        assert!(out.patched_js.contains(r#"// label: "Enable" inside comment"#));

        // Safe UI props & JSX children MUST be translated!
        assert!(out.patched_js.contains(r#"title: "设置""#));
        assert!(out.patched_js.contains(r#"label: "启用""#));
        assert!(out.patched_js.contains(r#""管理主题""#));
    }

    #[test]
    fn enforces_min_matches_and_detects_patched_vs_needs_repatch() {
        let dir = mk_temp_plugin("backup_repatch");
        let original_js = r#"
            function App() {
                return createElement(PanelSection, { title: "Themes" },
                    createElement(ButtonItem, { label: "Manage Themes" }),
                    createElement(ButtonItem, { label: "Install Themes" }),
                    createElement(ButtonItem, { label: "Reload Themes" })
                );
            }
        "#;
        std::fs::write(dir.join("dist/index.js"), original_js).unwrap();

        let packs = embedded_i18n_packs();

        // Step 1: initially patch_available
        let d1 = detect_plugin_i18n_status(&dir, "CSS Loader", "CSS Loader", &packs);
        assert_eq!(d1.status, "patch_available");
        assert!(d1.can_apply);
        assert!(!d1.can_restore);

        // Step 2: apply in-place (staged install path)
        let meta = localize_staged_plugin_dir(&dir, "CSS Loader", "CSS Loader", &packs)
            .unwrap()
            .expect("should localize");
        assert!(meta.applied_entries >= 3);
        assert!(dir.join(LINDECK_I18N_BACKUP_REL).is_file());
        assert!(dir.join(LINDECK_I18N_META_FILE).is_file());

        // Step 3: now detected as lindeck_patched with can_restore = true
        let d2 = detect_plugin_i18n_status(&dir, "CSS Loader", "CSS Loader", &packs);
        assert_eq!(d2.status, "lindeck_patched");
        assert!(!d2.can_apply);
        assert!(d2.can_restore);
        assert!(!d2.needs_repatch);

        // Step 4: simulate upstream plugin update changing dist/index.js (still English)
        let updated_js = format!("{}\n// v2.2.0\n", original_js);
        std::fs::write(dir.join("dist/index.js"), &updated_js).unwrap();
        let d3 = detect_plugin_i18n_status(&dir, "CSS Loader", "CSS Loader", &packs);
        assert_eq!(d3.status, "needs_repatch");
        assert!(d3.needs_repatch);
        assert!(d3.can_apply);
        assert!(!d3.can_restore);

        // Step 5: simulate min_matches abort on unrelated plugin JS
        let tiny_js = r#"createElement(ButtonItem, { label: "Manage Themes" });"#;
        let css_pack = find_matching_pack(&packs, "CSS Loader", "CSS Loader").unwrap();
        assert!(apply_i18n_pack_to_js(tiny_js, css_pack).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handles_ternary_ui_props_and_escapes_quotes_safely() {
        let pack = I18nPack {
            schema_version: 1,
            id: "quote-test".into(),
            match_dirs: vec!["QuoteTest".into()],
            match_names: vec!["QuoteTest".into()],
            mode: "js_ui_literals".into(),
            min_matches: 2,
            version: "1".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Enable".into(),
                    zh: "启用 \"模式\"".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Disable".into(),
                    zh: "停用 '模式'".into(),
                },
            ],
        };
        let src = r#"const el = jsx(Toggle, { label: on ? 'Disable' : "Enable" });"#;
        let res = apply_i18n_pack_to_js(src, &pack).unwrap();
        assert!(res.patched_js.contains(r#"'停用 \'模式\''"#));
        assert!(res.patched_js.contains(r#""启用 \"模式\"""#));
        // Must re-lex cleanly with matching delimiters
        assert!(lex_js(&res.patched_js).is_ok());
    }

    #[test]
    fn embedded_packs_exclude_high_risk_generic_standalone_terms() {
        let packs = embedded_i18n_packs();
        assert!(packs.len() >= 30);
        let forbidden_generic = ["Default", "Running", "Settings", "Games", "Enabled", "Status"];
        for pack in &packs {
            assert!(
                pack.entries.len() >= pack.min_matches.max(1),
                "pack {} has fewer entries ({}) than min_matches ({})",
                pack.id,
                pack.entries.len(),
                pack.min_matches
            );
            for entry in &pack.entries {
                if entry.ctx == "i18n_table" || entry.ctx == "locale" {
                    continue;
                }
                assert!(
                    !forbidden_generic.contains(&entry.en.as_str()),
                    "pack {} still contains high-risk generic term {:?} (ctx={})",
                    pack.id,
                    entry.en,
                    entry.ctx
                );
            }
        }
    }

    #[test]
    fn never_rewrites_jsx_key_minified_h_t_or_indirect_forbidden_calls() {
        let pack = I18nPack {
            schema_version: 1,
            id: "jsx-safety-test".into(),
            match_dirs: vec!["JsxSafety".into()],
            match_names: vec!["JsxSafety".into()],
            mode: "js_ui_literals".into(),
            min_matches: 1,
            version: "1".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Enable Feature".into(),
                    zh: "启用功能".into(),
                },
                I18nPackEntry {
                    ctx: "text".into(),
                    key: None,
                    en: "Manage Themes".into(),
                    zh: "管理主题".into(),
                },
            ],
        };

        let src = r#"
            function h(a, b, c) { return [a, b, c]; }
            function t(x, y) { return y; }
            const r1 = jsx(Panel, { label: "Enable Feature" }, "Manage Themes");
            const r2 = jsxs(Panel, { children: "Manage Themes" }, "Manage Themes");
            const r3 = jsxDEV(Panel, { label: "Enable Feature" }, "Manage Themes", false);
            const r4 = h("div", null, "Manage Themes");
            const r5 = t(someVar, "Manage Themes");
            const r6 = t("KEY", "Manage Themes");
            const r7 = (0, api.call)("Manage Themes", { label: "Enable Feature" });
            const r8 = (0, n.fetch)("Manage Themes");
            const ok1 = createElement("div", null, "Manage Themes");
            const ok2 = (0, r.createElement)("div", null, "Manage Themes");
            const ok3 = jsx(Toggle, { label: t("KEY_M", "Manage Themes") }, "Manage Themes");
            const ok4 = i18n.t("KEY_M2", "Manage Themes");
        "#;

        let out = apply_i18n_pack_to_js(src, &pack).unwrap();
        // jsx/jsxs/jsxDEV 3rd arg (React `key`) MUST NOT be rewritten
        assert!(out.patched_js.contains(r#"jsx(Panel, { label: "启用功能" }, "Manage Themes")"#));
        assert!(out.patched_js.contains(r#"jsxs(Panel, { children: "管理主题" }, "Manage Themes")"#));
        assert!(out
            .patched_js
            .contains(r#"jsxDEV(Panel, { label: "启用功能" }, "Manage Themes", false)"#));
        // Minified `h` and bare/non-UI `t` MUST NOT be rewritten
        assert!(out.patched_js.contains(r#"h("div", null, "Manage Themes")"#));
        assert!(out.patched_js.contains(r#"t(someVar, "Manage Themes")"#));
        assert!(out.patched_js.contains(r#"const r6 = t("KEY", "Manage Themes")"#));
        // Indirect forbidden calls MUST NOT be rewritten
        assert!(out
            .patched_js
            .contains(r#"(0, api.call)("Manage Themes", { label: "Enable Feature" })"#));
        assert!(out.patched_js.contains(r#"(0, n.fetch)("Manage Themes")"#));
        // Classic createElement, indirect createElement, UI-prop t("KEY", ...), and i18n.t(...) MUST be rewritten
        assert!(out.patched_js.contains(r#"createElement("div", null, "管理主题")"#));
        assert!(out
            .patched_js
            .contains(r#"(0, r.createElement)("div", null, "管理主题")"#));
        assert!(out
            .patched_js
            .contains(r#"jsx(Toggle, { label: t("KEY_M", "管理主题") }, "Manage Themes")"#));
        assert!(out.patched_js.contains(r#"i18n.t("KEY_M2", "管理主题")"#));
    }

    #[test]
    fn lexer_handles_regex_after_paren_member_default_and_unicode_whitespace() {
        // 1. Two divisions after `)` and `obj.default` / `obj?.default` must NOT pair into a fake regex
        let src_div = r#"
            const x = fn() / 2 + (a + b) / 2;
            const y = obj.default / 2 + obj?.default / 3;
            const ui = createElement("div", null, "Manage Themes");
        "#;
        let (toks, _) = lex_js(src_div).unwrap();
        assert!(!toks.iter().any(|t| matches!(t.kind, JsTokenKind::RegexLit)));

        // 2. Regex after `if (...)`, `while (...)`, `for (...)`, `export default` MUST lex as RegexLit
        let src_re = r#"
            if (a && (b || c)) /"Manage Themes"/g.test(s);
            while (cond) /"Manage Themes"/i.test(s);
            for (let i = 0; i < 1; i++) /"Manage Themes"/.test(s);
            export default /"Manage Themes"/;
            const ui = createElement("div", null, "Manage Themes");
        "#;
        let (re_toks, _) = lex_js(src_re).unwrap();
        let regex_count = re_toks
            .iter()
            .filter(|t| matches!(t.kind, JsTokenKind::RegexLit))
            .count();
        assert_eq!(regex_count, 4);

        // 3. Unicode/ECMAScript whitespace (NBSP, ZWNBSP/BOM, LS, PS, Ideographic Space) must NOT glue to identifiers
        let src_ws = format!(
            "const ui1 = createElement{0}(\"div\", null, \"Manage Themes\");\n\
             const ui2 = jsx(Toggle, {{ label:{1}\"Enable Feature\" }});\n\
             function f(){2}{{ return{3}/abc/; }}",
            '\u{00A0}', '\u{FEFF}', '\u{2028}', '\u{3000}'
        );
        let pack = I18nPack {
            schema_version: 1,
            id: "ws-test".into(),
            match_dirs: vec!["WsTest".into()],
            match_names: vec!["WsTest".into()],
            mode: "js_ui_literals".into(),
            min_matches: 2,
            version: "1".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Enable Feature".into(),
                    zh: "启用功能".into(),
                },
                I18nPackEntry {
                    ctx: "text".into(),
                    key: None,
                    en: "Manage Themes".into(),
                    zh: "管理主题".into(),
                },
            ],
        };
        let out = apply_i18n_pack_to_js(&src_ws, &pack).unwrap();
        assert!(out.patched_js.contains("管理主题"));
        assert!(out.patched_js.contains("启用功能"));
    }

    #[test]
    fn refreshes_lindeck_orig_backup_on_upgraded_plugin_repatch() {
        let dir = mk_temp_plugin("refresh_orig_on_upgrade");
        let v1_js = r#"
            function App() {
                return createElement(PanelSection, { title: "Themes" },
                    createElement(ButtonItem, { label: "Manage Themes" }),
                    createElement(ButtonItem, { label: "Install Themes" }),
                    createElement(ButtonItem, { label: "Reload Themes" })
                );
            }
        "#;
        std::fs::write(dir.join("dist/index.js"), v1_js).unwrap();
        let packs = embedded_i18n_packs();

        let _m1 = localize_staged_plugin_dir(&dir, "CSS Loader", "CSS Loader", &packs)
            .unwrap()
            .expect("v1 should localize");
        assert_eq!(
            std::fs::read_to_string(dir.join(LINDECK_I18N_BACKUP_REL)).unwrap(),
            v1_js
        );

        // Simulate upstream upgrade replacing dist/index.js with v2 English JS while old .lindeck-orig & .lindeck-i18n.json remain
        let v2_js = format!("{}\n// upstream v2.3.0\n", v1_js);
        std::fs::write(dir.join("dist/index.js"), &v2_js).unwrap();

        let det = detect_plugin_i18n_status(&dir, "CSS Loader", "CSS Loader", &packs);
        assert_eq!(det.status, "needs_repatch");

        let _m2 = localize_staged_plugin_dir(&dir, "CSS Loader", "CSS Loader", &packs)
            .unwrap()
            .expect("v2 should re-localize");
        assert_eq!(
            std::fs::read_to_string(dir.join(LINDECK_I18N_BACKUP_REL)).unwrap(),
            v2_js,
            ".lindeck-orig MUST be refreshed with new upstream JS on upgrade!"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn patches_rollup_hoisted_locale_vars_and_nested_en_tables_without_touching_ja_ko() {
        let pack = I18nPack {
            schema_version: 1,
            id: "locale-hoist-test".into(),
            match_dirs: vec!["LocaleHoist".into()],
            match_names: vec!["LocaleHoist".into()],
            mode: "js_ui_literals".into(),
            min_matches: 4,
            version: "2".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "i18n_table".into(),
                    key: None,
                    en: "Clean Left".into(),
                    zh: "极简居左".into(),
                },
                I18nPackEntry {
                    ctx: "i18n_table".into(),
                    key: None,
                    en: "Use Timeout".into(),
                    zh: "启用超时回退".into(),
                },
                I18nPackEntry {
                    ctx: "i18n_table".into(),
                    key: None,
                    en: "FPS Multiplier".into(),
                    zh: "帧率倍率".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("body".into()),
                    en: "Installation Complete".into(),
                    zh: "安装完成".into(),
                },
            ],
        };

        let src = r#"
            var cleanLeft$1 = "Clean Left";
            var ja = { mult: "FPS Multiplier", clean: "Clean Left" };
            var ko = { mult: "FPS Multiplier" };
            var zhCn = { cleanLeft: cleanLeft$1 };
            var en = { translation: { presetControls: { useTimeout: "Use Timeout" } } };
            var template = { fps_mult: "FPS Multiplier" };
            function notify(ok) {
                toaster.toast({ body: ok && "Installation Complete" });
            }
        "#;

        let out = apply_i18n_pack_to_js(src, &pack).unwrap();
        assert_eq!(out.matched_entries, 4);
        assert!(out.patched_js.contains(r#"var cleanLeft$1 = "极简居左";"#));
        assert!(out.patched_js.contains(r#"useTimeout: "启用超时回退""#));
        assert!(out.patched_js.contains(r#"fps_mult: "帧率倍率""#));
        assert!(out.patched_js.contains(r#"body: ok && "安装完成""#));
        // Foreign tables ja & ko MUST remain completely untouched!
        assert!(out
            .patched_js
            .contains(r#"var ja = { mult: "FPS Multiplier", clean: "Clean Left" };"#));
        assert!(out.patched_js.contains(r#"var ko = { mult: "FPS Multiplier" };"#));
        assert!(lex_js(&out.patched_js).is_ok());
    }

    #[test]
    fn detects_pack_upgradable_and_repatches_cleanly_from_original_backup() {
        let dir = mk_temp_plugin("pack_upgrade");
        let original_js = r#"
            function Panel() {
                return createElement(PanelSection, { title: "Themes" },
                    createElement(ButtonItem, { label: "Manage Themes" }),
                    createElement(ButtonItem, { label: "Install Themes" }),
                    createElement(ButtonItem, { label: "Reload Themes" }),
                    createElement(ButtonItem, { label: "Delete Themes" })
                );
            }
        "#;
        std::fs::write(dir.join("dist/index.js"), original_js).unwrap();

        let v1_pack = I18nPack {
            schema_version: 1,
            id: "upgrade-demo".into(),
            match_dirs: vec!["UpgradeDemo".into()],
            match_names: vec!["UpgradeDemo".into()],
            mode: "js_ui_literals".into(),
            min_matches: 2,
            version: "1".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Manage Themes".into(),
                    zh: "管理主题".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Install Themes".into(),
                    zh: "安装主题".into(),
                },
            ],
        };
        let v2_pack = I18nPack {
            version: "2".into(),
            entries: vec![
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Manage Themes".into(),
                    zh: "管理主题".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Install Themes".into(),
                    zh: "安装主题".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Reload Themes".into(),
                    zh: "重载主题".into(),
                },
                I18nPackEntry {
                    ctx: "prop".into(),
                    key: Some("label".into()),
                    en: "Delete Themes".into(),
                    zh: "删除主题".into(),
                },
            ],
            ..v1_pack.clone()
        };

        // 1. Patch with thin v1 pack (2 entries)
        let m1 = localize_staged_plugin_dir(&dir, "UpgradeDemo", "UpgradeDemo", &[v1_pack])
            .unwrap()
            .expect("v1 localize");
        assert_eq!(m1.applied_entries, 2);

        // 2. Now detect with richer v2 pack -> must report pack_upgradable (2 -> 4)!
        let det = detect_plugin_i18n_status(&dir, "UpgradeDemo", "UpgradeDemo", &[v2_pack.clone()]);
        assert_eq!(det.status, "pack_upgradable");
        assert!(det.can_apply);
        assert!(det.can_restore);
        assert!(!det.needs_repatch);
        assert_eq!(det.matched_entries, 4);

        // 3. Stage upgrade patch -> reads pristine .lindeck-orig, produces 4 entries, preserves backup!
        let staging = mk_temp_plugin("pack_upgrade_stage");
        let (st_det, meta_opt) = stage_i18n_patch_for_installed_plugin(
            &dir,
            "UpgradeDemo",
            "UpgradeDemo",
            &staging,
            &[v2_pack.clone()],
        )
        .unwrap();
        assert_eq!(st_det.status, "pack_upgradable");
        let m2 = meta_opt.expect("upgraded meta");
        assert_eq!(m2.applied_entries, 4);
        assert_eq!(m2.pack_version, "2");
        assert_eq!(m2.orig_sha256, m1.orig_sha256);
        let staged_js = std::fs::read_to_string(staging.join("dist/index.js")).unwrap();
        assert!(staged_js.contains("重载主题"));
        assert!(staged_js.contains("删除主题"));
        assert_eq!(
            std::fs::read_to_string(dir.join(LINDECK_I18N_BACKUP_REL)).unwrap(),
            original_js
        );

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&staging);
    }

    #[test]
    fn load_effective_i18n_packs_never_downgrades_newer_embedded_packs_from_stale_cache() {
        let embedded = embedded_i18n_packs();
        let sample = embedded
            .iter()
            .find(|p| p.id == "css-loader")
            .expect("css-loader embedded");

        let cache_dir = mk_temp_plugin("stale_cache");
        let cache_file = cache_dir.join("i18n-packs.json");
        let stale_bundle = I18nPacksBundle {
            schema_version: 1,
            generated_at: "2026-01-01T00:00:00Z".into(),
            packs: vec![I18nPack {
                schema_version: 1,
                id: "css-loader".into(),
                match_dirs: vec!["CSS Loader".into()],
                match_names: vec!["CSS Loader".into()],
                mode: "js_ui_literals".into(),
                min_matches: 1,
                version: "0".into(),
                entries: vec![I18nPackEntry {
                    ctx: "text".into(),
                    key: None,
                    en: "Stale Entry".into(),
                    zh: "旧词条".into(),
                }],
            }],
        };
        std::fs::write(&cache_file, serde_json::to_string(&stale_bundle).unwrap()).unwrap();

        let merged = load_effective_i18n_packs(Some(&cache_file));
        let eff = merged
            .iter()
            .find(|p| p.id == "css-loader")
            .expect("css-loader merged");
        assert_eq!(eff.entries.len(), sample.entries.len());
        assert_eq!(eff.version, sample.version);

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn detects_external_lc_messages_gettext_mo() {
        let dir = mk_temp_plugin("lc_messages_mo");
        std::fs::write(dir.join("dist/index.js"), "export default function(){ return null; }")
            .unwrap();
        let lc_dir = dir.join("locales/zh_CN/LC_MESSAGES");
        std::fs::create_dir_all(&lc_dir).unwrap();
        let mut fake_mo = vec![0xDE, 0x12, 0x04, 0x95];
        fake_mo.resize(512, 0);
        std::fs::write(lc_dir.join("plugin.mo"), &fake_mo).unwrap();

        let packs = embedded_i18n_packs();
        let det = detect_plugin_i18n_status(&dir, "GettextPlugin", "GettextPlugin", &packs);
        assert_eq!(det.status, "native_zh");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_all_real_mirrored_plugins_when_env_set() {
        let Ok(root_str) = std::env::var("LINDECK_VERIFY_ALL_PLUGINS_DIR") else {
            return;
        };
        let root = Path::new(&root_str);
        assert!(root.is_dir(), "LINDECK_VERIFY_ALL_PLUGINS_DIR does not exist");
        let packs = embedded_i18n_packs();
        let mut native_cnt = 0usize;
        let mut steam_cnt = 0usize;
        let mut patch_ok = 0usize;
        let mut patch_fail = Vec::new();
        let mut english_unmatched = Vec::new();
        let mut total_matched_entries = 0usize;
        let mut total_replacements = 0usize;

        let mut dirs: Vec<_> = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();

        for pdir in dirs {
            let dir_name = pdir.file_name().unwrap().to_string_lossy().into_owned();
            let plugin_name = std::fs::read_to_string(pdir.join("plugin.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                .unwrap_or_else(|| dir_name.clone());

            let det = detect_plugin_i18n_status(&pdir, &dir_name, &plugin_name, &packs);
            match det.status.as_str() {
                "native_zh" => native_cnt += 1,
                "steam_tokens" => steam_cnt += 1,
                "patch_available" => {
                    let pack = find_matching_pack(&packs, &dir_name, &plugin_name).unwrap();
                    let src = std::fs::read_to_string(pdir.join("dist/index.js")).unwrap();
                    match apply_i18n_pack_to_js(&src, pack) {
                        Ok(out) => {
                            patch_ok += 1;
                            total_matched_entries += out.matched_entries;
                            total_replacements += out.total_replacements;
                        }
                        Err(e) => patch_fail.push(format!("{}: {}", plugin_name, e)),
                    }
                }
                _ => {
                    if let Some(pack) = find_matching_pack(&packs, &dir_name, &plugin_name) {
                        let src = std::fs::read_to_string(pdir.join("dist/index.js")).unwrap_or_default();
                        let err = apply_i18n_pack_to_js(&src, pack).err().map(|e| e.to_string()).unwrap_or_default();
                        patch_fail.push(format!("{} (pack={}): {}", plugin_name, pack.id, err));
                    } else {
                        english_unmatched.push(plugin_name);
                    }
                }
            }
        }
        eprintln!(
            "REAL 114-PLUGIN VERIFICATION: native_zh={}, steam_tokens={}, patch_ok={}, total_matched_entries={}, total_replacements={}, unmatched={:?}, failures={:?}",
            native_cnt, steam_cnt, patch_ok, total_matched_entries, total_replacements, english_unmatched, patch_fail
        );
        assert!(patch_fail.is_empty(), "Patch failures on real plugins: {:?}", patch_fail);
    }
}
