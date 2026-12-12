#!/usr/bin/env python3
"""Privilege-dropped Mod Manager worker for LinDeck Companion.

CRITICAL SECURITY INVARIANT:
- This script MUST NEVER execute file I/O as root (euid == 0).
- Decky's `main.py` spawns this module in a subprocess dropped to `DECKY_USER`
  (uid/gid of `deck`) so every lockfile, temp file, registry write, hardlink,
  copy, and backup is owned natively by `deck:deck`.
- Shares the exact canonical schema v1 registry and `flock` lockfile with
  Desktop LinDeck (`src-tauri/src/core/mods.rs`).
"""

from __future__ import annotations

from contextlib import contextmanager
import copy
from datetime import datetime, timezone
import errno
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import sys
from typing import Any, Iterator
import uuid

try:
    import fcntl
except ImportError:  # Windows unit tests
    fcntl = None  # type: ignore[assignment]

REGISTRY_SCHEMA_VERSION = 1
APPID_RE = re.compile(r"^[0-9]{1,12}$")
WINDOWS_DRIVE_RE = re.compile(r"^[A-Za-z]:")

PROTECTED_SYSTEM_PREFIXES = (
    "/usr",
    "/etc",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/boot",
    "/proc",
    "/sys",
    "/dev",
    "/root",
    "/var",
    "/opt",
)


class ModWorkerError(Exception):
    def __init__(self, message: str, error_code: str = "mod_error") -> None:
        super().__init__(message)
        self.message = message
        self.error_code = error_code


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def ensure_not_root() -> None:
    """Hard defense-in-depth guard: refuse execution when running as UID 0."""
    geteuid = getattr(os, "geteuid", None)
    if callable(geteuid) and geteuid() == 0:
        raise ModWorkerError(
            "安全保护：拒绝以 root 身份执行模组文件操作。",
            error_code="root_forbidden",
        )


def resolve_mods_data_dir(
    xdg_data_home: str | None = None,
    user_home: str | None = None,
) -> Path:
    """Resolve canonical `$XDG_DATA_HOME/lindeck/mods` (fallback `~/.local/share/lindeck/mods`)."""
    xdg = (
        xdg_data_home
        if xdg_data_home is not None
        else os.environ.get("XDG_DATA_HOME", "")
    ).strip()
    if xdg:
        return Path(xdg) / "lindeck" / "mods"

    home = (
        user_home
        if user_home is not None
        else (os.environ.get("DECKY_USER_HOME") or os.environ.get("HOME") or "")
    ).strip()
    if not home:
        home = str(Path.home())
    return Path(home) / ".local" / "share" / "lindeck" / "mods"


def validate_safe_rel_path(rel_path: str) -> PurePosixPath:
    """Validate a registry relative path, rejecting traversal, absolute paths, and drives."""
    if not isinstance(rel_path, str):
        raise ModWorkerError("文件路径格式无效。", error_code="invalid_path")
    if not rel_path or "\x00" in rel_path:
        raise ModWorkerError("文件路径为空或包含非法字符。", error_code="invalid_path")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in rel_path):
        raise ModWorkerError("文件路径包含非法控制字符。", error_code="invalid_path")

    normalized = rel_path.replace("\\", "/")
    if normalized.startswith("/") or WINDOWS_DRIVE_RE.match(normalized):
        raise ModWorkerError(
            f"拒绝绝对路径或驱动器路径：{rel_path}", error_code="path_traversal"
        )

    parts = [p for p in normalized.split("/") if p != ""]
    if not parts:
        raise ModWorkerError("文件路径不能为空。", error_code="invalid_path")

    for part in parts:
        if part in (".", ".."):
            raise ModWorkerError(
                f"检测到非法路径穿越片段：{rel_path}", error_code="path_traversal"
            )
        if WINDOWS_DRIVE_RE.match(part):
            raise ModWorkerError(
                f"检测到非法驱动器片段：{rel_path}", error_code="path_traversal"
            )

    return PurePosixPath(*parts)


def validate_not_protected_system_path(target_path: Path) -> None:
    """Refuse deploying into Linux system directories or filesystem root."""
    raw = str(target_path).replace("\\", "/").rstrip("/")
    if not raw or raw == "/":
        raise ModWorkerError("拒绝操作根目录路径。", error_code="unsafe_root")
    for prefix in PROTECTED_SYSTEM_PREFIXES:
        if raw == prefix or raw.startswith(prefix + "/"):
            raise ModWorkerError(
                f"拒绝操作系统目录：{target_path}", error_code="unsafe_root"
            )


def _is_relative_to(child: Path, parent: Path) -> bool:
    try:
        child.relative_to(parent)
        return True
    except ValueError:
        return False


def _match_case_insensitive_entry(parent_dir: Path, segment: str) -> str:
    """Fold segment casing to match an existing entry on case-sensitive Linux filesystems."""
    exact = parent_dir / segment
    if exact.exists() or exact.is_symlink():
        return segment
    if not parent_dir.is_dir():
        return segment
    target_lower = segment.lower()
    try:
        for entry in parent_dir.iterdir():
            if entry.name.lower() == target_lower:
                return entry.name
    except OSError:
        return segment
    return segment


def safe_resolve_under(
    base_dir: Path,
    rel_path: str,
    *,
    fold_case: bool = False,
    reject_leaf_symlink: bool = True,
) -> Path:
    """Resolve `base_dir / rel_path` while rejecting traversal and escaping symlinks."""
    rel = validate_safe_rel_path(rel_path)
    base_resolved = base_dir.resolve()

    current = base_dir
    parts = list(rel.parts)
    for idx, part in enumerate(parts):
        if fold_case:
            part = _match_case_insensitive_entry(current, part)
        nxt = current / part
        is_last = idx == len(parts) - 1

        if nxt.is_symlink():
            if is_last and reject_leaf_symlink:
                raise ModWorkerError(
                    f"拒绝操作符号链接目标：{nxt.name}", error_code="symlink_rejected"
                )
            resolved_nxt = nxt.resolve()
            if not _is_relative_to(resolved_nxt, base_resolved):
                raise ModWorkerError(
                    f"拒绝越界符号链接：{rel_path}", error_code="symlink_rejected"
                )
        elif nxt.exists():
            resolved_nxt = nxt.resolve()
            if not _is_relative_to(resolved_nxt, base_resolved):
                raise ModWorkerError(
                    f"路径超出允许目录边界：{rel_path}", error_code="path_traversal"
                )
        current = nxt

    # Verify normalized final path stays inside resolved base_dir
    final_resolved = current.resolve()
    if not _is_relative_to(final_resolved, base_resolved):
        raise ModWorkerError(
            f"目标路径越界：{rel_path}", error_code="path_traversal"
        )
    return current


def find_running_steam_appids(proc_root: Path = Path("/proc")) -> set[str]:
    """Inspect `/proc/<pid>/environ` and `/proc/<pid>/cmdline` for running Steam AppIDs."""
    running: set[str] = set()
    if not proc_root.is_dir():
        return running

    try:
        entries = list(proc_root.iterdir())
    except OSError:
        return running

    for pid_dir in entries:
        if not pid_dir.name.isdigit():
            continue

        # 1. Check /proc/<pid>/environ for SteamAppId=<id> or STEAM_COMPAT_APP_ID=<id>
        env_file = pid_dir / "environ"
        try:
            raw_env = env_file.read_bytes()
        except OSError:
            raw_env = b""
        if raw_env:
            for item in raw_env.split(b"\x00"):
                if item.startswith(b"SteamAppId=") or item.startswith(
                    b"STEAM_COMPAT_APP_ID="
                ):
                    _, _, val_b = item.partition(b"=")
                    val = val_b.decode("utf-8", errors="ignore").strip()
                    if val and val != "0" and APPID_RE.fullmatch(val):
                        running.add(val)

        # 2. Also check /proc/<pid>/cmdline for `AppId=<id>` (Steam reaper launch wrapper)
        cmd_file = pid_dir / "cmdline"
        try:
            raw_cmd = cmd_file.read_bytes()
        except OSError:
            raw_cmd = b""
        if raw_cmd:
            for token_b in raw_cmd.split(b"\x00"):
                if token_b.startswith(b"AppId="):
                    val = token_b[6:].decode("utf-8", errors="ignore").strip()
                    if val and val != "0" and APPID_RE.fullmatch(val):
                        running.add(val)

    return running


@contextmanager
def registry_lock(data_dir: Path) -> Iterator[None]:
    """Acquire shared advisory flock on `$XDG_DATA_HOME/lindeck/mods/registry.lock`."""
    data_dir.mkdir(parents=True, exist_ok=True)
    lock_path = data_dir / "registry.lock"
    if lock_path.is_symlink():
        raise ModWorkerError("拒绝锁定符号链接文件 registry.lock。", error_code="symlink_rejected")
    fd = os.open(str(lock_path), os.O_CREAT | os.O_RDWR, 0o644)
    try:
        if fcntl is not None:
            fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        try:
            if fcntl is not None:
                fcntl.flock(fd, fcntl.LOCK_UN)
        finally:
            os.close(fd)


def load_registry(data_dir: Path) -> dict[str, Any]:
    reg_path = data_dir / "registry.json"
    if not reg_path.exists():
        return {
            "schema_version": REGISTRY_SCHEMA_VERSION,
            "updated_at": "",
            "games": {},
        }
    if reg_path.is_symlink():
        raise ModWorkerError("拒绝读取符号链接 registry.json。", error_code="symlink_rejected")
    try:
        raw = reg_path.read_text(encoding="utf-8")
        data = json.loads(raw)
    except (OSError, json.JSONDecodeError) as exc:
        raise ModWorkerError(
            f"读取模组注册表失败：{exc}", error_code="registry_corrupt"
        ) from exc

    if not isinstance(data, dict):
        raise ModWorkerError("模组注册表格式无效。", error_code="registry_corrupt")
    schema_ver = data.get("schema_version", REGISTRY_SCHEMA_VERSION)
    if schema_ver != REGISTRY_SCHEMA_VERSION:
        raise ModWorkerError(
            f"不支持的模组注册表版本：{schema_ver}", error_code="unsupported_schema"
        )
    games = data.get("games")
    if games is None:
        data["games"] = {}
    elif not isinstance(games, dict):
        raise ModWorkerError("模组注册表 games 字段无效。", error_code="registry_corrupt")
    return data


def save_registry_atomic(data_dir: Path, registry: dict[str, Any]) -> None:
    data_dir.mkdir(parents=True, exist_ok=True)
    reg_path = data_dir / "registry.json"
    if reg_path.is_symlink():
        raise ModWorkerError("拒绝覆盖符号链接 registry.json。", error_code="symlink_rejected")

    registry["schema_version"] = REGISTRY_SCHEMA_VERSION
    registry["updated_at"] = utc_now_iso()
    payload = json.dumps(registry, ensure_ascii=False, indent=2) + "\n"

    tmp_path = data_dir / f".registry.json.tmp.{os.getpid()}"
    with open(tmp_path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(payload)
        fh.flush()
        os.fsync(fh.fileno())
    os.replace(tmp_path, reg_path)


def _resolve_backup_root(game: dict[str, Any], data_dir: Path, appid: str) -> Path:
    lib_root = str(game.get("library_root") or "").strip()
    if lib_root:
        lib_path = Path(lib_root)
        validate_not_protected_system_path(lib_path)
        return lib_path / ".lindeck-mods-backups" / appid
    return data_dir / "backups" / appid


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while True:
            chunk = fh.read(64 * 1024)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def _copy_and_fsync(src: Path, dst: Path) -> None:
    with open(src, "rb") as src_fh, open(dst, "wb") as dst_fh:
        shutil.copyfileobj(src_fh, dst_fh, length=1024 * 1024)
        dst_fh.flush()
        os.fsync(dst_fh.fileno())


def _atomic_copy_file(src: Path, dst: Path) -> None:
    if src.is_symlink():
        raise ModWorkerError(
            f"拒绝复制符号链接源文件：{src.name}", error_code="symlink_rejected"
        )
    if dst.is_symlink():
        raise ModWorkerError(
            f"拒绝覆盖符号链接目标：{dst.name}", error_code="symlink_rejected"
        )
    if dst.is_dir():
        raise ModWorkerError(
            f"部署目标已存在同名目录，已拒绝覆盖：{dst}",
            error_code="invalid_target",
        )
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp = dst.parent / f".{dst.name}.lindeck_tmp.{os.getpid()}.{uuid.uuid4().hex[:8]}"
    try:
        _copy_and_fsync(src, tmp)
        os.replace(tmp, dst)
    except Exception:
        try:
            if tmp.exists() or tmp.is_symlink():
                tmp.unlink()
        except OSError:
            pass
        raise


def _deploy_file_hardlink_or_copy(src: Path, dst: Path) -> str:
    """Deploy `src` -> `dst` via atomic hardlink, falling back to atomic cross-device copy."""
    if src.is_symlink():
        raise ModWorkerError(
            f"拒绝部署符号链接源文件：{src.name}", error_code="symlink_rejected"
        )
    if dst.is_symlink():
        raise ModWorkerError(
            f"拒绝覆盖符号链接目标：{dst.name}", error_code="symlink_rejected"
        )
    if dst.is_dir():
        raise ModWorkerError(
            f"部署目标已存在同名目录，已拒绝覆盖：{dst}",
            error_code="invalid_target",
        )
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp = dst.parent / f".{dst.name}.lindeck_tmp.{os.getpid()}.{uuid.uuid4().hex[:8]}"
    try:
        if tmp.exists() or tmp.is_symlink():
            tmp.unlink()
        try:
            os.link(src, tmp)
            method = "hardlink"
        except OSError as exc:
            if exc.errno not in (
                errno.EXDEV,
                errno.EPERM,
                errno.EACCES,
                errno.EOPNOTSUPP,
                errno.ENOTSUP,
                errno.EMLINK,
                errno.EINVAL,
                errno.ENOSYS,
            ):
                # Fall back to copy for any filesystem link limitation as well
                pass
            if tmp.exists() or tmp.is_symlink():
                tmp.unlink()
            _copy_and_fsync(src, tmp)
            method = "copy"

        os.replace(tmp, dst)
        return method
    except Exception:
        try:
            if tmp.exists() or tmp.is_symlink():
                tmp.unlink()
        except OSError:
            pass
        raise


def _is_same_inode(src: Path, dst: Path) -> bool:
    try:
        st_src = os.lstat(src)
        st_dst = os.lstat(dst)
    except OSError:
        return False
    if (
        stat.S_ISLNK(st_src.st_mode)
        or stat.S_ISLNK(st_dst.st_mode)
        or not stat.S_ISREG(st_src.st_mode)
        or not stat.S_ISREG(st_dst.st_mode)
    ):
        return False
    return (
        st_src.st_ino != 0
        and st_src.st_ino == st_dst.st_ino
        and st_src.st_dev == st_dst.st_dev
    )


def _same_file_contents_fast(
    src: Path,
    dst: Path,
    *,
    expected_sha256: str = "",
    prev_method: str = "",
) -> bool:
    """Fast check: matching (st_dev, st_ino) for hardlinks OR verified SHA-256 for copies."""
    try:
        st_src = os.lstat(src)
        st_dst = os.lstat(dst)
    except OSError:
        return False
    if (
        stat.S_ISLNK(st_src.st_mode)
        or stat.S_ISLNK(st_dst.st_mode)
        or not stat.S_ISREG(st_src.st_mode)
        or not stat.S_ISREG(st_dst.st_mode)
    ):
        return False
    if st_src.st_size != st_dst.st_size:
        return False
    if _is_same_inode(src, dst):
        return True
    if prev_method == "hardlink" and os.name == "posix":
        return False
    try:
        dst_sha = _sha256_file(dst)
        src_sha = _sha256_file(src)
    except OSError:
        return False
    if dst_sha != src_sha:
        return False
    exp = expected_sha256.strip().lower()
    if exp and dst_sha != exp:
        return False
    return True


def _prune_empty_parents(start_dir: Path, stop_roots: set[Path]) -> None:
    """Remove empty directories created by deployment, stopping strictly before game roots."""
    resolved_stops = set()
    for root in stop_roots:
        try:
            resolved_stops.add(root.resolve())
        except OSError:
            pass

    current = start_dir
    for _ in range(32):
        try:
            cur_resolved = current.resolve()
        except OSError:
            break
        if cur_resolved in resolved_stops:
            break
        # Must remain strictly inside at least one stop root
        if resolved_stops and not any(
            _is_relative_to(cur_resolved, stop) and cur_resolved != stop
            for stop in resolved_stops
        ):
            break
        if current.is_symlink() or not current.is_dir():
            break
        try:
            next(current.iterdir())
            # Directory not empty
            break
        except StopIteration:
            try:
                current.rmdir()
            except OSError:
                break
            current = current.parent
        except OSError:
            break


def _collect_allowed_game_roots(game: dict[str, Any]) -> set[Path]:
    roots: set[Path] = set()
    for key in ("install_path", "proton_drive_c", "library_root"):
        val = str(game.get(key) or "").strip()
        if val:
            roots.add(Path(val))
    for mod in game.get("mods") or []:
        t_root = str(mod.get("target_root") or "").strip()
        if t_root:
            roots.add(Path(t_root))
    return roots


def _mod_target_key(mod: dict[str, Any], rel_path: str) -> str:
    t_root = str(mod.get("target_root") or "").replace("\\", "/").rstrip("/")
    t_rel = str(mod.get("target_rel_dir") or "").replace("\\", "/").strip("/")
    f_rel = rel_path.replace("\\", "/").lstrip("/")
    joined = "/".join(p for p in (t_root, t_rel, f_rel) if p)
    return joined.lower()


def format_launch_options(dll_overrides: list[str]) -> str:
    cleaned = sorted(
        {
            d.strip().removesuffix(".dll")
            for d in dll_overrides
            if isinstance(d, str) and d.strip()
        }
    )
    if not cleaned:
        return ""
    joined = ",".join(cleaned)
    return f'WINEDLLOVERRIDES="{joined}=n,b" %command%'


def build_game_summary(
    appid: str,
    game: dict[str, Any],
    running_appids: set[str],
) -> dict[str, Any]:
    """Compute UI-ready summary with conflict counts, running status, and WINEDLLOVERRIDES."""
    mods = game.get("mods") or []
    install_path = str(game.get("install_path") or "")
    storage_available = bool(install_path) and Path(install_path).is_dir()

    # Conflict map across currently enabled mods
    enabled_mods = [m for m in mods if bool(m.get("enabled"))]
    enabled_sorted = sorted(
        enabled_mods,
        key=lambda m: (
            int(m.get("priority", 0)),
            str(m.get("installed_at", "")),
            str(m.get("id", "")),
        ),
    )

    file_owners: dict[str, list[str]] = {}
    for mod in enabled_sorted:
        mod_id = str(mod.get("id") or "")
        for f in mod.get("files") or []:
            rel = str(f.get("rel_path") or "")
            if not rel:
                continue
            key = _mod_target_key(mod, rel)
            file_owners.setdefault(key, []).append(mod_id)

    conflict_files_by_mod: dict[str, int] = {}
    overridden_files_by_mod: dict[str, int] = {}
    game_conflict_count = 0

    for owners in file_owners.values():
        if len(owners) > 1:
            game_conflict_count += 1
            winner = owners[-1]
            for owner in set(owners):
                conflict_files_by_mod[owner] = conflict_files_by_mod.get(owner, 0) + 1
                if owner != winner:
                    overridden_files_by_mod[owner] = (
                        overridden_files_by_mod.get(owner, 0) + 1
                    )

    enabled_dlls: set[str] = set()
    mod_summaries: list[dict[str, Any]] = []
    # Display higher priority mods first in QAM list
    display_mods = sorted(
        mods,
        key=lambda m: (
            -int(m.get("priority", 0)),
            str(m.get("name", "")).lower(),
            str(m.get("id", "")),
        ),
    )

    for mod in display_mods:
        mod_id = str(mod.get("id") or "")
        files = mod.get("files") or []
        total_bytes = sum(
            int(f.get("size", f.get("size_bytes", 0)) or 0) for f in files if isinstance(f, dict)
        )
        dlls = [
            str(d).strip()
            for d in (mod.get("dll_overrides") or [])
            if isinstance(d, str) and str(d).strip()
        ]
        if mod.get("enabled"):
            enabled_dlls.update(dlls)

        mod_summaries.append(
            {
                "id": mod_id,
                "name": str(mod.get("name") or mod_id),
                "enabled": bool(mod.get("enabled")),
                "priority": int(mod.get("priority", 0)),
                "mod_type": str(mod.get("mod_type") or ""),
                "file_count": len(files),
                "total_bytes": total_bytes,
                "dll_overrides": dlls,
                "conflict_count": conflict_files_by_mod.get(mod_id, 0),
                "overridden_count": overridden_files_by_mod.get(mod_id, 0),
                "notes": str(mod.get("notes") or ""),
                "installed_at": str(mod.get("installed_at") or ""),
            }
        )

    sorted_dlls = sorted(enabled_dlls)
    return {
        "appid": appid,
        "name": str(game.get("name") or f"App {appid}"),
        "engine": str(game.get("engine") or ""),
        "install_path": install_path,
        "storage_available": storage_available,
        "is_running": appid in running_appids,
        "total_mods": len(mods),
        "enabled_mods": len(enabled_mods),
        "conflict_count": game_conflict_count,
        "dll_overrides": sorted_dlls,
        "recommended_launch_options": format_launch_options(sorted_dlls),
        "mods": mod_summaries,
    }


def reconcile_game_mods(
    appid: str,
    game: dict[str, Any],
    data_dir: Path,
    *,
    registry: dict[str, Any] | None = None,
    pre_mutation_mods: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """Reconcile deployed mod files atomically with vanilla backup/restore and conflict priority."""
    backup_root = _resolve_backup_root(game, data_dir, appid)
    if backup_root.is_symlink():
        raise ModWorkerError(
            f"拒绝使用符号链接备份目录：{backup_root}", error_code="symlink_rejected"
        )
    allowed_roots = _collect_allowed_game_roots(game)
    deployed_files: dict[str, dict[str, Any]] = dict(game.get("deployed_files") or {})

    # Index previously deployed paths by case-insensitive key so casing stays stable
    existing_case_map: dict[str, str] = {k.lower(): k for k in deployed_files.keys()}

    mods = list(game.get("mods") or [])
    enabled_mods = [m for m in mods if bool(m.get("enabled"))]
    # Ascending priority so later entries (higher priority) overwrite earlier ones in desired{}
    enabled_mods.sort(
        key=lambda m: (
            int(m.get("priority", 0)),
            str(m.get("installed_at", "")),
            str(m.get("id", "")),
        )
    )

    desired: dict[str, dict[str, Any]] = {}
    desired_case_key_to_abs: dict[str, str] = {}

    for mod in enabled_mods:
        mod_id = str(mod.get("id") or "")
        target_root_raw = str(mod.get("target_root") or "").strip()
        staging_dir_raw = str(mod.get("staging_dir") or "").strip()
        target_rel_dir = str(mod.get("target_rel_dir") or "").strip()

        if not target_root_raw or not staging_dir_raw:
            raise ModWorkerError(
                f"模组「{mod.get('name', mod_id)}」缺少目标目录或暂存目录。",
                error_code="invalid_mod_entry",
            )

        target_root = Path(target_root_raw)
        validate_not_protected_system_path(target_root)
        if target_root.is_symlink():
            raise ModWorkerError(
                f"拒绝向符号链接目标根目录部署：{target_root}",
                error_code="symlink_rejected",
            )

        staging_dir = Path(staging_dir_raw)
        if staging_dir.is_symlink() or not staging_dir.is_dir():
            raise ModWorkerError(
                f"模组暂存目录缺失或不可用：{mod.get('name', mod_id)}",
                error_code="staging_missing",
            )

        if target_rel_dir:
            deploy_base = safe_resolve_under(
                target_root,
                target_rel_dir,
                fold_case=True,
                reject_leaf_symlink=True,
            )
        else:
            deploy_base = target_root

        for f in mod.get("files") or []:
            rel_path = str(f.get("rel_path") or "")
            src_path = safe_resolve_under(
                staging_dir, rel_path, fold_case=False, reject_leaf_symlink=True
            )
            if src_path.is_symlink():
                raise ModWorkerError(
                    f"拒绝部署符号链接暂存文件：{src_path.name}",
                    error_code="symlink_rejected",
                )
            if not src_path.is_file():
                raise ModWorkerError(
                    f"暂存文件缺失：{rel_path}", error_code="staging_missing"
                )

            dst_path = safe_resolve_under(
                deploy_base, rel_path, fold_case=True, reject_leaf_symlink=True
            )
            abs_str = str(dst_path)
            lower_key = abs_str.lower()

            # Keep consistent exact path if another mod or previous deploy already mapped this key
            if lower_key in desired_case_key_to_abs:
                abs_str = desired_case_key_to_abs[lower_key]
                dst_path = Path(abs_str)
            elif lower_key in existing_case_map:
                abs_str = existing_case_map[lower_key]
                dst_path = Path(abs_str)
            else:
                desired_case_key_to_abs[lower_key] = abs_str

            if dst_path.is_symlink():
                raise ModWorkerError(
                    f"拒绝覆盖符号链接文件：{dst_path.name}",
                    error_code="symlink_rejected",
                )
            if dst_path.is_dir():
                raise ModWorkerError(
                    f"部署目标已存在同名目录，已拒绝覆盖：{dst_path}",
                    error_code="invalid_target",
                )

            desired[abs_str] = {
                "mod_id": mod_id,
                "src_path": src_path,
                "dst_path": dst_path,
                "target_root": target_root,
                "expected_sha256": str(f.get("sha256") or ""),
            }

    # Phase 0b: Validate all obsolete targets and backup paths BEFORE any disk mutation
    obsolete_items: list[tuple[str, dict[str, Any]]] = []
    resolved_roots = [r.resolve() for r in allowed_roots if r.exists()]
    for abs_target, record in list(deployed_files.items()):
        if abs_target in desired:
            continue
        dst_path = Path(abs_target)
        validate_not_protected_system_path(dst_path)
        if resolved_roots:
            parent_res = dst_path.parent.resolve()
            if not any(_is_relative_to(parent_res, root) for root in resolved_roots):
                raise ModWorkerError(
                    f"拒绝清理超出游戏目录边界的文件：{abs_target}",
                    error_code="path_traversal",
                )
        if dst_path.is_symlink():
            raise ModWorkerError(
                f"拒绝操作符号链接目标文件：{dst_path.name}",
                error_code="symlink_rejected",
            )
        backup_rel = str(record.get("backup_rel_path") or "").strip()
        if backup_rel:
            backup_file = safe_resolve_under(
                backup_root, backup_rel, fold_case=False, reject_leaf_symlink=True
            )
            if backup_file.is_symlink():
                raise ModWorkerError(
                    f"拒绝读取符号链接备份文件：{backup_file.name}",
                    error_code="symlink_rejected",
                )
        obsolete_items.append((abs_target, record))

    # Phase 1: Capture ALL missing `.orig` vanilla backups FIRST before touching/removing/overwriting any target,
    # and record ALL desired entries without a prior `deployed_files` record (including brand-new files with
    # `backup_rel_path=None`) in `working_deployed` + checkpoint `registry.json` BEFORE Phase 2 mutates any target.
    backed_up_count = 0
    newly_captured_entries: list[tuple[str, str | None]] = []
    for abs_target, spec in desired.items():
        dst_path: Path = spec["dst_path"]
        prev_rec = deployed_files.get(abs_target)
        if prev_rec is None:
            backup_rel: str | None = None
            if dst_path.exists() or dst_path.is_symlink():
                if dst_path.is_symlink():
                    raise ModWorkerError(
                        f"拒绝覆盖符号链接文件：{dst_path.name}",
                        error_code="symlink_rejected",
                    )
                if dst_path.is_dir():
                    raise ModWorkerError(
                        f"部署目标已存在同名目录，已拒绝覆盖：{dst_path}",
                        error_code="invalid_target",
                    )
                digest = hashlib.sha256(abs_target.encode("utf-8")).hexdigest()
                backup_rel = f"{digest}.orig"
                backup_file = safe_resolve_under(
                    backup_root, backup_rel, fold_case=False, reject_leaf_symlink=True
                )
                if not backup_file.exists():
                    _atomic_copy_file(dst_path, backup_file)
                    backed_up_count += 1
            newly_captured_entries.append((abs_target, backup_rel))

    # Persist Phase-1 checkpoint (`.orig` backup refs AND brand-new target entries) against pre-mutation `mods`
    # BEFORE mutating target files
    working_deployed = dict(deployed_files)
    if newly_captured_entries:
        for abs_target, backup_rel in newly_captured_entries:
            pending_rec: dict[str, Any] = {
                "owner_mod_id": "",
                "method": "backup_pending",
            }
            if backup_rel:
                pending_rec["backup_rel_path"] = backup_rel
            working_deployed[abs_target] = pending_rec
        game["deployed_files"] = working_deployed
        if registry is not None:
            post_mods = game.get("mods")
            try:
                if pre_mutation_mods is not None:
                    game["mods"] = pre_mutation_mods
                save_registry_atomic(data_dir, registry)
            finally:
                game["mods"] = post_mods

    # Phase 2: Restore/remove obsolete files (keeping `.orig` on disk) and deploy desired winners
    new_deployed: dict[str, dict[str, Any]] = {}
    restored_backups_to_unlink: list[Path] = []
    removed_count = 0
    restored_count = 0
    deployed_count = 0

    for abs_target, record in obsolete_items:
        dst_path = Path(abs_target)
        backup_rel = str(record.get("backup_rel_path") or "").strip()
        if backup_rel:
            backup_file = safe_resolve_under(
                backup_root, backup_rel, fold_case=False, reject_leaf_symlink=True
            )
            if backup_file.is_file():
                _atomic_copy_file(backup_file, dst_path)
                restored_backups_to_unlink.append(backup_file)
                restored_count += 1
            elif dst_path.exists():
                dst_path.unlink()
                removed_count += 1
        else:
            if dst_path.exists():
                dst_path.unlink()
                removed_count += 1
            _prune_empty_parents(dst_path.parent, allowed_roots)

    for abs_target, spec in desired.items():
        dst_path = spec["dst_path"]
        src_path: Path = spec["src_path"]
        prev_rec = working_deployed.get(abs_target)

        if dst_path.is_symlink():
            raise ModWorkerError(
                f"拒绝覆盖符号链接文件：{dst_path.name}",
                error_code="symlink_rejected",
            )

        backup_rel = str(prev_rec.get("backup_rel_path") or "").strip() if prev_rec else ""

        # Fast-path skip when same mod already owns matching (st_dev, st_ino) or SHA-256 content
        if (
            prev_rec is not None
            and str(prev_rec.get("owner_mod_id") or "") == spec["mod_id"]
            and spec["mod_id"] != ""
            and _same_file_contents_fast(
                src_path,
                dst_path,
                expected_sha256=spec["expected_sha256"],
                prev_method=str(prev_rec.get("method") or ""),
            )
        ):
            rec: dict[str, Any] = {
                "owner_mod_id": spec["mod_id"],
                "method": str(prev_rec.get("method") or "hardlink"),
            }
            if backup_rel:
                rec["backup_rel_path"] = backup_rel
            new_deployed[abs_target] = rec
            continue

        method = _deploy_file_hardlink_or_copy(src_path, dst_path)
        deployed_count += 1
        rec = {
            "owner_mod_id": spec["mod_id"],
            "method": method,
        }
        if backup_rel:
            rec["backup_rel_path"] = backup_rel
        new_deployed[abs_target] = rec

    # Phase 3: Save final registry.json atomically before unlinking any restored `.orig` backups
    game["deployed_files"] = new_deployed
    if registry is not None:
        try:
            save_registry_atomic(data_dir, registry)
        except Exception:
            if pre_mutation_mods is not None:
                game["mods"] = pre_mutation_mods
            game["deployed_files"] = working_deployed
            raise

    # Phase 4: Unlink restored `.orig` backups ONLY AFTER final save_registry_atomic succeeds
    for backup_file in restored_backups_to_unlink:
        try:
            backup_file.unlink()
        except OSError:
            pass

    return {
        "deployed_count": deployed_count,
        "removed_count": removed_count,
        "restored_count": restored_count,
        "backed_up_count": backed_up_count,
    }


def list_mods(
    data_dir: Path | None = None,
    proc_root: Path = Path("/proc"),
) -> dict[str, Any]:
    ensure_not_root()
    resolved_dir = data_dir or resolve_mods_data_dir()
    running_appids = find_running_steam_appids(proc_root)

    reg_path = resolved_dir / "registry.json"
    if not reg_path.exists():
        return {
            "ok": True,
            "registry_path": str(reg_path),
            "games": [],
            "running_appids": sorted(running_appids),
        }

    with registry_lock(resolved_dir):
        registry = load_registry(resolved_dir)

    games_out: list[dict[str, Any]] = []
    for appid, game in (registry.get("games") or {}).items():
        if not isinstance(game, dict):
            continue
        games_out.append(build_game_summary(str(appid), game, running_appids))

    # Sort: currently running first, then games with enabled mods, then alphabetically
    games_out.sort(
        key=lambda g: (
            0 if g["is_running"] else 1,
            0 if g["enabled_mods"] > 0 else 1,
            g["name"].lower(),
        )
    )

    return {
        "ok": True,
        "registry_path": str(reg_path),
        "games": games_out,
        "running_appids": sorted(running_appids),
    }


def toggle_mod(
    appid: str,
    mod_id: str,
    enabled: bool,
    *,
    data_dir: Path | None = None,
    proc_root: Path = Path("/proc"),
) -> dict[str, Any]:
    ensure_not_root()
    if not appid or not APPID_RE.fullmatch(appid.strip()):
        raise ModWorkerError("无效的游戏 AppID。", error_code="invalid_input")
    if not mod_id or not mod_id.strip():
        raise ModWorkerError("无效的模组 ID。", error_code="invalid_input")

    clean_appid = appid.strip()
    clean_mod_id = mod_id.strip()
    resolved_dir = data_dir or resolve_mods_data_dir()

    running_appids = find_running_steam_appids(proc_root)
    if clean_appid in running_appids:
        raise ModWorkerError(
            "游戏正在运行中，请先退出游戏后再开关模组。",
            error_code="game_running",
        )

    with registry_lock(resolved_dir):
        registry = load_registry(resolved_dir)
        games = registry.get("games") or {}
        game = games.get(clean_appid)
        if not isinstance(game, dict):
            raise ModWorkerError(
                f"未在注册表中找到游戏 {clean_appid}。",
                error_code="game_not_found",
            )

        install_path = str(game.get("install_path") or "").strip()
        if not install_path or not Path(install_path).is_dir():
            raise ModWorkerError(
                "游戏目录当前不可用（若安装在 TF 卡上，请先确认 TF 卡已插入并挂载）。",
                error_code="storage_unavailable",
            )

        mods = game.get("mods") or []
        target_mod = next((m for m in mods if str(m.get("id") or "") == clean_mod_id), None)
        if target_mod is None:
            raise ModWorkerError(
                f"未找到模组 {clean_mod_id}。",
                error_code="mod_not_found",
            )

        pre_mutation_mods = copy.deepcopy(mods)
        previous_enabled = bool(target_mod.get("enabled"))
        target_mod["enabled"] = bool(enabled)

        try:
            stats = reconcile_game_mods(
                clean_appid,
                game,
                resolved_dir,
                registry=registry,
                pre_mutation_mods=pre_mutation_mods,
            )
        except Exception:
            # Roll back in-memory toggle state on error so registry stays consistent
            target_mod["enabled"] = previous_enabled
            raise

        summary = build_game_summary(clean_appid, game, running_appids)

    mod_name = str(target_mod.get("name") or clean_mod_id)
    action_text = "启用" if enabled else "停用"
    return {
        "ok": True,
        "appid": clean_appid,
        "mod_id": clean_mod_id,
        "enabled": bool(enabled),
        "message": f"已{action_text}模组「{mod_name}」",
        "stats": stats,
        "game": summary,
    }


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    try:
        if not args:
            raise ModWorkerError("缺少命令参数（list | toggle）。", error_code="invalid_args")

        cmd = args[0]
        if cmd == "list":
            result = list_mods()
        elif cmd == "toggle":
            if len(args) != 4 or args[3] not in ("0", "1"):
                raise ModWorkerError(
                    "toggle 用法：toggle <appid> <mod_id> <0|1>",
                    error_code="invalid_args",
                )
            result = toggle_mod(args[1], args[2], args[3] == "1")
        else:
            raise ModWorkerError(f"不支持的子命令：{cmd}", error_code="invalid_args")

        sys.stdout.write(json.dumps(result, ensure_ascii=False) + "\n")
        return 0
    except ModWorkerError as exc:
        err_payload = {
            "ok": False,
            "error_code": exc.error_code,
            "message": exc.message,
        }
        sys.stdout.write(json.dumps(err_payload, ensure_ascii=False) + "\n")
        return 0
    except Exception as exc:
        err_payload = {
            "ok": False,
            "error_code": "internal_error",
            "message": f"模组操作发生异常：{exc}",
        }
        sys.stdout.write(json.dumps(err_payload, ensure_ascii=False) + "\n")
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
