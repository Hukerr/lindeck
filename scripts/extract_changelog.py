#!/usr/bin/env python3
"""Extract a version-specific Chinese release note section from CHANGELOG.md.

Usage:
    python3 scripts/extract_changelog.py <tag> [--changelog CHANGELOG.md] [--out release_notes.md]

Examples:
    python3 scripts/extract_changelog.py v0.7.0 --out release_notes.md
    python3 scripts/extract_changelog.py 0.6.0
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

SECTION_HEADING_RE = re.compile(r"^##\s+(.+?)\s*$")
TAG_EXTRACT_RE = re.compile(r"^\[?\s*[vV]?([0-9A-Za-z._+-]+)\s*\]?(?:\s|$|[-–—:])")
MAX_RELEASE_BODY_BYTES = 28_000  # Strict ceiling under GitHub/GitCode 30 KiB UTF-8 limit


def truncate_utf8_bytes(text: str, max_bytes: int = MAX_RELEASE_BODY_BYTES) -> str:
    """Truncate `text` cleanly on a UTF-8 character boundary to at most `max_bytes` bytes."""
    encoded = text.encode("utf-8")
    if len(encoded) <= max_bytes:
        return text
    if max_bytes <= 0:
        return ""
    cut = max_bytes
    while cut > 0 and (encoded[cut] & 0xC0) == 0x80:
        cut -= 1
    return encoded[:cut].decode("utf-8")


def normalize_tag_version(raw_tag: str) -> str:
    """Normalize a tag like 'v0.7.0', 'V0.7.0', or '0.7.0' to '0.7.0'."""
    cleaned = raw_tag.strip()
    if len(cleaned) >= 2 and cleaned[0] in ("v", "V") and cleaned[1].isdigit():
        cleaned = cleaned[1:]
    return cleaned


def display_tag(raw_tag: str) -> str:
    """Return canonical display tag with leading 'v' for SemVer tags."""
    norm = normalize_tag_version(raw_tag)
    if norm and norm[0].isdigit():
        return f"v{norm}"
    return raw_tag.strip() or "v0.0.0"


def build_verification_footer(tag: str) -> str:
    ver = normalize_tag_version(tag) or "0.0.0"
    appimage_name = f"LinDeck-{ver}-x86_64.AppImage"
    return (
        "---\n\n"
        "### 下载与安全校验\n"
        f"- **便携单文件包**：`{appimage_name}`（基于 `ubuntu-22.04` / glibc 2.35 构建，兼容 SteamOS 3.5+ 与主流 x86_64 桌面 Linux）\n"
        "- **完整性校验**：本版本附带 `SHA256SUMS.txt`，可在终端执行 `sha256sum -c SHA256SUMS.txt` 核对；"
        "已安装 LinDeck 的用户可直接在软件内点击 **「检查更新」**，自动完成 GitCode 国内直连 / GitHub 双源测速、SHA-256 与 ELF 魔数校验自更新。"
    )


def extract_section(changelog_text: str, tag: str) -> str | None:
    """Extract the markdown section matching `tag` up to the next `## ` heading."""
    target_norm = normalize_tag_version(tag).lower()
    if not target_norm:
        return None

    lines = changelog_text.splitlines()
    start_idx: int | None = None
    end_idx: int = len(lines)

    for idx, line in enumerate(lines):
        m = SECTION_HEADING_RE.match(line)
        if not m:
            continue
        heading_body = m.group(1).strip()
        if start_idx is None:
            tm = TAG_EXTRACT_RE.match(heading_body)
            if tm and tm.group(1).strip().lower() == target_norm:
                start_idx = idx
        else:
            end_idx = idx
            break

    if start_idx is None:
        return None

    section_lines = lines[start_idx:end_idx]
    # Strip trailing blank lines and horizontal rule separators (`---`) before appending footer
    while section_lines and (
        not section_lines[-1].strip() or re.fullmatch(r"-{3,}|\*{3,}|_{3,}", section_lines[-1].strip())
    ):
        section_lines.pop()

    extracted = "\n".join(section_lines).strip()
    return extracted or None


def build_fallback_notes(tag: str) -> str:
    dtag = display_tag(tag)
    return (
        f"## LinDeck {dtag}\n\n"
        f"- LinDeck `{dtag}` 正式版本（SteamOS 3.5+ / Desktop Linux x86_64 AppImage）。\n"
        "- 完整版本变更记录请参阅仓库根目录 `CHANGELOG.md`。"
    )


def extract_release_notes(
    tag: str,
    changelog_path: Path,
    max_bytes: int = MAX_RELEASE_BODY_BYTES,
) -> tuple[str, bool]:
    """Return `(markdown_notes, matched_changelog_section)` capped at `max_bytes` UTF-8 bytes."""
    section: str | None = None
    if changelog_path.is_file():
        text = changelog_path.read_text(encoding="utf-8")
        section = extract_section(text, tag)
    else:
        print(
            f"[warn] Changelog file not found: {changelog_path}; using fallback release notes.",
            file=sys.stderr,
        )

    matched = section is not None
    if not matched:
        print(
            f"[warn] No CHANGELOG section matched tag '{tag}' in {changelog_path}; using fallback release notes.",
            file=sys.stderr,
        )
        body = build_fallback_notes(tag)
    else:
        body = section  # type: ignore[assignment]

    footer = build_verification_footer(tag)
    full = f"{body}\n\n{footer}\n"
    if len(full.encode("utf-8")) > max_bytes:
        notice_and_footer = (
            "\n\n…（正文超出 30 KiB UTF-8 上限已安全截断，完整内容请见 `CHANGELOG.md`）\n\n"
            f"{footer}\n"
        )
        budget = max_bytes - len(notice_and_footer.encode("utf-8"))
        if budget > 0:
            body_trunc = truncate_utf8_bytes(body, budget).rstrip()
            full = f"{body_trunc}{notice_and_footer}"
        else:
            full = truncate_utf8_bytes(full, max_bytes)
    return full, matched


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Extract release notes for a specific tag from CHANGELOG.md."
    )
    parser.add_argument(
        "tag",
        help="Git tag or version string (e.g. v0.7.0 or 0.7.0).",
    )
    parser.add_argument(
        "--changelog",
        type=Path,
        default=Path("CHANGELOG.md"),
        help="Path to CHANGELOG.md (default: CHANGELOG.md).",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="Optional output markdown file path. Writes to stdout when omitted.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    notes, matched = extract_release_notes(args.tag, args.changelog)

    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(notes, encoding="utf-8")
        status = "matched" if matched else "fallback"
        print(f"Wrote release notes ({status}) for {args.tag} -> {args.out}")
    else:
        if hasattr(sys.stdout, "reconfigure"):
            try:
                sys.stdout.reconfigure(encoding="utf-8")
            except Exception:
                pass
        sys.stdout.write(notes)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
